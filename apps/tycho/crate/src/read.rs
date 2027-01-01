//! How a CSV is read: the sniffer's answer, and the visitor's corrections to
//! it, kept apart so the file's facts can say which is which.
//!
//! A correction is the sniffer asked again of the first chunk with the
//! visitor's option given ([`Corrections::sniff_options`]), its answer then
//! fixed for every chunk as before; a column's type alone is written over
//! the answer ([`Reading::columns`]). So Tycho parses nothing
//! (`docs/DECISIONS.md`, "Scope", 2026-12-08, "A correction to how a CSV is
//! read"). The one place it writes DuckDB's rules for a value is the guard
//! ([`Reading::create_sql`]), which reads every column as text and casts
//! those with a type: `read_csv`'s own read of a type changes some values
//! with no error (an infinite date, a whole number past 64 bits, a zoned
//! time it can't read), and can't tell `""` from an empty field in one
//! column without failing on it in another.
//!
//! The dates' order is asked as formats ([`date_candidates`]): the format
//! the sniffer found with its day, month, and year in the order asked, or,
//! where it found none, that order with each usual separator, the answer
//! with the most date columns kept ([`best`]).
//!
//! What the opening says of the first chunk is one more read of it
//! ([`Reading::opening_sql`]): each text column that is all digits with a
//! leading zero, each number column holding a whole number too long for it,
//! which is text from then on, and each date column whose every value reads
//! day first and month first. Its words are written here too: the opening's
//! lines ([`Opening::said`]), a widened column's ([`Widened`]), and the facts
//! in the menu under the file's name ([`Reading::facts`]).

use std::cell::Cell;
use std::rc::Rc;

use seiza_duckdb::arrow::{QueryResult, Value};
use seiza_duckdb::sql::{ColumnInfo, column, quote_identifier, string_literal};
use serde::{Deserialize, Serialize};

use crate::csv::{self, Dialect};

#[cfg(test)]
pub(crate) mod check;

/// A delimiter the visitor can name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Delimiter {
    Comma,
    Semicolon,
    Tab,
    Pipe,
}

impl Delimiter {
    pub const ALL: [Self; 4] = [Self::Comma, Self::Semicolon, Self::Tab, Self::Pipe];

    /// As a command writes it.
    pub fn word(self) -> &'static str {
        match self {
            Self::Comma => "comma",
            Self::Semicolon => "semicolon",
            Self::Tab => "tab",
            Self::Pipe => "pipe",
        }
    }

    pub fn read(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|delimiter| delimiter.word().eq_ignore_ascii_case(word))
    }

    /// The character itself.
    pub fn text(self) -> &'static str {
        match self {
            Self::Comma => ",",
            Self::Semicolon => ";",
            Self::Tab => "\t",
            Self::Pipe => "|",
        }
    }
}

/// What the file's first row is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FirstRow {
    /// The columns' names.
    #[default]
    Names,
    /// A row of data: the columns are `column0`, `column1`, ….
    Data,
}

impl FirstRow {
    pub const ALL: [Self; 2] = [Self::Names, Self::Data];

    pub fn word(self) -> &'static str {
        match self {
            Self::Names => "names",
            Self::Data => "data",
        }
    }

    pub fn read(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|row| row.word().eq_ignore_ascii_case(word))
    }
}

/// Which part of a date comes first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DateOrder {
    #[serde(rename = "day first")]
    Day,
    #[serde(rename = "month first")]
    Month,
    #[serde(rename = "year first")]
    Year,
}

impl DateOrder {
    pub const ALL: [Self; 3] = [Self::Day, Self::Month, Self::Year];

    /// Its first word, as a command writes it before `first`.
    pub fn word(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Month => "month",
            Self::Year => "year",
        }
    }

    pub fn read(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|order| order.word().eq_ignore_ascii_case(word))
    }

    /// The parts in this order.
    fn parts(self) -> [Part; 3] {
        match self {
            Self::Day => [Part::Day, Part::Month, Part::Year],
            Self::Month => [Part::Month, Part::Day, Part::Year],
            Self::Year => [Part::Year, Part::Month, Part::Day],
        }
    }
}

/// The marks a number is written with, where the visitor says so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Numbers {
    /// 1,234.56: a comma between thousands.
    #[serde(rename = "decimal point")]
    DecimalPoint,
    /// 1.234,56: a decimal comma, a point between thousands.
    #[serde(rename = "decimal comma")]
    DecimalComma,
}

impl Numbers {
    pub const ALL: [Self; 2] = [Self::DecimalPoint, Self::DecimalComma];

    /// Its second word, as a command writes it after `decimal`.
    pub fn word(self) -> &'static str {
        match self {
            Self::DecimalPoint => "point",
            Self::DecimalComma => "comma",
        }
    }

    pub fn read(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|numbers| numbers.word().eq_ignore_ascii_case(word))
    }

    /// The mark between thousands.
    fn thousands(self) -> char {
        match self {
            Self::DecimalPoint => ',',
            Self::DecimalComma => '.',
        }
    }

    /// `read_csv`'s `decimal_separator`, where it isn't the point.
    fn decimal(self) -> Option<char> {
        match self {
            Self::DecimalPoint => None,
            Self::DecimalComma => Some(','),
        }
    }
}

/// The visitor's corrections to how a CSV or a workbook's sheet is read: the
/// view state's `source.read`, never the sniffer's answer or the cells' own
/// kinds. One with none is written as nothing. A sheet takes a column's three
/// and the header's row; the rest are a CSV's (`docs/DECISIONS.md`, "Scope",
/// 2026-12-30, "A workbook takes three corrections…").
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Corrections {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delimiter: Option<Delimiter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_row: Option<FirstRow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dates: Option<DateOrder>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub numbers: Option<Numbers>,
    /// Columns read as text, by name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub as_text: Vec<String>,
    /// Columns the sniffer kept as text, read as numbers; a sheet's, its
    /// cells that aren't numbers left empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub as_numbers: Vec<String>,
    /// A sheet's columns read as dates, its cells that aren't left empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub as_dates: Vec<String>,
    /// The sheet's row, from 1, that names its columns; 0 where none does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<u32>,
}

impl Corrections {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// As a view state's source holds them: none where there are none.
    pub fn stored(self) -> Option<Self> {
        (!self.is_empty()).then_some(self)
    }

    /// Whether these are only what a sheet takes (`workbook`), or only what
    /// a CSV does.
    pub fn fits(&self, workbook: bool) -> bool {
        if workbook {
            self.delimiter.is_none()
                && self.first_row.is_none()
                && self.dates.is_none()
                && self.numbers.is_none()
        } else {
            self.as_dates.is_empty() && self.header.is_none()
        }
    }

    /// Whether going from `self` to `other` makes new columns, so the file
    /// opens anew: another delimiter, or the first row read otherwise.
    pub fn opens_anew(&self, other: &Self) -> bool {
        self.delimiter != other.delimiter
            || self.first_row != other.first_row
            || self.header != other.header
    }

    /// `name` is read as text.
    pub fn read_as_text(&mut self, name: &str) {
        self.found(name);
        self.as_text.push(name.to_owned());
    }

    /// `name`, text to the sniffer, is read as numbers.
    pub fn read_as_numbers(&mut self, name: &str) {
        self.found(name);
        self.as_numbers.push(name.to_owned());
    }

    /// `name`, a sheet's column, is read as dates.
    pub fn read_as_dates(&mut self, name: &str) {
        self.found(name);
        self.as_dates.push(name.to_owned());
    }

    /// What the column `name` is read as by the visitor.
    pub fn column(&self, name: &str) -> Option<ColumnRead> {
        let has = |names: &[String]| names.iter().any(|column| column == name);
        match () {
            () if has(&self.as_text) => Some(ColumnRead::Text),
            () if has(&self.as_numbers) => Some(ColumnRead::Numbers),
            () if has(&self.as_dates) => Some(ColumnRead::Dates),
            () => None,
        }
    }

    /// `name` is read as the sniffer found it. Whether it was corrected.
    pub fn found(&mut self, name: &str) -> bool {
        let corrected = self.column(name).is_some();
        self.as_text.retain(|column| column != name);
        self.as_numbers.retain(|column| column != name);
        self.as_dates.retain(|column| column != name);
        corrected
    }

    /// These, with what one read changed (from `before` to `after`) as
    /// it was before it: `undo` of that read, where a later read's other
    /// corrections stay.
    pub fn set_back(&self, before: &Self, after: &Self) -> Self {
        let mut back = self.clone();
        if before.delimiter != after.delimiter {
            back.delimiter = before.delimiter;
        }
        if before.first_row != after.first_row {
            back.first_row = before.first_row;
        }
        if before.dates != after.dates {
            back.dates = before.dates;
        }
        if before.numbers != after.numbers {
            back.numbers = before.numbers;
        }
        if before.header != after.header {
            back.header = before.header;
        }
        for name in before.columns().chain(after.columns()) {
            let was = before.column(name);
            if was == after.column(name) || was == back.column(name) {
                continue;
            }
            match was {
                Some(ColumnRead::Text) => back.read_as_text(name),
                Some(ColumnRead::Numbers) => back.read_as_numbers(name),
                Some(ColumnRead::Dates) => back.read_as_dates(name),
                None => {
                    back.found(name);
                }
            }
        }
        back
    }

    /// These over a file opened anew with `columns` (a new delimiter, or
    /// the first row read otherwise): a column's correction is kept where
    /// a column of its name is still there, and the names of those that
    /// aren't.
    pub fn carried(&self, columns: &[ColumnInfo]) -> (Self, Vec<String>) {
        let mut kept = self.clone();
        let mut gone = Vec::new();
        for names in [&mut kept.as_text, &mut kept.as_numbers, &mut kept.as_dates] {
            names.retain(|name| {
                let there = columns.iter().any(|column| column.name == *name);
                if !there {
                    gone.push(name.clone());
                }
                there
            });
        }
        (kept, gone)
    }

    /// What these read differently from `before`, in words, the haze's
    /// line after how far a read is (Read 4): "order_id as text, dates day
    /// first", a column or a setting given back "as found"; empty where
    /// nothing changed.
    pub fn said_since(&self, before: &Self) -> String {
        let mut said: Vec<String> = Vec::new();
        for name in self
            .as_text
            .iter()
            .filter(|name| !before.as_text.contains(name))
        {
            said.push(format!("{} as text", crate::command::said(name)));
        }
        for name in self
            .as_numbers
            .iter()
            .filter(|name| !before.as_numbers.contains(name))
        {
            said.push(format!("{} as numbers", crate::command::said(name)));
        }
        for name in self
            .as_dates
            .iter()
            .filter(|name| !before.as_dates.contains(name))
        {
            said.push(format!("{} as dates", crate::command::said(name)));
        }
        for name in before.columns() {
            if self.column(name).is_none() {
                said.push(format!("{} as found", crate::command::said(name)));
            }
        }
        if self.header != before.header {
            said.push(match self.header {
                Some(0) => "no header row".into(),
                Some(row) => format!(
                    "the header in row {}",
                    crate::dataset::format_count(row.into())
                ),
                None => "the header row as found".into(),
            });
        }
        if self.delimiter != before.delimiter {
            said.push(match self.delimiter {
                Some(delimiter) => format!("split at each {}", delimiter.word()),
                None => "the delimiter as found".into(),
            });
        }
        if self.first_row != before.first_row {
            said.push(match self.first_row {
                Some(FirstRow::Data) => "the first row as data".into(),
                Some(FirstRow::Names) => "the first row as names".into(),
                None => "the first row as found".into(),
            });
        }
        if self.dates != before.dates {
            said.push(match self.dates {
                Some(order) => format!("dates {} first", order.word()),
                None => "dates as found".into(),
            });
        }
        if self.numbers != before.numbers {
            said.push(match self.numbers {
                Some(Numbers::DecimalPoint) => "numbers as 1,234.56".into(),
                Some(Numbers::DecimalComma) => "numbers as 1.234,56".into(),
                None => "numbers as found".into(),
            });
        }
        said.join(", ")
    }

    /// The options asked of the sniffer, each after a comma, with the
    /// dates' `formats` where an order is asked.
    pub fn sniff_options(&self, formats: Option<&Formats>) -> String {
        let mut options = String::new();
        if let Some(delimiter) = self.delimiter {
            options.push_str(&format!(", delim = {}", string_literal(delimiter.text())));
        }
        if let Some(first_row) = self.first_row {
            options.push_str(&format!(", header = {}", first_row == FirstRow::Names));
        }
        if let Some(numbers) = self.numbers {
            if let Some(decimal) = numbers.decimal() {
                options.push_str(&format!(", decimal_separator = '{decimal}'"));
            }
            options.push_str(&format!(", thousands = '{}'", numbers.thousands()));
        }
        if let Some(formats) = formats {
            options.push_str(&format!(
                ", dateformat = {}, timestampformat = {}",
                string_literal(&formats.date),
                string_literal(&formats.timestamp)
            ));
        }
        options
    }

    /// The sniff of `file`, the first chunk, with these corrections.
    pub fn sniff_sql(&self, file: &str, formats: Option<&Formats>) -> String {
        csv::sniff_sql(file, &self.sniff_options(formats))
    }
}

impl Corrections {
    /// Every column read as the visitor said, each once.
    pub fn columns(&self) -> impl Iterator<Item = &String> {
        self.as_text
            .iter()
            .chain(&self.as_numbers)
            .chain(&self.as_dates)
    }
}

/// What the visitor reads a column as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnRead {
    Text,
    Numbers,
    Dates,
}

/// A date's and a timestamp's format, as `strptime` writes them.
#[derive(Debug, Clone, PartialEq)]
pub struct Formats {
    pub date: String,
    pub timestamp: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Day,
    Month,
    Year,
}

/// A format's day, month, and year specifiers: each one's part and its
/// bytes in the format, in the order written. None unless it has one of
/// each.
fn date_parts(format: &str) -> Option<[(Part, std::ops::Range<usize>); 3]> {
    let bytes = format.as_bytes();
    let mut found: Vec<(Part, std::ops::Range<usize>)> = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'%' {
            at += 1;
            continue;
        }
        let start = at;
        at += 1;
        // `%-d`: no padding.
        if bytes.get(at) == Some(&b'-') {
            at += 1;
        }
        let part = match bytes.get(at) {
            Some(b'd') => Some(Part::Day),
            Some(b'm' | b'b' | b'B') => Some(Part::Month),
            Some(b'Y' | b'y') => Some(Part::Year),
            _ => None,
        };
        at += 1;
        if let Some(part) = part
            && !found.iter().any(|(had, _)| *had == part)
        {
            found.push((part, start..at.min(bytes.len())));
        }
    }
    <[_; 3]>::try_from(found).ok()
}

/// Which part `format` reads first, where it has a day, a month, and a
/// year.
pub fn order_of(format: &str) -> Option<DateOrder> {
    let parts = date_parts(format)?.map(|(part, _)| part);
    DateOrder::ALL
        .into_iter()
        .find(|order| order.parts() == parts)
}

/// `format` with its day, month, and year in `order`, everything between
/// and after them kept: `%d/%m/%Y %H:%M` month first is `%m/%d/%Y %H:%M`.
/// None where it hasn't one of each.
pub fn reorder(format: &str, order: DateOrder) -> Option<String> {
    let slots = date_parts(format)?;
    let mut out = String::with_capacity(format.len());
    let mut at = 0;
    for (slot, wanted) in slots.iter().zip(order.parts()) {
        let (_, range) = slots.iter().find(|(part, _)| *part == wanted)?;
        out.push_str(&format[at..slot.1.start]);
        out.push_str(&format[range.clone()]);
        at = slot.1.end;
    }
    out.push_str(&format[at..]);
    Some(out)
}

/// The separators tried where the sniffer found no format to reorder.
const SEPARATORS: [char; 3] = ['/', '-', '.'];

/// A time after a date, where the sniffer found no timestamp to go by.
const TIME: &str = " %H:%M:%S";

/// The formats to ask the sniffer for dates in `order`, given the
/// `dialect` it answered without one: the formats it found, reordered (a
/// timestamp's from the date's where it found only that, and the other way
/// round); where it found neither, the order with each usual separator,
/// one sniff each ([`best`] picks).
pub fn date_candidates(dialect: &Dialect, order: DateOrder) -> Vec<Formats> {
    let date = dialect
        .date_format
        .as_deref()
        .and_then(|format| reorder(format, order));
    let timestamp = dialect
        .timestamp_format
        .as_deref()
        .and_then(|format| reorder(format, order));
    match (date, timestamp) {
        (Some(date), Some(timestamp)) => vec![Formats { date, timestamp }],
        (Some(date), None) => vec![Formats {
            timestamp: format!("{date}{TIME}"),
            date,
        }],
        (None, Some(timestamp)) => {
            // Its date is what it writes up to its last date part.
            let end = date_parts(&timestamp)
                .map(|parts| parts.map(|(_, range)| range.end))
                .and_then(|ends| ends.into_iter().max())
                .unwrap_or(timestamp.len());
            vec![Formats {
                date: timestamp[..end].to_owned(),
                timestamp,
            }]
        }
        (None, None) => SEPARATORS
            .into_iter()
            .map(|separator| {
                let [first, second, third] = order.parts().map(|part| match part {
                    Part::Day => "%d",
                    Part::Month => "%m",
                    Part::Year => "%Y",
                });
                let date = format!("{first}{separator}{second}{separator}{third}");
                Formats {
                    timestamp: format!("{date}{TIME}"),
                    date,
                }
            })
            .collect(),
    }
}

/// Whether `data_type` is a date or a timestamp.
fn is_time(data_type: &str) -> bool {
    data_type.starts_with("DATE") || data_type.starts_with("TIMESTAMP")
}

/// Which of the sniffer's answers, one a candidate, to keep: the one with
/// the most date and timestamp columns, the first of equals.
pub fn best(answers: &[Vec<ColumnInfo>]) -> usize {
    let dates = |columns: &Vec<ColumnInfo>| {
        columns
            .iter()
            .filter(|column| is_time(&column.data_type))
            .count()
    };
    let most = answers.iter().map(dates).max().unwrap_or(0);
    answers
        .iter()
        .position(|columns| dates(columns) == most)
        .unwrap_or(0)
}

/// A number type's family, as the guard casts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Number {
    Integer,
    Float,
}

fn number(data_type: &str) -> Option<Number> {
    const INTEGERS: &[&str] = &[
        "TINYINT",
        "SMALLINT",
        "INTEGER",
        "BIGINT",
        "HUGEINT",
        "UTINYINT",
        "USMALLINT",
        "UINTEGER",
        "UBIGINT",
        "UHUGEINT",
    ];
    if INTEGERS.contains(&data_type) {
        Some(Number::Integer)
    } else if matches!(data_type, "DOUBLE" | "FLOAT" | "REAL") || data_type.starts_with("DECIMAL") {
        Some(Number::Float)
    } else {
        None
    }
}

/// A value of zeros, as the opening says one: a zero, then digits, and
/// nothing else (`02134`, `007`). A lone `0`, a decimal, a sign, and an
/// exponent don't count.
pub const ZEROS: &str = "0[0-9]+";

/// A value the guard refuses in a number column: one that starts with a
/// zero, then a digit, whatever follows (`02134`, `01.5`, `01,234`), as
/// DuckDB's sniffer keeps such a value as text in the first chunk
/// (`docs/DECISIONS.md`, "Files and CSV", 2026-12-13). A lone `0`, `0.5`,
/// and a sign don't count. Read with `regexp_matches`, anchored.
pub const LEADING_ZERO: &str = "^0[0-9]";

/// What the guard's errors start with.
const GUARD: &str = "tycho-guard";

/// A date as the sniffer's own format writes it, year first (`2024-03-01`),
/// with what a cast reads and the format doesn't: a year of more digits
/// than four, one before year 1 as DuckDB writes it (`0044-03-15 (BC)`),
/// and the infinite dates' words. Matched whole and in any case, before the
/// cast, which reads a date and drops what follows it
/// (`2024-03-01 10:00:00`).
const ISO_DATE: &str = "[0-9]+-[0-9]+-[0-9]+( \\(BC\\))?|-?infinity";

/// The sniffer's format for a date written year first.
const ISO: &str = "%Y-%m-%d";

/// The words `strptime` reads under any format, and a CSV's date or time
/// then holds as 1900-01-01.
const STRPTIME_WORDS: &str = "'infinity', '-infinity', 'epoch'";

/// Whether `text`, a number's text with its marks out, is a whole number
/// past 64 bits that a `DOUBLE` would show with other digits than the file
/// writes: `99999999999999990001` is, and `100000000000000000000`, as many
/// programs write 1e20, isn't.
fn too_long(text: &str) -> String {
    let text = format!("trim({text})");
    format!(
        "length({text}) > 18 AND regexp_full_match({text}, '[+-]?[0-9]+') \
         AND TRY_CAST({text} AS BIGINT) IS NULL \
         AND rtrim(ltrim({text}, '+-0'), '0') <> \
         rtrim(replace(split_part(CAST(abs(TRY_CAST({text} AS DOUBLE)) AS VARCHAR), 'e', 1), '.', ''), '0')"
    )
}

/// Why a chunk made a column text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// A value starts with a zero, then a digit, in a number column.
    Zeros,
    /// A whole number is too long for a number to keep its digits.
    Long,
    /// Its type can't hold a value.
    Value,
}

impl Why {
    const ALL: [Self; 3] = [Self::Zeros, Self::Long, Self::Value];

    /// As the guard's error writes it.
    pub fn word(self) -> &'static str {
        match self {
            Self::Zeros => "zeros",
            Self::Long => "long",
            Self::Value => "value",
        }
    }
}

/// What the guard found in a chunk: the column a value doesn't fit, the
/// file's index, which is text from there, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Misfit {
    pub column: usize,
    pub why: Why,
}

/// The guard's misfit in DuckDB's error, if it's one: its first line,
/// `Invalid Input Error: tycho-guard zeros 3`. Only there: a CSV's error
/// quotes the file's line after its first, and a cell can hold the
/// guard's words.
pub fn misfit(message: &str) -> Option<Misfit> {
    let first = message.lines().next()?;
    let rest = first.strip_prefix(GUARD).or_else(|| {
        first
            .split_once(": ")
            .and_then(|(_, rest)| rest.strip_prefix(GUARD))
    })?;
    let mut words = rest.split_whitespace();
    let kind = words.next()?;
    let digits: String = words
        .next()?
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let column = digits.parse().ok()?;
    let why = Why::ALL.into_iter().find(|why| why.word() == kind)?;
    Some(Misfit { column, why })
}

/// Makes the column a failed chunk names text in `columns`, so the chunk
/// goes again: the guard's misfit, or DuckDB's own conversion error (a date
/// its format doesn't read). None where the error names no column that
/// isn't text already: widening can't help.
pub fn widen(columns: &mut [ColumnInfo], message: &str) -> Option<Misfit> {
    let found = misfit(message).or_else(|| {
        let name = csv::conversion_column(message)?;
        Some(Misfit {
            column: columns.iter().position(|column| column.name == name)?,
            why: Why::Value,
        })
    })?;
    let column = columns
        .get_mut(found.column)
        .filter(|column| column.data_type != "VARCHAR")?;
    column.data_type = "VARCHAR".into();
    Some(found)
}

/// A text column whose values are all digits, one at least starting with
/// zeros: the sniffer kept it as text, and the opening says so.
#[derive(Debug, Clone, PartialEq)]
pub struct Zeros {
    pub column: String,
    /// Its first value that starts with zeros.
    pub example: String,
}

/// A number column holding a whole number too long for it to keep its
/// digits: read as text, and the opening says so.
#[derive(Debug, Clone, PartialEq)]
pub struct Long {
    pub column: String,
    /// Its first value that long.
    pub example: String,
}

/// A date column whose every value in the first chunk reads day first and
/// month first.
#[derive(Debug, Clone, PartialEq)]
pub struct BothWays {
    pub column: String,
    /// Its first value, as the file writes it.
    pub example: String,
    /// The order the sniffer chose.
    pub read: DateOrder,
}

/// The file's first date or timestamp column's first value, as the file
/// writes it, for the facts' "Dates" row.
#[derive(Debug, Clone, PartialEq)]
pub struct FirstDate {
    /// None where the column has no value in the first chunk.
    pub example: Option<String>,
    /// The order its format reads; none where the format has no day,
    /// month, and year to order.
    pub order: Option<DateOrder>,
}

/// What the opening says of the first chunk.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Opening {
    pub zeros: Vec<Zeros>,
    pub long: Vec<Long>,
    pub dates: Vec<BothWays>,
    /// None in a file with no date column.
    pub first_date: Option<FirstDate>,
}

/// A line of the opening's log entry, with its button: the column's name
/// as the file has it, which the page sets in the commands' face before
/// the words.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Said {
    pub column: String,
    pub text: String,
    pub button: &'static str,
    /// What the button opens the editor with: `numbers` (the column added
    /// to "Read as numbers") or `dates`.
    pub action: &'static str,
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// `example`, a date written day or month first, as its day and month in
/// words: `03/10/2026` read day first is "3 October". None where its first
/// two parts aren't a day and a month.
fn day_and_month(example: &str, read: DateOrder) -> Option<String> {
    let mut parts = example
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty());
    let (first, second) = (parts.next()?, parts.next()?);
    let (day, month) = match read {
        DateOrder::Day => (first, second),
        DateOrder::Month => (second, first),
        DateOrder::Year => return None,
    };
    let day = day
        .parse::<u32>()
        .ok()
        .filter(|day| (1..=31).contains(day))?;
    let month = match month.parse::<usize>() {
        Ok(month) => (*MONTHS.get(month.checked_sub(1)?)?).to_owned(),
        Err(_) if month.chars().all(|c| c.is_ascii_alphabetic()) => month.to_owned(),
        Err(_) => return None,
    };
    Some(format!("{day} {month}"))
}

impl Opening {
    /// The opening's entry's lines: each column of leading zeros, each of
    /// whole numbers too long for a number, then each date column both
    /// orders read (Read 5 and "Dates, decided").
    pub fn said(&self) -> Vec<Said> {
        let zeros = self.zeros.iter().map(|zeros| Said {
            column: zeros.column.clone(),
            text: format!(
                "is read as text: its values start with zeros ({}).",
                crate::command::said(zeros.example.trim())
            ),
            button: "Read it as numbers…",
            action: "numbers",
        });
        let long = self.long.iter().map(|long| Said {
            column: long.column.clone(),
            text: format!(
                "is read as text: its whole numbers are too long for a number to keep every digit ({}).",
                crate::command::said(long.example.trim())
            ),
            button: "Read it as numbers…",
            action: "numbers",
        });
        let dates = self.dates.iter().map(|date| {
            let (read, other) = match date.read {
                DateOrder::Month => ("month", "day"),
                _ => ("day", "month"),
            };
            let spoken = day_and_month(&date.example, date.read)
                .map(|spoken| format!("{} is {spoken}", crate::command::said(&date.example)))
                .unwrap_or_else(|| format!("{} is its first value", crate::command::said(&date.example)));
            Said {
                column: date.column.clone(),
                text: format!(
                    "was read {read} first: {spoken}. Every date in the first rows also reads {other} first."
                ),
                button: "Read it differently…",
                action: "dates",
            }
        });
        zeros.chain(long).chain(dates).collect()
    }
}

/// A column a chunk made text.
#[derive(Debug, Clone, PartialEq)]
pub struct Widened {
    pub column: String,
    /// The type it had.
    pub was: String,
    /// The file's rows before the chunk that widened it.
    pub rows: u64,
    pub why: Why,
}

impl Widened {
    /// What the log's entry says of it: its words and its reply.
    pub fn said(&self) -> (String, String) {
        let place = if self.rows == 0 {
            "in the first rows".to_owned()
        } else {
            format!("after row {}", crate::dataset::format_count(self.rows))
        };
        let why = match self.why {
            Why::Zeros => format!("A value {place} starts with zeros."),
            Why::Long => {
                format!("A whole number {place} is too long for a number to keep every digit.")
            }
            Why::Value => format!("A value {place} isn't a {}.", self.was),
        };
        (
            format!("{} is shown as text", crate::command::said(&self.column)),
            why,
        )
    }

    /// The file's note: the entry's words in one line.
    pub fn note(&self) -> String {
        let (head, why) = self.said();
        let mut why = why.chars();
        let first = why.next().map(|c| c.to_ascii_lowercase());
        format!("{head}: {}{}", first.unwrap_or(' '), why.as_str())
    }
}

/// What a column's values are read as, in a read's words: "text",
/// "numbers", "dates".
fn holds(data_type: &str) -> String {
    if data_type == "VARCHAR" {
        "text".into()
    } else if number(data_type).is_some() {
        "numbers".into()
    } else if is_time(data_type) {
        "dates".into()
    } else {
        data_type.to_lowercase()
    }
}

/// Each column a read again read as another type: "order_id is text".
pub fn retyped(before: &[ColumnInfo], after: &[ColumnInfo]) -> Vec<String> {
    after
        .iter()
        .filter_map(|column| {
            let was = before.iter().find(|was| was.name == column.name)?;
            (holds(&was.data_type) != holds(&column.data_type)).then(|| {
                format!(
                    "{} is {}",
                    crate::command::said(&column.name),
                    holds(&column.data_type)
                )
            })
        })
        .collect()
}

/// What a view lost to a read again, as its entry says it: a filter that
/// no longer writes over its column, a number format its type can't hold.
#[derive(Debug, Clone, PartialEq)]
pub enum Lost {
    /// The filter as its command writes it (`order_id > 48220`), and the
    /// type its column had.
    Filter {
        written: String,
        was: String,
    },
    Format {
        column: String,
    },
    /// A grouping, a pivot, or a group's rows the new types can't write:
    /// the view is kept, showing this error.
    View {
        why: String,
    },
}

/// A read again's lines in its log entry, beside its rows: the columns
/// read as another type, what each view lost (`None`: the view it was
/// asked in), and how far a stopped read got.
pub fn read_lines(
    retyped: &[String],
    lost: &[(Option<String>, Vec<Lost>)],
    stopped: Option<u64>,
) -> Vec<String> {
    let mut lines = Vec::new();
    lines.push(if retyped.is_empty() {
        "Read again: every column is the type it was.".to_owned()
    } else {
        format!("Read again: {}.", retyped.join(", "))
    });
    for (view, lost) in lost {
        let place = match view {
            Some(view) => format!("Dropped in {}", crate::command::said(view)),
            None => "Dropped".to_owned(),
        };
        for lost in lost {
            lines.push(match lost {
                Lost::View { why } => format!(
                    "{} is kept, showing its error: {}.",
                    view.as_deref()
                        .map_or_else(|| "This view".to_owned(), crate::command::said),
                    why.trim_end_matches('.')
                ),
                Lost::Filter { written, was } => format!(
                    "{place}: the filter {written}, which compared {}.",
                    holds(was)
                ),
                Lost::Format { column } => {
                    format!(
                        "{place}: the number format of {}.",
                        crate::command::said(column)
                    )
                }
            });
        }
    }
    if let Some(rows) = stopped {
        lines.push(format!(
            "Stopped after row {}.",
            crate::dataset::format_count(rows)
        ));
    }
    lines
}

/// The notice after the visitor's Stop of a read again: "Stopped reading
/// after row 412,300. The rows before it are shown, order_id as text."
pub fn stopped_notice(rows: u64, retyped: &[String]) -> String {
    let rows = crate::dataset::format_count(rows);
    let shown = match retyped {
        [] => String::new(),
        retyped => format!(
            ", {}",
            retyped
                .iter()
                // The last " is ": a name may hold one.
                .map(|column| match column.rsplit_once(" is ") {
                    Some((name, holds)) => format!("{name} as {holds}"),
                    None => column.clone(),
                })
                .collect::<Vec<_>>()
                .join(", ")
        ),
    };
    format!("Stopped reading after row {rows}. The rows before it are shown{shown}.")
}

/// The stopped read's button: the same reading, from the start.
pub const READ_WHOLE: &str = "Read the whole file";

/// The reply of a read's step whose read another correction replaced.
pub const REPLACED: &str = "Not read: the next read took its place.";

/// The bar's answer as a read again begins, and the haze's line.
pub fn reading_again(file: &str) -> String {
    format!("Reading {} again…", crate::command::said(file))
}

/// A read refused because the file isn't the one opened.
pub fn changed_refusal(file: &str) -> String {
    format!(
        "{} changed since it was opened, so it isn't read again: open it as it is now.",
        crate::command::said(file)
    )
}

/// A row of the facts of how a file was read, in the menu under its name.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Fact {
    pub label: String,
    pub value: String,
}

/// How a file was read, as the menu under its name says it (Read 1 and 7).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Facts {
    pub rows: Vec<Fact>,
    pub foot: String,
}

impl Facts {
    /// With a compressed file's row, after what it was read as.
    pub fn with_compressed(mut self, compressed: Fact) -> Self {
        let at = usize::from(self.rows.first().is_some_and(|row| row.label == READ_AS));
        self.rows.insert(at, compressed);
        self
    }
}

/// The label of a JSON Lines file's first fact.
pub const READ_AS: &str = "Read as";

/// What follows a fact the visitor set.
const BY_YOU: &str = " · by you";

/// How a CSV is read now, as "Read it differently…" holds it (Read 2):
/// each setting the sniffer's or the visitor's, and the columns the
/// visitor read as text or as numbers. The page sends it back, changed, to
/// `crate::command::read_editor_line`, which writes what changed.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// None: one the editor can't name, the sniffer's.
    pub delimiter: Option<Delimiter>,
    pub first_row: FirstRow,
    /// None: no column reads as a date, and none was asked.
    pub dates: Option<DateOrder>,
    /// None: as found.
    pub numbers: Option<Numbers>,
    #[serde(default)]
    pub as_text: Vec<String>,
    #[serde(default)]
    pub as_numbers: Vec<String>,
}

/// A column the editor can put on a list: the sniffer kept it as text
/// ("Read as numbers"), or read it as another type ("Read as text").
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EditorColumn {
    pub name: String,
    /// The sniffer read it as text: offered by "Read as numbers", never
    /// "Read as text".
    pub text: bool,
    /// Its badge, the file's column as it is now (`crate::table::type_name`):
    /// `number`, `text`, `time`, or `boolean`. The holder fills it in;
    /// `text` until then.
    pub kind: &'static str,
}

/// What "Read it differently…" draws (Read 2, 3, and 8, "Every column,
/// decided"): the reading now, the columns, and its words.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Editor {
    /// "Read orders-october.csv with".
    pub title: String,
    pub settings: Settings,
    pub columns: Vec<EditorColumn>,
    /// Under each field.
    pub dates_hint: String,
    pub numbers_hint: String,
    pub text_hint: String,
    pub as_numbers_hint: String,
    /// Under the columns' fields while a new delimiter or first row is
    /// chosen, which keeps them still.
    pub anew_columns: String,
    /// The foot: what reading again costs, and when a new delimiter or
    /// first row is chosen, what opening the file anew closes.
    pub cost: String,
    pub anew_delimiter: String,
    pub anew_first_row: String,
}

/// `example`, read month first, as a month and its day: "March 10".
fn month_and_day(example: &str) -> Option<String> {
    let spoken = day_and_month(example, DateOrder::Month)?;
    let (day, month) = spoken.split_once(' ')?;
    Some(format!("{month} {day}"))
}

/// How a CSV is read: the visitor's corrections, and the sniffer's answer
/// with them asked.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub corrections: Corrections,
    /// The sniffer's dialect, the numbers' marks added.
    pub dialect: Dialect,
    /// The sniffer's columns, before a column's type is written over them;
    /// a number column the opening found too long for one is text here
    /// ([`Reading::opening`]).
    pub sniffed: Vec<ColumnInfo>,
    /// The type each column read as numbers takes, by name
    /// ([`Reading::numbers_sql`]).
    number_types: Vec<(String, String)>,
    /// Whether the file may hold a quoted empty field (`""`): set by the
    /// scan of its records as it's read, so it is known once the load ends
    /// ([`Reading::copied`]).
    pub quoted_empty: Rc<Cell<bool>>,
}

/// `read_csv` as the copied SQL calls it ([`Reading::copied`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Copied {
    pub options: String,
    /// What is selected of it, where that isn't every column as it is.
    pub star: Option<String>,
}

impl Reading {
    /// The sniffer's `dialect` and `sniffed` columns, asked with
    /// `corrections`.
    pub fn new(corrections: Corrections, mut dialect: Dialect, sniffed: Vec<ColumnInfo>) -> Self {
        dialect.decimal_separator = corrections.numbers.and_then(Numbers::decimal);
        dialect.thousands = corrections.numbers.map(Numbers::thousands);
        Self {
            corrections,
            dialect,
            sniffed,
            number_types: Vec::new(),
            quoted_empty: Rc::default(),
        }
    }

    /// From the answer of [`Corrections::sniff_sql`].
    pub fn from_sniff(corrections: Corrections, result: &QueryResult) -> Result<Self, String> {
        let (dialect, sniffed) = Dialect::from_sniff(result)?;
        Ok(Self::new(corrections, dialect, sniffed))
    }

    /// The columns as every chunk reads them at first: the sniffer's, a
    /// column read as text `VARCHAR`, and one read as numbers the type its
    /// first chunk's values take (`DOUBLE` until [`Reading::take_numbers`]).
    /// A correction naming no column of the file, or a column read as
    /// numbers that the sniffer no longer keeps as text, changes nothing.
    pub fn columns(&self) -> Vec<ColumnInfo> {
        self.sniffed
            .iter()
            .map(|column| {
                let data_type = if self.corrections.as_text.contains(&column.name) {
                    "VARCHAR"
                } else if self.asked_as_numbers(column) {
                    self.number_types
                        .iter()
                        .find(|(name, _)| *name == column.name)
                        .map_or("DOUBLE", |(_, data_type)| data_type.as_str())
                } else {
                    column.data_type.as_str()
                };
                ColumnInfo::new(column.name.clone(), data_type)
            })
            .collect()
    }

    fn asked_as_numbers(&self, column: &ColumnInfo) -> bool {
        column.data_type == "VARCHAR" && self.corrections.as_numbers.contains(&column.name)
    }

    /// `read_csv`'s options for a chunk with `columns` (these, or these
    /// widened since).
    pub fn read_options(&self, columns: &[ColumnInfo], first: bool) -> String {
        self.dialect.read_options(columns, first)
    }

    /// `column`'s text with the thousands' marks out, where the visitor
    /// set the numbers' marks.
    fn unmarked(&self, column: &str) -> String {
        match self.corrections.numbers {
            Some(numbers) => format!("replace({column}, '{}', '')", numbers.thousands()),
            None => column.to_owned(),
        }
    }

    /// One read of the first chunk, `file`, for the type each column read
    /// as numbers takes: whether its every value is a whole number a
    /// `BIGINT` holds, one column each, `n0`, `n1`, …. None where no column
    /// is read as numbers.
    pub fn numbers_sql(&self, file: &str) -> Option<String> {
        let tests: Vec<String> = self
            .sniffed
            .iter()
            .filter(|column| self.asked_as_numbers(column))
            .enumerate()
            .map(|(index, column)| {
                let text = format!("trim({})", self.unmarked(&quote_identifier(&column.name)));
                format!(
                    "bool_and(regexp_full_match({text}, '[+-]?[0-9]+') AND TRY_CAST({text} AS BIGINT) IS NOT NULL) AS n{index}"
                )
            })
            .collect();
        (!tests.is_empty()).then(|| {
            format!(
                "SELECT {} FROM read_csv({}, {})",
                tests.join(", "),
                string_literal(file),
                self.read_options(&self.all_text(), true)
            )
        })
    }

    /// The file's columns, every one text: how the reads of the first
    /// chunk beside the sniff read it. The sniffer's types come from its
    /// sample, and the first chunk holds more rows than that: read with
    /// them, a value that doesn't fit further down would fail the open
    /// before chunk 0's own `CREATE` could widen its column.
    fn all_text(&self) -> Vec<ColumnInfo> {
        self.sniffed
            .iter()
            .map(|column| ColumnInfo::new(column.name.clone(), "VARCHAR"))
            .collect()
    }

    /// Reads [`Reading::numbers_sql`]'s answer: `BIGINT` where every value
    /// is a whole number (or there is none), else `DOUBLE`.
    pub fn take_numbers(&mut self, result: &QueryResult) -> Result<(), String> {
        let names: Vec<String> = self
            .sniffed
            .iter()
            .filter(|column| self.asked_as_numbers(column))
            .map(|column| column.name.clone())
            .collect();
        let mut types = Vec::with_capacity(names.len());
        for (index, name) in names.into_iter().enumerate() {
            let whole = !matches!(
                result.value(0, column(result, &format!("n{index}"))?),
                Some(Value::Bool(false))
            );
            types.push((name, if whole { "BIGINT" } else { "DOUBLE" }.to_owned()));
        }
        self.number_types = types;
        Ok(())
    }

    /// The text columns the opening tests for zeros: the sniffer's own,
    /// never one the visitor read as text.
    fn zero_columns(&self) -> Vec<String> {
        self.columns()
            .into_iter()
            .filter(|column| {
                column.data_type == "VARCHAR" && !self.corrections.as_text.contains(&column.name)
            })
            .map(|column| column.name)
            .collect()
    }

    /// The date and timestamp columns the opening tests for both orders,
    /// each with the order the sniffer chose and its format the other way
    /// round. None once the visitor has said the order, or where the format
    /// is year first.
    fn date_columns(&self) -> Vec<(String, DateOrder, String)> {
        if self.corrections.dates.is_some() {
            return Vec::new();
        }
        self.columns()
            .into_iter()
            .filter_map(|column| {
                let format = if column.data_type == "DATE" {
                    self.dialect.date_format.as_deref()
                } else if column.data_type.starts_with("TIMESTAMP") {
                    self.dialect.timestamp_format.as_deref()
                } else {
                    None
                }?;
                let (read, other) = match order_of(format)? {
                    DateOrder::Day => (DateOrder::Day, DateOrder::Month),
                    DateOrder::Month => (DateOrder::Month, DateOrder::Day),
                    DateOrder::Year => return None,
                };
                Some((column.name, read, reorder(format, other)?))
            })
            .collect()
    }

    /// The date or timestamp column the facts quote, with the order its
    /// format reads (year first where the sniffer names no format, ISO
    /// 8601): the first read in the order the visitor asked, else the
    /// first.
    fn first_date_column(&self) -> Option<(String, Option<DateOrder>)> {
        let dates: Vec<(String, Option<DateOrder>)> = self
            .columns()
            .into_iter()
            .filter_map(|column| {
                let format = if column.data_type == "DATE" {
                    &self.dialect.date_format
                } else if column.data_type.starts_with("TIMESTAMP") {
                    &self.dialect.timestamp_format
                } else {
                    return None;
                };
                let order = match format.as_deref() {
                    Some(format) => order_of(format),
                    None => Some(DateOrder::Year),
                };
                Some((column.name, order))
            })
            .collect();
        let asked = self.corrections.dates;
        dates
            .iter()
            .find(|(_, order)| asked.is_some() && *order == asked)
            .or(dates.first())
            .cloned()
    }

    /// The number columns the opening tests for whole numbers too long for
    /// one: the sniffer's, but one the visitor read as text.
    fn long_columns(&self) -> Vec<String> {
        self.sniffed
            .iter()
            .filter(|column| {
                number(&column.data_type) == Some(Number::Float)
                    && !self.corrections.as_text.contains(&column.name)
            })
            .map(|column| column.name.clone())
            .collect()
    }

    /// One read of the first chunk, `file`, for what the opening says:
    /// for each text column, whether its values are all digits (`z0_digits`)
    /// and its first that starts with zeros (`z0`); for each `DOUBLE`
    /// column, its first whole number too long for it (`l0`); for each date
    /// column, whether every value also reads in the other order (`d0_both`)
    /// and its first value as written (`d0`); and the first date column's first
    /// value as written (`e`), where it isn't one of those. None with no
    /// column to test.
    pub fn opening_sql(&self, file: &str) -> Option<String> {
        let zeros = self.zero_columns();
        let long = self.long_columns();
        let dates = self.date_columns();
        let example = self
            .first_date_column()
            .map(|(name, _)| name)
            .filter(|name| !dates.iter().any(|(tested, ..)| tested == name));
        if zeros.is_empty() && long.is_empty() && dates.is_empty() && example.is_none() {
            return None;
        }
        let mut tests = Vec::with_capacity(2 * (zeros.len() + dates.len()) + long.len());
        for (index, name) in zeros.iter().enumerate() {
            let column = quote_identifier(name);
            tests.push(format!(
                "bool_and(regexp_full_match(trim({column}), '[0-9]+')) AS z{index}_digits"
            ));
            tests.push(format!(
                "first({column}) FILTER (WHERE regexp_full_match(trim({column}), '{ZEROS}')) AS z{index}"
            ));
        }
        for (index, name) in long.iter().enumerate() {
            let column = quote_identifier(name);
            tests.push(format!(
                "first({column}) FILTER (WHERE {}) AS l{index}",
                too_long(&self.unmarked(&column))
            ));
        }
        for (index, (name, _, other)) in dates.iter().enumerate() {
            let column = quote_identifier(name);
            tests.push(format!(
                "bool_and(try_strptime({column}, {}) IS NOT NULL) FILTER (WHERE {column} IS NOT NULL) AS d{index}_both",
                string_literal(other)
            ));
            tests.push(format!(
                "first({column}) FILTER (WHERE {column} IS NOT NULL) AS d{index}"
            ));
        }
        if let Some(name) = &example {
            let column = quote_identifier(name);
            tests.push(format!(
                "first({column}) FILTER (WHERE {column} IS NOT NULL) AS e"
            ));
        }
        // Every column as the file writes it: the dates for their
        // text, the rest so no value fails the read ([`Reading::all_text`]).
        Some(format!(
            "SELECT {} FROM read_csv({}, {})",
            tests.join(", "),
            string_literal(file),
            self.read_options(&self.all_text(), true)
        ))
    }

    /// Reads [`Reading::opening_sql`]'s answer. A column of whole numbers too
    /// long for a number is text from here on, as one the sniffer kept as
    /// text, so [`Reading::numbers_sql`] is asked after it; one the visitor
    /// read as numbers stays as asked, and isn't said.
    pub fn opening(&mut self, result: &QueryResult) -> Result<Opening, String> {
        let truth = |name: String| -> Result<bool, String> {
            Ok(matches!(
                result.value(0, column(result, &name)?),
                Some(Value::Bool(true))
            ))
        };
        let example = |name: String| -> Result<Option<String>, String> {
            Ok(match result.value(0, column(result, &name)?) {
                Some(Value::Str(text)) => Some(text.to_owned()),
                _ => None,
            })
        };
        let mut opening = Opening::default();
        for (index, name) in self.zero_columns().into_iter().enumerate() {
            if truth(format!("z{index}_digits"))?
                && let Some(example) = example(format!("z{index}"))?
            {
                opening.zeros.push(Zeros {
                    column: name,
                    example,
                });
            }
        }
        let dates = self.date_columns();
        if let Some((first, order)) = self.first_date_column() {
            let asked = match dates.iter().position(|(name, ..)| *name == first) {
                Some(index) => format!("d{index}"),
                None => "e".to_owned(),
            };
            opening.first_date = Some(FirstDate {
                example: example(asked)?,
                order,
            });
        }
        for (index, (name, read, _)) in dates.into_iter().enumerate() {
            if truth(format!("d{index}_both"))?
                && let Some(example) = example(format!("d{index}"))?
            {
                opening.dates.push(BothWays {
                    column: name,
                    example,
                    read,
                });
            }
        }
        let mut long = Vec::new();
        for (index, name) in self.long_columns().into_iter().enumerate() {
            if let Some(example) = example(format!("l{index}"))? {
                long.push(Long {
                    column: name,
                    example,
                });
            }
        }
        for column in &mut self.sniffed {
            if long.iter().any(|long| long.column == column.name) {
                column.data_type = "VARCHAR".into();
            }
        }
        long.retain(|long| !self.corrections.as_numbers.contains(&long.column));
        opening.long = long;
        Ok(opening)
    }

    /// How the file was read, for the menu under its name: what the
    /// sniffer chose and what the visitor set ("by you"), the columns of
    /// leading zeros the `opening` found, each column a later chunk
    /// `widened` with its row, and how far a read that stopped got
    /// (`stopped`, its rows).
    pub fn facts(&self, opening: &Opening, widened: &[Widened], stopped: Option<u64>) -> Facts {
        use crate::dataset::format_count;

        let corrections = &self.corrections;
        let by_you = |value: String, set: bool| {
            if set {
                format!("{value}{BY_YOU}")
            } else {
                value
            }
        };
        let list = |names: Vec<&str>| {
            if names.is_empty() {
                "No column".to_owned()
            } else {
                names.join(", ")
            }
        };
        let delimiter = match self.dialect.delimiter.as_str() {
            "," => "Comma".to_owned(),
            ";" => "Semicolon".to_owned(),
            "\t" => "Tab".to_owned(),
            "|" => "Pipe".to_owned(),
            other => format!("\"{other}\""),
        };
        let first_row = if self.dialect.header {
            "Column names"
        } else {
            "Data"
        };
        let order = |order: DateOrder| match order {
            DateOrder::Day => "Day first",
            DateOrder::Month => "Month first",
            DateOrder::Year => "Year first",
        };
        // The order is the quoted column's own; where the visitor asked
        // one that no column reads in, that is said.
        let found = opening.first_date.as_ref().map(|date| {
            let quoted = date
                .example
                .as_ref()
                .map(|example| format!(" ({example})"))
                .unwrap_or_default();
            match (date.order, &date.example) {
                (Some(read), _) => format!("{}{quoted}", order(read)),
                (None, Some(example)) => example.clone(),
                (None, None) => "As found".to_owned(),
            }
        });
        let read_as_asked = opening
            .first_date
            .as_ref()
            .is_some_and(|date| date.order == corrections.dates);
        let dates = match (found, corrections.dates) {
            (Some(found), None) => found,
            (Some(found), Some(_)) if read_as_asked => found,
            (Some(found), Some(asked)) => {
                format!(
                    "{} asked, and no column reads that way: {found}",
                    order(asked)
                )
            }
            (None, Some(asked)) => format!("{}, and no column reads as a date", order(asked)),
            (None, None) => "No date column".to_owned(),
        };
        let numbers = match corrections.numbers {
            None => "As found (1234.56)",
            Some(Numbers::DecimalPoint) => "1,234.56",
            Some(Numbers::DecimalComma) => "1.234,56",
        };
        let fact = |label: &str, value: String| Fact {
            label: label.to_owned(),
            value,
        };
        let mut rows = vec![
            fact(
                "Delimiter",
                by_you(delimiter, corrections.delimiter.is_some()),
            ),
            fact(
                "First row",
                by_you(first_row.to_owned(), corrections.first_row.is_some()),
            ),
            fact("Dates", by_you(dates, corrections.dates.is_some())),
            fact(
                "Numbers",
                by_you(numbers.to_owned(), corrections.numbers.is_some()),
            ),
        ];
        if !opening.zeros.is_empty() {
            rows.push(fact(
                "Text, its values start with zeros",
                list(
                    opening
                        .zeros
                        .iter()
                        .map(|zeros| zeros.column.as_str())
                        .collect(),
                ),
            ));
        }
        if !opening.long.is_empty() {
            rows.push(fact(
                "Text, its whole numbers are too long",
                list(
                    opening
                        .long
                        .iter()
                        .map(|long| long.column.as_str())
                        .collect(),
                ),
            ));
        }
        let (as_text, as_numbers) = self.honored();
        let set_a_column = !as_text.is_empty() || !as_numbers.is_empty();
        rows.push(fact("Read as text by you", list(as_text)));
        if !as_numbers.is_empty() {
            rows.push(fact("Read as numbers by you", list(as_numbers)));
        }
        // Columns a chunk widened, those of one chunk in one row.
        let mut places: Vec<u64> = widened.iter().map(|widened| widened.rows).collect();
        places.sort_unstable();
        places.dedup();
        for place in places {
            rows.push(fact(
                &format!("Text from row {} on", format_count(place + 1)),
                list(
                    widened
                        .iter()
                        .filter(|widened| widened.rows == place)
                        .map(|widened| widened.column.as_str())
                        .collect(),
                ),
            ));
        }
        if let Some(read) = stopped {
            rows.push(fact(
                "Read",
                format!("The first {} rows · stopped", format_count(read)),
            ));
        }
        let set = set_a_column
            || corrections.delimiter.is_some()
            || corrections.first_row.is_some()
            || corrections.dates.is_some()
            || corrections.numbers.is_some();
        Facts {
            rows,
            foot: if set {
                "Chosen from the file's first rows, but where it says by you. Each column's type is in the column list."
            } else {
                "Chosen from the file's first rows. Each column's type is in the column list."
            }
            .to_owned(),
        }
    }

    /// The columns read as text and as numbers by the visitor, in the
    /// file's order: only the corrections the file's columns take.
    fn honored(&self) -> (Vec<&str>, Vec<&str>) {
        let named = |asked: &[String], honored: &dyn Fn(&ColumnInfo) -> bool| -> Vec<&str> {
            self.sniffed
                .iter()
                .filter(|column| asked.contains(&column.name) && honored(column))
                .map(|column| column.name.as_str())
                .collect()
        };
        (
            named(&self.corrections.as_text, &|_| true),
            named(&self.corrections.as_numbers, &|column| {
                self.asked_as_numbers(column)
            }),
        )
    }

    /// What "Read it differently…" draws for `file`, of `bytes`, with
    /// `views` open over it: the reading now (the order of the dates the
    /// one asked, else the first date column's), the sniffer's columns,
    /// and the words under each field and in the foot (Read 2, "Every
    /// column, decided").
    pub fn editor(
        &self,
        opening: &Opening,
        file: &str,
        bytes: Option<u64>,
        views: usize,
    ) -> Editor {
        let (as_text, as_numbers) = self.honored();
        let settings = Settings {
            delimiter: Delimiter::ALL
                .into_iter()
                .find(|delimiter| delimiter.text() == self.dialect.delimiter),
            first_row: if self.dialect.header {
                FirstRow::Names
            } else {
                FirstRow::Data
            },
            dates: self
                .corrections
                .dates
                .or_else(|| opening.first_date.as_ref().and_then(|date| date.order)),
            numbers: self.corrections.numbers,
            as_text: as_text.into_iter().map(str::to_owned).collect(),
            as_numbers: as_numbers.into_iter().map(str::to_owned).collect(),
        };
        // The file's own date where it reads both ways, else the boards'.
        let example = opening
            .first_date
            .as_ref()
            .and_then(|date| date.example.as_deref())
            .and_then(|example| {
                Some((
                    example,
                    day_and_month(example, DateOrder::Day)?,
                    month_and_day(example)?,
                ))
            });
        let dates_hint = match example {
            Some((example, day, month)) => {
                format!("Day first reads {example} as {day}; month first, as {month}.")
            }
            None => "Day first reads 03/10/2026 as 3 October; month first, as March 10.".into(),
        };
        let as_numbers_hint = match opening.zeros.first() {
            Some(zeros) => {
                let example = zeros.example.trim();
                let number = example.trim_start_matches('0');
                format!(
                    "{} is text: its values start with zeros ({example}). As numbers, {example} is {}.",
                    zeros.column,
                    if number.is_empty() { "0" } else { number }
                )
            }
            None => "For a column of numbers Tycho kept as text.".into(),
        };
        let all = match bytes {
            Some(bytes) => format!("Reads all {} again", crate::remote::mb(bytes)),
            None => "Reads the whole file again".into(),
        };
        let closes = if views > 1 {
            format!("so the file opens anew: its {views} views close and the log starts again.")
        } else {
            "so the file opens anew and the log starts again.".into()
        };
        Editor {
            title: format!("Read {file} with"),
            settings,
            columns: self
                .sniffed
                .iter()
                .map(|column| EditorColumn {
                    name: column.name.clone(),
                    text: column.data_type == "VARCHAR",
                    kind: "text",
                })
                .collect(),
            dates_hint,
            numbers_hint: "As found reads 12,5 and 1,234.56 as text. 1.234,56 is common where the delimiter is a semicolon.".into(),
            text_hint: "Text keeps a value as it was written.".into(),
            as_numbers_hint,
            anew_columns: "A new delimiter or first row makes new columns: read a column as text or numbers after it.".into(),
            cost: format!("{all}, about as long as it took to open. The rows come back when it ends."),
            anew_delimiter: format!("{all}. A new delimiter makes new columns, {closes}"),
            anew_first_row: format!("{all}. The first row read another way makes new columns, {closes}"),
        }
    }

    /// Whether `column`, a number's, is held to what a number keeps of its
    /// text: every one but one the visitor read as numbers. That correction
    /// is honored only where the sniffer kept the column as text
    /// (`asked_as_numbers`): a stale one, on a column it now reads as a
    /// number, leaves the guard on.
    fn held(&self, column: &ColumnInfo) -> bool {
        !self
            .sniffed
            .iter()
            .any(|sniffed| sniffed.name == column.name && self.asked_as_numbers(sniffed))
    }

    /// `column`'s text as its number, `read_csv`'s rule for the marks: a
    /// cast reads a number as it does with none set; with them, `read_csv`
    /// drops the thousands' mark wherever it stands and takes the decimal
    /// comma for a float (`just tycho read-check` compares the two on a
    /// table of values).
    fn number_text(&self, column: &ColumnInfo) -> String {
        let text = self.unmarked(&quote_identifier(&column.name));
        if self.corrections.numbers == Some(Numbers::DecimalComma)
            && number(&column.data_type) == Some(Number::Float)
        {
            format!("replace({text}, ',', '.')")
        } else {
            text
        }
    }

    /// `column`'s text as its type, NULL where that can't hold it: as
    /// `read_csv` reads it, but for what that reads as another value with no
    /// error. A date written year first is cast, so an infinite one, one
    /// before year 1, and one past 9999 are themselves; a date or a time in
    /// another format is `strptime`'s, but for the words it reads as 1900; a
    /// zoned time that can't be read is a misfit.
    fn typed(&self, column: &ColumnInfo) -> String {
        let name = quote_identifier(&column.name);
        let data_type = column.data_type.as_str();
        let cast = |text: &str| format!("TRY_CAST({text} AS {data_type})");
        let written = |format: &str| {
            format!(
                "CASE WHEN lower(trim({name})) NOT IN ({STRPTIME_WORDS}) THEN {} END",
                cast(&format!("try_strptime({name}, {})", string_literal(format)))
            )
        };
        match (
            data_type,
            &self.dialect.date_format,
            &self.dialect.timestamp_format,
        ) {
            ("DATE", Some(format), _) if format != ISO => written(format),
            ("DATE", ..) => format!(
                "CASE WHEN regexp_full_match(trim({name}), '{ISO_DATE}', 'i') THEN {} END",
                cast(&name)
            ),
            ("TIMESTAMP", _, Some(format)) => written(format),
            _ if number(data_type).is_some() => cast(&self.number_text(column)),
            _ => cast(&name),
        }
    }

    /// One column's value, its `index` the file's: NULL where the field is
    /// empty, quoted or not; an error naming the column where its type can't
    /// hold the text or, a number's, where the text starts with a zero, then
    /// a digit ([`LEADING_ZERO`]), or is a whole number too long to keep its
    /// digits ([`misfit`]); else the text as its type.
    fn guard(&self, index: usize, column: &ColumnInfo) -> String {
        let name = quote_identifier(&column.name);
        let error = |why: Why| format!("error('{GUARD} {} {index}')", why.word());
        let mut refused = String::new();
        if let Some(family) = number(&column.data_type) {
            if self.held(column) {
                refused.push_str(&format!(
                    " WHEN regexp_matches(trim({name}), '{LEADING_ZERO}') THEN {}",
                    error(Why::Zeros)
                ));
                if family == Number::Float {
                    refused.push_str(&format!(
                        " WHEN {} THEN {}",
                        too_long(&self.unmarked(&name)),
                        error(Why::Long)
                    ));
                }
            }
            // `read_csv` refuses a decimal comma in a whole number.
            if family == Number::Integer && self.corrections.numbers == Some(Numbers::DecimalComma)
            {
                refused.push_str(&format!(
                    " WHEN contains({name}, ',') THEN {}",
                    error(Why::Value)
                ));
            }
        }
        format!(
            "CASE WHEN {name} IS NULL OR {name} = '' THEN NULL{refused} \
             ELSE coalesce({}, {}) END AS {name}",
            self.typed(column),
            error(Why::Value)
        )
    }

    /// Whether `column`, the file's as a chunk reads it now, is text and was
    /// read with a type at first. The rows it held then have NULL for a
    /// quoted empty field, so every one after has it too: one meaning down
    /// the column, and one the copied SQL can write.
    fn turned_text(&self, column: &ColumnInfo) -> bool {
        column.data_type == "VARCHAR"
            && self
                .columns()
                .iter()
                .any(|first| first.name == column.name && first.data_type != "VARCHAR")
    }

    /// `read_csv`'s options for a file's fields as they're written: every
    /// column text, a quoted empty field an empty string, never the NULL an
    /// empty one is.
    fn as_written(&self, first: bool) -> String {
        format!(
            "{}, allow_quoted_nulls = false",
            self.read_options(&self.all_text(), first)
        )
    }

    /// Copies chunk `file` into `table` with `columns`, guarded: every column
    /// read as text ([`Reading::as_written`]), each with a type cast to it,
    /// a value that doesn't fit raised as an error ([`misfit`]), and one
    /// that had a type its quoted empty fields NULL. With
    /// `numbered`, each row also gets its place in the chunk under that name.
    pub fn create_sql(
        &self,
        table: &str,
        file: &str,
        columns: &[ColumnInfo],
        first: bool,
        numbered: Option<&str>,
    ) -> String {
        let casts: Vec<String> = columns
            .iter()
            .enumerate()
            .filter_map(|(index, column)| {
                if column.data_type != "VARCHAR" {
                    Some(self.guard(index, column))
                } else {
                    self.turned_text(column).then(|| emptied(column))
                }
            })
            .collect();
        csv::create_selecting_sql(
            table,
            file,
            &self.as_written(first),
            numbered,
            &replaced(&casts),
        )
    }

    /// How the copied SQL reads the whole file, its columns `columns` as the
    /// load ended with them: `read_csv` with their types, which reads the
    /// same values, since every one that doesn't has made its column text. A
    /// date written year first is given no format, so its odd ones read as
    /// they did. Where the file may hold `""`, which `read_csv` either takes
    /// for an empty field or refuses under a type, as it is loaded: every
    /// column text, those with a type cast, and those that had one with NULL
    /// for each `""`.
    pub fn copied(&self, columns: &[ColumnInfo]) -> Copied {
        if self.quoted_empty.get() {
            let casts: Vec<String> = columns
                .iter()
                .filter_map(|column| {
                    if column.data_type != "VARCHAR" {
                        let name = quote_identifier(&column.name);
                        Some(format!("{} AS {name}", self.typed(column)))
                    } else {
                        self.turned_text(column).then(|| emptied(column))
                    }
                })
                .collect();
            return Copied {
                options: self.as_written(true),
                star: (!casts.is_empty()).then(|| replaced(&casts)),
            };
        }
        let mut dialect = self.dialect.clone();
        dialect.date_format = dialect.date_format.filter(|format| format != ISO);
        Copied {
            options: dialect.read_options(columns, true),
            star: None,
        }
    }
}

/// `column` as text, NULL where the field is empty, quoted or not.
fn emptied(column: &ColumnInfo) -> String {
    let name = quote_identifier(&column.name);
    format!("nullif({name}, '') AS {name}")
}

/// Every column, those of `casts` (each `… AS "name"`) as they say.
fn replaced(casts: &[String]) -> String {
    if casts.is_empty() {
        "*".to_owned()
    } else {
        format!("* REPLACE ({})", casts.join(", "))
    }
}

/// Query results for the tests, as Arrow writes them.
#[cfg(test)]
pub(crate) mod testing {
    use std::sync::Arc;

    use arrow::array::{ArrayRef, BooleanArray, StringArray, UInt32Array};
    use arrow::ipc::writer::StreamWriter;
    use arrow::record_batch::RecordBatch;
    use seiza_duckdb::arrow::{QueryResult, decode};

    pub fn result(columns: Vec<(&str, ArrayRef)>) -> QueryResult {
        let batch = RecordBatch::try_from_iter(columns).unwrap();
        let mut out = Vec::new();
        let mut writer = StreamWriter::try_new(&mut out, &batch.schema()).unwrap();
        writer.write(&batch).unwrap();
        writer.finish().unwrap();
        drop(writer);
        decode(out).unwrap()
    }

    pub fn strings(values: &[Option<&str>]) -> ArrayRef {
        Arc::new(StringArray::from(values.to_vec()))
    }

    pub fn booleans(values: &[Option<bool>]) -> ArrayRef {
        Arc::new(BooleanArray::from(values.to_vec()))
    }

    /// A sniff's answer: the dialect's fields, then a row a column.
    pub fn sniffed(
        delimiter: &str,
        header: bool,
        date_format: Option<&str>,
        timestamp_format: Option<&str>,
        columns: &[(&str, &str)],
    ) -> QueryResult {
        let rows = columns.len();
        let all = |value: Option<&str>| strings(&vec![value; rows]);
        result(vec![
            ("Delimiter", all(Some(delimiter))),
            ("Quote", all(Some("(empty)"))),
            ("Escape", all(Some("(empty)"))),
            ("NewLineDelimiter", all(Some("\\n"))),
            ("Comment", all(Some("(empty)"))),
            ("SkipRows", Arc::new(UInt32Array::from(vec![0; rows]))),
            (
                "HasHeader",
                Arc::new(BooleanArray::from(vec![header; rows])),
            ),
            ("DateFormat", all(date_format)),
            ("TimestampFormat", all(timestamp_format)),
            (
                "name",
                strings(
                    &columns
                        .iter()
                        .map(|(name, _)| Some(*name))
                        .collect::<Vec<_>>(),
                ),
            ),
            (
                "type",
                strings(
                    &columns
                        .iter()
                        .map(|(_, kind)| Some(*kind))
                        .collect::<Vec<_>>(),
                ),
            ),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{booleans, result, sniffed, strings};
    use super::*;

    fn zeros_file() -> QueryResult {
        sniffed(
            ",",
            true,
            None,
            None,
            &[
                ("order_id", "BIGINT"),
                ("postal_code", "VARCHAR"),
                ("amount", "DOUBLE"),
                ("city", "VARCHAR"),
            ],
        )
    }

    fn types(reading: &Reading) -> Vec<String> {
        reading
            .columns()
            .into_iter()
            .map(|column| column.data_type)
            .collect()
    }

    #[test]
    fn each_correction_is_an_option_asked_of_the_sniffer() {
        let none = Corrections::default();
        assert_eq!(none.sniff_options(None), "");
        assert!(
            none.sniff_sql("tycho/file-1-0.csv", None)
                .ends_with("FROM sniff_csv('tycho/file-1-0.csv')")
        );
        let delimiter = |delimiter| Corrections {
            delimiter: Some(delimiter),
            ..Corrections::default()
        };
        assert_eq!(
            delimiter(Delimiter::Semicolon).sniff_options(None),
            ", delim = ';'"
        );
        assert_eq!(
            delimiter(Delimiter::Tab).sniff_options(None),
            ", delim = '\t'"
        );
        assert_eq!(
            delimiter(Delimiter::Pipe).sniff_options(None),
            ", delim = '|'"
        );
        assert_eq!(
            delimiter(Delimiter::Comma).sniff_options(None),
            ", delim = ','"
        );
        let first_row = |first_row| Corrections {
            first_row: Some(first_row),
            ..Corrections::default()
        };
        assert_eq!(
            first_row(FirstRow::Data).sniff_options(None),
            ", header = false"
        );
        assert_eq!(
            first_row(FirstRow::Names).sniff_options(None),
            ", header = true"
        );
        let numbers = |numbers| Corrections {
            numbers: Some(numbers),
            ..Corrections::default()
        };
        assert_eq!(
            numbers(Numbers::DecimalComma).sniff_options(None),
            ", decimal_separator = ',', thousands = '.'"
        );
        assert_eq!(
            numbers(Numbers::DecimalPoint).sniff_options(None),
            ", thousands = ','"
        );
        // A column's type is never asked of the sniffer: it's written over
        // its answer.
        let mut columns = Corrections::default();
        columns.read_as_text("order_id");
        columns.read_as_numbers("postal_code");
        assert_eq!(columns.sniff_options(None), "");
        // The dates' order is asked as formats, after the rest.
        let all = Corrections {
            delimiter: Some(Delimiter::Semicolon),
            first_row: Some(FirstRow::Data),
            dates: Some(DateOrder::Month),
            numbers: Some(Numbers::DecimalComma),
            ..Corrections::default()
        };
        let formats = Formats {
            date: "%m/%d/%Y".into(),
            timestamp: "%m/%d/%Y %H:%M:%S".into(),
        };
        assert_eq!(
            all.sniff_sql("f.csv", Some(&formats)),
            format!(
                "{}, delim = ';', header = false, decimal_separator = ',', thousands = '.', \
                 dateformat = '%m/%d/%Y', timestampformat = '%m/%d/%Y %H:%M:%S')",
                csv::sniff_sql("f.csv", "").trim_end_matches(')')
            )
        );
    }

    #[test]
    fn a_columns_type_alone_is_written_over_the_answer() {
        let mut corrections = Corrections::default();
        corrections.read_as_text("order_id");
        corrections.read_as_numbers("postal_code");
        // A column the file doesn't have, and one read as numbers the
        // sniffer doesn't keep as text: nothing.
        corrections.read_as_text("gone");
        corrections.read_as_numbers("amount");
        let mut reading = Reading::from_sniff(corrections, &zeros_file()).unwrap();
        assert_eq!(
            reading.sniffed[0],
            ColumnInfo::new("order_id", "BIGINT"),
            "the sniffer's answer is kept as it was"
        );
        // Until its first chunk is read, a column read as numbers is a double.
        assert_eq!(types(&reading), ["VARCHAR", "DOUBLE", "DOUBLE", "VARCHAR"]);
        let sql = reading.numbers_sql("f.csv").unwrap();
        assert_eq!(
            sql,
            "SELECT bool_and(regexp_full_match(trim(\"postal_code\"), '[+-]?[0-9]+') AND \
             TRY_CAST(trim(\"postal_code\") AS BIGINT) IS NOT NULL) AS n0 FROM read_csv('f.csv', \
             auto_detect = false, header = true, skip = 0, delim = ',', quote = '\"', escape = '\"', \
             new_line = '\\n', columns = {'order_id': 'VARCHAR', 'postal_code': 'VARCHAR', \
             'amount': 'VARCHAR', 'city': 'VARCHAR'})"
        );
        reading
            .take_numbers(&result(vec![("n0", booleans(&[Some(true)]))]))
            .unwrap();
        assert_eq!(types(&reading), ["VARCHAR", "BIGINT", "DOUBLE", "VARCHAR"]);
        reading
            .take_numbers(&result(vec![("n0", booleans(&[Some(false)]))]))
            .unwrap();
        assert_eq!(types(&reading)[1], "DOUBLE");
        // No value at all: a whole number.
        reading
            .take_numbers(&result(vec![("n0", booleans(&[None]))]))
            .unwrap();
        assert_eq!(types(&reading)[1], "BIGINT");
        assert!(
            reading
                .read_options(&reading.columns(), true)
                .ends_with(
                    "columns = {'order_id': 'VARCHAR', 'postal_code': 'BIGINT', 'amount': 'DOUBLE', 'city': 'VARCHAR'}"
                )
        );
        // A column returned to the sniffer's type.
        assert!(reading.corrections.found("order_id"));
        assert!(!reading.corrections.found("order_id"));
        assert_eq!(types(&reading)[0], "BIGINT");
        // Text after numbers, and back: one list at a time.
        reading.corrections.read_as_text("postal_code");
        assert_eq!(reading.corrections.as_numbers, ["amount"]);
        assert_eq!(types(&reading)[1], "VARCHAR");
        // No column read as numbers: no read of the first chunk for it.
        let plain = Reading::from_sniff(Corrections::default(), &zeros_file()).unwrap();
        assert_eq!(plain.numbers_sql("f.csv"), None);
        assert_eq!(plain.columns(), plain.sniffed);
    }

    #[test]
    fn the_numbers_marks_reach_every_chunk_and_the_numbers_test() {
        let german = sniffed(
            ";",
            true,
            None,
            None,
            &[
                ("artikel", "VARCHAR"),
                ("menge", "BIGINT"),
                ("umsatz", "DOUBLE"),
                ("nr", "VARCHAR"),
            ],
        );
        let mut corrections = Corrections {
            numbers: Some(Numbers::DecimalComma),
            ..Corrections::default()
        };
        corrections.read_as_numbers("nr");
        let reading = Reading::from_sniff(corrections, &german).unwrap();
        let later = reading.read_options(&reading.columns(), false);
        assert!(
            later.contains(
                "new_line = '\\n', decimal_separator = ',', thousands = '.', columns = {"
            ),
            "{later}"
        );
        assert!(
            reading
                .numbers_sql("f.csv")
                .unwrap()
                .contains("regexp_full_match(trim(replace(\"nr\", '.', '')), '[+-]?[0-9]+')")
        );
        let english = Reading::from_sniff(
            Corrections {
                numbers: Some(Numbers::DecimalPoint),
                ..Corrections::default()
            },
            &german,
        )
        .unwrap();
        let options = english.read_options(&english.columns(), true);
        assert!(options.contains(", thousands = ',', columns"), "{options}");
        assert!(!options.contains("decimal_separator"));
    }

    #[test]
    fn a_format_takes_another_order_and_keeps_the_rest() {
        assert_eq!(order_of("%d/%m/%Y"), Some(DateOrder::Day));
        assert_eq!(order_of("%m/%d/%Y %H:%M:%S"), Some(DateOrder::Month));
        assert_eq!(order_of("%Y-%m-%d"), Some(DateOrder::Year));
        // Year, day, month: no order Tycho names.
        assert_eq!(order_of("%Y-%d-%m"), None);
        assert_eq!(order_of("%H:%M"), None);
        assert_eq!(
            reorder("%d/%m/%Y", DateOrder::Month).as_deref(),
            Some("%m/%d/%Y")
        );
        assert_eq!(
            reorder("%d/%m/%Y %H:%M:%S", DateOrder::Month).as_deref(),
            Some("%m/%d/%Y %H:%M:%S")
        );
        assert_eq!(
            reorder("%m.%d.%y", DateOrder::Day).as_deref(),
            Some("%d.%m.%y")
        );
        assert_eq!(
            reorder("%d/%m/%Y", DateOrder::Year).as_deref(),
            Some("%Y/%m/%d")
        );
        assert_eq!(
            reorder("%Y-%m-%d", DateOrder::Day).as_deref(),
            Some("%d-%m-%Y")
        );
        assert_eq!(
            reorder("%-d %b %Y", DateOrder::Month).as_deref(),
            Some("%b %-d %Y")
        );
        assert_eq!(
            reorder("%d/%m/%Y", DateOrder::Day).as_deref(),
            Some("%d/%m/%Y")
        );
        assert_eq!(reorder("%H:%M:%S", DateOrder::Day), None);
        assert_eq!(reorder("%d/%m", DateOrder::Month), None);
    }

    #[test]
    fn the_dates_order_is_asked_as_the_formats_found_reordered() {
        let dialect = |date: Option<&str>, timestamp: Option<&str>| Dialect {
            date_format: date.map(str::to_owned),
            timestamp_format: timestamp.map(str::to_owned),
            ..Dialect::default()
        };
        let formats = |date: &str, timestamp: &str| Formats {
            date: date.into(),
            timestamp: timestamp.into(),
        };
        // Both found (dates-day-first.csv).
        assert_eq!(
            date_candidates(
                &dialect(Some("%d/%m/%Y"), Some("%d/%m/%Y %H:%M:%S")),
                DateOrder::Month
            ),
            [formats("%m/%d/%Y", "%m/%d/%Y %H:%M:%S")]
        );
        // The date alone (dates-month-first.csv, whose timestamps the
        // sniffer leaves as text): the timestamp's from it.
        assert_eq!(
            date_candidates(&dialect(Some("%m/%d/%Y"), None), DateOrder::Month),
            [formats("%m/%d/%Y", "%m/%d/%Y %H:%M:%S")]
        );
        // The timestamp alone: the date's is what it writes before the time.
        assert_eq!(
            date_candidates(&dialect(None, Some("%d.%m.%Y %H:%M")), DateOrder::Month),
            [formats("%m.%d.%Y", "%m.%d.%Y %H:%M")]
        );
        // Neither: the order with each separator.
        assert_eq!(
            date_candidates(&dialect(None, None), DateOrder::Day),
            [
                formats("%d/%m/%Y", "%d/%m/%Y %H:%M:%S"),
                formats("%d-%m-%Y", "%d-%m-%Y %H:%M:%S"),
                formats("%d.%m.%Y", "%d.%m.%Y %H:%M:%S"),
            ]
        );
        assert_eq!(
            date_candidates(&dialect(None, None), DateOrder::Year)[1],
            formats("%Y-%m-%d", "%Y-%m-%d %H:%M:%S")
        );
        // The answer with the most dates is kept, the first of equals.
        let answer = |types: &[&str]| -> Vec<ColumnInfo> {
            types
                .iter()
                .map(|data_type| ColumnInfo::new("c", *data_type))
                .collect()
        };
        assert_eq!(
            best(&[
                answer(&["VARCHAR", "VARCHAR"]),
                answer(&["DATE", "VARCHAR"]),
                answer(&["DATE", "TIMESTAMP"]),
            ]),
            2
        );
        assert_eq!(best(&[answer(&["VARCHAR"]), answer(&["VARCHAR"])]), 0);
        assert_eq!(best(&[]), 0);
    }

    #[test]
    fn the_opening_reads_the_first_chunk_once_for_zeros_and_dates() {
        let file = sniffed(
            ",",
            true,
            Some("%d/%m/%Y"),
            None,
            &[
                ("invoice", "VARCHAR"),
                ("issued", "DATE"),
                ("total", "DOUBLE"),
                ("zip", "VARCHAR"),
            ],
        );
        let mut reading = Reading::from_sniff(Corrections::default(), &file).unwrap();
        assert_eq!(
            reading.opening_sql("f.csv").unwrap(),
            "SELECT bool_and(regexp_full_match(trim(\"invoice\"), '[0-9]+')) AS z0_digits, \
             first(\"invoice\") FILTER (WHERE regexp_full_match(trim(\"invoice\"), '0[0-9]+')) AS z0, \
             bool_and(regexp_full_match(trim(\"zip\"), '[0-9]+')) AS z1_digits, \
             first(\"zip\") FILTER (WHERE regexp_full_match(trim(\"zip\"), '0[0-9]+')) AS z1, \
             first(\"total\") FILTER (WHERE length(trim(\"total\")) > 18 \
             AND regexp_full_match(trim(\"total\"), '[+-]?[0-9]+') \
             AND TRY_CAST(trim(\"total\") AS BIGINT) IS NULL \
             AND rtrim(ltrim(trim(\"total\"), '+-0'), '0') <> \
             rtrim(replace(split_part(CAST(abs(TRY_CAST(trim(\"total\") AS DOUBLE)) AS VARCHAR), 'e', 1), '.', ''), '0')) AS l0, \
             bool_and(try_strptime(\"issued\", '%m/%d/%Y') IS NOT NULL) FILTER (WHERE \"issued\" IS NOT NULL) AS d0_both, \
             first(\"issued\") FILTER (WHERE \"issued\" IS NOT NULL) AS d0 \
             FROM read_csv('f.csv', auto_detect = false, header = true, skip = 0, delim = ',', \
             quote = '\"', escape = '\"', new_line = '\\n', dateformat = '%d/%m/%Y', \
             columns = {'invoice': 'VARCHAR', 'issued': 'VARCHAR', 'total': 'VARCHAR', 'zip': 'VARCHAR'})"
        );
        let answer = |z0: (Option<bool>, Option<&str>),
                      z1: (Option<bool>, Option<&str>),
                      d0: (Option<bool>, Option<&str>)| {
            result(vec![
                ("l0", strings(&[None])),
                ("z0_digits", booleans(&[z0.0])),
                ("z0", strings(&[z0.1])),
                ("z1_digits", booleans(&[z1.0])),
                ("z1", strings(&[z1.1])),
                ("d0_both", booleans(&[d0.0])),
                ("d0", strings(&[d0.1])),
            ])
        };
        assert_eq!(
            reading
                .opening(&answer(
                    (Some(false), None),
                    (Some(true), Some("02134")),
                    (Some(true), Some("03/10/2026")),
                ))
                .unwrap(),
            Opening {
                zeros: vec![Zeros {
                    column: "zip".into(),
                    example: "02134".into(),
                }],
                long: Vec::new(),
                dates: vec![BothWays {
                    column: "issued".into(),
                    example: "03/10/2026".into(),
                    read: DateOrder::Day,
                }],
                first_date: Some(FirstDate {
                    example: Some("03/10/2026".into()),
                    order: Some(DateOrder::Day),
                }),
            }
        );
        // All digits and none starting with a zero, a value that isn't
        // digits beside one that does, an empty column, and a date only one
        // order reads: nothing said.
        for quiet in [
            answer(
                (Some(true), None),
                (Some(false), Some("007")),
                (Some(false), Some("13/02/2026")),
            ),
            answer((None, None), (None, None), (None, None)),
        ] {
            let said = reading.opening(&quiet).unwrap();
            assert!(said.zeros.is_empty() && said.dates.is_empty(), "{said:?}");
        }
        assert_eq!(types(&reading)[2], "DOUBLE");
        // A column the visitor read as text isn't tested for zeros, and a
        // file whose dates' order they set isn't tested for both.
        let mut corrections = Corrections {
            dates: Some(DateOrder::Month),
            ..Corrections::default()
        };
        corrections.read_as_text("total");
        let corrected = Reading::from_sniff(corrections, &file).unwrap();
        let sql = corrected.opening_sql("f.csv").unwrap();
        assert!(!sql.contains("\"total\"") && !sql.contains("d0"), "{sql}");
        // A column read as numbers is a number now: not tested either.
        let mut numbers = Corrections::default();
        numbers.read_as_numbers("zip");
        numbers.read_as_numbers("invoice");
        let mut numbers = Reading::from_sniff(
            numbers,
            &sniffed(
                ",",
                true,
                Some("%Y-%m-%d"),
                None,
                &[
                    ("invoice", "VARCHAR"),
                    ("issued", "DATE"),
                    ("zip", "VARCHAR"),
                ],
            ),
        )
        .unwrap();
        // Year first reads one way only: with no text column left, the
        // read asks the first date as written alone, for the facts.
        let sql = numbers.opening_sql("f.csv").unwrap();
        assert!(
            sql.starts_with(
                "SELECT first(\"issued\") FILTER (WHERE \"issued\" IS NOT NULL) AS e FROM"
            ) && sql.contains("'issued': 'VARCHAR'"),
            "{sql}"
        );
        assert_eq!(
            numbers
                .opening(&result(vec![("e", strings(&[Some("2026-10-01")]))]))
                .unwrap()
                .first_date,
            Some(FirstDate {
                example: Some("2026-10-01".into()),
                order: Some(DateOrder::Year),
            })
        );
        // A date column with no value in the first chunk is a date column
        // still.
        assert_eq!(
            numbers
                .opening(&result(vec![("e", strings(&[None]))]))
                .unwrap()
                .first_date,
            Some(FirstDate {
                example: None,
                order: Some(DateOrder::Year),
            })
        );
        // The numbers' test reads every column as text too: a value past
        // the sniffer's sample that doesn't fit a type fails neither read.
        let options = numbers.numbers_sql("f.csv").unwrap();
        assert!(
            options.contains("'issued': 'VARCHAR'") && !options.contains("'DATE'"),
            "{options}"
        );
        // No text column and no date: nothing to read.
        let plain = Reading::from_sniff(
            Corrections::default(),
            &sniffed(",", true, None, None, &[("id", "BIGINT")]),
        )
        .unwrap();
        assert_eq!(plain.opening_sql("f.csv"), None);
        // A timestamp is tested by its own format.
        let stamps = Reading::from_sniff(
            Corrections::default(),
            &sniffed(
                ",",
                true,
                None,
                Some("%m/%d/%Y %H:%M:%S"),
                &[("paid_at", "TIMESTAMP")],
            ),
        )
        .unwrap();
        assert!(
            stamps
                .opening_sql("f.csv")
                .unwrap()
                .contains("try_strptime(\"paid_at\", '%d/%m/%Y %H:%M:%S')")
        );
        assert_eq!(stamps.date_columns()[0].1, DateOrder::Month);
    }

    #[test]
    fn the_opening_says_each_zeros_column_and_each_date_both_orders_read() {
        let opening = Opening {
            zeros: vec![Zeros {
                column: "postal_code".into(),
                example: " 02134".into(),
            }],
            dates: vec![
                BothWays {
                    column: "order_date".into(),
                    example: "03/10/2026".into(),
                    read: DateOrder::Day,
                },
                BothWays {
                    column: "paid_at".into(),
                    example: "03-10-2026 09:30:00".into(),
                    read: DateOrder::Month,
                },
            ],
            ..Opening::default()
        };
        let said = opening.said();
        assert_eq!(
            said[0],
            Said {
                column: "postal_code".into(),
                text: r#"is read as text: its values start with zeros ("02134")."#.into(),
                button: "Read it as numbers…",
                action: "numbers",
            }
        );
        assert_eq!(
            said[1],
            Said {
                column: "order_date".into(),
                text: r#"was read day first: "03/10/2026" is 3 October. Every date in the first rows also reads month first."#.into(),
                button: "Read it differently…",
                action: "dates",
            }
        );
        assert_eq!(
            said[2].text,
            r#"was read month first: "03-10-2026 09:30:00" is 10 March. Every date in the first rows also reads day first."#
        );
        assert!(Opening::default().said().is_empty());
        // A month written as a name, and parts that aren't a day and a month.
        assert_eq!(
            day_and_month("03 Oct 2026", DateOrder::Day).as_deref(),
            Some("3 Oct")
        );
        assert_eq!(day_and_month("2026", DateOrder::Day), None);
        assert_eq!(day_and_month("40/10/2026", DateOrder::Day), None);
        assert_eq!(day_and_month("03/13/2026", DateOrder::Day), None);
    }

    #[test]
    fn a_widened_column_says_its_row_and_why() {
        let late = Widened {
            column: "units".into(),
            was: "BIGINT".into(),
            rows: 812_400,
            why: Why::Zeros,
        };
        assert_eq!(
            late.said(),
            (
                r#""units" is shown as text"#.to_owned(),
                "A value after row 812,400 starts with zeros.".to_owned()
            )
        );
        assert_eq!(
            late.note(),
            r#""units" is shown as text: a value after row 812,400 starts with zeros."#
        );
        let first = Widened {
            column: "pdes".into(),
            was: "BIGINT".into(),
            rows: 0,
            why: Why::Value,
        };
        assert_eq!(
            first.note(),
            r#""pdes" is shown as text: a value in the first rows isn't a BIGINT."#
        );
    }

    #[test]
    fn the_haze_says_what_a_read_reads_differently() {
        let none = Corrections::default();
        assert_eq!(none.said_since(&none), "");
        let mut asked = Corrections {
            delimiter: Some(Delimiter::Semicolon),
            first_row: Some(FirstRow::Data),
            dates: Some(DateOrder::Day),
            numbers: Some(Numbers::DecimalComma),
            ..Corrections::default()
        };
        asked.read_as_text("order_id");
        asked.read_as_numbers("postal_code");
        assert_eq!(
            asked.said_since(&none),
            r#""order_id" as text, "postal_code" as numbers, split at each semicolon, the first row as data, dates day first, numbers as 1.234,56"#
        );
        // Only what this read changes; what it gives back is "as found".
        assert_eq!(
            none.said_since(&asked),
            r#""order_id" as found, "postal_code" as found, the delimiter as found, the first row as found, dates as found, numbers as found"#
        );
        let mut more = asked.clone();
        more.read_as_text("amount");
        assert_eq!(more.said_since(&asked), r#""amount" as text"#);
        // The same reading again (the whole file after a Stop): nothing.
        assert_eq!(asked.said_since(&asked), "");
    }

    /// A number column the opening finds a whole number past 64 bits in is
    /// text from there on, as one the sniffer kept, said with the way back.
    #[test]
    fn whole_numbers_too_long_for_a_number_are_text_until_asked_as_numbers() {
        let file = sniffed(
            ",",
            true,
            None,
            None,
            &[("order_no", "DOUBLE"), ("price", "DOUBLE")],
        );
        let answer = result(vec![
            ("l0", strings(&[Some("99999999999999990001")])),
            ("l1", strings(&[None])),
        ]);
        let mut found = Reading::from_sniff(Corrections::default(), &file).unwrap();
        let opening = found.opening(&answer).unwrap();
        assert_eq!(types(&found), ["VARCHAR", "DOUBLE"]);
        assert_eq!(
            opening.said(),
            [Said {
                column: "order_no".into(),
                text: r#"is read as text: its whole numbers are too long for a number to keep every digit ("99999999999999990001")."#.into(),
                button: "Read it as numbers…",
                action: "numbers",
            }]
        );
        assert!(found.facts(&opening, &[], None).rows.contains(&Fact {
            label: "Text, its whole numbers are too long".into(),
            value: "order_no".into(),
        }));
        // The editor offers it as numbers.
        assert!(found.editor(&opening, "f.csv", None, 1).columns[0].text);
        // Asked as numbers: a number again, unguarded, and nothing said.
        let mut corrections = Corrections::default();
        corrections.read_as_numbers("order_no");
        let mut asked = Reading::from_sniff(corrections, &file).unwrap();
        let opening = asked.opening(&answer).unwrap();
        assert!(opening.said().is_empty());
        assert!(asked.numbers_sql("f.csv").unwrap().contains("AS n0 FROM"));
        asked
            .take_numbers(&result(vec![("n0", booleans(&[Some(false)]))]))
            .unwrap();
        assert_eq!(types(&asked), ["DOUBLE", "DOUBLE"]);
        let sql = asked.create_sql("t", "f.csv", &asked.columns(), true, None);
        assert!(
            sql.contains("error('tycho-guard long 1')") && !sql.contains("long 0"),
            "{sql}"
        );
        // One first met in a later chunk.
        let late = Widened {
            column: "price".into(),
            was: "DOUBLE".into(),
            rows: 40,
            why: Why::Long,
        };
        assert_eq!(
            late.said().1,
            "A whole number after row 40 is too long for a number to keep every digit."
        );
    }

    #[test]
    fn the_editor_holds_the_reading_now_and_its_words() {
        let columns = [
            ("order_id", "BIGINT"),
            ("postal_code", "VARCHAR"),
            ("order_date", "DATE"),
            ("serial", "VARCHAR"),
        ];
        // Read 2: as the sniffer chose, a zeros column, ISO's dates.
        let found = Reading::from_sniff(
            Corrections::default(),
            &sniffed(",", true, None, None, &columns),
        )
        .unwrap();
        let opening = Opening {
            zeros: vec![Zeros {
                column: "postal_code".into(),
                example: "02134".into(),
            }],
            long: Vec::new(),
            dates: Vec::new(),
            first_date: Some(FirstDate {
                example: Some("2026-10-01".into()),
                order: Some(DateOrder::Year),
            }),
        };
        let editor = found.editor(&opening, "orders-october.csv", Some(64_172_851), 3);
        assert_eq!(editor.title, "Read orders-october.csv with");
        assert_eq!(
            editor.settings,
            Settings {
                delimiter: Some(Delimiter::Comma),
                first_row: FirstRow::Names,
                dates: Some(DateOrder::Year),
                numbers: None,
                as_text: Vec::new(),
                as_numbers: Vec::new(),
            }
        );
        assert_eq!(
            editor
                .columns
                .iter()
                .map(|column| (column.name.as_str(), column.text))
                .collect::<Vec<_>>(),
            [
                ("order_id", false),
                ("postal_code", true),
                ("order_date", false),
                ("serial", true),
            ]
        );
        // An ISO date reads one way: the boards' example.
        assert_eq!(
            editor.dates_hint,
            "Day first reads 03/10/2026 as 3 October; month first, as March 10."
        );
        assert_eq!(
            editor.as_numbers_hint,
            "postal_code is text: its values start with zeros (02134). As numbers, 02134 is 2134."
        );
        assert_eq!(
            editor.cost,
            "Reads all 64 MB again, about as long as it took to open. The rows come back when it ends."
        );
        assert_eq!(
            editor.anew_delimiter,
            "Reads all 64 MB again. A new delimiter makes new columns, so the file opens anew: its 3 views close and the log starts again."
        );
        // One view: no count to say.
        assert_eq!(
            found
                .editor(&opening, "orders-october.csv", None, 1)
                .anew_first_row,
            "Reads the whole file again. The first row read another way makes new columns, so the file opens anew and the log starts again."
        );
        // After corrections: the order asked, the marks, the columns the
        // file takes (a stale one left out), and the file's own date.
        let mut corrections = Corrections {
            dates: Some(DateOrder::Month),
            numbers: Some(Numbers::DecimalComma),
            ..Corrections::default()
        };
        corrections.read_as_text("order_id");
        corrections.read_as_numbers("serial");
        corrections.read_as_text("gone");
        let corrected = Reading::from_sniff(
            corrections,
            &sniffed(";", true, Some("%d/%m/%Y"), None, &columns),
        )
        .unwrap();
        let editor = corrected.editor(
            &Opening {
                first_date: Some(FirstDate {
                    example: Some("03/10/2026".into()),
                    order: Some(DateOrder::Day),
                }),
                ..Opening::default()
            },
            "orders.csv",
            Some(2_048),
            1,
        );
        assert_eq!(
            editor.settings,
            Settings {
                delimiter: Some(Delimiter::Semicolon),
                first_row: FirstRow::Names,
                dates: Some(DateOrder::Month),
                numbers: Some(Numbers::DecimalComma),
                as_text: vec!["order_id".into()],
                as_numbers: vec!["serial".into()],
            }
        );
        assert_eq!(
            editor.dates_hint,
            "Day first reads 03/10/2026 as 3 October; month first, as March 10."
        );
        assert_eq!(
            editor.as_numbers_hint,
            "For a column of numbers Tycho kept as text."
        );
        // The page sends it back as JSON.
        let json = serde_json::to_string(&editor.settings).unwrap();
        assert_eq!(
            json,
            r#"{"delimiter":"semicolon","firstRow":"names","dates":"month first","numbers":"decimal comma","asText":["order_id"],"asNumbers":["serial"]}"#
        );
        assert_eq!(
            serde_json::from_str::<Settings>(&json).unwrap(),
            editor.settings
        );
        // A delimiter the editor can't name.
        let colon = Reading::from_sniff(
            Corrections::default(),
            &sniffed(":", true, None, None, &columns),
        )
        .unwrap();
        assert_eq!(
            colon
                .editor(&Opening::default(), "x.csv", None, 1)
                .settings
                .delimiter,
            None
        );
    }

    #[test]
    fn the_facts_say_what_was_chosen_and_what_the_visitor_set() {
        let file = sniffed(
            ",",
            true,
            None,
            None,
            &[
                ("order_id", "BIGINT"),
                ("postal_code", "VARCHAR"),
                ("order_date", "DATE"),
                ("serial", "VARCHAR"),
            ],
        );
        let rows = |facts: &Facts| -> Vec<(String, String)> {
            facts
                .rows
                .iter()
                .map(|fact| (fact.label.clone(), fact.value.clone()))
                .collect()
        };
        let pairs = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
            pairs
                .iter()
                .map(|(label, value)| ((*label).to_owned(), (*value).to_owned()))
                .collect()
        };
        // Read 1: as the sniffer chose.
        let found = Reading::from_sniff(Corrections::default(), &file).unwrap();
        let opening = Opening {
            zeros: vec![Zeros {
                column: "postal_code".into(),
                example: "02134".into(),
            }],
            long: Vec::new(),
            dates: Vec::new(),
            first_date: Some(FirstDate {
                example: Some("2026-10-01".into()),
                order: Some(DateOrder::Year),
            }),
        };
        let facts = found.facts(&opening, &[], None);
        assert_eq!(
            rows(&facts),
            pairs(&[
                ("Delimiter", "Comma"),
                ("First row", "Column names"),
                ("Dates", "Year first (2026-10-01)"),
                ("Numbers", "As found (1234.56)"),
                ("Text, its values start with zeros", "postal_code"),
                ("Read as text by you", "No column"),
            ])
        );
        assert_eq!(
            facts.foot,
            "Chosen from the file's first rows. Each column's type is in the column list."
        );
        // Read 7: after corrections, a column a later chunk made text, and
        // a stopped read.
        let mut corrections = Corrections {
            dates: Some(DateOrder::Day),
            numbers: Some(Numbers::DecimalComma),
            ..Corrections::default()
        };
        corrections.read_as_text("order_id");
        corrections.read_as_numbers("serial");
        // Neither names a column this file takes it for.
        corrections.read_as_text("gone");
        corrections.read_as_numbers("order_date");
        let corrected = Reading::from_sniff(
            corrections,
            &sniffed(
                ";",
                false,
                Some("%d/%m/%Y"),
                None,
                &[
                    ("order_id", "BIGINT"),
                    ("postal_code", "VARCHAR"),
                    ("order_date", "DATE"),
                    ("serial", "VARCHAR"),
                ],
            ),
        )
        .unwrap();
        let opening = Opening {
            first_date: Some(FirstDate {
                example: Some("03/10/2026".into()),
                order: Some(DateOrder::Day),
            }),
            ..Opening::default()
        };
        // The order asked, where the only date column is ISO's: the row
        // never calls a year-first value day first. And a date column with
        // no value in the first rows.
        let dates_row = |first_date: FirstDate| {
            corrected
                .facts(
                    &Opening {
                        first_date: Some(first_date),
                        ..Opening::default()
                    },
                    &[],
                    None,
                )
                .rows[2]
                .value
                .clone()
        };
        assert_eq!(
            dates_row(FirstDate {
                example: Some("2026-10-01 09:30:00".into()),
                order: Some(DateOrder::Year),
            }),
            "Day first asked, and no column reads that way: Year first (2026-10-01 09:30:00) · by you"
        );
        assert_eq!(
            dates_row(FirstDate {
                example: None,
                order: Some(DateOrder::Day),
            }),
            "Day first · by you"
        );
        let widened = [
            Widened {
                column: "order_date".into(),
                was: "DATE".into(),
                rows: 812_399,
                why: Why::Value,
            },
            Widened {
                column: "units".into(),
                was: "BIGINT".into(),
                rows: 812_399,
                why: Why::Zeros,
            },
            Widened {
                column: "pdes".into(),
                was: "BIGINT".into(),
                rows: 0,
                why: Why::Value,
            },
        ];
        let facts = corrected.facts(&opening, &widened, Some(412_300));
        assert_eq!(
            rows(&facts),
            pairs(&[
                ("Delimiter", "Semicolon"),
                ("First row", "Data"),
                ("Dates", "Day first (03/10/2026) · by you"),
                ("Numbers", "1.234,56 · by you"),
                ("Read as text by you", "order_id"),
                ("Read as numbers by you", "serial"),
                ("Text from row 1 on", "pdes"),
                ("Text from row 812,400 on", "order_date, units"),
                ("Read", "The first 412,300 rows · stopped"),
            ])
        );
        assert_eq!(
            facts.foot,
            "Chosen from the file's first rows, but where it says by you. Each column's type is in the column list."
        );
        // A file with no date column, and a delimiter Tycho has no name for.
        let odd = Reading::from_sniff(
            Corrections::default(),
            &sniffed("~", true, None, None, &[("id", "BIGINT")]),
        )
        .unwrap();
        assert_eq!(
            rows(&odd.facts(&Opening::default(), &[], None))[..3],
            pairs(&[
                ("Delimiter", "\"~\""),
                ("First row", "Column names"),
                ("Dates", "No date column"),
            ])[..]
        );
    }

    #[test]
    fn the_guard_reads_every_column_as_text_and_names_a_misfit() {
        let mut corrections = Corrections::default();
        corrections.read_as_numbers("postal_code");
        let mut reading = Reading::from_sniff(corrections, &zeros_file()).unwrap();
        reading
            .take_numbers(&result(vec![("n0", booleans(&[Some(true)]))]))
            .unwrap();
        let columns = reading.columns();
        let long = too_long("\"amount\"");
        // order_id and amount are held to their digits; never postal_code,
        // which the visitor read as numbers: its zeros are the point.
        let from = "FROM read_csv('f.csv', auto_detect = false, header = false, skip = 0, delim = ',', \
             quote = '\"', escape = '\"', new_line = '\\n', \
             columns = {'order_id': 'VARCHAR', 'postal_code': 'VARCHAR', 'amount': 'VARCHAR', 'city': 'VARCHAR'}, \
             allow_quoted_nulls = false)";
        assert_eq!(
            reading.create_sql("t", "f.csv", &columns, false, None),
            format!(
                "CREATE TABLE t AS SELECT * REPLACE (\
                 CASE WHEN \"order_id\" IS NULL OR \"order_id\" = '' THEN NULL \
                 WHEN regexp_matches(trim(\"order_id\"), '^0[0-9]') THEN error('tycho-guard zeros 0') \
                 ELSE coalesce(TRY_CAST(\"order_id\" AS BIGINT), error('tycho-guard value 0')) END AS \"order_id\", \
                 CASE WHEN \"postal_code\" IS NULL OR \"postal_code\" = '' THEN NULL \
                 ELSE coalesce(TRY_CAST(\"postal_code\" AS BIGINT), error('tycho-guard value 1')) END AS \"postal_code\", \
                 CASE WHEN \"amount\" IS NULL OR \"amount\" = '' THEN NULL \
                 WHEN regexp_matches(trim(\"amount\"), '^0[0-9]') THEN error('tycho-guard zeros 2') \
                 WHEN {long} THEN error('tycho-guard long 2') \
                 ELSE coalesce(TRY_CAST(\"amount\" AS DOUBLE), error('tycho-guard value 2')) END AS \"amount\") \
                 {from}"
            )
        );
        // A correction gone stale (the sniffer reads `amount` as a number
        // by itself) leaves its column guarded.
        let mut stale = reading.clone();
        stale.corrections.as_numbers.push("amount".into());
        assert!(stale.held(&columns[2]) && !stale.held(&columns[1]));
        // A file with its own `rowid` numbers its rows before them.
        assert!(
            reading
                .create_sql("t", "f.csv", &columns, true, Some(crate::chunked::NUMBER_COLUMN))
                .starts_with("CREATE TABLE t AS SELECT row_number() OVER () - 1 AS __tycho_row, * REPLACE (CASE")
        );
        // A widened column is text, but for a `""`, NULL as in the rows it
        // had a type in. One that was text all along is as it's written.
        let mut widened = columns.clone();
        for column in &mut widened {
            column.data_type = "VARCHAR".into();
        }
        assert_eq!(
            reading.create_sql("t", "f.csv", &widened, false, None),
            format!(
                "CREATE TABLE t AS SELECT * REPLACE (\
                 nullif(\"order_id\", '') AS \"order_id\", \
                 nullif(\"postal_code\", '') AS \"postal_code\", \
                 nullif(\"amount\", '') AS \"amount\") {from}"
            )
        );
        // DuckDB's words around the guard's.
        let at = |column, why| Misfit { column, why };
        assert_eq!(
            misfit("Invalid Input Error: tycho-guard zeros 0"),
            Some(at(0, Why::Zeros))
        );
        assert_eq!(
            misfit("Invalid Input Error: tycho-guard value 12\n\nLINE 1: …"),
            Some(at(12, Why::Value))
        );
        assert_eq!(
            misfit("Invalid Input Error: tycho-guard long 3"),
            Some(at(3, Why::Long))
        );
        assert_eq!(misfit("Conversion Error: CSV Error on Line: 2"), None);
        assert_eq!(misfit("tycho-guard other 1"), None);
        assert_eq!(misfit("tycho-guard zeros"), None);
        // A cell holding the guard's words, quoted in a CSV error's line,
        // is no misfit.
        assert_eq!(
            misfit(
                "Conversion Error: CSV Error on Line: 2\nOriginal Line: x,tycho-guard zeros 0\n\
                 Error when converting column \"d\". Could not convert string \"x\" to 'DATE'"
            ),
            None
        );
        // Either error widens its column, once.
        let mut columns = reading.columns();
        assert_eq!(
            widen(&mut columns, "Invalid Input Error: tycho-guard zeros 0"),
            Some(at(0, Why::Zeros))
        );
        assert_eq!(columns[0].data_type, "VARCHAR");
        assert_eq!(
            widen(&mut columns, "Invalid Input Error: tycho-guard zeros 0"),
            None
        );
        assert_eq!(
            widen(
                &mut columns,
                "Conversion Error: CSV Error on Line: 2\nError when converting column \"amount\". Could not convert"
            ),
            Some(at(2, Why::Value))
        );
        assert_eq!(widen(&mut columns, "Out of Memory Error: failed"), None);
        assert_eq!(widen(&mut columns, "tycho-guard value 99"), None);
    }

    /// Each type's own cast, and what the copied SQL reads the file with.
    #[test]
    fn a_date_a_time_and_the_rest_are_cast_and_the_copied_sql_reads_as_they_do() {
        let columns = [
            ("day", "DATE"),
            ("at", "TIMESTAMP"),
            ("zoned", "TIMESTAMP WITH TIME ZONE"),
            ("flag", "BOOLEAN"),
            ("name", "VARCHAR"),
        ];
        let read = |date: &str, timestamp| {
            let sniff = sniffed(",", true, Some(date), timestamp, &columns);
            Reading::from_sniff(Corrections::default(), &sniff).unwrap()
        };
        let iso = read("%Y-%m-%d", None);
        let typed = |reading: &Reading| -> Vec<String> {
            reading.columns()[..4]
                .iter()
                .map(|column| reading.typed(column))
                .collect()
        };
        assert_eq!(
            typed(&iso),
            [
                r#"CASE WHEN regexp_full_match(trim("day"), '[0-9]+-[0-9]+-[0-9]+( \(BC\))?|-?infinity', 'i') THEN TRY_CAST("day" AS DATE) END"#,
                r#"TRY_CAST("at" AS TIMESTAMP)"#,
                r#"TRY_CAST("zoned" AS TIMESTAMP WITH TIME ZONE)"#,
                r#"TRY_CAST("flag" AS BOOLEAN)"#,
            ]
        );
        let other = read("%d/%m/%Y", Some("%d/%m/%Y %H:%M"));
        assert_eq!(
            typed(&other)[..2],
            [
                r#"CASE WHEN lower(trim("day")) NOT IN ('infinity', '-infinity', 'epoch') THEN TRY_CAST(try_strptime("day", '%d/%m/%Y') AS DATE) END"#,
                r#"CASE WHEN lower(trim("at")) NOT IN ('infinity', '-infinity', 'epoch') THEN TRY_CAST(try_strptime("at", '%d/%m/%Y %H:%M') AS TIMESTAMP) END"#,
            ]
        );
        // With no `""` met: the types, and no format for a date year first.
        let copied = iso.copied(&iso.columns());
        assert_eq!(copied.star, None);
        assert!(
            copied.options.contains("'day': 'DATE'")
                && !copied.options.contains("dateformat")
                && !copied.options.contains("allow_quoted_nulls"),
            "{copied:?}"
        );
        assert!(
            other
                .copied(&other.columns())
                .options
                .contains("dateformat = '%d/%m/%Y'")
        );
        // With one met: as it's loaded.
        iso.quoted_empty.set(true);
        let copied = iso.copied(&iso.columns());
        assert_eq!(copied.options, iso.as_written(true));
        let star = copied.star.unwrap();
        assert!(
            star.starts_with("* REPLACE (CASE WHEN")
                && star.contains(r#"TRY_CAST("flag" AS BOOLEAN) AS "flag""#)
                && !star.contains("name")
                && !star.contains("error("),
            "{star}"
        );
        // A column that turned to text has NULL for each `""`, as its chunks
        // do; one that was text all along keeps it.
        let mut turned = iso.columns();
        turned[3].data_type = "VARCHAR".into();
        let star = iso.copied(&turned).star.unwrap();
        assert!(
            star.ends_with(r#", nullif("flag", '') AS "flag")"#) && !star.contains("name"),
            "{star}"
        );
        // Every column text from the start: nothing to cast.
        let sniff = sniffed(",", true, None, None, &[("name", "VARCHAR")]);
        let text = Reading::from_sniff(Corrections::default(), &sniff).unwrap();
        text.quoted_empty.set(true);
        assert_eq!(text.copied(&text.columns()).star, None);
    }

    #[test]
    fn the_guard_casts_as_read_csv_reads_the_numbers_marks() {
        let german = sniffed(
            ";",
            true,
            None,
            None,
            &[("menge", "BIGINT"), ("umsatz", "DOUBLE")],
        );
        let with = |numbers| {
            let reading = Reading::from_sniff(
                Corrections {
                    numbers: Some(numbers),
                    ..Corrections::default()
                },
                &german,
            )
            .unwrap();
            reading.create_sql("t", "f.csv", &reading.columns(), false, None)
        };
        let comma = with(Numbers::DecimalComma);
        // A whole number: the thousands' points out, a decimal comma refused.
        assert!(
            comma.contains(
                "THEN error('tycho-guard zeros 0') WHEN contains(\"menge\", ',') THEN error('tycho-guard value 0') \
                 ELSE coalesce(TRY_CAST(replace(\"menge\", '.', '') AS BIGINT), error('tycho-guard value 0'))"
            ),
            "{comma}"
        );
        // A float: the points out, then the comma a point.
        assert!(
            comma.contains(
                "ELSE coalesce(TRY_CAST(replace(replace(\"umsatz\", '.', ''), ',', '.') AS DOUBLE), error('tycho-guard value 1'))"
            ),
            "{comma}"
        );
        let point = with(Numbers::DecimalPoint);
        assert!(
            point.contains("TRY_CAST(replace(\"menge\", ',', '') AS BIGINT)")
                && point.contains("TRY_CAST(replace(\"umsatz\", ',', '') AS DOUBLE)")
                && !point.contains("contains("),
            "{point}"
        );
    }

    #[test]
    fn a_read_is_set_back_and_a_later_reads_corrections_stay() {
        let none = Corrections::default();
        let mut first = none.clone();
        first.read_as_text("order_id");
        let second = Corrections {
            dates: Some(DateOrder::Month),
            ..first.clone()
        };
        // The first read undone after the second: the dates stay.
        assert_eq!(
            second.set_back(&none, &first),
            Corrections {
                dates: Some(DateOrder::Month),
                ..none.clone()
            }
        );
        // The second undone: the column stays.
        assert_eq!(second.set_back(&first, &second), first);
        // A column read as numbers, then as text by a later read: the
        // first read's undo finds nothing of its own left to set back.
        let mut numbers = none.clone();
        numbers.read_as_numbers("zip");
        let mut text = numbers.clone();
        text.read_as_text("zip");
        assert_eq!(none.set_back(&none, &numbers), none);
        assert_eq!(text.set_back(&numbers, &text), numbers);
        assert_eq!(text.set_back(&none, &numbers).as_numbers, [""; 0]);
        // `read as found` undone gives every correction back.
        assert_eq!(none.set_back(&second, &none), second);
        // A setting.
        let comma = Corrections {
            numbers: Some(Numbers::DecimalComma),
            ..none.clone()
        };
        assert_eq!(comma.set_back(&none, &comma), none);
    }

    /// A sheet's own: the header's row, and a column as dates.
    #[test]
    fn a_sheets_header_and_dates_are_said_and_set_back() {
        let none = Corrections::default();
        let mut dated = Corrections {
            header: Some(5),
            ..Corrections::default()
        };
        dated.read_as_dates("due");
        assert_eq!(
            dated.said_since(&none),
            r#""due" as dates, the header in row 5"#
        );
        let headless = Corrections {
            header: Some(0),
            ..Corrections::default()
        };
        assert_eq!(headless.said_since(&none), "no header row");
        assert_eq!(
            none.said_since(&dated),
            r#""due" as found, the header row as found"#
        );
        assert_eq!(dated.said_since(&dated), "");
        // `undo` of the read that set them gives back the row as found.
        assert_eq!(dated.set_back(&none, &dated), none);
        let row = Corrections {
            header: Some(5),
            ..Corrections::default()
        };
        assert_eq!(dated.set_back(&row, &dated), row);
        assert_eq!(dated.column("due"), Some(ColumnRead::Dates));
        assert!(dated.found("due") && !dated.found("due"));
        // A column a later read already set back is left where it is.
        let mut before = Corrections::default();
        before.read_as_text("a");
        before.read_as_text("b");
        let mut after = Corrections::default();
        after.read_as_text("b");
        after.read_as_dates("a");
        assert_eq!(before.set_back(&before, &after), before);
    }

    #[test]
    fn a_file_opened_anew_keeps_a_columns_correction_where_its_name_is() {
        let mut corrections = Corrections {
            delimiter: Some(Delimiter::Semicolon),
            dates: Some(DateOrder::Day),
            ..Corrections::default()
        };
        corrections.read_as_text("id");
        corrections.read_as_numbers("zip");
        corrections.read_as_text("name;note");
        let columns = [
            ColumnInfo::new("id", "BIGINT"),
            ColumnInfo::new("zip", "VARCHAR"),
            ColumnInfo::new("name", "VARCHAR"),
        ];
        let (kept, gone) = corrections.carried(&columns);
        assert_eq!(kept.as_text, ["id"]);
        assert_eq!(kept.as_numbers, ["zip"]);
        assert_eq!(gone, ["name;note"]);
        assert_eq!(kept.dates, Some(DateOrder::Day));
        assert_eq!(kept.delimiter, Some(Delimiter::Semicolon));
    }

    #[test]
    fn a_read_again_says_what_changed_what_each_view_lost_and_where_it_stopped() {
        let before = [
            ColumnInfo::new("order_id", "BIGINT"),
            ColumnInfo::new("zip", "VARCHAR"),
            ColumnInfo::new("issued", "VARCHAR"),
            ColumnInfo::new("total", "DOUBLE"),
        ];
        let after = [
            ColumnInfo::new("order_id", "VARCHAR"),
            ColumnInfo::new("zip", "BIGINT"),
            ColumnInfo::new("issued", "DATE"),
            // A number still, whatever its width.
            ColumnInfo::new("total", "BIGINT"),
        ];
        let changed = retyped(&before, &after);
        assert_eq!(
            changed,
            [
                r#""order_id" is text"#,
                r#""zip" is numbers"#,
                r#""issued" is dates"#
            ]
        );
        let lost = vec![
            (
                None,
                vec![Lost::Filter {
                    written: "order_id > 48220".into(),
                    was: "BIGINT".into(),
                }],
            ),
            (
                Some("Big orders".to_owned()),
                vec![Lost::Format {
                    column: "order_id".into(),
                }],
            ),
            (
                Some("by order_id (year)".to_owned()),
                vec![Lost::View {
                    why: "Year applies to a date or a time, and order_id holds text.".into(),
                }],
            ),
        ];
        assert_eq!(
            read_lines(&changed, &lost, Some(412_300)),
            [
                r#"Read again: "order_id" is text, "zip" is numbers, "issued" is dates."#,
                "Dropped: the filter order_id > 48220, which compared numbers.",
                r#"Dropped in "Big orders": the number format of "order_id"."#,
                r#""by order_id (year)" is kept, showing its error: Year applies to a date or a time, and order_id holds text."#,
                "Stopped after row 412,300.",
            ]
        );
        assert_eq!(
            read_lines(&[], &[], None),
            ["Read again: every column is the type it was."]
        );
        assert_eq!(
            stopped_notice(412_300, &changed[..1]),
            r#"Stopped reading after row 412,300. The rows before it are shown, "order_id" as text."#
        );
        assert_eq!(
            stopped_notice(5, &[]),
            "Stopped reading after row 5. The rows before it are shown."
        );
    }

    #[test]
    fn the_corrections_alone_are_stored_and_one_with_none_writes_nothing() {
        assert_eq!(Corrections::default().stored(), None);
        let mut corrections = Corrections {
            delimiter: Some(Delimiter::Semicolon),
            first_row: Some(FirstRow::Data),
            dates: Some(DateOrder::Day),
            numbers: Some(Numbers::DecimalComma),
            ..Corrections::default()
        };
        corrections.read_as_text("order_id");
        corrections.read_as_numbers("postal_code");
        let written = serde_json::to_string(&corrections).unwrap();
        assert_eq!(
            written,
            r#"{"delimiter":"semicolon","first_row":"data","dates":"day first","numbers":"decimal comma","as_text":["order_id"],"as_numbers":["postal_code"]}"#
        );
        assert_eq!(
            serde_json::from_str::<Corrections>(&written).unwrap(),
            corrections
        );
        let one = Corrections {
            dates: Some(DateOrder::Month),
            ..Corrections::default()
        };
        assert_eq!(
            serde_json::to_string(&one).unwrap(),
            r#"{"dates":"month first"}"#
        );
        assert_eq!(one.clone().stored(), Some(one.clone()));
        assert_eq!(
            serde_json::from_str::<Corrections>("{}").unwrap(),
            Corrections::default()
        );
        assert!(serde_json::from_str::<Corrections>(r#"{"quote":"'"}"#).is_err());
        // What opens the file anew: the delimiter and the first row alone.
        assert!(!Corrections::default().opens_anew(&one));
        assert!(Corrections::default().opens_anew(&corrections));
        assert!(one.opens_anew(&Corrections {
            first_row: Some(FirstRow::Names),
            ..one.clone()
        }));
        // Each word reads back.
        for delimiter in Delimiter::ALL {
            assert_eq!(
                Delimiter::read(&delimiter.word().to_uppercase()),
                Some(delimiter)
            );
        }
        assert_eq!(FirstRow::read("Data"), Some(FirstRow::Data));
        assert_eq!(DateOrder::read("month"), Some(DateOrder::Month));
        assert_eq!(Numbers::read("comma"), Some(Numbers::DecimalComma));
        assert_eq!(Delimiter::read("colon"), None);
    }
}
