//! Which row of a sheet names its columns, and the names (`docs/DECISIONS.md`,
//! "Scope", 2026-12-30, "The header row is found by a rule of Tycho's…"; the
//! rule tried over 39 workbooks and 11 more shapes, `docs/research/tycho-excel.md`
//! at the repo root, "The header row").

use crate::cells::Value;

/// A row's cells, each with its column, in order.
pub type Row = Vec<(u32, Value)>;

/// How many of the first rows are looked at.
pub const LOOKED: u32 = 50;
/// How many rows under one say how full a row is.
pub const UNDER: usize = 20;
/// How full a row must be, of the median of those under it.
const FULL: f64 = 0.8;

fn filled(row: &Row) -> usize {
    row.iter().filter(|(_, value)| value.filled()).count()
}

/// The place in `rows` (the sheet's first ones that hold a cell, each with
/// its number from 0) of the row that names the columns; none where the
/// first row about as full as those under it is data.
pub fn find(rows: &[(u32, Row)]) -> Option<usize> {
    let rows: Vec<(usize, u32, &Row, usize)> = rows
        .iter()
        .enumerate()
        .map(|(at, (number, row))| (at, *number, row, filled(row)))
        .filter(|(.., filled)| *filled > 0)
        .collect();
    for (place, (at, number, row, own)) in rows.iter().enumerate() {
        if *number >= LOOKED {
            break;
        }
        let mut under: Vec<usize> = rows[place + 1..]
            .iter()
            .take(UNDER)
            .map(|(.., filled)| *filled)
            .collect();
        if under.is_empty() {
            // Nothing under it: names, or the one row of values.
            return names_columns(row).then_some(*at);
        }
        under.sort_unstable();
        let half = under.len() / 2;
        let median = if under.len() % 2 == 1 {
            under[half] as f64
        } else {
            (under[half - 1] + under[half]) as f64 / 2.0
        };
        if (*own as f64) < FULL * median {
            continue;
        }
        return names_columns(row).then_some(*at);
    }
    None
}

/// Whether `row` can be the columns' names: all text, or some of it, and the
/// rest years or dates that rise from left to right.
fn names_columns(row: &Row) -> bool {
    let mut text = false;
    let mut last: Option<String> = None;
    for (_, value) in row.iter().filter(|(_, value)| value.filled()) {
        let rising = match value {
            Value::Text(_) => {
                text = true;
                continue;
            }
            Value::Number(year) if year.fract() == 0.0 && (1900.0..2100.0).contains(year) => {
                format!("{year}")
            }
            Value::Date(day) => day.clone(),
            _ => return false,
        };
        if last.as_ref().is_some_and(|last| *last >= rising) {
            return false;
        }
        last = Some(rising);
    }
    text
}

/// Each column's name, given once: its header's text, or `column3` by its
/// place in the sheet, as DuckDB names a CSV's; one another has already
/// (DuckDB's names ignore ASCII case) takes `_1`, `_2`, and on.
#[derive(Default)]
pub struct Names {
    taken: std::collections::HashSet<String>,
}

impl Names {
    /// The name of column `column` (from 0), whose header is `header`.
    pub fn give(&mut self, column: u32, header: Option<&Value>) -> String {
        let mut text = String::new();
        if let Some(header) = header {
            header.write(&mut text);
        }
        // No SQL can name a NUL.
        text.retain(|c| c != '\0');
        if text.trim().is_empty() {
            text = format!("column{column}");
        }
        let mut name = text.clone();
        let mut n = 1;
        while !self.taken.insert(name.to_ascii_lowercase()) {
            name = format!("{text}_{n}");
            n += 1;
        }
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows as a sheet's are written here: cells apart by `|`, a number, a
    /// date (`2026-01`), or text; a blank row is none.
    fn sheet(lines: &[&str]) -> Vec<(u32, Row)> {
        let cell = |text: &str| match text.trim() {
            "" => Value::Empty,
            text if text.parse::<f64>().is_ok() => Value::Number(text.parse().unwrap()),
            text if text.len() == 7 && text.as_bytes()[4] == b'-' => {
                Value::Date(format!("{text}-01"))
            }
            text => Value::Text(text.into()),
        };
        lines
            .iter()
            .enumerate()
            .map(|(number, line)| {
                let row = line
                    .split('|')
                    .enumerate()
                    .map(|(x, text)| (x as u32, cell(text)));
                (
                    number as u32,
                    row.filter(|(_, value)| *value != Value::Empty).collect(),
                )
            })
            .filter(|(_, row): &(u32, Row)| !row.is_empty())
            .collect()
    }

    /// The sheet's row, from 1, that names the columns.
    fn row(lines: &[&str]) -> Option<u32> {
        let rows = sheet(lines);
        find(&rows).map(|at| rows[at].0 + 1)
    }

    /// The eleven shapes the rule was tried on beside the workbooks, and the
    /// one it misses: a table of text alone with no header.
    #[test]
    fn the_row_that_names_the_columns() {
        for (shape, lines, found) in [
            (
                "years across",
                &["region|2024|2025|2026", "North|1|2|3", "South|4|5|6"][..],
                Some(1),
            ),
            (
                "months across",
                &[
                    "region|2026-01|2026-02|2026-03",
                    "North|1|2|3",
                    "South|4|5|6",
                ],
                Some(1),
            ),
            (
                "a title, a year alone",
                &[
                    "Sales by region",
                    "2026",
                    "region|account|amount",
                    "North|Ada|1",
                    "South|Bo|2",
                ],
                Some(3),
            ),
            (
                "two lines of a name and its value",
                &[
                    "Report|Sales",
                    "Made|2026-12",
                    "",
                    "a|b|c|d",
                    "1|x|3|4",
                    "5|y|7|8",
                ],
                Some(4),
            ),
            (
                "one such line, then three columns",
                &["Report|Sales", "", "a|b|c", "1|x|3", "4|y|6", "7|z|9"],
                Some(3),
            ),
            (
                "data whose second column is a year",
                &["Ada|2019|10", "Bo|2021|20", "Cy|2020|30"],
                None,
            ),
            (
                "text alone, no header: its first row",
                &["Oslo|Norway", "Lima|Peru", "Rome|Italy"],
                Some(1),
            ),
            (
                "units under the header",
                &["mass|length", "kg|m", "1|2", "3|4"],
                Some(1),
            ),
            (
                "rows mostly empty",
                &["a|b|c|d|e", "1", "|2", "||3", "1|||4"],
                Some(1),
            ),
            ("one column", &["amount", "1", "2", "3"], Some(1)),
            (
                "a long note, then the table",
                &[
                    "Figures are in thousands.",
                    "",
                    "id|name|amount",
                    "1|one|10",
                    "2|two|20",
                ],
                Some(3),
            ),
        ] {
            assert_eq!(row(lines), found, "{shape}");
        }
    }

    #[test]
    fn a_row_of_data_first_is_no_header() {
        assert_eq!(row(&["1|one|10", "2|two|20"]), None);
        // Years that fall, or stay, aren't a header's.
        assert_eq!(row(&["a|2026|2025", "b|1|2"]), None);
        assert_eq!(row(&["a|2026|2026", "b|1|2"]), None);
        assert_eq!(row(&["a|1850|1851", "b|1|2"]), None);
        // Dates alone name nothing.
        assert_eq!(row(&["2026-01|2026-02", "1|2"]), None);
    }

    #[test]
    fn a_row_with_nothing_under_it_is_the_names_or_the_one_row() {
        assert_eq!(row(&["", "a|b"]), Some(2));
        assert_eq!(row(&["1|2"]), None);
        assert_eq!(row(&["Totals", "120|340|560"]), None);
        assert_eq!(row(&[]), None);
    }

    /// Four fifths of the rows under it is enough, less isn't.
    #[test]
    fn how_full_a_row_must_be() {
        let under = "1|2|3|4|5";
        assert_eq!(row(&["a|b|c|d", under, under]), Some(1));
        assert_eq!(row(&["a|b|c", under, under]), None);
        // The row itself isn't among those under it.
        assert_eq!(row(&["a|b|c", "1|2|3|4"]), None);
        // The median of an even count is between its two.
        assert_eq!(row(&["a|b", "1", "1|2|3|4"]), Some(1));
    }

    /// Rows of empty texts alone count for nothing, over the names or under.
    #[test]
    fn a_row_of_empty_texts_is_no_row() {
        let text = |text: &str| vec![(0, Value::Text(text.into()))];
        let rows = [(0, text("")), (1, text("")), (2, text("")), (3, text("a"))];
        assert_eq!(find(&rows), Some(3));
    }

    #[test]
    fn only_the_first_fifty_rows_are_looked_at() {
        let table = ["id|name|n", "1|one|2", "2|two|3"];
        let after = |blank: usize| {
            let mut lines = vec!["a note"];
            lines.extend(std::iter::repeat_n("", blank));
            lines.extend(table);
            row(&lines)
        };
        assert_eq!(after(48), Some(50));
        assert_eq!(after(49), None);
    }

    #[test]
    fn names_are_apart_as_duckdb_tells_them() {
        let mut names = Names::default();
        let mut give = |column: u32, text: &str| {
            let header = Value::Text(text.into());
            names.give(column, (!text.is_empty()).then_some(&header))
        };
        assert_eq!(give(0, "name"), "name");
        assert_eq!(give(1, "name"), "name_1");
        assert_eq!(give(2, "Name"), "Name_2");
        assert_eq!(give(3, ""), "column3");
        assert_eq!(give(4, "column5"), "column5");
        assert_eq!(give(5, "  "), "column5_1");
        assert_eq!(give(6, "a\0b"), "ab");
        let mut names = Names::default();
        assert_eq!(names.give(0, Some(&Value::Number(2025.0))), "2025");
        assert_eq!(
            names.give(1, Some(&Value::Date("2026-01-05".into()))),
            "2026-01-05"
        );
    }
}
