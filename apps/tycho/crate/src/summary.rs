//! The selection's summary: the count, sum, average, least, and greatest
//! of the selected cells, from one query over the selection's range in
//! the view (`docs/DECISIONS.md`, "Scope", 2026-12-08: "How the
//! selection's summary is read, and when" and "What the readout says, and
//! how a screen reader hears it").
//!
//! What's selected is [`Selected`]: the range's rows in the view and the
//! shown columns it covers, by index (a hidden one skipped, as a copy
//! skips it). Its query ([`Selected::sql`]) reads over the range's rows as
//! the engine's view addresses them (`crate::view_rows::ViewRows::range_rows`:
//! the file by number, a sort's copy or a grouping's table by `rowid`, a
//! filter's slice bounds and then its `CASE` again), sent in the engine's
//! background; its answer is read into a [`Summary`] ([`Selected::read`]):
//! for each column by its kind, its values counted, nulls and infinities
//! or NaN counted apart and left out of the figures; then **numbers win**:
//! any number in the range gives its sum, average, least, and greatest;
//! a range of dates and times with no number its earliest and latest;
//! anything else, the count alone. A sum of integers and decimals is
//! exact: DuckDB sums each column exactly (`HUGEINT`, `DECIMAL(38, s)`)
//! and the columns' sums are added here at the widest scale; any double
//! makes it a double. How the figures are written is the page's part.

use std::cmp::Ordering;
use std::ops::Range;

use seiza_duckdb::arrow::{QueryResult, TimeUnit, Value};
use seiza_duckdb::sql::{ColumnInfo, quote_identifier};
use seiza_tall_table::{ColumnKind, TallTableSelection};

/// The cells a selection covers: its rows in the view, and the shown
/// columns among its places, by index in the order they're drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selected {
    pub rows: Range<u64>,
    pub columns: Vec<usize>,
}

impl Selected {
    /// What `selection` covers in a view of `rows` rows, its columns drawn
    /// as `order` says (the index drawn at each place) and `shown` (by
    /// index) false for a hidden one, which is skipped. `None` with no row
    /// or no shown column in it.
    pub fn of(
        selection: &TallTableSelection,
        rows: u64,
        order: &[usize],
        shown: impl Fn(usize) -> bool,
    ) -> Option<Self> {
        let places = selection.columns(order.len())?;
        let rows = selection.rows(rows)?;
        let columns: Vec<usize> = places
            .filter_map(|place| order.get(place).copied())
            .filter(|&index| shown(index))
            .collect();
        (!columns.is_empty()).then(|| Self {
            rows: *rows.start()..*rows.end() + 1,
            columns,
        })
    }

    /// How many cells it covers.
    pub fn cells(&self) -> u64 {
        (self.rows.end - self.rows.start) * self.columns.len() as u64
    }

    /// Whether its figures are asked of the engine: one cell is named,
    /// and nothing is read.
    pub fn reads(&self) -> bool {
        self.cells() > 1
    }

    /// The query over `relation` (the range's rows, as the view addresses
    /// them), `columns` being the view's columns by index: `n` its rows;
    /// for each of its columns, `p<i>` its values, and by its kind `f<i>`
    /// the finite ones, `s<i>` their sum, `lo<i>` and `hi<i>` the least
    /// and greatest. An integer's or a decimal's sum is exact, and fails
    /// the query past 38 digits ([`overflowed`]): then
    /// [`Selected::sql_in_doubles`] is sent in its place.
    pub fn sql(&self, relation: &str, columns: &[ColumnInfo]) -> Result<String, String> {
        self.sql_with(relation, columns, false)
    }

    /// [`Selected::sql`] with every sum a double's: for a range whose
    /// exact sum [`overflowed`]. Its least and greatest stay exact.
    pub fn sql_in_doubles(&self, relation: &str, columns: &[ColumnInfo]) -> Result<String, String> {
        self.sql_with(relation, columns, true)
    }

    fn sql_with(
        &self,
        relation: &str,
        columns: &[ColumnInfo],
        doubles: bool,
    ) -> Result<String, String> {
        let mut parts = vec!["count(*) AS n".to_owned()];
        for (at, &index) in self.columns.iter().enumerate() {
            let column = columns
                .get(index)
                .ok_or_else(|| format!("there's no column {index}"))?;
            let name = quote_identifier(&column.name);
            parts.push(format!("count({name}) AS p{at}"));
            match Part::of(column) {
                Part::Exact => {
                    let sum = if doubles {
                        format!("CAST({name} AS DOUBLE)")
                    } else {
                        name.clone()
                    };
                    parts.push(format!(
                        "sum({sum}) AS s{at}, min({name}) AS lo{at}, max({name}) AS hi{at}"
                    ));
                }
                // Read as a double: an unsigned 128-bit integer has no
                // exact sum in DuckDB, and the engine's reader no column
                // of them.
                Part::Wide => {
                    let value = format!("CAST({name} AS DOUBLE)");
                    parts.push(format!(
                        "count({name}) AS f{at}, sum({value}) AS s{at}, min({value}) AS lo{at}, max({value}) AS hi{at}"
                    ));
                }
                Part::Float => {
                    let finite = format!(" FILTER (isfinite({name}))");
                    parts.push(format!(
                        "count({name}){finite} AS f{at}, sum({name}){finite} AS s{at}, \
                         min({name}){finite} AS lo{at}, max({name}){finite} AS hi{at}"
                    ));
                }
                Part::Time => {
                    // A zoned time's finiteness is its UTC time's: there's
                    // no ICU to read it as zoned (the engine's gotcha).
                    let finite = if zoned(column) {
                        format!(" FILTER (isfinite(CAST({name} AS TIMESTAMP)))")
                    } else {
                        format!(" FILTER (isfinite({name}))")
                    };
                    parts.push(format!(
                        "count({name}){finite} AS f{at}, min({name}){finite} AS lo{at}, max({name}){finite} AS hi{at}"
                    ));
                }
                Part::Other => {}
            }
        }
        Ok(format!("SELECT {} FROM ({relation})", parts.join(", ")))
    }

    /// [`Selected::sql`]'s answer, over the same `columns`.
    pub fn read(&self, result: &QueryResult, columns: &[ColumnInfo]) -> Result<Summary, String> {
        let at = |name: &str| {
            result
                .fields
                .iter()
                .position(|field| field.name == name)
                .ok_or_else(|| format!("the summary's answer has no `{name}`"))
        };
        let value = |name: &str| -> Result<Value<'_>, String> {
            Ok(result.value(0, at(name)?).unwrap_or(Value::Null))
        };
        let count = |name: &str| -> Result<u64, String> {
            match value(name)? {
                Value::Int(n) if n >= 0 => Ok(n as u64),
                Value::UInt(n) => Ok(n),
                other => Err(format!("`{name}` isn't a count: {other:?}")),
            }
        };
        let rows = count("n")?;
        let mut summary = Summary {
            rows,
            cells: rows * self.columns.len() as u64,
            nulls: 0,
            nonfinite: 0,
            numbers: 0,
            times: 0,
            figures: Figures::Count,
        };
        let mut sum = Adding::default();
        let mut least: Option<Extreme> = None;
        let mut greatest: Option<Extreme> = None;
        let mut earliest: Option<(i128, Extreme)> = None;
        let mut latest: Option<(i128, Extreme)> = None;
        let mut summed = Vec::new();
        for (at, &index) in self.columns.iter().enumerate() {
            let column = columns
                .get(index)
                .ok_or_else(|| format!("there's no column {index}"))?;
            let present = count(&format!("p{at}"))?;
            summary.nulls += rows.saturating_sub(present);
            let part = Part::of(column);
            let finite = match part {
                Part::Exact => present,
                Part::Other => continue,
                _ => count(&format!("f{at}"))?,
            };
            summary.nonfinite += present.saturating_sub(finite);
            if finite == 0 {
                continue;
            }
            let lo = owned(value(&format!("lo{at}"))?);
            let hi = owned(value(&format!("hi{at}"))?);
            if part == Part::Time {
                summary.times += finite;
                for (value, kept, earlier) in [(lo, &mut earliest, true), (hi, &mut latest, false)]
                {
                    let key = instant(value)
                        .ok_or_else(|| format!("a time column's figure isn't a time: {value:?}"))?;
                    let better = kept
                        .as_ref()
                        .is_none_or(|(held, _)| if earlier { key < *held } else { key > *held });
                    if better {
                        *kept = Some((
                            key,
                            Extreme {
                                column: index,
                                value,
                            },
                        ));
                    }
                }
                continue;
            }
            summary.numbers += finite;
            summed.push(index);
            sum.add(value(&format!("s{at}"))?)?;
            for (value, kept, less) in [(lo, &mut least, true), (hi, &mut greatest, false)] {
                let better = match kept {
                    None => {
                        number(value).ok_or_else(|| {
                            format!("a number column's figure isn't a number: {value:?}")
                        })?;
                        true
                    }
                    Some(held) => {
                        let order = compare_numbers(value, held.value).ok_or_else(|| {
                            format!("a number column's figure isn't a number: {value:?}")
                        })?;
                        if less {
                            order == Ordering::Less
                        } else {
                            order == Ordering::Greater
                        }
                    }
                };
                if better {
                    *kept = Some(Extreme {
                        column: index,
                        value,
                    });
                }
            }
        }
        summary.figures = match (least, greatest, earliest, latest) {
            (Some(min), Some(max), ..) => {
                let sum = sum.total();
                Figures::Numbers(Numbers {
                    avg: sum.as_f64() / summary.numbers as f64,
                    sum,
                    min,
                    max,
                    columns: summed,
                })
            }
            (.., Some((_, earliest)), Some((_, latest))) => Figures::Times { earliest, latest },
            _ => Figures::Count,
        };
        Ok(summary)
    }
}

/// A selection's summary, read.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    /// The range's rows the query counted.
    pub rows: u64,
    /// Its cells: its rows times its shown columns.
    pub cells: u64,
    /// Its cells holding NULL, of any kind.
    pub nulls: u64,
    /// Its numbers', dates', and times' cells that are infinite or NaN.
    pub nonfinite: u64,
    /// Its finite numbers.
    pub numbers: u64,
    /// Its finite dates and times.
    pub times: u64,
    pub figures: Figures,
}

/// What a summary gives beyond its counts.
#[derive(Debug, Clone, PartialEq)]
pub enum Figures {
    /// Its numbers', where it holds any.
    Numbers(Numbers),
    /// Its dates' and times', where it holds no number.
    Times { earliest: Extreme, latest: Extreme },
    /// No figure: text, booleans, or nothing but nulls.
    Count,
}

/// A range's numbers' figures.
#[derive(Debug, Clone, PartialEq)]
pub struct Numbers {
    pub sum: Sum,
    pub avg: f64,
    pub min: Extreme,
    pub max: Extreme,
    /// The columns, by index, whose numbers they are: a sum or an average
    /// is written in their format where they share one.
    pub columns: Vec<usize>,
}

/// A range's sum.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Sum {
    /// Of integers and decimals: `value × 10^-scale`, exactly.
    Exact { value: i128, scale: u8 },
    /// With a double among them, or past an exact sum's 38 digits.
    Float(f64),
}

impl Sum {
    pub fn as_f64(self) -> f64 {
        match self {
            Self::Exact { value, scale } => value as f64 / 10f64.powi(i32::from(scale)),
            Self::Float(value) => value,
        }
    }

    /// As a cell's value, which writes it as the table does.
    pub fn value(self) -> Value<'static> {
        match self {
            Self::Exact { value, scale } => Value::Decimal {
                value,
                scale: scale as i8,
            },
            Self::Float(value) => Value::Float(value),
        }
    }
}

/// A least or greatest value, and the column it's of (by index): written
/// as that column writes it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Extreme {
    pub column: usize,
    pub value: Value<'static>,
}

/// What a column gives a summary, by its type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    /// Integers and decimals: summed exactly, with no infinities.
    Exact,
    /// An unsigned 128-bit integer: read as a double.
    Wide,
    /// A double or a float: its infinities and NaN counted apart.
    Float,
    /// A date or a timestamp: its earliest and latest, infinities apart.
    Time,
    /// Anything else: counted.
    Other,
}

impl Part {
    fn of(column: &ColumnInfo) -> Self {
        if column.data_type == "UHUGEINT" {
            return Self::Wide;
        }
        match column.tall_table_column().kind() {
            ColumnKind::Integer { .. } | ColumnKind::Decimal => Self::Exact,
            ColumnKind::Float => Self::Float,
            ColumnKind::Date | ColumnKind::Timestamp => Self::Time,
            _ => Self::Other,
        }
    }
}

fn zoned(column: &ColumnInfo) -> bool {
    column.data_type.contains("WITH TIME ZONE") || column.data_type == "TIMESTAMPTZ"
}

/// The columns' sums, added: exactly at the widest scale while every one
/// is exact and fits, else as a double.
#[derive(Debug, Default)]
struct Adding {
    exact: Option<(i128, u8)>,
    float: Option<f64>,
}

impl Adding {
    fn add(&mut self, sum: Value<'_>) -> Result<(), String> {
        let (value, scale) = match sum {
            Value::Null => return Ok(()),
            Value::Int(_) | Value::UInt(_) | Value::Decimal { .. } => {
                exact(sum).ok_or_else(|| format!("a sum too large to read: {sum:?}"))?
            }
            Value::Float(value) => {
                self.add_float(value);
                return Ok(());
            }
            Value::Float32(value) => {
                self.add_float(f64::from(value));
                return Ok(());
            }
            other => return Err(format!("a sum isn't a number: {other:?}")),
        };
        if self.float.is_some() {
            self.add_float(value as f64 / 10f64.powi(i32::from(scale)));
            return Ok(());
        }
        let (held, held_scale) = self.exact.unwrap_or((0, scale));
        let wide = held_scale.max(scale);
        let added = rescale(held, held_scale, wide)
            .zip(rescale(value, scale, wide))
            .and_then(|(a, b)| a.checked_add(b));
        match added {
            Some(added) => self.exact = Some((added, wide)),
            None => {
                // Past 38 digits: a double from here on.
                self.exact = None;
                self.float = Some(
                    held as f64 / 10f64.powi(i32::from(held_scale))
                        + value as f64 / 10f64.powi(i32::from(scale)),
                );
            }
        }
        Ok(())
    }

    fn add_float(&mut self, value: f64) {
        let exact = self.exact.take().map_or(0.0, |(value, scale)| {
            value as f64 / 10f64.powi(i32::from(scale))
        });
        self.float = Some(self.float.unwrap_or(0.0) + exact + value);
    }

    fn total(&self) -> Sum {
        match (self.float, self.exact) {
            (Some(value), _) => Sum::Float(value),
            (None, Some((value, scale))) => Sum::Exact { value, scale },
            (None, None) => Sum::Exact { value: 0, scale: 0 },
        }
    }
}

fn rescale(value: i128, from: u8, to: u8) -> Option<i128> {
    10i128
        .checked_pow(u32::from(to - from))
        .and_then(|factor| value.checked_mul(factor))
}

/// Whether a query's failure is an exact sum past 38 digits: DuckDB sums
/// an integer or a decimal column in 128 bits and fails the query, `try`
/// or not, so the range is read again with [`Selected::sql_in_doubles`].
pub fn overflowed(message: &str) -> bool {
    message.contains("Out of Range Error: Overflow in")
}

/// An integer's or a decimal's exact value, `value × 10^-scale`: a
/// negative scale is taken into the value (`None` past 128 bits).
fn exact(value: Value<'_>) -> Option<(i128, u8)> {
    match value {
        Value::Int(value) => Some((i128::from(value), 0)),
        Value::UInt(value) => Some((i128::from(value), 0)),
        Value::Decimal { value, scale } if scale >= 0 => Some((value, scale as u8)),
        Value::Decimal { value, scale } => 10i128
            .checked_pow(u32::from(scale.unsigned_abs()))
            .and_then(|factor| value.checked_mul(factor))
            .map(|value| (value, 0)),
        _ => None,
    }
}

/// Two numbers in order: exactly where both are integers or decimals (two
/// past 2^53 a double would read as one), else as doubles.
fn compare_numbers(a: Value<'_>, b: Value<'_>) -> Option<Ordering> {
    if let (Some((x, xs)), Some((y, ys))) = (exact(a), exact(b)) {
        let wide = xs.max(ys);
        if let (Some(x), Some(y)) = (rescale(x, xs, wide), rescale(y, ys, wide)) {
            return Some(x.cmp(&y));
        }
    }
    number(a)?.partial_cmp(&number(b)?)
}

/// A number's value, to compare.
fn number(value: Value<'_>) -> Option<f64> {
    match value {
        Value::Int(value) => Some(value as f64),
        Value::UInt(value) => Some(value as f64),
        Value::Decimal { value, scale } => Some(value as f64 / 10f64.powi(i32::from(scale))),
        Value::Float(value) => Some(value),
        Value::Float32(value) => Some(f64::from(value)),
        _ => None,
    }
}

/// A date's or a timestamp's instant in nanoseconds since the epoch, to
/// compare: a date is its midnight, a zoned time its UTC time.
fn instant(value: Value<'_>) -> Option<i128> {
    const DAY: i128 = 86_400 * 1_000_000_000;
    match value {
        Value::Date(days) => Some(i128::from(days) * DAY),
        Value::Timestamp { value, unit, .. } => Some(
            i128::from(value)
                * match unit {
                    TimeUnit::Second => 1_000_000_000,
                    TimeUnit::Millisecond => 1_000_000,
                    TimeUnit::Microsecond => 1_000,
                    TimeUnit::Nanosecond => 1,
                },
        ),
        _ => None,
    }
}

/// A figure's value, kept past its answer: numbers and times borrow
/// nothing.
fn owned(value: Value<'_>) -> Value<'static> {
    match value {
        Value::Null => Value::Null,
        Value::Bool(value) => Value::Bool(value),
        Value::Int(value) => Value::Int(value),
        Value::UInt(value) => Value::UInt(value),
        Value::Float32(value) => Value::Float32(value),
        Value::Float(value) => Value::Float(value),
        Value::Decimal { value, scale } => Value::Decimal { value, scale },
        Value::Date(days) => Value::Date(days),
        Value::Time { value, unit } => Value::Time { value, unit },
        Value::Timestamp { value, unit, utc } => Value::Timestamp { value, unit, utc },
        Value::Interval {
            months,
            days,
            nanos,
        } => Value::Interval {
            months,
            days,
            nanos,
        },
        Value::Unsupported(name) => Value::Unsupported(name),
        Value::Str(_) | Value::Bytes(_) => Value::Unsupported("text"),
    }
}

#[cfg(test)]
mod check;
pub mod readout;
#[cfg(test)]
mod tests;
