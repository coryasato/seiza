//! A grouping: a view's rows grouped by one or more keys, each group's row
//! counted and summarized, as state and as SQL (`docs/DECISIONS.md`,
//! "Scope", 2026-11-27 and 2026-11-28). The one place a grouping's SQL is
//! written.
//!
//! - **The grouping** ([`Grouping`]) is its keys (a column, and a period on
//!   a date or a timestamp: [`Period`]), its summaries beside the count
//!   ([`Summary`]), and the filters it was made with. Its SQL
//!   ([`Grouping::sql`]) reads the rows in view through the profile's
//!   `CASE` (`Scan::kept_columns`), never a `WHERE`, and groups them into
//!   one row a key, the count first: `count` most first, then the keys in
//!   their own order, NULL last. Its columns ([`Grouping::columns`]) are
//!   named for the visitor (`launch_date (year)`, `count`, `sum(mass_kg)`).
//! - **A period** is written behind a NULL `CASE`, every period alike: on
//!   a Parquet file, DuckDB 1.4's `date_trunc` of a NULL date left a value
//!   of its own under each NULL, and a `GROUP BY` grouped every NULL row
//!   apart. Not so on 2.0, where the `CASE` stays (the engine's
//!   `docs/DECISIONS.md`, "Engine and bridge", 2026-12-27). Year to day are cast to a date, which DuckDB 1.4's
//!   `date_trunc` answers and a later one's doesn't (a timestamp). A
//!   zoned timestamp is grouped in UTC: DuckDB-Wasm has no ICU.
//! - **A group's rows** ([`Grouping::group_rows`]) are the grouping's
//!   filters and one filter a key: its value, with the key's period on it,
//!   so the filter's SQL is the grouping's own expression and a group's
//!   rows always number its count; a NULL key `is null`.
//! - **Every group's rows** ("Show all rows", [`Grouping::all_rows_sql`]):
//!   a condition on the source's rows, the grouping read again in an
//!   `EXISTS`, which the engine's filter index builds as any filter.
//! - **A pivot** is a grouping with one more column spread across the top
//!   ([`Across`]; `docs/DECISIONS.md`, "Scope", 2026-12-06): its values are
//!   read first ([`Grouping::across_values_sql`], [`ValuesRead`]), at most
//!   [`ACROSS_CAP`] of them become columns ([`Across::take`]: the most
//!   rows first, a period's in time order, NULL a column of its own, the
//!   rest "Other"), and its SQL is "group, then spread" in one statement:
//!   a `GROUP BY` of the row keys and each row's column number, then one
//!   `any_value(…) FILTER` a column. **A value reaches the SQL only as
//!   `filter::literal`'s literal, never in a name:** the columns are `c0`,
//!   `c1`, …, and their labels ([`Grouping::labels`]) are data. A value no
//!   literal can be written of (text holding a NUL, a date outside ISO's
//!   four-digit years, a NaN) is never a column: its rows are "Other"'s,
//!   whose `not in` never names it. A cell's rows
//!   ([`Grouping::cell_rows`]) are its row's and its column's filter.
//! - **`duplicates`** ([`duplicates`]) is a grouping of its columns kept
//!   where the count is over 1, made with the view's filters, and its
//!   answer how many keys repeat over the rows in view ([`duplicates_sql`]).

use std::fmt;

use seiza_duckdb::arrow::QueryResult;
use seiza_duckdb::sql::{ColumnInfo, keep_case, name_starts, quote_identifier, same_name};
use seiza_tall_table::{CellValue, TallTablePage};
use serde::{Deserialize, Serialize};

use crate::catalog::{Answers, Entry, Part, PartKind, Which};
use crate::dataset::format_count;
use crate::filter::{Filter, FilterRefused, Filters, Kind, Op, Value, Values, literal, where_sql};
use crate::profile::{Scan, Unreadable, count};

/// A key's period: a date or a timestamp grouped by its year, …, or day,
/// or by the cyclic weekday or hour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Period {
    Year,
    Quarter,
    Month,
    Week,
    Day,
    Weekday,
    Hour,
}

impl Period {
    pub const ALL: [Period; 7] = [
        Period::Year,
        Period::Quarter,
        Period::Month,
        Period::Week,
        Period::Day,
        Period::Weekday,
        Period::Hour,
    ];

    /// As the grammar spells it.
    pub fn as_str(self) -> &'static str {
        match self {
            Period::Year => "year",
            Period::Quarter => "quarter",
            Period::Month => "month",
            Period::Week => "week",
            Period::Day => "day",
            Period::Weekday => "weekday",
            Period::Hour => "hour",
        }
    }

    /// The period `word` names, without regard to case.
    pub fn read(word: &str) -> Option<Period> {
        Self::ALL
            .into_iter()
            .find(|period| period.as_str().eq_ignore_ascii_case(word))
    }

    /// Whether it applies to `column`: a date or a timestamp, and `hour`
    /// to a timestamp alone.
    pub fn takes(self, column: &ColumnInfo) -> bool {
        Kind::of(column) == Kind::Time
            && (self != Period::Hour || column.data_type.starts_with("TIMESTAMP"))
    }

    /// Why it doesn't apply to `column`, as a refusal says it.
    pub fn refusal(self, column: &ColumnInfo) -> String {
        match Kind::of(column) {
            Kind::Time => format!(
                "hour applies to a timestamp, and {} is a date",
                crate::command::said(&column.name)
            ),
            kind => format!(
                "{} applies to a date or a time, and {} holds {}",
                self.as_str(),
                crate::command::said(&column.name),
                kind.name()
            ),
        }
    }

    /// `operand`, a value of `column`, grouped by this period, behind a
    /// NULL `CASE` whatever the period (see the module's note). A zoned
    /// timestamp is its UTC time. A `DATE`'s year to day is counted on the
    /// date itself ([`Period::of_date`]).
    pub fn sql(self, operand: &str, column: &ColumnInfo) -> String {
        if column.data_type == "DATE"
            && let Some(start) = self.of_date(operand)
        {
            return format!(
                "CASE WHEN {operand} IS NULL THEN NULL WHEN isfinite({operand}) THEN {start} ELSE {operand} END"
            );
        }
        let value = if zoned(column) {
            format!("CAST({operand} AS TIMESTAMP)")
        } else {
            operand.to_owned()
        };
        let period = match self {
            Period::Weekday => format!("isodow({value})"),
            Period::Hour => format!("hour({value})"),
            truncated => format!(
                "CAST(date_trunc('{}', {value}) AS DATE)",
                truncated.as_str()
            ),
        };
        format!("CASE WHEN {operand} IS NULL THEN NULL ELSE {period} END")
    }

    /// The first day of `date`'s year, quarter, month, or week, or the day
    /// itself, for a finite `DATE`; none for a weekday or an hour. Never
    /// `date_trunc`, which from DuckDB 2.0 on goes through a timestamp: one
    /// date past the year 294247, as a "no end" value can be, failed the
    /// whole grouping (`docs/DECISIONS.md`, "Scope", 2026-12-27).
    fn of_date(self, date: &str) -> Option<String> {
        Some(match self {
            Period::Year => format!("make_date(year({date}), 1, 1)"),
            Period::Quarter => format!("make_date(year({date}), quarter({date}) * 3 - 2, 1)"),
            Period::Month => format!("make_date(year({date}), month({date}), 1)"),
            Period::Week => format!("{date} - CAST(isodow({date}) - 1 AS INTEGER)"),
            Period::Day => date.to_owned(),
            Period::Weekday | Period::Hour => return None,
        })
    }

    /// DuckDB's type of [`Period::sql`]: a date, a timestamp's year to day
    /// too (cast to one there), and a weekday or an hour a number.
    pub fn result_type(self) -> &'static str {
        match self {
            Period::Weekday | Period::Hour => "BIGINT",
            _ => "DATE",
        }
    }
}

impl Period {
    /// Its unit as the totals row counts its groups: `year`, `years`.
    pub fn unit(self, one: bool) -> &'static str {
        match (self, one) {
            (Period::Year, true) => "year",
            (Period::Year, false) => "years",
            (Period::Quarter, true) => "quarter",
            (Period::Quarter, false) => "quarters",
            (Period::Month, true) => "month",
            (Period::Month, false) => "months",
            (Period::Week, true) => "week",
            (Period::Week, false) => "weeks",
            (Period::Day, true) => "day",
            (Period::Day, false) => "days",
            (Period::Weekday, true) => "weekday",
            (Period::Weekday, false) => "weekdays",
            (Period::Hour, true) => "hour",
            (Period::Hour, false) => "hours",
        }
    }
}

impl Period {
    /// Whether `text`, a value of this period as a command may carry it,
    /// could be one its [`Period::sql`] gives: a year's, a quarter's, a
    /// month's, or an ISO week's first day. A text that doesn't read as a
    /// date is left for its literal to refuse; a day, a weekday, or an
    /// hour takes any.
    pub fn starts(self, text: &str) -> bool {
        let Some(date) = Date::read(text) else {
            return true;
        };
        match self {
            Period::Year => date.month == 1 && date.day == 1,
            Period::Quarter => date.day == 1 && date.month % 3 == 1,
            Period::Month => date.day == 1,
            Period::Week => date.weekday() == 1,
            Period::Day | Period::Weekday | Period::Hour => true,
        }
    }
}

impl fmt::Display for Period {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Period {
    /// A value of this period (its start date as DuckDB writes a `DATE`,
    /// `2025-03-01`, or a weekday's or an hour's number) as it's drawn:
    /// `2025`, `2025 Q1`, `2025-03`, `2025-W09` (ISO 8601's week and
    /// week-year); a day, a weekday, or an hour as written. **The table's
    /// own text for the same date** (`seiza_tall_table::DateFormat`, which
    /// a period key's column draws through; tested against it,
    /// `view::tests`), so a pivot's period headers read as a grouped
    /// view's period keys do. A text that doesn't read as a date is drawn
    /// as written, never as a wrong period.
    pub fn label(self, text: &str) -> String {
        let written = || text.to_owned();
        if matches!(self, Period::Day | Period::Weekday | Period::Hour) {
            return written();
        }
        let Some(date) = Date::read(text) else {
            return written();
        };
        let bc = |on: bool| if on { " (BC)" } else { "" };
        let year = date.year_text;
        match self {
            Period::Year => format!("{year}{}", bc(date.bc)),
            Period::Quarter => format!("{year} Q{}{}", (date.month - 1) / 3 + 1, bc(date.bc)),
            Period::Month => format!("{year}-{:02}{}", date.month, bc(date.bc)),
            Period::Week => {
                let (week_year, week) = date.iso_week();
                // The week-year as the date's own year is written, where
                // it is it; else four digits after any sign, counted BC
                // from a BC date while it's before AD 1.
                let (week_year, in_bc) = if week_year == date.year {
                    (year.to_owned(), date.bc)
                } else if date.bc && week_year < 1 {
                    (format!("{:04}", 1 - week_year), true)
                } else {
                    let sign = if week_year < 0 { "-" } else { "" };
                    (format!("{sign}{:04}", week_year.unsigned_abs()), false)
                };
                format!("{week_year}-W{week:02}{}", bc(in_bc))
            }
            Period::Day | Period::Weekday | Period::Hour => written(),
        }
    }
}

/// A `DATE` as DuckDB writes it, read strictly: a year (an optional `-`
/// and four digits or more), `-MM-DD` within the proleptic Gregorian
/// calendar, and DuckDB's ` (BC)` after it (its year counted from 1 BC).
struct Date<'a> {
    year_text: &'a str,
    /// Astronomical: 1 BC is 0.
    year: i64,
    month: u32,
    day: u32,
    bc: bool,
}

impl<'a> Date<'a> {
    fn read(text: &'a str) -> Option<Self> {
        let (date, bc) = match text.strip_suffix(" (BC)") {
            Some(date) => (date, true),
            None => (text, false),
        };
        let sign = usize::from(date.starts_with('-'));
        let digits = date[sign..].bytes().take_while(u8::is_ascii_digit).count();
        let year_end = sign + digits;
        if digits < 4 || year_end > 10 {
            return None;
        }
        let year_text = &date[..year_end];
        let written: i64 = year_text.parse().ok()?;
        let rest = &date.as_bytes()[year_end..];
        let two = |bytes: &[u8]| match bytes {
            [a, b] if a.is_ascii_digit() && b.is_ascii_digit() => {
                Some(u32::from(a - b'0') * 10 + u32::from(b - b'0'))
            }
            _ => None,
        };
        if rest.len() != 6 || rest[0] != b'-' || rest[3] != b'-' {
            return None;
        }
        let (month, day) = (two(&rest[1..3])?, two(&rest[4..6])?);
        let year = if bc {
            if sign == 1 || written < 1 {
                return None;
            }
            1 - written
        } else {
            written
        };
        if !(1..=12).contains(&month) || day < 1 || day > days_in_month(year, month) {
            return None;
        }
        Some(Self {
            year_text,
            year,
            month,
            day,
            bc,
        })
    }

    /// Its ISO weekday: Monday is 1.
    fn weekday(&self) -> i64 {
        // 1970-01-01 was a Thursday.
        (days_from_civil(self.year, self.month, self.day) + 3).rem_euclid(7) + 1
    }

    /// Its ISO week-year (astronomical) and week: its Thursday's year,
    /// and that Thursday's week of it.
    fn iso_week(&self) -> (i64, u32) {
        let days = days_from_civil(self.year, self.month, self.day);
        let weekday = self.weekday();
        let ordinal = days - days_from_civil(self.year, 1, 1) + 1;
        let week = (ordinal - weekday + 10) / 7;
        let weeks_in = |year: i64| {
            // 53 where January 1 is a Thursday, or a leap year's a Wednesday.
            let first = (days_from_civil(year, 1, 1) + 3).rem_euclid(7) + 1;
            if first == 4 || (first == 3 && leap(year)) {
                53
            } else {
                52
            }
        };
        if week < 1 {
            (self.year - 1, weeks_in(self.year - 1))
        } else if week > i64::from(weeks_in(self.year)) {
            (self.year + 1, 1)
        } else {
            (self.year, week as u32)
        }
    }
}

fn leap(year: i64) -> bool {
    year.rem_euclid(4) == 0 && (year.rem_euclid(100) != 0 || year.rem_euclid(400) == 0)
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if leap(year) => 29,
        2 => 28,
        _ => 31,
    }
}

/// Days from 1970-01-01 to a proleptic Gregorian date (Howard Hinnant's
/// `days_from_civil`).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let month = i64::from(month);
    let of_year =
        (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + i64::from(day) - 1;
    let of_era_days = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_era_days - 719_468
}

/// Whether `column` is a timestamp with a time zone.
fn zoned(column: &ColumnInfo) -> bool {
    column.data_type == "TIMESTAMP WITH TIME ZONE"
}

/// A grouping's key: `{"column": "launch_date", "period": "year"}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Key {
    pub column: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period: Option<Period>,
}

impl Key {
    pub fn column(column: impl Into<String>) -> Self {
        Self {
            column: column.into(),
            period: None,
        }
    }

    pub fn by(column: impl Into<String>, period: Period) -> Self {
        Self {
            column: column.into(),
            period: Some(period),
        }
    }
}

/// What a grouping counts or summarizes of each group, written as the
/// grammar writes it: `count`, `sum(mass_kg)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Summary {
    /// The group's rows, always its first value.
    Count,
    Sum(String),
    Avg(String),
    Min(String),
    Max(String),
    /// The column's values that aren't null.
    CountOf(String),
    /// The column's distinct values, null not among them.
    Distinct(String),
    Median(String),
}

impl Summary {
    /// The functions that take a column, as the grammar spells them.
    pub const FUNCTIONS: [&'static str; 7] =
        ["sum", "avg", "min", "max", "count", "distinct", "median"];

    /// `text` as a summary (`sum(mass_kg)`, `count`), the function without
    /// regard to case, the column exactly as written between the
    /// parentheses: what [`Summary`]'s `Display` writes, read back (a view
    /// state's JSON), so `sum( lead)` reads ` lead`, never `lead`. A
    /// command's summary is read by the grammar, and made with
    /// [`Summary::of`].
    pub fn read(text: &str) -> Option<Summary> {
        let text = text.trim();
        if text.eq_ignore_ascii_case("count") {
            return Some(Summary::Count);
        }
        let (function, rest) = text.split_once('(')?;
        Summary::of(function.trim(), rest.strip_suffix(')')?)
    }

    /// `function` (as [`Summary::FUNCTIONS`] spell it, without regard to
    /// case) of `column`, the column's name as the file has it; none for
    /// no such function or no column.
    pub fn of(function: &str, column: &str) -> Option<Summary> {
        if column.is_empty() {
            return None;
        }
        let column = column.to_owned();
        Some(match function.to_ascii_lowercase().as_str() {
            "sum" => Summary::Sum(column),
            "avg" => Summary::Avg(column),
            "min" => Summary::Min(column),
            "max" => Summary::Max(column),
            "count" => Summary::CountOf(column),
            "distinct" => Summary::Distinct(column),
            "median" => Summary::Median(column),
            _ => return None,
        })
    }

    /// Its function as the grammar spells it.
    pub fn function(&self) -> &'static str {
        match self {
            Summary::Count | Summary::CountOf(_) => "count",
            Summary::Sum(_) => "sum",
            Summary::Avg(_) => "avg",
            Summary::Min(_) => "min",
            Summary::Max(_) => "max",
            Summary::Distinct(_) => "distinct",
            Summary::Median(_) => "median",
        }
    }

    /// It as the page draws it, a space before the column's parentheses
    /// (`sum (mass_kg)`), so a header reads as two words: on the screen
    /// alone, never typed, exported, or in SQL.
    pub fn drawn(&self) -> String {
        match self.column() {
            None => "count".to_owned(),
            Some(column) => format!("{} ({column})", self.function()),
        }
    }

    /// The column it reads, none for `count`.
    pub fn column(&self) -> Option<&str> {
        match self {
            Summary::Count => None,
            Summary::Sum(column)
            | Summary::Avg(column)
            | Summary::Min(column)
            | Summary::Max(column)
            | Summary::CountOf(column)
            | Summary::Distinct(column)
            | Summary::Median(column) => Some(column),
        }
    }

    /// The kinds of column it takes.
    pub fn takes(&self) -> &'static [Kind] {
        match self {
            Summary::Sum(_) | Summary::Avg(_) => &[Kind::Number],
            Summary::Min(_) | Summary::Max(_) | Summary::Median(_) => &[Kind::Number, Kind::Time],
            Summary::Count | Summary::CountOf(_) | Summary::Distinct(_) => Kind::ALL,
        }
    }

    /// Its operand, `value` of `column`: a distinct count's a nested
    /// value's text ([`crate::nested::key_sql`]), any other's the value.
    /// NaN is left out of every one but `count(col)`, which counts what
    /// isn't null (`docs/DECISIONS.md`, "Scope", 2026-12-23).
    fn operand(&self, value: String, column: &ColumnInfo) -> String {
        match self {
            Summary::Count | Summary::CountOf(_) => value,
            Summary::Distinct(_) => {
                crate::filter::without_nan(crate::nested::key_sql(&value, column), column)
            }
            _ => crate::filter::without_nan(value, column),
        }
    }

    /// Its SQL over `operand` of `column` ([`Summary::operand`]).
    fn sql(&self, operand: &str, column: Option<&ColumnInfo>) -> String {
        match self {
            Summary::Count => "count(*)".into(),
            Summary::Sum(_) if column.is_some_and(crate::filter::floating) => {
                float_sum(operand, "")
            }
            Summary::Sum(_) => format!("sum({operand})"),
            Summary::Avg(_) => format!("avg({operand})"),
            Summary::Min(_) => format!("min({operand})"),
            Summary::Max(_) => format!("max({operand})"),
            Summary::CountOf(_) => format!("count({operand})"),
            Summary::Distinct(_) => format!("count(DISTINCT {operand})"),
            Summary::Median(_) => format!("median({operand})"),
        }
    }

    /// DuckDB's type of its value over `column` (`count`'s, with none):
    /// what a filter on the grouped table reads it as, and what its total
    /// is cast to, so a whole number or a decimal keeps every digit.
    fn result_type(&self, column: Option<&ColumnInfo>) -> String {
        match (self, column) {
            (Summary::Count | Summary::CountOf(_) | Summary::Distinct(_), _) => "BIGINT".into(),
            (Summary::Sum(_), Some(column)) => sum_type(&column.data_type),
            (Summary::Avg(_), _) => "DOUBLE".into(),
            // A median of dates falls between two: a timestamp; of whole
            // numbers, a double.
            (Summary::Median(_), Some(column)) if column.data_type == "DATE" => "TIMESTAMP".into(),
            (Summary::Median(_), Some(column)) if whole(&column.data_type) => "DOUBLE".into(),
            (_, Some(column)) => column.data_type.clone(),
            _ => "DOUBLE".into(),
        }
    }
}

/// A sum of floats, `operand` over the rows `filter` keeps (a `FILTER`
/// clause, or nothing), to the 15 digits a double is sure of. A plain `sum`
/// adds each row's rounding, so of cents it gives 746.9999999999999 in one
/// group, 747.0 in the next, and other last digits at the next read; `fsum`
/// carries what each addition lost. Past 15 whole digits it stays DuckDB's
/// own, as does one with an infinite value, of which `fsum` makes NaN.
fn float_sum(operand: &str, filter: &str) -> String {
    format!(
        "CASE WHEN abs(sum({operand}){filter}) < 1e15 \
         THEN CAST(format('{{:.15g}}', fsum({operand}){filter}) AS DOUBLE) \
         ELSE sum({operand}){filter} END"
    )
}

/// Whether DuckDB's type `data_type` holds whole numbers.
fn whole(data_type: &str) -> bool {
    matches!(
        data_type,
        "TINYINT"
            | "SMALLINT"
            | "INTEGER"
            | "BIGINT"
            | "HUGEINT"
            | "UTINYINT"
            | "USMALLINT"
            | "UINTEGER"
            | "UBIGINT"
            | "UHUGEINT"
    )
}

/// DuckDB's type of a sum of `data_type`: exact for whole numbers (but an
/// unsigned 128-bit one's) and decimals, at the widest of each.
fn sum_type(data_type: &str) -> String {
    let scale = data_type
        .strip_prefix("DECIMAL(")
        .and_then(|rest| rest.strip_suffix(')'))
        .and_then(|rest| rest.split_once(','));
    match scale {
        Some((_, scale)) => format!("DECIMAL(38,{})", scale.trim()),
        None if whole(data_type) && data_type != "UHUGEINT" => "HUGEINT".into(),
        None => "DOUBLE".into(),
    }
}

impl Key {
    /// The key over `value`, a value of its `column`: its period's, a nested
    /// value's whole text ([`crate::nested::key_sql`]), any other value
    /// itself. **Whatever writes a key of the rows writes this:** the
    /// grouping, a pivot's rows, "Show all rows", and the totals' match.
    fn sql(&self, value: &str, column: &ColumnInfo) -> String {
        match self.period {
            Some(period) => period.sql(value, column),
            None => crate::nested::key_sql(value, column),
        }
    }
}

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.column() {
            None => f.write_str("count"),
            // Read back by `Summary::read`, never by the grammar, which
            // reads a command's (`command::summary_written`).
            Some(column) => write!(f, "{}({column})", self.function()),
        }
    }
}

impl From<Summary> for String {
    fn from(summary: Summary) -> Self {
        summary.to_string()
    }
}

impl TryFrom<String> for Summary {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Summary::read(&text).ok_or_else(|| format!("{text} isn't a summary"))
    }
}

/// Why a grouping can't be made of a source's columns.
#[derive(Debug, Clone, PartialEq)]
pub enum GroupRefused {
    /// No key.
    NoKeys,
    /// A key's or a summary's column the source hasn't.
    NoColumn(String),
    /// A period its key's column doesn't take, and why.
    Period(String),
    /// A key named twice, with the same period.
    KeyTwice(Key),
    /// A summary its column's kind doesn't take.
    Summary { summary: String, kind: Kind },
    /// A filter it was made with, or one on the grouped table, that can't
    /// apply.
    Filter(String),
    /// A source column named as one of the grouping's own SQL names.
    Reserved(String),
    /// A pivot's key whose column is named as one of the pivot's fixed
    /// columns (`NULL`, `Other`): two headers would draw alike.
    PivotReserved(String),
    /// A pivot's spread column that is one of its keys.
    AcrossKey(String),
    /// A pivot with more than one value.
    OneValue,
    /// A pivot's list of more values than [`ACROSS_CAP`].
    TooManyValues(usize),
    /// A pivot's list naming a value twice: two values one literal
    /// writes alike (`1` and `1.0`; a timestamp with and without its
    /// zero seconds) are one.
    ValueTwice(String),
    /// A pivot's list naming, for a period, a date that isn't one's start
    /// (`2024-03-15` by month): its column would hold no row.
    NotAStart { value: String, period: Period },
    /// A pivot asked for its SQL before its values are read.
    Unread,
    /// "Show all rows" of a pivot.
    AllRows,
}

impl fmt::Display for GroupRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoKeys => f.write_str("A grouping needs a column to group by."),
            Self::NoColumn(name) => write!(f, "There's no column {name}."),
            Self::Period(why) => f.write_str(&sentence(why)),
            Self::KeyTwice(key) => write!(
                f,
                "{} is a key twice.",
                crate::command::key_said(&key.column, key.period)
            ),
            Self::Summary { summary, kind } => write!(
                f,
                "{summary} doesn't apply to a column that holds {}.",
                kind.name()
            ),
            Self::Filter(why) => f.write_str(&sentence(why)),
            Self::Reserved(name) => {
                write!(
                    f,
                    "Its column {name} has a name the grouping keeps for itself."
                )
            }
            Self::PivotReserved(name) => write!(
                f,
                "Its column {name} has a name the pivot keeps for itself."
            ),
            Self::AcrossKey(name) => write!(
                f,
                "{name} groups the rows already: a pivot spreads another column."
            ),
            Self::OneValue => f.write_str("A pivot takes one value."),
            Self::TooManyValues(named) => write!(
                f,
                "A pivot takes at most {ACROSS_CAP} values, and this names {named}."
            ),
            Self::ValueTwice(value) => write!(f, "A pivot's values name {value} twice."),
            Self::NotAStart { value, period } => write!(
                f,
                "A pivot by {period} takes each {period}'s first day, and {value} isn't one."
            ),
            Self::Unread => f.write_str("The pivot's values aren't read yet."),
            Self::AllRows => f.write_str("A pivot shows a cell's rows, not every group's."),
        }
    }
}

/// `why` as a sentence: its first letter capital, a period after.
fn sentence(why: &str) -> String {
    let mut chars = why.chars();
    let first = chars
        .next()
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_default();
    format!("{first}{}.", chars.as_str())
}

/// What a grouping's SQL names an `EXISTS`'s key `i` ("Show all rows"), so
/// no column of the source's is named alike: [`GroupRefused::Reserved`].
const ALL_ROWS_KEY: &str = "__tycho_g";
/// The flag that keeps a grouped table's rows in "Show all rows", and its
/// subquery's name: under [`ALL_ROWS_KEY`]'s prefix, so no key or column
/// of the source's can be named alike (a key named `k` or `g` would be).
const ALL_ROWS_KEEP: &str = "__tycho_gk";
/// What a grouping's stored table is paged by (`crate::table::Stored`): no
/// column of it may be named so.
const STORED_ROW: &str = "rowid";
const ALL_ROWS_GROUPS: &str = "__tycho_gs";
/// The flag that keeps the groups a grouped table's own filter keeps
/// (`duplicates`' `count > 1`), in its folded totals' read.
const TOTALS_OWN: &str = "__tycho_go";
/// The rows in a totals' semi join.
const TOTALS_ROWS: &str = "__tycho_gr";

/// The most of a spread column's values that become a pivot's columns,
/// NULL's and "Other" beside them (`docs/DECISIONS.md`, "Scope",
/// 2026-12-06: memory and the table's width set it, not time).
pub const ACROSS_CAP: usize = 24;

/// How many values the values' read answers with: the cap, and as many
/// again to stand in for any no literal can be written of.
const ACROSS_READ: usize = 2 * ACROSS_CAP;

/// NULL's column's header, and "Other"'s.
pub const NULL_LABEL: &str = "NULL";
pub const OTHER_LABEL: &str = "Other";

/// A pivot's value where its grouping names none.
static COUNT: Summary = Summary::Count;

/// A pivot's spread: the column whose values become columns
/// (`group country across orbit`), and once they're read, which.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Across {
    pub column: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period: Option<Period>,
    /// The values that are columns, in the order they're drawn, a `null`
    /// NULL's column; none until they're read ([`Across::take`]) or
    /// carried ([`Across::carried`]). A period's value is its start (or
    /// its weekday or hour), as a key's is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<Vec<Value>>,
    /// Whether an "Other" column follows them, for every value not shown.
    #[serde(default, skip_serializing_if = "is_no")]
    pub other: bool,
    /// How many values the column held when they were read, NULL not
    /// among them ("24 of 402"); unknown for a carried list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<u64>,
    /// How many row keys there were, counted exactly: what its admission
    /// counts cells by ([`Grouping::cells`]), kept so a
    /// pivot built again reads nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groups: Option<u64>,
}

fn is_no(on: &bool) -> bool {
    !*on
}

impl Across {
    /// A spread whose values aren't read yet.
    pub fn new(column: impl Into<String>, period: Option<Period>) -> Self {
        Self {
            column: column.into(),
            period,
            values: None,
            other: false,
            of: None,
            groups: None,
        }
    }

    /// A spread whose values a command carried: untrusted text, which need
    /// not match the data. A list of more than [`ACROSS_CAP`] values or
    /// one holding a NUL is refused; a value named twice is taken once;
    /// **NULL's column and "Other" are always built after them** (empty
    /// where the rows have neither), so each row's cells sum to its count
    /// with nothing read. Nothing else a command carries is kept: how many
    /// values there are stays unknown, and the row keys' count is read
    /// ([`Grouping::row_keys_sql`]).
    pub fn carried(
        column: impl Into<String>,
        period: Option<Period>,
        values: Vec<Value>,
    ) -> Result<Self, GroupRefused> {
        let mut shown: Vec<Value> = Vec::with_capacity(values.len() + 1);
        for value in values {
            if matches!(&value, Value::Text(text) if text.contains('\0')) {
                return Err(GroupRefused::Filter(FilterRefused::Nul.to_string()));
            }
            if !shown.contains(&value) {
                shown.push(value);
            }
        }
        let named = shown.iter().filter(|value| **value != Value::Null).count();
        if named > ACROSS_CAP {
            return Err(GroupRefused::TooManyValues(named));
        }
        if !shown.contains(&Value::Null) {
            shown.push(Value::Null);
        }
        Ok(Self {
            values: Some(shown),
            other: true,
            ..Self::new(column, period)
        })
    }

    /// Drops a carried value the column compares as one before it
    /// ([`compared_as`]: `1.0` after `1`), as [`Across::carried`] drops one
    /// spelled twice, so a command names a value once however it spells
    /// it; `column` its own in the source.
    pub fn merge_alike(&mut self, column: &ColumnInfo) {
        let typed = self.typed(column);
        if let Some(values) = &mut self.values {
            let mut seen: Vec<String> = Vec::with_capacity(values.len());
            values.retain(|value| {
                if *value == Value::Null {
                    return true;
                }
                let same = compared_as(&typed, value);
                let new = !seen.contains(&same);
                seen.push(same);
                new
            });
        }
    }

    /// The column its values are read as: its period's type, or `column`'s
    /// own.
    fn typed(&self, column: &ColumnInfo) -> ColumnInfo {
        match self.period {
            Some(period) => ColumnInfo::new(column.name.clone(), period.result_type()),
            None => column.clone(),
        }
    }

    /// Chooses its columns from the values' read, `column` its own in the
    /// source (`docs/DECISIONS.md`, "Scope", 2026-12-06, (1)): the values
    /// with the most rows, at most [`ACROSS_CAP`], most first and ties by
    /// value (the read's own order); a period's the same ones, drawn in
    /// time order. NULL's column where the rows hold one: in its place by
    /// its rows, last where it ranks under every value shown, and last
    /// for a period, whose order has no place for it. "Other" where a
    /// value isn't shown. A value never given a column ([`exact`]), or one
    /// read cut ([`crate::profile::cut`]), is passed over: its rows are
    /// "Other"'s.
    pub fn take(&mut self, read: &ValuesRead, column: &ColumnInfo) {
        let typed = self.typed(column);
        let mut picked: Vec<(Value, u64)> = Vec::new();
        for (text, rows) in &read.values {
            if picked.len() == ACROSS_CAP {
                break;
            }
            let value = value_of(&typed, text);
            // A value its literal wouldn't equal, or one read as a value
            // already taken (two decimals a double can't tell apart), is
            // passed over as one with no literal is.
            if !crate::profile::cut(text)
                && exact(&typed, text)
                && literal(&typed, &value).is_ok()
                && !picked.iter().any(|(taken, _)| *taken == value)
            {
                picked.push((value, *rows));
            }
        }
        self.other = (picked.len() as u64) < read.of;
        let mut null_at = picked.len();
        if self.period.is_some() {
            picked.sort_by(|(a, _), (b, _)| in_order(a, b));
        } else if let Some(at) = picked.iter().position(|(_, rows)| *rows < read.nulls) {
            null_at = at;
        }
        let mut values: Vec<Value> = picked.into_iter().map(|(value, _)| value).collect();
        if read.nulls > 0 {
            values.insert(null_at, Value::Null);
        }
        self.values = Some(values);
        self.of = Some(read.of);
        self.groups = Some(read.groups);
    }

    /// How many columns it makes: its values, NULL's among them, and
    /// "Other"; none until they're read.
    pub fn columns(&self) -> usize {
        self.values
            .as_ref()
            .map_or(0, |values| values.len() + usize::from(self.other))
    }
}

/// `text`, a value DuckDB wrote as text, as a value of `column`'s type: a
/// `FLOAT`'s as its exact double, which a literal compares (its shortest
/// text is another number as a double).
fn value_of(column: &ColumnInfo, text: &str) -> Value {
    if matches!(column.data_type.as_str(), "FLOAT" | "REAL")
        && let Some(number) = text
            .parse::<f32>()
            .ok()
            .and_then(|float| serde_json::Number::from_f64(f64::from(float)))
    {
        return Value::Number(number);
    }
    crate::filter::typed_value(column, text)
}

/// Whether `text`, a value of `column` as DuckDB wrote it, can have a
/// pivot's column (`README.md`, "Pivot limits"). Not a decimal or a huge
/// integer of more than 15 digits, a time finer than a microsecond, or a
/// date before year 1 or past 9999; nor NaN, which is no number to a
/// visitor (`docs/DECISIONS.md`, "Scope", 2026-12-23). Any other value can.
fn exact(column: &ColumnInfo, text: &str) -> bool {
    match Kind::of(column) {
        Kind::Number if crate::filter::is_nan(column, &Value::Text(text.to_owned())) => false,
        Kind::Number if !matches!(column.data_type.as_str(), "FLOAT" | "REAL" | "DOUBLE") => {
            text.parse::<i64>().is_ok()
                || text.parse::<u64>().is_ok()
                || text.bytes().filter(u8::is_ascii_digit).count() <= 15
        }
        Kind::Time => {
            let year = text.split('-').next().unwrap_or_default();
            (year.len() <= 4 || year == "infinity")
                && !text.contains("(BC)")
                && text
                    .split_once('.')
                    .is_none_or(|(_, fraction)| fraction.len() <= 6)
        }
        _ => true,
    }
}

/// A spread of `column` by `period` as its view's name, its chip, and the
/// group editor's line say it ([`Grouping::across_name`]): `orbit`,
/// `launch_date (year)`, `launch_time (hour, UTC)`.
pub fn spread_name(column: &ColumnInfo, period: Option<Period>) -> String {
    match period {
        Some(period) if zoned(column) => format!("{} ({period}, UTC)", column.name),
        Some(period) => format!("{} ({period})", column.name),
        None => column.name.clone(),
    }
}

/// Two of a period's values in time order: dates as ISO text, a weekday
/// or an hour as its number.
fn in_order(a: &Value, b: &Value) -> std::cmp::Ordering {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a
            .as_f64()
            .partial_cmp(&b.as_f64())
            .unwrap_or(std::cmp::Ordering::Equal),
        (a, b) => a.to_string().cmp(&b.to_string()),
    }
}

/// A spread value's header: its text; one that reads as one of Tycho's
/// own headers (`taken`: the keys' and the count's; NULL's and "Other"'s;
/// case ignored), holds a quote, or is odd (empty, or with a space at an
/// end: [`crate::profile::odd`]) is drawn in double quotes, a
/// quote inside it doubled as the grammar's string does, so no two headers
/// draw alike: a number's or a boolean's too (a key named `2020` across a
/// year). A `FLOAT`'s (`float`) is the number its column's cells show, not
/// the double its literal compares.
fn label(value: &Value, taken: &[String], float: bool) -> String {
    let text = match value {
        Value::Null => return NULL_LABEL.to_owned(),
        Value::Number(number) if float => number
            .as_f64()
            .map_or_else(|| number.to_string(), |double| (double as f32).to_string()),
        Value::Text(text) => text.clone(),
        other => other.to_string(),
    };
    if crate::profile::odd(&text)
        || text.contains('"')
        || [NULL_LABEL, OTHER_LABEL]
            .into_iter()
            .chain(taken.iter().map(String::as_str))
            .any(|header| header.eq_ignore_ascii_case(&text))
    {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

/// A spread value as the column compares it, and as its header draws it:
/// equal for two values whose literals equal the same rows or whose
/// headers draw alike, so a list naming one twice is merged
/// ([`Across::merge_alike`]) or refused ([`Grouping`]'s check). A whole
/// number as the integer it is, however written (`1` and `1.0`,
/// `10000000000000000000` and `1e19`); a `FLOAT`'s as the single its
/// header draws (`0.1` and `0.10000000149011612`); a time in its normal
/// form (`filter::time_normal`: to the microsecond, so `2024-01-01` and
/// `2024-01-01 00:00:00.0000001` are one).
fn compared_as(column: &ColumnInfo, value: &Value) -> String {
    match (Kind::of(column), value) {
        (Kind::Number, Value::Number(number)) => {
            let float = number.as_f64().unwrap_or(f64::NAN);
            if matches!(column.data_type.as_str(), "FLOAT" | "REAL") {
                (float as f32).to_string()
            } else if let Some(int) = number.as_i64() {
                int.to_string()
            } else if let Some(int) = number.as_u64() {
                int.to_string()
            } else if float.is_finite() && float.fract() == 0.0 && float.abs() < 1e38 {
                // A whole double is an integer exactly, within i128's range.
                (float as i128).to_string()
            } else {
                format!("{float:?}")
            }
        }
        (Kind::Time, _) => match crate::filter::normal_value(column, value.clone()) {
            Value::Text(text) => text,
            other => other.to_string(),
        },
        // An infinity, by the word its cell draws, however it's spelled.
        (Kind::Number, Value::Text(_)) => {
            crate::filter::normal_value(column, value.clone()).to_string()
        }
        (_, value) => value.to_string(),
    }
}

/// What the values' read answered ([`Grouping::across_values_sql`]).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Deserialize))]
pub struct ValuesRead {
    /// The values that aren't NULL, as DuckDB writes each as text, with
    /// its rows: the most rows first, ties by value, at most
    /// [`ACROSS_READ`].
    pub values: Vec<(String, u64)>,
    /// The rows whose value is NULL.
    pub nulls: u64,
    /// How many values there are, NULL not among them.
    pub of: u64,
    /// The row keys, a NULL key among them.
    pub groups: u64,
}

impl ValuesRead {
    /// From the read's answer: its first row the counts, each after a
    /// value.
    pub fn read(result: &QueryResult) -> Result<Self, Unreadable> {
        if result.num_rows() == 0 {
            return Err(Unreadable("a values' read with no rows".into()));
        }
        let mut values = Vec::with_capacity(result.num_rows() - 1);
        for row in 1..result.num_rows() {
            let text = crate::profile::text(result, row, 0)
                .ok_or_else(|| Unreadable("a value that isn't text".into()))?;
            values.push((text, count(result, row, 1)?));
        }
        Ok(Self {
            values,
            nulls: count(result, 0, 1)?,
            of: count(result, 0, 2)?,
            groups: count(result, 0, 3)?,
        })
    }
}

/// A grouping: `group launch_date by year, orbit sum(mass_kg)` over the
/// filters it was made with; with [`Grouping::across`], a pivot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grouping {
    pub keys: Vec<Key>,
    /// Beside the count, which every grouping has first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub summaries: Vec<Summary>,
    /// The filters of the view it was made of, as they were.
    #[serde(default, skip_serializing_if = "Filters::is_empty")]
    pub filters: Filters,
    /// Whether its table has a `share` column after the count: each
    /// group's count as a percent of the rows it grouped (Grouping 1). A
    /// grouping's, not `duplicates`' (Duplicates 1 draws none).
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub share: bool,
    /// A pivot's spread: one more column, its values across the top. Its
    /// table has the keys, each row's count, and a column a value, of the
    /// grouping's one value (the count where none is named); no `share`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub across: Option<Across>,
}

fn yes() -> bool {
    true
}

fn is_yes(on: &bool) -> bool {
    *on
}

/// What a grouped table's column is, in [`Grouping::columns`]' order
/// ([`Grouping::shown`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown<'a> {
    Key,
    Count,
    /// The count as a percent of the rows grouped.
    Share,
    Summary(&'a Summary),
    /// A pivot's spread column, and the value its cells hold.
    Cell(Cell<'a>, &'a Summary),
}

/// Which of a pivot's spread columns: a value's, NULL's, or "Other"'s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cell<'a> {
    Value(&'a Value),
    Null,
    Other,
}

/// A pivot's spread, checked against a source's columns.
struct Spread<'a> {
    across: &'a Across,
    column: &'a ColumnInfo,
    /// Each value's literal in its order, none for NULL's column; empty
    /// until the values are read.
    literals: Vec<Option<String>>,
    /// The pivot's one value, and the column it reads.
    value: &'a Summary,
    value_column: Option<&'a ColumnInfo>,
    /// Whether its cells hold numbers.
    numbers: bool,
}

impl Spread<'_> {
    /// The value its columns are told by, over `operand`, the column's
    /// value: its period's; a text kind DuckDB doesn't store as VARCHAR as
    /// the text the table shows, as a filter compares it.
    fn value(&self, operand: &str) -> String {
        match self.across.period {
            Some(period) => period.sql(operand, self.column),
            None if Kind::of(self.column).is_text() && self.column.data_type != "VARCHAR" => {
                format!("CAST({operand} AS VARCHAR)")
            }
            None => operand.to_owned(),
        }
    }

    /// `value` as the text [`value_of`] reads back: a period's date as a
    /// date, a zoned timestamp as its UTC time.
    fn text(&self, value: &str) -> String {
        match self.across.period {
            Some(period) if period.result_type() == "DATE" => {
                format!("CAST(CAST({value} AS DATE) AS VARCHAR)")
            }
            None if zoned(self.column) => format!("CAST(CAST({value} AS TIMESTAMP) AS VARCHAR)"),
            _ => format!("CAST({value} AS VARCHAR)"),
        }
    }
}

/// A grouping checked against a source's columns.
struct Checked<'a> {
    keys: Vec<(&'a Key, &'a ColumnInfo)>,
    /// Each summary but `count`, once, with its column.
    summaries: Vec<(&'a Summary, Option<&'a ColumnInfo>)>,
    /// The grouped table's columns, as [`Grouping::columns`] names them.
    columns: Vec<ColumnInfo>,
    /// The filters as one condition.
    condition: Option<String>,
    /// Whether `share` follows the count.
    share: bool,
    /// A pivot's spread.
    spread: Option<Spread<'a>>,
}

impl Checked<'_> {
    /// The place of its first summary's column.
    fn first_summary(&self) -> usize {
        self.keys.len() + 1 + usize::from(self.share)
    }
}

/// A pivot's spread as it's asked for, before anything is checked: its
/// column by the name the source has it under, its period, and the values
/// a command carried, if it carried any.
#[derive(Debug, Clone, PartialEq)]
pub struct SpreadAsked {
    pub column: String,
    pub period: Option<Period>,
    pub values: Option<Vec<Value>>,
}

/// A grouping as it's asked for from outside, each column by the name the
/// source has it under: a typed or pasted `group`'s, once the plan has
/// read its names, and a written view's (`crate::written`).
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    pub keys: Vec<Key>,
    pub summaries: Vec<Summary>,
    pub across: Option<SpreadAsked>,
    /// The filters it's made with, checked already against `source`.
    pub filters: Filters,
    pub share: bool,
}

impl Grouping {
    /// The grouping `asked` for over `source`'s columns, or why not: **the
    /// one check of a grouping from outside,** a command's and a written
    /// view's alike (`docs/DECISIONS.md`, "Scope", 2026-12-19, "A link is
    /// input from outside…"). Each key's column is the source's and takes
    /// its period, and none is a key twice; a summary named twice is taken
    /// once; a spread's column is the source's and takes its period, and
    /// the values a command carried go through [`Across::carried`] and
    /// [`Across::merge_alike`], never a count from outside; then
    /// [`Grouping::columns`] refuses the rest.
    pub fn asked(asked: Asked, source: &[ColumnInfo]) -> Result<Self, GroupRefused> {
        let find = |name: &str| {
            source
                .iter()
                .find(|column| column.name == name)
                .ok_or_else(|| GroupRefused::NoColumn(name.to_owned()))
        };
        let mut keys: Vec<Key> = Vec::with_capacity(asked.keys.len());
        for key in asked.keys {
            let column = find(&key.column)?;
            if let Some(period) = key.period
                && !period.takes(column)
            {
                return Err(GroupRefused::Period(period.refusal(column)));
            }
            if keys.contains(&key) {
                return Err(GroupRefused::KeyTwice(key));
            }
            keys.push(key);
        }
        let mut summaries: Vec<Summary> = Vec::with_capacity(asked.summaries.len());
        for summary in asked.summaries {
            if !summaries.contains(&summary) {
                summaries.push(summary);
            }
        }
        let across = match asked.across {
            None => None,
            Some(spread) => {
                let column = find(&spread.column)?;
                if let Some(period) = spread.period
                    && !period.takes(column)
                {
                    return Err(GroupRefused::Period(period.refusal(column)));
                }
                Some(match spread.values {
                    None => Across::new(spread.column, spread.period),
                    Some(values) => {
                        let mut carried = Across::carried(spread.column, spread.period, values)?;
                        // Two spellings of one value (`1`, `1.0`) are
                        // one, as one spelled twice is.
                        carried.merge_alike(column);
                        carried
                    }
                })
            }
        };
        let grouping = Self {
            keys,
            summaries,
            filters: asked.filters,
            share: asked.share,
            across,
        };
        grouping.columns(source)?;
        Ok(grouping)
    }
}

impl Grouping {
    pub fn new(keys: Vec<Key>, summaries: Vec<Summary>, filters: impl Into<Filters>) -> Self {
        Self {
            keys,
            summaries,
            filters: filters.into(),
            share: true,
            across: None,
        }
    }

    /// How many cells a pivot's table has: its row keys by its
    /// spread columns, which its peak follows
    /// (`crate::peak::Build::Group`); none for a grouping, or before the
    /// values and the row keys are read.
    pub fn cells(&self) -> u64 {
        self.across.as_ref().map_or(0, |across| {
            across
                .groups
                .unwrap_or(0)
                .saturating_mul(across.columns() as u64)
        })
    }

    /// How many of the source's columns it reads, its keys', its
    /// summaries', and its spread's, each once.
    fn columns_read(&self) -> u64 {
        self.reads().len() as u64
    }

    /// The columns its peak is estimated from: those it reads, and one more
    /// for each sum of floats, which keeps two states a group
    /// ([`float_sum`]). Five of them over 1.57 M groups peaked at 443 MiB,
    /// past the 384 of the columns read (`perf/peaks.ts`, `group-x3-sums`).
    /// A pivot's cells hold theirs in their own estimate.
    pub fn columns_held(&self, source: &[ColumnInfo]) -> u64 {
        let twice = |summary: &&Summary| {
            matches!(summary, Summary::Sum(name)
                if source.iter().any(|column| column.name == *name && crate::filter::floating(column)))
        };
        let sums = if self.across.is_none() {
            self.summaries_shown().into_iter().filter(twice).count()
        } else {
            0
        };
        self.columns_read() + sums as u64
    }

    /// How many medians its table holds, each once: a pivot's only where
    /// it's the value its cells show. Their peak follows the rows
    /// (`crate::peak::Build::Group`).
    pub fn medians(&self) -> u64 {
        let median = |summary: &&Summary| matches!(summary, Summary::Median(_));
        let shown = self.summaries_shown();
        let held = if self.across.is_some() {
            1
        } else {
            shown.len()
        };
        shown.into_iter().take(held).filter(median).count() as u64
    }

    /// The source's columns it reads, its keys', its spread's, and its
    /// summaries', each once, in that order (its filters' are
    /// [`Filters::columns`]): what a remote file's step fetches
    /// (`crate::remote::ask`).
    pub fn reads(&self) -> Vec<&str> {
        let mut read: Vec<&str> = Vec::new();
        let named = self
            .keys
            .iter()
            .map(|key| key.column.as_str())
            .chain(self.across.iter().map(|across| across.column.as_str()))
            .chain(self.summaries.iter().filter_map(Summary::column));
        for column in named {
            if !read.contains(&column) {
                read.push(column);
            }
        }
        read
    }

    /// Its summaries as its table has them: `count`, always its own column
    /// first, and a summary met before left out.
    fn summaries_shown(&self) -> Vec<&Summary> {
        let mut shown: Vec<&Summary> = Vec::new();
        for summary in &self.summaries {
            if *summary != Summary::Count && !shown.contains(&summary) {
                shown.push(summary);
            }
        }
        shown
    }

    /// What each of its table's columns is, in [`Grouping::columns`]'
    /// order.
    pub fn shown(&self) -> Vec<Shown<'_>> {
        let mut shown = vec![Shown::Key; self.keys.len()];
        shown.push(Shown::Count);
        if let Some(across) = &self.across {
            let value = self.summaries_shown().first().copied().unwrap_or(&COUNT);
            shown.extend(across.values.iter().flatten().map(|at| match at {
                Value::Null => Shown::Cell(Cell::Null, value),
                at => Shown::Cell(Cell::Value(at), value),
            }));
            if across.values.is_some() && across.other {
                shown.push(Shown::Cell(Cell::Other, value));
            }
            return shown;
        }
        if self.share {
            shown.push(Shown::Share);
        }
        shown.extend(self.summaries_shown().into_iter().map(Shown::Summary));
        shown
    }

    fn check<'a>(&'a self, source: &'a [ColumnInfo]) -> Result<Checked<'a>, GroupRefused> {
        if self.keys.is_empty() {
            return Err(GroupRefused::NoKeys);
        }
        if let Some(column) = source
            .iter()
            .find(|column| name_starts(&column.name, ALL_ROWS_KEY))
        {
            return Err(GroupRefused::Reserved(column.name.clone()));
        }
        let find = |name: &str| {
            source
                .iter()
                .find(|column| column.name == name)
                .ok_or_else(|| GroupRefused::NoColumn(name.to_owned()))
        };
        let mut keys = Vec::with_capacity(self.keys.len());
        let mut names = Vec::new();
        let mut types = Vec::new();
        for key in &self.keys {
            let column = find(&key.column)?;
            let (name, data_type) = match key.period {
                Some(period) if !period.takes(column) => {
                    return Err(GroupRefused::Period(period.refusal(column)));
                }
                Some(period) if zoned(column) => (
                    format!("{} ({period}, UTC)", column.name),
                    period.result_type().to_owned(),
                ),
                Some(period) => (
                    format!("{} ({period})", column.name),
                    period.result_type().to_owned(),
                ),
                None => (column.name.clone(), column.data_type.clone()),
            };
            keys.push((key, column));
            names.push(name);
            types.push(data_type);
        }
        names.push("count".to_owned());
        types.push("BIGINT".to_owned());
        let share = self.share && self.across.is_none();
        if share {
            names.push("share".to_owned());
            types.push("DOUBLE".to_owned());
        }
        // A summary with the column it reads, of a kind it takes.
        let read = |summary: &'a Summary| {
            let column = summary.column().map(find).transpose()?;
            if let Some(column) = column {
                let kind = Kind::of(column);
                if !summary.takes().contains(&kind) {
                    return Err(GroupRefused::Summary {
                        summary: summary.to_string(),
                        kind,
                    });
                }
            }
            Ok((summary, column))
        };
        let mut summaries: Vec<(&Summary, Option<&ColumnInfo>)> = Vec::new();
        let mut spread = None;
        let mut names = unique(names);
        match &self.across {
            None => {
                for summary in self.summaries_shown() {
                    let (summary, column) = read(summary)?;
                    names.push(summary.to_string());
                    types.push(summary.result_type(column));
                    summaries.push((summary, column));
                }
                names = unique(names);
            }
            Some(across) => {
                let column = find(&across.column)?;
                if self.keys.iter().any(|key| key.column == across.column) {
                    return Err(GroupRefused::AcrossKey(across.column.clone()));
                }
                // A key headed as NULL's column or "Other"'s is: no two
                // headers draw alike, and each types back as itself.
                if let Some(name) = names[..self.keys.len()].iter().find(|name| {
                    [NULL_LABEL, OTHER_LABEL]
                        .iter()
                        .any(|fixed| fixed.eq_ignore_ascii_case(name))
                }) {
                    return Err(GroupRefused::PivotReserved(name.clone()));
                }
                if let Some(period) = across.period
                    && !period.takes(column)
                {
                    return Err(GroupRefused::Period(period.refusal(column)));
                }
                let shown = self.summaries_shown();
                if shown.len() > 1 {
                    return Err(GroupRefused::OneValue);
                }
                let (value, value_column) = read(shown.first().copied().unwrap_or(&COUNT))?;
                let cell_type = value.result_type(value_column);
                let typed = across.typed(column);
                let mut literals = Vec::new();
                let mut compared = Vec::new();
                if let Some(values) = &across.values {
                    let named = values.iter().filter(|at| **at != Value::Null).count();
                    if named > ACROSS_CAP {
                        return Err(GroupRefused::TooManyValues(named));
                    }
                    for value in values {
                        if let (Some(period), Value::Text(text)) = (across.period, value)
                            && !period.starts(text)
                        {
                            return Err(GroupRefused::NotAStart {
                                value: text.clone(),
                                period,
                            });
                        }
                        // NaN is "Other"'s, never a column ([`exact`]).
                        if crate::filter::is_nan(&typed, value) {
                            let refused = crate::filter::FilterRefused::Value {
                                value: value.to_string(),
                                kind: Kind::of(&typed),
                            };
                            return Err(GroupRefused::Filter(refused.to_string()));
                        }
                        // The one way a value is written into the SQL;
                        // two values written alike are one, whose second
                        // column would hold no row.
                        let written = match value {
                            Value::Null => None,
                            value => Some(
                                literal(&typed, value)
                                    .map_err(|why| GroupRefused::Filter(why.to_string()))?,
                            ),
                        };
                        let same = written.as_ref().map(|_| compared_as(&typed, value));
                        if compared.contains(&same) {
                            return Err(GroupRefused::ValueTwice(value.to_string()));
                        }
                        compared.push(same);
                        literals.push(written);
                    }
                    // `c0`, `c1`, …: never a value's text. One a key or
                    // the count is named as takes an underscore.
                    let own = names.clone();
                    for at in 0..across.columns() {
                        let mut name = format!("c{at}");
                        while own.iter().any(|own| same_name(own, &name)) {
                            name.push('_');
                        }
                        names.push(name);
                        types.push(cell_type.clone());
                    }
                }
                spread = Some(Spread {
                    across,
                    column,
                    literals,
                    value,
                    value_column,
                    numbers: Kind::of(&ColumnInfo::new("", cell_type)) == Kind::Number,
                });
            }
        }
        let condition =
            where_sql(&self.filters, source).map_err(|(_, why)| GroupRefused::Filter(why))?;
        // A stored table's `rowid` is how its groups are paged: a column
        // of that name would hide it.
        if let Some(name) = names.iter().find(|name| same_name(name, STORED_ROW)) {
            return Err(GroupRefused::Reserved(name.clone()));
        }
        Ok(Checked {
            keys,
            summaries,
            columns: names
                .into_iter()
                .zip(types)
                .map(|(name, data_type)| ColumnInfo::new(name, data_type))
                .collect(),
            condition,
            share,
            spread,
        })
    }

    /// Its table's headers, in [`Grouping::columns`]' order: a key's and
    /// the count's their names; a pivot's spread column's its value's text
    /// ([`label`]), `NULL`, or `Other`. The SQL's names for those are
    /// `c0`, `c1`, …: a label is data, never an identifier.
    pub fn labels(&self, source: &[ColumnInfo]) -> Result<Vec<String>, GroupRefused> {
        let checked = self.check(source)?;
        let mut labels: Vec<String> = checked
            .columns
            .iter()
            .map(|column| column.name.clone())
            .collect();
        if let Some(values) = self
            .across
            .as_ref()
            .and_then(|across| across.values.as_ref())
        {
            let first = self.keys.len() + 1;
            let own = labels[..first].to_vec();
            let float = checked.spread.as_ref().is_some_and(|spread| {
                spread.across.period.is_none()
                    && matches!(spread.column.data_type.as_str(), "FLOAT" | "REAL")
            });
            let period = self.across.as_ref().and_then(|across| across.period);
            for (at, value) in values.iter().enumerate() {
                labels[first + at] = match (period, value) {
                    // A period's header its period, as a period key's
                    // cells are drawn; one that reads as a key's or the
                    // count's header in quotes, as any value's is.
                    (Some(period), Value::Text(start)) => {
                        let drawn = period.label(start);
                        let taken = [NULL_LABEL, OTHER_LABEL]
                            .into_iter()
                            .chain(own.iter().map(String::as_str))
                            .any(|header| header.eq_ignore_ascii_case(&drawn));
                        if taken {
                            format!("\"{}\"", drawn.replace('"', "\"\""))
                        } else {
                            drawn
                        }
                    }
                    _ => label(value, &own, float),
                };
            }
            if let Some(other) = labels.get_mut(first + values.len()) {
                *other = OTHER_LABEL.to_owned();
            }
        }
        Ok(labels)
    }

    /// The values' read, over `scan` as [`Grouping::sql`] reads it
    /// (`docs/DECISIONS.md`, "Scope", 2026-12-06): its first row the rows
    /// whose spread value is NULL (`n`), how many values there are
    /// (`values`), and the row keys (`groups`: counted exactly, a NULL key
    /// among them, [`row_keys`]); then a row a value,
    /// as text (`v`) with its rows (`n`), the most rows first and ties by
    /// value, at most [`ACROSS_READ`]. Read by [`ValuesRead::read`].
    pub fn across_values_sql(
        &self,
        scan: Scan,
        source: &[ColumnInfo],
    ) -> Result<String, GroupRefused> {
        let checked = self.check(source)?;
        let spread = checked.spread.as_ref().ok_or(GroupRefused::Unread)?;
        Ok(format!(
            "WITH r AS ({rows}), d AS (SELECT s, count(*) AS n FROM r GROUP BY ALL) \
             SELECT CAST(NULL AS VARCHAR) AS v, \
             CAST(coalesce((SELECT max(n) FROM d WHERE s IS NULL), 0) AS BIGINT) AS n, \
             (SELECT count(*) FROM d WHERE s IS NOT NULL) AS \"values\", \
             (SELECT {keys} FROM r) AS groups, 0 AS place \
             UNION ALL \
             SELECT * FROM (SELECT {text}, n, CAST(NULL AS BIGINT), CAST(NULL AS BIGINT), \
             row_number() OVER (ORDER BY n DESC, s) AS place FROM d WHERE s IS NOT NULL) \
             WHERE place <= {ACROSS_READ} ORDER BY place",
            rows = spread_rows(&checked, spread, scan, true, false),
            keys = row_keys(&checked.keys),
            text = crate::profile::value_cut_sql(&spread.text("s")),
        ))
    }

    /// The row keys (`n`), read alone where a command carried the
    /// values: what [`Across::groups`] holds.
    pub fn row_keys_sql(&self, scan: Scan, source: &[ColumnInfo]) -> Result<String, GroupRefused> {
        let checked = self.check(source)?;
        let spread = checked.spread.as_ref().ok_or(GroupRefused::Unread)?;
        Ok(format!(
            "SELECT {} AS n FROM ({})",
            row_keys(&checked.keys),
            spread_rows(&checked, spread, scan, true, false)
        ))
    }

    /// The filters of one of a pivot's cells' rows, `values` its row's
    /// keys' values as [`Grouping::group_rows`] takes them: the row's, and
    /// its column's: its value (a period's on the filter, as a key's is),
    /// `is null`, or for "Other" `not in` the values shown (a boolean's
    /// each by `!=`) and `not null` beside it, since both keep the NULLs. None for a grouping, or a
    /// count of values that isn't its keys'.
    pub fn cell_rows(&self, values: &[Option<Value>], cell: Cell<'_>) -> Option<Filters> {
        let across = self.across.as_ref()?;
        let mut filters = self.group_rows(values)?;
        let on = |period: Option<Period>, op: Op, value: Values| Filter {
            column: across.column.clone(),
            period,
            op,
            value,
        };
        // One the row's filters already hold is there once ([`Filters`]).
        match cell {
            Cell::Value(value) => {
                filters.push(on(across.period, Op::Eq, Values::One(value.clone())));
            }
            // A period of a NULL is NULL: its column's.
            Cell::Null => {
                filters.push(on(None, Op::IsNull, Values::None));
            }
            Cell::Other => {
                let shown: Vec<Value> = across
                    .values
                    .iter()
                    .flatten()
                    .filter(|value| **value != Value::Null)
                    .cloned()
                    .collect();
                // No boolean takes `not in`: each value left out by `!=`,
                // which keeps the NULLs as `not in` does.
                if shown.iter().all(|value| matches!(value, Value::Bool(_))) {
                    filters.extend(
                        shown
                            .into_iter()
                            .map(|value| on(None, Op::Ne, Values::One(value))),
                    );
                } else {
                    filters.push(on(across.period, Op::NotIn, Values::Many(shown)));
                }
                filters.push(on(None, Op::NotNull, Values::None));
            }
        }
        Some(filters)
    }

    /// The grouped table's columns, in order: each key (named for its
    /// column, and its period: `launch_date (year)`, a zoned timestamp's
    /// `(year, UTC)`), `count`, then each summary as it's written; a name
    /// met before takes a number (`count 2`). Their types are DuckDB's as
    /// far as a column's kind goes; **a nested key's stays its column's,
    /// though its table holds the text** ([`Key::sql`]), so its cells are
    /// cut in a page, a cut one offers no "Show rows", and it has no sort.
    pub fn columns(&self, source: &[ColumnInfo]) -> Result<Vec<ColumnInfo>, GroupRefused> {
        Ok(self.check(source)?.columns)
    }

    /// A pivot's spread as its view's name and its chip say it: its
    /// column, its period in brackets, and UTC for a zoned timestamp's
    /// (`orbit`, `launch_date (year)`, `launch_time (hour, UTC)`), as a
    /// key's column is named. None for a grouping.
    pub fn across_name(&self, source: &[ColumnInfo]) -> Option<String> {
        let across = self.across.as_ref()?;
        Some(
            match source.iter().find(|column| column.name == across.column) {
                Some(column) => spread_name(column, across.period),
                // A column the source hasn't: its name and period alone.
                None => spread_name(
                    &ColumnInfo::new(across.column.clone(), "VARCHAR"),
                    across.period,
                ),
            },
        )
    }

    /// A pivot's spread as the toolbar's chip says it (`docs/DECISIONS.md`,
    /// "Scope", 2026-12-06, (2) and (9)): its column, its period after
    /// `by`, UTC for a zoned timestamp's, and over the cap how many of
    /// its values have columns (`orbit`, `launch_time by hour, UTC`,
    /// `vehicle · 24 of 402`; NULL's column isn't one of them). None for
    /// a grouping.
    pub fn across_chip(&self, source: &[ColumnInfo]) -> Option<String> {
        let across = self.across.as_ref()?;
        let zoned = source
            .iter()
            .find(|column| column.name == across.column)
            .is_some_and(zoned);
        let mut chip = match across.period {
            Some(period) if zoned => format!("{} by {period}, UTC", across.column),
            Some(period) => format!("{} by {period}", across.column),
            None => across.column.clone(),
        };
        if let (true, Some(values), Some(of)) = (across.other, &across.values, across.of) {
            let shown = values.iter().filter(|value| **value != Value::Null).count();
            chip.push_str(&format!(
                " · {} of {}",
                format_count(shown as u64),
                format_count(of)
            ));
        }
        Some(chip)
    }

    /// The grouped table's column of each group's count.
    pub fn count_column(&self, source: &[ColumnInfo]) -> Result<String, GroupRefused> {
        Ok(self.check(source)?.columns[self.keys.len()].name.clone())
    }

    /// The grouping over `scan`, the source unfiltered (its own filters
    /// are applied here; with none, `scan`'s own are kept): one row a group,
    /// the count most first, then the keys in their order, NULL last. A
    /// pivot's the same rows, each with a cell a spread column
    /// ([`pivot_sql`]), once its values are read.
    pub fn sql(&self, scan: Scan, source: &[ColumnInfo]) -> Result<String, GroupRefused> {
        let checked = self.check(source)?;
        if let Some(spread) = &checked.spread {
            return pivot_sql(&checked, spread, scan);
        }
        Ok(format!(
            "{} ORDER BY {}",
            grouped_sql(&checked, scan),
            order_by(&checked)
        ))
    }

    /// The count of the rows it groups (`n`): the rows in view of `scan`
    /// under its filters, read when the view it's made of hasn't counted
    /// them yet (its filters' index still being built), so its stored
    /// count is checked all the same.
    pub fn rows_sql(&self, scan: Scan, source: &[ColumnInfo]) -> Result<String, GroupRefused> {
        let checked = self.check(source)?;
        let scan = match &checked.condition {
            Some(condition) => scan.filtered(Some(condition.clone())),
            None => scan,
        };
        Ok(format!("SELECT count(*) AS n FROM ({})", scan.kept("1")))
    }

    /// What its stored table holds, in one row: its groups (`groups`),
    /// the rows it grouped (`n`, to check against the rows in view: a
    /// guard against a build that stores fewer rows than it was given and
    /// says nothing), and the groups of more than one
    /// row and their rows (`keys`, `repeated`: `duplicates`' answer, read
    /// by [`Stored::read`]), and the largest count (`most`, the count's
    /// bars' whole range); for a pivot whose cells hold numbers, the
    /// largest of them from zero (`cell`, the shade's whole range), 0 for
    /// any other.
    pub fn stored_rows_sql(
        &self,
        table: &str,
        source: &[ColumnInfo],
    ) -> Result<String, GroupRefused> {
        let checked = self.check(source)?;
        let first = self.keys.len() + 1;
        let count = quote_identifier(&checked.columns[first - 1].name);
        let cells: Vec<String> = match &checked.spread {
            Some(spread) if spread.numbers => checked.columns[first..]
                .iter()
                .map(|column| format!("coalesce(max(abs({})), 0)", quote_identifier(&column.name)))
                .collect(),
            _ => Vec::new(),
        };
        let cell = match cells.as_slice() {
            [] => "0".to_owned(),
            [one] => one.clone(),
            many => format!("greatest({})", many.join(", ")),
        };
        Ok(format!(
            "SELECT count(*) AS groups, CAST(coalesce(sum({count}), 0) AS BIGINT) AS n, \
             count(*) FILTER ({count} > 1) AS keys, \
             CAST(coalesce(sum({count}) FILTER ({count} > 1), 0) AS BIGINT) AS repeated, \
             coalesce(max({count}), 0) AS most, CAST({cell} AS DOUBLE) AS cell, {} FROM {table}",
            folded_columns(self, &checked, None, None)
        ))
    }

    /// The filters of one group's rows, `values` its keys' values in its
    /// row (a period's the start of its period, or its weekday or hour; a
    /// null as `None`): the grouping's own filters, then each key's, a
    /// key's the grouping already has (a view filtered `orbit = LEO`,
    /// grouped by orbit) written once ([`Filters`]). None for a count of
    /// values that isn't its keys'.
    pub fn group_rows(&self, values: &[Option<Value>]) -> Option<Filters> {
        let mut filters = self.filters.clone();
        filters.extend(self.key_filters(values)?);
        Some(filters)
    }

    /// Each key's filter of one group's rows, in the keys' order: what
    /// [`Grouping::group_rows`] adds to the grouping's own, and what
    /// names the group's view, whether or not the grouping has one of
    /// them already.
    pub fn key_filters(&self, values: &[Option<Value>]) -> Option<Vec<Filter>> {
        if values.len() != self.keys.len() {
            return None;
        }
        let mut filters = Vec::with_capacity(values.len());
        for (key, value) in self.keys.iter().zip(values) {
            filters.push(match value {
                // A period of a NULL is NULL: its column's.
                None => Filter {
                    column: key.column.clone(),
                    period: None,
                    op: Op::IsNull,
                    value: Values::None,
                },
                Some(value) => Filter {
                    column: key.column.clone(),
                    period: key.period,
                    op: Op::Eq,
                    value: Values::One(value.clone()),
                },
            });
        }
        Some(filters)
    }

    /// The condition on the source's rows that keeps every row of every
    /// group the grouped table keeps under `grouped`, its own filters (over
    /// [`Grouping::columns`]), with the filters the grouping was made with:
    /// "Show all rows", for the engine's filter index. The grouping is read
    /// again inside an `EXISTS`, each key matched `IS NOT DISTINCT FROM`
    /// (a NULL key's rows come too), so the condition says it whole.
    pub fn all_rows_sql(
        &self,
        scan: Scan,
        source: &[ColumnInfo],
        grouped: &Filters,
    ) -> Result<String, GroupRefused> {
        let checked = self.check(source)?;
        // Its condition would be the pivot's SQL again in an `EXISTS`.
        if checked.spread.is_some() {
            return Err(GroupRefused::AllRows);
        }
        let kept =
            where_sql(grouped, &checked.columns).map_err(|(_, why)| GroupRefused::Filter(why))?;
        let groups = kept_groups(
            &checked,
            &format!("({})", grouped_sql(&checked, scan)),
            kept.as_deref(),
        );
        // The outer row's key, by its column's bare name: the subquery's
        // only names are its own.
        let matches = key_match(&checked, &|at: usize| {
            let (key, column): (&Key, &ColumnInfo) = checked.keys[at];
            key.sql(&quote_identifier(&column.name), column)
        });
        let exists = format!("EXISTS (SELECT 1 FROM ({groups}) {ALL_ROWS_GROUPS} WHERE {matches})");
        Ok(match &checked.condition {
            Some(condition) => format!("({condition}) AND {exists}"),
            None => exists,
        })
    }

    /// Whether each of its table's columns past its keys has a total folded
    /// from its cells (`docs/DECISIONS.md`, "Scope", 2026-12-07, "How the
    /// totals row is read"): a count's, a `count(col)`'s, a sum's, a
    /// minimum's, a maximum's, and `share`'s; never an average's, a
    /// median's, or a distinct count's, which are read from the rows.
    pub fn folding(&self) -> Vec<bool> {
        self.shown()[self.keys.len()..]
            .iter()
            .map(|shown| fold(*shown).is_some())
            .collect()
    }

    /// Whether every total folds, so none is read from the rows.
    pub fn folds(&self) -> bool {
        self.folding().into_iter().all(|folds| folds)
    }

    /// Its totals folded from its stored `table` under a filter: the
    /// groups `own` keeps (`duplicates`' `count > 1`; none for any other)
    /// and those `own` and `typed`, the filter typed in its view, keep
    /// together, read by [`Folded::read`] from its first column. Every
    /// filter is over [`Grouping::columns`]. With no filter, the same
    /// columns close [`Grouping::stored_rows_sql`]'s read.
    pub fn folded_totals_sql(
        &self,
        table: &str,
        source: &[ColumnInfo],
        own: &Filters,
        typed: &Filters,
    ) -> Result<String, GroupRefused> {
        let checked = self.check(source)?;
        let condition = |filters: &Filters| {
            where_sql(filters, &checked.columns).map_err(|(_, why)| GroupRefused::Filter(why))
        };
        let mut both = own.clone();
        both.extend(typed.iter().cloned());
        let flags = [
            condition(own)?.map(|own| format!("{} AS {TOTALS_OWN}", keep_case(&own))),
            condition(&both)?.map(|kept| format!("{} AS {ALL_ROWS_KEEP}", keep_case(&kept))),
        ];
        let flags: Vec<String> = flags.into_iter().flatten().collect();
        let own = (!own.is_empty()).then_some(TOTALS_OWN);
        let kept = (!both.is_empty()).then_some(ALL_ROWS_KEEP);
        let from = if flags.is_empty() {
            table.to_owned()
        } else {
            format!("(SELECT *, {} FROM {table})", flags.join(", "))
        };
        Ok(format!(
            "SELECT {} FROM {from}",
            folded_columns(self, &checked, own, kept)
        ))
    }

    /// Its totals read from the rows (`docs/DECISIONS.md`, "Scope",
    /// 2026-12-07, "How the totals row is read"): the grouping with no
    /// keys over the rows in view of `scan` (a pivot's, its spread and no
    /// row keys), one row, a column a column of its table past its keys
    /// (`t0`, …; read by [`totals_read`]). With `kept`, a stored table and
    /// a filter over [`Grouping::columns`] (`duplicates`' own, a filter
    /// typed in the view, or both), the rows of the groups it keeps
    /// alone: **a semi join of the rows to the stored table's kept keys**
    /// ([`kept_groups`], [`key_match`], as "Show all rows" writes them), so
    /// a NULL key's rows are counted and the hash is built over the kept
    /// keys alone. `share`'s is of every row grouped, the stored table's.
    pub fn totals_sql(
        &self,
        scan: Scan,
        source: &[ColumnInfo],
        kept: Option<(&str, &Filters)>,
    ) -> Result<String, GroupRefused> {
        let checked = self.check(source)?;
        let mut stored = None;
        if let Some((table, filters)) = kept {
            let condition = where_sql(filters, &checked.columns)
                .map_err(|(_, why)| GroupRefused::Filter(why))?;
            if let Some(condition) = condition {
                stored = Some((table, kept_groups(&checked, table, Some(&condition))));
            }
        }
        let semi = |rows: String, outer: &dyn Fn(usize) -> String| match &stored {
            Some((_, groups)) => format!(
                "SELECT * FROM ({rows}) {TOTALS_ROWS} SEMI JOIN ({groups}) {ALL_ROWS_GROUPS} \
                 ON {}",
                key_match(&checked, outer)
            ),
            None => rows,
        };
        let first = checked.keys.len();
        let cast = |at: usize, value: String| {
            format!(
                "CAST({value} AS {}) AS t{}",
                checked.columns[at].data_type,
                at - first
            )
        };
        let mut select = vec![cast(first, "count(*)".into())];
        if let Some(spread) = &checked.spread {
            let rows = spread_rows(&checked, spread, scan, stored.is_some(), true);
            let rows = semi(rows, &|at| format!("{TOTALS_ROWS}.k{at}"));
            select[0] = cast(first, "coalesce(sum(n), 0)".into());
            for at in 0..checked.columns.len() - first - 1 {
                select.push(cast(first + 1 + at, spread_cell(spread, at)));
            }
            return Ok(format!(
                "SELECT {} FROM (SELECT {} AS j, count(*) AS n{} FROM ({rows}) GROUP BY ALL)",
                select.join(", "),
                spread_column(spread),
                spread_value(spread),
            ));
        }
        // Each source column it reads, once, as `c<n>`: the keys' where
        // they're matched, and one at least, since a scan reads one.
        let mut read: Vec<&ColumnInfo> = Vec::new();
        if stored.is_some() || checked.summaries.iter().all(|(_, column)| column.is_none()) {
            for (_, column) in &checked.keys {
                alias(&mut read, column);
            }
        }
        if checked.share {
            let whole = match &stored {
                Some((table, _)) => format!(
                    "(SELECT sum({}) FROM {table})",
                    quote_identifier(&checked.columns[first].name)
                ),
                None => "nullif(count(*), 0)".into(),
            };
            select.push(cast(
                first + 1,
                format!("CAST(count(*) AS DOUBLE) * 100 / {whole}"),
            ));
        }
        let summaries = checked.first_summary();
        for (at, (summary, column)) in checked.summaries.iter().enumerate() {
            let operand = column
                .map(|column| summary.operand(alias(&mut read, column), column))
                .unwrap_or_default();
            select.push(cast(summaries + at, summary.sql(&operand, *column)));
        }
        let outer = |at: usize| {
            let (key, column) = checked.keys[at];
            let operand = format!(
                "{TOTALS_ROWS}.c{}",
                read.iter()
                    .position(|seen| seen.name == column.name)
                    .unwrap_or_default()
            );
            key.sql(&operand, column)
        };
        let rows = semi(rows_in_view(&checked, scan, &read), &outer);
        Ok(format!("SELECT {} FROM ({rows})", select.join(", ")))
    }

    /// The totals row's key cell (`docs/DECISIONS.md`, "Scope",
    /// 2026-12-07, "What the totals row draws"): "All 122 groups"; with
    /// `filtered` (a filter typed in the view) "35 of 122 groups"; one
    /// group, "1 group". A grouping by one period key (a pivot's one row
    /// key too) says its period ("All 70 years"), its NULL group named
    /// apart so the count is of periods ("All 69 years, and NULL"; under a
    /// filter, ", and NULL" where the filter keeps it; its NULL group alone,
    /// "NULL only").
    pub fn totals_words(&self, folded: &Folded, filtered: bool) -> String {
        let period = match self.keys.as_slice() {
            [key] => key.period,
            _ => None,
        };
        let (mut of, mut shown) = (folded.of, folded.shown);
        let null = match period {
            Some(_) => {
                of -= u64::from(folded.null_of);
                shown -= u64::from(folded.null_shown);
                if filtered {
                    folded.null_shown
                } else {
                    folded.null_of
                }
            }
            None => false,
        };
        let unit = |one: bool| match period {
            Some(period) => period.unit(one),
            None if one => "group",
            None => "groups",
        };
        // A period's groups all NULL: no period to count.
        if null && of == 0 {
            return "NULL only".into();
        }
        let mut words = if filtered {
            format!(
                "{} of {} {}",
                format_count(shown),
                format_count(of),
                unit(of == 1)
            )
        } else if of == 1 {
            format!("1 {}", unit(true))
        } else {
            format!("All {} {}", format_count(of), unit(false))
        };
        if null {
            words.push_str(", and NULL");
        }
        words
    }
}

/// The total of a grouped table's column folded from its cells, the
/// function over them: none for a key, an average's, a median's, or a
/// distinct count's.
fn fold(shown: Shown) -> Option<&'static str> {
    match shown {
        Shown::Key => None,
        Shown::Count | Shown::Share => Some("sum"),
        Shown::Summary(summary) | Shown::Cell(_, summary) => match summary {
            Summary::Count | Summary::CountOf(_) | Summary::Sum(_) => Some("sum"),
            Summary::Min(_) => Some("min"),
            Summary::Max(_) => Some("max"),
            Summary::Avg(_) | Summary::Median(_) | Summary::Distinct(_) => None,
        },
    }
}

/// The folded totals' columns over a stored table ([`Folded::read`]'s):
/// the groups `own` names a flag that keeps (all, with none), those `kept`
/// keeps, whether a NULL first key is among each, and a column past the
/// keys each, its total over the groups `kept` keeps where it folds (a
/// count's and a share's 0 over none), else NULL, in its column's type.
fn folded_columns(
    grouping: &Grouping,
    checked: &Checked,
    own: Option<&str>,
    kept: Option<&str>,
) -> String {
    let null = format!("{} IS NULL", quote_identifier(&checked.columns[0].name));
    let within = |flags: &[Option<&str>]| {
        let flags: Vec<&str> = flags.iter().flatten().copied().collect();
        if flags.is_empty() {
            String::new()
        } else {
            format!(" FILTER (WHERE {})", flags.join(" AND "))
        }
    };
    let mut select = vec![
        format!("count(*){} AS total_of", within(&[own])),
        format!("count(*){} AS total_shown", within(&[kept])),
        format!("count(*){} AS total_null_of", within(&[own, Some(&null)])),
        format!(
            "count(*){} AS total_null_shown",
            within(&[kept, Some(&null)])
        ),
    ];
    let first = checked.keys.len();
    let shown = grouping.shown();
    for (at, column) in checked.columns.iter().enumerate().skip(first) {
        let value = match fold(shown[at]) {
            Some(function) => {
                let total = format!(
                    "{function}({}){}",
                    quote_identifier(&column.name),
                    within(&[kept])
                );
                match shown[at] {
                    Shown::Count | Shown::Share => format!("coalesce({total}, 0)"),
                    Shown::Summary(Summary::CountOf(_))
                    | Shown::Cell(_, Summary::Count | Summary::CountOf(_)) => {
                        format!("coalesce({total}, 0)")
                    }
                    Shown::Summary(Summary::Sum(_)) | Shown::Cell(_, Summary::Sum(_))
                        if column.data_type == "DOUBLE" =>
                    {
                        float_sum(&quote_identifier(&column.name), &within(&[kept]))
                    }
                    _ => total,
                }
            }
            None => "NULL".into(),
        };
        select.push(format!(
            "CAST({value} AS {}) AS t{}",
            column.data_type,
            at - first
        ));
    }
    // Every distinct count's groups' counts added up: no fewer than the
    // distinct values its totals' read holds, each counted once a group
    // it's in ([`Folded::distinct`]).
    let distinct: Vec<String> = checked
        .columns
        .iter()
        .enumerate()
        .skip(first)
        .filter(|(at, _)| {
            matches!(
                shown[*at],
                Shown::Summary(Summary::Distinct(_)) | Shown::Cell(_, Summary::Distinct(_))
            )
        })
        .map(|(_, column)| {
            format!(
                "coalesce(sum({}){}, 0)",
                quote_identifier(&column.name),
                within(&[kept])
            )
        })
        .collect();
    select.push(format!(
        "CAST({} AS BIGINT) AS total_distinct",
        if distinct.is_empty() {
            "0".to_owned()
        } else {
            // Nested past a few: a flat chain of `+` runs out of WebKit's
            // stack.
            seiza_duckdb::sql::added(&distinct)
        }
    ));
    select.join(", ")
}

/// The keys of the groups a grouped table keeps, from `from` (a stored
/// table, or a grouping's SQL in brackets) under `kept`, a condition over
/// its columns: each key as `__tycho_g<n>`, kept by a `CASE` as the
/// source's rows are. What "Show all rows"' `EXISTS` and the totals' semi
/// join both read ([`key_match`]).
fn kept_groups(checked: &Checked, from: &str, kept: Option<&str>) -> String {
    let picks = (0..checked.keys.len())
        .map(|at| {
            format!(
                "{} AS {ALL_ROWS_KEY}{at}",
                quote_identifier(&checked.columns[at].name)
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    match kept {
        Some(kept) => format!(
            "SELECT {picks} FROM (SELECT *, {} AS {ALL_ROWS_KEEP} FROM {from}) WHERE {ALL_ROWS_KEEP}",
            keep_case(kept)
        ),
        None => format!("SELECT {picks} FROM {from}"),
    }
}

/// A row's keys matched against [`kept_groups`]' (as `__tycho_gs`), each
/// `IS NOT DISTINCT FROM`, so a NULL key's rows match its group: `outer`
/// writes key `n` of the row, a period's by the grouping's own expression.
fn key_match(checked: &Checked, outer: &dyn Fn(usize) -> String) -> String {
    (0..checked.keys.len())
        .map(|at| {
            format!(
                "{ALL_ROWS_GROUPS}.{ALL_ROWS_KEY}{at} IS NOT DISTINCT FROM {}",
                outer(at)
            )
        })
        .collect::<Vec<_>>()
        .join(" AND ")
}

/// The totals read from the rows ([`Grouping::totals_sql`]'s one row), a
/// value a column past the keys, as the table draws a cell.
pub fn totals_read(result: &QueryResult) -> Vec<CellValue<'static>> {
    (0..result.fields.len())
        .map(|at| owned(TallTablePage::value(result, 0, at)))
        .collect()
}

/// A drawn value kept past its page; none read is NULL.
fn owned(value: Option<CellValue<'_>>) -> CellValue<'static> {
    match value {
        None | Some(CellValue::Null) => CellValue::Null,
        Some(CellValue::Float(value)) => CellValue::Float(value),
        Some(CellValue::Float32(value)) => CellValue::Float32(value),
        Some(value) => CellValue::Text(std::borrow::Cow::Owned(value.to_string())),
    }
}

/// A grouped view's totals folded from its stored table
/// ([`Grouping::folded_totals_sql`], or the close of
/// [`Grouping::stored_rows_sql`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Folded {
    /// The groups of the view without a filter typed in it (`duplicates`'
    /// those that repeat).
    pub of: u64,
    /// The groups shown.
    pub shown: u64,
    /// Whether a group whose first key is NULL is among each.
    pub null_of: bool,
    pub null_shown: bool,
    /// A total a column past the keys, none where it isn't folded.
    pub values: Vec<Option<CellValue<'static>>>,
    /// Its distinct counts' groups' counts added up, a bound on the
    /// distinct values the totals' read holds (0 with none): what its
    /// estimate counts (`crate::peak::Build::Totals`).
    pub distinct: u64,
}

impl Folded {
    /// From `result`'s first row, its columns from `from` on, `folding` a
    /// column past the keys ([`Grouping::folding`]).
    pub fn read(result: &QueryResult, from: usize, folding: &[bool]) -> Result<Self, Unreadable> {
        if result.fields.len() < from + 5 + folding.len() {
            return Err(Unreadable(format!(
                "totals read {} columns for {}",
                result.fields.len().saturating_sub(from + 5),
                folding.len()
            )));
        }
        Ok(Self {
            of: count(result, 0, from)?,
            shown: count(result, 0, from + 1)?,
            null_of: count(result, 0, from + 2)? > 0,
            null_shown: count(result, 0, from + 3)? > 0,
            values: folding
                .iter()
                .enumerate()
                .map(|(at, folds)| {
                    folds.then(|| owned(TallTablePage::value(result, 0, from + 4 + at)))
                })
                .collect(),
            distinct: count(result, 0, from + 4 + folding.len())?,
        })
    }

    /// `duplicates`' totals with no filter typed in its view, from its
    /// stored read: the keys that repeat, and their rows.
    pub fn repeated(repeated: Repeated) -> Self {
        Self {
            of: repeated.keys,
            shown: repeated.keys,
            null_of: false,
            null_shown: false,
            values: vec![Some(CellValue::Text(repeated.rows.to_string().into()))],
            distinct: 0,
        }
    }
}

/// The grouping's `SELECT … GROUP BY`, unordered.
fn grouped_sql(checked: &Checked, scan: Scan) -> String {
    // Each source column it reads, once, as `c<n>`.
    let mut read: Vec<&ColumnInfo> = Vec::new();
    let mut select = Vec::new();
    for (at, (key, column)) in checked.keys.iter().enumerate() {
        let value = key.sql(&alias(&mut read, column), column);
        select.push(format!(
            "{value} AS {}",
            quote_identifier(&checked.columns[at].name)
        ));
    }
    let named = checked.keys.len();
    select.push(format!(
        "count(*) AS {}",
        quote_identifier(&checked.columns[named].name)
    ));
    // Of the rows grouped: the window runs over the groups, after the
    // `GROUP BY`, so a grouped view's own filter leaves it as it was.
    if checked.share {
        select.push(format!(
            "CAST(count(*) AS DOUBLE) * 100 / sum(count(*)) OVER () AS {}",
            quote_identifier(&checked.columns[named + 1].name)
        ));
    }
    let first = checked.first_summary();
    for (at, (summary, column)) in checked.summaries.iter().enumerate() {
        let operand = column
            .map(|column| summary.operand(alias(&mut read, column), column))
            .unwrap_or_default();
        select.push(format!(
            "{} AS {}",
            summary.sql(&operand, *column),
            quote_identifier(&checked.columns[first + at].name)
        ));
    }
    let rows = rows_in_view(checked, scan, &read);
    format!("SELECT {} FROM ({rows}) GROUP BY ALL", select.join(", "))
}

/// The rows in view, each source column of `read` as `c<n>`.
fn rows_in_view(checked: &Checked, scan: Scan, read: &[&ColumnInfo]) -> String {
    let columns: Vec<(String, String)> = read
        .iter()
        .enumerate()
        .map(|(at, column)| (quote_identifier(&column.name), format!("c{at}")))
        .collect();
    // A grouping with filters reads an unfiltered scan; one without keeps
    // the scan's own (the catalog's, already the view's).
    let scan = match &checked.condition {
        Some(condition) => scan.filtered(Some(condition.clone())),
        None => scan,
    };
    scan.kept_columns(&columns)
}

/// A pivot's rows in view: with `keys` each key as `k<n>` (its period's
/// value), the spread's value as `s`, and with `value` the column its one
/// value reads as `x`. Names of its own, so no column of the source's is
/// met.
fn spread_rows(checked: &Checked, spread: &Spread, scan: Scan, keys: bool, value: bool) -> String {
    let mut read: Vec<&ColumnInfo> = Vec::new();
    let mut select = Vec::new();
    let keys = if keys { checked.keys.as_slice() } else { &[] };
    for (at, (key, column)) in keys.iter().enumerate() {
        let key = key.sql(&alias(&mut read, column), column);
        select.push(format!("{key} AS k{at}"));
    }
    let operand = alias(&mut read, spread.column);
    select.push(format!("{} AS s", spread.value(&operand)));
    if value && let Some(column) = spread.value_column {
        let operand = spread.value.operand(alias(&mut read, column), column);
        select.push(format!("{operand} AS x"));
    }
    let rows = rows_in_view(checked, scan, &read);
    format!("SELECT {} FROM ({rows})", select.join(", "))
}

/// How many row keys there are, over [`spread_rows`], counted exactly:
/// `approx_count_distinct` strays up to a fifth either way (measured on
/// DuckDB 1.4.5: 123 keys read as 147, 20,000 as 15,676, 5 M as 4.29 M),
/// more than a cell's margin covers, and the exact count costs about the
/// same (`docs/DECISIONS.md`, "Scope", 2026-12-06). Through `hash`, so
/// several keys are one value and **a NULL key is counted** (`hash(NULL)`
/// is a value), as the pivot's row of it is. Two keys that hash alike
/// would count once: at 64 bits, about one in a million at 5 M keys, and
/// only ever under. A nested key is its text by then ([`Key::sql`]), which
/// it has to be: DuckDB hashes `[]`, `[NULL]`, and a NULL list alike, which
/// counted 4 keys for 6 groups (native DuckDB 1.4.5; `docs/DECISIONS.md`,
/// "Scope", 2026-12-20, "Three defects a nested column has today…").
fn row_keys(keys: &[(&Key, &ColumnInfo)]) -> String {
    let keys: Vec<String> = (0..keys.len()).map(|at| format!("k{at}")).collect();
    format!("count(DISTINCT hash({}))", keys.join(", "))
}

/// A pivot's SQL, "group, then spread", one statement
/// (`docs/DECISIONS.md`, "Scope", 2026-12-06): a `GROUP BY` of the row
/// keys and each row's column number `j` (a `CASE` over the values'
/// literals, **NULL a branch of its own:** a NULL fails every `=`, and
/// would fall to the `ELSE`, which is "Other"), then a column a number.
/// A `count`'s and a `distinct`'s cell with no rows is 0; any other
/// summary's stays NULL. Ordered as a grouping is: the row's count most
/// first, then the keys, NULL last.
fn pivot_sql(checked: &Checked, spread: &Spread, scan: Scan) -> Result<String, GroupRefused> {
    if spread.across.values.is_none() {
        return Err(GroupRefused::Unread);
    }
    let named = checked.keys.len();
    let keys = (0..named)
        .map(|at| format!("k{at}"))
        .collect::<Vec<_>>()
        .join(", ");
    let grouped = format!(
        "SELECT {keys}, {} AS j, count(*) AS n{} FROM ({}) GROUP BY ALL",
        spread_column(spread),
        spread_value(spread),
        spread_rows(checked, spread, scan, true, true)
    );
    let mut select: Vec<String> = (0..named)
        .map(|at| format!("k{at} AS {}", quote_identifier(&checked.columns[at].name)))
        .collect();
    select.push(format!(
        "CAST(sum(n) AS BIGINT) AS {}",
        quote_identifier(&checked.columns[named].name)
    ));
    for (at, cell) in checked.columns[named + 1..].iter().enumerate() {
        select.push(format!(
            "{} AS {}",
            spread_cell(spread, at),
            quote_identifier(&cell.name)
        ));
    }
    // By place: an output's name could be one of `g`'s own.
    let order = std::iter::once(format!("{} DESC", named + 1))
        .chain((1..=named).map(|at| format!("{at} NULLS LAST")))
        .collect::<Vec<_>>()
        .join(", ");
    Ok(format!(
        "WITH g AS ({grouped}) SELECT {} FROM g GROUP BY {keys} ORDER BY {order}",
        select.join(", ")
    ))
}

/// Each row's spread column's number, `j`, over [`spread_rows`]' `s`: a
/// `CASE` over the values' literals, **NULL a branch of its own** (a NULL
/// fails every `=`, and would fall to the `ELSE`, which is "Other"); past
/// the values, "Other"'s column where there is one, else none's.
fn spread_column(spread: &Spread) -> String {
    let other = spread.literals.len();
    let branches: String = spread
        .literals
        .iter()
        .enumerate()
        .map(|(at, literal)| match literal {
            None => format!(" WHEN s IS NULL THEN {at}"),
            Some(literal) => format!(" WHEN s = {literal} THEN {at}"),
        })
        .collect();
    if branches.is_empty() {
        other.to_string()
    } else {
        format!("CASE{branches} ELSE {other} END")
    }
}

/// The pivot's one value over [`spread_rows`]' `x`, as `v`, after a comma;
/// none for the count, which is `n`.
fn spread_value(spread: &Spread) -> String {
    match spread.value {
        Summary::Count => String::new(),
        summary => format!(", {} AS v", summary.sql("x", spread.value_column)),
    }
}

/// Spread column `at`'s cell over the rows grouped by `j`: a `count`'s and
/// a `distinct`'s with no rows 0, any other summary's NULL.
fn spread_cell(spread: &Spread, at: usize) -> String {
    match spread.value {
        Summary::Count => format!("coalesce(any_value(n) FILTER (WHERE j = {at}), 0)"),
        Summary::CountOf(_) | Summary::Distinct(_) => {
            format!("coalesce(any_value(v) FILTER (WHERE j = {at}), 0)")
        }
        _ => format!("any_value(v) FILTER (WHERE j = {at})"),
    }
}

/// `column`'s alias among those `read` reads, added if it's new.
fn alias<'a>(read: &mut Vec<&'a ColumnInfo>, column: &'a ColumnInfo) -> String {
    let at = read
        .iter()
        .position(|seen| seen.name == column.name)
        .unwrap_or_else(|| {
            read.push(column);
            read.len() - 1
        });
    format!("c{at}")
}

/// The grouped table's order: the count most first, then the keys.
fn order_by(checked: &Checked) -> String {
    let named = checked.keys.len();
    std::iter::once(format!(
        "{} DESC",
        quote_identifier(&checked.columns[named].name)
    ))
    .chain(
        checked.columns[..named]
            .iter()
            .map(|column| format!("{} NULLS LAST", quote_identifier(&column.name))),
    )
    .collect::<Vec<_>>()
    .join(", ")
}

/// `names` with each met before numbered (`count`, `count 2`), met as
/// DuckDB matches names ([`same_name`]): a key `Count` beside the count
/// would make a table DuckDB names `count_1`, whose `"count"` reads the key.
fn unique(names: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(names.len());
    for name in names {
        let mut candidate = name.clone();
        let mut n = 2;
        while out.iter().any(|met| same_name(met, &candidate)) {
            candidate = format!("{name} {n}");
            n += 1;
        }
        out.push(candidate);
    }
    out
}

/// The catalog's `duplicates`: the keys of one or more columns that
/// repeat, listed in `catalog::ENTRIES`; the grammar reads it as a step of
/// its own (`command::Step::Duplicates`), since it takes several columns.
pub const DUPLICATES: Entry = Entry {
    which: Which::Duplicates,
    name: "duplicates",
    hint: "Find the values that repeat",
    takes: Kind::ALL,
    parts: &[Part {
        name: "columns",
        kind: PartKind::Columns,
        optional: false,
    }],
    answers: Answers::LogAndView,
    example: "duplicates name, launch_date",
};

/// `duplicates` of `columns` over the rows `filters` keep, the view's it's
/// asked in: their grouping, and the filter on its count's column (named
/// as [`Grouping::count_column`] names it: `count 2` beside a key named
/// `count`) that keeps the keys that repeat. Its view is that grouping,
/// filtered.
pub fn duplicates(
    columns: &[String],
    filters: Filters,
    source: &[ColumnInfo],
) -> Result<(Grouping, Filter), GroupRefused> {
    let grouping = Grouping {
        share: false,
        ..Grouping::new(
            columns.iter().cloned().map(Key::column).collect(),
            Vec::new(),
            filters,
        )
    };
    let repeated = Filter {
        column: grouping.count_column(source)?,
        period: None,
        op: Op::Gt,
        value: Values::One(Value::Number(1.into())),
    };
    Ok((grouping, repeated))
}

/// `duplicates`' answer's SQL: how many keys of `columns` repeat
/// (`keys`), and the rows they're in (`rows`), over the rows in view of
/// `scan`, already filtered as the view is (the catalog's).
pub fn duplicates_sql(
    columns: &[String],
    scan: Scan,
    source: &[ColumnInfo],
) -> Result<String, GroupRefused> {
    let grouping = Grouping {
        share: false,
        ..Grouping::new(
            columns.iter().cloned().map(Key::column).collect(),
            Vec::new(),
            Vec::new(),
        )
    };
    let checked = grouping.check(source)?;
    let count = quote_identifier(&checked.columns[checked.keys.len()].name);
    Ok(format!(
        "SELECT count(*) AS keys, CAST(coalesce(sum({count}), 0) AS BIGINT) AS rows \
         FROM ({}) WHERE {count} > 1",
        grouped_sql(&checked, scan)
    ))
}

/// A group's "Show rows", as its cell's menu runs it (`docs/DECISIONS.md`,
/// "Scope", 2026-11-28): the `rows` command of its keys' values,
/// and how many rows it opens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GroupRows {
    pub line: String,
    pub rows: u64,
}

impl GroupRows {
    /// From a grouped table's row, whose first `keys` columns (by index)
    /// are its keys and the next its count: each key's value as `rows`
    /// reads it (a null `null`, a text quoted where the grammar would read
    /// it otherwise, `"null"` among them, a `FLOAT`'s its exact value as a
    /// double, which its filter compares; NaN's and an infinity's the word
    /// its cell draws). None for a row without them.
    pub fn of(row: &crate::row::RowValues, keys: usize) -> Option<Self> {
        let field = |index: usize| row.fields.iter().find(|field| field.index == index);
        let values = (0..keys)
            .map(|index| {
                let field = field(index)?;
                let Some(text) = &field.value else {
                    return Some("null".to_owned());
                };
                if field.kind != "number" {
                    return Some(crate::command::quote(text));
                }
                let number: f64 = match field.data_type.as_str() {
                    // Drawn as its shortest `f32` text, which as a double
                    // is another number.
                    "FLOAT" | "REAL" => f64::from(text.parse::<f32>().ok()?),
                    _ => text.parse().ok()?,
                };
                if !number.is_finite() {
                    return Some(crate::command::quote(text));
                }
                Some(match field.data_type.as_str() {
                    "FLOAT" | "REAL" => number.to_string(),
                    _ => text.clone(),
                })
            })
            .collect::<Option<Vec<_>>>()?;
        let rows = field(keys)?.value.as_deref()?.parse().ok()?;
        Some(Self {
            line: format!("rows {}", values.join(", ")),
            rows,
        })
    }
}

/// "Show rows" as a grouped view's cell's menu says and runs it
/// (`docs/DECISIONS.md`, "Scope", 2026-12-06, (6), and 2026-12-07): a
/// group's from any cell of a grouping, a key's, or the count's; one
/// cell's from a pivot's spread column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CellRows {
    /// The `rows` command a click runs; none where no rows are offered (a
    /// spread cell that is NULL, or a `count`'s or a `distinct`'s 0).
    pub line: Option<String>,
    /// Its item's words: "Show 2,176 rows" (a group's), "Show these 1,964
    /// rows" (a cell whose value is its rows' count), "Show this cell's
    /// rows" (any other value: the stored table keeps no count of them).
    pub label: Option<String>,
    /// A spread cell's place, the menu's head: its row's keys and its
    /// column (`country = China · orbit = Low Earth`); none for any other
    /// cell, whose head is its column and row.
    pub head: Option<String>,
    /// A spread cell's value as the head says it under its place: a
    /// number's exact text with its thousands apart (`1,964`,
    /// `-12,345.5`); any other as written; none for NULL, or any other
    /// cell.
    pub value: Option<String>,
    /// What the click opens, said under the menu's items
    /// ([`CellRows::opens`]); none until then.
    pub foot: Option<String>,
    /// An "Other" cell's spread, as its foot names it, how many values
    /// have columns, and whether NULL has one.
    #[serde(skip)]
    other: Option<(String, usize, bool)>,
}

/// `text`, a number as DuckDB writes it in digits, with its whole part's
/// thousands apart (`-12345.5` as `-12,345.5`); any other text as it is.
fn thousands(text: &str) -> String {
    let (sign, digits) = match text.strip_prefix('-') {
        Some(digits) => ("-", digits),
        None => ("", text),
    };
    let (whole, fraction) = match digits.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (digits, None),
    };
    let all_digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    if !all_digits(whole) || fraction.is_some_and(|fraction| !all_digits(fraction)) {
        return text.to_owned();
    }
    let mut out = String::from(sign);
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    if let Some(fraction) = fraction {
        out.push('.');
        out.push_str(fraction);
    }
    out
}

/// A group's item's words: "Show 2,176 rows", "Show 1 row".
fn show_words(rows: u64) -> String {
    let s = if rows == 1 { "" } else { "s" };
    format!("Show {} row{s}", format_count(rows))
}

impl CellRows {
    /// Its words alone, for the frame's fixture (`crate::frame`'s tests).
    #[cfg(test)]
    pub(crate) fn words(line: &str, label: &str, head: &str, value: &str, foot: &str) -> Self {
        Self {
            line: Some(line.into()),
            label: Some(label.into()),
            head: Some(head.into()),
            value: Some(value.into()),
            foot: Some(foot.into()),
            other: None,
        }
    }

    /// From a grouped table's row and the column pressed (its index; none
    /// for the row's group whatever the column). `across` is the pivot's
    /// spread as its chip names it ([`Grouping::across_name`]). None for a
    /// row [`GroupRows::of`] can't name.
    pub fn of(
        row: &crate::row::RowValues,
        grouping: &Grouping,
        column: Option<usize>,
        across: Option<&str>,
    ) -> Option<Self> {
        let keys = grouping.keys.len();
        // A key the page cut: its filter of the start would match no row,
        // so the menu says why in place of its item (`docs/DECISIONS.md`,
        // "Scope", 2026-12-20, "Past the cut…").
        if row
            .fields
            .iter()
            .any(|field| field.index < keys && field.cut)
        {
            return Some(Self {
                line: None,
                label: None,
                head: None,
                value: None,
                foot: Some(crate::nested::SHOW_CUT.to_owned()),
                other: None,
            });
        }
        let group = GroupRows::of(row, keys)?;
        let field = |index: usize| row.fields.iter().find(|field| field.index == index);
        let shown = grouping.shown();
        let pressed = column.and_then(|at| match shown.get(at) {
            Some(Shown::Cell(cell, summary)) => Some((field(at)?, *cell, *summary)),
            _ => None,
        });
        let Some((pressed, cell, summary)) = pressed else {
            return Some(Self {
                line: Some(group.line),
                label: Some(show_words(group.rows)),
                head: None,
                value: None,
                foot: None,
                other: None,
            });
        };
        let spread = grouping.across.as_ref()?;
        let across = across.unwrap_or(&spread.column);
        let mut head: Vec<String> = (0..keys)
            .map(|index| {
                let key = field(index)?;
                let value = key.shown.as_deref().or(key.value.as_deref());
                Some(format!("{} = {}", key.name, value.unwrap_or(NULL_LABEL)))
            })
            .collect::<Option<_>>()?;
        head.push(format!("{across} = {}", pressed.name));
        // A cell with rows: any but a NULL, and a 0 that counts them. A
        // count's, a `count(col)`'s, and a `distinct`'s 0 is the pivot's
        // empty cell (its SQL's `coalesce`), or rows whose column is all
        // NULL, which the stored table can't tell apart: none.
        let label = match (pressed.value.as_deref(), summary) {
            (None, _)
            | (Some("0"), Summary::Count | Summary::CountOf(_) | Summary::Distinct(_)) => None,
            (Some(value), Summary::Count) => Some(match value.parse::<u64>() {
                Ok(1) => "Show this 1 row".to_owned(),
                Ok(rows) => format!("Show these {} rows", format_count(rows)),
                Err(_) => "Show this cell's rows".to_owned(),
            }),
            _ => Some("Show this cell's rows".to_owned()),
        };
        let word = match cell {
            Cell::Null => "null".to_owned(),
            Cell::Other => "other".to_owned(),
            // The bare `other` is "Other"'s column: the text in quotes.
            Cell::Value(Value::Text(text)) if text.eq_ignore_ascii_case(OTHER_LABEL) => {
                crate::command::quoted(text)
            }
            Cell::Value(value) => crate::command::value_written(value),
        };
        let values = || spread.values.iter().flatten();
        Some(Self {
            line: label.as_ref().map(|_| format!("{}, {word}", group.line)),
            label,
            head: Some(head.join(" · ")),
            value: pressed.value.as_deref().map(thousands),
            foot: None,
            other: (cell == Cell::Other).then(|| {
                (
                    across.to_owned(),
                    values().filter(|value| **value != Value::Null).count(),
                    values().any(|value| *value == Value::Null),
                )
            }),
        })
    }

    /// Says what its click does: opens a view named `name`
    /// (`crate::views::rows_name` of the plan's keys), or shows the one
    /// of that name already `open` on the same rows, as Enter would; for
    /// "Other", which rows those are, and where NULL has a column, that
    /// its rows aren't among them.
    pub fn opens(&mut self, name: &str, open: bool) {
        if self.line.is_none() || self.head.is_none() {
            return;
        }
        let does = if open { "Shows" } else { "Opens" };
        self.foot = Some(match (&self.other, open) {
            (Some((across, shown, nulls)), _) => format!(
                "{does} \u{201c}{name}\u{201d}: every {across} but the {} shown.{}",
                format_count(*shown as u64),
                if *nulls {
                    " NULL is a column of its own, never in Other."
                } else {
                    ""
                }
            ),
            (None, true) => {
                format!("Shows \u{201c}{name}\u{201d}, a view already open on these rows.")
            }
            (None, false) => format!("Opens \u{201c}{name}\u{201d}, a view of its own."),
        });
    }
}

/// Where [`Grouping::stored_rows_sql`]'s folded totals start
/// ([`Folded::read`]).
pub const STORED_TOTALS: usize = 6;

/// What a stored grouping holds ([`Grouping::stored_rows_sql`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stored {
    pub groups: u64,
    /// The rows it grouped.
    pub rows: u64,
    /// Its groups of more than one row, and their rows.
    pub repeated: Repeated,
    /// Its largest group's count.
    pub most: u64,
    /// A pivot's largest cell from zero, where its cells hold numbers:
    /// the shade's whole range. 0 for any other.
    pub cell: f64,
}

impl Stored {
    pub fn read(result: &QueryResult) -> Result<Self, Unreadable> {
        Ok(Self {
            groups: count(result, 0, 0)?,
            rows: count(result, 0, 1)?,
            repeated: Repeated {
                keys: count(result, 0, 2)?,
                rows: count(result, 0, 3)?,
            },
            most: count(result, 0, 4)?,
            cell: match result.value(0, 5) {
                Some(seiza_duckdb::arrow::Value::Float(cell)) if cell.is_finite() => cell,
                // An infinite sum shades nothing.
                Some(seiza_duckdb::arrow::Value::Float(_)) => 0.0,
                other => return Err(Unreadable(format!("a largest cell read as {other:?}"))),
            },
        })
    }
}

/// What `duplicates` found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Repeated {
    /// The keys that repeat.
    pub keys: u64,
    /// The rows they're in.
    pub rows: u64,
}

impl Repeated {
    /// From [`duplicates_sql`]'s answer.
    pub fn read(result: &QueryResult) -> Result<Self, Unreadable> {
        Ok(Self {
            keys: count(result, 0, 0)?,
            rows: count(result, 0, 1)?,
        })
    }

    /// It in words, of `shown`, the columns as typed.
    pub fn words(&self, shown: &[&str]) -> String {
        let columns = crate::command::list(shown.iter().copied(), "and");
        let what = if shown.len() == 1 {
            "values"
        } else {
            "combinations"
        };
        match self.keys {
            0 if shown.len() == 1 => format!("{columns} is unique"),
            0 => format!("No combination of {columns} repeats"),
            1 => format!(
                "1 {} of {columns} repeats, in {} rows",
                &what[..what.len() - 1],
                format_count(self.rows)
            ),
            keys => format!(
                "{} {what} of {columns} repeat, in {} rows",
                format_count(keys),
                format_count(self.rows)
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use arrow::array::{ArrayRef, Float32Array, Float64Array, Int64Array, StringArray};
    use arrow::ipc::writer::StreamWriter;
    use arrow::record_batch::RecordBatch;

    use super::*;

    fn column(name: &str, data_type: &str) -> ColumnInfo {
        ColumnInfo::new(name, data_type)
    }

    /// GCAT's columns a grouping's tests read, as DuckDB types them.
    fn gcat() -> Vec<ColumnInfo> {
        vec![
            column("name", "VARCHAR"),
            column("object_type", "VARCHAR"),
            column("launch_date", "DATE"),
            column("launch_time", "TIMESTAMP"),
            column("owner", "VARCHAR"),
            column("end_date", "DATE"),
            column("orbit", "VARCHAR"),
            column("inclination_deg", "DOUBLE"),
            column("mass_kg", "DOUBLE"),
            column("country", "VARCHAR"),
            column("vehicle", "VARCHAR"),
            column("status", "VARCHAR"),
            column("orbit_class", "VARCHAR"),
        ]
    }

    /// `group <keys> across <column>`, its values not read.
    fn pivot(keys: Vec<Key>, across: Across) -> Grouping {
        Grouping {
            across: Some(across),
            ..Grouping::new(keys, Vec::new(), Vec::new())
        }
    }

    fn read(values: &[(&str, u64)], nulls: u64, of: u64) -> ValuesRead {
        ValuesRead {
            values: values
                .iter()
                .map(|(text, rows)| ((*text).to_owned(), *rows))
                .collect(),
            nulls,
            of,
            groups: 122,
        }
    }

    /// `sql` with every string literal's text taken out (`'…'`, a quote
    /// inside doubled), and what was inside each.
    fn without_literals(sql: &str) -> (String, Vec<String>) {
        let (mut rest, mut literals) = (String::new(), Vec::new());
        let mut chars = sql.chars().peekable();
        while let Some(c) = chars.next() {
            rest.push(c);
            if c != '\'' {
                continue;
            }
            let mut literal = String::new();
            loop {
                match chars.next() {
                    Some('\'') if chars.peek() == Some(&'\'') => {
                        chars.next();
                        literal.push('\'');
                    }
                    Some('\'') | None => break,
                    Some(c) => literal.push(c),
                }
            }
            rest.push('\'');
            literals.push(literal);
        }
        (rest, literals)
    }

    #[test]
    fn a_pivot_round_trips_as_json_and_reads_back_without_it() {
        let json = r#"{"keys":[{"column":"country"}],"across":{"column":"orbit","values":["Low Earth",null,"Geosynchronous"],"other":true,"of":9,"groups":122}}"#;
        let grouping: Grouping = serde_json::from_str(json).unwrap();
        let across = grouping.across.as_ref().unwrap();
        assert_eq!(
            across.values.as_deref().unwrap(),
            [
                Value::Text("Low Earth".into()),
                Value::Null,
                Value::Text("Geosynchronous".into())
            ]
        );
        assert_eq!((across.of, across.groups), (Some(9), Some(122)));
        assert_eq!(serde_json::to_string(&grouping).unwrap(), json);
        // Not read yet: its column, and its period.
        let unread = pivot(
            vec![Key::column("owner")],
            Across::new("launch_date", Some(Period::Year)),
        );
        assert_eq!(
            serde_json::to_string(&unread).unwrap(),
            r#"{"keys":[{"column":"owner"}],"across":{"column":"launch_date","period":"year"}}"#
        );
        // Without it, a plain grouping.
        let plain: Grouping = serde_json::from_str(r#"{"keys":[{"column":"country"}]}"#).unwrap();
        assert_eq!(plain.across, None);
        assert!(
            serde_json::from_str::<Grouping>(
                r#"{"keys":[{"column":"a"}],"across":{"column":"b","cap":99}}"#
            )
            .is_err()
        );
    }

    #[test]
    fn the_values_read_chooses_the_columns_and_their_order() {
        let orbit = column("orbit", "VARCHAR");
        // The most rows first, ties as the read gave them (by value);
        // NULL in its place by its rows.
        let mut across = Across::new("orbit", None);
        across.take(
            &read(&[("LEO", 900), ("GEO", 40), ("MEO", 40)], 41, 3),
            &orbit,
        );
        let texts = |across: &Across| -> Vec<String> {
            across
                .values
                .iter()
                .flatten()
                .map(Value::to_string)
                .collect()
        };
        assert_eq!(texts(&across), ["LEO", "null", "GEO", "MEO"]);
        assert!(!across.other);
        assert_eq!((across.of, across.groups), (Some(3), Some(122)));
        assert_eq!(across.columns(), 4);
        // NULL ranked under every value shown is last, and tied with one
        // comes after it; no NULL rows, no column.
        across.take(&read(&[("LEO", 900), ("GEO", 40)], 40, 2), &orbit);
        assert_eq!(texts(&across), ["LEO", "GEO", "null"]);
        across.take(&read(&[("LEO", 900)], 0, 1), &orbit);
        assert_eq!(texts(&across), ["LEO"]);
        // Past the cap: the first 24, NULL last before "Other" where it
        // ranks under them.
        let many: Vec<(String, u64)> = (0..ACROSS_READ)
            .map(|at| (format!("v{at:02}"), 1000 - at as u64))
            .collect();
        let many: Vec<(&str, u64)> = many
            .iter()
            .map(|(text, rows)| (text.as_str(), *rows))
            .collect();
        across.take(&read(&many, 5, 402), &orbit);
        assert_eq!(across.values.as_ref().unwrap().len(), ACROSS_CAP + 1);
        assert_eq!(texts(&across)[ACROSS_CAP - 1], "v23");
        assert_eq!(texts(&across)[ACROSS_CAP], "null");
        assert!(across.other);
        assert_eq!(across.columns(), ACROSS_CAP + 2);
        // A value holding a NUL is never a column: the next takes its
        // place, and its rows are "Other"'s.
        across.take(&read(&[("a\0b", 900), ("LEO", 40)], 0, 2), &orbit);
        assert_eq!(texts(&across), ["LEO"]);
        assert!(across.other);
        // A value read cut (`left(v, 1001)`) isn't the value: never a
        // column, its rows "Other"'s; one of the cap's length is whole.
        let whole = "w".repeat(crate::profile::VALUE_MOST);
        let cut = "c".repeat(crate::profile::VALUE_MOST + 1);
        across.take(&read(&[(&cut, 900), (&whole, 40)], 0, 2), &orbit);
        assert_eq!(texts(&across), [whole.as_str()]);
        assert!(across.other);
        // A period's: chosen by rows, drawn in time order, NULL last.
        let date = column("launch_date", "DATE");
        let mut years = Across::new("launch_date", Some(Period::Year));
        years.take(
            &read(
                &[
                    ("2024-01-01", 900),
                    ("1999-01-01", 300),
                    ("2010-01-01", 200),
                ],
                500,
                3,
            ),
            &date,
        );
        assert_eq!(
            texts(&years),
            ["1999-01-01", "2010-01-01", "2024-01-01", "null"]
        );
        // Hours as numbers, in their order; a date DuckDB writes outside
        // ISO's four digits passed over.
        let time = column("launch_time", "TIMESTAMP");
        let mut hours = Across::new("launch_time", Some(Period::Hour));
        hours.take(&read(&[("12", 9), ("3", 8), ("23", 7)], 0, 3), &time);
        assert_eq!(texts(&hours), ["3", "12", "23"]);
        assert_eq!(hours.values.as_ref().unwrap()[0], Value::Number(3.into()));
        years.take(
            &read(&[("0044-03-15 (BC)", 9), ("1999-01-01", 3)], 0, 2),
            &date,
        );
        assert_eq!(texts(&years), ["1999-01-01"]);
        assert!(years.other);
        // A `FLOAT`'s value as its exact double, which its literal compares.
        let float = column("f", "FLOAT");
        let mut floats = Across::new("f", None);
        floats.take(&read(&[("1.1", 9), ("nan", 3)], 0, 2), &float);
        assert_eq!(texts(&floats), ["1.100000023841858"]);
        assert!(floats.other);
        // Two decimals a double can't tell apart, and a time finer than a
        // literal holds, are passed over: "Other"'s, never a refusal or a
        // column no row falls in.
        let decimal = column("d", "DECIMAL(18,6)");
        let mut decimals = Across::new("d", None);
        decimals.take(
            &read(
                &[
                    ("123456789012.123456", 9),
                    ("123456789012.123457", 8),
                    ("1.500000", 7),
                ],
                0,
                3,
            ),
            &decimal,
        );
        assert_eq!(texts(&decimals), ["1.5"]);
        assert!(decimals.other);
        let huge = column("h", "HUGEINT");
        let mut huges = Across::new("h", None);
        huges.take(
            &read(
                &[("170141183460469231731687303715884105727", 9), ("7", 8)],
                0,
                2,
            ),
            &huge,
        );
        assert_eq!(texts(&huges), ["7"]);
        assert!(huges.other);
        let nanos = column("t", "TIMESTAMP_NS");
        let mut times = Across::new("t", None);
        times.take(
            &read(
                &[
                    ("2024-01-01 00:00:00.123456789", 9),
                    ("2024-01-01 00:00:00.5", 8),
                ],
                0,
                2,
            ),
            &nanos,
        );
        assert_eq!(texts(&times), ["2024-01-01 00:00:00.5"]);
        assert!(times.other);
    }

    #[test]
    fn carried_values_are_untrusted() {
        let text = |value: &str| Value::Text(value.into());
        // NULL's column and "Other" always follow; a value twice, once.
        let across =
            Across::carried("orbit", None, vec![text("LEO"), text("GEO"), text("LEO")]).unwrap();
        assert_eq!(
            across.values.as_deref().unwrap(),
            [text("LEO"), text("GEO"), Value::Null]
        );
        assert!(across.other);
        assert_eq!((across.of, across.groups), (None, None));
        // NULL named keeps its place.
        let across = Across::carried("orbit", None, vec![Value::Null, text("LEO")]).unwrap();
        assert_eq!(
            across.values.as_deref().unwrap(),
            [Value::Null, text("LEO")]
        );
        // Over the cap, in words naming it; NULL isn't counted.
        let mut many: Vec<Value> = (0..ACROSS_CAP).map(|at| text(&format!("v{at}"))).collect();
        many.push(Value::Null);
        assert!(Across::carried("orbit", None, many.clone()).is_ok());
        many.push(text("one more"));
        assert_eq!(
            Across::carried("orbit", None, many.clone())
                .unwrap_err()
                .to_string(),
            "A pivot takes at most 24 values, and this names 25."
        );
        // A state that holds as many is refused where its SQL is written.
        let mut state = pivot(vec![Key::column("country")], Across::new("orbit", None));
        state.across.as_mut().unwrap().values = Some(many);
        assert_eq!(
            state.columns(&gcat()).unwrap_err(),
            GroupRefused::TooManyValues(25)
        );
        // A NUL, as a filter's value is refused.
        assert_eq!(
            Across::carried("orbit", None, vec![text("a\0b")])
                .unwrap_err()
                .to_string(),
            "A value can't hold a NUL character."
        );
        // A value that isn't the column's type, where its SQL is written.
        let wrong = pivot(
            vec![Key::column("country")],
            Across::carried("mass_kg", None, vec![text("heavy")]).unwrap(),
        );
        assert_eq!(
            wrong.columns(&gcat()).unwrap_err().to_string(),
            "Heavy isn't a number."
        );
        // Two values the column compares as one are one: the second's
        // column would hold no row, and its "Show rows" the first's.
        let refused = |column: &str, period: Option<Period>, values: Vec<Value>| {
            pivot(
                vec![Key::column("country")],
                Across::carried(column, period, values).unwrap(),
            )
            .columns(&gcat())
            .map(|_| ())
            .map_err(|why| why.to_string())
        };
        let number = |json: &str| Value::Number(serde_json::from_str(json).unwrap());
        assert_eq!(
            refused("mass_kg", None, vec![number("1"), number("1.0")]),
            Err("A pivot's values name 1.0 twice.".into())
        );
        assert_eq!(
            refused("mass_kg", None, vec![number("1"), number("1.5")]),
            Ok(())
        );
        // A whole number however written; a FLOAT's as its header draws
        // it; a time to the microsecond its literal keeps.
        let wide = vec![column("country", "VARCHAR"), column("big", "UBIGINT")];
        let big = pivot(
            vec![Key::column("country")],
            Across::carried(
                "big",
                None,
                vec![number("10000000000000000000"), number("1e19")],
            )
            .unwrap(),
        );
        assert_eq!(
            big.columns(&wide).unwrap_err(),
            GroupRefused::ValueTwice("1e+19".into())
        );
        let floats = vec![column("country", "VARCHAR"), column("f", "FLOAT")];
        let single = pivot(
            vec![Key::column("country")],
            Across::carried(
                "f",
                None,
                vec![number("0.1"), number("0.10000000149011612")],
            )
            .unwrap(),
        );
        assert!(matches!(
            single.columns(&floats),
            Err(GroupRefused::ValueTwice(_))
        ));
        assert_eq!(
            refused(
                "launch_time",
                None,
                vec![
                    text("2024-01-01 00:00:00.0000001"),
                    text("2024-01-01 00:00:00.0000002")
                ]
            ),
            Err("A pivot's values name 2024-01-01 00:00:00.0000002 twice.".into())
        );
        // An infinity however spelled; NaN is "Other"'s.
        assert_eq!(
            refused("mass_kg", None, vec![text("inf"), text("Infinity")]),
            Err("A pivot's values name Infinity twice.".into())
        );
        assert_eq!(
            refused("mass_kg", None, vec![text("inf"), text("-inf")]),
            Ok(())
        );
        assert!(refused("mass_kg", None, vec![text("NaN")]).is_err());
        // A command's own list merges them, as it does a value spelled
        // twice: the first spelling kept.
        let mut merged = Across::carried(
            "mass_kg",
            None,
            vec![number("1"), number("1.0"), number("2")],
        )
        .unwrap();
        merged.merge_alike(&gcat()[8]);
        assert_eq!(
            merged.values.as_deref().unwrap(),
            [number("1"), number("2"), Value::Null]
        );
        assert_eq!(
            refused(
                "launch_time",
                None,
                vec![text("2024-01-01"), text("2024-01-01T00:00:00.000")]
            ),
            Err("A pivot's values name 2024-01-01T00:00:00.000 twice.".into())
        );
        assert_eq!(
            refused(
                "launch_time",
                None,
                vec![text("2024-01-01"), text("2024-01-01 00:00:00.5")]
            ),
            Ok(())
        );
        // A period's value is its start, or no row is in its column.
        assert_eq!(
            refused(
                "launch_date",
                Some(Period::Month),
                vec![text("2024-03-01"), text("2024-03-15")]
            ),
            Err("A pivot by month takes each month's first day, and 2024-03-15 isn't one.".into())
        );
        for (period, start, not) in [
            (Period::Year, "2024-01-01", "2024-02-01"),
            (Period::Quarter, "2024-04-01", "2024-05-01"),
            (Period::Week, "2024-03-04", "2024-03-05"),
        ] {
            assert_eq!(
                refused("launch_date", Some(period), vec![text(start)]),
                Ok(())
            );
            assert!(refused("launch_date", Some(period), vec![text(not)]).is_err());
        }
        assert_eq!(
            refused("launch_date", Some(Period::Day), vec![text("2024-03-15")]),
            Ok(())
        );
    }

    #[test]
    fn a_pivot_says_why_it_cant_be_made() {
        let source = gcat();
        let refused = |grouping: Grouping| grouping.columns(&source).unwrap_err().to_string();
        assert_eq!(
            refused(pivot(
                vec![Key::column("orbit")],
                Across::new("orbit", None)
            )),
            "orbit groups the rows already: a pivot spreads another column."
        );
        assert_eq!(
            refused(pivot(vec![Key::column("orbit")], Across::new("nope", None))),
            "There's no column nope."
        );
        assert_eq!(
            refused(pivot(
                vec![Key::column("orbit")],
                Across::new("owner", Some(Period::Year))
            )),
            r#"Year applies to a date or a time, and "owner" holds text."#
        );
        assert_eq!(
            refused(pivot(Vec::new(), Across::new("orbit", None))),
            "A grouping needs a column to group by."
        );
        let mut two = pivot(vec![Key::column("country")], Across::new("orbit", None));
        two.summaries = vec![
            Summary::Sum("mass_kg".into()),
            Summary::Median("mass_kg".into()),
        ];
        assert_eq!(refused(two.clone()), "A pivot takes one value.");
        // `count` beside one value is the row's own.
        two.summaries = vec![Summary::Count, Summary::Sum("mass_kg".into())];
        assert!(two.columns(&source).is_ok());
        let mut twice = pivot(vec![Key::column("country")], Across::new("orbit", None));
        twice.across.as_mut().unwrap().values =
            Some(vec![Value::Text("LEO".into()), Value::Text("LEO".into())]);
        assert_eq!(refused(twice), "A pivot's values name LEO twice.");
        // Before its values are read: its keys and its count, and no SQL.
        let unread = pivot(vec![Key::column("country")], Across::new("orbit", None));
        let names: Vec<String> = unread
            .columns(&source)
            .unwrap()
            .into_iter()
            .map(|column| column.name)
            .collect();
        assert_eq!(names, ["country", "count"]);
        assert_eq!(unread.shown(), [Shown::Key, Shown::Count]);
        assert_eq!(unread.cells(), 0);
        assert_eq!(
            unread.sql(Scan::parquet("f.parquet", 10), &source),
            Err(GroupRefused::Unread)
        );
        let mut read_in = unread.clone();
        read_in
            .across
            .as_mut()
            .unwrap()
            .take(&read(&[("LEO", 9)], 0, 1), &column("orbit", "VARCHAR"));
        assert_eq!(
            read_in.all_rows_sql(Scan::parquet("f.parquet", 10), &source, &Filters::new()),
            Err(GroupRefused::AllRows)
        );
    }

    #[test]
    fn a_pivots_sql_groups_then_spreads() {
        let mut grouping = pivot(vec![Key::column("country")], Across::new("orbit", None));
        grouping.filters = vec![filter(
            "object_type",
            Op::Eq,
            Values::One(Value::Text("Payload".into())),
        )]
        .into();
        grouping.across.as_mut().unwrap().take(
            &read(&[("Low Earth", 900), ("It's high", 40)], 41, 9),
            &column("orbit", "VARCHAR"),
        );
        let source = gcat();
        let scan = || Scan::parquet("tycho/file-1.parquet", 10);
        assert_eq!(
            grouping.sql(scan(), &source).unwrap(),
            "WITH g AS (SELECT k0, CASE WHEN s = 'Low Earth' THEN 0 WHEN s IS NULL THEN 1 \
             WHEN s = 'It''s high' THEN 2 ELSE 3 END AS j, count(*) AS n \
             FROM (SELECT c0 AS k0, c1 AS s FROM (SELECT c0, c1 FROM (SELECT \"country\" AS c0, \"orbit\" AS c1, \
             CASE WHEN (\"object_type\" = 'Payload') THEN true ELSE false END AS k \
             FROM read_parquet('tycho/file-1.parquet')) WHERE k)) GROUP BY ALL) \
             SELECT k0 AS \"country\", CAST(sum(n) AS BIGINT) AS \"count\", \
             coalesce(any_value(n) FILTER (WHERE j = 0), 0) AS \"c0\", \
             coalesce(any_value(n) FILTER (WHERE j = 1), 0) AS \"c1\", \
             coalesce(any_value(n) FILTER (WHERE j = 2), 0) AS \"c2\", \
             coalesce(any_value(n) FILTER (WHERE j = 3), 0) AS \"c3\" \
             FROM g GROUP BY k0 ORDER BY 2 DESC, 1 NULLS LAST"
        );
        let named: Vec<(String, String)> = grouping
            .columns(&source)
            .unwrap()
            .into_iter()
            .map(|column| (column.name, column.data_type))
            .collect();
        assert_eq!(named[2], ("c0".to_owned(), "BIGINT".to_owned()));
        assert_eq!(
            grouping.labels(&source).unwrap(),
            [
                "country",
                "count",
                "Low Earth",
                "NULL",
                "It's high",
                "Other"
            ]
        );
        let count = Summary::Count;
        let (low, high) = (
            Value::Text("Low Earth".into()),
            Value::Text("It's high".into()),
        );
        assert_eq!(
            grouping.shown(),
            [
                Shown::Key,
                Shown::Count,
                Shown::Cell(Cell::Value(&low), &count),
                Shown::Cell(Cell::Null, &count),
                Shown::Cell(Cell::Value(&high), &count),
                Shown::Cell(Cell::Other, &count),
            ]
        );
        // 122 row keys by four columns; it reads its keys' column and its
        // spread's.
        assert_eq!(grouping.cells(), 488);
        assert_eq!(grouping.columns_read(), 2);
        // A sum of floats holds two columns' worth, a decimal's one, and one
        // written twice is held once; a pivot's are its cells'.
        let priced = [
            ColumnInfo::new("owner", "VARCHAR"),
            ColumnInfo::new("ratio", "FLOAT"),
            ColumnInfo::new("price", "DECIMAL(10,2)"),
        ];
        let sum = |name: &str| Summary::Sum(name.into());
        let mut held = Grouping::new(
            vec![Key::column("owner")],
            vec![
                sum("ratio"),
                sum("price"),
                sum("ratio"),
                Summary::Avg("ratio".into()),
            ],
            Vec::new(),
        );
        assert_eq!((held.columns_read(), held.columns_held(&priced)), (3, 4));
        held.across = Some(Across::new("price", None));
        assert_eq!(held.columns_held(&priced), 3);
        // A median written twice is held once, and a pivot's cells show its
        // first summary alone.
        let median = |name: &str| Summary::Median(name.into());
        held.across = None;
        assert_eq!(held.medians(), 0);
        held.summaries = vec![
            sum("price"),
            median("ratio"),
            median("ratio"),
            median("price"),
        ];
        assert_eq!(held.medians(), 2);
        held.across = Some(Across::new("price", None));
        assert_eq!(held.medians(), 0);
        held.summaries.remove(0);
        assert_eq!(held.medians(), 1);
        // A sum's cell with no rows stays NULL; a distinct's is 0. Two
        // keys, a period's spread on a timestamp.
        let mut summed = pivot(
            vec![Key::by("launch_date", Period::Year), Key::column("owner")],
            Across::new("launch_time", Some(Period::Hour)),
        );
        summed.summaries = vec![Summary::Sum("mass_kg".into())];
        summed.across.as_mut().unwrap().take(
            &read(&[("12", 9)], 0, 1),
            &column("launch_time", "TIMESTAMP"),
        );
        let sql = summed.sql(scan(), &source).unwrap();
        assert!(sql.contains(
            "SELECT k0, k1, CASE WHEN s = 12 THEN 0 ELSE 1 END AS j, count(*) AS n, \
             CASE WHEN abs(sum(x)) < 1e15 THEN CAST(format('{:.15g}', fsum(x)) AS DOUBLE) ELSE sum(x) END AS v FROM \
             (SELECT CASE WHEN c0 IS NULL THEN NULL WHEN isfinite(c0) THEN make_date(year(c0), 1, 1) ELSE c0 END AS k0, c1 AS k1, \
             CASE WHEN c2 IS NULL THEN NULL ELSE hour(c2) END AS s, nullif(c3, 'nan'::DOUBLE) AS x FROM"
        ), "{sql}");
        assert!(
            sql.ends_with(
                "any_value(v) FILTER (WHERE j = 0) AS \"c0\" FROM g GROUP BY k0, k1 \
             ORDER BY 3 DESC, 1 NULLS LAST, 2 NULLS LAST"
            ),
            "{sql}"
        );
        assert_eq!(summed.columns(&source).unwrap()[3].data_type, "DOUBLE");
        summed.summaries = vec![Summary::Distinct("owner".into())];
        let sql = summed.sql(scan(), &source).unwrap();
        assert!(sql.contains("count(DISTINCT x) AS v"), "{sql}");
        assert!(
            sql.contains("coalesce(any_value(v) FILTER (WHERE j = 0), 0) AS \"c0\""),
            "{sql}"
        );
        // No value shown and no NULL: every row's column is the one past
        // them.
        let mut none = pivot(vec![Key::column("country")], Across::new("orbit", None));
        none.across
            .as_mut()
            .unwrap()
            .take(&read(&[("a\0b", 9)], 0, 1), &column("orbit", "VARCHAR"));
        let sql = none.sql(scan(), &source).unwrap();
        assert!(
            sql.contains("SELECT k0, 0 AS j, count(*) AS n FROM"),
            "{sql}"
        );
        assert_eq!(none.labels(&source).unwrap(), ["country", "count", "Other"]);
    }

    #[test]
    fn the_values_read_and_the_stored_check() {
        let grouping = pivot(
            vec![Key::column("country"), Key::by("launch_date", Period::Year)],
            Across::new("end_date", Some(Period::Month)),
        );
        let source = gcat();
        let sql = grouping
            .across_values_sql(Scan::parquet("f.parquet", 10), &source)
            .unwrap();
        assert_eq!(
            sql,
            "WITH r AS (SELECT c0 AS k0, CASE WHEN c1 IS NULL THEN NULL WHEN isfinite(c1) THEN make_date(year(c1), 1, 1) ELSE c1 END AS k1, \
             CASE WHEN c2 IS NULL THEN NULL WHEN isfinite(c2) THEN make_date(year(c2), month(c2), 1) ELSE c2 END AS s \
             FROM (SELECT c0, c1, c2 FROM (SELECT \"country\" AS c0, \"launch_date\" AS c1, \"end_date\" AS c2, true AS k FROM read_parquet('f.parquet')))), \
             d AS (SELECT s, count(*) AS n FROM r GROUP BY ALL) \
             SELECT CAST(NULL AS VARCHAR) AS v, \
             CAST(coalesce((SELECT max(n) FROM d WHERE s IS NULL), 0) AS BIGINT) AS n, \
             (SELECT count(*) FROM d WHERE s IS NOT NULL) AS \"values\", \
             (SELECT count(DISTINCT hash(k0, k1)) FROM r) AS groups, 0 AS place \
             UNION ALL \
             SELECT * FROM (SELECT left(CAST(CAST(s AS DATE) AS VARCHAR), 1001), n, CAST(NULL AS BIGINT), CAST(NULL AS BIGINT), \
             row_number() OVER (ORDER BY n DESC, s) AS place FROM d WHERE s IS NOT NULL) \
             WHERE place <= 48 ORDER BY place"
        );
        assert!(
            grouping
                .row_keys_sql(Scan::parquet("f.parquet", 10), &source)
                .unwrap()
                .starts_with("SELECT count(DISTINCT hash(k0, k1)) AS n FROM (SELECT c0 AS k0,")
        );
        // A nested key is its text, so counted by it: DuckDB hashes `[]`,
        // `[NULL]`, and a NULL list alike (4 keys for 6 groups).
        let mut lists = source.clone();
        lists.push(ColumnInfo::new("tags", "VARCHAR[]"));
        let by_tags = pivot(
            vec![Key::column("tags"), Key::column("country")],
            Across::new("orbit", None),
        );
        let scan = || Scan::parquet("f.parquet", 10);
        assert!(
            by_tags
                .row_keys_sql(scan(), &lists)
                .unwrap()
                .starts_with(
                    "SELECT count(DISTINCT hash(k0, k1)) AS n FROM (SELECT CAST(c0 AS VARCHAR) AS k0, c1 AS k1,"
                )
        );
        assert!(
            by_tags
                .across_values_sql(scan(), &lists)
                .unwrap()
                .starts_with("WITH r AS (SELECT CAST(c0 AS VARCHAR) AS k0, c1 AS k1,")
        );
        // A grouping has neither.
        let plain = Grouping::new(vec![Key::column("country")], Vec::new(), Vec::new());
        assert_eq!(
            plain.across_values_sql(Scan::parquet("f.parquet", 10), &source),
            Err(GroupRefused::Unread)
        );
        // The stored table's check reads the largest cell from zero; a
        // grouping's, and a pivot's of dates, 0.
        let mut counted = pivot(vec![Key::column("country")], Across::new("orbit", None));
        counted
            .across
            .as_mut()
            .unwrap()
            .take(&read(&[("LEO", 9)], 2, 3), &column("orbit", "VARCHAR"));
        let stored = counted.stored_rows_sql("tycho_view.g1", &source).unwrap();
        assert!(
            stored.contains(
                "coalesce(max(\"count\"), 0) AS most, CAST(greatest(coalesce(max(abs(\"c0\")), 0), \
             coalesce(max(abs(\"c1\")), 0), coalesce(max(abs(\"c2\")), 0)) AS DOUBLE) AS cell, "
            ),
            "{stored}"
        );
        counted.summaries = vec![Summary::Min("launch_date".into())];
        let stored = counted.stored_rows_sql("tycho_view.g1", &source).unwrap();
        assert!(stored.contains("CAST(0 AS DOUBLE) AS cell, "), "{stored}");
        let stored = plain.stored_rows_sql("tycho_view.g1", &source).unwrap();
        assert!(stored.contains("CAST(0 AS DOUBLE) AS cell, "), "{stored}");
    }

    /// The most terms of `sql` chained by `+` at one level of brackets:
    /// each is a level of DuckDB's parser, past WebKit's stack at about 77
    /// to 126 (`seiza_duckdb::sql::added`).
    fn longest_sum(sql: &str) -> usize {
        let (mut runs, mut longest) = (vec![1], 1);
        let mut quoted = false;
        for (at, c) in sql.char_indices() {
            match c {
                '"' => quoted = !quoted,
                _ if quoted => {}
                '(' => runs.push(1),
                ')' => drop(runs.pop()),
                '+' if sql[..at].ends_with(' ') => {
                    let run = runs.last_mut().expect("balanced");
                    *run += 1;
                    longest = longest.max(*run);
                }
                _ => {}
            }
        }
        longest
    }

    #[test]
    fn many_distinct_counts_are_added_as_a_tree() {
        let source: Vec<ColumnInfo> = std::iter::once(column("country", "VARCHAR"))
            .chain((0..200).map(|at| column(&format!("v{at}"), "VARCHAR")))
            .collect();
        let grouping = Grouping::new(
            vec![Key::column("country")],
            (0..200)
                .map(|at| Summary::Distinct(format!("v{at}")))
                .collect(),
            Vec::new(),
        );
        let stored = grouping.stored_rows_sql("tycho_view.g1", &source).unwrap();
        assert!(stored.contains("AS total_distinct"), "{stored}");
        // A run of 16 and the bracket after it, as the engine nests one.
        assert!(
            longest_sum(&stored) <= 17,
            "{} terms in a row",
            longest_sum(&stored)
        );
        let folded = grouping
            .folded_totals_sql("t", &source, &Filters::new(), &Filters::new())
            .unwrap();
        assert!(
            longest_sum(&folded) <= 17,
            "{} terms in a row",
            longest_sum(&folded)
        );
    }

    /// `columns` as DuckDB's answer.
    fn result(columns: Vec<(&str, ArrayRef)>) -> QueryResult {
        let batch = RecordBatch::try_from_iter(columns).unwrap();
        let mut out = Vec::new();
        let mut writer = StreamWriter::try_new(&mut out, &batch.schema()).unwrap();
        writer.write(&batch).unwrap();
        writer.finish().unwrap();
        drop(writer);
        seiza_duckdb::arrow::decode(out).unwrap()
    }

    fn ints(values: &[Option<i64>]) -> ArrayRef {
        Arc::new(Int64Array::from(values.to_vec()))
    }

    #[test]
    fn the_reads_answers_are_read_from_arrow() {
        // The values' read: the counts' row, then a row a value.
        let answer = result(vec![
            (
                "v",
                Arc::new(StringArray::from(vec![None, Some("Low Earth"), Some("")])) as ArrayRef,
            ),
            ("n", ints(&[Some(86), Some(62_823), Some(2)])),
            ("values", ints(&[Some(9), None, None])),
            ("groups", ints(&[Some(123), None, None])),
            ("place", ints(&[Some(0), Some(1), Some(2)])),
        ]);
        assert_eq!(
            ValuesRead::read(&answer).unwrap(),
            ValuesRead {
                values: vec![("Low Earth".into(), 62_823), (String::new(), 2)],
                nulls: 86,
                of: 9,
                groups: 123,
            }
        );
        // No value but NULL: the counts' row alone.
        let answer = result(vec![
            (
                "v",
                Arc::new(StringArray::from(vec![None::<&str>])) as ArrayRef,
            ),
            ("n", ints(&[Some(7)])),
            ("values", ints(&[Some(0)])),
            ("groups", ints(&[Some(1)])),
            ("place", ints(&[Some(0)])),
        ]);
        assert_eq!(
            ValuesRead::read(&answer).unwrap(),
            ValuesRead {
                values: Vec::new(),
                nulls: 7,
                of: 0,
                groups: 1,
            }
        );
        // The stored table's check, its largest cell with it.
        let one = |value: i64| ints(&[Some(value)]);
        let answer = result(vec![
            ("groups", one(122)),
            ("n", one(21_000)),
            ("keys", one(100)),
            ("repeated", one(20_978)),
            ("most", one(9_000)),
            (
                "cell",
                Arc::new(Float64Array::from(vec![8_700.5])) as ArrayRef,
            ),
        ]);
        let stored = Stored::read(&answer).unwrap();
        assert_eq!(
            (stored.groups, stored.rows, stored.most),
            (122, 21_000, 9_000)
        );
        assert_eq!(stored.cell, 8_700.5);
    }

    #[test]
    fn a_header_that_reads_as_tychos_own_is_quoted() {
        let own = vec!["country".to_owned(), "count".to_owned()];
        let text = |value: &str| label(&Value::Text(value.into()), &own, false);
        assert_eq!(text("Low Earth"), "Low Earth");
        assert_eq!(text("NULL"), "\"NULL\"");
        assert_eq!(text("null"), "\"null\"");
        assert_eq!(text("other"), "\"other\"");
        assert_eq!(text("Count"), "\"Count\"");
        assert_eq!(text("country"), "\"country\"");
        assert_eq!(text(""), "\"\"");
        // `NY` and `NY ` are two headers, and look it.
        assert_eq!(text("NY"), "NY");
        assert_eq!(text("NY "), "\"NY \"");
        assert_eq!(text(" "), "\" \"");
        assert_eq!(text("12\" pizza"), "\"12\"\" pizza\"");
        assert_eq!(text("\"NULL\""), "\"\"\"NULL\"\"\"");
        assert_eq!(label(&Value::Null, &own, false), "NULL");
        assert_eq!(label(&Value::Number(12.into()), &own, false), "12");
        assert_eq!(label(&Value::Bool(true), &own, false), "true");
        // A number's or a boolean's that reads as a key's header is quoted
        // too, or a filter on the spread column reads the key (a key named
        // `2020` across a year; one named `true` across a boolean).
        let numbered = vec!["2020".to_owned(), "TRUE".to_owned(), "count".to_owned()];
        assert_eq!(
            label(&Value::Number(2020.into()), &numbered, false),
            "\"2020\""
        );
        assert_eq!(label(&Value::Bool(true), &numbered, false), "\"true\"");
        assert_eq!(label(&Value::Number(2021.into()), &numbered, false), "2021");
        // A `FLOAT`'s header is its cells' number, not its literal's double.
        let floats = vec![column("k", "VARCHAR"), column("f", "FLOAT")];
        let mut by_float = pivot(vec![Key::column("k")], Across::new("f", None));
        by_float
            .across
            .as_mut()
            .unwrap()
            .take(&read(&[("1.1", 9)], 0, 1), &floats[1]);
        assert_eq!(by_float.labels(&floats).unwrap()[2], "1.1");
        assert!(
            by_float
                .sql(Scan::parquet("f.parquet", 10), &floats)
                .unwrap()
                .contains("WHEN s = '1.1'::FLOAT THEN 0")
        );
        // A spread column's SQL name gives way to a key named as one.
        // (In capitals: DuckDB's names ignore case.)
        let key = "c0".to_uppercase();
        let source = vec![column(&key, "VARCHAR"), column("s", "VARCHAR")];
        let mut grouping = pivot(vec![Key::column(&key)], Across::new("s", None));
        grouping
            .across
            .as_mut()
            .unwrap()
            .take(&read(&[("a", 2), ("b", 1)], 0, 2), &source[1]);
        let names: Vec<String> = grouping
            .columns(&source)
            .unwrap()
            .into_iter()
            .map(|column| column.name)
            .collect();
        assert_eq!(names, [key.as_str(), "count", "c0_", "c1"]);
    }

    /// The pivot's one security rule: a spread value is in the SQL only as
    /// `filter::literal`'s literal, never in an identifier, whether it was
    /// read or carried, and comes back as exactly its label.
    #[test]
    fn a_spread_value_is_only_ever_a_literal() {
        let hostile = [
            "it's",
            "a''b",
            "x'; DROP TABLE t; --",
            r"back\slash",
            "a -- comment",
            "two\nlines",
            "naïve ☄ 星",
            "",
            "select",
            "NULL",
            "say \"hi\"",
            "c0\" AS \"count",
        ];
        let plain: Vec<String> = (0..hostile.len()).map(|at| format!("plain{at}")).collect();
        let source = vec![column("k", "VARCHAR"), column("s", "VARCHAR")];
        let scan = || Scan::relation("SELECT * FROM t", 10);
        let read_of = |values: &[&str]| {
            let values: Vec<(&str, u64)> = values.iter().map(|value| (*value, 1)).collect();
            read(&values, 1, values.len() as u64)
        };
        let taken = |values: &[&str]| {
            let mut grouping = pivot(vec![Key::column("k")], Across::new("s", None));
            grouping
                .across
                .as_mut()
                .unwrap()
                .take(&read_of(values), &source[1]);
            grouping
        };
        let carried = |values: &[&str]| {
            let json = serde_json::to_string(values).unwrap();
            let values: Vec<Value> = serde_json::from_str(&json).unwrap();
            pivot(
                vec![Key::column("k")],
                Across::carried("s", None, values).unwrap(),
            )
        };
        let plain: Vec<&str> = plain.iter().map(String::as_str).collect();
        for (case, with, without) in [
            ("read", taken(&hostile), taken(&plain)),
            ("carried", carried(&hostile), carried(&plain)),
        ] {
            // The SQL but for its literals is the SQL of plain values: a
            // value changed nothing outside a literal.
            for sql in [
                |grouping: &Grouping, source: &[ColumnInfo], scan: Scan| grouping.sql(scan, source),
                |grouping: &Grouping, source: &[ColumnInfo], _: Scan| {
                    grouping.stored_rows_sql("tycho_view.g1", source)
                },
            ] {
                let (rest, literals) = without_literals(&sql(&with, &source, scan()).unwrap());
                let (plain_rest, plain_literals) =
                    without_literals(&sql(&without, &source, scan()).unwrap());
                assert_eq!(rest, plain_rest, "{case}");
                assert_eq!(literals.len(), plain_literals.len(), "{case}");
                // And each literal is exactly its value.
                if !literals.is_empty() {
                    assert_eq!(literals, hostile, "{case}");
                }
            }
            // Its columns' names are `c<n>`, whatever the values.
            let names: Vec<String> = with
                .columns(&source)
                .unwrap()
                .into_iter()
                .skip(2)
                .map(|column| column.name)
                .collect();
            let expected: Vec<String> = (0..names.len()).map(|at| format!("c{at}")).collect();
            assert_eq!(names, expected, "{case}");
            // The labels are the values, quoted where the rule says.
            let labels = with.labels(&source).unwrap();
            assert_eq!(
                labels[2..],
                [
                    "it's",
                    "a''b",
                    "x'; DROP TABLE t; --",
                    r"back\slash",
                    "a -- comment",
                    "two\nlines",
                    "naïve ☄ 星",
                    "\"\"",
                    "select",
                    "\"NULL\"",
                    "\"say \"\"hi\"\"\"",
                    "\"c0\"\" AS \"\"count\"",
                    "NULL",
                    "Other",
                ][..labels.len() - 2],
                "{case}"
            );
            // "Other"'s rows name them the same way.
            let rows = with.cell_rows(&[None], Cell::Other).unwrap();
            let condition = where_sql(&rows, &source).unwrap().unwrap();
            // In the fixed order, the list being a set.
            let (_, mut literals) = without_literals(&condition);
            let mut expected = hostile;
            literals.sort();
            expected.sort();
            assert_eq!(literals, expected, "{case}");
        }
        // A NUL is never a column, read (its rows "Other"'s) or carried
        // (refused).
        let nul = taken(&["a\0b", "fine"]);
        assert_eq!(nul.labels(&source).unwrap()[2..], ["fine", "NULL", "Other"]);
        assert!(!nul.sql(scan(), &source).unwrap().contains('\0'));
        assert!(Across::carried("s", None, vec![Value::Text("a\0b".into())]).is_err());
    }

    #[test]
    fn a_cells_rows_are_its_rows_and_its_columns() {
        let made_with = filter(
            "object_type",
            Op::Eq,
            Values::One(Value::Text("Payload".into())),
        );
        let mut grouping = pivot(vec![Key::column("country")], Across::new("orbit", None));
        grouping.filters = vec![made_with.clone()].into();
        grouping.across.as_mut().unwrap().take(
            &read(&[("Low Earth", 900), ("Geosynchronous", 40)], 41, 9),
            &column("orbit", "VARCHAR"),
        );
        let source = gcat();
        let china = [text("China")];
        let low = Value::Text("Low Earth".into());
        let key = filter("country", Op::Eq, Values::One(Value::Text("China".into())));
        assert_eq!(
            grouping
                .cell_rows(&china, Cell::Value(&low))
                .unwrap()
                .drawn(),
            [
                made_with.clone(),
                key.clone(),
                filter("orbit", Op::Eq, Values::One(low.clone())),
            ]
        );
        assert_eq!(
            grouping.cell_rows(&china, Cell::Null).unwrap().drawn()[2],
            filter("orbit", Op::IsNull, Values::None)
        );
        // "Other": none of the values shown, and not null beside it.
        let other = grouping.cell_rows(&china, Cell::Other).unwrap();
        assert_eq!(
            where_sql(&other.drawn()[2..].to_vec().into(), &source)
                .unwrap()
                .unwrap(),
            "(\"orbit\" IS NULL OR \"orbit\" NOT IN ('Geosynchronous', 'Low Earth')) AND (\"orbit\" IS NOT NULL)"
        );
        // A NULL row key's cell, and a count of values that isn't its keys'.
        assert_eq!(
            grouping.cell_rows(&[None], Cell::Null).unwrap().drawn()[1],
            filter("country", Op::IsNull, Values::None)
        );
        assert_eq!(grouping.cell_rows(&[], Cell::Null), None);
        // A grouping has no cells.
        let plain = Grouping::new(vec![Key::column("country")], Vec::new(), Vec::new());
        assert_eq!(plain.cell_rows(&china, Cell::Null), None);
        // A boolean takes no `not in`: its "Other" (a carried list's, of
        // the value it left out) is each value by `!=`, and applies.
        let flags = vec![column("k", "VARCHAR"), column("flag", "BOOLEAN")];
        let by_flag = pivot(
            vec![Key::column("k")],
            Across::carried("flag", None, vec![Value::Bool(true)]).unwrap(),
        );
        let other = by_flag.cell_rows(&[text("a")], Cell::Other).unwrap();
        assert_eq!(
            where_sql(&other.drawn()[1..].to_vec().into(), &flags)
                .unwrap()
                .unwrap(),
            "(\"flag\" IS DISTINCT FROM true) AND (\"flag\" IS NOT NULL)"
        );
        // A period's column compares the period, as a key's filter does,
        // "Other"'s too.
        let mut years = pivot(
            vec![Key::column("country")],
            Across::new("launch_date", Some(Period::Year)),
        );
        years.across.as_mut().unwrap().take(
            &read(&[("1999-01-01", 9), ("2024-01-01", 8)], 0, 70),
            &column("launch_date", "DATE"),
        );
        let year = Value::Text("1999-01-01".into());
        let rows = years.cell_rows(&china, Cell::Value(&year)).unwrap();
        let rows = rows.drawn();
        assert_eq!(rows[1].period, Some(Period::Year));
        assert_eq!(
            rows[1].sql(&source[2]).unwrap(),
            "CASE WHEN \"launch_date\" IS NULL THEN NULL WHEN isfinite(\"launch_date\") THEN make_date(year(\"launch_date\"), 1, 1) ELSE \"launch_date\" END = DATE '1999-01-01'"
        );
        let rows = years.cell_rows(&china, Cell::Other).unwrap();
        let rows = rows.drawn();
        let period = "CASE WHEN \"launch_date\" IS NULL THEN NULL WHEN isfinite(\"launch_date\") THEN make_date(year(\"launch_date\"), 1, 1) ELSE \"launch_date\" END";
        assert_eq!(
            rows[1].sql(&source[2]).unwrap(),
            format!("{period} IS NULL OR {period} NOT IN (DATE '1999-01-01', DATE '2024-01-01')")
        );
        assert_eq!(rows[2], filter("launch_date", Op::NotNull, Values::None));
    }

    fn filter(column: &str, op: Op, value: Values) -> Filter {
        Filter {
            column: column.into(),
            period: None,
            op,
            value,
        }
    }

    fn text(value: &str) -> Option<Value> {
        Some(Value::Text(value.into()))
    }

    fn number(value: i64) -> Option<Value> {
        Some(Value::Number(value.into()))
    }

    #[test]
    fn periods_read_and_take_their_columns() {
        assert_eq!(Period::read("YEAR"), Some(Period::Year));
        assert_eq!(Period::read("fortnight"), None);
        let date = column("launch_date", "DATE");
        let time = column("launch_time", "TIMESTAMP");
        assert!(Period::Year.takes(&date) && Period::Weekday.takes(&date));
        assert!(!Period::Hour.takes(&date) && Period::Hour.takes(&time));
        assert!(!Period::Year.takes(&column("orbit", "VARCHAR")));
        assert_eq!(
            Period::Hour.refusal(&date),
            r#"hour applies to a timestamp, and "launch_date" is a date"#
        );
        assert_eq!(
            Period::Year.refusal(&column("orbit", "VARCHAR")),
            r#"year applies to a date or a time, and "orbit" holds text"#
        );
        // Year to day are cast to a date, a timestamp's too.
        assert_eq!(Period::Year.result_type(), "DATE");
        assert_eq!(Period::Month.result_type(), "DATE");
        assert_eq!(Period::Hour.result_type(), "BIGINT");
    }

    #[test]
    fn a_period_keeps_its_null_and_a_zoned_time_is_utc() {
        let date = column("d", "DATE");
        assert_eq!(
            Period::Year.sql("c0", &date),
            "CASE WHEN c0 IS NULL THEN NULL WHEN isfinite(c0) THEN make_date(year(c0), 1, 1) ELSE c0 END"
        );
        for (period, start) in [
            (
                Period::Quarter,
                "make_date(year(c0), quarter(c0) * 3 - 2, 1)",
            ),
            (Period::Month, "make_date(year(c0), month(c0), 1)"),
            (Period::Week, "c0 - CAST(isodow(c0) - 1 AS INTEGER)"),
            (Period::Day, "c0"),
        ] {
            assert_eq!(
                period.sql("c0", &date),
                format!(
                    "CASE WHEN c0 IS NULL THEN NULL WHEN isfinite(c0) THEN {start} ELSE c0 END"
                )
            );
        }
        assert_eq!(
            Period::Weekday.sql("c0", &date),
            "CASE WHEN c0 IS NULL THEN NULL ELSE isodow(c0) END"
        );
        let zoned = column("t", "TIMESTAMP WITH TIME ZONE");
        assert_eq!(
            Period::Hour.sql("c0", &zoned),
            "CASE WHEN c0 IS NULL THEN NULL ELSE hour(CAST(c0 AS TIMESTAMP)) END"
        );
        assert_eq!(
            Period::Day.sql("c0", &zoned),
            "CASE WHEN c0 IS NULL THEN NULL ELSE CAST(date_trunc('day', CAST(c0 AS TIMESTAMP)) AS DATE) END"
        );
    }

    #[test]
    fn summaries_read_as_written() {
        assert_eq!(Summary::read("count"), Some(Summary::Count));
        assert_eq!(
            Summary::read("SUM(mass_kg)"),
            Some(Summary::Sum("mass_kg".into()))
        );
        assert_eq!(
            Summary::read("count(mass_kg)"),
            Some(Summary::CountOf("mass_kg".into()))
        );
        // A column's name keeps its own parentheses.
        assert_eq!(
            Summary::read("max(a (b))"),
            Some(Summary::Max("a (b)".into()))
        );
        assert_eq!(Summary::read("mode(x)"), None);
        assert_eq!(Summary::read("sum()"), None);
        assert_eq!(Summary::read("sum"), None);
        assert_eq!(
            Summary::Distinct("owner".into()).to_string(),
            "distinct(owner)"
        );
        for summary in Summary::FUNCTIONS {
            assert!(
                Summary::read(&format!("{summary}(x)")).is_some(),
                "{summary}"
            );
        }
    }

    #[test]
    fn a_grouping_round_trips_as_json() {
        let json = r#"{"keys":[{"column":"launch_date","period":"year"},{"column":"orbit"}],"summaries":["sum(mass_kg)","median(mass_kg)"],"filters":[{"column":"object_type","op":"=","value":"Payload"}]}"#;
        let grouping: Grouping = serde_json::from_str(json).unwrap();
        assert_eq!(
            grouping.keys,
            [Key::by("launch_date", Period::Year), Key::column("orbit")]
        );
        assert_eq!(grouping.summaries[1], Summary::Median("mass_kg".into()));
        assert_eq!(serde_json::to_string(&grouping).unwrap(), json);
        assert!(
            serde_json::from_str::<Grouping>(r#"{"keys":[],"summaries":["mode(x)"]}"#).is_err()
        );
        assert!(
            serde_json::from_str::<Grouping>(r#"{"keys":[{"column":"a","by":"year"}]}"#).is_err()
        );
    }

    #[test]
    fn a_groups_cell_menu_runs_rows_of_its_keys() {
        use crate::row::{Field, RowValues};

        let field = |index: usize, value: Option<&str>| Field {
            index,
            name: String::new(),
            drawn: String::new(),
            kind: "text",
            data_type: String::new(),
            hidden: false,
            value: value.map(str::to_owned),
            length: 0,
            cut: false,
            whole: false,
            shown: None,
        };
        // In the view's order, not the table's: a moved key is still found.
        let row = RowValues {
            rows: String::new(),
            row: 7,
            fields: vec![
                field(1, Some("Low Earth")),
                field(0, Some("2026-01-01")),
                field(2, Some("451")),
                field(3, Some("1.5")),
            ],
        };
        assert_eq!(
            GroupRows::of(&row, 2),
            Some(GroupRows {
                line: "rows 2026-01-01, \"Low Earth\"".into(),
                rows: 451
            })
        );
        // A null group, and a text that reads as the grammar's null.
        let row = RowValues {
            rows: String::new(),
            row: 0,
            fields: vec![field(0, None), field(1, Some("null")), field(2, Some("83"))],
        };
        assert_eq!(GroupRows::of(&row, 2).unwrap().line, "rows null, \"null\"");
        // A `FLOAT` key as its exact double; NaN and an infinity, their word.
        let number = |value: &str, data_type: &str| Field {
            kind: "number",
            data_type: data_type.into(),
            ..field(0, Some(value))
        };
        let row = RowValues {
            rows: String::new(),
            row: 0,
            fields: vec![number("1.1", "FLOAT"), field(1, Some("37"))],
        };
        assert_eq!(
            GroupRows::of(&row, 1).unwrap().line,
            "rows 1.100000023841858"
        );
        let row = RowValues {
            rows: String::new(),
            row: 0,
            fields: vec![number("12.5", "DOUBLE"), field(1, Some("3"))],
        };
        assert_eq!(GroupRows::of(&row, 1).unwrap().line, "rows 12.5");
        for (value, data_type) in [("NaN", "DOUBLE"), ("inf", "FLOAT"), ("-inf", "DOUBLE")] {
            let row = RowValues {
                rows: String::new(),
                row: 0,
                fields: vec![number(value, data_type), field(1, Some("3"))],
            };
            assert_eq!(
                GroupRows::of(&row, 1).unwrap().line,
                format!("rows {value}")
            );
        }
        // A count that isn't one is no group's.
        let row = RowValues {
            rows: String::new(),
            row: 0,
            fields: vec![field(0, Some("a")), field(1, None)],
        };
        assert_eq!(GroupRows::of(&row, 1), None);
    }

    #[test]
    fn the_grouped_tables_columns_are_named_for_the_visitor() {
        let grouping = Grouping::new(
            vec![Key::by("launch_date", Period::Year), Key::column("orbit")],
            vec![
                Summary::Count,
                Summary::Sum("mass_kg".into()),
                Summary::Sum("mass_kg".into()),
                Summary::Distinct("owner".into()),
                Summary::Median("launch_date".into()),
            ],
            Vec::new(),
        );
        let columns = grouping.columns(&gcat()).unwrap();
        let named: Vec<(&str, &str)> = columns
            .iter()
            .map(|column| (column.name.as_str(), column.data_type.as_str()))
            .collect();
        assert_eq!(
            named,
            [
                ("launch_date (year)", "DATE"),
                ("orbit", "VARCHAR"),
                ("count", "BIGINT"),
                ("share", "DOUBLE"),
                ("sum(mass_kg)", "DOUBLE"),
                ("distinct(owner)", "BIGINT"),
                // A median of dates falls between two.
                ("median(launch_date)", "TIMESTAMP"),
            ]
        );
        // Each column's role, in the same order: `count` once.
        let sum = Summary::Sum("mass_kg".into());
        let distinct = Summary::Distinct("owner".into());
        let median = Summary::Median("launch_date".into());
        assert_eq!(
            grouping.shown(),
            [
                Shown::Key,
                Shown::Key,
                Shown::Count,
                Shown::Share,
                Shown::Summary(&sum),
                Shown::Summary(&distinct),
                Shown::Summary(&median),
            ]
        );
        // `duplicates`' grouping has no share, and says so in its JSON.
        let (repeated, _) = duplicates(&["orbit".into()], Filters::new(), &gcat()).unwrap();
        assert_eq!(repeated.shown(), [Shown::Key, Shown::Count]);
        assert_eq!(repeated.columns(&gcat()).unwrap().len(), 2);
        let json = serde_json::to_value(&repeated).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "keys": [{ "column": "orbit" }], "share": false })
        );
        assert_eq!(serde_json::from_value::<Grouping>(json).unwrap(), repeated);
        // A key named `count` keeps its name, and the count takes a number.
        let source = vec![column("count", "BIGINT")];
        let grouping = Grouping::new(vec![Key::column("count")], Vec::new(), Vec::new());
        assert_eq!(grouping.count_column(&source).unwrap(), "count 2");
        // And one named `Count`: DuckDB matches names without regard to
        // ASCII case, so its `"count"` would read the key.
        let source = vec![column("Count", "BIGINT")];
        let grouping = Grouping::new(vec![Key::column("Count")], Vec::new(), Vec::new());
        assert_eq!(grouping.count_column(&source).unwrap(), "count 2");
        let (_, repeated) = duplicates(&["Count".into()], Filters::new(), &source).unwrap();
        assert_eq!(repeated.column, "count 2");
        // Two summaries DuckDB would name alike are two columns.
        let source = vec![
            column("k", "VARCHAR"),
            column("a", "BIGINT"),
            column("A", "BIGINT"),
        ];
        let grouping = Grouping::new(
            vec![Key::column("k")],
            vec![Summary::Sum("a".into()), Summary::Sum("A".into())],
            Vec::new(),
        );
        let names: Vec<String> = grouping
            .columns(&source)
            .unwrap()
            .into_iter()
            .map(|column| column.name)
            .collect();
        assert_eq!(names, ["k", "count", "share", "sum(a)", "sum(A) 2"]);
        // Drawn with a space, the number and the names left as they are.
        let made = grouping.columns(&source).unwrap();
        let of = crate::view::Of::Grouping(grouping);
        let from = crate::view::SourceView {
            kind: crate::view::SourceKind::Parquet,
            name: "a.parquet".into(),
            rows: 1,
            read: None,
            sheet: None,
        };
        let view = crate::view::Controller::made_of(from, &made, of);
        let drawn: Vec<String> = (0..made.len()).map(|index| view.drawn(index)).collect();
        assert_eq!(drawn, ["k", "count", "share", "sum (a)", "sum (A) 2"]);
        let zoned = vec![column("t", "TIMESTAMP WITH TIME ZONE")];
        let grouping = Grouping::new(vec![Key::by("t", Period::Hour)], Vec::new(), Vec::new());
        assert_eq!(grouping.columns(&zoned).unwrap()[0].name, "t (hour, UTC)");
    }

    #[test]
    fn a_column_named_rowid_is_refused_and_the_rows_are_counted() {
        let mut source = gcat();
        source.push(column("RowId", "BIGINT"));
        let grouping = Grouping::new(vec![Key::column("RowId")], Vec::new(), Vec::new());
        assert_eq!(
            grouping.columns(&source).unwrap_err().to_string(),
            "Its column RowId has a name the grouping keeps for itself."
        );
        // So does one under the grouping's own names' prefix, in any case:
        // "Show all rows" would read it as its own key and keep every row.
        let mut ours = gcat();
        ours.push(column("__TYCHO_G0", "BIGINT"));
        let grouping = Grouping::new(vec![Key::column("orbit")], Vec::new(), Vec::new());
        assert_eq!(
            grouping.columns(&ours).unwrap_err().to_string(),
            "Its column __TYCHO_G0 has a name the grouping keeps for itself."
        );
        // A summary of it is named for its function: no clash.
        let summed = Grouping::new(
            vec![Key::column("orbit")],
            vec![Summary::Sum("RowId".into())],
            Vec::new(),
        );
        assert!(summed.columns(&source).is_ok());
        let filtered = Grouping::new(
            vec![Key::column("orbit")],
            Vec::new(),
            vec![filter(
                "object_type",
                Op::Eq,
                Values::One(Value::Text("Payload".into())),
            )],
        );
        let sql = filtered
            .rows_sql(Scan::parquet("tycho/gcat.parquet", 71_431), &source)
            .unwrap();
        assert!(sql.starts_with("SELECT count(*) AS n FROM ("), "{sql}");
        assert!(sql.contains("Payload"), "{sql}");
    }

    #[test]
    fn a_grouping_says_why_it_cant_be_made() {
        let refused = |keys: Vec<Key>, summaries: Vec<Summary>| {
            Grouping::new(keys, summaries, Vec::new())
                .sql(Scan::parquet("f.parquet", 10), &gcat())
                .unwrap_err()
                .to_string()
        };
        assert_eq!(
            refused(Vec::new(), Vec::new()),
            "A grouping needs a column to group by."
        );
        assert_eq!(
            refused(vec![Key::column("nope")], Vec::new()),
            "There's no column nope."
        );
        assert_eq!(
            refused(vec![Key::by("launch_date", Period::Hour)], Vec::new()),
            r#"Hour applies to a timestamp, and "launch_date" is a date."#
        );
        assert_eq!(
            refused(vec![Key::by("orbit", Period::Year)], Vec::new()),
            r#"Year applies to a date or a time, and "orbit" holds text."#
        );
        assert_eq!(
            refused(
                vec![Key::column("orbit")],
                vec![Summary::Sum("owner".into())]
            ),
            "sum(owner) doesn't apply to a column that holds text."
        );
        assert_eq!(
            refused(
                vec![Key::column("orbit")],
                vec![Summary::Median("nope".into())]
            ),
            "There's no column nope."
        );
        let mut source = gcat();
        source.push(column("__tycho_g0", "VARCHAR"));
        assert!(matches!(
            Grouping::new(vec![Key::column("orbit")], Vec::new(), Vec::new())
                .sql(Scan::parquet("f.parquet", 10), &source),
            Err(GroupRefused::Reserved(_))
        ));
        // A filter it was made with on a column the file hasn't.
        let grouping = Grouping::new(
            vec![Key::column("orbit")],
            Vec::new(),
            vec![filter("gone", Op::IsNull, Values::None)],
        );
        assert_eq!(
            grouping
                .sql(Scan::parquet("f.parquet", 10), &gcat())
                .unwrap_err()
                .to_string(),
            "There's no column gone."
        );
    }

    #[test]
    fn the_sql_reads_each_column_once_through_the_case() {
        let grouping = Grouping::new(
            vec![Key::by("launch_date", Period::Year), Key::column("orbit")],
            vec![
                Summary::Sum("mass_kg".into()),
                Summary::Median("mass_kg".into()),
            ],
            vec![filter(
                "object_type",
                Op::Eq,
                Values::One(Value::Text("Payload".into())),
            )],
        );
        assert_eq!(
            grouping
                .sql(Scan::parquet("tycho/file-1.parquet", 10), &gcat())
                .unwrap(),
            "SELECT CASE WHEN c0 IS NULL THEN NULL WHEN isfinite(c0) THEN make_date(year(c0), 1, 1) ELSE c0 END AS \"launch_date (year)\", \
             c1 AS \"orbit\", count(*) AS \"count\", \
             CAST(count(*) AS DOUBLE) * 100 / sum(count(*)) OVER () AS \"share\", \
             CASE WHEN abs(sum(nullif(c2, 'nan'::DOUBLE))) < 1e15 THEN CAST(format('{:.15g}', fsum(nullif(c2, 'nan'::DOUBLE))) AS DOUBLE) ELSE sum(nullif(c2, 'nan'::DOUBLE)) END AS \"sum(mass_kg)\", \
             median(nullif(c2, 'nan'::DOUBLE)) AS \"median(mass_kg)\" \
             FROM (SELECT c0, c1, c2 FROM (SELECT \"launch_date\" AS c0, \"orbit\" AS c1, \"mass_kg\" AS c2, \
             CASE WHEN (\"object_type\" = 'Payload') THEN true ELSE false END AS k \
             FROM read_parquet('tycho/file-1.parquet')) WHERE k) GROUP BY ALL \
             ORDER BY \"count\" DESC, \"launch_date (year)\" NULLS LAST, \"orbit\" NULLS LAST"
        );
    }

    #[test]
    fn a_groups_rows_never_write_one_filter_twice() {
        // A view filtered `orbit = LEO`, grouped by orbit: its LEO
        // group's rows are that one filter, the rows of the view of
        // `orbit = LEO` already open, and the key still names them.
        let leo = filter("orbit", Op::Eq, Values::One(Value::Text("LEO".into())));
        let grouping = Grouping::new(vec![Key::column("orbit")], Vec::new(), vec![leo.clone()]);
        let rows = grouping.group_rows(&[text("LEO")]).unwrap();
        assert_eq!(rows.drawn(), std::slice::from_ref(&leo));
        assert_eq!(rows, Filters::from(vec![leo.clone()]));
        assert_eq!(
            grouping.key_filters(&[text("LEO")]).unwrap(),
            std::slice::from_ref(&leo)
        );
        // Another group's rows keep both (and keep no row: `orbit = LEO`
        // and `orbit = GEO`).
        assert_eq!(grouping.group_rows(&[text("GEO")]).unwrap().len(), 2);
        // Two keys in either order are one set of filters: the group of
        // `country, orbit` and the group of `orbit, country`.
        let by = |first: &str, second: &str| {
            Grouping::new(
                vec![Key::column(first), Key::column(second)],
                Vec::new(),
                Vec::new(),
            )
        };
        let one_way = by("country", "orbit").group_rows(&[text("CN"), text("LEO")]);
        let another = by("orbit", "country").group_rows(&[text("LEO"), text("CN")]);
        assert_eq!(one_way, another);
        assert_eq!(
            where_sql(&one_way.unwrap(), &gcat()),
            where_sql(&another.unwrap(), &gcat())
        );
        // A pivot's cell under a filter its column's value already is.
        let mut cells = pivot(vec![Key::column("country")], Across::new("orbit", None));
        cells.filters = vec![leo.clone()].into();
        let low = Value::Text("LEO".into());
        let cell = cells.cell_rows(&[text("CN")], Cell::Value(&low)).unwrap();
        assert_eq!(cell.len(), 2);
        assert_eq!(cell.drawn()[0], leo);
    }

    #[test]
    fn a_groups_rows_are_its_filters_and_its_keys() {
        let made_with = filter(
            "inclination_deg",
            Op::Ge,
            Values::One(Value::Number(90.into())),
        );
        let grouping = Grouping::new(
            vec![Key::by("launch_date", Period::Year), Key::column("orbit")],
            Vec::new(),
            vec![made_with.clone()],
        );
        let rows = grouping.group_rows(&[text("1999-01-01"), None]).unwrap();
        let rows = rows.drawn();
        assert_eq!(
            rows,
            [
                made_with,
                Filter {
                    column: "launch_date".into(),
                    period: Some(Period::Year),
                    op: Op::Eq,
                    value: Values::One(Value::Text("1999-01-01".into())),
                },
                filter("orbit", Op::IsNull, Values::None),
            ]
        );
        assert_eq!(grouping.group_rows(&[None]), None);
        let source = gcat();
        assert_eq!(
            rows[1].sql(&source[2]).unwrap(),
            "CASE WHEN \"launch_date\" IS NULL THEN NULL WHEN isfinite(\"launch_date\") THEN make_date(year(\"launch_date\"), 1, 1) ELSE \"launch_date\" END = DATE '1999-01-01'"
        );
        let weekday = Filter {
            period: Some(Period::Weekday),
            ..filter("launch_date", Op::Eq, Values::One(Value::Number(3.into())))
        };
        assert_eq!(
            weekday.sql(&source[2]).unwrap(),
            "CASE WHEN \"launch_date\" IS NULL THEN NULL ELSE isodow(\"launch_date\") END = 3"
        );
        // A period's value is read as the period's type.
        let wrong = Filter {
            period: Some(Period::Weekday),
            ..filter(
                "launch_date",
                Op::Eq,
                Values::One(Value::Text("1999-01-01".into())),
            )
        };
        assert!(wrong.sql(&source[2]).is_err());
        let on_text = Filter {
            period: Some(Period::Year),
            ..filter("orbit", Op::IsNull, Values::None)
        };
        assert_eq!(
            on_text.sql(&source[6]).unwrap_err().to_string(),
            r#"year applies to a date or a time, and "orbit" holds text"#
        );
        // As JSON, the period beside the column.
        assert_eq!(
            serde_json::to_string(&rows[1]).unwrap(),
            r#"{"column":"launch_date","period":"year","op":"=","value":"1999-01-01"}"#
        );
    }

    #[test]
    fn every_groups_rows_are_an_exists_on_its_keys() {
        let (grouping, repeated) = duplicates(&["name".into()], Filters::new(), &gcat()).unwrap();
        let condition = grouping
            .all_rows_sql(
                Scan::parquet("f.parquet", 10),
                &gcat(),
                &vec![repeated].into(),
            )
            .unwrap();
        assert!(condition.starts_with("EXISTS (SELECT 1 FROM (SELECT \"name\" AS __tycho_g0 FROM (SELECT *, CASE WHEN (\"count\" > 1) THEN true ELSE false END AS __tycho_gk FROM (SELECT c0 AS \"name\", count(*) AS \"count\" FROM"), "{condition}");
        assert!(
            condition.ends_with(
                ") WHERE __tycho_gk) __tycho_gs WHERE __tycho_gs.__tycho_g0 IS NOT DISTINCT FROM \"name\")"
            ),
            "{condition}"
        );
        // A key named as the SQL's own short names (`k`, `g`) is the
        // source's: the subquery's names are reserved ones.
        let source = vec![column("k", "BOOLEAN"), column("g", "INTEGER")];
        let grouping = Grouping::new(
            vec![Key::column("k"), Key::column("g")],
            Vec::new(),
            Vec::new(),
        );
        let condition = grouping
            .all_rows_sql(Scan::parquet("f.parquet", 10), &source, &Filters::new())
            .unwrap();
        assert!(
            condition.ends_with("__tycho_gs.__tycho_g0 IS NOT DISTINCT FROM \"k\" AND __tycho_gs.__tycho_g1 IS NOT DISTINCT FROM \"g\")"),
            "{condition}"
        );
        // `duplicates` of a column named `count` filters the count, `count 2`.
        let source = vec![column("count", "BIGINT")];
        let (_, repeated) = duplicates(&["count".into()], Filters::new(), &source).unwrap();
        assert_eq!(repeated.column, "count 2");
        // The filters it was made with keep the outer rows too, and a
        // period's key is matched through its period.
        let made_with = filter("orbit", Op::NotNull, Values::None);
        let grouping = Grouping::new(
            vec![Key::by("end_date", Period::Year)],
            Vec::new(),
            vec![made_with],
        );
        let condition = grouping
            .all_rows_sql(Scan::parquet("f.parquet", 10), &gcat(), &Filters::new())
            .unwrap();
        assert!(
            condition.starts_with("((\"orbit\" IS NOT NULL)) AND EXISTS"),
            "{condition}"
        );
        assert!(condition.ends_with(
            "__tycho_gs WHERE __tycho_gs.__tycho_g0 IS NOT DISTINCT FROM CASE WHEN \"end_date\" IS NULL THEN NULL WHEN isfinite(\"end_date\") THEN make_date(year(\"end_date\"), 1, 1) ELSE \"end_date\" END)"
        ), "{condition}");
    }

    #[test]
    fn a_nested_column_groups_counts_and_spreads_by_its_whole_text() {
        const TEXT: &str = "CAST(c0 AS VARCHAR)";
        for data_type in crate::nested::TYPES {
            let mut source = gcat();
            source.push(column("tags", data_type));
            let scan = || Scan::parquet("f.parquet", 10);
            // Its key, its distinct count, and `count` of it, which is of
            // the values that aren't null.
            let grouping = Grouping::new(
                vec![Key::column("tags")],
                vec![
                    Summary::Distinct("tags".into()),
                    Summary::CountOf("tags".into()),
                ],
                Vec::new(),
            );
            let sql = grouping.sql(scan(), &source).unwrap();
            assert!(
                sql.starts_with(&format!("SELECT {TEXT} AS \"tags\", count(*)")),
                "{sql}"
            );
            assert!(sql.contains(&format!("count(DISTINCT {TEXT})")), "{sql}");
            assert!(sql.contains("count(c0)"), "{sql}");
            // Its table's column goes on saying it was nested.
            assert_eq!(grouping.columns(&source).unwrap()[0].data_type, *data_type);
            // "Show rows" and "Show all rows" match by the same cast, and so
            // do the totals.
            let rows = grouping.group_rows(&[text("[a]")]).unwrap();
            assert_eq!(
                where_sql(&rows, &source).unwrap().as_deref(),
                Some("(CAST(\"tags\" AS VARCHAR) = '[a]')")
            );
            let all = grouping
                .all_rows_sql(scan(), &source, &Filters::new())
                .unwrap();
            assert!(
                all.ends_with("IS NOT DISTINCT FROM CAST(\"tags\" AS VARCHAR))"),
                "{all}"
            );
            let kept = Filters::from(vec![filter(
                "count",
                Op::Gt,
                Values::One(Value::Number(1.into())),
            )]);
            let totals = grouping
                .totals_sql(scan(), &source, Some(("tycho_view.g1", &kept)))
                .unwrap();
            assert!(
                totals.contains("IS NOT DISTINCT FROM CAST(__tycho_gr.c0 AS VARCHAR)")
                    && totals.contains(&format!("count(DISTINCT {TEXT})")),
                "{totals}"
            );
            // Spread across, summarized in a pivot, and `duplicates`.
            let mut spread = pivot(vec![Key::column("orbit")], Across::new("tags", None));
            spread.summaries = vec![Summary::Distinct("tags".into())];
            spread
                .across
                .as_mut()
                .unwrap()
                .take(&read(&[("[a]", 9)], 2, 3), &column("tags", data_type));
            let sql = spread.sql(scan(), &source).unwrap();
            assert!(
                sql.contains("CAST(c1 AS VARCHAR) AS s, CAST(c1 AS VARCHAR) AS x")
                    && sql.contains("WHEN s = '[a]' THEN 0"),
                "{sql}"
            );
            assert!(
                duplicates_sql(&["tags".into(), "orbit".into()], scan(), &source)
                    .unwrap()
                    .contains(&format!("SELECT {TEXT} AS \"tags\", c1 AS \"orbit\""))
            );
            // It has no sum, least, or median, and no period.
            for summary in ["sum(tags)", "min(tags)", "median(tags)"] {
                assert_eq!(
                    Grouping::new(
                        vec![Key::column("orbit")],
                        vec![Summary::read(summary).unwrap()],
                        Vec::new()
                    )
                    .columns(&source)
                    .unwrap_err()
                    .to_string(),
                    format!("{summary} doesn't apply to a column that holds a nested value.")
                );
            }
            assert!(!Period::Year.takes(&column("tags", data_type)));
        }
        // A flat key is its value, a UUID's too.
        let mut source = gcat();
        source.push(column("uid", "UUID"));
        let sql = Grouping::new(vec![Key::column("uid")], Vec::new(), Vec::new())
            .sql(Scan::parquet("f.parquet", 10), &source)
            .unwrap();
        assert!(sql.starts_with("SELECT c0 AS \"uid\""), "{sql}");
    }

    #[test]
    fn duplicates_answer_how_many_repeat() {
        let sql = duplicates_sql(
            &["name".into(), "owner".into()],
            Scan::parquet("f.parquet", 10),
            &gcat(),
        )
        .unwrap();
        assert!(sql.starts_with("SELECT count(*) AS keys, CAST(coalesce(sum(\"count\"), 0) AS BIGINT) AS rows FROM (SELECT c0 AS \"name\", c1 AS \"owner\""), "{sql}");
        assert!(sql.ends_with("GROUP BY ALL) WHERE \"count\" > 1"), "{sql}");
        // Counted alone: no share is worked out for it.
        assert!(!sql.contains("share"), "{sql}");
        let words = |keys, rows, shown: &[&str]| Repeated { keys, rows }.words(shown);
        assert_eq!(
            words(1311, 34811, &["name"]),
            "1,311 values of name repeat, in 34,811 rows"
        );
        assert_eq!(words(1, 2, &["name"]), "1 value of name repeats, in 2 rows");
        assert_eq!(words(0, 0, &["name"]), "name is unique");
        assert_eq!(
            words(1327, 34751, &["name", "object_type"]),
            "1,327 combinations of name and object_type repeat, in 34,751 rows"
        );
        assert_eq!(
            words(0, 0, &["a", "b"]),
            "No combination of a and b repeats"
        );
    }

    /// The counts to keep, as SQL for native DuckDB: for each kind of key
    /// (one, several, a period, NULL, a period's NULL, a zoned time, under
    /// filters), a group's count and its rows' count; for "Show all rows"
    /// and `duplicates`, the rows the groups hold and the rows the condition
    /// keeps. One JSON line each, `{"case", "expected", "actual"}`, then
    /// `{"cases": n}`, which
    /// `data/group-check.ts` runs and compares (`just tycho group-check`).
    #[test]
    #[ignore]
    fn print_group_checks() {
        let file = std::env::var("TYCHO_GROUP_FILE").unwrap();
        let mut source = gcat();
        source.push(column("zoned", "TIMESTAMP WITH TIME ZONE"));
        let from = format!(
            "SELECT *, CAST(launch_time AS TIMESTAMPTZ) AS zoned FROM read_parquet({})",
            seiza_duckdb::sql::string_literal(&file)
        );
        let scan = || Scan::relation(&from, 71_431);
        let printed = std::cell::Cell::new(0);
        let line = |case: &str, expected: String, actual: String| {
            printed.set(printed.get() + 1);
            println!(
                "{}",
                serde_json::json!({ "case": case, "expected": expected, "actual": actual })
            );
        };
        // Each period of a date, the ones no timestamp holds among them,
        // against its first day written by hand.
        let dates = [
            (
                "2020-05-07",
                ["2020-01-01", "2020-04-01", "2020-05-01", "2020-05-04"],
            ),
            (
                "2021-01-03",
                ["2021-01-01", "2021-01-01", "2021-01-01", "2020-12-28"],
            ),
            (
                "300000-08-09",
                [
                    "300000-01-01",
                    "300000-07-01",
                    "300000-08-01",
                    "300000-08-07",
                ],
            ),
            (
                "5881580-07-10",
                [
                    "5881580-01-01",
                    "5881580-07-01",
                    "5881580-07-01",
                    "5881580-07-07",
                ],
            ),
            (
                "0044-03-15 (BC)",
                [
                    "0044-01-01 (BC)",
                    "0044-01-01 (BC)",
                    "0044-03-01 (BC)",
                    "0044-03-11 (BC)",
                ],
            ),
            ("infinity", ["infinity"; 4]),
            ("-infinity", ["-infinity"; 4]),
        ];
        for (at, period) in [
            Period::Year,
            Period::Quarter,
            Period::Month,
            Period::Week,
            Period::Day,
        ]
        .into_iter()
        .enumerate()
        {
            let rows: Vec<String> = dates
                .iter()
                .map(|(date, starts)| {
                    let start = starts.get(at).unwrap_or(date);
                    format!("(DATE '{date}', DATE '{start}')")
                })
                .collect();
            line(
                &format!("each {period} of a date, far ones too"),
                format!("SELECT {}", rows.len() + 1),
                format!(
                    "SELECT count(*) FROM (VALUES {}, (NULL, NULL)) t(d, start) WHERE {} IS NOT DISTINCT FROM start",
                    rows.join(", "),
                    period.sql("d", &column("d", "DATE"))
                ),
            );
        }
        // A group's count, read from the grouped table by its own columns
        // (no period: the grouped column is the period's value), against
        // its rows' count through `group_rows`.
        let group = |case: &str, grouping: Grouping, values: Vec<Option<Value>>| {
            let columns = grouping.columns(&source).unwrap();
            let picked: Filters = values
                .iter()
                .enumerate()
                .map(|(at, value)| match value {
                    None => filter(&columns[at].name, Op::IsNull, Values::None),
                    Some(value) => filter(&columns[at].name, Op::Eq, Values::One(value.clone())),
                })
                .collect();
            let picked = where_sql(&picked, &columns).unwrap().unwrap();
            let count = quote_identifier(&grouping.count_column(&source).unwrap());
            let expected = format!(
                "SELECT {count} AS n FROM ({}) WHERE {picked}",
                grouping.sql(scan(), &source).unwrap()
            );
            let rows = grouping.group_rows(&values).unwrap();
            let condition = where_sql(&rows, &source).unwrap();
            let actual = format!(
                "SELECT count(*) AS n FROM ({})",
                scan().filtered(condition).kept("1")
            );
            line(case, expected, actual);
        };
        group(
            "one key",
            Grouping::new(vec![Key::column("object_type")], Vec::new(), Vec::new()),
            vec![text("Payload")],
        );
        group(
            "two keys",
            Grouping::new(
                vec![Key::column("owner"), Key::column("object_type")],
                Vec::new(),
                Vec::new(),
            ),
            vec![text("SpaceX/Seattle"), text("Payload")],
        );
        group(
            "a key's NULL",
            Grouping::new(vec![Key::column("orbit")], Vec::new(), Vec::new()),
            vec![None],
        );
        for (period, value) in [
            (Period::Year, text("1999-01-01")),
            (Period::Quarter, text("1999-04-01")),
            (Period::Month, text("1999-04-01")),
            (Period::Week, text("1999-04-05")),
            (Period::Day, text("1957-10-04")),
            (Period::Weekday, number(3)),
        ] {
            group(
                &format!("launch_date by {period}"),
                Grouping::new(vec![Key::by("launch_date", period)], Vec::new(), Vec::new()),
                vec![value],
            );
        }
        group(
            "launch_time by hour",
            Grouping::new(
                vec![Key::by("launch_time", Period::Hour)],
                Vec::new(),
                Vec::new(),
            ),
            vec![number(12)],
        );
        group(
            "launch_time by month",
            Grouping::new(
                vec![Key::by("launch_time", Period::Month)],
                Vec::new(),
                Vec::new(),
            ),
            vec![text("1999-04-01")],
        );
        group(
            "a period's NULL",
            Grouping::new(
                vec![Key::by("end_date", Period::Year)],
                Vec::new(),
                Vec::new(),
            ),
            vec![None],
        );
        group(
            "a zoned time by day",
            Grouping::new(vec![Key::by("zoned", Period::Day)], Vec::new(), Vec::new()),
            vec![text("1957-10-04")],
        );
        group(
            "under filters, a period and a key",
            Grouping::new(
                vec![
                    Key::by("launch_date", Period::Year),
                    Key::column("object_type"),
                ],
                vec![Summary::Median("mass_kg".into())],
                vec![filter(
                    "inclination_deg",
                    Op::Ge,
                    Values::One(Value::Number(90.into())),
                )],
            ),
            vec![text("1999-01-01"), text("Debris")],
        );
        // "Show all rows": the condition keeps the rows its groups hold.
        let all = |case: &str, grouping: Grouping, grouped: Vec<Filter>| {
            let grouped = Filters::from(grouped);
            let columns = grouping.columns(&source).unwrap();
            let count = quote_identifier(&grouping.count_column(&source).unwrap());
            let kept = where_sql(&grouped, &columns).unwrap();
            let expected = format!(
                "SELECT CAST(coalesce(sum({count}), 0) AS BIGINT) AS n FROM ({}){}",
                grouping.sql(scan(), &source).unwrap(),
                kept.map(|kept| format!(" WHERE {kept}"))
                    .unwrap_or_default()
            );
            let condition = grouping.all_rows_sql(scan(), &source, &grouped).unwrap();
            let actual = format!(
                "SELECT count(*) AS n FROM ({})",
                scan().filtered(Some(condition)).kept("1")
            );
            line(case, expected, actual);
        };
        let (names, repeated) = duplicates(&["name".into()], Filters::new(), &source).unwrap();
        all("rows all of duplicates name", names, vec![repeated.clone()]);
        let (pairs, repeated) =
            duplicates(&["name".into(), "orbit".into()], Filters::new(), &source).unwrap();
        all(
            "rows all of duplicates name, orbit (orbit's NULL)",
            pairs,
            vec![repeated],
        );
        all(
            "rows all of end_date by year, count > 1000, under a filter",
            Grouping::new(
                vec![Key::by("end_date", Period::Year)],
                Vec::new(),
                vec![filter(
                    "object_type",
                    Op::Ne,
                    Values::One(Value::Text("Debris".into())),
                )],
            ),
            vec![filter(
                "count",
                Op::Gt,
                Values::One(Value::Number(1000.into())),
            )],
        );
        // `duplicates`' answer against the grouping's own.
        line(
            "duplicates name's rows",
            "SELECT CAST(sum(n) AS BIGINT) AS n FROM (SELECT count(*) AS n FROM read_parquet("
                .to_owned()
                + &seiza_duckdb::sql::string_literal(&file)
                + ") GROUP BY name HAVING count(*) > 1)",
            format!(
                "SELECT rows AS n FROM ({})",
                duplicates_sql(&["name".into()], scan(), &source).unwrap()
            ),
        );
        // `in` and `not in`, with and without `null` in the list, over a
        // column with NULLs (orbit) and one without (object_type): each
        // against plain counts added up by hand, never the filter's form.
        let file_sql = seiza_duckdb::sql::string_literal(&file);
        for (name, a, b) in [
            ("orbit", "Low Earth", "Geotransfer"),
            ("object_type", "Payload", "Debris"),
        ] {
            let hand = |sum: &str| {
                format!(
                    "SELECT CAST({sum} AS BIGINT) AS n FROM (SELECT count(*) AS every, \
                     count(*) FILTER ({name} = '{a}' OR {name} = '{b}') AS named, \
                     count(*) FILTER ({name} IS NULL) AS nulls FROM read_parquet({file_sql}))"
                )
            };
            let named = || vec![Value::Text(a.into()), Value::Text(b.into())];
            let with_null = || vec![Value::Text(a.into()), Value::Null, Value::Text(b.into())];
            for (op, values, sum) in [
                (Op::In, named(), "named"),
                (Op::In, with_null(), "named + nulls"),
                (Op::NotIn, named(), "every - named"),
                (Op::NotIn, with_null(), "every - named - nulls"),
            ] {
                let null = if values.contains(&Value::Null) {
                    ", with null"
                } else {
                    ""
                };
                let condition = where_sql(
                    &vec![filter(name, op, Values::Many(values))].into(),
                    &source,
                )
                .unwrap();
                line(
                    &format!("{name} {op} a list{null}"),
                    hand(sum),
                    format!(
                        "SELECT count(*) AS n FROM ({})",
                        scan().filtered(condition).kept("1")
                    ),
                );
            }
        }
        // Nested keys: each column holds values DuckDB calls equal that print
        // differently (three rows of one, two of the other), an empty list
        // (one row), and a NULL (two). Each text's group holds its own rows,
        // counted by hand, by "Show rows", and by "Show all rows".
        let pair = |a: &str, b: &str, empty: &str, name: &str| {
            format!(
                "CASE WHEN i < 3 THEN {a} WHEN i < 5 THEN {b} WHEN i = 5 THEN {empty} END AS {name}"
            )
        };
        let nested = [
            (
                "zeros",
                "DOUBLE[]",
                pair("[0.0::DOUBLE]", "['-0.0'::DOUBLE]", "[]", "zeros"),
                ["[0.0]", "[-0.0]", "[]"],
            ),
            (
                "nans",
                "DOUBLE[]",
                pair("['nan'::DOUBLE]", "['-nan'::DOUBLE]", "[]", "nans"),
                ["[nan]", "[-nan]", "[]"],
            ),
            (
                "spans",
                "INTERVAL[]",
                pair("[INTERVAL '1 day']", "[INTERVAL '24 hours']", "[]", "spans"),
                ["[1 day]", "['24:00:00']", "[]"],
            ),
            (
                "objects",
                "STRUCT(a DOUBLE)",
                pair(
                    "{'a': 0.0::DOUBLE}",
                    "{'a': '-0.0'::DOUBLE}",
                    "{'a': NULL::DOUBLE}",
                    "objects",
                ),
                ["{'a': 0.0}", "{'a': -0.0}", "{'a': NULL}"],
            ),
            (
                "json",
                "JSON",
                pair("'[1]'::JSON", "'[1.0]'::JSON", "'[]'::JSON", "json"),
                ["[1]", "[1.0]", "[]"],
            ),
        ];
        let columns: Vec<ColumnInfo> = nested
            .iter()
            .map(|(name, data_type, ..)| column(name, data_type))
            .chain([column("i", "BIGINT")])
            .collect();
        let from = format!(
            "SELECT i, {} FROM range(8) t(i)",
            nested
                .iter()
                .map(|(_, _, sql, _)| sql.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
        let scan = || Scan::relation(&from, 8);
        for (name, _, _, texts) in &nested {
            let grouping = Grouping::new(
                vec![Key::column(*name)],
                vec![Summary::Distinct((*name).into())],
                Vec::new(),
            );
            let sql = grouping.sql(scan(), &columns).unwrap();
            for (value, rows) in texts
                .iter()
                .map(|text| Some(*text))
                .chain([None])
                .zip([3, 2, 1, 2])
            {
                let said = value.unwrap_or("NULL");
                let value = value.map(|text| Value::Text(text.into()));
                let picked = value.as_ref().map_or_else(
                    || filter(name, Op::IsNull, Values::None),
                    |value| filter(name, Op::Eq, Values::One(value.clone())),
                );
                let table = grouping.columns(&columns).unwrap();
                let picked = where_sql(&Filters::from(vec![picked]), &table)
                    .unwrap()
                    .unwrap();
                line(
                    &format!("{name}, the group {said}"),
                    format!("SELECT {rows} AS n"),
                    format!("SELECT count AS n FROM ({sql}) WHERE {picked}"),
                );
                let rows_of = where_sql(&grouping.group_rows(&[value]).unwrap(), &columns).unwrap();
                line(
                    &format!("{name}, the rows of {said}"),
                    format!("SELECT {rows} AS n"),
                    format!(
                        "SELECT count(*) AS n FROM ({})",
                        scan().filtered(rows_of).kept("1")
                    ),
                );
            }
            // Three texts and a NULL: four groups, three distinct values,
            // seven rows in the groups of two rows or more.
            line(
                &format!("{name}, how many groups"),
                "SELECT 4 AS n".into(),
                format!("SELECT count(*) AS n FROM ({sql})"),
            );
            let spread = pivot(vec![Key::column(*name)], Across::new("i", None));
            line(
                &format!("{name}, a pivot's row keys"),
                "SELECT 4 AS n".into(),
                spread.row_keys_sql(scan(), &columns).unwrap(),
            );
            line(
                &format!("{name}, a summary's distinct"),
                "SELECT 3 AS n".into(),
                format!(
                    "SELECT t2 AS n FROM ({})",
                    grouping.totals_sql(scan(), &columns, None).unwrap()
                ),
            );
            let distinct = crate::catalog::entry("distinct").unwrap();
            let one = columns.iter().find(|info| info.name == *name).unwrap();
            line(
                &format!("distinct {name}"),
                "SELECT 3 AS n".into(),
                format!(
                    "SELECT distinct_values AS n FROM ({})",
                    distinct.sql(&scan(), one, 0)
                ),
            );
            let top = crate::catalog::entry("top").unwrap();
            line(
                &format!("top {name}, its first value's rows"),
                "SELECT 3 AS n".into(),
                format!("SELECT max(c) AS n FROM ({})", top.sql(&scan(), one, 5)),
            );
            line(
                &format!("duplicates {name}'s rows"),
                "SELECT 7 AS n".into(),
                format!(
                    "SELECT rows AS n FROM ({})",
                    duplicates_sql(&[(*name).into()], scan(), &columns).unwrap()
                ),
            );
            let more = Filters::from(vec![filter(
                "count",
                Op::Gt,
                Values::One(Value::Number(1.into())),
            )]);
            let condition = grouping.all_rows_sql(scan(), &columns, &more).unwrap();
            line(
                &format!("rows all of duplicates {name}"),
                "SELECT 7 AS n".into(),
                format!(
                    "SELECT count(*) AS n FROM ({})",
                    scan().filtered(Some(condition)).kept("1")
                ),
            );
        }
        // The last line: how many there are, so the runner knows none was
        // lost to a panic partway.
        println!("{}", serde_json::json!({ "cases": printed.get() }));
    }

    /// A pivot's check's cases, by name: over GCAT, or over the table of
    /// hostile values `data/group-check.ts` makes (`tycho_hostile`: a key
    /// `k` and a spread `s`). A carried case's values are the command's.
    struct PivotCase {
        name: &'static str,
        grouping: Grouping,
        hostile: bool,
    }

    /// The hostile table's values a command carries: each as the table
    /// holds it but `kept out`, which the list misses (its rows are
    /// "Other"'s), and `no rows`, which the table hasn't (a column of
    /// empty cells).
    const CARRIED: &str = r#"["it's", "a''b", "x'; DROP TABLE t; --", "back\\slash", "a -- comment", "two\nlines", "naïve ☄ 星", "", "select", "NULL", "say \"hi\"", "no rows"]"#;

    fn pivot_cases() -> Vec<PivotCase> {
        let case = |name, keys: Vec<Key>, across: Across| PivotCase {
            name,
            grouping: pivot(keys, across),
            hostile: false,
        };
        let payloads = || {
            vec![filter(
                "object_type",
                Op::Eq,
                Values::One(Value::Text("Payload".into())),
            )]
        };
        let mut cases = vec![
            // A text spread, and NULL's column (orbit's 86 NULLs).
            case(
                "country across orbit",
                vec![Key::column("country")],
                Across::new("orbit", None),
            ),
            // Under a filter: Pivot 1's 122 groups and 10 columns.
            PivotCase {
                grouping: Grouping {
                    filters: payloads().into(),
                    ..pivot(vec![Key::column("country")], Across::new("orbit", None))
                },
                ..case(
                    "country across orbit, payloads",
                    Vec::new(),
                    Across::new("", None),
                )
            },
            // A period's spread over the cap (70 years), and a NULL row key.
            case(
                "orbit across launch_date by year",
                vec![Key::column("orbit")],
                Across::new("launch_date", Some(Period::Year)),
            ),
            // A period with NULLs, by a period's key with NULLs.
            case(
                "launch_date by year across end_date by quarter",
                vec![Key::by("launch_date", Period::Year)],
                Across::new("end_date", Some(Period::Quarter)),
            ),
            // A capped spread with "Other" (404 vehicles).
            case(
                "country across vehicle",
                vec![Key::column("country")],
                Across::new("vehicle", None),
            ),
            // A cyclic period: 24 hours, the cap itself.
            case(
                "object_type across launch_time by hour",
                vec![Key::column("object_type")],
                Across::new("launch_time", Some(Period::Hour)),
            ),
            // A zoned timestamp's period, in UTC.
            case(
                "object_type across zoned by weekday",
                vec![Key::column("object_type")],
                Across::new("zoned", Some(Period::Weekday)),
            ),
            // Two row keys.
            case(
                "object_type, status across orbit_class",
                vec![Key::column("object_type"), Key::column("status")],
                Across::new("orbit_class", None),
            ),
            // The hostile values, read.
            PivotCase {
                hostile: true,
                ..case(
                    "hostile values, read",
                    vec![Key::column("k")],
                    Across::new("s", None),
                )
            },
            // And carried: untrusted, and not the data's.
            PivotCase {
                hostile: true,
                ..case(
                    "hostile values, carried",
                    vec![Key::column("k")],
                    Across::carried("s", None, serde_json::from_str(CARRIED).unwrap()).unwrap(),
                )
            },
        ];
        // A value that isn't the count, under a filter.
        let mut summed = pivot(vec![Key::column("orbit")], Across::new("object_type", None));
        summed.summaries = vec![Summary::Sum("mass_kg".into())];
        summed.filters = vec![filter(
            "inclination_deg",
            Op::Ge,
            Values::One(Value::Number(90.into())),
        )]
        .into();
        cases.push(PivotCase {
            name: "orbit across object_type sum(mass_kg), under a filter",
            grouping: summed,
            hostile: false,
        });
        cases
    }

    /// A pivot's check's source: GCAT with a zoned column, or the hostile
    /// table.
    fn pivot_source(case: &PivotCase) -> (Vec<ColumnInfo>, Scan) {
        if case.hostile {
            return (
                vec![column("k", "VARCHAR"), column("s", "VARCHAR")],
                Scan::relation("SELECT * FROM tycho_hostile", 64),
            );
        }
        let file = std::env::var("TYCHO_GROUP_FILE").unwrap();
        let mut source = gcat();
        source.push(column("zoned", "TIMESTAMP WITH TIME ZONE"));
        let from = format!(
            "SELECT *, CAST(launch_time AS TIMESTAMPTZ) AS zoned FROM read_parquet({})",
            seiza_duckdb::sql::string_literal(&file)
        );
        (source, Scan::relation(&from, 71_431))
    }

    /// Each of `columns` as the text `value_of` reads back, from `from`.
    fn texts(columns: &[ColumnInfo]) -> String {
        columns
            .iter()
            .map(|column| {
                format!(
                    "CAST(CAST({} AS {}) AS VARCHAR)",
                    quote_identifier(&column.name),
                    column.data_type
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The pivot's check, first pass (`data/group-check.ts`): for each
    /// case, what is read before its SQL can be written. One JSON line
    /// each: `{"pivot", "values"}` (the values' read; `"groups"`, the row
    /// keys' read alone, where the values are carried) and `"keys"`, every
    /// row's keys as text, from the grouping with no spread; then
    /// `{"cases": n}`.
    #[test]
    #[ignore]
    fn print_pivot_reads() {
        let cases = pivot_cases();
        for case in &cases {
            let (source, scan) = pivot_source(case);
            let plain = Grouping {
                across: None,
                share: false,
                ..case.grouping.clone()
            };
            let keys = &plain.columns(&source).unwrap()[..plain.keys.len()];
            let keys = format!(
                "SELECT {} FROM ({})",
                texts(keys),
                plain.sql(scan.clone(), &source).unwrap()
            );
            let carried = case.grouping.across.as_ref().unwrap().values.is_some();
            let mut line = serde_json::json!({ "pivot": case.name, "keys": keys });
            if carried {
                line["groups"] = case.grouping.row_keys_sql(scan, &source).unwrap().into();
            } else {
                line["values"] = case
                    .grouping
                    .across_values_sql(scan, &source)
                    .unwrap()
                    .into();
            }
            println!("{line}");
        }
        println!("{}", serde_json::json!({ "cases": cases.len() }));
    }

    /// What the first pass read, as `data/group-check.ts` writes it back.
    #[derive(Deserialize)]
    struct PivotRead {
        values: Option<ValuesRead>,
        groups: Option<u64>,
        keys: Vec<Vec<Option<String>>>,
    }

    /// The pivot's check, second pass: with what the first read
    /// (`TYCHO_PIVOT_READS`, a JSON file of `PivotRead` by case), each
    /// case's pivot as the workbench will store it, and what is checked
    /// of it on native DuckDB. One JSON line each, then `{"cases": n}`:
    /// `create` (the pivot, stored as `table`), `read` (its rows as text:
    /// the keys, the count, each cell), `stored` (its check's read), `view`
    /// (the rows in view), `columns` (each spread column's SQL name, label,
    /// part, and value as text), `groups` and `of` (what the state kept),
    /// `counted` (whether a cell is its rows' count), and for every row,
    /// in the first pass's order, `totals` (its "Show rows" count's SQL)
    /// and `cells` (each cell's, a list a row, in the columns' order).
    #[test]
    #[ignore]
    fn print_pivot_checks() {
        let reads: std::collections::HashMap<String, PivotRead> = serde_json::from_str(
            &std::fs::read_to_string(std::env::var("TYCHO_PIVOT_READS").unwrap()).unwrap(),
        )
        .unwrap();
        let cases = pivot_cases();
        for (at, case) in cases.iter().enumerate() {
            let (source, scan) = pivot_source(case);
            let read = &reads[case.name];
            let mut grouping = case.grouping.clone();
            let across = grouping.across.as_mut().unwrap();
            match (&read.values, read.groups) {
                (Some(values), _) => {
                    let column = source
                        .iter()
                        .find(|column| column.name == across.column)
                        .unwrap();
                    across.take(values, column);
                }
                (None, groups) => across.groups = groups,
            }
            let columns = grouping.columns(&source).unwrap();
            let labels = grouping.labels(&source).unwrap();
            let named = grouping.keys.len();
            let table = format!("pivot_{at}");
            let counted = grouping.summaries.is_empty();
            let shown = grouping.shown();
            let spread: Vec<serde_json::Value> = shown[named + 1..]
                .iter()
                .enumerate()
                .map(|(at, shown)| {
                    let Shown::Cell(cell, _) = shown else {
                        unreachable!("a pivot's columns past its count are cells");
                    };
                    let (part, value) = match cell {
                        Cell::Value(value) => ("value", Some(value.to_string())),
                        Cell::Null => ("null", None),
                        Cell::Other => ("other", None),
                    };
                    serde_json::json!({
                        "name": columns[named + 1 + at].name,
                        "label": labels[named + 1 + at],
                        "part": part,
                        "value": value,
                    })
                })
                .collect();
            let rows_of = |filters: Filters| {
                let condition = where_sql(&filters, &source).unwrap();
                format!(
                    "SELECT count(*) AS n FROM ({})",
                    scan.clone().filtered(condition).kept("1")
                )
            };
            let (mut totals, mut cells) = (Vec::new(), Vec::new());
            for keys in &read.keys {
                let values: Vec<Option<Value>> = keys
                    .iter()
                    .zip(&columns)
                    .map(|(key, column)| key.as_deref().map(|text| value_of(column, text)))
                    .collect();
                totals.push(rows_of(grouping.group_rows(&values).unwrap()));
                cells.push(
                    shown[named + 1..]
                        .iter()
                        .map(|shown| {
                            let Shown::Cell(cell, _) = shown else {
                                unreachable!();
                            };
                            rows_of(grouping.cell_rows(&values, *cell).unwrap())
                        })
                        .collect::<Vec<_>>(),
                );
            }
            let across = grouping.across.as_ref().unwrap();
            println!(
                "{}",
                serde_json::json!({
                    "pivot": case.name,
                    "table": table,
                    "create": format!(
                        "CREATE TEMP TABLE {table} AS {}",
                        grouping.sql(scan.clone(), &source).unwrap()
                    ),
                    "read": format!(
                        "SELECT {}, {} FROM {table}",
                        texts(&columns[..named]),
                        columns[named..]
                            .iter()
                            .map(|column| quote_identifier(&column.name))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    "stored": grouping.stored_rows_sql(&table, &source).unwrap(),
                    "view": grouping.rows_sql(scan.clone(), &source).unwrap(),
                    "keys": named,
                    "columns": spread,
                    "groups": across.groups,
                    "of": across.of,
                    "counted": counted,
                    "totals": totals,
                    "cells": cells,
                })
            );
        }
        println!("{}", serde_json::json!({ "cases": cases.len() }));
    }

    /// The totals' cases, by name (`data/group-check.ts`'s `TOTALS_BY_HAND`
    /// writes each again by hand): a grouping or a pivot over GCAT, its
    /// own filter (`duplicates`' `count > 1`), and a filter typed in its
    /// view, each over [`Grouping::columns`]. A pivot's values are
    /// carried, so its SQL is written with no first read.
    fn totals_cases() -> Vec<(&'static str, Grouping, Vec<Filter>, Vec<Filter>)> {
        let count_over =
            |column: &str, n: i64| filter(column, Op::Gt, Values::One(Value::Number(n.into())));
        let count_under =
            |column: &str, n: i64| filter(column, Op::Lt, Values::One(Value::Number(n.into())));
        let every = || {
            vec![
                Summary::Sum("mass_kg".into()),
                Summary::Avg("mass_kg".into()),
                Summary::Min("launch_date".into()),
                Summary::Max("launch_date".into()),
                Summary::CountOf("orbit".into()),
                Summary::Distinct("vehicle".into()),
                Summary::Median("mass_kg".into()),
            ]
        };
        let folding = || {
            vec![
                Summary::Sum("mass_kg".into()),
                Summary::Min("launch_date".into()),
                Summary::Max("launch_time".into()),
                Summary::CountOf("orbit".into()),
            ]
        };
        let country = || vec![Key::column("country")];
        let carried = |column: &str, period, values: &[&str]| {
            Across::carried(
                column,
                period,
                values
                    .iter()
                    .map(|value| Value::Text((*value).into()))
                    .collect(),
            )
            .unwrap()
        };
        let summed = |mut grouping: Grouping, summary: Summary| {
            grouping.summaries = vec![summary];
            grouping
        };
        let (names, repeated) = duplicates(&["name".into()], Filters::new(), &gcat()).unwrap();
        let (pairs, repeated_pairs) =
            duplicates(&["name".into(), "orbit".into()], Filters::new(), &gcat()).unwrap();
        vec![
            (
                "country, every summary",
                Grouping::new(country(), every(), Vec::new()),
                Vec::new(),
                Vec::new(),
            ),
            (
                "country, every summary, count > 20",
                Grouping::new(country(), every(), Vec::new()),
                Vec::new(),
                vec![count_over("count", 20)],
            ),
            (
                "country, folding summaries, count > 20",
                Grouping::new(country(), folding(), Vec::new()),
                Vec::new(),
                vec![count_over("count", 20)],
            ),
            // A NULL key's group (orbit's 86 rows) kept by the filter.
            (
                "orbit, median, count < 200 (orbit's NULL)",
                Grouping::new(
                    vec![Key::column("orbit")],
                    vec![Summary::Median("mass_kg".into())],
                    Vec::new(),
                ),
                Vec::new(),
                vec![count_under("count", 200)],
            ),
            (
                "end_date by year, median",
                Grouping::new(
                    vec![Key::by("end_date", Period::Year)],
                    vec![Summary::Median("mass_kg".into())],
                    Vec::new(),
                ),
                Vec::new(),
                Vec::new(),
            ),
            (
                "end_date by year, distinct, count > 1000 (a period's NULL)",
                Grouping::new(
                    vec![Key::by("end_date", Period::Year)],
                    vec![Summary::Distinct("vehicle".into())],
                    Vec::new(),
                ),
                Vec::new(),
                vec![count_over("count", 1000)],
            ),
            (
                "object_type, status, sum and max, under a filter, count > 5",
                Grouping::new(
                    vec![Key::column("object_type"), Key::column("status")],
                    vec![
                        Summary::Sum("mass_kg".into()),
                        Summary::Max("end_date".into()),
                    ],
                    vec![filter(
                        "inclination_deg",
                        Op::Ge,
                        Values::One(Value::Number(90.into())),
                    )],
                ),
                Vec::new(),
                vec![count_over("count", 5)],
            ),
            (
                "zoned by day, avg, count > 30",
                Grouping::new(
                    vec![Key::by("zoned", Period::Day)],
                    vec![Summary::Avg("inclination_deg".into())],
                    Vec::new(),
                ),
                Vec::new(),
                vec![count_over("count", 30)],
            ),
            (
                "duplicates name",
                names.clone(),
                vec![repeated.clone()],
                Vec::new(),
            ),
            (
                "duplicates name, count > 3",
                names,
                vec![repeated],
                vec![count_over("count", 3)],
            ),
            (
                "duplicates name, orbit, count > 2 (orbit's NULL)",
                pairs,
                vec![repeated_pairs],
                vec![count_over("count", 2)],
            ),
            (
                "country across orbit",
                pivot(
                    country(),
                    carried("orbit", None, &["Low Earth", "Geotransfer"]),
                ),
                Vec::new(),
                Vec::new(),
            ),
            (
                "country across orbit, count > 20",
                pivot(
                    country(),
                    carried("orbit", None, &["Low Earth", "Geotransfer"]),
                ),
                Vec::new(),
                vec![count_over("count", 20)],
            ),
            (
                "country across orbit sum(mass_kg), count > 20",
                summed(
                    pivot(
                        country(),
                        carried("orbit", None, &["Low Earth", "Geotransfer"]),
                    ),
                    Summary::Sum("mass_kg".into()),
                ),
                Vec::new(),
                vec![count_over("count", 20)],
            ),
            (
                "orbit across launch_date by year median(mass_kg), count < 500",
                summed(
                    pivot(
                        vec![Key::column("orbit")],
                        carried(
                            "launch_date",
                            Some(Period::Year),
                            &["1999-01-01", "2000-01-01"],
                        ),
                    ),
                    Summary::Median("mass_kg".into()),
                ),
                Vec::new(),
                vec![count_under("count", 500)],
            ),
            (
                "launch_date by year across orbit distinct(vehicle)",
                summed(
                    pivot(
                        vec![Key::by("launch_date", Period::Year)],
                        carried("orbit", None, &["Low Earth"]),
                    ),
                    Summary::Distinct("vehicle".into()),
                ),
                Vec::new(),
                Vec::new(),
            ),
        ]
    }

    /// The totals' check (`data/group-check.ts`): for each case, one JSON
    /// line: `create` (the grouping, stored as `table`), `folded` (its
    /// folded totals, from `from`: `stored_rows_sql`'s close where no filter
    /// applies, else `folded_totals_sql`), `rows` (`totals_sql`, under the
    /// filters by the semi join), `all_rows` (where "Show all rows" applies,
    /// the rows its condition keeps, counted), `columns` (each column past
    /// the keys: its name, type, whether it folds, and a pivot's cell's
    /// part and value), and `filtered`. Then `{"cases": n}`. The key's
    /// cell's words are tested natively, from the counts this reads.
    #[test]
    #[ignore]
    fn print_totals_checks() {
        let file = std::env::var("TYCHO_GROUP_FILE").unwrap();
        let mut source = gcat();
        source.push(column("zoned", "TIMESTAMP WITH TIME ZONE"));
        let from = format!(
            "SELECT *, CAST(launch_time AS TIMESTAMPTZ) AS zoned FROM read_parquet({})",
            seiza_duckdb::sql::string_literal(&file)
        );
        let scan = || Scan::relation(&from, 71_431);
        let cases = totals_cases();
        for (at, (name, grouping, own, typed)) in cases.iter().enumerate() {
            let own = Filters::from(own.clone());
            let typed = Filters::from(typed.clone());
            let table = format!("totals_{at}");
            let mut both = own.clone();
            both.extend(typed.iter().cloned());
            let (folded, from) = if both.is_empty() {
                (
                    grouping.stored_rows_sql(&table, &source).unwrap(),
                    STORED_TOTALS,
                )
            } else {
                (
                    grouping
                        .folded_totals_sql(&table, &source, &own, &typed)
                        .unwrap(),
                    0,
                )
            };
            let kept = (!both.is_empty()).then_some((table.as_str(), &both));
            let all_rows = (grouping.across.is_none() && !both.is_empty()).then(|| {
                let condition = grouping.all_rows_sql(scan(), &source, &both).unwrap();
                format!(
                    "SELECT count(*) AS n FROM ({})",
                    scan().filtered(Some(condition)).kept("1")
                )
            });
            let columns = grouping.columns(&source).unwrap();
            let shown = grouping.shown();
            let folding = grouping.folding();
            let named = grouping.keys.len();
            let described: Vec<serde_json::Value> = columns[named..]
                .iter()
                .enumerate()
                .map(|(at, column)| {
                    let (part, value) = match shown[named + at] {
                        Shown::Cell(Cell::Value(value), _) => ("value", Some(value.to_string())),
                        Shown::Cell(Cell::Null, _) => ("null", None),
                        Shown::Cell(Cell::Other, _) => ("other", None),
                        _ => ("", None),
                    };
                    serde_json::json!({
                        "name": column.name,
                        "type": column.data_type,
                        "folds": folding[at],
                        "distinct": matches!(
                            shown[named + at],
                            Shown::Summary(Summary::Distinct(_))
                                | Shown::Cell(_, Summary::Distinct(_))
                        ),
                        "part": part,
                        "value": value,
                    })
                })
                .collect();
            println!(
                "{}",
                serde_json::json!({
                    "case": name,
                    "table": table,
                    "create": format!(
                        "CREATE TEMP TABLE {table} AS {}",
                        grouping.sql(scan(), &source).unwrap()
                    ),
                    "folded": folded,
                    "from": from,
                    "rows": grouping.totals_sql(scan(), &source, kept).unwrap(),
                    "all_rows": all_rows,
                    "columns": described,
                    "filtered": !typed.is_empty(),
                })
            );
        }
        println!("{}", serde_json::json!({ "cases": cases.len() }));
    }

    /// A grouping's memory, the SQL to measure it with: over
    /// `data/drop/groupings.parquet` (`data/drop_files.ts`), registered as
    /// `TYCHO_GROUPINGS_NAME` with `TYCHO_GROUPINGS_ROWS` rows, every
    /// level of groups × keys × summaries, as the workbench stores a
    /// grouping of every row (`workbench/tasks.rs`, `store`). One JSON line
    /// each, `{"groups", "keys", "summaries", "create", "stored"}` (groups
    /// in millions), then `{"cases": n}`, which
    /// `perf/groupings.ts` runs (`just tycho groupings`).
    #[test]
    #[ignore]
    fn print_grouping_cases() {
        let name = std::env::var("TYCHO_GROUPINGS_NAME").unwrap();
        let rows: u64 = std::env::var("TYCHO_GROUPINGS_ROWS")
            .unwrap()
            .parse()
            .unwrap();
        let levels = [1, 2, 5, 10, 20, 30];
        let mut source: Vec<ColumnInfo> = levels
            .iter()
            .flat_map(|millions| {
                [
                    column(&format!("g{millions}m_int"), "BIGINT"),
                    column(&format!("g{millions}m_t16"), "VARCHAR"),
                    column(&format!("g{millions}m_t64"), "VARCHAR"),
                ]
            })
            .collect();
        source.push(column("x", "DOUBLE"));
        source.push(column("n", "BIGINT"));
        let table = format!("{}.grouping", crate::table::VIEW_DATABASE);
        let summaries = |which: &str| -> Vec<Summary> {
            let sum = Summary::Sum("x".into());
            let avg = Summary::Avg("x".into());
            let median = Summary::Median("x".into());
            let distinct = Summary::Distinct("n".into());
            match which {
                "count" => Vec::new(),
                "sum-avg" => vec![sum, avg],
                "median" => vec![median],
                "distinct" => vec![distinct],
                "each" => vec![sum, avg, median, distinct],
                _ => unreachable!(),
            }
        };
        let mut printed = 0;
        for millions in levels {
            for keys in ["int", "t16", "t64", "int+t16"] {
                for which in ["count", "sum-avg", "median", "distinct", "each"] {
                    let columns = keys
                        .split('+')
                        .map(|width| Key::column(format!("g{millions}m_{width}")))
                        .collect();
                    let grouping = Grouping::new(columns, summaries(which), Vec::new());
                    let select = grouping.sql(Scan::parquet(&name, rows), &source).unwrap();
                    println!(
                        "{}",
                        serde_json::json!({
                            "groups": millions,
                            "keys": keys,
                            "summaries": which,
                            "create": format!("CREATE TABLE {table} AS {select}"),
                            "stored": grouping.stored_rows_sql(&table, &source).unwrap(),
                        })
                    );
                    printed += 1;
                }
            }
        }
        println!("{}", serde_json::json!({ "cases": printed }));
    }

    /// "Show all rows", each way to keep its rows, the SQL to measure it
    /// with (`perf/row-ways.ts`, `just tycho row-ways`): over an asteroids
    /// file registered as `TYCHO_ROW_WAYS_NAME`, the catalog
    /// `TYCHO_ROW_WAYS_TIMES` over, a grouping by a key and the groups of
    /// more than `more` rows. One JSON line a case: `create` (the grouping,
    /// stored), `keep` (a small table of the kept keys, from it), and
    /// `ways`, each its `index` as the view's filter job writes it and its
    /// `reads`, two profiles' exact stage (find's count is the script's):
    /// `every` (no condition), `exists` (the condition as built), `stored`
    /// (a semi join to the grouping's table), and `keys` (one to `keep`'s).
    /// Then `{"cases": n}`.
    #[test]
    #[ignore]
    fn print_all_rows_cases() {
        use crate::view_rows::{NoEngine, ROW, RowSource as _, ViewRows, ViewSettings};

        let name = std::env::var("TYCHO_ROW_WAYS_NAME").unwrap();
        let times: u64 = std::env::var("TYCHO_ROW_WAYS_TIMES")
            .unwrap()
            .parse()
            .unwrap();
        let source: Vec<ColumnInfo> = [
            ("spkid", "BIGINT"),
            ("full_name", "VARCHAR"),
            ("pdes", "VARCHAR"),
            ("name", "VARCHAR"),
            ("class", "VARCHAR"),
            ("H", "DOUBLE"),
            ("first_obs", "DATE"),
        ]
        .map(|(name, kind)| column(name, kind))
        .to_vec();
        let file = seiza_duckdb::tall_table::ParquetFile::new(name.clone());
        let view = ViewRows::new(
            NoEngine,
            file.clone(),
            source.iter().map(|column| column.name.clone()).collect(),
            ViewSettings {
                database: crate::table::VIEW_DATABASE.into(),
                prefix: "all_".into(),
            },
        );
        let index = |condition: &str| {
            let job = view.filter_job(condition.to_owned()).unwrap();
            job.create_sql().unwrap()
        };
        let table = format!("{}.grouping", crate::table::VIEW_DATABASE);
        let keys = format!("{}.kept_keys", crate::table::VIEW_DATABASE);
        // Few groups and many, every row kept; a key with a NULL group,
        // some of its groups kept, NULL's among them; and many groups under
        // a filter of the view's own.
        let cases = [
            ("class", "class", 1, None),
            ("pdes", "pdes", 1, None),
            ("first_obs", "first_obs", 1000 * times, None),
            ("omb", "pdes", 1, Some(r#"("class" = 'OMB')"#)),
        ];
        for (case, key, more, own) in cases {
            let and_own = |condition: &str| match own {
                Some(own) => format!("({condition}) AND {own}"),
                None => condition.to_owned(),
            };
            let more_than = Values::One(Value::Number(more.into()));
            let grouped = &Filters::from(vec![filter("count", Op::Gt, more_than)]);
            let grouping = Grouping::new(vec![Key::column(key)], Vec::new(), Vec::new());
            let scan = || Scan::parquet(&name, 0);
            let checked = grouping.check(&source).unwrap();
            let kept = where_sql(grouped, &checked.columns).unwrap();
            let exists = grouping.all_rows_sql(scan(), &source, grouped).unwrap();
            // The rows a semi join keeps, as `totals_sql` writes one.
            let matches = key_match(&checked, &|at: usize| {
                let (key, column): (&Key, &ColumnInfo) = checked.keys[at];
                let name = quote_identifier(&column.name);
                key.sql(&format!("{TOTALS_ROWS}.{name}"), column)
            });
            let semi = |groups: &str| {
                format!(
                    "SELECT {TOTALS_ROWS}.* FROM ({}) {TOTALS_ROWS} \
                     SEMI JOIN ({groups}) {ALL_ROWS_GROUPS} ON {matches}{}",
                    file.numbered_sql(None),
                    own.map_or(String::new(), |own| format!(" WHERE {own}"))
                )
            };
            let keep = kept_groups(&checked, &table, kept.as_deref());
            let joined = |groups: &str| {
                let rows = semi(groups);
                (
                    format!(
                        "CREATE TABLE {} AS SELECT {ROW} FROM ({rows}) ORDER BY {ROW}",
                        format_args!("{}.all_v0", crate::table::VIEW_DATABASE)
                    ),
                    Scan::relation(&rows, 0),
                )
            };
            let every = (
                index(own.unwrap_or("true")),
                scan().filtered(own.map(str::to_owned)),
            );
            let exists = and_own(&exists);
            let exists = (index(&exists), scan().filtered(Some(exists.clone())));
            // The view's own index, as `row-ways.ts` names it.
            let listed = format!("{ROW} IN (SELECT {ROW} FROM tycho_view.made)");
            let numbered = Scan::relation(&file.numbered_sql(None), 0);
            let slice = (index(&listed), numbered.filtered(Some(listed)));
            let ways = [
                ("every", every),
                ("exists", exists),
                ("stored", joined(&keep)),
                ("keys", joined(&format!("SELECT * FROM {keys}"))),
                ("slice", slice),
            ];
            let ways: serde_json::Map<String, serde_json::Value> = ways
                .into_iter()
                .map(|(way, (index, scan))| {
                    let reads = [("number", "H"), ("text", "full_name")].map(|(read, name)| {
                        let column = source.iter().find(|column| column.name == name).unwrap();
                        let sql = crate::profile::exact_sql(&scan, column);
                        (read.to_owned(), serde_json::Value::from(sql))
                    });
                    let reads = serde_json::Map::from_iter(reads);
                    let way_of = serde_json::json!({ "index": index, "reads": reads });
                    (way.to_owned(), way_of)
                })
                .collect();
            println!(
                "{}",
                serde_json::json!({
                    "case": case,
                    "key": key,
                    "own": own,
                    "more": more,
                    "create": format!(
                        "CREATE TABLE {table} AS {}",
                        grouping.sql(scan(), &source).unwrap()
                    ),
                    "keep": format!("CREATE TABLE {keys} AS {keep}"),
                    "ways": ways,
                })
            );
        }
        println!("{}", serde_json::json!({ "cases": cases.len() }));
    }

    fn folded(of: u64, shown: u64, null_of: bool, null_shown: bool) -> Folded {
        Folded {
            of,
            shown,
            null_of,
            null_shown,
            values: Vec::new(),
            distinct: 0,
        }
    }

    #[test]
    fn the_totals_key_cell_counts_its_groups() {
        let by = |keys: Vec<Key>| Grouping::new(keys, Vec::new(), Vec::new());
        let country = by(vec![Key::column("country")]);
        assert_eq!(
            country.totals_words(&folded(122, 122, false, false), false),
            "All 122 groups"
        );
        assert_eq!(
            country.totals_words(&folded(122, 35, false, false), true),
            "35 of 122 groups"
        );
        assert_eq!(
            country.totals_words(&folded(1, 1, false, false), false),
            "1 group"
        );
        assert_eq!(
            country.totals_words(&folded(1, 1, false, false), true),
            "1 of 1 group"
        );
        // A NULL key that isn't a period's is a group as any.
        assert_eq!(
            country.totals_words(&folded(123, 123, true, true), false),
            "All 123 groups"
        );
        assert_eq!(
            country.totals_words(&folded(1_570_000, 783_762, false, false), true),
            "783,762 of 1,570,000 groups"
        );
        // A period says its period, its NULL group apart.
        let years = by(vec![Key::by("launch_date", Period::Year)]);
        assert_eq!(
            years.totals_words(&folded(70, 70, false, false), false),
            "All 70 years"
        );
        assert_eq!(
            years.totals_words(&folded(70, 35, false, false), true),
            "35 of 70 years"
        );
        assert_eq!(
            years.totals_words(&folded(1, 1, false, false), false),
            "1 year"
        );
        let ended = by(vec![Key::by("end_date", Period::Year)]);
        assert_eq!(
            ended.totals_words(&folded(70, 70, true, true), false),
            "All 69 years, and NULL"
        );
        assert_eq!(
            ended.totals_words(&folded(70, 36, true, true), true),
            "35 of 69 years, and NULL"
        );
        assert_eq!(
            ended.totals_words(&folded(70, 35, true, false), true),
            "35 of 69 years"
        );
        assert_eq!(
            ended.totals_words(&folded(1, 1, true, true), false),
            "NULL only"
        );
        assert_eq!(
            ended.totals_words(&folded(1, 1, true, true), true),
            "NULL only"
        );
        for (period, unit) in [
            (Period::Quarter, "quarters"),
            (Period::Month, "months"),
            (Period::Week, "weeks"),
            (Period::Day, "days"),
            (Period::Weekday, "weekdays"),
            (Period::Hour, "hours"),
        ] {
            let grouping = by(vec![Key::by("launch_time", period)]);
            assert_eq!(
                grouping.totals_words(&folded(5, 5, false, false), false),
                format!("All 5 {unit}")
            );
        }
        // Several keys, a period among them, say groups.
        let two = by(vec![
            Key::by("launch_date", Period::Year),
            Key::column("orbit"),
        ]);
        assert_eq!(
            two.totals_words(&folded(300, 300, true, true), false),
            "All 300 groups"
        );
        // A pivot's one row key a period: its period too.
        let pivoted = pivot(
            vec![Key::by("launch_date", Period::Year)],
            Across::new("orbit", None),
        );
        assert_eq!(
            pivoted.totals_words(&folded(70, 70, false, false), false),
            "All 70 years"
        );
        // `duplicates`' groups are those that repeat.
        let (names, _) = duplicates(&["name".into()], Filters::new(), &gcat()).unwrap();
        assert_eq!(
            names.totals_words(&folded(87, 40, false, false), true),
            "40 of 87 groups"
        );
    }

    #[test]
    fn a_total_folds_where_its_summary_allows() {
        let grouping = Grouping::new(
            vec![Key::column("country")],
            vec![
                Summary::Sum("mass_kg".into()),
                Summary::Avg("mass_kg".into()),
                Summary::Min("launch_date".into()),
                Summary::Max("launch_date".into()),
                Summary::CountOf("orbit".into()),
                Summary::Distinct("vehicle".into()),
                Summary::Median("mass_kg".into()),
            ],
            Vec::new(),
        );
        // The count, share, sum, avg, min, max, count(col), distinct, median.
        assert_eq!(
            grouping.folding(),
            [true, true, true, false, true, true, true, false, false]
        );
        assert!(!grouping.folds());
        assert!(Grouping::new(vec![Key::column("country")], Vec::new(), Vec::new()).folds());
        let mut cells = pivot(
            vec![Key::column("country")],
            Across::carried("orbit", None, vec![Value::Text("LEO".into())]).unwrap(),
        );
        // The count, LEO's, NULL's, and Other's.
        assert_eq!(cells.folding(), [true; 4]);
        cells.summaries = vec![Summary::Median("mass_kg".into())];
        assert_eq!(cells.folding(), [true, false, false, false]);
        let (names, _) = duplicates(&["name".into()], Filters::new(), &gcat()).unwrap();
        assert!(names.folds());
    }

    #[test]
    fn the_totals_read_the_kept_groups_rows_by_a_semi_join() {
        let source = gcat();
        let scan = || Scan::relation("SELECT * FROM gcat", 71_431);
        let typed: Filters = vec![filter(
            "count",
            Op::Gt,
            Values::One(Value::Number(20.into())),
        )]
        .into();
        let years = Grouping::new(
            vec![Key::by("end_date", Period::Year), Key::column("orbit")],
            vec![Summary::Median("mass_kg".into())],
            Vec::new(),
        );
        // With no filter, the rows alone: no join, no key read.
        let rows = years.totals_sql(scan(), &source, None).unwrap();
        assert!(
            !rows.contains("SEMI JOIN") && !rows.contains("end_date"),
            "{rows}"
        );
        let empty = Filters::new();
        assert_eq!(
            years
                .totals_sql(scan(), &source, Some(("t", &empty)))
                .unwrap(),
            rows
        );
        // Under one, the rows of the groups it keeps, each key matched as
        // "Show all rows" matches it, a period by its own expression.
        let rows = years
            .totals_sql(scan(), &source, Some(("t", &typed)))
            .unwrap();
        assert!(
            rows.contains("SEMI JOIN (SELECT \"end_date (year)\" AS __tycho_g0"),
            "{rows}"
        );
        let period = Period::Year.sql("__tycho_gr.c0", &column("end_date", "DATE"));
        assert!(
            rows.contains(&format!(
                "__tycho_gs.__tycho_g0 IS NOT DISTINCT FROM {period}"
            )),
            "{rows}"
        );
        assert!(
            rows.contains("__tycho_gs.__tycho_g1 IS NOT DISTINCT FROM __tycho_gr.c1"),
            "{rows}"
        );
        // `share` of every row grouped, the stored table's.
        assert!(rows.contains("/ (SELECT sum(\"count\") FROM t)"), "{rows}");
        let all = years.all_rows_sql(scan(), &source, &typed).unwrap();
        assert!(
            all.contains(&format!(
                "__tycho_gs.__tycho_g0 IS NOT DISTINCT FROM {}",
                Period::Year.sql("\"end_date\"", &column("end_date", "DATE"))
            )),
            "{all}"
        );
        // A pivot's: its keys matched where it's filtered, none read where
        // it isn't.
        let cells = pivot(
            vec![Key::column("country")],
            Across::carried("orbit", None, vec![Value::Text("LEO".into())]).unwrap(),
        );
        let rows = cells.totals_sql(scan(), &source, None).unwrap();
        assert!(!rows.contains("country") && !rows.contains(" k0"), "{rows}");
        let rows = cells
            .totals_sql(scan(), &source, Some(("t", &typed)))
            .unwrap();
        assert!(
            rows.contains("__tycho_gs.__tycho_g0 IS NOT DISTINCT FROM __tycho_gr.k0"),
            "{rows}"
        );
        // The folded read: the groups, the shown, NULL's, and a total a
        // column past the keys, a median's NULL.
        let folded = years
            .folded_totals_sql("t", &source, &Filters::new(), &typed)
            .unwrap();
        assert!(
            folded.contains("count(*) FILTER (WHERE __tycho_gk) AS total_shown"),
            "{folded}"
        );
        assert!(folded.contains("CAST(NULL AS DOUBLE) AS t2"), "{folded}");
        let stored = years.stored_rows_sql("t", &source).unwrap();
        assert!(stored.contains("count(*) AS total_of"), "{stored}");
    }

    #[test]
    fn a_periods_value_is_drawn_as_its_period() {
        let drawn = |period: Period, text: &str| period.label(text);
        assert_eq!(drawn(Period::Year, "2025-01-01"), "2025");
        assert_eq!(drawn(Period::Quarter, "2025-04-01"), "2025 Q2");
        assert_eq!(drawn(Period::Month, "2025-03-01"), "2025-03");
        // A week by ISO 8601: Monday 2024-12-30 is in 2025's first week,
        // and Monday 2020-12-28 in 2020's 53rd.
        assert_eq!(drawn(Period::Week, "2025-03-10"), "2025-W11");
        assert_eq!(drawn(Period::Week, "2024-12-30"), "2025-W01");
        assert_eq!(drawn(Period::Week, "2020-12-28"), "2020-W53");
        assert_eq!(drawn(Period::Week, "2021-01-04"), "2021-W01");
        // A year before 1000 keeps its zeros; a BC date its ` (BC)`.
        assert_eq!(drawn(Period::Year, "0999-01-01"), "0999");
        assert_eq!(drawn(Period::Month, "0044-03-01 (BC)"), "0044-03 (BC)");
        assert_eq!(drawn(Period::Quarter, "0044-01-01 (BC)"), "0044 Q1 (BC)");
        // A day, a weekday, and an hour are drawn as written, and so is
        // anything that doesn't read as a date.
        assert_eq!(drawn(Period::Day, "2025-03-14"), "2025-03-14");
        assert_eq!(drawn(Period::Weekday, "3"), "3");
        assert_eq!(drawn(Period::Hour, "23"), "23");
        assert_eq!(drawn(Period::Year, "soon"), "soon");
        assert_eq!(drawn(Period::Year, "2025-02-30"), "2025-02-30");
        // A pivot spread by a period labels its columns so, in time
        // order, the stored value still each period's start.
        let mut across = Across::new("launch_date", Some(Period::Quarter));
        across.take(
            &read(&[("2025-04-01", 9), ("2024-10-01", 4)], 2, 2),
            &column("launch_date", "DATE"),
        );
        let grouping = pivot(vec![Key::column("owner")], across);
        assert_eq!(
            grouping.labels(&gcat()).unwrap(),
            ["owner", "count", "2024 Q4", "2025 Q2", "NULL"]
        );
        assert_eq!(
            serde_json::json!(grouping.across.as_ref().unwrap().values),
            serde_json::json!(["2024-10-01", "2025-04-01", null])
        );
    }

    #[test]
    fn a_pivots_key_named_as_its_fixed_columns_is_refused() {
        let source = [
            column("other", "VARCHAR"),
            column("Null", "VARCHAR"),
            column("orbit", "VARCHAR"),
        ];
        for key in ["other", "Null"] {
            let pivot = pivot(vec![Key::column(key)], Across::new("orbit", None));
            assert_eq!(
                pivot.columns(&source).unwrap_err().to_string(),
                format!("Its column {key} has a name the pivot keeps for itself.")
            );
        }
        // Grouped without a spread, or as the spread itself, it's taken.
        assert!(
            Grouping::new(vec![Key::column("other")], Vec::new(), Vec::new())
                .columns(&source)
                .is_ok()
        );
        assert!(
            pivot(vec![Key::column("orbit")], Across::new("other", None))
                .columns(&source)
                .is_ok()
        );
    }

    #[test]
    fn a_periods_header_that_reads_as_a_keys_is_quoted_and_a_short_year_is_as_written() {
        // A key column named `2025`, spread by year: the year's header
        // is drawn in quotes, as any value that reads as a key's is.
        let source = [column("2025", "VARCHAR"), column("launch_date", "DATE")];
        let mut across = Across::new("launch_date", Some(Period::Year));
        across.take(
            &read(&[("2025-01-01", 9), ("2024-01-01", 4)], 0, 2),
            &source[1],
        );
        let grouping = pivot(vec![Key::column("2025")], across);
        assert_eq!(
            grouping.labels(&source).unwrap(),
            ["2025", "count", "2024", "\"2025\""]
        );
        // A year is four digits or more, whatever its sign.
        assert_eq!(Period::Year.label("-999-01-01"), "-999-01-01");
        assert_eq!(Period::Year.label("-0999-01-01"), "-0999");
    }

    #[test]
    fn the_calendar_is_counted_a_day_at_a_time() {
        // Counted from what a calendar is, not by the module's arithmetic:
        // a day after a day, a Monday every seven, and a week the first of
        // its year where its Monday falls from December 29 to January 4.
        let leaps = |year: i64| {
            let of = |n: i64| year.rem_euclid(n) == 0;
            of(400) || (of(4) && !of(100))
        };
        let mut days = -(1970 + 401) * 365 - 575;
        assert_eq!(days_from_civil(-401, 1, 1), days);
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        let mut weekday = 0;
        let mut week = None;
        for year in -401..=401 {
            let lengths = [
                31,
                if leaps(year) { 29 } else { 28 },
                31,
                30,
                31,
                30,
                31,
                31,
                30,
                31,
                30,
                31,
            ];
            for (month, length) in (1..).zip(lengths) {
                assert_eq!(days_in_month(year, month), length, "{year}-{month}");
                for day in 1..=length {
                    assert_eq!(
                        days_from_civil(year, month, day),
                        days,
                        "{year}-{month}-{day}"
                    );
                    // 1970-01-01 was a Thursday.
                    weekday = match weekday {
                        0 => (days + 3).rem_euclid(7) + 1,
                        7 => 1,
                        before => before + 1,
                    };
                    if weekday == 1 {
                        week = match (month, day) {
                            (12, 29..) => Some((year + 1, 1)),
                            (1, ..=4) => Some((year, 1)),
                            _ => week.map(|(of, week)| (of, week + 1)),
                        };
                    }
                    let date = Date {
                        year_text: "",
                        year,
                        month,
                        day,
                        bc: false,
                    };
                    assert_eq!(date.weekday(), weekday, "{year}-{month}-{day}");
                    // Known from the first year's first week on.
                    if year > -401 {
                        assert_eq!(Some(date.iso_week()), week, "{year}-{month}-{day}");
                    }
                    days += 1;
                }
            }
        }
    }

    #[test]
    fn a_text_that_isnt_a_date_is_drawn_as_written() {
        let month = |text: &str| Period::Month.label(text);
        // A month's last day, and a leap day where the year has one: 1 BC
        // is the year 0, a leap year.
        for (text, drawn) in [
            ("2025-01-31", "2025-01"),
            ("2025-04-30", "2025-04"),
            ("2025-12-31", "2025-12"),
            ("2024-02-29", "2024-02"),
            ("2000-02-29", "2000-02"),
            ("0001-02-29 (BC)", "0001-02 (BC)"),
            ("0005-02-29 (BC)", "0005-02 (BC)"),
            ("-0004-02-29", "-0004-02"),
            // The longest year read: ten characters, its sign among them.
            ("1234567890-03-01", "1234567890-03"),
            ("-123456789-03-01", "-123456789-03"),
        ] {
            assert_eq!(month(text), drawn);
        }
        for text in [
            "12345678901-03-01",
            "-1234567890-03-01",
            "2025-00-01",
            "2025-13-01",
            "2025-04-00",
            "2025-04-31",
            "2025-01-32",
            "1900-02-29",
            "2025-02-29",
            // One wrong character at a time: `:` follows `9`, so `0:`
            // would read as 10.
            "2025-0:-01",
            "2025-01-0:",
            "2025-/1-01",
            "2025/03-01",
            "2025-03/01",
            "2025-03-011",
            "2025-03-1",
            "2025-03",
            // BC is counted from 1, and written without a sign.
            "0000-03-01 (BC)",
            "-0044-03-01 (BC)",
            "0002-02-29 (BC)",
        ] {
            assert_eq!(month(text), text);
        }
    }

    #[test]
    fn a_week_is_drawn_by_its_own_year() {
        let week = |text: &str| Period::Week.label(text);
        // A week of the year after its Monday's, of the year before its
        // date's, and one in the middle of its year.
        assert_eq!(week("2024-12-30"), "2025-W01");
        assert_eq!(week("2021-01-03"), "2020-W53");
        assert_eq!(week("0044-03-15 (BC)"), "0044-W11 (BC)");
        // January 1 of 1 BC, a Saturday, is in 2 BC's last week; the same
        // day written as the year 0 is in the year -1's.
        assert_eq!(week("0001-01-01 (BC)"), "0002-W52 (BC)");
        assert_eq!(week("0000-01-01"), "-0001-W52");
        assert_eq!(week("0001-01-01"), "0001-W01");
        // No other year's date is in a week of 1 BC's, the year 0: 2 BC
        // ends on a Friday, and AD 1 begins on a Monday. What the two
        // mutants `mutants/skip.txt` skips here rest on.
        assert_eq!(week("0001-12-31 (BC)"), "0001-W52 (BC)");
        assert_eq!(week("-0001-12-31"), "-0001-W52");
    }

    #[test]
    fn a_totals_sql_is_written_a_column_at_a_time() {
        let mut source = gcat();
        source.push(column("price", "DECIMAL(10,2)"));
        let scan = || Scan::relation("SELECT * FROM gcat", 71_431);
        let grouping = Grouping::new(
            vec![Key::column("orbit"), Key::by("launch_date", Period::Year)],
            vec![
                Summary::Sum("mass_kg".into()),
                Summary::Sum("price".into()),
                Summary::CountOf("owner".into()),
                Summary::Min("launch_date".into()),
                Summary::Max("price".into()),
                Summary::Distinct("vehicle".into()),
                Summary::Median("mass_kg".into()),
            ],
            Vec::new(),
        );
        let repeat: Filters = vec![filter(
            "count",
            Op::Gt,
            Values::One(Value::Number(1.into())),
        )]
        .into();
        let typed: Filters = vec![filter("orbit", Op::NotNull, Values::None)].into();
        // Folded from the stored table: a count's and a share's 0 over no
        // group, a float's sum to its 15 digits, a decimal's plain, and what
        // doesn't fold NULL, each in its column's type.
        assert_eq!(
            grouping
                .folded_totals_sql("t", &source, &repeat, &typed)
                .unwrap(),
            "SELECT count(*) FILTER (WHERE __tycho_go) AS total_of, \
             count(*) FILTER (WHERE __tycho_gk) AS total_shown, \
             count(*) FILTER (WHERE __tycho_go AND \"orbit\" IS NULL) AS total_null_of, \
             count(*) FILTER (WHERE __tycho_gk AND \"orbit\" IS NULL) AS total_null_shown, \
             CAST(coalesce(sum(\"count\") FILTER (WHERE __tycho_gk), 0) AS BIGINT) AS t0, \
             CAST(coalesce(sum(\"share\") FILTER (WHERE __tycho_gk), 0) AS DOUBLE) AS t1, \
             CAST(CASE WHEN abs(sum(\"sum(mass_kg)\") FILTER (WHERE __tycho_gk)) < 1e15 \
             THEN CAST(format('{:.15g}', fsum(\"sum(mass_kg)\") FILTER (WHERE __tycho_gk)) AS DOUBLE) \
             ELSE sum(\"sum(mass_kg)\") FILTER (WHERE __tycho_gk) END AS DOUBLE) AS t2, \
             CAST(sum(\"sum(price)\") FILTER (WHERE __tycho_gk) AS DECIMAL(38,2)) AS t3, \
             CAST(coalesce(sum(\"count(owner)\") FILTER (WHERE __tycho_gk), 0) AS BIGINT) AS t4, \
             CAST(min(\"min(launch_date)\") FILTER (WHERE __tycho_gk) AS DATE) AS t5, \
             CAST(max(\"max(price)\") FILTER (WHERE __tycho_gk) AS DECIMAL(10,2)) AS t6, \
             CAST(NULL AS BIGINT) AS t7, CAST(NULL AS DOUBLE) AS t8, \
             CAST(coalesce(sum(\"distinct(vehicle)\") FILTER (WHERE __tycho_gk), 0) AS BIGINT) AS total_distinct \
             FROM (SELECT *, CASE WHEN (\"count\" > 1) THEN true ELSE false END AS __tycho_go, \
             CASE WHEN (\"count\" > 1) AND (\"orbit\" IS NOT NULL) THEN true ELSE false END AS __tycho_gk FROM t)"
        );
        // With no filter, nothing is flagged and the table is read as it is.
        let plain = grouping
            .folded_totals_sql("t", &source, &Filters::new(), &Filters::new())
            .unwrap();
        assert!(
            !plain.contains("__tycho_g") && plain.ends_with(" AS total_distinct FROM t"),
            "{plain}"
        );
        // From the rows, a column a column of its table past its keys.
        assert_eq!(
            grouping.totals_sql(scan(), &source, None).unwrap(),
            "SELECT CAST(count(*) AS BIGINT) AS t0, \
             CAST(CAST(count(*) AS DOUBLE) * 100 / nullif(count(*), 0) AS DOUBLE) AS t1, \
             CAST(CASE WHEN abs(sum(nullif(c0, 'nan'::DOUBLE))) < 1e15 \
             THEN CAST(format('{:.15g}', fsum(nullif(c0, 'nan'::DOUBLE))) AS DOUBLE) \
             ELSE sum(nullif(c0, 'nan'::DOUBLE)) END AS DOUBLE) AS t2, \
             CAST(sum(c1) AS DECIMAL(38,2)) AS t3, CAST(count(c2) AS BIGINT) AS t4, \
             CAST(min(c3) AS DATE) AS t5, CAST(max(c1) AS DECIMAL(10,2)) AS t6, \
             CAST(count(DISTINCT c4) AS BIGINT) AS t7, \
             CAST(median(nullif(c0, 'nan'::DOUBLE)) AS DOUBLE) AS t8 \
             FROM (SELECT c0, c1, c2, c3, c4 FROM (SELECT \"mass_kg\" AS c0, \"price\" AS c1, \
             \"owner\" AS c2, \"launch_date\" AS c3, \"vehicle\" AS c4, true AS k \
             FROM (SELECT * FROM gcat)))"
        );
        // One that reads no column of its own reads its key's: a scan reads
        // one at least.
        let bare = Grouping::new(vec![Key::column("orbit")], Vec::new(), Vec::new());
        assert!(bare.totals_sql(scan(), &source, None).unwrap().ends_with(
            "FROM (SELECT c0 FROM (SELECT \"orbit\" AS c0, true AS k FROM (SELECT * FROM gcat)))"
        ));
        // A pivot's, folded and from the rows, by its value: a count's cell
        // with no rows is 0, a sum's NULL, and a distinct count's groups'
        // are added up.
        let of = |value: Summary| {
            let mut cells = pivot(
                vec![Key::column("country")],
                Across::carried("orbit", None, vec![Value::Text("LEO".into())]).unwrap(),
            );
            cells.summaries = vec![value];
            (
                cells
                    .folded_totals_sql("t", &source, &Filters::new(), &Filters::new())
                    .unwrap(),
                cells.totals_sql(scan(), &source, None).unwrap(),
            )
        };
        let none = "CAST(0 AS BIGINT) AS total_distinct";
        for value in [Summary::Count, Summary::CountOf("owner".into())] {
            let cell = if value == Summary::Count { "n" } else { "v" };
            let (folded, rows) = of(value);
            assert!(
                folded.contains("CAST(coalesce(sum(\"c0\"), 0) AS BIGINT) AS t1")
                    && folded.contains(none),
                "{folded}"
            );
            assert!(
                rows.starts_with(&format!(
                    "SELECT CAST(coalesce(sum(n), 0) AS BIGINT) AS t0, \
                     CAST(coalesce(any_value({cell}) FILTER (WHERE j = 0), 0) AS BIGINT) AS t1, \
                     CAST(coalesce(any_value({cell}) FILTER (WHERE j = 1), 0) AS BIGINT) AS t2, \
                     CAST(coalesce(any_value({cell}) FILTER (WHERE j = 2), 0) AS BIGINT) AS t3 FROM"
                )),
                "{rows}"
            );
        }
        let (folded, rows) = of(Summary::Sum("mass_kg".into()));
        assert!(
            folded.contains("fsum(\"c0\")) AS DOUBLE) ELSE sum(\"c0\") END AS DOUBLE) AS t1")
                && folded.contains(none),
            "{folded}"
        );
        assert!(
            rows.contains("CAST(any_value(v) FILTER (WHERE j = 0) AS DOUBLE) AS t1"),
            "{rows}"
        );
        let (folded, _) = of(Summary::Distinct("owner".into()));
        assert!(
            folded.contains("CAST(NULL AS BIGINT) AS t1")
                && folded.contains(
                    "CAST(coalesce(sum(\"c0\"), 0) + coalesce(sum(\"c1\"), 0) \
                     + coalesce(sum(\"c2\"), 0) AS BIGINT) AS total_distinct"
                ),
            "{folded}"
        );
    }

    #[test]
    fn the_totals_answers_are_read_from_arrow() {
        let one = |value: i64| ints(&[Some(value)]);
        // After three columns of another read's, as the stored check's six.
        let folded = |null_of: i64, null_shown: i64| {
            vec![
                ("groups", one(900)),
                ("n", one(901)),
                ("most", one(902)),
                ("total_of", one(122)),
                ("total_shown", one(35)),
                ("total_null_of", one(null_of)),
                ("total_null_shown", one(null_shown)),
                ("t0", one(71_431)),
                ("t1", Arc::new(Float64Array::from(vec![62.5])) as ArrayRef),
                ("t2", ints(&[None])),
                ("total_distinct", one(417)),
            ]
        };
        let folding = [true, true, false];
        assert_eq!(
            Folded::read(&result(folded(1, 0)), 3, &folding).unwrap(),
            Folded {
                of: 122,
                shown: 35,
                null_of: true,
                null_shown: false,
                values: vec![
                    Some(CellValue::Text("71431".into())),
                    Some(CellValue::Float(62.5)),
                    None,
                ],
                distinct: 417,
            }
        );
        let read = Folded::read(&result(folded(0, 1)), 3, &folding).unwrap();
        assert_eq!((read.null_of, read.null_shown), (false, true));
        // A column short is refused for what it is.
        let mut short = folded(1, 0);
        short.pop();
        assert_eq!(
            Folded::read(&result(short), 3, &folding).unwrap_err().0,
            "totals read 2 columns for 3"
        );
        // The totals read from the rows: each as the table draws a cell.
        assert_eq!(
            totals_read(&result(vec![
                ("t0", one(3)),
                ("t1", Arc::new(Float32Array::from(vec![1.5])) as ArrayRef,),
                ("t2", ints(&[None])),
                (
                    "t3",
                    Arc::new(StringArray::from(vec![Some("LEO")])) as ArrayRef,
                ),
            ])),
            [
                CellValue::Text("3".into()),
                CellValue::Float32(1.5),
                CellValue::Null,
                CellValue::Text("LEO".into()),
            ]
        );
        // `duplicates`' own answer, and its totals.
        let repeated = Repeated::read(&result(vec![("keys", one(87)), ("rows", one(190))]));
        let repeated = repeated.unwrap();
        assert_eq!((repeated.keys, repeated.rows), (87, 190));
        let totals = Folded::repeated(repeated);
        assert_eq!((totals.of, totals.shown), (87, 87));
        assert_eq!(totals.values, [Some(CellValue::Text("190".into()))]);
        // An infinite largest cell shades nothing; none at all is refused.
        let stored = |cell: Option<f64>| {
            Stored::read(&result(vec![
                ("groups", one(1)),
                ("n", one(2)),
                ("keys", one(3)),
                ("repeated", one(4)),
                ("most", one(5)),
                ("cell", Arc::new(Float64Array::from(vec![cell])) as ArrayRef),
            ]))
        };
        let read = stored(Some(f64::INFINITY)).unwrap();
        assert_eq!(read.cell, 0.0);
        assert_eq!((read.repeated.keys, read.repeated.rows), (3, 4));
        assert!(stored(None).is_err());
    }

    #[test]
    fn a_summarys_type_is_duckdbs_own() {
        let of = |summary: &str, data_type: &str| {
            let source = [column("k", "VARCHAR"), column("x", data_type)];
            let summary = Summary::read(&format!("{summary}(x)")).unwrap();
            let grouping = Grouping::new(vec![Key::column("k")], vec![summary], Vec::new());
            grouping.columns(&source).unwrap()[3].data_type.clone()
        };
        for (summary, data_type, made) in [
            // Exact at the widest of its kind, but for an unsigned 128-bit
            // number's.
            ("sum", "BIGINT", "HUGEINT"),
            ("sum", "UTINYINT", "HUGEINT"),
            ("sum", "UHUGEINT", "DOUBLE"),
            ("sum", "DECIMAL(10,2)", "DECIMAL(38,2)"),
            ("sum", "FLOAT", "DOUBLE"),
            ("avg", "DECIMAL(10,2)", "DOUBLE"),
            ("avg", "BIGINT", "DOUBLE"),
            // Of whole numbers a median falls between two; a decimal's or
            // a time's is one of its own type.
            ("median", "INTEGER", "DOUBLE"),
            ("median", "DECIMAL(10,2)", "DECIMAL(10,2)"),
            ("median", "DATE", "TIMESTAMP"),
            ("median", "TIMESTAMP", "TIMESTAMP"),
            ("min", "BIGINT", "BIGINT"),
            ("count", "DOUBLE", "BIGINT"),
            ("distinct", "DOUBLE", "BIGINT"),
        ] {
            assert_eq!(of(summary, data_type), made, "{summary} of {data_type}");
        }
    }

    #[test]
    fn a_count_of_a_column_counts_its_nans() {
        // Every other summary leaves NaN out: `count(col)` is of what
        // isn't null, and a NaN isn't.
        let grouping = Grouping::new(
            vec![Key::column("orbit")],
            vec![
                Summary::CountOf("mass_kg".into()),
                Summary::Distinct("mass_kg".into()),
                Summary::Max("mass_kg".into()),
            ],
            Vec::new(),
        );
        let sql = grouping
            .sql(Scan::parquet("f.parquet", 10), &gcat())
            .unwrap();
        assert!(sql.contains(" count(c1) AS \"count(mass_kg)\""), "{sql}");
        assert!(
            sql.contains("count(DISTINCT nullif(c1, 'nan'::DOUBLE))"),
            "{sql}"
        );
        assert!(sql.contains("max(nullif(c1, 'nan'::DOUBLE))"), "{sql}");
    }

    #[test]
    fn a_value_has_a_column_where_its_literal_is_exact() {
        for (data_type, value, has) in [
            // A float's own digits are its value, however many.
            ("DOUBLE", "0.30000000000000004", true),
            ("DOUBLE", "nan", false),
            // A whole number of 64 bits, signed or not; past them, or with
            // a fraction, 15 digits.
            ("BIGINT", "-1234567890123456789", true),
            ("UBIGINT", "18446744073709551615", true),
            ("HUGEINT", "18446744073709551616", false),
            ("DECIMAL(18,3)", "123456789012.345", true),
            ("DECIMAL(18,3)", "1234567890123.456", false),
            // A time in years of four digits, or none at all, to the
            // microsecond.
            ("DATE", "9999-12-31", true),
            ("DATE", "10000-01-01", false),
            ("DATE", "0044-03-15 (BC)", false),
            ("DATE", "infinity", true),
            ("DATE", "-infinity", true),
            ("TIMESTAMP", "2024-01-01 00:00:00.123456", true),
            ("TIMESTAMP_NS", "2024-01-01 00:00:00.1234567", false),
            ("VARCHAR", "10000-01-01", true),
        ] {
            assert_eq!(
                exact(&column("x", data_type), value),
                has,
                "{value} of {data_type}"
            );
        }
        // Only a `FLOAT`'s header is written as the single it is.
        let value = Value::Number(serde_json::from_str("1.100000023841858").unwrap());
        assert_eq!(label(&value, &[], false), "1.100000023841858");
        assert_eq!(label(&value, &[], true), "1.1");
    }

    #[test]
    fn a_spreads_values_are_read_as_the_text_they_are_told_by() {
        let mut source = gcat();
        source.push(column("zoned", "TIMESTAMP WITH TIME ZONE"));
        let text = |across: Across| {
            let sql = pivot(vec![Key::column("country")], across)
                .across_values_sql(Scan::parquet("f.parquet", 10), &source)
                .unwrap();
            let (_, after) = sql.split_once("SELECT * FROM (SELECT left(").unwrap();
            after.split_once(", 1001)").unwrap().0.to_owned()
        };
        // A period's date as a date, but a weekday's or an hour's number;
        // a zoned time in UTC, and any other as DuckDB writes it.
        assert_eq!(
            text(Across::new("launch_time", Some(Period::Day))),
            "CAST(CAST(s AS DATE) AS VARCHAR)"
        );
        assert_eq!(
            text(Across::new("launch_time", Some(Period::Hour))),
            "CAST(s AS VARCHAR)"
        );
        assert_eq!(
            text(Across::new("zoned", None)),
            "CAST(CAST(s AS TIMESTAMP) AS VARCHAR)"
        );
        assert_eq!(text(Across::new("launch_time", None)), "CAST(s AS VARCHAR)");
    }

    #[test]
    fn a_pivot_with_every_value_shown_has_no_other() {
        let source = [column("k", "VARCHAR"), column("x", "DOUBLE")];
        let mut whole = pivot(vec![Key::column("k")], Across::new("x", None));
        whole
            .across
            .as_mut()
            .unwrap()
            .take(&read(&[("0.30000000000000004", 9)], 0, 1), &source[1]);
        assert_eq!(whole.shown().len(), 3);
        assert_eq!(whole.columns(&source).unwrap().len(), 3);
        // A double's header is its own digits, never a single's.
        assert_eq!(
            whole.labels(&source).unwrap(),
            ["k", "count", "0.30000000000000004"]
        );
        // As many values as a pivot takes are taken.
        let values = (0..ACROSS_CAP).map(|at| Value::Number(at.into()));
        let full = pivot(
            vec![Key::column("k")],
            Across::carried("x", None, values.collect()).unwrap(),
        );
        assert_eq!(full.columns(&source).unwrap().len(), 2 + ACROSS_CAP + 2);
    }

    #[test]
    fn a_name_met_twice_before_takes_the_next_number() {
        let source = [column("count", "BIGINT"), column("count 2", "BIGINT")];
        let grouping = Grouping::new(
            vec![Key::column("count"), Key::column("count 2")],
            Vec::new(),
            Vec::new(),
        );
        assert_eq!(grouping.count_column(&source).unwrap(), "count 3");
    }

    #[test]
    fn a_whole_number_is_compared_by_its_digits_up_to_1e38() {
        let as_text = |json: &str| {
            let value = Value::Number(serde_json::from_str(json).unwrap());
            compared_as(&column("x", "DOUBLE"), &value)
        };
        assert_eq!(as_text("1e19"), "10000000000000000000");
        assert_eq!(as_text("-2.5e0"), "-2.5");
        // From there on, as it's written.
        assert_eq!(as_text("1e38"), "1e38");
        assert_eq!(as_text("-1e38"), "-1e38");
    }

    #[test]
    fn thousands_are_set_apart_from_the_right() {
        for (text, apart) in [
            ("12", "12"),
            ("123", "123"),
            ("1234", "1,234"),
            ("123456", "123,456"),
            ("-123456.789", "-123,456.789"),
        ] {
            assert_eq!(thousands(text), apart);
        }
    }
}
