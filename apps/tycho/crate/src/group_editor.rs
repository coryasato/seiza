//! The group editor's words (Grouping 4): a key's periods as its list
//! reads them, the values a grouping shows beside its count, and what the
//! editor reads, in its grouping form and its duplicates form. The page draws them and writes no word of its own; the
//! command its fields make is `command::group_editor_line`.

use seiza_duckdb::sql::ColumnInfo;
use serde::Serialize;

use crate::command::complete::first_period;
use crate::dataset::format_count;
use crate::filter::Kind;
use crate::group::{Period, Summary};

/// A period in a key's list: `by year`, with what's said beside it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PeriodWords {
    /// As the grammar spells it: `year`.
    pub period: &'static str,
    /// As the list reads it: `by year`.
    pub label: String,
    /// Beside it: why the first is first ("the dates span 69 years"), or a
    /// cycle's range ("Monday to Sunday"); empty for none.
    pub detail: String,
    /// A weekday or an hour, listed after a separator.
    pub cyclic: bool,
    /// The one the column's range suggests: a key starts on it.
    pub suggested: bool,
}

/// The periods `column` takes, as its key's list reads them: the one its
/// range in the profile suggests first (`span`, its low and high in
/// seconds, as the completion orders them) and saying why, then the rest
/// in their order, the cycles last. Empty for a column that isn't a date
/// or a time.
pub fn periods(column: &ColumnInfo, span: Option<(f64, f64)>) -> Vec<PeriodWords> {
    let seconds = span.map(|(low, high)| high - low);
    let suggested = seconds.and_then(|seconds| first_period(seconds, column));
    let mut periods: Vec<Period> = Period::ALL
        .into_iter()
        .filter(|period| period.takes(column))
        .collect();
    if let Some(first) = suggested
        && let Some(at) = periods.iter().position(|period| *period == first)
    {
        let first = periods.remove(at);
        periods.insert(0, first);
    }
    let cyclic = |period: Period| matches!(period, Period::Weekday | Period::Hour);
    // The cycles after the rest, the suggested one first all the same.
    periods.sort_by_key(|&period| Some(period) != suggested && cyclic(period));
    periods
        .into_iter()
        .map(|period| {
            let detail = match period {
                _ if Some(period) == suggested => {
                    seconds.map_or(String::new(), |seconds| span_words(seconds, period, column))
                }
                Period::Weekday => "Monday to Sunday".into(),
                Period::Hour => "0 to 23".into(),
                _ => String::new(),
            };
            PeriodWords {
                period: period.as_str(),
                label: format!("by {period}"),
                detail,
                cyclic: cyclic(period),
                suggested: Some(period) == suggested,
            }
        })
        .collect()
}

/// How many of `period` a range of `seconds` touches, said: "the dates
/// span 69 years" (1957 to 2025). Rounded up: a range into a year spans it.
fn span_words(seconds: f64, period: Period, column: &ColumnInfo) -> String {
    const DAY: f64 = 86_400.0;
    let (length, unit) = match period {
        Period::Year => (365.2425 * DAY, "year"),
        Period::Quarter => (91.31 * DAY, "quarter"),
        Period::Month => (30.437 * DAY, "month"),
        Period::Week => (7.0 * DAY, "week"),
        Period::Day => (DAY, "day"),
        Period::Hour => (3_600.0, "hour"),
        Period::Weekday => return String::new(),
    };
    let n = ((seconds / length).ceil() as u64).max(1);
    let what = if column.data_type == "DATE" {
        "dates"
    } else {
        "times"
    };
    format!(
        "the {what} span {} {unit}{}",
        format_count(n),
        if n == 1 { "" } else { "s" }
    )
}

/// A function a value of the editor shows: `sum of`, and the kinds of
/// column it takes (the frame's type names: `number`, `time`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FunctionWords {
    /// As the grammar spells it: `sum`.
    pub function: &'static str,
    /// As its row reads it before its column: `sum of`.
    pub label: &'static str,
    /// The frame's type names of the columns it takes.
    pub takes: Vec<&'static str>,
}

/// The value always shown first: a group's rows, its own column.
pub const COUNT_WORDS: &str = "count of rows";

/// The functions a value takes beside the count, in the grammar's order.
pub fn functions() -> Vec<FunctionWords> {
    Summary::FUNCTIONS
        .iter()
        .map(|&function| {
            let summary =
                Summary::read(&format!("{function}(x)")).expect("every function reads a column");
            let label = match function {
                "sum" => "sum of",
                "avg" => "average of",
                "min" => "least of",
                "max" => "greatest of",
                "count" => "values in",
                "distinct" => "distinct values in",
                _ => "median of",
            };
            FunctionWords {
                function,
                label,
                takes: summary
                    .takes()
                    .iter()
                    .map(|&kind| kind_name(kind))
                    .collect(),
            }
        })
        .collect()
}

/// A kind as the frame names a column's type (`table::type_name`).
fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Number => "number",
        Kind::Text => "text",
        Kind::Time => "time",
        Kind::Boolean => "boolean",
    }
}

/// What an editor says it reads, in three parts, so the page draws the
/// view's name as a name (Review 6): the view a new one reads is named
/// where it's asked (`docs/DECISIONS.md`, "Scope", 2026-11-29).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reads {
    /// "Reads the 1,364 rows of ".
    pub before: String,
    /// The shown view's name.
    pub view: String,
    /// ", and opens as a view of its own."
    pub after: &'static str,
}

impl Reads {
    fn of(rows: Option<u64>, view: &str, after: &'static str) -> Self {
        Self {
            before: match rows {
                Some(1) => "Reads the 1 row of ".into(),
                Some(rows) => format!("Reads the {} rows of ", format_count(rows)),
                None => "Reads the rows of ".into(),
            },
            view: view.to_owned(),
            after,
        }
    }

    /// The whole line.
    pub fn text(&self) -> String {
        format!("{}{}{}", self.before, self.view, self.after)
    }
}

/// What the editor says it reads: the rows of `view`, the shown view,
/// `rows` of them where they're counted.
pub fn reads(rows: Option<u64>, view: &str) -> Reads {
    Reads::of(rows, view, ", and opens as a view of its own.")
}

/// What the duplicates form says it reads: its view opens at once, as a
/// grouping's does, and holds the values that repeat.
pub fn repeats_reads(rows: Option<u64>, view: &str) -> Reads {
    Reads::of(
        rows,
        view,
        "; the values that repeat open as a view of their own.",
    )
}

/// The editor's words for the view shown: its values' functions, what it
/// reads, and the count's row; `repeats`, what its duplicates form reads.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EditorWords {
    pub count: &'static str,
    pub functions: Vec<FunctionWords>,
    pub reads: Reads,
    pub repeats: Reads,
}

impl EditorWords {
    pub fn of(rows: Option<u64>, view: &str) -> Self {
        Self {
            count: COUNT_WORDS,
            functions: functions(),
            reads: reads(rows, view),
            repeats: repeats_reads(rows, view),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: f64 = 86_400.0;

    fn names(periods: &[PeriodWords]) -> Vec<&str> {
        periods.iter().map(|period| period.period).collect()
    }

    #[test]
    fn a_dates_periods_start_on_the_one_its_range_suggests() {
        let date = ColumnInfo::new("launch_date", "DATE");
        // GCAT's launch dates: 1957-10-04 to 2025-12-…, 68 years and more.
        let gcat = periods(&date, Some((0.0, 68.3 * 365.2425 * DAY)));
        assert_eq!(
            names(&gcat),
            ["year", "quarter", "month", "week", "day", "weekday"]
        );
        assert_eq!(gcat[0].label, "by year");
        assert_eq!(gcat[0].detail, "the dates span 69 years");
        assert!(gcat[0].suggested);
        assert_eq!(gcat[5].detail, "Monday to Sunday");
        assert!(gcat[5].cyclic && !gcat[4].cyclic);
        // Three weeks: week first, the others in their order after it.
        let weeks = periods(&date, Some((0.0, 21.0 * DAY)));
        assert_eq!(
            names(&weeks),
            ["week", "year", "quarter", "month", "day", "weekday"]
        );
        assert_eq!(weeks[0].detail, "the dates span 3 weeks");
        // Nothing read: no suggestion, the list in its order.
        let unread = periods(&date, None);
        assert_eq!(
            names(&unread),
            ["year", "quarter", "month", "week", "day", "weekday"]
        );
        assert!(unread.iter().all(|period| !period.suggested));
    }

    #[test]
    fn a_timestamp_takes_the_hour_and_a_text_column_nothing() {
        let time = ColumnInfo::new("at", "TIMESTAMP");
        let day = periods(&time, Some((0.0, 20.0 * 3_600.0)));
        assert_eq!(
            names(&day),
            ["hour", "year", "quarter", "month", "week", "day", "weekday"]
        );
        assert_eq!(day[0].detail, "the times span 20 hours");
        assert!(day[0].cyclic);
        let week = periods(&time, Some((0.0, 5.0 * DAY)));
        assert_eq!(names(&week)[0], "day");
        assert_eq!(week.last().unwrap().detail, "0 to 23");
        assert!(periods(&ColumnInfo::new("name", "VARCHAR"), Some((0.0, 1.0))).is_empty());
    }

    #[test]
    fn the_values_are_the_grammars_functions_in_words() {
        let functions = functions();
        let sum = &functions[0];
        assert_eq!(
            (sum.function, sum.label, sum.takes.as_slice()),
            ("sum", "sum of", &["number"][..])
        );
        let max = functions.iter().find(|f| f.function == "max").unwrap();
        assert_eq!(max.takes, ["number", "time"]);
        let count = functions.iter().find(|f| f.function == "count").unwrap();
        assert_eq!(count.label, "values in");
        assert_eq!(count.takes.len(), 4);
        assert_eq!(
            reads(Some(1_364), "Geostationary pioneers").text(),
            "Reads the 1,364 rows of Geostationary pioneers, and opens as a view of its own."
        );
        assert_eq!(reads(Some(1), "All rows").before, "Reads the 1 row of ");
        assert_eq!(
            repeats_reads(Some(29_118), "All rows").text(),
            "Reads the 29,118 rows of All rows; the values that repeat open as a view of their own."
        );
        assert_eq!(
            repeats_reads(None, "All rows").text(),
            "Reads the rows of All rows; the values that repeat open as a view of their own."
        );
    }
}
