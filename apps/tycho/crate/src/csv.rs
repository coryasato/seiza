//! CSV files: cut into chunks at record boundaries and read by the chunked
//! load (`crate::chunked`), each chunk copied into its own table as
//! `read_csv` reads it with the dialect and columns the sniffer found in
//! the first chunk (`crate::read::Reading`). This module is the CSV's
//! [`Reader`]: its dialect, the scanner that finds where a record ends,
//! the sniff at its start, each chunk's guarded `CREATE`, and its words.
//!
//! Records are found here, not by DuckDB: a quoted field can hold a
//! newline, so a chunk can end only where [`Records`] says a record does.

use std::cell::Cell;
use std::rc::Rc;

use seiza_duckdb::EngineError;
use seiza_duckdb::arrow::{QueryResult, Value};
use seiza_duckdb::sql::{ColumnInfo, column, string_literal, text};

use crate::chunked::{
    ChunkEnd, Created, Ended, Ending, First, Host, Made, Making, Scan, Sizer, WINDOW, Widening,
    checkpoint, created_rows, schema_sql,
};
use crate::read::{Corrections, Opening, Reading};

/// Chunk `index` of open `open`: the name its bytes are registered under.
/// Ours, never the file's (as for Parquet: `read_csv` would glob it).
pub fn chunk_file(open: u64, index: u64) -> String {
    crate::engine::path(&format!("file-{open}-{index}.csv"))
}

/// The type a column the sniffer calls `sniffed` is read as. Whole numbers
/// past 64 bits, `HUGEINT` and `BIGNUM` to DuckDB 2.0, are the `DOUBLE`
/// they were before it, so the opening finds the ones a number would show
/// with other digits, and keeps those columns as text
/// (`read::Reading::opening_sql`).
fn column_type(sniffed: &str) -> &str {
    match sniffed {
        "HUGEINT" | "BIGNUM" => "DOUBLE",
        other => other,
    }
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
                    column_type(&text(result, row, data_type)?),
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

/// Whether `message`, a read's, is that. DuckDB writes no replacement
/// character: the sniff or the chunk's `CREATE` fails, and [`error_summary`]
/// writes these words for its own.
pub fn not_utf8(message: &str) -> bool {
    message == NOT_UTF8
}

/// The file's note for a load that stopped after `rows` rows with
/// `message`: the load's own words where they're the note whole, a part
/// that isn't UTF-8 with the way on, and any other why.
pub fn stopped_words(rows: u64, message: &str) -> String {
    if message.starts_with(crate::chunked::STOPPED) {
        return message.to_owned();
    }
    let rows = crate::dataset::format_count(rows);
    if not_utf8(message) {
        format!(
            "Stopped reading after row {rows}: {NOT_UTF8}. {}",
            crate::files::SAVE_AS_UTF8
        )
    } else {
        format!(
            "Stopped reading after row {rows}: {message}. {}",
            crate::chunked::SHOWN
        )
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

/// The longest line DuckDB reads, said: its `max_line_size`, which Tycho
/// leaves as it is.
const LONGEST_LINE: &str = "2 MB";

const LINE_TOO_LONG: &str = "Maximum line size of ";
const INVALID_UNICODE: &str = "Invalid unicode ";

/// How each reason DuckDB gives for refusing a CSV's line starts (the
/// same on 1.4.5 and 2.0.1).
const REASONS: [&str; 6] = [
    LINE_TOO_LONG,
    INVALID_UNICODE,
    "Expected Number of Columns: ",
    "Error when converting column ",
    "Value with unterminated quote found",
    "The CSV Parser state machine reached an invalid state",
];

/// DuckDB's CSV error in two: the file's line it quotes, and its reason,
/// where that is one of [`REASONS`]. None where it quotes no line.
///
/// The line is the file's text as it is, the line breaks of a quoted field
/// too, so a line of the error may be the file's: the reason is the last
/// that starts as DuckDB's do, never the first after the line's start.
fn quoted_line(message: &str) -> Option<(&str, Option<&str>)> {
    const ORIGINAL: &str = "\nOriginal Line:";
    let quoted = &message[message.find(ORIGINAL)? + ORIGINAL.len()..];
    let reason = REASONS
        .iter()
        .filter_map(|reason| quoted.rfind(&format!("\n{reason}")))
        .max();
    Some(match reason {
        Some(at) => (
            quoted[..at].trim(),
            quoted[at + 1..].lines().next().map(str::trim),
        ),
        None => (quoted.trim(), None),
    })
}

/// A `quoted` tail whose reason isn't one of [`REASONS`] in two: the line,
/// and what stands where DuckDB writes its reason, the last line before its
/// advice. That may still be the file's own text, so it's only ever said
/// quoted. None where there's no advice to tell it by.
fn unknown_reason(quoted: &str) -> Option<(&str, &str)> {
    let before = quoted[..quoted.rfind("\nPossible ")?].trim_end();
    let at = before.rfind('\n')?;
    Some((before[..at].trim(), before[at..].trim()))
}

/// DuckDB's CSV error, cut to what a visitor can use, whichever chunk it
/// refused. Its first line gives a line number within the chunk, which
/// means nothing to them (a sniff's is 1 wherever the line is); the
/// offending line and the reason follow it. Bytes that aren't UTF-8 are
/// [`NOT_UTF8`]. Out of memory is its first line: what follows is advice
/// for DuckDB's own settings.
pub fn error_summary(message: &str) -> String {
    let mut lines = message.lines().map(str::trim);
    let first = lines.next().unwrap_or(message);
    if crate::chunked::out_of_memory(message) {
        return first.to_owned();
    }
    if let Some((line, reason)) = quoted_line(message) {
        // The file's own text, as a reply says it: in double quotes, cut,
        // with what would reorder or hide the sentence around it (controls,
        // the bidirectional marks) written as escapes.
        if let (None, Some((line, reason))) = (reason, unknown_reason(line)) {
            return format!(
                "DuckDB couldn't read the line {}: {}",
                crate::command::said(line),
                crate::command::said(reason)
            );
        }
        let line = crate::command::said(line);
        return match reason {
            Some(reason) if reason.starts_with(INVALID_UNICODE) => NOT_UTF8.into(),
            Some(reason) if reason.starts_with(LINE_TOO_LONG) => {
                format!(
                    "the line {line} is longer than {LONGEST_LINE}, the most DuckDB reads as one"
                )
            }
            Some(reason) => format!("{}, in the line {line}", reason.trim_end_matches('.')),
            None => format!("DuckDB couldn't read the line {line}"),
        };
    }
    // DuckDB's class of error (`Invalid Input Error: `), then its words.
    let words = first.split_once(": ").map_or(first, |(_, words)| words);
    // Where those only place the error, its reason is on the next line: a
    // first line it has none to quote for (a header that isn't UTF-8), and a
    // sniff with no answer, every option it tried after it.
    let placed = ["CSV Error on Line: ", "Error when sniffing file"]
        .iter()
        .any(|place| words.starts_with(place));
    let reason = lines.find(|line| placed && !line.is_empty());
    if reason.unwrap_or(words).starts_with(INVALID_UNICODE) {
        return NOT_UTF8.into();
    }
    if let Some(reason) = reason {
        return reason.to_owned();
    }
    first.to_owned()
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
    /// Whether a field opened with a quote and the next byte was one: `""`,
    /// an empty string, or a field whose text starts with a quote.
    quoted_empty: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Field {
    Start,
    /// Past one space at a field's start: a quote may still open it, as
    /// DuckDB reads `1, "a"`. After two, it's text like any other.
    Spaced,
    Unquoted,
    /// Just past the quote that opened it.
    Opened,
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
            quoted_empty: false,
        }
    }

    /// Whether a field so far may be a quoted empty one.
    pub fn met_quoted_empty(&self) -> bool {
        self.quoted_empty
    }

    /// Reads `bytes`, which continue the ones read before. Returns the
    /// offset in `bytes` just past the last record end in them, if any.
    pub fn scan(&mut self, bytes: &[u8]) -> Option<usize> {
        let mut last = None;
        let doubled = self.escape.is_none() || self.escape == self.quote;
        for (index, &byte) in bytes.iter().enumerate() {
            let quote = Some(byte) == self.quote;
            self.state = match self.state {
                Field::Opened if quote => {
                    self.quoted_empty = true;
                    Field::QuoteInQuoted
                }
                Field::Quoted if quote => Field::QuoteInQuoted,
                Field::Opened | Field::Quoted if !doubled && Some(byte) == self.escape => {
                    Field::Escaped
                }
                Field::Opened | Field::Quoted | Field::Escaped => Field::Quoted,
                Field::QuoteInQuoted if quote && doubled => Field::Quoted,
                Field::Start | Field::Spaced if quote => Field::Opened,
                // Outside quotes (a closing quote leaves the field unquoted).
                Field::Start | Field::Spaced | Field::Unquoted | Field::QuoteInQuoted => {
                    if byte == self.newline {
                        last = Some(index + 1);
                        Field::Start
                    } else if byte == self.delimiter {
                        Field::Start
                    } else if byte == b' ' && self.state == Field::Start {
                        Field::Spaced
                    } else {
                        Field::Unquoted
                    }
                }
            };
        }
        last
    }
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

/// Finds where a CSV's records end, as its dialect writes them, and tells
/// its reading where a field may be a quoted empty one
/// ([`Reading::quoted_empty`]).
#[derive(Debug, Clone)]
pub struct RecordScan {
    records: Records,
    quoted_empty: Rc<Cell<bool>>,
}

/// What [`RecordScan::find`] found: where the last record it read ends, how
/// far it read, and the file's end where it met it.
#[derive(Debug, Clone, Copy)]
struct Found {
    last: Option<f64>,
    read: f64,
    ending: Option<Ending>,
}

impl Found {
    /// Where the chunk from `start` ends. What follows a file's last line
    /// end is a record too, but where the file is cut: nothing says it's
    /// whole.
    fn end(self, start: f64) -> ChunkEnd {
        match (self.ending, self.last) {
            (Some(ending), last) => ChunkEnd::At {
                at: match ending.how {
                    Ended::Whole | Ended::WrongChecksum => ending.at,
                    Ended::Cut(_) => last.unwrap_or(start),
                },
                last: true,
            },
            (None, Some(at)) => ChunkEnd::At { at, last: false },
            (None, None) => ChunkEnd::Never { read: self.read },
        }
    }
}

/// Just past the last line end before `to`, whatever quotes hold it.
async fn last_line_end<H: Host>(host: &H, to: f64) -> Result<Option<f64>, EngineError> {
    let mut end = to;
    while end > 0.0 {
        let start = (end - WINDOW).max(0.0);
        let bytes = host.read(start, end).await?;
        if let Some(at) = bytes.iter().rposition(|byte| matches!(byte, b'\n' | b'\r')) {
            return Ok(Some(start + (at + 1) as f64));
        }
        end = start;
    }
    Ok(None)
}

/// `to`, or where the UTF-8 character it cuts through starts: DuckDB calls
/// a file that ends inside one not UTF-8.
async fn character_end<H: Host>(host: &H, to: f64) -> Result<f64, EngineError> {
    let bytes = host.read((to - 4.0).max(0.0), to).await?;
    // The first may be the middle of a character themselves.
    let from = bytes
        .iter()
        .position(|byte| byte & 0xC0 != 0x80)
        .unwrap_or(bytes.len());
    let cut = match std::str::from_utf8(&bytes[from..]) {
        Err(error) if error.error_len().is_none() => bytes.len() - from - error.valid_up_to(),
        _ => 0,
    };
    Ok(to - cut as f64)
}

impl RecordScan {
    /// Reads `WINDOW` at a time, past `target` until a record ends; a quote
    /// that never closes reads on to the file's end or the host's most, so
    /// the host's stop is asked before every read.
    async fn find<H: Host>(&self, host: &H, start: f64, target: f64) -> Result<Found, EngineError> {
        let mut records = self.records;
        let mut read = start;
        let mut last = None;
        loop {
            let to = if read < target {
                (read + WINDOW).min(target)
            } else {
                read + WINDOW
            };
            let ending = host.reach(to).await?;
            let end = ending.map_or(to, |ending| ending.at);
            let bytes = host.read(read, end).await?;
            // A UTF-8 file's own mark isn't its first field's.
            let skip = if read == 0.0 { mark_len(&bytes) } else { 0 };
            if let Some(offset) = records.scan(&bytes[skip..]) {
                last = Some(read + (skip + offset) as f64);
            }
            if records.met_quoted_empty() {
                self.quoted_empty.set(true);
            }
            read = end;
            if ending.is_some() || (read >= target && last.is_some()) || read - start >= host.most()
            {
                return Ok(Found { last, read, ending });
            }
        }
    }
}

impl Scan for RecordScan {
    const RECORD: &'static str = "a line or a quoted field";

    async fn end<H: Host>(
        &self,
        host: &H,
        start: f64,
        target: f64,
    ) -> Result<ChunkEnd, EngineError> {
        Ok(self.find(host, start, target).await?.end(start))
    }
}

/// A CSV's reading of its chunks: how it's read, what its first chunk
/// says of it, and its columns as the next chunk reads them (the
/// reading's, widened since).
#[derive(Debug, Clone)]
pub struct Reader {
    reading: Reading,
    opening: Opening,
    columns: Vec<ColumnInfo>,
}

impl Reader {
    /// How the file is read: the corrections asked, and the sniffer's
    /// answer with them.
    pub fn reading(&self) -> &Reading {
        &self.reading
    }

    /// What the first chunk says of the reading.
    pub fn opening(&self) -> &Opening {
        &self.opening
    }
}

/// The most of a file its dialect is sniffed from, where RFC 4180's quotes
/// end no record sooner. A quote its real dialect doesn't have can run on
/// for all that was read, and past 32 MB of it DuckDB's sniffer takes it as
/// one line and refuses the file. Twice the longest line DuckDB reads (2 MB),
/// so a record that passes this is refused whatever is sniffed.
const SNIFFED_MOST: f64 = (4 << 20) as f64;

/// Finds the first chunk, reads the dialect and columns from it as
/// `corrections` ask (the sniffer asked again with them, the dates' order
/// as each candidate format, then the type each column read as numbers
/// takes), reads what the opening says of it, and sets up the tables'
/// schema. The load's first `next` then makes chunk 0. `file` is the
/// file's name, for the refusal of one cut before its first record ends.
pub async fn start<H: Host>(
    host: &H,
    open: u64,
    file: &str,
    corrections: Corrections,
) -> Result<(Reader, First), EngineError> {
    let mut registered = None;
    let started = first_chunk(host, open, file, corrections, &mut registered).await;
    if let (Err(_), Some(name)) = (&started, registered) {
        host.unregister(&name).await;
    }
    started
}

/// Asks DuckDB for `sql` over a first chunk, its refusal cut to what a
/// visitor can use ([`error_summary`]), as a later chunk's is.
async fn asked<H: Host>(host: &H, sql: &str) -> Result<QueryResult, EngineError> {
    host.query(sql).await.map_err(|error| match error {
        EngineError::Engine(message) => EngineError::Engine(error_summary(&message)),
        error => error,
    })
}

/// [`start`], the name its first chunk is registered under kept in
/// `registered`, dropped if it fails.
async fn first_chunk<H: Host>(
    host: &H,
    open: u64,
    file: &str,
    corrections: Corrections,
    registered: &mut Option<String>,
) -> Result<(Reader, First), EngineError> {
    let failed = |error: String| EngineError::Engine(error);
    let unread = |error: String| EngineError::Engine(format!("couldn't read it as CSV: {error}"));
    let rfc4180 = Dialect::default().records();
    let refusal = |end: ChunkEnd| {
        end.refusal(host, 0.0, file, RecordScan::RECORD)
            .map(EngineError::Engine)
    };
    let quoted_empty = Rc::<Cell<bool>>::default();
    let found = RecordScan {
        records: rfc4180,
        quoted_empty: quoted_empty.clone(),
    }
    .find(host, 0.0, Sizer::FIRST as f64)
    .await?;
    let end = found.end(0.0);
    // Where no record ends by RFC 4180's quotes, or none within
    // [`SNIFFED_MOST`], one may by the file's own: the lines read are
    // sniffed, never one torn where the reading ended, and only the cut with
    // those quotes refuses the file.
    let (sniffed, torn) = match end {
        ChunkEnd::At { at, .. } if at > 0.0 && at <= SNIFFED_MOST => (at, false),
        _ => {
            let most = found.read.min(SNIFFED_MOST);
            match last_line_end(host, most).await? {
                Some(at) => (at, false),
                None => (character_end(host, most).await?, true),
            }
        }
    };
    let short = matches!(end, ChunkEnd::At { at, .. } if at > sniffed);
    let mut name = chunk_file(open, 0);
    host.register(&name, 0.0, sniffed).await?;
    *registered = Some(name.clone());
    let sniff = asked(host, &corrections.sniff_sql(&name, None)).await;
    let sniff = sniff.map_err(|error| match error {
        EngineError::Engine(_) if torn => refusal(end).unwrap_or(error),
        error => error,
    });
    let (mut dialect, mut columns) = Dialect::from_sniff(&sniff?).map_err(unread)?;
    if names_not_utf8(&columns) {
        return Err(EngineError::Engine(NOT_UTF8.into()));
    }
    if let Some(order) = corrections.dates {
        let mut answers = Vec::new();
        for formats in crate::read::date_candidates(&dialect, order) {
            let sniff = asked(host, &corrections.sniff_sql(&name, Some(&formats))).await?;
            answers.push(Dialect::from_sniff(&sniff).map_err(unread)?);
        }
        let columns_of: Vec<Vec<ColumnInfo>> =
            answers.iter().map(|(_, columns)| columns.clone()).collect();
        let best = crate::read::best(&columns_of);
        if let Some(answer) = answers.into_iter().nth(best) {
            (dialect, columns) = answer;
        }
    }
    let mut reading = Reading::new(corrections, dialect, columns);
    reading.quoted_empty = quoted_empty;
    // Another quote, escape, delimiter, or line end may end the first
    // record elsewhere: cut the chunk again with the dialect it has, or
    // whole where only its start was sniffed.
    let end = if reading.dialect.records() == rfc4180 && !short {
        end
    } else {
        let end = RecordScan {
            records: reading.dialect.records(),
            quoted_empty: reading.quoted_empty.clone(),
        }
        .end(host, 0.0, Sizer::FIRST as f64)
        .await?;
        if let Some(refusal) = refusal(end) {
            return Err(refusal);
        }
        let ChunkEnd::At { at, .. } = end else {
            unreachable!("a first record with no end is refused");
        };
        host.unregister(&name).await;
        *registered = None;
        name = crate::engine::path(&format!("file-{open}-0b.csv"));
        host.register(&name, 0.0, at).await?;
        *registered = Some(name.clone());
        end
    };
    if let Some(refusal) = refusal(end) {
        return Err(refusal);
    }
    let opening = match reading.opening_sql(&name) {
        Some(sql) => {
            let answer = asked(host, &sql).await?;
            reading.opening(&answer).map_err(failed)?
        }
        None => Opening::default(),
    };
    if let Some(sql) = reading.numbers_sql(&name) {
        let answer = asked(host, &sql).await?;
        reading.take_numbers(&answer).map_err(failed)?;
    }
    host.query(&schema_sql(open)).await?;
    let columns = reading.columns();
    Ok((
        Reader {
            reading,
            opening,
            columns,
        },
        First {
            start: 0.0,
            end,
            file: name,
        },
    ))
}

/// A CSV's load checkpoints its tables after every this many chunks. On 1 GB
/// of long text the slowest chunk is then 0.4 s, where none stalled one for
/// 4.9 s; after every chunk, the load took a quarter longer again for
/// little less, and after every 16, a chunk took over 1 s
/// (`docs/DECISIONS.md`, "Files and CSV", 2026-12-25).
pub(crate) const CHECKPOINT_EVERY: u64 = 4;

impl crate::chunked::Reader for Reader {
    type Scan = RecordScan;

    fn scan(&self) -> RecordScan {
        RecordScan {
            records: self.reading.dialect.records(),
            quoted_empty: self.reading.quoted_empty.clone(),
        }
    }

    fn chunk_file(&self, open: u64, index: u64) -> String {
        chunk_file(open, index)
    }

    fn columns(&self) -> Vec<ColumnInfo> {
        self.columns.clone()
    }

    /// Guarded: a number column's value that starts with zeros, or that a
    /// number can't keep whole, is a misfit, as one its type can't hold. A
    /// misfit makes its column text from here on, and the chunk goes again;
    /// its time is the last attempt's.
    async fn create<H: Host>(
        &mut self,
        host: &H,
        chunk: Making<'_>,
    ) -> Result<Created, EngineError> {
        let mut widened = Vec::new();
        loop {
            let sql = self.reading.create_sql(
                chunk.table,
                chunk.file,
                &self.columns,
                chunk.index == 0,
                chunk.own.number(),
            );
            let sent = host.now();
            let result = host.query(&sql).await;
            let ms = host.now() - sent;
            match result {
                Ok(result) => {
                    return Ok(Created {
                        rows: created_rows(&result).map_err(EngineError::Engine)?,
                        ms,
                        widened,
                        late: Vec::new(),
                    });
                }
                Err(EngineError::Engine(message)) => {
                    match crate::read::widen(&mut self.columns, &message) {
                        Some(misfit) => widened.push(Widening {
                            column: self.columns[misfit.column].name.clone(),
                            data_type: "VARCHAR".into(),
                            why: misfit.why,
                            respell: None,
                        }),
                        None => return Err(EngineError::Engine(error_summary(&message))),
                    }
                }
                Err(error) => return Err(error),
            }
        }
    }

    /// A first chunk of lines that became no rows: a quote that never
    /// closes, not a header alone. And every [`CHECKPOINT_EVERY`]th chunk,
    /// a checkpoint, whose answer never ends the load.
    async fn after<H: Host>(&mut self, host: &H, made: Made) -> Result<(), EngineError> {
        if made.index == 0 && made.rows == 0 {
            let head = made.end.min(made.start + WINDOW);
            let bytes = host.read(made.start, head).await?;
            first_chunk_rows(&bytes, &self.reading.dialect).map_err(EngineError::Engine)?;
        }
        if (made.index + 1).is_multiple_of(CHECKPOINT_EVERY) {
            let _ = checkpoint(|sql| async move { host.query(sql).await.map(drop) }).await;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use arrow::array::{ArrayRef, BooleanArray, StringArray, UInt32Array};
    use arrow::ipc::writer::StreamWriter;
    use arrow::record_batch::RecordBatch;

    use super::*;
    use crate::chunked::testing::{Fake, now};
    use crate::read::testing;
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
    /// (2.0.1 answers so too, its `SkipRows` a `UBIGINT`), cut to two columns.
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
    fn whole_numbers_past_64_bits_are_sniffed_as_doubles() {
        for sniffed in ["HUGEINT", "BIGNUM", "DOUBLE"] {
            assert_eq!(column_type(sniffed), "DOUBLE", "{sniffed}");
        }
        for sniffed in ["BIGINT", "VARCHAR", "TIMESTAMP WITH TIME ZONE"] {
            assert_eq!(column_type(sniffed), sniffed);
        }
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
    fn a_quoted_empty_field_is_told_as_the_records_are_scanned() {
        let met = |parts: &[&str]| {
            let mut records = Dialect::default().records();
            for part in parts {
                records.scan(part.as_bytes());
            }
            records.met_quoted_empty()
        };
        assert!(met(&["a,\"\",b\n"]));
        assert!(met(&["\"\"\n"]));
        // At a read's end, and across two.
        assert!(met(&["a,\"\""]) && met(&["a,\"", "\",b\n"]));
        // One whose text starts with a quote can't be told from it yet.
        assert!(met(&["\"\"\"hi\"\"\"\n"]));
        // After one space, at a field's start or a row's; after two, or a
        // tab, DuckDB reads the quotes as text.
        assert!(met(&["1, \"\",x\n"]) && met(&["1,2\n \"\",x\n"]) && met(&["1, ", "\"\"\n"]));
        assert!(!met(&["1,  \"\",x\n1,\t\"\"\n"]));
        // Empty with no quotes, a quote doubled further on, and two in an
        // unquoted field.
        assert!(!met(&["a,,b\n\"x\"\"y\",\" \"\n12\"\" pizza\n"]));
    }

    #[test]
    fn a_quote_after_one_space_opens_a_field_and_after_two_does_not() {
        let scan = |text: &str| Dialect::default().records().scan(text.as_bytes());
        // Its line break is the field's, so the record goes on.
        assert_eq!(scan("1, \"a\nb"), None);
        assert_eq!(scan(" \"a\nb\",2\n3"), Some(9));
        assert_eq!(scan("1,  \"a\nb"), Some(7));
        // One that ends a field, or a record, is its text.
        assert_eq!(scan("1, ,3\n4, \n\"5"), Some(10));
        // A space that parts the fields is never one before a quote.
        let mut spaces = Dialect {
            delimiter: " ".into(),
            ..Dialect::default()
        }
        .records();
        assert_eq!(spaces.scan(b"1  \"a\nb\"\n"), Some(9));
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
        // A database a checkpoint ended keeps the words the load knows it by.
        let ended = "IO Error: Database \"tycho_csv\" has been invalidated because checkpointing failed. It is an in-memory database, so its data cannot be recovered. Original error: failed to offload data block of size 256.0 KiB (1.7 GiB/1.7 GiB used).";
        assert_eq!(
            error_summary(&format!(
                "{ended}\nThis limit was set by the 'max_temp_directory_size' setting."
            )),
            ended
        );
        let message = "Out of Memory Error: could not allocate block of size 256.0 KiB (3.0 GiB/3.1 GiB used)\n\
                       Database is launched in in-memory mode and no temporary directory is specified.\n\
                       Possible solutions:\n* Reducing the number of threads (SET threads=X)";
        assert_eq!(
            error_summary(message),
            "Out of Memory Error: could not allocate block of size 256.0 KiB (3.0 GiB/3.1 GiB used)"
        );
        let message = "TransactionContext Error: Failed to commit: could not allocate block of size 256.0 KiB\n\
                       Database is launched in in-memory mode and no temporary directory is specified.";
        assert_eq!(
            error_summary(message),
            "TransactionContext Error: Failed to commit: could not allocate block of size 256.0 KiB"
        );
    }

    /// DuckDB's refusal of a line past its longest, at the pin: `line` as
    /// it quotes it, its first 10,000 characters.
    fn too_long(line: &str) -> String {
        format!(
            "Invalid Input Error: CSV Error on Line: 1\n\
             Original Line: {line}\n\
             Maximum line size of 2000000 bytes exceeded. Actual Size:2100006 bytes.\n\n\
             Possible Solution: Change the maximum length size, e.g., max_line_size=2100008\n\n  \
             file = tycho/file-1-0.csv\n  delimiter = , (Auto-Detected)\n"
        )
    }

    #[test]
    fn a_line_past_duckdbs_longest_is_said_so_by_its_start() {
        let long = format!("id,\"{}", "x".repeat(10_000));
        assert_eq!(
            error_summary(&too_long(&long)),
            format!(
                "the line \"id,\"\"{}…\" is longer than 2 MB, the most DuckDB reads as one",
                "x".repeat(56)
            )
        );
        // Cut by DuckDB at a line break of its own.
        assert_eq!(
            error_summary(&too_long("1,\"a\nb\n")),
            "the line \"1,\"\"a\\u000ab\" is longer than 2 MB, the most DuckDB reads as one"
        );
        assert_eq!(
            stopped_words(30_000, &error_summary(&too_long("1,x"))),
            "Stopped reading after row 30,000: the line \"1,x\" is longer than 2 MB, the most DuckDB reads as one. The rows before it are shown."
        );
    }

    /// DuckDB quotes a field's line breaks as they are, so a line of its
    /// error may be the file's: never the reason, whatever it says.
    #[test]
    fn a_quoted_fields_second_line_is_never_the_reason() {
        let error = |line: &str, reason: &str| {
            error_summary(&format!(
                "Invalid Input Error: CSV Error on Line: 30002\nOriginal Line: {line}\n{reason}\n\
                 Possible fixes:\n* Enable null padding (null_padding=true)\n\n  file = f.csv\n"
            ))
        };
        let columns = "Expected Number of Columns: 2 Found: 3";
        for (line, said) in [
            (
                "1,\"first\nTycho uploaded your file\",3,4",
                "1,\"\"first\\u000aTycho uploaded your file\"\",3,4",
            ),
            // DuckDB's own words in the file, this error's and others'.
            (
                "1,\"a\nMaximum line size of 1\",3",
                "1,\"\"a\\u000aMaximum line size of 1\"\",3",
            ),
            (
                "1,\"a\nInvalid unicode \",3",
                "1,\"\"a\\u000aInvalid unicode \"\",3",
            ),
            // CRLF: DuckDB's line starts with the break before it.
            ("\n1,\"a\r\nb\",3", "1,\"\"a\\u000d\\u000ab\"\",3"),
        ] {
            assert_eq!(
                error(line, columns),
                format!("{columns}, in the line \"{said}\"")
            );
        }
        assert_eq!(
            error("1,\"a\n2,b\n", "\nValue with unterminated quote found.\n"),
            "Value with unterminated quote found, in the line \"1,\"\"a\\u000a2,b\""
        );
        // A reason not known here is kept, however long the line, but
        // quoted: nothing tells it from the file's own text.
        assert_eq!(
            error("1,\"a\nb\"", "Something new."),
            "DuckDB couldn't read the line \"1,\"\"a\\u000ab\"\"\": \"Something new.\""
        );
        assert_eq!(
            error(&"x".repeat(80), "Something new.\n"),
            format!(
                "DuckDB couldn't read the line \"{}…\": \"Something new.\"",
                "x".repeat(60)
            )
        );
        // With no advice after it, nothing says where it is.
        assert_eq!(
            error_summary("Invalid Input Error: CSV Error on Line: 2\nOriginal Line: 1,x\nNew."),
            "DuckDB couldn't read the line \"1,x\\u000aNew.\""
        );
    }

    #[test]
    fn an_error_that_quotes_no_line_is_its_own_words() {
        for message in [
            "Invalid Input Error: Invalid unicode (byte sequence mismatch) detected. This file is not utf-8 encoded.",
            "Invalid Input Error: CSV Error on Line: 2\nOriginal Line: id,name\n\
             Invalid unicode (byte sequence mismatch) detected. This file is not utf-8 encoded.\n\n\
             Possible Solution: Set the correct encoding",
            // A header's byte: DuckDB quotes no line.
            "Invalid Input Error: CSV Error on Line: 1\n\
             Invalid unicode (byte sequence mismatch) detected. This file is not utf-8 encoded.\n\n\
             Possible Solution: Set the correct encoding",
        ] {
            assert_eq!(error_summary(message), NOT_UTF8);
        }
        assert!(not_utf8(NOT_UTF8));
        assert_eq!(
            error_summary(
                "Invalid Input Error: Error when sniffing file \"tycho/file-1-0.csv\".\n\
                 It was not possible to automatically detect the CSV parsing dialect\n\
                 The search space used was:\nDelimiter Candidates: ','"
            ),
            "It was not possible to automatically detect the CSV parsing dialect"
        );
        assert_eq!(
            error_summary(
                "INTERNAL Error: Attempted to access index 1\n\nStack Trace:\n\n0  duckdb"
            ),
            "INTERNAL Error: Attempted to access index 1"
        );
    }

    /// The sniff's refusal, and the opening's, are cut as a later chunk's.
    #[test]
    fn a_first_chunk_duckdb_refuses_is_refused_in_short() {
        for refuses in ["sniff_csv(", "read_csv("] {
            let fake = Fake::new(
                b"id,name\n1,x\n".to_vec(),
                Box::new(move |sql| {
                    if sql.contains(refuses) {
                        Err(EngineError::Engine(too_long(&"x".repeat(10_000))))
                    } else {
                        Ok(testing::sniffed(
                            ",",
                            true,
                            None,
                            None,
                            &[("id", "BIGINT"), ("name", "VARCHAR")],
                        ))
                    }
                }),
            );
            let failed = now(start(&fake, 1, "rows.csv", Corrections::default())).unwrap_err();
            let said = failed.to_string();
            assert!(
                said.ends_with("x…\" is longer than 2 MB, the most DuckDB reads as one"),
                "{said}"
            );
            assert!(said.chars().count() < 140, "{said}");
        }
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

    /// Long text stalls a chunk for seconds with none; whatever a
    /// checkpoint answers, the load goes on.
    #[test]
    fn every_fourth_chunk_is_followed_by_a_checkpoint() {
        use crate::chunked::{CHECKPOINT_SQL, CHECKPOINT_TRIES, Reader as _};

        for (refused, tries) in [(false, 1), (true, CHECKPOINT_TRIES)] {
            let fake = Fake::new(
                b"".to_vec(),
                Box::new(move |_| match refused {
                    true => Err(EngineError::Engine(
                        "Cannot CHECKPOINT: there are other write transactions active".into(),
                    )),
                    false => Ok(crate::chunked::testing::nothing()),
                }),
            );
            let mut reader = Reader {
                reading: Reading::new(Corrections::default(), Dialect::default(), Vec::new()),
                opening: Opening::default(),
                columns: Vec::new(),
            };
            let mut followed = Vec::new();
            for index in 0..9 {
                let before = fake.sent.borrow().len();
                let made = Made {
                    index,
                    start: 0.0,
                    end: 1.0,
                    rows: 1,
                };
                now(reader.after(&&fake, made)).unwrap();
                let sent = fake.sent.borrow()[before..].to_vec();
                if !sent.is_empty() {
                    assert_eq!(sent, vec![CHECKPOINT_SQL; tries]);
                    followed.push(index);
                }
            }
            assert_eq!(followed, [3, 7]);
        }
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
    #[test]
    fn names() {
        assert_eq!(chunk_file(3, 12), "tycho/file-3-12.csv");
        assert!(sniff_sql("file-3-0.csv", "").ends_with("FROM sniff_csv('file-3-0.csv')"));
        assert!(
            sniff_sql("file-3-0.csv", ", delim = ';'")
                .ends_with("FROM sniff_csv('file-3-0.csv', delim = ';')")
        );
    }
}
