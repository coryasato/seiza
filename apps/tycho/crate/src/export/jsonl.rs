//! A view's rows as JSONL: the text of each row's line, built by DuckDB
//! (`docs/DECISIONS.md`, "Scope", 2026-12-22; what was tried, the notes,
//! `docs/research/tycho-jsonl-export.md` at the repo root). Pure: SQL
//! written, nothing run.
//!
//! **DuckDB's own `FORMAT json` isn't used:** it respells floats and
//! decimals, and writes an infinity bare, which no strict reader takes. A
//! line is one flat `concat` ([`line_sql`]): each header as a constant, and
//! each value by its type ([`value_sql`]), in DuckDB's own digits. Never a
//! chain of `||`, which overflowed WebKit's stack at 36 columns.
//!
//! What a value is written as:
//!
//! - NULL as `null`, at every depth. **`concat` drops a NULL argument,** so
//!   every value's SQL answers text, never NULL.
//! - A number bare; a `DECIMAL(2,2)`'s `.10` with its zero; NaN and the
//!   infinities as `"NaN"`, `"Infinity"`, and `"-Infinity"`.
//! - A time in ISO 8601, a zoned one ending in `Z`: the engine has no ICU, so
//!   it prints every one at `+00` (a native check sets `TimeZone` to UTC to
//!   print the same). A date before year 1, which ISO has no usual form for,
//!   as DuckDB prints it.
//! - A list, a struct, a map, and a union as JSON, by the same rules; a map's
//!   key as DuckDB's text of it, as the Row tab's tree names it, but where
//!   a `VARIANT` is in it (its JSON there: `types::read`).
//! - A `JSON` column's value as its own text, so no number in it is respelled:
//!   its line breaks, which stand only between its values, made spaces. Text
//!   that isn't JSON, which a Parquet file's column may hold, as a string.
//! - A `VARIANT` as the JSON of what it holds: a number that is all of it in
//!   its own digits, one further in as `to_json` spells it, a decimal by a
//!   double's; NaN and the infinities as those words at any depth
//!   ([`variant_sql`]).
//! - Any other type, and one [`types::read`] doesn't read, as DuckDB's text
//!   of it, a string.

use std::ops::Range;

use seiza_duckdb::sql::{quote_identifier, string_literal};
use seiza_tall_table::{CellValue, TallTablePage};

use super::Column;
use crate::nested::tree::{INFINITY, NAN, NEGATIVE_INFINITY};
use crate::nested::types::{self, Number, Text, Type};

/// `COPY`'s options for lines written whole: a CSV of one column with
/// nothing added but each line's end. The delimiter can't stand in a line,
/// where a control character is written escaped.
pub const OPTIONS: &str = "FORMAT csv, HEADER false, QUOTE '', ESCAPE '', DELIMITER E'\\x01'";

/// A lambda's parameter at `depth`, a name no column is likely to have; the
/// parameter hides one that does.
pub(super) fn item(depth: usize) -> String {
    format!("__tycho_e{depth}")
}

/// The line of a row holding `columns`, an expression over their SQL names:
/// one object, each value under its header, in the order drawn.
pub fn line_sql(columns: &[Column]) -> String {
    let fields = columns.iter().map(|column| {
        let value = quote_identifier(&column.sql);
        let value = match types::read(&column.data_type) {
            Some((kind, _)) => value_sql(&value, &kind, 0),
            None => string_sql(&value),
        };
        (column.label.as_str(), value)
    });
    object_sql(fields)
}

/// `text` as a constant of a line.
fn constant(text: &str) -> String {
    string_literal(text)
}

/// `text` as JSON writes a string, its quotes among it.
pub fn quoted(text: &str) -> String {
    serde_json::Value::String(text.to_owned()).to_string()
}

/// An object of `fields`, each its key and its value's SQL.
fn object_sql<'a>(fields: impl Iterator<Item = (&'a str, String)>) -> String {
    let mut parts = Vec::new();
    for (key, value) in fields {
        let before = if parts.is_empty() { '{' } else { ',' };
        parts.push(constant(&format!("{before}{}:", quoted(key))));
        parts.push(value);
    }
    if parts.is_empty() {
        return constant("{}");
    }
    parts.push(constant("}"));
    format!("concat({})", parts.join(", "))
}

/// DuckDB's text of `value`, as a string.
fn string_sql(value: &str) -> String {
    format!("coalesce(CAST(to_json(CAST({value} AS VARCHAR)) AS VARCHAR), 'null')")
}

/// The text of `value`, a number that may be a decimal, with the zero
/// DuckDB leaves off a `DECIMAL(2,2)`'s `.10`.
fn pointed_sql(value: &str) -> String {
    format!("regexp_replace(CAST({value} AS VARCHAR), '^(-?)[.]', '\\10.')")
}

/// `value`, a number that may be NaN or infinite, `text` its text where it's
/// neither.
fn float_sql(value: &str, text: &str) -> String {
    // A NULL is neither finite, NaN, nor on a side of 0.
    format!(
        "CASE WHEN isfinite({value}) THEN {text} WHEN isnan({value}) THEN '\"{NAN}\"' \
         WHEN {value} > 0 THEN '\"{INFINITY}\"' WHEN {value} < 0 THEN '\"{NEGATIVE_INFINITY}\"' \
         ELSE 'null' END"
    )
}

/// `value`, a `VARIANT`, as its JSON. `to_json` spells a decimal by a
/// double's digits, and NaN and the infinities bare: a number is written
/// from its own text, and those words are quoted wherever they stand.
fn variant_sql(value: &str) -> String {
    let kind = format!("variant_typeof({value})");
    let text = format!("CAST({value} AS VARCHAR)");
    let json = format!("CAST(to_json({value}) AS VARCHAR)");
    let words = format!("{NAN}|{INFINITY}");
    let quoted = variant_parts(
        value,
        "__tycho_part",
        &format!("regexp_replace(__tycho_part, '-?(?:{words})', '\"\\0\"', 'g')"),
    );
    format!(
        "CASE WHEN starts_with({kind}, 'DECIMAL') THEN {} \
         WHEN {kind} IN ('DOUBLE', 'FLOAT') AND {text} NOT IN ('nan', '-nan', 'inf', '-inf') THEN {text} \
         WHEN regexp_matches({json}, '{words}') THEN array_to_string({quoted}, '') \
         ELSE coalesce({json}, 'null') END",
        pointed_sql(value)
    )
}

/// The JSON of `value`, a `VARIANT`, as a list of its parts in order: each
/// string in it, a key's too, `string` of it, and what stands between two,
/// `between` of it, both over `__tycho_part`. So a word is looked for where
/// it is a value, never in a text.
pub(super) fn variant_parts(value: &str, string: &str, between: &str) -> String {
    format!(
        "list_transform(regexp_extract_all(CAST(to_json({value}) AS VARCHAR), \
         '\"(?:[^\"\\\\]|\\\\.)*\"|[^\"]+'), \
         lambda __tycho_part: CASE WHEN starts_with(__tycho_part, '\"') THEN {string} ELSE {between} END)"
    )
}

/// `value`, an expression of type `kind`, as the text of its JSON, never
/// NULL; `depth` the lists and maps it is in.
fn value_sql(value: &str, kind: &Type, depth: usize) -> String {
    let text = format!("CAST({value} AS VARCHAR)");
    let or_null = |sql: String| format!("CASE WHEN {value} IS NULL THEN 'null' ELSE {sql} END");
    match kind {
        Type::Boolean | Type::Number(Number::Whole) => format!("coalesce({text}, 'null')"),
        Type::Number(Number::Pointed) => format!("coalesce({}, 'null')", pointed_sql(value)),
        // The zero isn't looked for: no float is written without one, and
        // the look takes half again as long as the write.
        Type::Number(Number::Float) => float_sql(value, &text),
        Type::Text(Text::Bytes | Text::Other) => string_sql(value),
        // `2024-03-05 12:34:56`; `0044-03-15 (BC) 10:00:00` as it is.
        Type::Text(time @ (Text::Time | Text::Zoned)) => {
            let iso = format!("replace({text}, ' ', 'T')");
            let iso = match time {
                Text::Zoned => format!("replace({iso}, '+00', 'Z')"),
                _ => iso,
            };
            format!(
                "coalesce('\"' || CASE WHEN contains({text}, '(') THEN {text} ELSE {iso} END || '\"', 'null')"
            )
        }
        Type::Json => format!(
            "CASE WHEN json_valid({text}) THEN replace(replace({text}, chr(10), ' '), chr(13), ' ') \
             ELSE {} END",
            string_sql(value)
        ),
        Type::Variant => variant_sql(value),
        Type::List(of) => {
            let item = item(depth);
            or_null(format!(
                "concat('[', array_to_string(list_transform({value}, lambda {item}: {}), ','), ']')",
                value_sql(&item, of, depth + 1)
            ))
        }
        Type::Map(of) => {
            let item = item(depth);
            let key = string_sql(&format!("struct_extract({item}, 'key')"));
            let held = value_sql(&format!("struct_extract({item}, 'value')"), of, depth + 1);
            or_null(format!(
                "concat('{{', array_to_string(list_transform(map_entries({value}), \
                 lambda {item}: concat({key}, ':', {held})), ','), '}}')"
            ))
        }
        Type::Object(fields) => or_null(object_sql(fields.iter().map(|(key, kind)| {
            let field = format!("struct_extract({value}, {})", string_literal(key));
            (key.as_str(), value_sql(&field, kind, depth))
        }))),
        Type::Union(members) => {
            let arms: Vec<String> = members
                .iter()
                .map(|(tag, kind)| {
                    let name = string_literal(tag);
                    let member = format!("union_extract({value}, {name})");
                    let member = value_sql(&member, kind, depth);
                    let member = object_sql(std::iter::once((tag.as_str(), member)));
                    format!("WHEN {name} THEN {member}")
                })
                .collect();
            format!(
                "CASE CAST(union_tag({value}) AS VARCHAR) {} ELSE 'null' END",
                arms.join(" ")
            )
        }
    }
}

/// The lines of the view's first [`super::SAMPLE_ROWS`] rows, their bytes
/// counted, each with its line end: the writer's own lines, so no second
/// count of what it escapes. `first` as `csv_sample_sql` takes it, and read
/// as its answer is ([`super::Sample::read`]).
pub fn sample_sql(first: &str, columns: &[Column]) -> String {
    format!(
        "SELECT count(*)::BIGINT AS n, coalesce(sum(strlen(line) + 1), 0)::BIGINT AS bytes \
         FROM (SELECT {} AS line FROM (SELECT * FROM ({first}) LIMIT {}))",
        line_sql(columns),
        super::SAMPLE_ROWS
    )
}

/// How a column's cells, as a page holds them, are measured as JSON
/// ([`held`]).
enum Measure {
    /// A number or a boolean: its text, or a word in quotes.
    Bare,
    /// A string, by what [`quoted`] adds.
    Quoted,
    /// A `JSON` column's own text.
    Json,
    /// A list, a struct, a map, or a union, whose cell is DuckDB's text of
    /// it (`{'role': user}`): about its JSON's length, less or more this
    /// many bytes an item ([`an_item`]).
    Nested(i64),
}

impl Measure {
    fn of(data_type: &str) -> Self {
        match types::read(data_type) {
            Some((Type::Number(_) | Type::Boolean, _)) => Self::Bare,
            Some((Type::Json | Type::Variant, _)) => Self::Json,
            Some((Type::Text(_), _)) | None => Self::Quoted,
            Some((kind, _)) => Self::Nested(an_item(&kind)),
        }
    }

    /// The bytes of `text`, a cell's.
    fn bytes(&self, text: &str) -> u64 {
        match self {
            Self::Bare => match text {
                "NaN" | "nan" => NAN.len() as u64 + 2,
                "inf" => INFINITY.len() as u64 + 2,
                "-inf" => NEGATIVE_INFINITY.len() as u64 + 2,
                // `.10` is written `0.10`.
                text if text.starts_with('.') || text.starts_with("-.") => text.len() as u64 + 1,
                text => text.len() as u64,
            },
            Self::Quoted => 2 + escaped(text),
            Self::Json => text.len() as u64,
            Self::Nested(each) => {
                let items = text.matches(", ").count() as i64 + 1;
                // One comma fewer than its items.
                (escaped(text) as i64 + each * items + 1).max(2) as u64
            }
        }
    }
}

/// `text`'s bytes inside a JSON string: each character JSON escapes counted
/// as it's written.
fn escaped(text: &str) -> u64 {
    text.bytes()
        .map(|byte| match byte {
            b'"' | b'\\' | b'\n' | b'\r' | b'\t' | 0x08 | 0x0c => 2,
            0..0x20 => 6,
            _ => 1,
        })
        .sum()
}

/// The bytes a value of `kind` gains (or loses) an item, from DuckDB's text
/// to JSON: `[a, b]` to `["a","b"]`, `[1, 2]` to `[1,2]`, `{'k': v}` to
/// `{"k":"v"}`, `{k=v}` to `{"k":"v"}`. Of kinds that differ in one value the
/// most, and a comma inside a text counts as an item: over, never under.
fn an_item(kind: &Type) -> i64 {
    let leaf = |kind: &Type| match kind {
        Type::Number(_) | Type::Boolean => Some(0),
        Type::Text(_) => Some(2),
        Type::Json | Type::Variant => Some(0),
        Type::List(_) | Type::Object(_) | Type::Map(_) | Type::Union(_) => None,
    };
    // Each less the space after its comma (and a struct's, after its colon).
    match kind {
        Type::List(of) => leaf(of).map_or_else(|| an_item(of), |quotes| quotes - 1),
        Type::Object(fields) => fields
            .iter()
            .map(|(_, kind)| leaf(kind).map_or_else(|| an_item(kind), |quotes| quotes - 2))
            .max()
            .unwrap_or(0),
        Type::Map(of) => 1 + leaf(of).unwrap_or_else(|| an_item(of).max(0)),
        // `2` to `{"n":2}`: its member's name, quotes, colon, and braces.
        Type::Union(members) => members
            .iter()
            .map(|(tag, kind)| {
                tag.len() as i64 + 5 + leaf(kind).unwrap_or_else(|| an_item(kind).max(0))
            })
            .max()
            .unwrap_or(0),
        Type::Number(_) | Type::Boolean | Type::Text(_) | Type::Json | Type::Variant => 0,
    }
}

/// The lines of rows the table already holds, measured with no query as
/// `Sample::of_rows` measures a CSV's: `rows` each a page and its rows'
/// places in it, `columns` the shown columns and their places in a page.
/// A nested value of a type is measured from DuckDB's text of it, about its
/// JSON's length and rarely under. **None where a value was cut by the page**
/// ([`cut`]): an amount too low would let a file start that has no room.
pub fn held<P: TallTablePage>(
    rows: &[(&P, Range<usize>)],
    columns: &[(usize, Column)],
) -> Option<super::Sample> {
    if cut(rows, columns) {
        return None;
    }
    // The braces, each key with its colon, the commas, and the line's end.
    let keys: u64 = columns
        .iter()
        .map(|(_, column)| quoted(&column.label).len() as u64 + 1)
        .sum();
    let around = 3 + keys + columns.len().saturating_sub(1) as u64;
    let measures: Vec<(usize, Measure)> = columns
        .iter()
        .map(|(at, column)| (*at, Measure::of(&column.data_type)))
        .collect();
    let mut sample = super::Sample { rows: 0, bytes: 0 };
    for (page, places) in rows {
        for row in places.clone() {
            sample.rows += 1;
            sample.bytes += around;
            for (column, measure) in &measures {
                sample.bytes += match page.value(row, *column) {
                    None | Some(CellValue::Null) => 4,
                    Some(value) => measure.bytes(&value.to_string()),
                };
            }
        }
    }
    Some(sample)
}

/// Whether `rows`, as [`held`] takes them, hold a nested value the page cut
/// (`crate::nested::page_cut`), whose length isn't known.
pub fn cut<P: TallTablePage>(rows: &[(&P, Range<usize>)], columns: &[(usize, Column)]) -> bool {
    let nested: Vec<(usize, &str)> = columns
        .iter()
        .map(|(at, column)| (*at, column.data_type.as_str()))
        .filter(|(_, data_type)| crate::nested::nested(data_type))
        .collect();
    let is_cut = |page: &P, row: usize| {
        nested.iter().any(|&(column, data_type)| {
            // Its characters are counted only where its bytes could reach
            // the cut.
            matches!(page.value(row, column), Some(CellValue::Text(text))
                if text.len() >= crate::nested::PAGE_CHARS
                    && crate::nested::page_cut(data_type, text.chars().count()))
        })
    };
    !nested.is_empty()
        && rows
            .iter()
            .any(|(page, places)| places.clone().any(|row| is_cut(page, row)))
}

#[cfg(test)]
mod tests;
