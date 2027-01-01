//! What an export's file holds that isn't as the view has it, said. A
//! workbook's is counted by what writes it (`super::xlsx`); the rest of this
//! is the values a JSONL export wrote as text: NaN and the infinities, which
//! JSON has no form for (`docs/DECISIONS.md`, "Scope", 2026-12-22, "How a
//! JSONL export says which values it wrote as text"). A `COPY` answers only
//! its rows, so they're counted by a read of their own over the view's rows
//! ([`count_sql`], [`Texts::read`]) and said in the log's entry
//! ([`Texts::lines`]) and the notice ([`Texts::notice`]). Pure: SQL written
//! and answers read, nothing run.
//!
//! **Counted before the write** (2026-12-22, "The values written as text are
//! counted before the write…"): the count takes a quarter of the write's
//! time at most, nested values included, nearly all of it the read itself, so no
//! cheaper form was found; a Stop during it leaves no file, and one that
//! fails is said ([`Texts::Uncounted`]) and never fails the export. **Not on
//! a remote file whose rows the export reads from it:** it would fetch the
//! same columns twice.

use seiza_duckdb::arrow::QueryResult;
use seiza_duckdb::sql::{column, count, quote_identifier, string_literal};

use super::xlsx::{self, Cells};
use super::{Column, jsonl};
use crate::nested::tree::{INFINITY, NAN, NEGATIVE_INFINITY};
use crate::nested::types::{self, Number, Type};

/// The most columns the log's entry names, a line each.
pub(super) const MOST_LINES: usize = 10;

/// One of the words.
struct Word {
    said: &'static str,
    /// Whether a number (`{}`) is it.
    test: &'static str,
    /// It in a `VARIANT`'s JSON, bare, as a regular expression.
    bare: &'static str,
}

/// The words, in the order they're said.
const WORDS: [Word; 3] = [
    Word {
        said: NAN,
        test: "isnan({})",
        bare: "NaN",
    },
    Word {
        said: INFINITY,
        test: "(isinf({}) AND {} > 0)",
        bare: "(?:^|[^-])Infinity",
    },
    Word {
        said: NEGATIVE_INFINITY,
        test: "(isinf({}) AND {} < 0)",
        bare: "-Infinity",
    },
];

/// A column with values written as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    /// Its header, a pivot's its label.
    pub column: String,
    /// How many values, those inside a nested value each counted.
    pub values: u64,
    /// The words they were written as.
    pub words: Vec<&'static str>,
}

/// What an export says of the values it wrote as text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Texts {
    /// Nothing: not a JSONL file, or no column of it can hold one.
    #[default]
    None,
    /// Counted: the columns that have some, in the view's order.
    Counted(Vec<Written>),
    /// Some column can hold one, and they weren't counted: the count was
    /// left out, failed, or was stopped.
    Uncounted,
    /// A workbook's: what its cells couldn't hold, counted as it was written
    /// (`super::xlsx::read`).
    Cells(Vec<Cells>),
}

/// Whether a value of `kind` can hold a float, at any depth, as a `VARIANT`
/// can. A map's key is text in JSON whatever it is, so it isn't one.
fn holds(kind: &Type) -> bool {
    match kind {
        Type::Number(Number::Float) | Type::Variant => true,
        Type::List(of) | Type::Map(of) => holds(of),
        Type::Object(fields) | Type::Union(fields) => fields.iter().any(|(_, kind)| holds(kind)),
        Type::Number(_) | Type::Boolean | Type::Text(_) | Type::Json => false,
    }
}

/// The columns that can hold one, each with its type read.
pub(super) fn holders(columns: &[Column]) -> Vec<(&Column, Type)> {
    columns
        .iter()
        .filter_map(|column| Some((column, types::read(&column.data_type)?.0)))
        .filter(|(_, kind)| holds(kind))
        .collect()
}

/// How many of `value`'s numbers are `word`, never NULL:
/// `value` an expression of type `kind`, `depth` the lists and maps it's in.
/// It walks the type as the line does (`jsonl::value_sql`).
fn held_sql(value: &str, kind: &Type, word: &Word, depth: usize) -> String {
    let each = |list: &str, of: &Type| {
        let item = jsonl::item(depth);
        let sum = if *of == Type::Number(Number::Float) {
            let is = word.test.replace("{}", &item);
            format!("len(list_filter({list}, lambda {item}: {is}))")
        } else {
            let held = held_sql(&item, of, word, depth + 1);
            format!("list_sum(list_transform({list}, lambda {item}: {held}))")
        };
        format!("coalesce({sum}, 0)")
    };
    let sum = |parts: Vec<String>| match parts.len() {
        0 => "0".to_owned(),
        _ => format!("({})", parts.join(" + ")),
    };
    match kind {
        Type::Number(Number::Float) => {
            format!(
                "CASE WHEN {} THEN 1 ELSE 0 END",
                word.test.replace("{}", value)
            )
        }
        Type::Variant => {
            let found = format!("len(regexp_extract_all(__tycho_part, '{}'))", word.bare);
            let found = jsonl::variant_parts(value, "0", &found);
            format!("coalesce(list_sum({found}), 0)")
        }
        Type::List(of) if holds(of) => each(value, of),
        Type::Map(of) if holds(of) => each(&format!("map_values({value})"), of),
        Type::Object(fields) => sum(fields
            .iter()
            .filter(|(_, kind)| holds(kind))
            .map(|(key, kind)| {
                let field = format!("struct_extract({value}, {})", string_literal(key));
                held_sql(&field, kind, word, depth)
            })
            .collect()),
        // A member the value doesn't hold is NULL.
        Type::Union(members) => sum(members
            .iter()
            .filter(|(_, kind)| holds(kind))
            .map(|(tag, kind)| {
                let member = format!("union_extract({value}, {})", string_literal(tag));
                held_sql(&member, kind, word, depth)
            })
            .collect()),
        Type::List(_)
        | Type::Map(_)
        | Type::Number(_)
        | Type::Boolean
        | Type::Text(_)
        | Type::Json => "0".into(),
    }
}

/// How many values of each column the export writes as each word: `whole`
/// the view's rows as its `COPY` reads them (`ViewRows::whole_sql`), so a
/// count and its file are of the same rows. None where no column can hold
/// one: nothing is counted, nor said.
pub fn count_sql(whole: &str, columns: &[Column]) -> Option<String> {
    let mut counts = Vec::new();
    for (at, (column, kind)) in holders(columns).iter().enumerate() {
        let value = quote_identifier(&column.sql);
        for (at_word, word) in WORDS.iter().enumerate() {
            let count = if *kind == Type::Number(Number::Float) {
                format!("count(*) FILTER ({})", word.test.replace("{}", &value))
            } else {
                let held = held_sql(&value, kind, word, 0);
                format!("coalesce(sum({held}), 0)::BIGINT")
            };
            counts.push(format!("{count} AS n{at}_{at_word}"));
        }
    }
    (!counts.is_empty()).then(|| format!("SELECT {} FROM ({whole})", counts.join(", ")))
}

impl Texts {
    /// Whether a column of `columns` can hold one: else nothing is counted
    /// of them, nor said.
    pub fn holding(columns: &[Column]) -> bool {
        !holders(columns).is_empty()
    }

    /// [`count_sql`]'s answer.
    pub fn read(result: &QueryResult, columns: &[Column]) -> Result<Self, String> {
        let mut written = Vec::new();
        for (at, (held, _)) in holders(columns).iter().enumerate() {
            let (mut values, mut words) = (0, Vec::new());
            for (word, Word { said, .. }) in WORDS.iter().enumerate() {
                let n = count(result, column(result, &format!("n{at}_{word}"))?)?;
                if n > 0 {
                    values += n;
                    words.push(*said);
                }
            }
            if values > 0 {
                written.push(Written {
                    column: held.label.clone(),
                    values,
                    words,
                });
            }
        }
        Ok(Self::Counted(written))
    }

    /// The log's entry's lines (Export 16 to 18): a column each, the first
    /// [`MOST_LINES`], then how many more.
    pub fn lines(&self) -> Vec<String> {
        match self {
            Self::None => Vec::new(),
            Self::Uncounted => vec![UNCOUNTED.into()],
            Self::Counted(written) => first_lines(written, Written::said),
            Self::Cells(cells) => first_lines(cells, Cells::said),
        }
    }

    /// The notice's sentence, after the file's: one column in full, several
    /// by the first and a count.
    pub fn notice(&self) -> Option<String> {
        match self {
            Self::None => None,
            Self::Uncounted => Some(UNCOUNTED.into()),
            Self::Cells(cells) => xlsx::notice(cells),
            Self::Counted(written) => {
                let (first, rest) = written.split_first()?;
                Some(match more(rest.len()) {
                    None => format!("{}.", first.said()),
                    Some(more) => format!(
                        "{} and {more} have values written as text.",
                        crate::command::said(&first.column)
                    ),
                })
            }
        }
    }
}

/// A line each of the first [`MOST_LINES`], then how many more.
fn first_lines<T>(columns: &[T], said: impl Fn(&T) -> String) -> Vec<String> {
    let mut lines: Vec<String> = columns.iter().take(MOST_LINES).map(said).collect();
    if let Some(more) = more(columns.len().saturating_sub(MOST_LINES)) {
        lines.push(format!("and {more}"));
    }
    lines
}

/// What's said where they weren't counted (Export 18).
const UNCOUNTED: &str = "Any NaN or infinity was written as text. They weren't counted.";

/// `count` more columns, said; none for none.
pub(super) fn more(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("1 more column".into()),
        _ => Some(format!(
            "{} more columns",
            crate::dataset::format_count(count as u64)
        )),
    }
}

impl Written {
    /// `"apogee_km": 51 values written as text (Infinity)`.
    fn said(&self) -> String {
        let values = if self.values == 1 {
            "1 value".to_owned()
        } else {
            format!("{} values", crate::dataset::format_count(self.values))
        };
        format!(
            "{}: {values} written as text ({})",
            crate::command::said(&self.column),
            self.words.join(", ")
        )
    }
}

#[cfg(test)]
mod tests;
