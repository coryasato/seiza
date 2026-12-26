//! The view state's filters and its sort, as they're written down and as
//! SQL: a filter is a column by name, an operator, and its value or
//! values; the filters are combined with `AND` into the source's `WHERE`
//! (`docs/DECISIONS.md`, "Table and paging", 2026-11-26). Every value reaches SQL
//! through [`literal`], which reads it as the column's type and quotes it:
//! a filter's text is never joined into SQL as given.

use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};

use seiza_duckdb::sql::{ColumnInfo, quote_identifier, string_literal};
use seiza_tall_table::ColumnKind;
use serde::{Deserialize, Serialize};

use crate::group::Period;

/// A filter as the view state writes it: on GCAT,
/// `{"column": "inclination_deg", "op": ">=", "value": 90}`.
///
/// **A list (`in`, `not in`) is a set** (`docs/DECISIONS.md`, "Scope",
/// 2026-12-06): two filters whose lists hold the same values in another
/// order are equal, hash alike, and write one SQL, all through
/// [`Filter::listed`]; the order it was written in is kept for its words,
/// its chip, and its JSON, and a value written twice is dropped where a
/// filter is made ([`Filter::drop_repeats`]). `between`'s two values stay
/// as written: the first is the low end.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Filter {
    pub column: String,
    /// A period of a date or a timestamp the filter compares in place of
    /// the column's value (`launch_date (year) = 1999`): a group's rows
    /// (`crate::group`), whose SQL is the grouping's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period: Option<Period>,
    pub op: Op,
    /// None for `is null` and `not null`; a list for `in` and `between`.
    #[serde(default, skip_serializing_if = "Values::is_none")]
    pub value: Values,
}

/// A filter's operator, as the grammar spells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Op {
    #[serde(rename = "=")]
    Eq,
    #[serde(rename = "!=")]
    Ne,
    #[serde(rename = ">")]
    Gt,
    #[serde(rename = ">=")]
    Ge,
    #[serde(rename = "<")]
    Lt,
    #[serde(rename = "<=")]
    Le,
    #[serde(rename = "contains")]
    Contains,
    #[serde(rename = "starts")]
    Starts,
    #[serde(rename = "in")]
    In,
    /// None of a list. It keeps the column's NULLs, as `!=` does.
    #[serde(rename = "not in")]
    NotIn,
    #[serde(rename = "between")]
    Between,
    #[serde(rename = "is null")]
    IsNull,
    #[serde(rename = "not null")]
    NotNull,
}

impl Op {
    pub const ALL: [Op; 13] = [
        Op::Eq,
        Op::Ne,
        Op::Gt,
        Op::Ge,
        Op::Lt,
        Op::Le,
        Op::Contains,
        Op::Starts,
        Op::In,
        Op::NotIn,
        Op::Between,
        Op::IsNull,
        Op::NotNull,
    ];

    /// As the grammar writes it.
    pub fn as_str(self) -> &'static str {
        match self {
            Op::Eq => "=",
            Op::Ne => "!=",
            Op::Gt => ">",
            Op::Ge => ">=",
            Op::Lt => "<",
            Op::Le => "<=",
            Op::Contains => "contains",
            Op::Starts => "starts",
            Op::In => "in",
            Op::NotIn => "not in",
            Op::Between => "between",
            Op::IsNull => "is null",
            Op::NotNull => "not null",
        }
    }

    /// The operator as the grammar reads it, case ignored: its spelling,
    /// `==` for `=`, `<>` for `!=`, `is not null` for `not null`, and `is
    /// not in` for `not in`.
    pub fn read(text: &str) -> Option<Op> {
        let lower = text.to_lowercase();
        match lower.as_str() {
            "==" => return Some(Op::Eq),
            "<>" => return Some(Op::Ne),
            "is not null" => return Some(Op::NotNull),
            "is not in" => return Some(Op::NotIn),
            _ => {}
        }
        Op::ALL.into_iter().find(|op| op.as_str() == lower)
    }

    /// The operator in a filter's words, as the editor reads it: `is at
    /// least`, and for a time `is on or after`.
    pub fn words(self, kind: Kind) -> &'static str {
        let time = kind == Kind::Time;
        match self {
            Op::Eq => "is",
            Op::Ne => "is not",
            Op::Gt if time => "is after",
            Op::Gt => "is more than",
            Op::Ge if time => "is on or after",
            Op::Ge => "is at least",
            Op::Lt if time => "is before",
            Op::Lt => "is less than",
            Op::Le if time => "is on or before",
            Op::Le => "is at most",
            Op::Contains => "contains",
            Op::Starts => "starts with",
            Op::In => "is any of",
            Op::NotIn => "is none of",
            Op::Between => "is between",
            Op::IsNull => "has no value",
            Op::NotNull => "has a value",
        }
    }

    /// How many values it takes.
    pub fn arity(self) -> Arity {
        match self {
            Op::IsNull | Op::NotNull => Arity::None,
            Op::In | Op::NotIn => Arity::List,
            Op::Between => Arity::Two,
            _ => Arity::One,
        }
    }

    /// Whether a column of `kind` takes it: the comparisons and `between`
    /// for numbers and times, `contains` and `starts` for text (a nested
    /// column's too, matched as its cells' text), `=`, `!=`,
    /// `in`, `not in`, and the nulls for every type but a boolean's, which
    /// takes `=`, `!=`, and the nulls.
    pub fn takes(self, kind: Kind) -> bool {
        match self {
            Op::Eq | Op::Ne | Op::IsNull | Op::NotNull => true,
            Op::In | Op::NotIn => kind != Kind::Boolean,
            Op::Gt | Op::Ge | Op::Lt | Op::Le | Op::Between => {
                matches!(kind, Kind::Number | Kind::Time)
            }
            Op::Contains | Op::Starts => kind.is_text(),
        }
    }
}

impl fmt::Display for Op {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// How many values an operator takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arity {
    None,
    One,
    Two,
    List,
}

/// What a column holds, as a filter reads its values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Number,
    Text,
    Time,
    Boolean,
    /// A list, an object, or a JSON value (`crate::nested`): matched as the
    /// text its cells show, and with no order to sort by
    /// (`docs/DECISIONS.md`, "Scope", 2026-12-21, "A nested column is a kind
    /// of its own…").
    Nested,
}

impl Kind {
    /// Every kind: what a question or a summary takes that takes any column.
    pub const ALL: &'static [Kind] = &[
        Kind::Number,
        Kind::Text,
        Kind::Time,
        Kind::Boolean,
        Kind::Nested,
    ];

    /// `column`'s, by its type alone. A nested column's is asked first: the
    /// table draws it as text, so its `ColumnKind` doesn't say.
    pub fn of(column: &ColumnInfo) -> Self {
        if crate::nested::nested(&column.data_type) {
            return Kind::Nested;
        }
        match column.tall_table_column().kind() {
            ColumnKind::Integer { .. } | ColumnKind::Float | ColumnKind::Decimal => Kind::Number,
            ColumnKind::Date | ColumnKind::Timestamp => Kind::Time,
            ColumnKind::Boolean => Kind::Boolean,
            _ => Kind::Text,
        }
    }

    /// Whether its values are compared as text: a text column's, and a
    /// nested one's, by the text its cells show. **Ask this, never
    /// `== Kind::Text`,** which passes over a nested column.
    pub fn is_text(self) -> bool {
        matches!(self, Kind::Text | Kind::Nested)
    }

    /// The operators a column of this kind takes, in the grammar's order.
    pub fn ops(self) -> impl Iterator<Item = Op> {
        Op::ALL.into_iter().filter(move |op| op.takes(self))
    }

    /// A sort's direction in this kind's words: `oldest first`, `A to Z`. A
    /// nested column has no sort (`crate::nested::Shape::no_order`), so its
    /// words, a text's, are never said.
    pub fn order_words(self, direction: Direction) -> &'static str {
        match (self, direction) {
            (Kind::Number, Direction::Asc) => "smallest first",
            (Kind::Number, Direction::Desc) => "largest first",
            (Kind::Time, Direction::Asc) => "oldest first",
            (Kind::Time, Direction::Desc) => "newest first",
            (Kind::Text | Kind::Nested, Direction::Asc) => "A to Z",
            (Kind::Text | Kind::Nested, Direction::Desc) => "Z to A",
            (Kind::Boolean, Direction::Asc) => "false first",
            (Kind::Boolean, Direction::Desc) => "true first",
        }
    }

    /// As a reason names it.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Number => "a number",
            Kind::Text => "text",
            Kind::Time => "a time",
            Kind::Boolean => "true or false",
            Kind::Nested => "a nested value",
        }
    }
}

/// A filter's value or values, as written.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Values {
    #[default]
    None,
    One(Value),
    Many(Vec<Value>),
}

impl Values {
    pub fn is_none(&self) -> bool {
        matches!(self, Values::None)
    }
}

/// One value, as JSON writes it: a number, text (a date or a timestamp in
/// ISO form too), or a boolean; and `null`, which only a list takes (`in`'s
/// and `not in`'s, and a pivot's values, `crate::group::Across`): no
/// [`literal`] is written of it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Null,
    Bool(bool),
    Number(serde_json::Number),
    Text(String),
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Null => f.write_str("null"),
            Value::Bool(value) => write!(f, "{value}"),
            Value::Number(value) => write!(f, "{value}"),
            Value::Text(value) => f.write_str(value),
        }
    }
}

/// Why a filter can't apply to its column.
#[derive(Debug, Clone, PartialEq)]
pub enum FilterRefused {
    /// The operator isn't one the column's type takes.
    Op { op: Op, kind: Kind },
    /// Too few or too many values for the operator.
    Values { op: Op },
    /// A value that isn't the column's type.
    Value { value: String, kind: Kind },
    /// Text with a NUL character, which a SQL string can't hold.
    Nul,
    /// A number for a column that holds its digits exactly (a whole
    /// number's, a decimal's) with more digits than a float holds and than
    /// DuckDB reads exactly: compared as a float, it would keep other rows
    /// than the ones asked.
    Digits { value: String },
    /// A period its column doesn't take, and why.
    Period(String),
}

impl fmt::Display for FilterRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Op { op, kind } => write!(f, "{op} doesn't apply to {}", kind.name()),
            Self::Values { op } => match op.arity() {
                Arity::None => write!(f, "{op} takes no value"),
                Arity::One => write!(f, "{op} takes one value"),
                Arity::Two => write!(f, "{op} takes two values"),
                Arity::List => write!(f, "{op} takes a list of values"),
            },
            Self::Value { value, kind } => write!(f, "{value} isn't {}", kind.name()),
            Self::Nul => f.write_str("a value can't hold a NUL character"),
            Self::Digits { value } => {
                write!(f, "{value} has more digits than a filter compares exactly")
            }
            Self::Period(why) => f.write_str(why),
        }
    }
}

impl Filter {
    /// Its values, one by one, as written: none, one, or a list's.
    pub fn values(&self) -> Vec<&Value> {
        match &self.value {
            Values::None => Vec::new(),
            Values::One(value) => vec![value],
            Values::Many(values) => values.iter().collect(),
        }
    }

    /// A list's values as the set it is, for what compares, hashes, or
    /// writes it: in the fixed order ([`Value::fixed_cmp`]), each once (a
    /// list of one written as one value, too). None for an operator that
    /// takes no list, whose values are compared as written.
    fn listed(&self) -> Option<Vec<&Value>> {
        if self.op.arity() != Arity::List {
            return None;
        }
        let mut values = self.values();
        values.sort_by(|a, b| a.fixed_cmp(b));
        values.dedup_by(|a, b| a.fixed_cmp(b).is_eq());
        Some(values)
    }

    /// Its values as `column` compares them ([`normal_value`]), whichever
    /// way they came (typed, listed, or an agent's JSON), so two
    /// spellings of one value are one filter; then [`Filter::drop_repeats`].
    pub fn normalize(&mut self, column: &ColumnInfo) {
        let op = self.op;
        let normal = |(at, value): (usize, &mut Value)| {
            *value = normal_in(column, op, at, std::mem::replace(value, Value::Null));
        };
        match &mut self.value {
            Values::None => {}
            Values::One(value) => normal((0, value)),
            Values::Many(values) => values.iter_mut().enumerate().for_each(normal),
        }
        self.drop_repeats();
    }

    /// Drops a list's repeated values, each kept at its first place, so
    /// its words, its chip, and its JSON name each once. Nothing else
    /// changes: an operator that takes no list keeps its values as
    /// written.
    pub fn drop_repeats(&mut self) {
        if self.op.arity() != Arity::List {
            return;
        }
        if let Values::Many(values) = &mut self.value {
            // Through their order, not pair by pair: a pasted list of
            // thousands took seconds a key. Equal values sort together,
            // each after its first by place.
            let mut order: Vec<usize> = (0..values.len()).collect();
            order.sort_by(|&a, &b| values[a].fixed_cmp(&values[b]).then(a.cmp(&b)));
            let mut repeat = vec![false; values.len()];
            for pair in order.windows(2) {
                if values[pair[0]].fixed_cmp(&values[pair[1]]).is_eq() {
                    repeat[pair[1]] = true;
                }
            }
            let mut at = 0;
            values.retain(|_| {
                at += 1;
                !repeat[at - 1]
            });
        }
    }

    /// The filter as SQL over `column`, or why it can't apply: its column
    /// is named by [`quote_identifier`], each value written by [`literal`].
    /// `contains` and `starts` ignore case (both sides through DuckDB's
    /// `lower`); `=` and `in` don't. `!=` keeps the column's NULLs, as
    /// leaving a value out of the rows would (`IS DISTINCT FROM`), and so
    /// does `not in` (`IS NULL OR … NOT IN`: SQL's own drops them). A
    /// `null` in a list is written out around it, never inside: `IN` never
    /// matches a NULL, and one in a `NOT IN` leaves no row
    /// (`docs/DECISIONS.md`, "Scope", 2026-12-06).
    /// With a period, it compares the period of the column's value, as the
    /// grouping writes it (`Period::sql`), each value read as the period's
    /// type: a year's start a date or a timestamp, a weekday or an hour a
    /// number.
    ///
    /// Two rules DuckDB's own comparisons don't have (`docs/DECISIONS.md`,
    /// "Scope", 2026-12-23): **no comparison keeps NaN**, which DuckDB
    /// counts over every number, while `=` and a list that name it do; and
    /// **an end written as a date alone takes in its whole day** on a
    /// column of times ([`day_after`]), so `<= 2025-03-31` and `between`
    /// keep that day's rows and `>` starts after it.
    pub fn sql(&self, column: &ColumnInfo) -> Result<String, FilterRefused> {
        let Some(period) = self.period else {
            return self.sql_of(column, quote_identifier(&column.name));
        };
        if !period.takes(column) {
            return Err(FilterRefused::Period(period.refusal(column)));
        }
        let shown = ColumnInfo::new(column.name.clone(), period.result_type());
        self.sql_of(&shown, period.sql(&quote_identifier(&column.name), column))
    }

    /// The filter over `name`, a value of `column`.
    fn sql_of(&self, column: &ColumnInfo, name: String) -> Result<String, FilterRefused> {
        let kind = Kind::of(column);
        if !self.op.takes(kind) {
            return Err(FilterRefused::Op { op: self.op, kind });
        }
        let values: Vec<&Value> = match (self.op.arity(), &self.value) {
            (Arity::None, Values::None) => Vec::new(),
            (Arity::One, Values::One(value)) => vec![value],
            (Arity::Two, Values::Many(values)) if values.len() == 2 => values.iter().collect(),
            // A list as the set it is, so the same values in another order
            // are one SQL text, and one index or copy.
            (Arity::List, Values::Many(values)) if !values.is_empty() => {
                self.listed().unwrap_or_default()
            }
            // A list of one is one value.
            (Arity::List, Values::One(value)) => vec![value],
            _ => return Err(FilterRefused::Values { op: self.op }),
        };
        // NaN has no place in an order: only `=`, `!=`, and a list name it.
        if matches!(self.op, Op::Gt | Op::Ge | Op::Lt | Op::Le | Op::Between)
            && let Some(value) = values.iter().find(|value| is_nan(column, value))
        {
            return Err(FilterRefused::Value {
                value: value.to_string(),
                kind,
            });
        }
        // The day after an end that is a date alone, over times.
        let past = (0..values.len())
            .find(|at| is_end(self.op, *at))
            .and_then(|at| day_after(column, values[at]));
        // A list's `null` is said around the list.
        let listed = self.op.arity() == Arity::List;
        let null = listed && values.iter().any(|value| **value == Value::Null);
        let literals = values
            .into_iter()
            .filter(|value| !(listed && **value == Value::Null))
            .map(|value| literal(column, value))
            .collect::<Result<Vec<_>, _>>()?;
        // A text kind DuckDB doesn't store as VARCHAR (a UUID, a list) is
        // compared as the text the table shows.
        let operand = if kind.is_text() && column.data_type != "VARCHAR" {
            format!("CAST({name} AS VARCHAR)")
        } else {
            name.clone()
        };
        let one = || literals[0].as_str();
        let numbered = if floating(column) {
            format!(" AND NOT isnan({operand})")
        } else {
            String::new()
        };
        if let Some(past) = past {
            return Ok(match self.op {
                Op::Le => format!("{operand} < {past}"),
                Op::Gt => format!("{operand} >= {past}"),
                _ => format!("{operand} >= {} AND {operand} < {past}", one()),
            });
        }
        Ok(match self.op {
            Op::Eq => format!("{operand} = {}", one()),
            Op::Ne => format!("{operand} IS DISTINCT FROM {}", one()),
            Op::Gt => format!("{operand} > {}{numbered}", one()),
            Op::Ge => format!("{operand} >= {}{numbered}", one()),
            Op::Lt => format!("{operand} < {}", one()),
            Op::Le => format!("{operand} <= {}", one()),
            Op::Contains => format!("contains(lower({operand}), lower({}))", one()),
            Op::Starts => format!("starts_with(lower({operand}), lower({}))", one()),
            Op::In => match (null, literals.is_empty()) {
                (false, _) => format!("{operand} IN ({})", literals.join(", ")),
                (true, true) => format!("{name} IS NULL"),
                (true, false) => {
                    format!("{name} IS NULL OR {operand} IN ({})", literals.join(", "))
                }
            },
            Op::NotIn => match (null, literals.is_empty()) {
                (false, _) => format!(
                    "{name} IS NULL OR {operand} NOT IN ({})",
                    literals.join(", ")
                ),
                (true, true) => format!("{name} IS NOT NULL"),
                (true, false) => format!(
                    "{name} IS NOT NULL AND {operand} NOT IN ({})",
                    literals.join(", ")
                ),
            },
            Op::Between => format!("{operand} BETWEEN {} AND {}", literals[0], literals[1]),
            Op::IsNull => format!("{name} IS NULL"),
            Op::NotNull => format!("{name} IS NOT NULL"),
        })
    }
}

impl Value {
    /// Its place in the fixed order ([`Filter::fixed_cmp`]): a null, a
    /// boolean, a number, then text, each kind by its value. Two numbers
    /// JSON reads as equal are equal here; any other two differ (`1` and
    /// `1.0` by how they're written).
    fn fixed_cmp(&self, other: &Self) -> Ordering {
        fn rank(value: &Value) -> u8 {
            match value {
                Value::Null => 0,
                Value::Bool(_) => 1,
                Value::Number(_) => 2,
                Value::Text(_) => 3,
            }
        }
        match (self, other) {
            (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
            (Value::Number(a), Value::Number(b)) if a == b => Ordering::Equal,
            (Value::Number(a), Value::Number(b)) => {
                let float = |number: &serde_json::Number| number.as_f64().unwrap_or(f64::NAN);
                float(a)
                    .total_cmp(&float(b))
                    .then_with(|| a.to_string().cmp(&b.to_string()))
            }
            (Value::Text(a), Value::Text(b)) => a.cmp(b),
            (a, b) => rank(a).cmp(&rank(b)),
        }
    }
}

impl Values {
    fn fixed_cmp(&self, other: &Self) -> Ordering {
        fn rank(values: &Values) -> u8 {
            match values {
                Values::None => 0,
                Values::One(_) => 1,
                Values::Many(_) => 2,
            }
        }
        match (self, other) {
            (Values::One(a), Values::One(b)) => a.fixed_cmp(b),
            (Values::Many(a), Values::Many(b)) => a
                .iter()
                .zip(b)
                .map(|(a, b)| a.fixed_cmp(b))
                .find(|order| order.is_ne())
                .unwrap_or_else(|| a.len().cmp(&b.len())),
            (a, b) => rank(a).cmp(&rank(b)),
        }
    }
}

impl Filter {
    /// The fixed order of two filters, which nothing a visitor did sets:
    /// by column, then period (none first), operator (the grammar's
    /// order), and value, a list's as the set it is ([`Filter::listed`]).
    /// Total, and equal only for equal filters, so one set of filters has
    /// one fixed order ([`Filters::fixed`]).
    pub fn fixed_cmp(&self, other: &Self) -> Ordering {
        let period = |filter: &Filter| filter.period.map(|period| period as u8);
        self.column
            .cmp(&other.column)
            .then_with(|| period(self).cmp(&period(other)))
            .then_with(|| self.op.cmp(&other.op))
            .then_with(|| match (self.listed(), other.listed()) {
                (Some(a), Some(b)) => a
                    .iter()
                    .zip(&b)
                    .map(|(a, b)| a.fixed_cmp(b))
                    .find(|order| order.is_ne())
                    .unwrap_or_else(|| a.len().cmp(&b.len())),
                _ => self.value.fixed_cmp(&other.value),
            })
    }
}

/// Equal as [`Filter::fixed_cmp`] says: a list's values as a set, any
/// other's as written.
impl PartialEq for Filter {
    fn eq(&self, other: &Self) -> bool {
        self.fixed_cmp(other).is_eq()
    }
}

impl Eq for Filter {}

/// Hashed as it's compared: a list's values in the fixed order, each once.
impl Hash for Filter {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.column.hash(state);
        self.period.hash(state);
        self.op.hash(state);
        match self.listed() {
            Some(values) => {
                values.len().hash(state);
                for value in values {
                    value.hash(state);
                }
            }
            None => self.value.hash(state),
        }
    }
}

/// A view's filters (`docs/DECISIONS.md`, "Scope", 2026-12-06): a set,
/// kept in the order it draws.
///
/// - **Never one filter twice:** however it's made (a push, a list, JSON),
///   a filter already there is passed over.
/// - **Equal when it holds the same filters,** whatever their order: the
///   rows they keep are the same. Nothing compares two views' filters any
///   other way, and nothing reaches the list under it but through
///   [`Filters::drawn`] (the order to draw) or [`Filters::fixed`] (the
///   order to name by). A copy kept to tell whether to draw again
///   compares with [`Filters::drawn_alike`] too, or the same filters in
///   another order would never be drawn.
/// - **The order it draws** ([`Filters::drawn`], [`Filters::iter`]) is the
///   order the filters came in: the chips, the log's steps, a filter's
///   place in a line of words, the JSON a link carries.
/// - **The fixed order** ([`Filters::fixed`], by [`Filter::fixed_cmp`]) is
///   for anything that names, hashes, or caches by filters: their SQL
///   ([`where_sql`], which the engine's shared copies and the profile key
///   on as text), and [`Hash`]. The same filters in another order are one
///   name, so they never build a second index or copy.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Filters(#[serde(deserialize_with = "no_filter_twice")] Vec<Filter>);

/// A list as JSON carries it, each filter once.
fn no_filter_twice<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Vec<Filter>, D::Error> {
    Ok(Filters::from(Vec::<Filter>::deserialize(from)?).0)
}

impl Filters {
    pub const fn new() -> Self {
        Self(Vec::new())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn contains(&self, filter: &Filter) -> bool {
        self.0.contains(filter)
    }

    /// The columns they compare, each once, in the order drawn.
    pub fn columns(&self) -> Vec<&str> {
        let mut columns: Vec<&str> = Vec::new();
        for filter in &self.0 {
            if !columns.contains(&filter.column.as_str()) {
                columns.push(&filter.column);
            }
        }
        columns
    }

    /// The filters in the order they draw.
    pub fn drawn(&self) -> &[Filter] {
        &self.0
    }

    /// The filters in the order they draw.
    pub fn iter(&self) -> std::slice::Iter<'_, Filter> {
        self.0.iter()
    }

    /// The filters in the fixed order: what names, hashes, or caches by
    /// them reads.
    pub fn fixed(&self) -> Vec<&Filter> {
        let mut fixed: Vec<&Filter> = self.0.iter().collect();
        fixed.sort_by(|a, b| a.fixed_cmp(b));
        fixed
    }

    /// Whether `other` draws as this does: the same filters in the same
    /// order. Only for what is drawn again when the order alone changes
    /// (a probe, a copy kept to compare); two views' rows are compared
    /// by `==`.
    pub fn drawn_alike(&self, other: &Self) -> bool {
        self.0 == other.0
    }

    /// Adds `filter` last, its list's repeats dropped, unless it's there:
    /// whether it was added.
    pub fn push(&mut self, mut filter: Filter) -> bool {
        filter.drop_repeats();
        let new = !self.0.contains(&filter);
        if new {
            self.0.push(filter);
        }
        new
    }

    /// Keeps the filters `keep` says yes to, in their order.
    pub fn retain(&mut self, keep: impl FnMut(&Filter) -> bool) {
        self.0.retain(keep);
    }
}

impl PartialEq for Filters {
    fn eq(&self, other: &Self) -> bool {
        // Neither holds one twice, so as many and each found is the same
        // set.
        self.0.len() == other.0.len() && self.0.iter().all(|filter| other.0.contains(filter))
    }
}

impl Eq for Filters {}

impl Hash for Filters {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let fixed = self.fixed();
        fixed.len().hash(state);
        for filter in fixed {
            filter.hash(state);
        }
    }
}

impl Extend<Filter> for Filters {
    fn extend<I: IntoIterator<Item = Filter>>(&mut self, filters: I) {
        for filter in filters {
            self.push(filter);
        }
    }
}

impl FromIterator<Filter> for Filters {
    fn from_iter<I: IntoIterator<Item = Filter>>(filters: I) -> Self {
        let mut made = Self::new();
        made.extend(filters);
        made
    }
}

impl std::convert::From<Vec<Filter>> for Filters {
    fn from(filters: Vec<Filter>) -> Self {
        filters.into_iter().collect()
    }
}

impl<'a> IntoIterator for &'a Filters {
    type Item = &'a Filter;
    type IntoIter = std::slice::Iter<'a, Filter>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl IntoIterator for Filters {
    type Item = Filter;
    type IntoIter = std::vec::IntoIter<Filter>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

/// The most values a list names one by one in a filter's words; past it
/// they're said by their count ([`list_words`]).
pub const LIST_NAMED: usize = 3;

/// A list's values in a filter's words, after its operator's (`is any
/// of`, `is none of`), with the space before them: each as `write` writes
/// it, or their count past [`LIST_NAMED`] (` 24 values`), and its `null`
/// said last (`, or null` for `in`; `, and not null` for `not in`, which
/// keeps the NULLs without it).
pub fn list_words(op: Op, values: &[&Value], write: impl Fn(&Value) -> String) -> String {
    let named: Vec<String> = values
        .iter()
        .filter(|value| ***value != Value::Null)
        .map(|value| write(value))
        .collect();
    let null = named.len() < values.len();
    let said = if named.len() > LIST_NAMED {
        format!("{} values", named.len())
    } else {
        named.join(", ")
    };
    match (null, named.is_empty(), op) {
        (false, _, _) => format!(" {said}"),
        (true, true, _) => " null".to_owned(),
        (true, false, Op::NotIn) => format!(" {said}, and not null"),
        (true, false, _) => format!(" {said}, or null"),
    }
}

/// `value` as a SQL literal of `column`'s type, or why it isn't one. The
/// one place a filter's value is written into SQL: a number is written
/// from the number JSON read (never its text), a `FLOAT`'s as the single
/// its cells show, NaN and the infinities by the words a cell draws, a
/// date or a timestamp only once it reads as one a cell may show
/// ([`iso_time`]), a boolean as `true` or `false`, and text as a string
/// literal, its quotes doubled (no `LIKE`, so `%` and `_` are themselves).
pub fn literal(column: &ColumnInfo, value: &Value) -> Result<String, FilterRefused> {
    let kind = Kind::of(column);
    let wrong = || FilterRefused::Value {
        value: value.to_string(),
        kind,
    };
    match (kind, value) {
        (Kind::Number, Value::Text(text)) if floating(column) && not_finite(text).is_some() => {
            let word = not_finite(text).ok_or_else(wrong)?;
            Ok(format!("'{word}'::{}", column.data_type))
        }
        // `0.1` as a double is no single's value: a cell's own text would
        // keep no row. One a single can't hold stays a double.
        (Kind::Number, Value::Number(number))
            if single(column)
                && number.as_f64().is_some_and(|double| {
                    let float = double as f32;
                    float.is_finite() && (float != 0.0 || double == 0.0)
                }) =>
        {
            let float = number.as_f64().ok_or_else(wrong)? as f32;
            Ok(format!("'{float:?}'::{}", column.data_type))
        }
        (Kind::Number, Value::Number(number)) => {
            if let Some(int) = number.as_i64() {
                Ok(int.to_string())
            } else if let Some(int) = number.as_u64() {
                Ok(int.to_string())
            } else {
                let float = number.as_f64().filter(|float| float.is_finite());
                float
                    .map(|float| format!("{float:?}::DOUBLE"))
                    .ok_or_else(wrong)
            }
        }
        (Kind::Time, Value::Text(text)) => {
            let iso = iso_time(text, column).ok_or_else(wrong)?;
            Ok(time_literal(column, &iso))
        }
        (Kind::Boolean, Value::Bool(on)) => Ok(on.to_string()),
        (Kind::Text | Kind::Nested, Value::Text(text)) => {
            if text.contains('\0') {
                return Err(FilterRefused::Nul);
            }
            Ok(string_literal(text))
        }
        // Kept as typed by `typed_value`: a float would round it, so its
        // digits go as DuckDB's exact literal (a HUGEINT, a DECIMAL).
        (Kind::Number, Value::Text(text))
            if number(text).is_some_and(|number| !held_as_typed(text, &number)) =>
        {
            exact_literal(text).ok_or_else(|| FilterRefused::Digits {
                value: text.clone(),
            })
        }
        _ => Err(wrong()),
    }
}

/// `text`, a value as typed, read as `column`'s type: a number from its
/// digits (`4.5`, `-3`, `1e3`, `.5`), `true` or `false` without regard to
/// case, and any other text as text, which [`literal`] then checks (a time
/// once it reads as ISO, a number that wasn't one refused).
pub fn typed_value(column: &ColumnInfo, text: &str) -> Value {
    match Kind::of(column) {
        Kind::Number => match number(text) {
            Some(number)
                if column.tall_table_column().kind() == ColumnKind::Float
                    || held_as_typed(text, &number) =>
            {
                Value::Number(number)
            }
            _ => Value::Text(text.to_owned()),
        },
        Kind::Boolean if text.eq_ignore_ascii_case("true") => Value::Bool(true),
        Kind::Boolean if text.eq_ignore_ascii_case("false") => Value::Bool(false),
        _ => normal_value(column, Value::Text(text.to_owned())),
    }
}

/// [`typed_value`] for value `at` of an `op` filter: an end's midnight
/// typed out stays so ([`normal_in`]).
pub fn typed_in(column: &ColumnInfo, op: Op, at: usize, text: &str) -> Value {
    match typed_value(column, text) {
        Value::Text(_) => normal_in(column, op, at, Value::Text(text.to_owned())),
        value => value,
    }
}

/// `value` as `column` compares it, where two spellings are one value: a
/// time in its normal form ([`time_normal`]), so two spellings of one time
/// (`2024-03-01T12:30`, `2024-03-01 12:30:00.000`) are one filter, as their
/// SQL is; NaN and an infinity in the word a cell draws. Any other value,
/// and a time that isn't one, as it is.
pub fn normal_value(column: &ColumnInfo, value: Value) -> Value {
    normal(column, value, false)
}

/// [`normal_value`] for value `at` of an `op` filter. Where it's an end
/// ([`is_end`]), a midnight written out keeps its time: the date alone
/// would take in the whole day.
fn normal_in(column: &ColumnInfo, op: Op, at: usize, value: Value) -> Value {
    normal(column, value, is_end(op, at))
}

fn normal(column: &ColumnInfo, value: Value, end: bool) -> Value {
    match (Kind::of(column), value) {
        (Kind::Time, Value::Text(text)) => {
            Value::Text(time_normal(&text, column, end).unwrap_or(text))
        }
        (Kind::Number, Value::Text(text)) if floating(column) => {
            Value::Text(not_finite(&text).map_or(text, str::to_owned))
        }
        (_, value) => value,
    }
}

/// Whether `column` holds a `FLOAT`: a value typed or drawn is the single
/// nearest it, never the double.
fn single(column: &ColumnInfo) -> bool {
    matches!(column.data_type.as_str(), "FLOAT" | "REAL")
}

/// Whether `column` holds floats, so NaN and the infinities.
pub(crate) fn floating(column: &ColumnInfo) -> bool {
    single(column) || column.data_type == "DOUBLE"
}

/// `operand`, a value of `column`, with NaN as NULL, for what leaves NaN
/// out (a summary, `distinct`); any other type's as it is.
pub(crate) fn without_nan(operand: String, column: &ColumnInfo) -> String {
    if floating(column) {
        format!("nullif({operand}, 'nan'::{})", column.data_type)
    } else {
        operand
    }
}

/// `text` as the word a cell draws for a float that isn't finite (`NaN`,
/// `inf`, `-inf`), in any case, or DuckDB's `infinity`; none for any other.
fn not_finite(text: &str) -> Option<&'static str> {
    let text = text.trim();
    [
        ("nan", "NaN"),
        ("inf", "inf"),
        ("infinity", "inf"),
        ("-inf", "-inf"),
        ("-infinity", "-inf"),
    ]
    .into_iter()
    .find(|(word, _)| text.eq_ignore_ascii_case(word))
    .map(|(_, drawn)| drawn)
}

/// What a sort of a column orders its values by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sorted {
    /// The values, as DuckDB orders them.
    #[default]
    Plain,
    /// Floats: NaN last both ways, where DuckDB counts it over every number.
    Floats,
    /// A grouping's intervals, which its table holds as text
    /// (`crate::nested::key_sql`): their lengths.
    Intervals,
}

/// `name`'s order as every sort of Tycho's writes it, the view's and the
/// copied SQL's: NULLs last, and before them NaN (`isnan` of a NULL is
/// NULL), whichever way it runs.
pub(crate) fn order_sql(name: &str, descending: bool, sorted: Sorted) -> String {
    let direction = if descending { "DESC" } else { "ASC" };
    match sorted {
        Sorted::Floats if descending => {
            format!("isnan({name}) NULLS LAST, {name} DESC NULLS LAST")
        }
        Sorted::Intervals => format!("TRY_CAST({name} AS INTERVAL) {direction} NULLS LAST"),
        _ => format!("{name} {direction} NULLS LAST"),
    }
}

/// Whether `value` is NaN, of a column of floats.
pub(crate) fn is_nan(column: &ColumnInfo, value: &Value) -> bool {
    matches!(value, Value::Text(text) if floating(column) && not_finite(text) == Some("NaN"))
}

/// Whether value `at` of an `op` filter is where its rows end, or, for
/// `>`, start after: what a date alone means the whole day of.
fn is_end(op: Op, at: usize) -> bool {
    matches!((op, at), (Op::Le | Op::Gt, 0) | (Op::Between, 1))
}

/// The start of the day after `value`, as `column`'s literal, where it's a
/// date alone and `column` holds times; none for any other.
fn day_after(column: &ColumnInfo, value: &Value) -> Option<String> {
    let Value::Text(text) = value else {
        return None;
    };
    if !column.data_type.starts_with("TIMESTAMP") {
        return None;
    }
    let time = Time::read(text, column).filter(|time| time.clock.is_none())?;
    let next = time.next_day();
    // Past a `TIMESTAMP_NS`'s last moment, which its day then takes in.
    if column.data_type == "TIMESTAMP_NS" && (next.year, next.month, next.day) > (2262, 4, 11) {
        return Some("TIMESTAMP_NS 'infinity'".into());
    }
    Some(time_literal(column, &next.date()))
}

/// Whether `text`, as value `at` of an `op` filter over `column`, takes in
/// its whole day ([`day_after`]): what the editor's bars read.
pub(crate) fn whole_day(column: &ColumnInfo, op: Op, at: usize, text: &str) -> bool {
    is_end(op, at) && day_after(column, &Value::Text(text.to_owned())).is_some()
}

/// `iso` ([`iso_time`]'s) as `column`'s literal. A `TIMESTAMP_NS` is
/// written as one, or its last three digits would be cut; a time outside
/// what one holds, as its first or last, which DuckDB would otherwise fail
/// to convert.
fn time_literal(column: &ColumnInfo, iso: &str) -> String {
    let (sql_type, iso) = match column.data_type.as_str() {
        "DATE" => ("DATE", iso),
        "TIMESTAMP WITH TIME ZONE" => ("TIMESTAMPTZ", iso),
        "TIMESTAMP_NS" => {
            const FIRST: &str = "1677-09-22";
            const LAST: &str = "2262-04-11 23:47:16.854775806";
            let time = Time::read(iso, column);
            // A clock's fields are as wide as each other, so its text's
            // order is its time's, a shorter one's zeros left out.
            let at = time.as_ref().map(|time| {
                let clock = time.clock.as_deref().unwrap_or_default();
                (time.year, time.month, time.day, clock)
            });
            let held = match at {
                Some(at) if at < (1677, 9, 22, "") => FIRST,
                Some(at) if at > (2262, 4, 11, "23:47:16.854775806") => LAST,
                _ => iso,
            };
            ("TIMESTAMP_NS", held)
        }
        _ => ("TIMESTAMP", iso),
    };
    format!("{sql_type} {}", string_literal(iso))
}

/// `text` as a date or time ([`iso_time`]) in one form for one time:
/// the date; then, where the time isn't midnight, `HH:MM`; its seconds
/// where they or their fraction aren't zero; its fraction cut to the
/// microsecond a `TIMESTAMP` literal keeps (a `TIMESTAMP_NS`'s kept
/// whole), its trailing zeros dropped. `2024-03-01T00:00:00.000` is
/// `2024-03-01`, `12:30:00` is `12:30`, as they're most often typed; with
/// `end`, a midnight written out is `2024-03-01 00:00`. None where
/// [`iso_time`] has none.
fn time_normal(text: &str, column: &ColumnInfo, end: bool) -> Option<String> {
    let Some(time) = Time::read(text, column) else {
        return iso_time(text, column);
    };
    let date = time.date();
    let Some(clock) = &time.clock else {
        return Some(date);
    };
    let (clock, fraction) = clock.split_once('.').unwrap_or((clock, ""));
    let most = if column.data_type == "TIMESTAMP_NS" {
        9
    } else {
        6
    };
    let fraction = fraction
        .get(..most)
        .unwrap_or(fraction)
        .trim_end_matches('0');
    let mut fields = clock.split(':');
    let (hour, minute) = (fields.next()?, fields.next()?);
    let second = fields.next().unwrap_or("00");
    Some(match (hour, minute, second, fraction) {
        ("00", "00", "00", "") if !end => date,
        (_, _, "00", "") => format!("{date} {hour}:{minute}"),
        (_, _, _, "") => format!("{date} {hour}:{minute}:{second}"),
        _ => format!("{date} {hour}:{minute}:{second}.{fraction}"),
    })
}

/// Whether `number`, read from `text`, is the number typed: a whole number
/// JSON holds (to u64's), or a float whose shortest digits are the typed
/// ones (`0.1`, `1.50`); not one a float rounds
/// (`12345678901234567890123`, `0.12345678901234567891`).
fn held_as_typed(text: &str, number: &serde_json::Number) -> bool {
    if number.is_i64() || number.is_u64() {
        return true;
    }
    let float = number.as_f64().filter(|float| float.is_finite());
    float.is_some_and(|float| digits(text) == digits(&format!("{float:e}")))
}

/// A number's text as its sign, its significant digits, and the power of
/// ten after its first: `-1.50e3` and `-1500` alike `(true, "15", 3)`,
/// zero `(false, "", 0)`. None for text that isn't a number's.
fn digits(text: &str) -> Option<(bool, String, i64)> {
    let text = text.trim();
    let (negative, text) = match text.as_bytes().first()? {
        b'-' => (true, &text[1..]),
        b'+' => (false, &text[1..]),
        _ => (false, text),
    };
    let (mantissa, exponent) = match text.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, exponent.parse::<i64>().ok()?),
        None => (text, 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if !(whole.bytes().chain(fraction.bytes())).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let all = format!("{whole}{fraction}");
    let leading = all.len() - all.trim_start_matches('0').len();
    let significant = all.trim_matches('0').to_owned();
    if significant.is_empty() {
        return Some((false, String::new(), 0));
    }
    // An exponent at i64's ends is no number's a filter compares.
    let power = exponent
        .checked_add(i64::try_from(whole.len()).ok()?)?
        .checked_sub(i64::try_from(leading).ok()?)?
        .checked_sub(1)?;
    Some((negative, significant, power))
}

/// The most digits DuckDB reads a numeric literal exactly: a DECIMAL's
/// width; past it, a DOUBLE.
const EXACT_DIGITS: usize = 38;

/// `text`'s number as a SQL literal DuckDB reads exactly, its digits
/// written out with no exponent (`1.2345678901234567890e25`, a HUGEINT;
/// `0.123456789012345678`, a DECIMAL). None past [`EXACT_DIGITS`] digits,
/// or for text that isn't a number's.
fn exact_literal(text: &str) -> Option<String> {
    let (negative, significant, power) = digits(text)?;
    // Past this, the digits written out are past EXACT_DIGITS anyway.
    let most = i64::try_from(EXACT_DIGITS).ok()?;
    if !(-most..most).contains(&power) {
        return None;
    }
    let length = i64::try_from(significant.len()).ok()?;
    let written = if power < 0 {
        let zeros = usize::try_from(-power - 1).ok()?;
        (zeros + 1 + significant.len() <= EXACT_DIGITS)
            .then(|| format!("0.{}{significant}", "0".repeat(zeros)))?
    } else if power + 1 >= length {
        let zeros = usize::try_from(power + 1 - length).ok()?;
        (significant.len() + zeros <= EXACT_DIGITS)
            .then(|| format!("{significant}{}", "0".repeat(zeros)))?
    } else {
        let whole = usize::try_from(power + 1).ok()?;
        (significant.len() <= EXACT_DIGITS)
            .then(|| format!("{}.{}", &significant[..whole], &significant[whole..]))?
    };
    Some(if negative {
        format!("-{written}")
    } else {
        written
    })
}

/// `text` as a number, as JSON reads one, or as a finite float Rust reads
/// (`.5`, `+5`); none for anything else (`1,000`, `inf`).
fn number(text: &str) -> Option<serde_json::Number> {
    let text = text.trim();
    if let Ok(number) = serde_json::from_str::<serde_json::Number>(text) {
        return Some(number);
    }
    // `nan` and `inf` parse, and `from_f64` takes neither.
    serde_json::Number::from_f64(text.parse().ok()?)
}

/// The direction a sort of `column` takes when none is written: the
/// table's own first, a text column A to Z and every other kind the
/// largest, latest, or true first (the tall table's `SortDirection::first`).
pub fn first_direction(column: &ColumnInfo) -> Direction {
    match column.tall_table_column().kind() {
        ColumnKind::Text => Direction::Asc,
        _ => Direction::Desc,
    }
}

/// `text`, a value of `column` (a date's or a timestamp's), in the form its
/// literal takes, or none: an ISO date (`2024-03-01`), and for a timestamp
/// also a date and a time (`2024-03-01T12:30`, seconds and their fraction
/// optional, a space for the `T`). **Every text a cell shows is one,** since
/// Keep and a group's "Show rows" name it: a year before 1
/// (`0044-03-15 (BC)`) or past 9999 (`12026-01-01`), a zoned time's ` UTC`
/// (ISO's `Z` and `+00` too), and an infinite one, DuckDB's word for it, `infinity`
/// or `-infinity`, in any case.
pub(crate) fn iso_time(text: &str, column: &ColumnInfo) -> Option<String> {
    let trimmed = text.trim();
    if ["infinity", "-infinity"]
        .iter()
        .any(|word| trimmed.eq_ignore_ascii_case(word))
    {
        return Some(trimmed.to_ascii_lowercase());
    }
    let time = Time::read(trimmed, column)?;
    Some(match &time.clock {
        Some(clock) => format!("{} {clock}", time.date()),
        None => time.date(),
    })
}

/// A finite date, and its time where it's written with one.
#[derive(Debug, Clone, PartialEq)]
struct Time {
    /// With a year 0, which is 1 BC.
    year: i64,
    month: u32,
    day: u32,
    /// `12:30`, `12:30:05.25`, as written.
    clock: Option<String>,
}

impl Time {
    fn read(text: &str, column: &ColumnInfo) -> Option<Self> {
        let text = text.trim();
        let timestamp = column.data_type.starts_with("TIMESTAMP");
        let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        let (year, rest) = text.split_once('-')?;
        // Four digits, or more with none of them only filling it.
        if !digits(year) || year.len() < 4 || (year.len() > 4 && year.starts_with('0')) {
            return None;
        }
        let (month, rest) = rest.split_once('-')?;
        let (day, rest) = rest.split_at_checked(2)?;
        if month.len() != 2 || !digits(month) || !digits(day) {
            return None;
        }
        let (bc, rest) = match rest.strip_prefix(" (BC)") {
            Some(rest) => (true, rest),
            None => (false, rest),
        };
        let year: i64 = year.parse().ok()?;
        // The years DuckDB holds whole: a literal past them fails its query.
        let (last, first) = if timestamp {
            (294_246, 290_308)
        } else {
            (5_881_579, 5_877_641)
        };
        if year > if bc { first } else { last } || (bc && year == 0) {
            return None;
        }
        let mut time = Self {
            year: if bc { 1 - year } else { year },
            month: month.parse().ok()?,
            day: day.parse().ok()?,
            clock: None,
        };
        if !(1..=12).contains(&time.month) || !(1..=time.days()).contains(&time.day) {
            return None;
        }
        if rest.is_empty() {
            return Some(time);
        }
        let clock = rest.strip_prefix(['T', ' ']).filter(|_| timestamp)?;
        let clock = if column.data_type == "TIMESTAMP WITH TIME ZONE" {
            clock
                .strip_suffix(" UTC")
                .or_else(|| clock.strip_suffix('Z'))
                .or_else(|| clock.strip_suffix("+00:00"))
                .or_else(|| clock.strip_suffix("+00"))
                .unwrap_or(clock)
        } else {
            clock
        };
        let (whole, fraction) = match clock.split_once('.') {
            Some((whole, fraction)) => (whole, Some(fraction)),
            None => (clock, None),
        };
        let fields: Vec<&str> = whole.split(':').collect();
        let limits = [23, 59, 59];
        if !(2..=3).contains(&fields.len())
            || fields.iter().zip(limits).any(|(field, most)| {
                field.len() != 2
                    || !digits(field)
                    || field.parse::<u32>().map_or(true, |value| value > most)
            })
        {
            return None;
        }
        if let Some(fraction) = fraction
            && (fields.len() < 3 || fraction.len() > 9 || !digits(fraction))
        {
            return None;
        }
        time.clock = Some(clock.to_owned());
        Some(time)
    }

    /// The days of its month.
    fn days(&self) -> u32 {
        let year = self.year;
        match self.month {
            2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }

    /// Its date as DuckDB writes it: `2024-03-01`, `0044-03-15 (BC)`.
    fn date(&self) -> String {
        let Self {
            year, month, day, ..
        } = self;
        if *year > 0 {
            format!("{year:04}-{month:02}-{day:02}")
        } else {
            format!("{:04}-{month:02}-{day:02} (BC)", 1 - year)
        }
    }

    /// The start of the day after it.
    fn next_day(&self) -> Self {
        let (year, month, day) = if self.day < self.days() {
            (self.year, self.month, self.day + 1)
        } else if self.month < 12 {
            (self.year, self.month + 1, 1)
        } else {
            (self.year + 1, 1, 1)
        };
        Self {
            year,
            month,
            day,
            clock: None,
        }
    }
}

/// The filters as one `WHERE` condition, combined with `AND` in their
/// fixed order ([`Filters::fixed`]: the same filters are the same text,
/// whatever order they came in), each over its column in `columns` (by
/// name, the first of that name); or the first that can't apply, as its
/// column and why. None with no filters.
pub fn where_sql(
    filters: &Filters,
    columns: &[ColumnInfo],
) -> Result<Option<String>, (String, String)> {
    where_sql_as(filters, columns, None)
}

/// [`where_sql`] over a table whose columns' SQL names aren't the names
/// its filters go by (`names`, by `columns`' index: a pivot's `c0`, `c1`,
/// … under its labels, `crate::view::Controller::condition`): each filter
/// is found by its column's name in `columns` and written over the SQL
/// name, so a label is never an identifier.
pub fn where_sql_as(
    filters: &Filters,
    columns: &[ColumnInfo],
    names: Option<&[String]>,
) -> Result<Option<String>, (String, String)> {
    let mut parts = Vec::with_capacity(filters.len());
    for filter in filters.fixed() {
        let refused = |why: String| (filter.column.clone(), why);
        let at = columns
            .iter()
            .position(|column| column.name == filter.column)
            .ok_or_else(|| refused(format!("there's no column {}", filter.column)))?;
        let named;
        let column = match names.and_then(|names| names.get(at)) {
            Some(name) => {
                named = ColumnInfo::new(name.clone(), columns[at].data_type.clone());
                &named
            }
            None => &columns[at],
        };
        let sql = filter.sql(column).map_err(|why| refused(why.to_string()))?;
        parts.push(format!("({sql})"));
    }
    Ok((!parts.is_empty()).then(|| parts.join(" AND ")))
}

/// Which way a sort runs, as the view state writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Asc,
    Desc,
}

impl Direction {
    /// As a command writes it.
    pub fn as_str(self) -> &'static str {
        match self {
            Direction::Asc => "asc",
            Direction::Desc => "desc",
        }
    }

    pub fn table(self) -> seiza_tall_table::SortDirection {
        match self {
            Direction::Asc => seiza_tall_table::SortDirection::Ascending,
            Direction::Desc => seiza_tall_table::SortDirection::Descending,
        }
    }

    pub fn of(direction: seiza_tall_table::SortDirection) -> Self {
        match direction {
            seiza_tall_table::SortDirection::Ascending => Direction::Asc,
            seiza_tall_table::SortDirection::Descending => Direction::Desc,
        }
    }
}

/// The view's sort: one column and its direction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SortView {
    pub column: String,
    pub direction: Direction,
}

#[cfg(test)]
mod check;
#[cfg(test)]
mod tests {
    /// An infinite date or time is filtered by DuckDB's word for it, as a
    /// cell shows it and "Show rows" names it.
    #[test]
    fn an_infinite_time_is_a_value() {
        use super::typed_value;

        for (data_type, sql) in [
            ("DATE", "DATE"),
            ("TIMESTAMP", "TIMESTAMP"),
            ("TIMESTAMP WITH TIME ZONE", "TIMESTAMPTZ"),
        ] {
            let column = ColumnInfo::new("until", data_type);
            for (typed, word) in [
                ("infinity", "infinity"),
                ("-Infinity", "-infinity"),
                (" INFINITY ", "infinity"),
            ] {
                let value = typed_value(&column, typed);
                assert_eq!(value, Value::Text(word.into()));
                assert_eq!(literal(&column, &value).unwrap(), format!("{sql} '{word}'"));
            }
            assert!(literal(&column, &Value::Text("inf".into())).is_err());
        }
    }

    #[test]
    fn a_nested_column_is_a_kind_of_its_own_and_takes_what_text_does() {
        use super::*;

        for data_type in crate::nested::TYPES {
            let nested = ColumnInfo::new("tags", *data_type);
            assert_eq!(Kind::of(&nested), Kind::Nested, "{data_type}");
            // Every operator writes the SQL a UUID's text does.
            let uuid = ColumnInfo::new("tags", "UUID");
            assert_eq!(Kind::of(&uuid), Kind::Text);
            assert!(Kind::Nested.ops().eq(Kind::Text.ops()));
            for op in Kind::Nested.ops() {
                let value = |text: &str| Value::Text(text.into());
                let filter = Filter {
                    column: "tags".into(),
                    period: None,
                    op,
                    value: match op.arity() {
                        Arity::None => Values::None,
                        Arity::One => Values::One(value("[a, 'b']")),
                        _ => Values::Many(vec![value("[]"), Value::Null]),
                    },
                };
                let sql = filter.sql(&nested).unwrap();
                assert_eq!(sql, filter.sql(&uuid).unwrap());
                assert!(
                    op.arity() == Arity::None || sql.contains("CAST(\"tags\" AS VARCHAR)"),
                    "{sql}"
                );
            }
            // As typed, whatever it reads as.
            for text in ["12", "true", "2024-01-01"] {
                assert_eq!(typed_value(&nested, text), Value::Text(text.into()));
            }
        }
    }

    use seiza_duckdb::sql::ColumnInfo;

    use super::{
        Direction, Filter, FilterRefused, Filters, Kind, Op, Value, Values, literal, where_sql,
    };

    fn number(value: serde_json::Value) -> Value {
        serde_json::from_value(value).unwrap()
    }

    fn filter(column: &str, op: Op, value: Values) -> Filter {
        Filter {
            period: None,
            column: column.into(),
            op,
            value,
        }
    }

    fn one(value: Value) -> Values {
        Values::One(value)
    }

    impl Filter {
        fn on(mut self, column: &str) -> Self {
            self.column = column.into();
            self
        }
    }

    fn text(value: &str) -> Value {
        Value::Text(value.into())
    }

    fn columns() -> Vec<ColumnInfo> {
        vec![
            ColumnInfo::new("satcat_no", "INTEGER"),
            ColumnInfo::new("name", "VARCHAR"),
            ColumnInfo::new("inclination_deg", "DOUBLE"),
            ColumnInfo::new("launch_date", "DATE"),
            ColumnInfo::new("launch_time", "TIMESTAMP"),
            ColumnInfo::new("crewed", "BOOLEAN"),
            ColumnInfo::new("mass", "DECIMAL(18,3)"),
            ColumnInfo::new("id", "UUID"),
            ColumnInfo::new("odd \"name\"", "BIGINT"),
        ]
    }

    fn sql(filter: &Filter) -> Result<String, FilterRefused> {
        let columns = columns();
        let column = columns.iter().find(|c| c.name == filter.column).unwrap();
        filter.sql(column)
    }

    #[test]
    fn json_reads_and_writes_the_grammars_form() {
        let json = r#"{"column":"inclination_deg","op":">=","value":90}"#;
        let read: Filter = serde_json::from_str(json).unwrap();
        assert_eq!(
            read,
            filter(
                "inclination_deg",
                Op::Ge,
                one(number(serde_json::json!(90)))
            )
        );
        assert_eq!(serde_json::to_string(&read).unwrap(), json);
        let null: Filter = serde_json::from_str(r#"{"column":"name","op":"is null"}"#).unwrap();
        assert_eq!(null.value, Values::None);
        assert_eq!(
            serde_json::to_string(&null).unwrap(),
            r#"{"column":"name","op":"is null"}"#
        );
        let between: Filter = serde_json::from_str(
            r#"{"column":"launch_date","op":"between","value":["1990-01-01","1999-12-31"]}"#,
        )
        .unwrap();
        assert_eq!(
            between.value,
            Values::Many(vec![text("1990-01-01"), text("1999-12-31")])
        );
        assert!(serde_json::from_str::<Filter>(r#"{"column":"a","op":"like","value":1}"#).is_err());
        assert!(
            serde_json::from_str::<Filter>(r#"{"column":"a","op":"=","value":1,"x":2}"#).is_err()
        );
        assert_eq!(
            serde_json::to_string(&super::SortView {
                column: "launch_date".into(),
                direction: Direction::Desc
            })
            .unwrap(),
            r#"{"column":"launch_date","direction":"desc"}"#
        );
    }

    #[test]
    fn every_operator_for_each_type() {
        let n = |v: serde_json::Value| one(number(v));
        let cases: Vec<(Filter, &str)> = vec![
            // Numbers: an integer column, a float one, a decimal.
            (
                filter("satcat_no", Op::Eq, n(serde_json::json!(25544))),
                r#""satcat_no" = 25544"#,
            ),
            (
                filter("satcat_no", Op::Ne, n(serde_json::json!(-3))),
                r#""satcat_no" IS DISTINCT FROM -3"#,
            ),
            (
                filter("satcat_no", Op::Gt, n(serde_json::json!(1.5))),
                r#""satcat_no" > 1.5::DOUBLE"#,
            ),
            (
                filter("inclination_deg", Op::Ge, n(serde_json::json!(90))),
                r#""inclination_deg" >= 90 AND NOT isnan("inclination_deg")"#,
            ),
            (
                filter("inclination_deg", Op::Lt, n(serde_json::json!(1e300))),
                r#""inclination_deg" < 1e300::DOUBLE"#,
            ),
            (
                filter("inclination_deg", Op::Le, n(serde_json::json!(0.1))),
                r#""inclination_deg" <= 0.1::DOUBLE"#,
            ),
            (
                filter(
                    "mass",
                    Op::Between,
                    Values::Many(vec![
                        number(serde_json::json!(1)),
                        number(serde_json::json!(2.5)),
                    ]),
                ),
                r#""mass" BETWEEN 1 AND 2.5::DOUBLE"#,
            ),
            (
                filter(
                    "satcat_no",
                    Op::In,
                    Values::Many(vec![
                        number(serde_json::json!(1)),
                        number(serde_json::json!(2)),
                    ]),
                ),
                r#""satcat_no" IN (1, 2)"#,
            ),
            (
                filter("satcat_no", Op::IsNull, Values::None),
                r#""satcat_no" IS NULL"#,
            ),
            (
                filter("satcat_no", Op::NotNull, Values::None),
                r#""satcat_no" IS NOT NULL"#,
            ),
            // Text.
            (
                filter("name", Op::Eq, one(text("ISS (ZARYA)"))),
                r#""name" = 'ISS (ZARYA)'"#,
            ),
            (
                filter("name", Op::Ne, one(text("x"))),
                r#""name" IS DISTINCT FROM 'x'"#,
            ),
            (
                filter("name", Op::Contains, one(text("StarLink"))),
                r#"contains(lower("name"), lower('StarLink'))"#,
            ),
            (
                filter("name", Op::Starts, one(text("Cosmos"))),
                r#"starts_with(lower("name"), lower('Cosmos'))"#,
            ),
            (
                filter("name", Op::In, Values::Many(vec![text("a"), text("b")])),
                r#""name" IN ('a', 'b')"#,
            ),
            (filter("name", Op::In, one(text("a"))), r#""name" IN ('a')"#),
            (
                filter("name", Op::IsNull, Values::None),
                r#""name" IS NULL"#,
            ),
            // A text kind DuckDB stores otherwise is compared as its text.
            (
                filter("id", Op::Contains, one(text("ab"))),
                r#"contains(lower(CAST("id" AS VARCHAR)), lower('ab'))"#,
            ),
            (filter("id", Op::IsNull, Values::None), r#""id" IS NULL"#),
            // Times.
            (
                filter("launch_date", Op::Gt, one(text("1999-12-31"))),
                r#""launch_date" > DATE '1999-12-31'"#,
            ),
            (
                filter(
                    "launch_date",
                    Op::Between,
                    Values::Many(vec![text("1990-01-01"), text("1999-12-31")]),
                ),
                r#""launch_date" BETWEEN DATE '1990-01-01' AND DATE '1999-12-31'"#,
            ),
            (
                filter(
                    "launch_date",
                    Op::In,
                    Values::Many(vec![text("1957-10-04")]),
                ),
                r#""launch_date" IN (DATE '1957-10-04')"#,
            ),
            (
                filter("launch_time", Op::Ge, one(text("1969-07-16T13:32"))),
                r#""launch_time" >= TIMESTAMP '1969-07-16 13:32'"#,
            ),
            (
                filter("launch_time", Op::Lt, one(text("1969-07-16 13:32:00.5"))),
                r#""launch_time" < TIMESTAMP '1969-07-16 13:32:00.5'"#,
            ),
            (
                filter("launch_time", Op::Eq, one(text("1969-07-16"))),
                r#""launch_time" = TIMESTAMP '1969-07-16'"#,
            ),
            // An end that is a date alone takes in its whole day; one with
            // its time doesn't, midnight's too.
            (
                filter("launch_time", Op::Le, one(text("1969-12-31"))),
                r#""launch_time" < TIMESTAMP '1970-01-01'"#,
            ),
            (
                filter("launch_time", Op::Gt, one(text("2024-02-28"))),
                r#""launch_time" >= TIMESTAMP '2024-02-29'"#,
            ),
            (
                filter("launch_time", Op::Le, one(text("1969-12-31 00:00"))),
                r#""launch_time" <= TIMESTAMP '1969-12-31 00:00'"#,
            ),
            (
                filter("launch_time", Op::Lt, one(text("1969-12-31"))),
                r#""launch_time" < TIMESTAMP '1969-12-31'"#,
            ),
            (
                filter(
                    "launch_time",
                    Op::Between,
                    Values::Many(vec![text("2025-03-01"), text("2025-03-31")]),
                ),
                r#""launch_time" >= TIMESTAMP '2025-03-01' AND "launch_time" < TIMESTAMP '2025-04-01'"#,
            ),
            // Booleans.
            (
                filter("crewed", Op::Eq, one(Value::Bool(true))),
                r#""crewed" = true"#,
            ),
            (
                filter("crewed", Op::Ne, one(Value::Bool(false))),
                r#""crewed" IS DISTINCT FROM false"#,
            ),
            (
                filter("crewed", Op::NotNull, Values::None),
                r#""crewed" IS NOT NULL"#,
            ),
            // A column name with quotes.
            (
                filter("odd \"name\"", Op::Eq, n(serde_json::json!(1))),
                r#""odd ""name""" = 1"#,
            ),
        ];
        for (filter, expected) in cases {
            assert_eq!(sql(&filter).as_deref(), Ok(expected), "{filter:?}");
        }
    }

    #[test]
    fn a_list_keeps_or_leaves_nulls_as_its_words_say() {
        let list = |op, json: &str| {
            let filter: Filter = serde_json::from_str(&format!(
                r#"{{"column":"name","op":"{op}","value":{json}}}"#
            ))
            .unwrap();
            assert_eq!(filter.op, op);
            // As it's written, it's read.
            let written = serde_json::to_string(&filter).unwrap();
            assert_eq!(serde_json::from_str::<Filter>(&written).unwrap(), filter);
            filter
        };
        let cases = [
            (Op::In, r#"["a","b"]"#, r#""name" IN ('a', 'b')"#, " a, b"),
            // `IN` never matches a NULL: said beside it.
            (
                Op::In,
                r#"[null,"a"]"#,
                r#""name" IS NULL OR "name" IN ('a')"#,
                " a, or null",
            ),
            (Op::In, "[null]", r#""name" IS NULL"#, " null"),
            // `not in` keeps the NULLs, as `!=` does.
            (
                Op::NotIn,
                r#"["a","b"]"#,
                r#""name" IS NULL OR "name" NOT IN ('a', 'b')"#,
                " a, b",
            ),
            (
                Op::NotIn,
                r#""a""#,
                r#""name" IS NULL OR "name" NOT IN ('a')"#,
                " a",
            ),
            // A NULL in a `NOT IN` list would leave no row: written out.
            (
                Op::NotIn,
                r#"["a",null]"#,
                r#""name" IS NOT NULL AND "name" NOT IN ('a')"#,
                " a, and not null",
            ),
            (Op::NotIn, "[null]", r#""name" IS NOT NULL"#, " null"),
            // The quoted "null" is text.
            (
                Op::NotIn,
                r#"["null"]"#,
                r#""name" IS NULL OR "name" NOT IN ('null')"#,
                " \"null\"",
            ),
            // Past three values, their count.
            (
                Op::NotIn,
                r#"["a","b","c","d",null]"#,
                r#""name" IS NOT NULL AND "name" NOT IN ('a', 'b', 'c', 'd')"#,
                " 4 values, and not null",
            ),
            (
                Op::In,
                r#"["a","b","c","d"]"#,
                r#""name" IN ('a', 'b', 'c', 'd')"#,
                " 4 values",
            ),
        ];
        for (op, json, expected, words) in cases {
            let filter = list(op, json);
            assert_eq!(sql(&filter).as_deref(), Ok(expected), "{op} {json}");
            assert_eq!(
                super::list_words(op, &filter.values(), crate::command::value_written),
                words,
                "{op} {json}"
            );
        }
        // A text kind DuckDB stores otherwise: its NULL is the column's.
        assert_eq!(
            sql(&list(Op::NotIn, r#"["ab"]"#).on("id")).as_deref(),
            Ok(r#""id" IS NULL OR CAST("id" AS VARCHAR) NOT IN ('ab')"#)
        );
        // No boolean takes either; an empty list, and a null outside one.
        assert!(!Op::NotIn.takes(Kind::Boolean) && !Op::In.takes(Kind::Boolean));
        assert!(Op::NotIn.takes(Kind::Number) && Op::NotIn.takes(Kind::Time));
        assert_eq!(
            sql(&filter("name", Op::NotIn, Values::Many(Vec::new()))),
            Err(FilterRefused::Values { op: Op::NotIn })
        );
        assert_eq!(
            sql(&filter("name", Op::Eq, one(Value::Null))),
            Err(FilterRefused::Value {
                value: "null".into(),
                kind: Kind::Text
            })
        );
        assert_eq!(Op::read("NOT IN"), Some(Op::NotIn));
        assert_eq!(Op::read("is not in"), Some(Op::NotIn));
        assert_eq!(Op::NotIn.words(Kind::Text), "is none of");
        // A value's JSON `null` alone is no value, as it was.
        let none: Filter =
            serde_json::from_str(r#"{"column":"name","op":"is null","value":null}"#).unwrap();
        assert_eq!(none.value, Values::None);
    }

    #[test]
    fn filters_never_hold_one_twice() {
        let polar = || {
            filter(
                "inclination_deg",
                Op::Ge,
                one(number(serde_json::json!(90))),
            )
        };
        let named = || filter("name", Op::Contains, one(text("starlink")));
        // Pushed, listed, and read from JSON alike; the first place kept.
        let mut pushed = Filters::new();
        assert!(pushed.push(polar()));
        assert!(pushed.push(named()));
        assert!(!pushed.push(polar()));
        assert_eq!(pushed.drawn(), [polar(), named()]);
        let listed = Filters::from(vec![named(), polar(), named()]);
        assert_eq!(listed.drawn(), [named(), polar()]);
        let json = serde_json::to_string(&vec![polar(), named(), polar()]).unwrap();
        let read: Filters = serde_json::from_str(&json).unwrap();
        assert_eq!(read.drawn(), [polar(), named()]);
        let mut extended = Filters::new();
        extended.extend([named(), named()]);
        assert_eq!(extended.len(), 1);
        // Written as a list, in the order drawn.
        assert_eq!(
            serde_json::to_string(&listed).unwrap(),
            serde_json::to_string(&vec![named(), polar()]).unwrap()
        );
        // A filter that differs in any field is another: the period, the
        // operator, the value, and `1` beside `1.0`.
        let mut others = Filters::new();
        for value in [serde_json::json!(1), serde_json::json!(1.0)] {
            assert!(others.push(filter("satcat_no", Op::Eq, one(number(value)))));
        }
        let year = Filter {
            period: Some(crate::group::Period::Year),
            ..filter("launch_date", Op::Eq, one(text("1999-01-01")))
        };
        assert!(others.push(year.clone()));
        assert!(others.push(Filter {
            period: None,
            ..year
        }));
        assert_eq!(others.len(), 4);
    }

    #[test]
    fn filters_are_equal_in_any_order_and_named_in_one() {
        use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};

        let a = filter("name", Op::Contains, one(text("starlink")));
        let b = filter("crewed", Op::Eq, one(Value::Bool(true)));
        let c = filter("name", Op::IsNull, Values::None);
        let one_way = Filters::from(vec![a.clone(), b.clone(), c.clone()]);
        let another = Filters::from(vec![c.clone(), a.clone(), b.clone()]);
        assert_eq!(one_way, another);
        // Each keeps the order it draws, which a copy kept to draw from
        // is compared by.
        assert!(!one_way.drawn_alike(&another) && one_way.drawn_alike(&one_way.clone()));
        assert_eq!(one_way.drawn(), [a.clone(), b.clone(), c.clone()]);
        assert_eq!(another.drawn(), [c.clone(), a.clone(), b.clone()]);
        // One fixed order, one hash, and one SQL text for both: what the
        // engine's shared copies and the profile key on.
        assert_eq!(one_way.fixed(), [&b, &a, &c]);
        assert_eq!(another.fixed(), one_way.fixed());
        let hash =
            |filters: &Filters| BuildHasherDefault::<DefaultHasher>::default().hash_one(filters);
        assert_eq!(hash(&one_way), hash(&another));
        let sql = where_sql(&one_way, &columns()).unwrap().unwrap();
        assert_eq!(
            sql,
            r#"("crewed" = true) AND (contains(lower("name"), lower('starlink'))) AND ("name" IS NULL)"#
        );
        assert_eq!(where_sql(&another, &columns()).unwrap().unwrap(), sql);
        // Fewer, more, or other filters aren't equal.
        let fewer = Filters::from(vec![a.clone(), b.clone()]);
        assert_ne!(one_way, fewer);
        assert_ne!(fewer, one_way);
        assert_ne!(fewer, Filters::from(vec![a.clone(), c.clone()]));
        assert_ne!(hash(&fewer), hash(&one_way));
        assert_eq!(Filters::new(), Filters::default());
    }

    /// A list (`in`, `not in`) is a set: the same values in another order,
    /// or one written twice, are one filter, one hash, and one SQL text,
    /// its written order kept for its words and JSON. `between`'s two
    /// values keep theirs.
    #[test]
    fn a_list_is_a_set_and_between_is_not() {
        use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};

        let hash =
            |filter: &Filter| BuildHasherDefault::<DefaultHasher>::default().hash_one(filter);
        let list = |op: Op, values: &[Value]| filter("name", op, Values::Many(values.to_vec()));
        let (x, y, z) = (text("x"), text("y"), text("z"));
        for op in [Op::In, Op::NotIn] {
            let one_way = list(op, &[x.clone(), Value::Null, y.clone()]);
            let another = list(op, &[y.clone(), x.clone(), Value::Null]);
            let twice = list(
                op,
                &[y.clone(), Value::Null, x.clone(), y.clone(), Value::Null],
            );
            for same in [&another, &twice] {
                assert_eq!(&one_way, same, "{op}");
                assert!(one_way.fixed_cmp(same).is_eq(), "{op}");
                assert_eq!(hash(&one_way), hash(same), "{op}");
                assert_eq!(sql(&one_way), sql(same), "{op}");
            }
            // Its SQL names the values in the fixed order, each once.
            let written = sql(&twice).unwrap();
            assert!(written.ends_with("('x', 'y')"), "{written}");
            // Fewer, more, or other values, or the other operator, aren't it.
            assert_ne!(one_way, list(op, &[x.clone(), y.clone()]));
            assert_ne!(
                one_way,
                list(op, &[x.clone(), Value::Null, y.clone(), z.clone()])
            );
            assert_ne!(one_way, list(op, &[x.clone(), Value::Null, z.clone()]));
            // A list of one is its one value.
            assert_eq!(
                list(op, &[x.clone(), x.clone()]),
                filter("name", op, one(x.clone()))
            );
            assert_eq!(
                hash(&list(op, std::slice::from_ref(&x))),
                hash(&filter("name", op, one(x.clone())))
            );
        }
        assert_ne!(
            list(Op::In, std::slice::from_ref(&x)),
            list(Op::NotIn, std::slice::from_ref(&x))
        );
        // A view's filters hold it once, at its first place, its repeats
        // dropped, however it came: pushed, listed, or read from JSON.
        let in_order = || list(Op::In, &[y.clone(), x.clone(), y.clone(), x.clone()]);
        let mut pushed = Filters::new();
        assert!(pushed.push(in_order()));
        assert!(!pushed.push(list(Op::In, &[x.clone(), y.clone()])));
        assert_eq!(pushed.drawn()[0].values(), [&y, &x]);
        let json = serde_json::to_string(&vec![in_order()]).unwrap();
        let read: Filters = serde_json::from_str(&json).unwrap();
        assert_eq!(read.drawn()[0].values(), [&y, &x]);
        assert_eq!(
            serde_json::to_string(&read).unwrap(),
            r#"[{"column":"name","op":"in","value":["y","x"]}]"#
        );
        assert_eq!(
            super::list_words(Op::In, &read.drawn()[0].values(), |value| value.to_string()),
            " y, x"
        );
        // Two filters on the same set, one each way, are one set of filters.
        assert_eq!(
            Filters::from(vec![list(Op::In, &[x.clone(), y.clone()])]),
            Filters::from(vec![list(Op::In, &[y.clone(), x.clone()])])
        );
        // `between` is ordered: its first value is the low end.
        let n = |value: i64| number(serde_json::json!(value));
        let low_first = filter(
            "inclination_deg",
            Op::Between,
            Values::Many(vec![n(1), n(5)]),
        );
        let high_first = filter(
            "inclination_deg",
            Op::Between,
            Values::Many(vec![n(5), n(1)]),
        );
        assert_ne!(low_first, high_first);
        assert_ne!(sql(&low_first), sql(&high_first));
        let mut kept = high_first.clone();
        kept.drop_repeats();
        assert_eq!(kept.values(), [&n(5), &n(1)]);
        let mut same_twice = filter(
            "inclination_deg",
            Op::Between,
            Values::Many(vec![n(2), n(2)]),
        );
        same_twice.drop_repeats();
        assert_eq!(same_twice.values().len(), 2);
        // A list keeps each value's first place, and 20,000 values (5 s
        // pair by pair) take no time.
        let text = |value: &str| Value::Text(value.into());
        let mut listed = list(
            Op::In,
            &[text("b"), n(1), text("a"), text("b"), n(1), text("c")],
        );
        listed.drop_repeats();
        assert_eq!(listed.values(), [&text("b"), &n(1), &text("a"), &text("c")]);
        let many: Vec<Value> = (0..20_000).map(|value| n(value % 10_000)).collect();
        let mut long = list(Op::In, &many);
        let started = std::time::Instant::now();
        long.drop_repeats();
        assert_eq!(long.values().len(), 10_000);
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
    }

    #[test]
    fn the_fixed_order_is_total() {
        use std::cmp::Ordering;

        // By column, then period, operator, and value; two that compare
        // equal are the same filter.
        let n = |value: serde_json::Value| one(number(value));
        let ordered = [
            filter("a", Op::Eq, n(serde_json::json!(-1))),
            filter("a", Op::Eq, n(serde_json::json!(1))),
            filter("a", Op::Eq, n(serde_json::json!(1.0))),
            filter("a", Op::Eq, n(serde_json::json!(1.5))),
            filter("a", Op::Eq, n(serde_json::json!(9_007_199_254_740_992_u64))),
            filter("a", Op::Eq, n(serde_json::json!(9_007_199_254_740_993_u64))),
            filter("a", Op::Eq, one(text("1"))),
            filter("a", Op::Ne, one(Value::Bool(false))),
            filter("a", Op::Ne, one(Value::Bool(true))),
            filter("a", Op::In, Values::Many(vec![Value::Null, text("x")])),
            filter("a", Op::In, Values::Many(vec![text("x")])),
            filter("a", Op::In, Values::Many(vec![text("x"), text("y")])),
            filter("a", Op::IsNull, Values::None),
            Filter {
                period: Some(crate::group::Period::Year),
                ..filter("a", Op::Eq, one(text("1999-01-01")))
            },
            Filter {
                period: Some(crate::group::Period::Hour),
                ..filter("a", Op::Eq, n(serde_json::json!(3)))
            },
            filter("b", Op::Eq, n(serde_json::json!(0))),
        ];
        for (at, a) in ordered.iter().enumerate() {
            for (other, b) in ordered.iter().enumerate() {
                assert_eq!(a.fixed_cmp(b), at.cmp(&other), "{a:?} and {b:?}");
                assert_eq!(a.fixed_cmp(b) == Ordering::Equal, a == b);
            }
        }
        // Listed any way, they're named in that order.
        let mut reversed: Vec<Filter> = ordered.to_vec();
        reversed.reverse();
        let fixed: Vec<Filter> = Filters::from(reversed)
            .fixed()
            .into_iter()
            .cloned()
            .collect();
        assert_eq!(fixed, ordered);
        // A zero is a zero, signed or not, as JSON's numbers compare.
        let zero = |value: f64| filter("a", Op::Eq, n(serde_json::json!(value)));
        assert_eq!(
            zero(0.0) == zero(-0.0),
            zero(0.0).fixed_cmp(&zero(-0.0)).is_eq()
        );
    }

    #[test]
    fn values_are_quoted_never_joined() {
        // Quotes, backslashes, LIKE's wildcards, and a NUL.
        let cases = [
            ("it's", r#"contains(lower("name"), lower('it''s'))"#),
            (
                "'; DROP TABLE x; --",
                r#"contains(lower("name"), lower('''; DROP TABLE x; --'))"#,
            ),
            (
                r"back\slash",
                r#"contains(lower("name"), lower('back\slash'))"#,
            ),
            (
                "100%_done",
                r#"contains(lower("name"), lower('100%_done'))"#,
            ),
        ];
        for (value, expected) in cases {
            let filter = filter("name", Op::Contains, one(text(value)));
            assert_eq!(sql(&filter).as_deref(), Ok(expected), "{value:?}");
        }
        assert_eq!(
            sql(&filter("name", Op::Eq, one(text("a\0b")))),
            Err(FilterRefused::Nul)
        );
        // A date that's SQL is no date.
        assert!(matches!(
            sql(&filter(
                "launch_date",
                Op::Eq,
                one(text("2020-01-01' OR '1'='1"))
            )),
            Err(FilterRefused::Value { .. })
        ));
        assert!(matches!(
            sql(&filter(
                "launch_time",
                Op::Eq,
                one(text("2020-01-01T10:00:00'--"))
            )),
            Err(FilterRefused::Value { .. })
        ));
    }

    #[test]
    fn a_value_is_read_as_its_columns_type() {
        let refused = |f: Filter| sql(&f).unwrap_err();
        let wrong = |value: &str, kind| FilterRefused::Value {
            value: value.into(),
            kind,
        };
        assert_eq!(
            refused(filter("satcat_no", Op::Eq, one(text("25544")))),
            wrong("25544", Kind::Number)
        );
        assert_eq!(
            refused(filter("name", Op::Eq, one(number(serde_json::json!(5))))),
            wrong("5", Kind::Text)
        );
        assert_eq!(
            refused(filter("crewed", Op::Eq, one(text("yes")))),
            wrong("yes", Kind::Boolean)
        );
        for bad in [
            "2020-13-01",
            "2020-1-01",
            "20-01-01",
            "2020-01-01T10:00",
            "yesterday",
            "2024-02-31",
            "2023-02-29",
            "2024-04-31",
        ] {
            assert_eq!(
                refused(filter("launch_date", Op::Eq, one(text(bad)))),
                wrong(bad, Kind::Time),
                "{bad}"
            );
        }
        for bad in [
            "2020-01-01T25:00",
            "2020-01-01T10",
            "2020-01-01T10:00:00.",
            "2020-01-01T10:60",
            "2020-01-01T12:30.5",
        ] {
            assert!(
                matches!(
                    refused(filter("launch_time", Op::Eq, one(text(bad)))),
                    FilterRefused::Value { .. }
                ),
                "{bad}"
            );
        }
        // An operator its type doesn't take, and the wrong count of values.
        assert_eq!(
            refused(filter("crewed", Op::Gt, one(Value::Bool(true)))),
            FilterRefused::Op {
                op: Op::Gt,
                kind: Kind::Boolean
            }
        );
        assert_eq!(
            refused(filter("satcat_no", Op::Contains, one(text("1")))),
            FilterRefused::Op {
                op: Op::Contains,
                kind: Kind::Number
            }
        );
        assert_eq!(
            refused(filter("name", Op::Gt, one(text("a")))),
            FilterRefused::Op {
                op: Op::Gt,
                kind: Kind::Text
            }
        );
        assert_eq!(
            refused(filter(
                "satcat_no",
                Op::Between,
                one(number(serde_json::json!(1)))
            )),
            FilterRefused::Values { op: Op::Between }
        );
        assert_eq!(
            refused(filter(
                "satcat_no",
                Op::IsNull,
                one(number(serde_json::json!(1)))
            )),
            FilterRefused::Values { op: Op::IsNull }
        );
        assert_eq!(
            refused(filter("satcat_no", Op::In, Values::Many(Vec::new()))),
            FilterRefused::Values { op: Op::In }
        );
        assert_eq!(
            refused(filter("crewed", Op::Gt, one(Value::Bool(true)))).to_string(),
            "> doesn't apply to true or false"
        );
        // Every operator's spelling reads back.
        for op in Op::ALL {
            let json = serde_json::to_string(&op).unwrap();
            assert_eq!(json, format!("\"{op}\""));
            assert_eq!(serde_json::from_str::<Op>(&json).unwrap(), op);
        }
        let _ = literal;
    }

    #[test]
    fn a_number_past_a_floats_digits_is_written_exactly_where_the_column_is_exact() {
        let columns = columns();
        let column = |name: &str| columns.iter().find(|c| c.name == name).unwrap();
        let read = |name: &str, text: &str| {
            let column = column(name);
            literal(column, &super::typed_value(column, text))
        };
        // Held by a float as typed: written as before.
        assert_eq!(read("mass", "0.1"), Ok("0.1::DOUBLE".into()));
        assert_eq!(read("mass", "1.50"), Ok("1.5::DOUBLE".into()));
        assert_eq!(read("mass", "-2.5e3"), Ok("-2500.0::DOUBLE".into()));
        assert_eq!(
            read("odd \"name\"", "18446744073709551615"),
            Ok("18446744073709551615".into())
        );
        // A float would round them: their digits as DuckDB's exact literal
        // (a HUGEINT, a DECIMAL), never the float nearest.
        for (text, sql) in [
            ("12345678901234567890123", "12345678901234567890123"),
            ("-9223372036854775809", "-9223372036854775809"),
            ("1234567.000000000001", "1234567.000000000001"),
            ("0.123456789012345678", "0.123456789012345678"),
            ("+1.2345678901234567890e5", "123456.7890123456789"),
            ("1.2345678901234567890e25", "12345678901234567890000000"),
            ("1234567890123456789e-25", "0.0000001234567890123456789"),
            (".00012345678901234567891", "0.00012345678901234567891"),
        ] {
            assert_eq!(read("mass", text), Ok(sql.into()), "{text}");
        }
        // Past 38 digits DuckDB reads a literal as a float: refused.
        for text in [
            &format!("{}1", "9".repeat(38)),
            "1.2345678901234567890e40",
            "1.2345678901234567890e-40",
        ] {
            assert_eq!(
                read("mass", text),
                Err(FilterRefused::Digits {
                    value: text.to_string()
                }),
                "{text}"
            );
        }
        // An exponent at i64's ends reads, never overflows.
        for text in [
            ".0001e-9223372036854775808",
            "1e-9223372036854775808",
            "10e9223372036854775807",
        ] {
            let _ = read("mass", text);
        }
        // A float column holds the float: the nearest is what it compares.
        assert_eq!(
            read("inclination_deg", "0.12345678901234567891"),
            Ok("0.12345678901234568::DOUBLE".into())
        );
    }

    #[test]
    fn typed_values_read_as_their_columns_type() {
        let columns = columns();
        let column = |name: &str| columns.iter().find(|c| c.name == name).unwrap();
        let typed = |name: &str, text: &str| super::typed_value(column(name), text);
        assert_eq!(
            typed("satcat_no", "25544"),
            number(serde_json::json!(25544))
        );
        assert_eq!(
            typed("inclination_deg", "-0.5"),
            number(serde_json::json!(-0.5))
        );
        assert_eq!(
            typed("inclination_deg", ".5"),
            number(serde_json::json!(0.5))
        );
        assert_eq!(
            typed("inclination_deg", "1e3"),
            number(serde_json::json!(1000.0))
        );
        // Not numbers: text, which `literal` refuses for a number column.
        for text in ["1,000", "inf", "NaN", "90deg", ""] {
            assert_eq!(
                typed("inclination_deg", text),
                Value::Text(text.into()),
                "{text}"
            );
        }
        assert_eq!(typed("crewed", "TRUE"), Value::Bool(true));
        assert_eq!(typed("crewed", "false"), Value::Bool(false));
        assert_eq!(typed("crewed", "yes"), Value::Text("yes".into()));
        // Text stays text, digits too.
        assert_eq!(typed("name", "42"), Value::Text("42".into()));
        assert_eq!(
            typed("launch_date", "1990-01-01"),
            Value::Text("1990-01-01".into())
        );
        // Two spellings of one time are one value, so one filter: the
        // normal form the literal writes. One that isn't a time stays as
        // typed, for `literal` to refuse.
        assert_eq!(
            typed("launch_time", "1969-07-16T13:32"),
            typed("launch_time", " 1969-07-16 13:32")
        );
        assert_eq!(
            typed("launch_time", "1969-07-16T13:32"),
            Value::Text("1969-07-16 13:32".into())
        );
        assert_eq!(
            typed("launch_date", "1969-07-16T13:32"),
            Value::Text("1969-07-16T13:32".into())
        );
        // Every spelling of one time is one: seconds and a fraction that
        // are zero, midnight, and past the microsecond a literal keeps.
        for (spellings, normal) in [
            (
                &["1969-07-16 13:32:00", "1969-07-16T13:32:00.000"][..],
                "1969-07-16 13:32",
            ),
            (
                &["1969-07-16 00:00", "1969-07-16T00:00:00"][..],
                "1969-07-16",
            ),
            (
                &["1969-07-16 13:32:05.5000001", "1969-07-16 13:32:05.50"][..],
                "1969-07-16 13:32:05.5",
            ),
        ] {
            for spelling in spellings {
                assert_eq!(
                    typed("launch_time", spelling),
                    Value::Text(normal.into()),
                    "{spelling}"
                );
            }
        }
        // An agent's JSON is made the same, and a list's repeats then
        // named once.
        let mut json = filter(
            "launch_time",
            Op::In,
            Values::Many(vec![
                Value::Text("1969-07-16T13:32".into()),
                Value::Text("1969-07-16 13:32:00".into()),
            ]),
        );
        json.normalize(column("launch_time"));
        assert_eq!(
            json.value,
            Values::Many(vec![Value::Text("1969-07-16 13:32".into())])
        );
        assert_eq!(Op::read(">="), Some(Op::Ge));
        assert_eq!(Op::read("=="), Some(Op::Eq));
        assert_eq!(Op::read("<>"), Some(Op::Ne));
        assert_eq!(Op::read("Contains"), Some(Op::Contains));
        assert_eq!(Op::read("IS NOT NULL"), Some(Op::NotNull));
        assert_eq!(Op::read("=>"), None);
        assert_eq!(Op::read("is"), None);
        assert_eq!(
            Kind::Boolean.ops().collect::<Vec<_>>(),
            [Op::Eq, Op::Ne, Op::IsNull, Op::NotNull]
        );
        assert_eq!(super::first_direction(column("name")), Direction::Asc);
        assert_eq!(
            super::first_direction(column("launch_date")),
            Direction::Desc
        );
        assert_eq!(super::first_direction(column("crewed")), Direction::Desc);
    }

    /// What a cell shows is a value its column's filter takes, or Keep and
    /// a group's "Show rows" would be refused on it.
    #[test]
    fn every_value_a_cell_draws_is_a_filters() {
        let sql = |data_type: &str, op: Op, value: &str| {
            let column = ColumnInfo::new("c", data_type);
            let mut filter = filter("c", op, one(super::typed_in(&column, op, 0, value)));
            filter.normalize(&column);
            (filter.sql(&column).ok(), filter.value.clone())
        };
        let kept = |data_type: &str, value: &str| sql(data_type, Op::Eq, value).0.unwrap();
        for (data_type, value, literal) in [
            (
                "TIMESTAMP WITH TIME ZONE",
                "2025-01-01 00:30:00 UTC",
                "TIMESTAMPTZ '2025-01-01 00:30'",
            ),
            ("DATE", "0044-03-15 (BC)", "DATE '0044-03-15 (BC)'"),
            ("DATE", "12026-01-01", "DATE '12026-01-01'"),
            (
                "TIMESTAMP",
                "0044-03-15 (BC) 10:00:00",
                "TIMESTAMP '0044-03-15 (BC) 10:00'",
            ),
            (
                "TIMESTAMP_NS",
                "2025-03-01 08:30:00.123456789",
                "TIMESTAMP_NS '2025-03-01 08:30:00.123456789'",
            ),
            (
                "TIMESTAMP_NS",
                "2500-01-01",
                "TIMESTAMP_NS '2262-04-11 23:47:16.854775806'",
            ),
            ("TIMESTAMP", "infinity", "TIMESTAMP 'infinity'"),
            ("DOUBLE", "NaN", "'NaN'::DOUBLE"),
            ("DOUBLE", "-inf", "'-inf'::DOUBLE"),
            ("FLOAT", "0.1", "'0.1'::FLOAT"),
            ("FLOAT", "1e300", "1e300::DOUBLE"),
        ] {
            assert_eq!(kept(data_type, value), format!("\"c\" = {literal}"));
        }
        // No order has a place for NaN, and no comparison keeps it.
        for op in [Op::Gt, Op::Ge, Op::Lt, Op::Le] {
            assert_eq!(sql("DOUBLE", op, "NaN").0, None);
        }
        assert_eq!(
            sql("DOUBLE", Op::Gt, "-inf").0.unwrap(),
            "\"c\" > '-inf'::DOUBLE AND NOT isnan(\"c\")"
        );
        // A whole number's column holds neither.
        assert_eq!(sql("BIGINT", Op::Eq, "NaN").0, None);
        // Years DuckDB can't hold would fail the query, not the value.
        for (data_type, value) in [
            ("DATE", "5881580-01-01"),
            ("TIMESTAMP", "300000-01-01"),
            ("DATE", "0000-01-01 (BC)"),
            ("DATE", "2025-02-29"),
        ] {
            assert_eq!(sql(data_type, Op::Eq, value).0, None, "{value}");
        }
        // A midnight typed out is the day's start, kept so where a date
        // alone would mean the day.
        let value = |op, text: &str| sql("TIMESTAMP", op, text).1;
        assert_eq!(value(Op::Eq, "2025-03-31 00:00"), one(text("2025-03-31")));
        assert_eq!(value(Op::Ge, "2025-03-31T00:00"), one(text("2025-03-31")));
        assert_eq!(
            value(Op::Le, "2025-03-31T00:00:00.0"),
            one(text("2025-03-31 00:00"))
        );
        assert_eq!(value(Op::Le, "2025-03-31"), one(text("2025-03-31")));
    }

    /// The type holds 1677-09-22 to 2262-04-11 23:47:16.854775806: a time
    /// inside is itself, one outside its first or last.
    #[test]
    fn a_nanosecond_time_is_held_only_where_the_type_cant() {
        let column = ColumnInfo::new("c", "TIMESTAMP_NS");
        let sql = |op: Op, value: &str| {
            let mut filter = filter("c", op, one(super::typed_in(&column, op, 0, value)));
            filter.normalize(&column);
            filter.sql(&column).unwrap()
        };
        for (value, literal) in [
            ("1677-09-22", "1677-09-22"),
            ("1677-12-31 10:00", "1677-12-31 10:00"),
            ("2262-02-01 00:00:00", "2262-02-01"),
            (
                "2262-04-11 23:47:16.854775806",
                "2262-04-11 23:47:16.854775806",
            ),
            ("2262-04-11 23:47:17", "2262-04-11 23:47:16.854775806"),
            ("1677-09-21 23:59", "1677-09-22"),
            ("0044-03-15 (BC)", "1677-09-22"),
        ] {
            assert_eq!(
                sql(Op::Eq, value),
                format!("\"c\" = TIMESTAMP_NS '{literal}'")
            );
        }
        assert_eq!(
            sql(Op::Le, "2261-12-31"),
            "\"c\" < TIMESTAMP_NS '2262-01-01'"
        );
        assert_eq!(sql(Op::Le, "2262-04-11"), "\"c\" < TIMESTAMP_NS 'infinity'");
        assert_eq!(
            sql(Op::Gt, "2300-01-01"),
            "\"c\" >= TIMESTAMP_NS 'infinity'"
        );
    }

    #[test]
    fn a_days_end_crosses_months_years_and_leap_days() {
        let column = ColumnInfo::new("c", "TIMESTAMP");
        for (day, next) in [
            ("2024-02-28", "2024-02-29"),
            ("2023-02-28", "2023-03-01"),
            ("2025-04-30", "2025-05-01"),
            ("9999-12-31", "10000-01-01"),
            ("0001-12-31 (BC)", "0001-01-01"),
        ] {
            assert_eq!(
                super::Time::read(day, &column).unwrap().next_day().date(),
                next,
                "{day}"
            );
        }
    }

    #[test]
    fn filters_combine_with_and() {
        let filters = vec![
            filter(
                "inclination_deg",
                Op::Ge,
                one(number(serde_json::json!(90))),
            ),
            filter("name", Op::Contains, one(text("starlink"))),
        ]
        .into();
        assert_eq!(
            where_sql(&filters, &columns()),
            Ok(Some(
                r#"("inclination_deg" >= 90 AND NOT isnan("inclination_deg")) AND (contains(lower("name"), lower('starlink')))"#
                    .into()
            ))
        );
        assert_eq!(where_sql(&Filters::new(), &columns()), Ok(None));
        let gone = vec![filter("gone", Op::IsNull, Values::None)].into();
        assert_eq!(where_sql(&gone, &columns()).unwrap_err().0, "gone");
    }

    /// A date or a time is one only as a cell writes it: each field as wide
    /// as it's written, digits alone, inside its limits, and the year one
    /// DuckDB holds whole.
    #[test]
    fn a_time_is_read_to_its_fields_edges() {
        let read = |data_type: &str, text: &str| {
            super::iso_time(text, &ColumnInfo::new("c", data_type)).is_some()
        };
        for (data_type, held, not) in [
            ("DATE", "2000-02-29", "1900-02-29"),
            ("DATE", "0001-02-29 (BC)", "0002-02-29 (BC)"),
            ("DATE", "5881579-12-31", "5881580-01-01"),
            ("DATE", "5877641-01-01 (BC)", "5877642-12-31 (BC)"),
            ("TIMESTAMP", "294246-12-31", "294247-01-01"),
            ("TIMESTAMP", "290308-01-01 (BC)", "290309-12-31 (BC)"),
            ("DATE", "12024-01-01", "02024-01-01"),
            ("DATE", "2024-01-01", "+2024-01-01"),
            ("DATE", "2024-01-01", "2024-+1-01"),
            ("DATE", "2024-01-01", "2024-01-+1"),
            ("TIMESTAMP", "2024-01-01 23:59:59", "2024-01-01 24:00:00"),
            ("TIMESTAMP", "2024-01-01 10:05", "2024-01-01 10:5"),
            ("TIMESTAMP", "2024-01-01 10:05", "2024-01-01 10:+5"),
            ("TIMESTAMP", "2024-01-01 10:05:00", "2024-01-01 10:05:00:00"),
            (
                "TIMESTAMP_NS",
                "2024-01-01 10:05:00.123456789",
                "2024-01-01 10:05:00.1234567891",
            ),
            (
                "TIMESTAMP",
                "2024-01-01 10:05:00.5",
                "2024-01-01 10:05:00.5s",
            ),
        ] {
            assert!(read(data_type, held), "{data_type} {held}");
            assert!(!read(data_type, not), "{data_type} {not}");
        }
        // The year 0 is 1 BC, and drawn so.
        assert_eq!(
            super::iso_time("0001-06-01 (BC)", &ColumnInfo::new("c", "DATE")).as_deref(),
            Some("0001-06-01 (BC)")
        );
    }

    /// Only a `TIMESTAMP_NS`'s last day has no day after it: the day before
    /// it has, and so has any day of a type that goes on past it.
    #[test]
    fn a_days_end_is_infinite_only_past_the_last_nanosecond() {
        for (data_type, day, literal) in [
            ("TIMESTAMP_NS", "2262-04-10", "TIMESTAMP_NS '2262-04-11'"),
            ("TIMESTAMP_NS", "2262-04-11", "TIMESTAMP_NS 'infinity'"),
            ("TIMESTAMP", "2262-04-11", "TIMESTAMP '2262-04-12'"),
        ] {
            let column = ColumnInfo::new("c", data_type);
            assert_eq!(
                filter("c", Op::Le, one(text(day))).sql(&column),
                Ok(format!("\"c\" < {literal}")),
                "{data_type} {day}"
            );
        }
    }

    /// 38 digits is the most DuckDB reads exactly, wherever the point is:
    /// the 38th is written, a 39th refused.
    #[test]
    fn an_exact_number_ends_at_its_38th_digit() {
        let mass = ColumnInfo::new("mass", "DECIMAL(38,10)");
        let read = |text: &str| literal(&mass, &super::typed_value(&mass, text));
        let digits = "12345678901234567891";
        let nines = "9".repeat(18);
        for (held, sql, past) in [
            // A whole number's zeros, written out.
            (
                format!("{digits}e18"),
                format!("{digits}{}", "0".repeat(18)),
                format!("{digits}e19"),
            ),
            (
                "123456789012345678e20".into(),
                format!("123456789012345678{}", "0".repeat(20)),
                "123456789012345678e21".into(),
            ),
            // A fraction's, before its digits, the 0 before the point one.
            (
                format!("0.{}{digits}", "0".repeat(17)),
                format!("0.{}{digits}", "0".repeat(17)),
                format!("0.{}{digits}", "0".repeat(18)),
            ),
            // Digits both sides of the point.
            (
                format!("{digits}.{nines}"),
                format!("{digits}.{nines}"),
                format!("{digits}.{nines}9"),
            ),
            (
                format!("1.{digits}"),
                format!("1.{digits}"),
                format!("1.{digits}{nines}"),
            ),
        ] {
            assert_eq!(read(&held), Ok(sql), "{held}");
            assert_eq!(
                read(&past),
                Err(FilterRefused::Digits {
                    value: past.clone()
                }),
                "{past}"
            );
        }
        // A whole number JSON holds is a number, past a float's digits too.
        for whole in ["-9007199254740993", "18446744073709551615"] {
            assert!(
                matches!(super::typed_value(&mass, whole), Value::Number(_)),
                "{whole}"
            );
        }
    }

    /// A `FLOAT`'s value is the single its cell shows, but for one no
    /// single holds, too large or too near zero; zero itself is one.
    #[test]
    fn a_float_columns_value_is_a_single_where_one_holds_it() {
        let column = ColumnInfo::new("c", "FLOAT");
        for (value, sql) in [
            (0.0, "'0.0'::FLOAT"),
            (0.1, "'0.1'::FLOAT"),
            (1e-300, "1e-300::DOUBLE"),
            (-1e300, "-1e300::DOUBLE"),
        ] {
            assert_eq!(
                literal(&column, &number(serde_json::json!(value))).as_deref(),
                Ok(sql)
            );
        }
    }

    /// Zero is one value however it's signed, so one filter and one chip;
    /// and filters that differ in one part are hashed apart.
    #[test]
    fn a_signed_zero_is_zero_and_other_filters_hash_apart() {
        use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};

        let hash =
            |filter: &Filter| BuildHasherDefault::<DefaultHasher>::default().hash_one(filter);
        let at = |value: f64| filter("a", Op::Eq, one(number(serde_json::json!(value))));
        assert_eq!(at(0.0), at(-0.0));
        assert_eq!(hash(&at(0.0)), hash(&at(-0.0)));
        assert_eq!(Filters::from(vec![at(0.0), at(-0.0)]).len(), 1);
        let year = Filter {
            period: Some(crate::group::Period::Year),
            ..at(1.0)
        };
        for other in [
            at(2.0),
            at(1.0).on("b"),
            year,
            filter("a", Op::Ne, at(1.0).value),
        ] {
            assert_ne!(hash(&at(1.0)), hash(&other), "{other:?}");
        }
    }

    /// A comparison's words are a time's on a column of times, and a
    /// number's on any other.
    #[test]
    fn a_comparisons_words_follow_its_columns_kind() {
        for (op, number, time) in [
            (Op::Gt, "is more than", "is after"),
            (Op::Ge, "is at least", "is on or after"),
            (Op::Lt, "is less than", "is before"),
            (Op::Le, "is at most", "is on or before"),
            (Op::Eq, "is", "is"),
            (Op::Between, "is between", "is between"),
        ] {
            assert_eq!(op.words(Kind::Number), number, "{op}");
            assert_eq!(op.words(Kind::Time), time, "{op}");
        }
    }

    /// A sort's words are its column's kind's, each way.
    #[test]
    fn a_sorts_words_follow_its_columns_kind() {
        for (kind, up, down) in [
            (Kind::Number, "smallest first", "largest first"),
            (Kind::Time, "oldest first", "newest first"),
            (Kind::Text, "A to Z", "Z to A"),
            (Kind::Boolean, "false first", "true first"),
        ] {
            assert_eq!(kind.order_words(Direction::Asc), up);
            assert_eq!(kind.order_words(Direction::Desc), down);
        }
    }

    /// A sort's SQL: NULLs last each way, NaN last before them (DuckDB
    /// counts it over every number, so only a descending sort says it), and
    /// intervals held as text by their lengths.
    #[test]
    fn a_sort_is_written_with_nulls_and_nan_last() {
        use super::{Sorted, order_sql};

        for (sorted, up, down) in [
            (
                Sorted::Plain,
                r#""c" ASC NULLS LAST"#,
                r#""c" DESC NULLS LAST"#,
            ),
            (
                Sorted::Floats,
                r#""c" ASC NULLS LAST"#,
                r#"isnan("c") NULLS LAST, "c" DESC NULLS LAST"#,
            ),
            (
                Sorted::Intervals,
                r#"TRY_CAST("c" AS INTERVAL) ASC NULLS LAST"#,
                r#"TRY_CAST("c" AS INTERVAL) DESC NULLS LAST"#,
            ),
        ] {
            assert_eq!(order_sql(r#""c""#, false, sorted), up, "{sorted:?}");
            assert_eq!(order_sql(r#""c""#, true, sorted), down, "{sorted:?}");
        }
    }

    /// NaN and the infinities are a float's alone: spelled any way, they're
    /// the word its cell draws, and what leaves NaN out names the column's
    /// own type. Any other column's text and SQL stay as they are.
    #[test]
    fn nan_is_said_and_left_out_only_of_floats() {
        use super::{normal_value, without_nan};

        for data_type in ["FLOAT", "DOUBLE"] {
            let column = ColumnInfo::new("c", data_type);
            assert_eq!(normal_value(&column, text("nan")), text("NaN"));
            assert_eq!(normal_value(&column, text("Infinity")), text("inf"));
            assert_eq!(
                without_nan("c".into(), &column),
                format!("nullif(c, 'nan'::{data_type})")
            );
        }
        for data_type in ["BIGINT", "DECIMAL(18,3)", "VARCHAR"] {
            let column = ColumnInfo::new("c", data_type);
            assert_eq!(normal_value(&column, text("nan")), text("nan"));
            assert_eq!(without_nan("c".into(), &column), "c");
        }
    }

    /// Which of the editor's bars take in a whole day: an end written as a
    /// date alone, over times.
    #[test]
    fn a_date_alone_is_a_whole_day_only_at_an_end_over_times() {
        let whole = |data_type: &str, op: Op, at: usize, text: &str| {
            super::whole_day(&ColumnInfo::new("c", data_type), op, at, text)
        };
        assert!(whole("TIMESTAMP", Op::Le, 0, "2025-03-31"));
        assert!(whole("TIMESTAMP", Op::Gt, 0, "2025-03-31"));
        assert!(whole("TIMESTAMP", Op::Between, 1, "2025-03-31"));
        assert!(!whole("TIMESTAMP", Op::Between, 0, "2025-03-31"));
        assert!(!whole("TIMESTAMP", Op::Ge, 0, "2025-03-31"));
        assert!(!whole("TIMESTAMP", Op::Le, 0, "2025-03-31 00:00"));
        assert!(!whole("DATE", Op::Le, 0, "2025-03-31"));
    }

    /// The columns filtered, each once, as the filters draw.
    #[test]
    fn the_columns_filtered_are_named_once_in_the_order_drawn() {
        let filters = Filters::from(vec![
            filter("name", Op::NotNull, Values::None),
            filter("crewed", Op::Eq, one(Value::Bool(true))),
            filter("name", Op::Contains, one(text("a"))),
        ]);
        assert_eq!(filters.columns(), ["name", "crewed"]);
        assert!(Filters::new().columns().is_empty());
    }

    /// Three values are named one by one, a fourth makes them a count.
    #[test]
    fn a_list_of_three_is_named() {
        let words = |values: &[&str]| {
            let values: Vec<Value> = values.iter().map(|value| text(value)).collect();
            let values: Vec<&Value> = values.iter().collect();
            super::list_words(Op::In, &values, Value::to_string)
        };
        assert_eq!(words(&["a", "b", "c"]), " a, b, c");
        assert_eq!(words(&["a", "b", "c", "d"]), " 4 values");
    }

    /// Filters whose JSON gives an operator no value, one, or several are
    /// three filters, though its SQL takes only one of them.
    #[test]
    fn no_value_one_and_several_are_never_equal() {
        let shapes = [
            filter("a", Op::Eq, Values::None),
            filter("a", Op::Eq, one(text("x"))),
            filter("a", Op::Eq, Values::Many(vec![text("x")])),
        ];
        for (at, a) in shapes.iter().enumerate() {
            for (other, b) in shapes.iter().enumerate() {
                assert_eq!(a.fixed_cmp(b), at.cmp(&other), "{a:?} and {b:?}");
            }
        }
    }
}
