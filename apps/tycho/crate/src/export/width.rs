//! What a row holds in DuckDB's memory. A Parquet export's, as its writer
//! gathers a row group: its bytes, and the values its lists hold
//! (`crate::peak::Row`), which the export's reserve goes by
//! (`docs/DECISIONS.md`, "Scope", 2026-12-22, "A Parquet export's reserve…").
//! And a sort's copy's ([`copied_sql`]), its reserve's ground (the same,
//! "A sort's reserve…").
//! Neither the file's size nor its text says it: a list of 768 floats is 500
//! bytes a row compressed, 3 kB in memory, and 8 kB as text. Pure: SQL
//! written and its answer read, nothing run.

use std::ops::Range;

use seiza_duckdb::arrow::{QueryResult, Value};
use seiza_duckdb::sql::{added, column, quote_identifier, string_literal};

use super::{Column, jsonl};
use crate::nested::types::{self, Number, Text, Type};
use crate::peak::{self, HEADER, Row};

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
    texts: Texts,
}

/// How a text's characters are counted.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Texts {
    /// Every one, past its header: as a Parquet file's writer keeps them.
    Whole,
    /// None of a text its header holds ([`INLINE`]): as a sort does.
    PastInline,
}

/// The longest text DuckDB holds in its header.
const INLINE: u64 = 12;

impl Walk {
    /// The bytes of a value that is the same width whatever it holds.
    fn fixed(&self, kind: &Type) -> Option<u64> {
        match kind {
            Type::Boolean => Some(1),
            Type::Number(Number::Float) => Some(self.float),
            Type::Number(_) | Type::Text(Text::Time | Text::Zoned) => Some(8),
            Type::Text(Text::Bytes | Text::Other)
            | Type::Json
            | Type::Variant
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
                let key = text(&format!("struct_extract({item}, 'key')"), self.texts);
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
                bytes: text(value, self.texts),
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
fn text(value: &str, texts: Texts) -> String {
    let length = format!("strlen(CAST({value} AS VARCHAR))");
    match texts {
        Texts::Whole => format!("{HEADER} + coalesce({length}, 0)"),
        Texts::PastInline => {
            format!("{HEADER} + CASE WHEN {length} > {INLINE} THEN {length} ELSE 0 END")
        }
    }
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
fn column_held(column: &Column, texts: Texts) -> Held {
    let value = quote_identifier(&column.sql);
    match types::read(&column.data_type) {
        Some((kind @ (Type::List(_) | Type::Object(_) | Type::Union(_) | Type::Map(_)), _)) => {
            let float = if column.data_type.contains("DOUBLE") {
                8
            } else {
                4
            };
            Walk { float, texts }.held(&value, &kind, 0)
        }
        Some((Type::Text(Text::Bytes), _)) => Held {
            bytes: blob(&value),
            items: None,
        },
        Some((Type::Json | Type::Variant | Type::Text(Text::Other), _)) | None => Held {
            bytes: text(&value, texts),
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
        .map(|column| column_held(column, Texts::Whole))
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

/// Whether `column`'s values each hold their own bytes, so a row's width
/// in a sort's copy has to be read ([`copied_sql`]).
pub fn varies(column: &Column) -> bool {
    peak::fixed_bytes(&column.data_type).is_none()
}

/// How many places of the rows a sort copies their width is read at.
const QUARTERS: u64 = 4;

/// The most of its rows a sort's width is read over, as a share: a fifth.
/// A filter's few rows can lie across the whole file, and all of them read
/// would be the copy's own read of it, twice.
const SHARE: u64 = 5;

/// The rows a sort's width is read at, of the `rows` it copies: as many in
/// the middle of each quarter (never its first ones alone, which can be its
/// narrowest), all of them where they're under four. Fewer places than an
/// export's, since every sort waits for them: a query over eight took 200 ms
/// of a 320 ms sort of GCAT.
pub fn quarters(rows: u64) -> Vec<Range<u64>> {
    let quarter = rows / QUARTERS;
    if quarter == 0 {
        return std::iter::once(0..rows).collect();
    }
    let each = (rows / (QUARTERS * SHARE)).clamp(1, super::SAMPLE_ROWS);
    (0..QUARTERS)
        .map(|place| {
            let start = quarter * place + (quarter - each) / 2;
            start..start + each
        })
        .collect()
}

/// What the rows at each of `places` (a relation each, of [`quarters`]) hold
/// of `columns`, those that vary ([`varies`]), in a sort's copy: a row a
/// place, its count (`n`), their bytes (`bytes`), and the sum of each one's
/// bytes squared (`squares`), which says how many of them hold it. Read by
/// [`copied`].
pub fn copied_sql(places: &[String], columns: &[Column]) -> String {
    let bytes: Vec<String> = columns
        .iter()
        .map(|column| column_held(column, Texts::PastInline).bytes)
        .collect();
    let bytes = sum(&bytes);
    let place = |rows: &String| {
        format!(
            "SELECT count(*)::BIGINT AS n, coalesce(sum(held), 0)::BIGINT AS bytes, \
             coalesce(sum(held * held), 0)::DOUBLE AS squares \
             FROM (SELECT ({bytes})::DOUBLE AS held FROM ({rows}))"
        )
    };
    let places: Vec<String> = places.iter().map(place).collect();
    places.join(" UNION ALL ")
}

/// What [`copied_sql`] answered, a row: the mean of its places, since a copy
/// holds every row. The widest of several counts as no more than twice the
/// next where a few of its rows hold it ([`Place::of_a_few`]): huge values
/// that fall in one would stand for a share of the rows they aren't, and
/// refuse a sort that fits. A place wide throughout counts whole: a quarter
/// of the rows are like it. None over no rows.
pub fn copied(result: &QueryResult) -> Option<u64> {
    let count = |row: usize, at: usize| match result.value(row, at)? {
        Value::Int(n) => u64::try_from(n).ok(),
        Value::UInt(n) => Some(n),
        _ => None,
    };
    let at = |name| column(result, name).ok();
    let (n, bytes, squares) = (at("n")?, at("bytes")?, at("squares")?);
    let places: Option<Vec<Place>> = (0..result.num_rows())
        .map(|row| {
            Some(Place {
                rows: count(row, n)?,
                bytes: count(row, bytes)?,
                squares: match result.value(row, squares)? {
                    Value::Float(squares) => squares,
                    _ => return None,
                },
            })
        })
        .collect();
    across(&places?)
}

/// What a place's rows hold ([`copied_sql`]).
#[derive(Debug, Clone, Copy)]
struct Place {
    rows: u64,
    bytes: u64,
    squares: f64,
}

impl Place {
    fn width(&self) -> u64 {
        self.bytes.div_ceil(self.rows)
    }

    /// Whether fewer than one in 20 of its rows hold nearly all its bytes:
    /// the sum squared over the sum of the squares is how many would, were
    /// they all as wide.
    fn of_a_few(&self) -> bool {
        let bytes = self.bytes as f64;
        bytes * bytes * 20.0 < self.squares * self.rows as f64
    }
}

/// [`copied`], of each place.
fn across(places: &[Place]) -> Option<u64> {
    let mut places: Vec<Place> = places.iter().copied().filter(|p| p.rows > 0).collect();
    places.sort_unstable_by_key(Place::width);
    let read: u64 = places.iter().map(|place| place.rows).sum();
    let mut bytes = places
        .iter()
        .fold(0, |sum: u64, place| sum.saturating_add(place.bytes));
    if let [.., next, widest] = &places[..]
        && widest.of_a_few()
    {
        let most = next.width().saturating_mul(2).saturating_mul(widest.rows);
        bytes = bytes - widest.bytes.min(bytes) + widest.bytes.min(most);
    }
    (read > 0).then(|| bytes.div_ceil(read))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use arrow::array::{ArrayRef, Float64Array, Int64Array, UInt64Array};

    use super::*;
    use crate::read::testing::result;

    fn held(data_type: &str) -> (String, Option<String>) {
        let held = column_held(&of(data_type), Texts::Whole);
        (held.bytes, held.items)
    }

    fn of(data_type: &str) -> Column {
        Column {
            sql: "v".into(),
            label: "v".into(),
            data_type: data_type.into(),
        }
    }

    #[test]
    fn a_sorts_copy_counts_no_text_its_header_holds() {
        let sql = copied_sql(&["A".into(), "B".into()], &[of("VARCHAR"), of("BIGINT[]")]);
        let place = |rows| {
            format!(
                "SELECT count(*)::BIGINT AS n, coalesce(sum(held), 0)::BIGINT AS bytes, \
                 coalesce(sum(held * held), 0)::DOUBLE AS squares FROM (SELECT ((16 + CASE WHEN \
                 strlen(CAST(\"v\" AS VARCHAR)) > 12 THEN strlen(CAST(\"v\" AS VARCHAR)) \
                 ELSE 0 END + 16 + 8 * coalesce(len(\"v\"), 0)))::DOUBLE AS held FROM ({rows}))"
            )
        };
        assert_eq!(sql, format!("{} UNION ALL {}", place("A"), place("B")));
        for (data_type, reads) in [
            ("VARCHAR", true),
            ("DOUBLE[]", true),
            ("BLOB", true),
            ("JSON", true),
            ("DOUBLE", false),
            ("DECIMAL(38,2)", false),
            ("DATE", false),
        ] {
            assert_eq!(varies(&of(data_type)), reads, "{data_type}");
        }
    }

    #[test]
    fn a_copys_row_is_the_mean_of_its_places() {
        // `wide` rows of `width` bytes among `rows` of 10.
        let place = |rows: u64, wide: u64, width: u64| Place {
            rows,
            bytes: (rows - wide) * 10 + wide * width,
            squares: ((rows - wide) * 100 + wide * width * width) as f64,
        };
        let narrow = place(2_048, 0, 0);
        assert_eq!(across(&[]), None);
        assert_eq!(across(&[place(0, 0, 0)]), None);
        // Half the file's rows wide: half as wide.
        let wide = place(2_048, 2_048, 1_000);
        assert_eq!(across(&[narrow, wide, narrow, wide]), Some(505));
        // One quarter of them, wide throughout or one row in ten: as read.
        assert_eq!(across(&[narrow, narrow, narrow, wide]), Some(258));
        let some = place(2_048, 205, 5_000);
        assert_eq!(across(&[some, narrow, narrow, narrow]), Some(135));
        // A few huge values in a place: twice the others at most.
        for huge in [1, 20] {
            let few = place(2_048, huge, 50_000_000);
            assert_eq!(across(&[narrow, narrow, few, narrow]), Some(13), "{huge}");
        }
        // A single place's is as it is.
        assert_eq!(across(&[place(3, 1, 50_000)]), Some(16_674));
    }

    #[test]
    fn a_sorts_rows_are_read_in_the_middle_of_each_quarter() {
        for few in [0, 3] {
            let places = quarters(few);
            assert_eq!((places.len(), &places[0]), (1, &(0..few)));
        }
        // A fifth of them at most, none over another.
        for (rows, each) in [
            (4, 1),
            (5_000, 250),
            (40_959, 2_047),
            (71_431, 2_048),
            (42_323_121, 2_048),
        ] {
            let places = quarters(rows);
            assert_eq!(places.len(), 4, "{rows}");
            assert!(places.iter().all(|place| place.end - place.start == each));
            assert!(places.windows(2).all(|pair| pair[0].end <= pair[1].start));
            assert!(places[3].end <= rows, "{rows}");
        }
        assert_eq!(quarters(100_000)[0], 11_476..13_524);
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

    #[test]
    fn a_map_and_a_union_are_walked_as_their_values() {
        // A map's entries, each its key's text and its value, two values an
        // entry.
        let key = "16 + coalesce(strlen(CAST(struct_extract(__tycho_e0, 'key') AS VARCHAR)), 0)";
        assert_eq!(
            held("MAP(VARCHAR, BIGINT)"),
            (
                format!(
                    "16 + coalesce(list_sum(list_transform(map_entries(\"v\"), \
                     lambda __tycho_e0: {key} + 8)), 0)"
                ),
                Some("2 * coalesce(len(map_entries(\"v\")), 0)".into())
            )
        );
        // A list a map holds, its items under the next depth's name.
        assert_eq!(
            held("MAP(VARCHAR, VARCHAR[])"),
            (
                format!(
                    "16 + coalesce(list_sum(list_transform(map_entries(\"v\"), \
                     lambda __tycho_e0: {key} + 16 + coalesce(list_sum(list_transform(\
                     struct_extract(__tycho_e0, 'value'), lambda __tycho_e1: \
                     16 + coalesce(strlen(CAST(__tycho_e1 AS VARCHAR)), 0))), 0))), 0)"
                ),
                Some(
                    "2 * coalesce(len(map_entries(\"v\")), 0) + coalesce(list_sum(\
                     list_transform(map_entries(\"v\"), lambda __tycho_e0: \
                     1 * coalesce(len(struct_extract(__tycho_e0, 'value')), 0))), 0)"
                        .into()
                )
            )
        );
        // A list of lists, the same.
        assert_eq!(
            held("VARCHAR[][]"),
            (
                "16 + coalesce(list_sum(list_transform(\"v\", lambda __tycho_e0: \
                 16 + coalesce(list_sum(list_transform(__tycho_e0, lambda __tycho_e1: \
                 16 + coalesce(strlen(CAST(__tycho_e1 AS VARCHAR)), 0))), 0))), 0)"
                    .into(),
                Some(
                    "1 * coalesce(len(\"v\"), 0) + coalesce(list_sum(list_transform(\"v\", \
                     lambda __tycho_e0: 1 * coalesce(len(__tycho_e0), 0))), 0)"
                        .into()
                )
            )
        );
        // A union's members added, the one it doesn't hold NULL: no list.
        assert_eq!(
            held("UNION(n BIGINT, s VARCHAR)"),
            (
                "(8 + 16 + coalesce(strlen(CAST(union_extract(\"v\", 's') AS VARCHAR)), 0))".into(),
                None
            )
        );
    }

    #[test]
    fn a_views_sample_adds_its_rows_bytes_and_their_lists_values() {
        assert_eq!(
            sample_sql("FIRST", &[of("BIGINT"), of("DOUBLE[]")]),
            "SELECT count(*)::BIGINT AS n, \
             coalesce(sum((8 + 16 + 8 * coalesce(len(\"v\"), 0))), 0)::BIGINT AS bytes, \
             coalesce(sum((coalesce(len(\"v\"), 0))), 0)::BIGINT AS items \
             FROM (SELECT * FROM (FIRST) LIMIT 2048)"
        );
        // No list among them: no values to add.
        assert_eq!(
            sample_sql("FIRST", &[of("BIGINT")]),
            "SELECT count(*)::BIGINT AS n, coalesce(sum((8)), 0)::BIGINT AS bytes, \
             coalesce(sum(0), 0)::BIGINT AS items FROM (SELECT * FROM (FIRST) LIMIT 2048)"
        );
    }

    fn ints(values: &[i64]) -> ArrayRef {
        Arc::new(Int64Array::from(values.to_vec()))
    }

    fn unsigned(values: &[u64]) -> ArrayRef {
        Arc::new(UInt64Array::from(values.to_vec()))
    }

    fn floats(values: &[f64]) -> ArrayRef {
        Arc::new(Float64Array::from(values.to_vec()))
    }

    #[test]
    fn a_samples_answer_is_a_row_of_it_rounded_up() {
        // 2,048 rows of 100,001 bytes and 4,097 values together.
        let answer = result(vec![
            ("n", ints(&[2_048])),
            ("bytes", ints(&[100_001])),
            ("items", unsigned(&[4_097])),
        ]);
        assert_eq!(
            read(&answer),
            Some(Row {
                bytes: 49,
                items: 3
            })
        );
        // No rows, a count below zero, a column missing, or one no count.
        for (n, bytes, items) in [
            (ints(&[0]), ints(&[0]), ints(&[0])),
            (ints(&[2]), ints(&[-1]), ints(&[0])),
            (ints(&[2]), floats(&[8.0]), ints(&[0])),
        ] {
            let answer = result(vec![("n", n), ("bytes", bytes), ("items", items)]);
            assert_eq!(read(&answer), None);
        }
        let answer = result(vec![("n", ints(&[2])), ("bytes", ints(&[8]))]);
        assert_eq!(read(&answer), None);
    }

    #[test]
    fn a_copys_answer_is_read_a_place_a_row() {
        // Two places of 2 rows: 10 bytes each in one, 30 each in the other.
        let answer = result(vec![
            ("n", ints(&[2, 2])),
            ("bytes", unsigned(&[20, 60])),
            ("squares", floats(&[200.0, 1_800.0])),
        ]);
        assert_eq!(copied(&answer), Some(20));
        // No rows in any place.
        let none = result(vec![
            ("n", ints(&[0, 0])),
            ("bytes", ints(&[0, 0])),
            ("squares", floats(&[0.0, 0.0])),
        ]);
        assert_eq!(copied(&none), None);
        // A count below zero, squares that are no float, or a column missing.
        for (n, bytes, squares) in [
            (ints(&[2, -2]), ints(&[20, 60]), floats(&[200.0, 1_800.0])),
            (
                ints(&[2, 2]),
                floats(&[20.0, 60.0]),
                floats(&[200.0, 1_800.0]),
            ),
            (ints(&[2, 2]), ints(&[20, 60]), ints(&[200, 1_800])),
        ] {
            let answer = result(vec![("n", n), ("bytes", bytes), ("squares", squares)]);
            assert_eq!(copied(&answer), None);
        }
        let answer = result(vec![("n", ints(&[2])), ("bytes", ints(&[20]))]);
        assert_eq!(copied(&answer), None);
    }

    #[test]
    fn a_place_with_no_rows_is_left_out_and_one_row_in_twenty_isnt_a_few() {
        let narrow = Place {
            rows: 20,
            bytes: 200,
            squares: 2_000.0,
        };
        let none = Place {
            rows: 0,
            bytes: 0,
            squares: 0.0,
        };
        assert_eq!(across(&[none, narrow]), Some(10));
        assert_eq!(across(&[narrow, none, narrow]), Some(10));
        // One row of 20 holds all 1,000 bytes: exactly one in 20, so the
        // place counts whole, (200 + 1,000) / 40.
        let one = Place {
            rows: 20,
            bytes: 1_000,
            squares: 1_000_000.0,
        };
        assert_eq!(across(&[narrow, one]), Some(30));
        // One row of 21 is fewer: twice the other's 10 a row, 420 for 21
        // rows, (200 + 420) / 41 rounded up.
        let few = Place { rows: 21, ..one };
        assert_eq!(across(&[narrow, few]), Some(16));
    }
}
