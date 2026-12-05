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
//!   a Parquet file, DuckDB-Wasm's `date_trunc` of a NULL date leaves a
//!   value of its own under each NULL, and a `GROUP BY` would group every
//!   NULL row apart. A
//!   zoned timestamp is grouped in UTC: DuckDB-Wasm has no ICU.
//! - **A group's rows** ([`Grouping::group_rows`]) are the grouping's
//!   filters and one filter a key: its value, with the key's period on it,
//!   so the filter's SQL is the grouping's own expression and a group's
//!   rows always number its count; a NULL key `is null`.
//! - **Every group's rows** ("Show all rows", [`Grouping::all_rows_sql`]):
//!   a condition on the source's rows, the grouping read again in an
//!   `EXISTS`, which the engine's filter index builds as any filter.
//! - **`duplicates`** ([`duplicates`]) is a grouping of its columns kept
//!   where the count is over 1, made with the view's filters, and its
//!   answer how many keys repeat over the rows in view ([`duplicates_sql`]).

use std::fmt;

use seiza_duckdb::arrow::QueryResult;
use seiza_duckdb::sql::{ColumnInfo, keep_case, quote_identifier};
use serde::{Deserialize, Serialize};

use crate::catalog::{Answers, Entry, Part, PartKind, Which};
use crate::dataset::format_count;
use crate::filter::{Filter, Kind, Op, Value, Values, where_sql};
use crate::profile::{Scan, Unreadable, count};

/// A key's period: a date or a timestamp grouped by its year, …, or day,
/// or by the cyclic weekday or hour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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
            Kind::Time => format!("hour applies to a timestamp, and {} is a date", column.name),
            kind => format!(
                "{} applies to a date or a time, and {} holds {}",
                self.as_str(),
                column.name,
                kind.name()
            ),
        }
    }

    /// `operand`, a value of `column`, grouped by this period, behind a
    /// NULL `CASE` whatever the period (see the module's note). A zoned
    /// timestamp is its UTC time.
    pub fn sql(self, operand: &str, column: &ColumnInfo) -> String {
        let value = if zoned(column) {
            format!("CAST({operand} AS TIMESTAMP)")
        } else {
            operand.to_owned()
        };
        let period = match self {
            Period::Weekday => format!("isodow({value})"),
            Period::Hour => format!("hour({value})"),
            truncated => format!("date_trunc('{}', {value})", truncated.as_str()),
        };
        format!("CASE WHEN {operand} IS NULL THEN NULL ELSE {period} END")
    }

    /// DuckDB's type of [`Period::sql`]: a date, a timestamp's year to day
    /// too (`date_trunc` of a date's part is a date), and a weekday or an
    /// hour a number.
    pub fn result_type(self) -> &'static str {
        match self {
            Period::Weekday | Period::Hour => "BIGINT",
            _ => "DATE",
        }
    }
}

impl fmt::Display for Period {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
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
    /// regard to case, the column as written between the parentheses.
    pub fn read(text: &str) -> Option<Summary> {
        let text = text.trim();
        if text.eq_ignore_ascii_case("count") {
            return Some(Summary::Count);
        }
        let (function, rest) = text.split_once('(')?;
        let column = rest.strip_suffix(')')?.trim();
        if column.is_empty() {
            return None;
        }
        let column = column.to_owned();
        Some(match function.trim().to_ascii_lowercase().as_str() {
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
            Summary::Count | Summary::CountOf(_) | Summary::Distinct(_) => {
                &[Kind::Number, Kind::Text, Kind::Time, Kind::Boolean]
            }
        }
    }

    /// Its SQL over `operand`, the column's value.
    fn sql(&self, operand: &str) -> String {
        match self {
            Summary::Count => "count(*)".into(),
            Summary::Sum(_) => format!("sum({operand})"),
            Summary::Avg(_) => format!("avg({operand})"),
            Summary::Min(_) => format!("min({operand})"),
            Summary::Max(_) => format!("max({operand})"),
            Summary::CountOf(_) => format!("count({operand})"),
            Summary::Distinct(_) => format!("count(DISTINCT {operand})"),
            Summary::Median(_) => format!("median({operand})"),
        }
    }

    /// DuckDB's type of its value over `column` (`count`'s, with none), as
    /// far as its kind goes: what a filter on the grouped table reads it as.
    fn result_type(&self, column: Option<&ColumnInfo>) -> String {
        match (self, column) {
            (Summary::Count | Summary::CountOf(_) | Summary::Distinct(_), _) => "BIGINT".into(),
            (Summary::Sum(_) | Summary::Avg(_), _) => "DOUBLE".into(),
            // A median of dates falls between two: a timestamp.
            (Summary::Median(_), Some(column)) if column.data_type == "DATE" => "TIMESTAMP".into(),
            (_, Some(column)) if Kind::of(column) == Kind::Time => column.data_type.clone(),
            _ => "DOUBLE".into(),
        }
    }
}

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.column() {
            None => f.write_str("count"),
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
    /// A summary its column's kind doesn't take.
    Summary { summary: String, kind: Kind },
    /// A filter it was made with, or one on the grouped table, that can't
    /// apply.
    Filter(String),
    /// A source column named as one of the grouping's own SQL names.
    Reserved(String),
}

impl fmt::Display for GroupRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoKeys => f.write_str("A grouping needs a column to group by."),
            Self::NoColumn(name) => write!(f, "There's no column {name}."),
            Self::Period(why) => f.write_str(&sentence(why)),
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

/// A grouping: `group launch_date by year, orbit sum(mass_kg)` over the
/// filters it was made with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grouping {
    pub keys: Vec<Key>,
    /// Beside the count, which every grouping has first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub summaries: Vec<Summary>,
    /// The filters of the view it was made of, as they were.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<Filter>,
    /// Whether its table has a `share` column after the count: each
    /// group's count as a percent of the rows it grouped (Grouping 1). A
    /// grouping's, not `duplicates`' (Duplicates 1 draws none).
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub share: bool,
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
}

impl Checked<'_> {
    /// The place of its first summary's column.
    fn first_summary(&self) -> usize {
        self.keys.len() + 1 + usize::from(self.share)
    }
}

impl Grouping {
    pub fn new(keys: Vec<Key>, summaries: Vec<Summary>, filters: Vec<Filter>) -> Self {
        Self {
            keys,
            summaries,
            filters,
            share: true,
        }
    }

    /// How many of the source's columns it reads, its keys' and its
    /// summaries', each once: what its peak is estimated from
    /// (`crate::peak::Build::Group`).
    pub fn columns_read(&self) -> u64 {
        let mut read: Vec<&str> = self.keys.iter().map(|key| key.column.as_str()).collect();
        read.extend(self.summaries.iter().filter_map(Summary::column));
        read.sort_unstable();
        read.dedup();
        read.len() as u64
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
            .find(|column| column.name.starts_with(ALL_ROWS_KEY))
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
        if self.share {
            names.push("share".to_owned());
            types.push("DOUBLE".to_owned());
        }
        let mut summaries: Vec<(&Summary, Option<&ColumnInfo>)> = Vec::new();
        for summary in self.summaries_shown() {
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
            names.push(summary.to_string());
            types.push(summary.result_type(column));
            summaries.push((summary, column));
        }
        let condition =
            where_sql(&self.filters, source).map_err(|(_, why)| GroupRefused::Filter(why))?;
        // A stored table's `rowid` is how its groups are paged: a column
        // of that name would hide it.
        if let Some(name) = names
            .iter()
            .find(|name| name.eq_ignore_ascii_case(STORED_ROW))
        {
            return Err(GroupRefused::Reserved(name.clone()));
        }
        Ok(Checked {
            keys,
            summaries,
            columns: unique(names)
                .into_iter()
                .zip(types)
                .map(|(name, data_type)| ColumnInfo::new(name, data_type))
                .collect(),
            condition,
            share: self.share,
        })
    }

    /// The grouped table's columns, in order: each key (named for its
    /// column, and its period: `launch_date (year)`, a zoned timestamp's
    /// `(year, UTC)`), `count`, then each summary as it's written; a name
    /// met before takes a number (`count 2`). Their types are DuckDB's as
    /// far as a column's kind goes.
    pub fn columns(&self, source: &[ColumnInfo]) -> Result<Vec<ColumnInfo>, GroupRefused> {
        Ok(self.check(source)?.columns)
    }

    /// The grouped table's column of each group's count.
    pub fn count_column(&self, source: &[ColumnInfo]) -> Result<String, GroupRefused> {
        Ok(self.check(source)?.columns[self.keys.len()].name.clone())
    }

    /// The grouping over `scan`, the source unfiltered (its own filters
    /// are applied here; with none, `scan`'s own are kept): one row a group,
    /// the count most first, then the keys in their order, NULL last.
    pub fn sql(&self, scan: Scan, source: &[ColumnInfo]) -> Result<String, GroupRefused> {
        let checked = self.check(source)?;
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
    /// second guard against a build that stores fewer rows than it was given
    /// and says nothing, as DuckDB-Wasm did over a file opened past 2 GiB of
    /// heap before the engine's patch), and the groups of more than one
    /// row and their rows (`keys`, `repeated`: `duplicates`' answer, read
    /// by [`Stored::read`]), and the largest count (`most`, the count's
    /// bars' whole range).
    pub fn stored_rows_sql(
        &self,
        table: &str,
        source: &[ColumnInfo],
    ) -> Result<String, GroupRefused> {
        let count = quote_identifier(&self.count_column(source)?);
        Ok(format!(
            "SELECT count(*) AS groups, CAST(coalesce(sum({count}), 0) AS BIGINT) AS n, \
             count(*) FILTER ({count} > 1) AS keys, \
             CAST(coalesce(sum({count}) FILTER ({count} > 1), 0) AS BIGINT) AS repeated, \
             coalesce(max({count}), 0) AS most FROM {table}"
        ))
    }

    /// The filters of one group's rows, `values` its keys' values in its
    /// row (a period's the start of its period, or its weekday or hour; a
    /// null as `None`): the grouping's own filters, then each key's. None
    /// for a count of values that isn't its keys'.
    pub fn group_rows(&self, values: &[Option<Value>]) -> Option<Vec<Filter>> {
        if values.len() != self.keys.len() {
            return None;
        }
        let mut filters = self.filters.clone();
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
        grouped: &[Filter],
    ) -> Result<String, GroupRefused> {
        let checked = self.check(source)?;
        let kept =
            where_sql(grouped, &checked.columns).map_err(|(_, why)| GroupRefused::Filter(why))?;
        let picks = checked
            .keys
            .iter()
            .enumerate()
            .map(|(at, _)| {
                format!(
                    "{} AS {ALL_ROWS_KEY}{at}",
                    quote_identifier(&checked.columns[at].name)
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        // The grouped table's filters kept by a `CASE` as the source's are.
        let groups = match kept {
            Some(kept) => format!(
                "SELECT {picks} FROM (SELECT *, {} AS {ALL_ROWS_KEEP} FROM ({})) WHERE {ALL_ROWS_KEEP}",
                keep_case(&kept),
                grouped_sql(&checked, scan)
            ),
            None => format!("SELECT {picks} FROM ({})", grouped_sql(&checked, scan)),
        };
        // The outer row's key, by its column's bare name: the subquery's
        // only names are its own.
        let matches = checked
            .keys
            .iter()
            .enumerate()
            .map(|(at, (key, column))| {
                let name = quote_identifier(&column.name);
                let outer = match key.period {
                    Some(period) => period.sql(&name, column),
                    None => name,
                };
                format!("{ALL_ROWS_GROUPS}.{ALL_ROWS_KEY}{at} IS NOT DISTINCT FROM {outer}")
            })
            .collect::<Vec<_>>()
            .join(" AND ");
        let exists = format!("EXISTS (SELECT 1 FROM ({groups}) {ALL_ROWS_GROUPS} WHERE {matches})");
        Ok(match &checked.condition {
            Some(condition) => format!("({condition}) AND {exists}"),
            None => exists,
        })
    }
}

/// The grouping's `SELECT … GROUP BY`, unordered.
fn grouped_sql(checked: &Checked, scan: Scan) -> String {
    // Each source column it reads, once, as `c<n>`.
    let mut read: Vec<&ColumnInfo> = Vec::new();
    let mut select = Vec::new();
    for (at, (key, column)) in checked.keys.iter().enumerate() {
        let operand = alias(&mut read, column);
        let value = match key.period {
            Some(period) => period.sql(&operand, column),
            None => operand,
        };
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
            .map(|column| alias(&mut read, column))
            .unwrap_or_default();
        select.push(format!(
            "{} AS {}",
            summary.sql(&operand),
            quote_identifier(&checked.columns[first + at].name)
        ));
    }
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
    let rows = scan.kept_columns(&columns);
    format!("SELECT {} FROM ({rows}) GROUP BY ALL", select.join(", "))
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

/// `names` with each met before numbered (`count`, `count 2`).
fn unique(names: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(names.len());
    for name in names {
        let mut candidate = name.clone();
        let mut n = 2;
        while out.contains(&candidate) {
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
    takes: &[Kind::Number, Kind::Text, Kind::Time, Kind::Boolean],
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
    filters: Vec<Filter>,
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
    /// double, which its filter compares). None for a row without them, or
    /// a key that's NaN or infinite, which no filter's `=` keeps.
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
                    return None;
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

/// What a stored grouping holds ([`Grouping::stored_rows_sql`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stored {
    pub groups: u64,
    /// The rows it grouped.
    pub rows: u64,
    /// Its groups of more than one row, and their rows.
    pub repeated: Repeated,
    /// Its largest group's count.
    pub most: u64,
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
        ]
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
            "hour applies to a timestamp, and launch_date is a date"
        );
        assert_eq!(
            Period::Year.refusal(&column("orbit", "VARCHAR")),
            "year applies to a date or a time, and orbit holds text"
        );
        // `date_trunc` of a date's part is a date, a timestamp's too.
        assert_eq!(Period::Year.result_type(), "DATE");
        assert_eq!(Period::Month.result_type(), "DATE");
        assert_eq!(Period::Hour.result_type(), "BIGINT");
    }

    #[test]
    fn a_period_keeps_its_null_and_a_zoned_time_is_utc() {
        let date = column("d", "DATE");
        assert_eq!(
            Period::Year.sql("c0", &date),
            "CASE WHEN c0 IS NULL THEN NULL ELSE date_trunc('year', c0) END"
        );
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
            "CASE WHEN c0 IS NULL THEN NULL ELSE date_trunc('day', CAST(c0 AS TIMESTAMP)) END"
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
            kind: "text",
            data_type: String::new(),
            hidden: false,
            value: value.map(str::to_owned),
            length: 0,
        };
        // In the view's order, not the table's: a moved key is still found.
        let row = RowValues {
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
            row: 0,
            fields: vec![field(0, None), field(1, Some("null")), field(2, Some("83"))],
        };
        assert_eq!(GroupRows::of(&row, 2).unwrap().line, "rows null, \"null\"");
        // A `FLOAT` key as its exact double; NaN or an infinity, none.
        let number = |value: &str, data_type: &str| Field {
            kind: "number",
            data_type: data_type.into(),
            ..field(0, Some(value))
        };
        let row = RowValues {
            row: 0,
            fields: vec![number("1.1", "FLOAT"), field(1, Some("37"))],
        };
        assert_eq!(
            GroupRows::of(&row, 1).unwrap().line,
            "rows 1.100000023841858"
        );
        let row = RowValues {
            row: 0,
            fields: vec![number("12.5", "DOUBLE"), field(1, Some("3"))],
        };
        assert_eq!(GroupRows::of(&row, 1).unwrap().line, "rows 12.5");
        for (value, data_type) in [("NaN", "DOUBLE"), ("inf", "FLOAT"), ("-inf", "DOUBLE")] {
            let row = RowValues {
                row: 0,
                fields: vec![number(value, data_type), field(1, Some("3"))],
            };
            assert_eq!(GroupRows::of(&row, 1), None, "{value}");
        }
        // A count that isn't one is no group's.
        let row = RowValues {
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
        let (repeated, _) = duplicates(&["orbit".into()], Vec::new(), &gcat()).unwrap();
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
            "Hour applies to a timestamp, and launch_date is a date."
        );
        assert_eq!(
            refused(vec![Key::by("orbit", Period::Year)], Vec::new()),
            "Year applies to a date or a time, and orbit holds text."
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
            "SELECT CASE WHEN c0 IS NULL THEN NULL ELSE date_trunc('year', c0) END AS \"launch_date (year)\", \
             c1 AS \"orbit\", count(*) AS \"count\", \
             CAST(count(*) AS DOUBLE) * 100 / sum(count(*)) OVER () AS \"share\", sum(c2) AS \"sum(mass_kg)\", median(c2) AS \"median(mass_kg)\" \
             FROM (SELECT c0, c1, c2 FROM (SELECT \"launch_date\" AS c0, \"orbit\" AS c1, \"mass_kg\" AS c2, \
             CASE WHEN (\"object_type\" = 'Payload') THEN true ELSE false END AS k \
             FROM read_parquet('tycho/file-1.parquet')) WHERE k) GROUP BY ALL \
             ORDER BY \"count\" DESC, \"launch_date (year)\" NULLS LAST, \"orbit\" NULLS LAST"
        );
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
            "CASE WHEN \"launch_date\" IS NULL THEN NULL ELSE date_trunc('year', \"launch_date\") END = DATE '1999-01-01'"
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
            "year applies to a date or a time, and orbit holds text"
        );
        // As JSON, the period beside the column.
        assert_eq!(
            serde_json::to_string(&rows[1]).unwrap(),
            r#"{"column":"launch_date","period":"year","op":"=","value":"1999-01-01"}"#
        );
    }

    #[test]
    fn every_groups_rows_are_an_exists_on_its_keys() {
        let (grouping, repeated) = duplicates(&["name".into()], Vec::new(), &gcat()).unwrap();
        let condition = grouping
            .all_rows_sql(Scan::parquet("f.parquet", 10), &gcat(), &[repeated])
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
            .all_rows_sql(Scan::parquet("f.parquet", 10), &source, &[])
            .unwrap();
        assert!(
            condition.ends_with("__tycho_gs.__tycho_g0 IS NOT DISTINCT FROM \"k\" AND __tycho_gs.__tycho_g1 IS NOT DISTINCT FROM \"g\")"),
            "{condition}"
        );
        // `duplicates` of a column named `count` filters the count, `count 2`.
        let source = vec![column("count", "BIGINT")];
        let (_, repeated) = duplicates(&["count".into()], Vec::new(), &source).unwrap();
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
            .all_rows_sql(Scan::parquet("f.parquet", 10), &gcat(), &[])
            .unwrap();
        assert!(
            condition.starts_with("((\"orbit\" IS NOT NULL)) AND EXISTS"),
            "{condition}"
        );
        assert!(condition.ends_with(
            "__tycho_gs WHERE __tycho_gs.__tycho_g0 IS NOT DISTINCT FROM CASE WHEN \"end_date\" IS NULL THEN NULL ELSE date_trunc('year', \"end_date\") END)"
        ), "{condition}");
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
        // A group's count, read from the grouped table by its own columns
        // (no period: the grouped column is the period's value), against
        // its rows' count through `group_rows`.
        let group = |case: &str, grouping: Grouping, values: Vec<Option<Value>>| {
            let columns = grouping.columns(&source).unwrap();
            let picked: Vec<Filter> = values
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
        let (names, repeated) = duplicates(&["name".into()], Vec::new(), &source).unwrap();
        all("rows all of duplicates name", names, vec![repeated.clone()]);
        let (pairs, repeated) =
            duplicates(&["name".into(), "orbit".into()], Vec::new(), &source).unwrap();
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
        // The last line: how many there are, so the runner knows none was
        // lost to a panic partway.
        println!("{}", serde_json::json!({ "cases": printed.get() }));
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
}
