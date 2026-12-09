//! How a CSV is read: the sniffer's answer, and the visitor's corrections to
//! it, kept apart so the file's facts can say which is which.
//!
//! A correction is the sniffer asked again of the first chunk with the
//! visitor's option given ([`Corrections::sniff_options`]), its answer then
//! fixed for every chunk as before; a column's type alone is written over
//! the answer ([`Reading::columns`]). So Tycho parses nothing
//! (`docs/DECISIONS.md`, "Scope", 2026-12-08, "A correction to how a CSV is
//! read"). The one place it writes DuckDB's rule for a number is the guard
//! ([`Reading::create_sql`]), which reads a chunk's number columns as text
//! to see a value that starts with zeros, and casts the rest.
//!
//! The dates' order is asked as formats ([`date_candidates`]): the format
//! the sniffer found with its day, month, and year in the order asked, or,
//! where it found none, that order with each usual separator, the answer
//! with the most date columns kept ([`best`]).
//!
//! What the opening says of the first chunk is one more read of it
//! ([`Reading::opening_sql`]): each text column that is all digits with a
//! leading zero, and each date column whose every value reads day first
//! and month first.

use seiza_duckdb::arrow::{QueryResult, Value};
use seiza_duckdb::sql::{ColumnInfo, column, quote_identifier, string_literal};
use serde::{Deserialize, Serialize};

use crate::csv::{self, Dialect};

#[cfg(test)]
mod check;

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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FirstRow {
    /// The columns' names.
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

/// The visitor's corrections to how a CSV is read: the view state's
/// `source.read`, never the sniffer's answer. One with none is written as
/// nothing.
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
    /// Columns the sniffer kept as text, read as numbers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub as_numbers: Vec<String>,
}

impl Corrections {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// As a view state's source holds them: none where there are none.
    pub fn stored(self) -> Option<Self> {
        (!self.is_empty()).then_some(self)
    }

    /// Whether going from `self` to `other` makes new columns, so the file
    /// opens anew: another delimiter, or the first row read otherwise.
    pub fn opens_anew(&self, other: &Self) -> bool {
        self.delimiter != other.delimiter || self.first_row != other.first_row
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

    /// `name` is read as the sniffer found it. Whether it was corrected.
    pub fn found(&mut self, name: &str) -> bool {
        let before = self.as_text.len() + self.as_numbers.len();
        self.as_text.retain(|column| column != name);
        self.as_numbers.retain(|column| column != name);
        before != self.as_text.len() + self.as_numbers.len()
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

/// A value that starts with zeros: a zero, then digits, and nothing else
/// (`02134`, `007`). A lone `0`, a decimal, a sign, and an exponent don't
/// count. The opening's test and the guard's.
pub const ZEROS: &str = "0[0-9]+";

/// What the guard's errors start with.
const GUARD: &str = "tycho-guard";

/// What the guard found in a chunk: a value that starts with zeros in a
/// number column, or one its type can't hold. Each names its column, the
/// file's index, and widens it to text from there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Misfit {
    Zeros(usize),
    Value(usize),
}

impl Misfit {
    pub fn column(self) -> usize {
        match self {
            Self::Zeros(column) | Self::Value(column) => column,
        }
    }
}

/// The guard's misfit in DuckDB's error, if it's one.
pub fn misfit(message: &str) -> Option<Misfit> {
    let rest = &message[message.find(GUARD)? + GUARD.len()..];
    let mut words = rest.split_whitespace();
    let kind = words.next()?;
    let digits: String = words
        .next()?
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let column = digits.parse().ok()?;
    match kind {
        "zeros" => Some(Misfit::Zeros(column)),
        "value" => Some(Misfit::Value(column)),
        _ => None,
    }
}

/// Makes the column a failed chunk names text in `columns`, so the chunk
/// goes again: the guard's misfit, or DuckDB's own conversion error (a date
/// its format doesn't read). None where the error names no column that
/// isn't text already: widening can't help.
pub fn widen(columns: &mut [ColumnInfo], message: &str) -> Option<Misfit> {
    let found = misfit(message).or_else(|| {
        let name = csv::conversion_column(message)?;
        Some(Misfit::Value(
            columns.iter().position(|column| column.name == name)?,
        ))
    })?;
    let column = columns
        .get_mut(found.column())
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

/// What the opening says of the first chunk.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Opening {
    pub zeros: Vec<Zeros>,
    pub dates: Vec<BothWays>,
}

/// How a CSV is read: the visitor's corrections, and the sniffer's answer
/// with them asked.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub corrections: Corrections,
    /// The sniffer's dialect, the numbers' marks added.
    pub dialect: Dialect,
    /// The sniffer's columns, before a column's type is written over them.
    pub sniffed: Vec<ColumnInfo>,
    /// The type each column read as numbers takes, by name
    /// ([`Reading::numbers_sql`]).
    number_types: Vec<(String, String)>,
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
                self.read_options(&self.sniffed, true)
            )
        })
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

    /// One read of the first chunk, `file`, for what the opening says:
    /// for each text column, whether its values are all digits (`z0_digits`)
    /// and its first that starts with zeros (`z0`); for each date column,
    /// whether every value also reads in the other order (`d0_both`) and
    /// its first value as written (`d0`). None with no column to test.
    pub fn opening_sql(&self, file: &str) -> Option<String> {
        let zeros = self.zero_columns();
        let dates = self.date_columns();
        if zeros.is_empty() && dates.is_empty() {
            return None;
        }
        let mut tests = Vec::with_capacity(2 * (zeros.len() + dates.len()));
        for (index, name) in zeros.iter().enumerate() {
            let column = quote_identifier(name);
            tests.push(format!(
                "bool_and(regexp_full_match(trim({column}), '[0-9]+')) AS z{index}_digits"
            ));
            tests.push(format!(
                "first({column}) FILTER (WHERE regexp_full_match(trim({column}), '{ZEROS}')) AS z{index}"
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
        // The dates as the file writes them.
        let columns: Vec<ColumnInfo> = self
            .columns()
            .into_iter()
            .map(|column| {
                if dates.iter().any(|(name, ..)| *name == column.name) {
                    ColumnInfo::new(column.name, "VARCHAR")
                } else {
                    column
                }
            })
            .collect();
        Some(format!(
            "SELECT {} FROM read_csv({}, {})",
            tests.join(", "),
            string_literal(file),
            self.read_options(&columns, true)
        ))
    }

    /// Reads [`Reading::opening_sql`]'s answer.
    pub fn opening(&self, result: &QueryResult) -> Result<Opening, String> {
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
        for (index, (name, read, _)) in self.date_columns().into_iter().enumerate() {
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
        Ok(opening)
    }

    /// The columns of `columns` (the file's, as a chunk reads them now)
    /// the guard reads as text: every number column but one the visitor
    /// read as numbers, which is never guarded.
    pub fn guarded(&self, columns: &[ColumnInfo]) -> Vec<usize> {
        columns
            .iter()
            .enumerate()
            .filter(|(_, column)| {
                // A correction is honored only where the sniffer kept the
                // column as text (`asked_as_numbers`): a stale one, on a
                // column it now reads as a number, leaves the guard on.
                number(&column.data_type).is_some()
                    && !self.sniffed.iter().any(|sniffed| {
                        sniffed.name == column.name && self.asked_as_numbers(sniffed)
                    })
            })
            .map(|(index, _)| index)
            .collect()
    }

    /// One guarded column's value: an error naming the column where its
    /// text starts with zeros or its type can't hold it ([`misfit`]), else
    /// the text cast as `read_csv` reads it. `read_csv` and a cast read a
    /// number alike with no marks set; with them, `read_csv` drops the
    /// thousands' mark wherever it stands, takes the decimal comma for a
    /// float, and refuses one in a whole number, which is written here
    /// (`just tycho read-check` compares the two on a table of values).
    fn guard(&self, index: usize, column: &ColumnInfo, family: Number) -> String {
        let name = quote_identifier(&column.name);
        let comma = self.corrections.numbers == Some(Numbers::DecimalComma);
        let mut text = self.unmarked(&name);
        if comma && family == Number::Float {
            text = format!("replace({text}, ',', '.')");
        }
        let refused = if comma && family == Number::Integer {
            format!(" WHEN contains({name}, ',') THEN error('{GUARD} value {index}')")
        } else {
            String::new()
        };
        format!(
            "CASE WHEN {name} IS NULL THEN NULL \
             WHEN regexp_full_match(trim({name}), '{ZEROS}') THEN error('{GUARD} zeros {index}'){refused} \
             ELSE coalesce(TRY_CAST({text} AS {}), error('{GUARD} value {index}')) END AS {name}",
            column.data_type
        )
    }

    /// Copies chunk `file` into `table` with `columns`, guarded: its number
    /// columns read as text, each value that starts with zeros or doesn't
    /// fit raised as an error ([`misfit`]), the rest cast. A chunk with no
    /// number column is [`csv::create_sql`]'s own.
    pub fn create_sql(
        &self,
        table: &str,
        file: &str,
        columns: &[ColumnInfo],
        first: bool,
        numbered: bool,
    ) -> String {
        let guarded = self.guarded(columns);
        if guarded.is_empty() {
            return csv::create_sql(table, file, &self.read_options(columns, first), numbered);
        }
        let mut read = columns.to_vec();
        let mut casts = Vec::with_capacity(guarded.len());
        for &index in &guarded {
            let family = number(&columns[index].data_type).expect("a guarded column is a number");
            casts.push(self.guard(index, &columns[index], family));
            read[index].data_type = "VARCHAR".into();
        }
        csv::create_selecting_sql(
            table,
            file,
            &self.read_options(&read, first),
            numbered,
            &format!("* REPLACE ({})", casts.join(", ")),
        )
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
             new_line = '\\n', columns = {'order_id': 'BIGINT', 'postal_code': 'VARCHAR', \
             'amount': 'DOUBLE', 'city': 'VARCHAR'})"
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
        let reading = Reading::from_sniff(Corrections::default(), &file).unwrap();
        assert_eq!(
            reading.opening_sql("f.csv").unwrap(),
            "SELECT bool_and(regexp_full_match(trim(\"invoice\"), '[0-9]+')) AS z0_digits, \
             first(\"invoice\") FILTER (WHERE regexp_full_match(trim(\"invoice\"), '0[0-9]+')) AS z0, \
             bool_and(regexp_full_match(trim(\"zip\"), '[0-9]+')) AS z1_digits, \
             first(\"zip\") FILTER (WHERE regexp_full_match(trim(\"zip\"), '0[0-9]+')) AS z1, \
             bool_and(try_strptime(\"issued\", '%m/%d/%Y') IS NOT NULL) FILTER (WHERE \"issued\" IS NOT NULL) AS d0_both, \
             first(\"issued\") FILTER (WHERE \"issued\" IS NOT NULL) AS d0 \
             FROM read_csv('f.csv', auto_detect = false, header = true, skip = 0, delim = ',', \
             quote = '\"', escape = '\"', new_line = '\\n', dateformat = '%d/%m/%Y', \
             columns = {'invoice': 'VARCHAR', 'issued': 'VARCHAR', 'total': 'DOUBLE', 'zip': 'VARCHAR'})"
        );
        let answer = |z0: (Option<bool>, Option<&str>),
                      z1: (Option<bool>, Option<&str>),
                      d0: (Option<bool>, Option<&str>)| {
            result(vec![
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
                dates: vec![BothWays {
                    column: "issued".into(),
                    example: "03/10/2026".into(),
                    read: DateOrder::Day,
                }],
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
            assert_eq!(reading.opening(&quiet).unwrap(), Opening::default());
        }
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
        let numbers = Reading::from_sniff(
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
        // Year first reads one way only: with no text column left, no read.
        assert_eq!(numbers.opening_sql("f.csv"), None);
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
    fn the_guard_reads_number_columns_as_text_and_names_a_misfit() {
        let mut corrections = Corrections::default();
        corrections.read_as_numbers("postal_code");
        let mut reading = Reading::from_sniff(corrections, &zeros_file()).unwrap();
        reading
            .take_numbers(&result(vec![("n0", booleans(&[Some(true)]))]))
            .unwrap();
        let columns = reading.columns();
        // order_id and amount; never postal_code, which the visitor read
        // as numbers: its zeros are the point.
        assert_eq!(reading.guarded(&columns), [0, 2]);
        assert_eq!(
            reading.create_sql("t", "f.csv", &columns, false, false),
            "CREATE TABLE t AS SELECT * REPLACE (\
             CASE WHEN \"order_id\" IS NULL THEN NULL \
             WHEN regexp_full_match(trim(\"order_id\"), '0[0-9]+') THEN error('tycho-guard zeros 0') \
             ELSE coalesce(TRY_CAST(\"order_id\" AS BIGINT), error('tycho-guard value 0')) END AS \"order_id\", \
             CASE WHEN \"amount\" IS NULL THEN NULL \
             WHEN regexp_full_match(trim(\"amount\"), '0[0-9]+') THEN error('tycho-guard zeros 2') \
             ELSE coalesce(TRY_CAST(\"amount\" AS DOUBLE), error('tycho-guard value 2')) END AS \"amount\") \
             FROM read_csv('f.csv', auto_detect = false, header = false, skip = 0, delim = ',', \
             quote = '\"', escape = '\"', new_line = '\\n', \
             columns = {'order_id': 'VARCHAR', 'postal_code': 'BIGINT', 'amount': 'VARCHAR', 'city': 'VARCHAR'})"
        );
        // A correction gone stale (the sniffer reads `amount` as a number
        // by itself) leaves its column guarded.
        let mut stale = reading.clone();
        stale.corrections.as_numbers.push("amount".into());
        assert_eq!(stale.guarded(&columns), [0, 2]);
        // A file with its own `rowid` numbers its rows before them.
        assert!(
            reading
                .create_sql("t", "f.csv", &columns, true, true)
                .starts_with("CREATE TABLE t AS SELECT row_number() OVER () - 1 AS __tycho_row, * REPLACE (CASE")
        );
        // A widened column is text: no longer guarded. With none left, the
        // chunk is read as it always was.
        let mut widened = columns.clone();
        widened[0].data_type = "VARCHAR".into();
        assert_eq!(reading.guarded(&widened), [2]);
        widened[2].data_type = "VARCHAR".into();
        assert_eq!(
            reading.create_sql("t", "f.csv", &widened, false, false),
            csv::create_sql("t", "f.csv", &reading.read_options(&widened, false), false)
        );
        // DuckDB's words around the guard's.
        assert_eq!(
            misfit("Invalid Input Error: tycho-guard zeros 0"),
            Some(Misfit::Zeros(0))
        );
        assert_eq!(
            misfit("Invalid Input Error: tycho-guard value 12\n\nLINE 1: …"),
            Some(Misfit::Value(12))
        );
        assert_eq!(Misfit::Value(12).column(), 12);
        assert_eq!(misfit("Conversion Error: CSV Error on Line: 2"), None);
        assert_eq!(misfit("tycho-guard other 1"), None);
        assert_eq!(misfit("tycho-guard zeros"), None);
        // Either error widens its column, once.
        let mut columns = reading.columns();
        assert_eq!(
            widen(&mut columns, "Invalid Input Error: tycho-guard zeros 0"),
            Some(Misfit::Zeros(0))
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
            Some(Misfit::Value(2))
        );
        assert_eq!(widen(&mut columns, "Out of Memory Error: failed"), None);
        assert_eq!(widen(&mut columns, "tycho-guard value 99"), None);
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
            reading.create_sql("t", "f.csv", &reading.columns(), false, false)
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
