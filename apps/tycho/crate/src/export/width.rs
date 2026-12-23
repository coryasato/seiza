//! What a row of a Parquet export holds in DuckDB's memory as its writer
//! gathers a row group: its bytes, and the values its lists hold
//! (`crate::peak::Row`), which the export's reserve goes by
//! (`docs/DECISIONS.md`, "Scope", 2026-12-22, "A Parquet export's reserve…").
//! Neither the file's size nor its text says it: a list of 768 floats is 500
//! bytes a row compressed, 3 kB in memory, and 8 kB as text. Pure: SQL
//! written and its answer read, nothing run.

use std::ops::Range;

use seiza_duckdb::arrow::{QueryResult, Value};
use seiza_duckdb::sql::{added, column, quote_identifier, string_literal};

use super::{Column, jsonl};
use crate::nested::types::{self, Number, Text, Type};
use crate::peak::{self, Row};

/// A text's (or a list's) own bytes, before what it holds.
const HEADER: u64 = 16;

/// A value's bytes and, where it can hold a list, how many values its lists
/// hold, each an expression that is never NULL.
struct Held {
    bytes: String,
    items: Option<String>,
}

/// The type tree's walk (`jsonl::value_sql`'s).
struct Walk {
    /// A float's bytes: the tree doesn't tell a `FLOAT` from a `DOUBLE`, so
    /// 4 only where the column's type names no `DOUBLE`.
    float: u64,
}

impl Walk {
    /// The bytes of a value that is the same width whatever it holds.
    fn fixed(&self, kind: &Type) -> Option<u64> {
        match kind {
            Type::Boolean => Some(1),
            Type::Number(Number::Float) => Some(self.float),
            Type::Number(_) | Type::Text(Text::Time | Text::Zoned) => Some(8),
            Type::Text(Text::Bytes | Text::Other)
            | Type::Json
            | Type::List(_)
            | Type::Object(_)
            | Type::Union(_)
            | Type::Map(_) => None,
        }
    }

    /// `value`, an expression of type `kind`, `depth` the lists and maps
    /// it's in.
    fn held(&self, value: &str, kind: &Type, depth: usize) -> Held {
        if let Some(bytes) = self.fixed(kind) {
            return Held {
                bytes: bytes.to_string(),
                items: None,
            };
        }
        match kind {
            Type::List(of) => match self.fixed(of) {
                Some(bytes) => Held {
                    bytes: format!("{HEADER} + {bytes} * coalesce(len({value}), 0)"),
                    items: Some(format!("coalesce(len({value}), 0)")),
                },
                None => {
                    let item = jsonl::item(depth);
                    each(value, &item, 1, self.held(&item, of, depth + 1))
                }
            },
            // Its key and its value, each a value of its own.
            Type::Map(of) => {
                let item = jsonl::item(depth);
                let held = self.held(&format!("struct_extract({item}, 'value')"), of, depth + 1);
                let key = text(&format!("struct_extract({item}, 'key')"));
                let entry = Held {
                    bytes: format!("{key} + {}", held.bytes),
                    items: held.items,
                };
                each(&format!("map_entries({value})"), &item, 2, entry)
            }
            Type::Object(fields) => self.fields(value, "struct_extract", fields, depth),
            // A member the value doesn't hold is NULL.
            Type::Union(members) => self.fields(value, "union_extract", members, depth),
            Type::Text(Text::Bytes) => Held {
                bytes: blob(value),
                items: None,
            },
            _ => Held {
                bytes: text(value),
                items: None,
            },
        }
    }

    fn fields(&self, value: &str, extract: &str, of: &[(String, Type)], depth: usize) -> Held {
        let (bytes, items): (Vec<String>, Vec<Option<String>>) = of
            .iter()
            .map(|(key, kind)| {
                let field = format!("{extract}({value}, {})", string_literal(key));
                let held = self.held(&field, kind, depth);
                (held.bytes, held.items)
            })
            .unzip();
        let items: Vec<String> = items.into_iter().flatten().collect();
        Held {
            bytes: sum(&bytes),
            items: (!items.is_empty()).then(|| sum(&items)),
        }
    }
}

/// `terms` added up, in parentheses; 0 for none.
fn sum(terms: &[String]) -> String {
    match terms {
        [] => "0".to_owned(),
        terms => format!("({})", added(terms)),
    }
}

/// `value`'s text with its header.
fn text(value: &str) -> String {
    format!("{HEADER} + coalesce(strlen(CAST({value} AS VARCHAR)), 0)")
}

/// `value`'s bytes with their header: DuckDB's text of a blob writes most
/// of its bytes as four characters.
fn blob(value: &str) -> String {
    format!("{HEADER} + coalesce(octet_length({value}), 0)")
}

/// A list whose every `item` is `held`, `values` of them each.
fn each(list: &str, item: &str, values: u64, held: Held) -> Held {
    let of =
        |sql: &str| format!("coalesce(list_sum(list_transform({list}, lambda {item}: {sql})), 0)");
    let count = format!("{values} * coalesce(len({list}), 0)");
    Held {
        bytes: format!("{HEADER} + {}", of(&held.bytes)),
        items: Some(match held.items {
            Some(items) => format!("{count} + {}", of(&items)),
            None => count,
        }),
    }
}

/// What a value of `column` holds.
fn column_held(column: &Column) -> Held {
    let value = quote_identifier(&column.sql);
    match types::read(&column.data_type) {
        Some((kind @ (Type::List(_) | Type::Object(_) | Type::Union(_) | Type::Map(_)), _)) => {
            let float = if column.data_type.contains("DOUBLE") {
                8
            } else {
                4
            };
            Walk { float }.held(&value, &kind, 0)
        }
        Some((Type::Text(Text::Bytes), _)) => Held {
            bytes: blob(&value),
            items: None,
        },
        Some((Type::Json | Type::Text(Text::Other), _)) | None => Held {
            bytes: text(&value),
            items: None,
        },
        Some(_) => Held {
            bytes: peak::type_bytes(&column.data_type).to_string(),
            items: None,
        },
    }
}

/// How many places of a view its rows' width is read at, its first rows
/// one of them.
const PLACES: u64 = 8;

/// The rows a view of `rows` is read at past its first ones, for the width
/// of a row that its first rows don't have (a log whose texts grow, a sort
/// by a text): as many each, evenly spread, the last ones the view's last.
/// None where the first are all of them, and fewer where they'd overlap.
pub fn places(rows: u64) -> Vec<Range<u64>> {
    let each = super::SAMPLE_ROWS;
    let after = (rows.div_ceil(each)).min(PLACES).saturating_sub(1);
    (1..=after)
        .map(|place| {
            let start = (rows - each) / after * place;
            // The last ends the view.
            let start = if place == after { rows - each } else { start };
            start..start + each
        })
        .collect()
}

/// What [`super::SAMPLE_ROWS`] of the view's rows hold: their count (`n`),
/// their bytes (`bytes`), and their lists' values (`items`). `first`, those
/// rows, as `csv_sample_sql` takes it. Read by [`read`].
pub fn sample_sql(first: &str, columns: &[Column]) -> String {
    let (bytes, items): (Vec<String>, Vec<Option<String>>) = columns
        .iter()
        .map(column_held)
        .map(|held| (held.bytes, held.items))
        .unzip();
    let items: Vec<String> = items.into_iter().flatten().collect();
    format!(
        "SELECT count(*)::BIGINT AS n, coalesce(sum({}), 0)::BIGINT AS bytes, \
         coalesce(sum({}), 0)::BIGINT AS items FROM (SELECT * FROM ({first}) LIMIT {})",
        sum(&bytes),
        sum(&items),
        super::SAMPLE_ROWS
    )
}

/// What [`sample_sql`] answered, a row; none over no rows.
pub fn read(result: &QueryResult) -> Option<Row> {
    let read = |name: &str| match result.value(0, column(result, name).ok()?)? {
        Value::Int(n) => u64::try_from(n).ok(),
        Value::UInt(n) => Some(n),
        _ => None,
    };
    Row::of(read("bytes")?, read("items")?, read("n")?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(data_type: &str) -> (String, Option<String>) {
        let held = column_held(&Column {
            sql: "v".into(),
            label: "v".into(),
            data_type: data_type.into(),
            grouped: false,
        });
        (held.bytes, held.items)
    }

    #[test]
    fn a_flat_value_is_its_types_width_and_a_texts_its_length() {
        assert_eq!(held("DOUBLE"), ("8".into(), None));
        assert_eq!(held("DECIMAL(38,2)"), ("16".into(), None));
        assert_eq!(held("TIMESTAMP"), ("8".into(), None));
        for name in ["VARCHAR", "JSON"] {
            assert_eq!(
                held(name),
                (
                    "16 + coalesce(strlen(CAST(\"v\" AS VARCHAR)), 0)".into(),
                    None
                ),
                "{name}"
            );
        }
        // A blob's own bytes, not its text's, wherever it is.
        for name in ["BLOB", "BIT"] {
            let bytes = "16 + coalesce(octet_length(\"v\"), 0)".to_owned();
            assert_eq!(held(name), (bytes, None), "{name}");
            let (nested, _) = held(&format!("STRUCT(a {name})[]"));
            assert!(nested.contains("octet_length(struct_extract("), "{nested}");
            assert!(!nested.contains("strlen"), "{nested}");
        }
    }

    #[test]
    fn a_views_rows_are_read_across_it() {
        assert!(places(0).is_empty());
        assert!(places(2_048).is_empty());
        // Past them by a row: the last rows, over the first.
        assert_eq!((places(2_049).len(), &places(2_049)[0]), (1, &(1..2_049)));
        assert_eq!(places(6_144), [2_048..4_096, 4_096..6_144]);
        let far = places(150_000);
        assert_eq!(far.len(), 7);
        assert_eq!(far[0], 21_136..23_184);
        assert_eq!(far[6], 147_952..150_000);
        assert!(far.windows(2).all(|pair| pair[0].end <= pair[1].start));
    }

    #[test]
    fn a_list_of_numbers_is_counted_never_walked() {
        let list = |bytes| {
            (
                format!("16 + {bytes} * coalesce(len(\"v\"), 0)"),
                Some("coalesce(len(\"v\"), 0)".to_owned()),
            )
        };
        assert_eq!(held("FLOAT[]"), list(4));
        assert_eq!(held("FLOAT[768]"), list(4));
        assert_eq!(held("DOUBLE[]"), list(8));
        assert_eq!(held("BIGINT[]"), list(8));
        assert_eq!(held("BOOLEAN[]"), list(1));
    }

    #[test]
    fn every_nested_type_is_measured() {
        for name in crate::nested::TYPES {
            let (bytes, _) = held(name);
            assert!(!bytes.is_empty(), "{name}");
        }
        // A struct's own fields are no list's values; its lists' are.
        assert_eq!(held("STRUCT(a BIGINT, b DOUBLE)"), ("(8 + 8)".into(), None));
        let (_, items) = held("STRUCT(a BIGINT, b DOUBLE[])[]");
        assert_eq!(
            items.unwrap(),
            "1 * coalesce(len(\"v\"), 0) + coalesce(list_sum(list_transform(\"v\", \
             lambda __tycho_e0: (coalesce(len(struct_extract(__tycho_e0, 'b')), 0)))), 0)"
        );
    }
}
