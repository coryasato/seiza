//! The group editor's words (Grouping 4): a key's periods as its list
//! reads them, the values a grouping shows beside its count, and what the
//! editor reads, in its grouping form and its duplicates form; and its
//! Pivot field's line (Pivot 2 and 3): what is known of the spread
//! column's values while they're read ([`spread_reading`]), then the
//! columns the pivot will make ([`spread_read`]). The page draws them and
//! writes no word of its own; the command its fields make is
//! `command::group_editor_line`.

use seiza_duckdb::sql::ColumnInfo;
use serde::Serialize;

use crate::command::complete::first_period;
use crate::dataset::format_count;
use crate::filter::Kind;
use crate::group::{ACROSS_CAP, Across, GroupRefused, OTHER_LABEL, Period, Summary, ValuesRead};
use crate::profile::Distinct;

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
                takes: summary.takes().iter().copied().map(kind_name).collect(),
            }
        })
        .collect()
}

/// A kind as the frame names a column's type (`table::type_name`).
fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Number => "number",
        Kind::Text => "text",
        Kind::Nested => "nested",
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
/// reads, and the count's row; `repeats`, what its duplicates form reads;
/// `one_value`, what "Add a value" says past a pivot's one (the plan's own
/// refusal).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorWords {
    pub count: &'static str,
    pub functions: Vec<FunctionWords>,
    pub reads: Reads,
    pub repeats: Reads,
    pub one_value: String,
}

impl EditorWords {
    pub fn of(rows: Option<u64>, view: &str) -> Self {
        Self {
            count: COUNT_WORDS,
            functions: functions(),
            reads: reads(rows, view),
            repeats: repeats_reads(rows, view),
            one_value: GroupRefused::OneValue.to_string(),
        }
    }
}

/// The Pivot field's line, under its select.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpreadLine {
    pub text: String,
    /// Not every value becomes a column: said in the accent (Pivot 3).
    pub over: bool,
    /// The values are still being read: the read's answer replaces it.
    pub reading: bool,
    /// The read's own answer ([`spread_read`]): the page asks no more of
    /// this spread. Not so where it failed or was held, which it asks
    /// again.
    pub read: bool,
    /// Held beside a build ([`spread_held`]): asked again once none runs.
    pub held: bool,
}

fn values(n: u64) -> String {
    format!("{} value{}", format_count(n), if n == 1 { "" } else { "s" })
}

/// The line while the values are read, `name` the spread as it's named
/// (`group::spread_name`): "Reading orbit's values…", or what the profile
/// already counted of the rows in view (`known`; never asked of a spread
/// by a period, whose count is of its dates): "orbit has 9 values…", and
/// past the cap what that makes, a sample's count a floor ("vehicle has at
/// least 1,200 values: 24 columns and Other…").
pub fn spread_reading(name: &str, known: Option<Distinct>) -> SpreadLine {
    let (floor, n) = match known {
        Some(Distinct::Exact(n)) => (false, n),
        Some(Distinct::AtLeast(n) | Distinct::AllUnique(n)) => (true, n),
        None => (false, 0),
    };
    let over = n > ACROSS_CAP as u64;
    let text = if n == 0 {
        format!("Reading {name}'s values…")
    } else {
        format!(
            "{name} has {}{}{}…",
            if floor { "at least " } else { "" },
            values(n),
            if over {
                format!(": {ACROSS_CAP} columns and {OTHER_LABEL}")
            } else {
                String::new()
            }
        )
    };
    SpreadLine {
        text,
        over,
        reading: true,
        read: false,
        held: false,
    }
}

/// The line once the values are read: the columns the pivot will make,
/// `across` as [`Across::take`] chose them from `read`, so the line says
/// what the build does. "orbit has 9 values and nulls in the rows in view:
/// 10 columns, the largest first." (Pivot 2); over the cap, how many
/// become columns and how many "Other" (Pivot 3); a period's in time
/// order.
pub fn spread_read(name: &str, across: &Across, read: &ValuesRead) -> SpreadLine {
    let nulls = read.nulls > 0;
    let shown = across.values.as_ref().map_or(0, |values| {
        values
            .iter()
            .filter(|value| **value != crate::filter::Value::Null)
            .count() as u64
    });
    let rest = read.of.saturating_sub(shown);
    let columns = across.columns() as u64;
    let timed = across.period.is_some();
    let has = format!(
        "{name} has {}{} in the rows in view",
        match (read.of, nulls) {
            (0, true) => "only nulls".to_owned(),
            (0, false) => "no values".to_owned(),
            (n, _) => values(n),
        },
        if nulls && read.of > 0 {
            " and nulls"
        } else {
            ""
        },
    );
    let text = if rest == 0 {
        match columns {
            0 => format!("{has}: a pivot of it has no columns."),
            1 => format!("{has}: 1 column."),
            n => format!(
                "{has}: {} columns, {}.",
                format_count(n),
                if timed {
                    "in time order"
                } else {
                    "the largest first"
                }
            ),
        }
    } else {
        // Fewer than the cap were taken where some of those with the most
        // rows can't be written as a literal exactly (`group::exact`):
        // they're "Other"'s, with every value past the read's.
        let taken = match shown {
            0 => String::new(),
            n if n == ACROSS_CAP as u64 => {
                format!("The {ACROSS_CAP} with the most rows become columns")
            }
            1 => "Of those with the most rows, the 1 a filter can name exactly becomes a column"
                .to_owned(),
            n => format!(
                "Of those with the most rows, the {} a filter can name exactly become columns",
                format_count(n)
            ),
        };
        if shown == 0 {
            format!(
                "{has}. No filter can name those with the most rows exactly, so every value is in one column, \"{OTHER_LABEL}\"{}.",
                if nulls {
                    ", beside the nulls' column"
                } else {
                    ""
                },
            )
        } else {
            format!(
                "{has}. {taken}{}{}, and the other {} one column, \"{OTHER_LABEL}\".",
                if timed { ", in time order" } else { "" },
                if nulls { ", the nulls one more" } else { "" },
                format_count(rest),
            )
        }
    };
    SpreadLine {
        text,
        over: rest > 0,
        reading: false,
        read: true,
        held: false,
    }
}

/// The line where the read isn't sent because a build runs or waits
/// (`Workbench::spread_values`): the press reads the values at its turn.
pub fn spread_held(name: &str) -> SpreadLine {
    SpreadLine {
        text: format!("{name}'s values are read when Pivot is pressed: another build is running."),
        over: false,
        reading: false,
        read: false,
        held: true,
    }
}

/// The line where reading the values would fetch past the line of a
/// remote file (`Workbench::spread_values`): nothing is read, and the
/// press's task asks first.
pub fn spread_asked(name: &str) -> SpreadLine {
    SpreadLine {
        text: format!(
            "{name}'s values are read when Pivot is pressed, which asks first: they're far into this remote file."
        ),
        over: false,
        reading: false,
        read: false,
        // Asked again, it would say the same: a pick or the filters ask.
        held: false,
    }
}

/// The line where the values' read failed: Pivot still reads them itself.
pub fn spread_unread(name: &str) -> SpreadLine {
    SpreadLine {
        text: format!("{name}'s values couldn't be read here; Pivot reads them again."),
        over: false,
        reading: false,
        read: false,
        held: false,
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
        assert_eq!(count.takes.len(), Kind::ALL.len());
        // A column's badge names the kind a function takes, a nested one's
        // among them, or the editor would offer it nothing.
        let flat = ["BIGINT", "VARCHAR", "TIMESTAMP", "BOOLEAN"];
        for data_type in flat.iter().chain(crate::nested::TYPES) {
            let column = ColumnInfo::new("x", *data_type);
            assert_eq!(
                crate::table::type_name(&column),
                super::kind_name(Kind::of(&column)),
                "{data_type}"
            );
        }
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

    fn taken(column: &ColumnInfo, period: Option<Period>, read: &ValuesRead) -> Across {
        let mut across = Across::new(column.name.clone(), period);
        across.take(read, column);
        across
    }

    fn read_of(values: &[(&str, u64)], nulls: u64, of: u64) -> ValuesRead {
        ValuesRead {
            values: values
                .iter()
                .map(|(text, rows)| ((*text).to_owned(), *rows))
                .collect(),
            nulls,
            of,
            groups: 1,
        }
    }

    #[test]
    fn the_pivot_fields_line_while_its_values_are_read() {
        let line = spread_reading("orbit", None);
        assert_eq!(line.text, "Reading orbit's values…");
        assert!(line.reading && !line.over);
        assert_eq!(
            spread_reading("orbit", Some(Distinct::Exact(9))).text,
            "orbit has 9 values…"
        );
        assert_eq!(
            spread_reading("flag", Some(Distinct::Exact(1))).text,
            "flag has 1 value…"
        );
        // At the cap nothing is "Other"; one past it, something is.
        assert!(!spread_reading("v", Some(Distinct::Exact(24))).over);
        let over = spread_reading("vehicle", Some(Distinct::Exact(402)));
        assert_eq!(over.text, "vehicle has 402 values: 24 columns and Other…");
        assert!(over.over && over.reading);
        // A sample's count is a floor, every value differing or not.
        assert_eq!(
            spread_reading("id", Some(Distinct::AtLeast(1_200))).text,
            "id has at least 1,200 values: 24 columns and Other…"
        );
        assert_eq!(
            spread_reading("id", Some(Distinct::AllUnique(990))).text,
            "id has at least 990 values: 24 columns and Other…"
        );
        assert_eq!(
            spread_reading("orbit", Some(Distinct::AtLeast(9))).text,
            "orbit has at least 9 values…"
        );
        // A profile of rows that hold none says nothing the read won't.
        assert_eq!(
            spread_reading("orbit", Some(Distinct::Exact(0))).text,
            "Reading orbit's values…"
        );
    }

    #[test]
    fn the_pivot_fields_line_says_the_columns_the_read_makes() {
        let orbit = ColumnInfo::new("orbit", "VARCHAR");
        // Pivot 2: nine values and NULLs, ten columns.
        let nine: Vec<(String, u64)> = (0..9).map(|at| (format!("o{at}"), 100 - at)).collect();
        let nine: Vec<(&str, u64)> = nine
            .iter()
            .map(|(text, rows)| (text.as_str(), *rows))
            .collect();
        let read = read_of(&nine, 3, 9);
        let line = spread_read("orbit", &taken(&orbit, None, &read), &read);
        assert_eq!(
            line.text,
            "orbit has 9 values and nulls in the rows in view: 10 columns, the largest first."
        );
        assert!(!line.over && !line.reading);
        let read = read_of(&nine, 0, 9);
        assert_eq!(
            spread_read("orbit", &taken(&orbit, None, &read), &read).text,
            "orbit has 9 values in the rows in view: 9 columns, the largest first."
        );
        let read = read_of(&[("LEO", 5)], 0, 1);
        assert_eq!(
            spread_read("orbit", &taken(&orbit, None, &read), &read).text,
            "orbit has 1 value in the rows in view: 1 column."
        );
        let read = read_of(&[], 4, 0);
        assert_eq!(
            spread_read("orbit", &taken(&orbit, None, &read), &read).text,
            "orbit has only nulls in the rows in view: 1 column."
        );
        let read = read_of(&[], 0, 0);
        assert_eq!(
            spread_read("orbit", &taken(&orbit, None, &read), &read).text,
            "orbit has no values in the rows in view: a pivot of it has no columns."
        );
    }

    #[test]
    fn the_pivot_fields_line_over_the_cap_says_what_becomes_other() {
        let vehicle = ColumnInfo::new("vehicle", "VARCHAR");
        // The read answers with twice the cap; Pivot 3's 402 values.
        let many: Vec<(String, u64)> = (0..48).map(|at| (format!("v{at:02}"), 500 - at)).collect();
        let many: Vec<(&str, u64)> = many
            .iter()
            .map(|(text, rows)| (text.as_str(), *rows))
            .collect();
        let read = read_of(&many, 0, 402);
        let line = spread_read("vehicle", &taken(&vehicle, None, &read), &read);
        assert_eq!(
            line.text,
            "vehicle has 402 values in the rows in view. The 24 with the most rows become columns, and the other 378 one column, \"Other\"."
        );
        assert!(line.over);
        let read = read_of(&many, 7, 402);
        assert_eq!(
            spread_read("vehicle", &taken(&vehicle, None, &read), &read).text,
            "vehicle has 402 values and nulls in the rows in view. The 24 with the most rows become columns, the nulls one more, and the other 378 one column, \"Other\"."
        );
        // A period's, by its name, in time order.
        let date = ColumnInfo::new("launch_date", "DATE");
        let years: Vec<(String, u64)> = (0..48)
            .map(|at| (format!("{}-01-01", 1960 + at), 900 - at))
            .collect();
        let years: Vec<(&str, u64)> = years
            .iter()
            .map(|(text, rows)| (text.as_str(), *rows))
            .collect();
        let read = read_of(&years, 0, 70);
        let name = crate::group::spread_name(&date, Some(Period::Year));
        assert_eq!(
            spread_read(&name, &taken(&date, Some(Period::Year), &read), &read).text,
            "launch_date (year) has 70 values in the rows in view. The 24 with the most rows become columns, in time order, and the other 46 one column, \"Other\"."
        );
        let read = read_of(&years[..3], 0, 3);
        assert_eq!(
            spread_read(&name, &taken(&date, Some(Period::Year), &read), &read).text,
            "launch_date (year) has 3 values in the rows in view: 3 columns, in time order."
        );
        let zoned = ColumnInfo::new("launch_time", "TIMESTAMP WITH TIME ZONE");
        assert_eq!(
            spread_reading(&crate::group::spread_name(&zoned, Some(Period::Hour)), None).text,
            "Reading launch_time (hour, UTC)'s values…"
        );
        // A value no literal equals exactly is "Other"'s, under the cap too.
        let wide = ColumnInfo::new("big", "DECIMAL(38,0)");
        let read = read_of(&[("12345678901234567890123", 4), ("7", 3), ("8", 2)], 0, 3);
        let line = spread_read("big", &taken(&wide, None, &read), &read);
        assert_eq!(
            line.text,
            "big has 3 values in the rows in view. Of those with the most rows, the 2 a filter can name exactly become columns, and the other 1 one column, \"Other\"."
        );
        assert!(line.over && line.read);
        // None of them: all are "Other"'s, and no "0 become columns".
        let read = read_of(
            &[
                ("12345678901234567890123", 4),
                ("12345678901234567890124", 3),
            ],
            2,
            2,
        );
        assert_eq!(
            spread_read("big", &taken(&wide, None, &read), &read).text,
            "big has 2 values and nulls in the rows in view. No filter can name those with the most rows exactly, so every value is in one column, \"Other\", beside the nulls' column."
        );
        // Held beside a build, or failed: asked again, so not the read's.
        assert!(!spread_held("orbit").read && !spread_unread("orbit").read);
        // Only the held one is asked again when the page draws no build: a
        // failed read is asked again only as the builds or DuckDB change.
        assert!(spread_held("orbit").held && !spread_unread("orbit").held);
        assert_eq!(
            spread_held("orbit").text,
            "orbit's values are read when Pivot is pressed: another build is running."
        );
        // Past the line of a remote file: nothing read, the press asks.
        let asked = spread_asked("orbit");
        assert!(!asked.read && !asked.held);
        assert_eq!(
            asked.text,
            "orbit's values are read when Pivot is pressed, which asks first: they're far into this remote file."
        );
        assert_eq!(
            EditorWords::of(None, "All rows").one_value,
            "A pivot takes one value."
        );
    }
}
