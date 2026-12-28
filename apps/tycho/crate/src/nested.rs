//! A nested value's text in its cell (`docs/DECISIONS.md`, "Scope",
//! 2026-12-20, "A JSON Lines file's nested value is kept as the file's own
//! JSON; every nested cell shows its text…"): a list, an array, a struct, a
//! map, a union, a shape, or a JSON value is read by a page as its text, cut where
//! the popover cuts any text ([`crate::row::MOST_CHARS`]), and one character
//! more, so a cut is known. A Parquet file's text is DuckDB's own
//! (`[{'role': user, …}]`), a `JSON` column's its JSON. The engine's reader
//! is unchanged: the page's SQL writes the text, Tycho's over the engine's
//! page SQL and in the view's reads of a filtered view's pages and a sort's
//! copy (`crate::view_rows::ViewRows::set_texts`), so the core's SQL and
//! the observatory's fixture don't change. Only the page is read so: a
//! filter, find, the profile, a pivot's spread, a grouping's key, and every
//! count of distinct values cast the whole value, never the page's cut
//! ([`key_sql`]), and an export reads the value itself. No sort reads one
//! ([`Shape::no_order`]).
//!
//! What the Row tab draws of a value is read apart from the page, whole:
//! [`tree`], over the type read by [`types`], a row's at a time ([`whole`]).

#[cfg(test)]
mod check;
pub mod tree;
pub mod types;
pub mod whole;

use seiza_duckdb::sql::{ColumnInfo, quote_identifier};

/// What a nested column's type says it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// A list or an array: `[]` or `[3]` at the type's end, whatever its
    /// items' type.
    List,
    /// A struct or a map. A struct whose fields have no names is a `TUPLE`
    /// (DuckDB 2.0's name for one, as a Parquet file an older DuckDB wrote
    /// can hold).
    Object,
    /// A union, whose values are each one of its members', or a `VARIANT`
    /// ([`variant`]), whose values are of any type.
    Union,
    /// A `GEOMETRY`: a point, a line, a polygon, …, shown as its text
    /// (`POINT (1 2)`). DuckDB before 2.0 read a GeoParquet file's as bytes.
    Geometry,
    /// `JSON`: a JSON Lines file's nested key, its JSON text, or one whose
    /// values mix kinds; its type doesn't say which.
    Json,
}

impl Shape {
    /// DuckDB's type `data_type`'s, none for a type that isn't nested.
    pub fn of(data_type: &str) -> Option<Self> {
        if data_type.ends_with(']') {
            Some(Self::List)
        } else if ["STRUCT(", "TUPLE(", "MAP("]
            .iter()
            .any(|start| data_type.starts_with(start))
        {
            Some(Self::Object)
        } else if data_type.starts_with("UNION(") || variant(data_type) {
            Some(Self::Union)
        // Its reference system in it, where the file names one:
        // `GEOMETRY('OGC:CRS84')`.
        } else if data_type == "GEOMETRY" || data_type.starts_with("GEOMETRY(") {
            Some(Self::Geometry)
        } else {
            (data_type == "JSON").then_some(Self::Json)
        }
    }

    /// Why a column of it has no sort, after its name (`docs/DECISIONS.md`,
    /// "Scope", 2026-12-21, "A nested column has no sort"): "tags holds
    /// lists: there's no order to sort them by".
    pub fn no_order(self) -> &'static str {
        match self {
            Self::List => "holds lists: there's no order to sort them by",
            Self::Object => "holds objects: there's no order to sort them by",
            Self::Union => "holds nested values: there's no order to sort them by",
            Self::Geometry => "holds shapes: there's no order to sort them by",
            Self::Json => "is kept as JSON: there's no order to sort it by",
        }
    }
}

/// Whether DuckDB's type `data_type` is a `VARIANT`, whose values each say
/// their own type: a cell shows DuckDB's text of one, as any nested value's,
/// and its tree and its JSON are read through `to_json`.
pub fn variant(data_type: &str) -> bool {
    data_type == "VARIANT"
}

/// Whether DuckDB's type `data_type` is nested ([`Shape::of`]).
pub fn nested(data_type: &str) -> bool {
    Shape::of(data_type).is_some()
}

/// The most characters of a nested value a page carries: the popover's
/// cap and one more, so a value cut there is known as cut.
pub const PAGE_CHARS: usize = crate::row::MOST_CHARS + 1;

/// Whether a nested value whose page text is `length` characters was cut
/// by the page ([`PAGE_CHARS`]): its whole length is then unknown, only
/// that it is past [`crate::row::MOST_CHARS`]. A value of exactly
/// [`PAGE_CHARS`] characters reads as cut too; nothing on the page can tell
/// it apart.
pub fn page_cut(data_type: &str, length: usize) -> bool {
    nested(data_type) && length >= PAGE_CHARS
}

/// "Keep rows with this value" or "Leave out" on a value the page cut,
/// in the notice: a filter of the start would match no row.
pub const KEEP_CUT: &str = "This value is longer than the 10,000 characters Tycho holds of it, so rows can't be kept or left out by it.";

/// A group's "Show rows" on a key the page cut, the menu's foot in place
/// of its item: the group's filter of the start would match no row.
pub const SHOW_CUT: &str = "This group's key is longer than the 10,000 characters Tycho holds of it, so its rows can't be shown from here.";

/// A copy from the table that held a value the page cut, in the notice
/// once it's written.
pub const COPY_CUT: &str = "Copied, with a value cut: Tycho holds the first 10,000 characters of a nested value, so a longer one is copied as its start.";

/// The most characters of a type's name shown or sent, its "…" among
/// them: `TIMESTAMP WITH TIME ZONE`, the longest flat type, whole, a wide
/// struct's name of thousands of characters cut (`docs/DECISIONS.md`,
/// "Scope", 2026-12-20, "A type's name is cut at 24 characters…").
pub const TYPE_CHARS: usize = 24;

/// DuckDB's type name as the page and the view state carry it: whole up
/// to [`TYPE_CHARS`], else its start and "…" in that many characters.
pub fn type_shown(data_type: &str) -> String {
    match data_type.char_indices().nth(TYPE_CHARS) {
        None => data_type.to_owned(),
        Some(_) => {
            let end = data_type
                .char_indices()
                .nth(TYPE_CHARS - 1)
                .map_or(data_type.len(), |(at, _)| at);
            format!("{}…", &data_type[..end])
        }
    }
}

/// `column` (an SQL expression) as the text a page carries of a nested
/// value: DuckDB's text of it, cut at [`PAGE_CHARS`].
pub fn text_sql(column: &str) -> String {
    format!("left(CAST({column} AS VARCHAR), {PAGE_CHARS})")
}

/// `operand`, a value of `column`, as what tells two of its values apart: an
/// interval's text (DuckDB calls `1 month` and `30 days` equal), a nested
/// value's whole text, never the page's cut (two long ones that start
/// alike are two), any other value itself. So a group holds the rows its
/// "Show rows" filters by that text, where DuckDB calls equal two values
/// that print differently (`[0.0]` and `[-0.0]`; `docs/DECISIONS.md`,
/// "Scope", 2026-12-21, "Nested values are grouped, counted, and told apart
/// by their whole text…").
pub fn key_sql(operand: &str, column: &ColumnInfo) -> String {
    if nested(&column.data_type) || column.data_type == "INTERVAL" {
        format!("CAST({operand} AS VARCHAR)")
    } else {
        operand.to_owned()
    }
}

/// The `REPLACE` a page's `SELECT *` writes its nested columns with, each
/// as its text under its own name ([`text_sql`]); none when no column is
/// nested, so such a file's pages read as they did.
pub fn replace(columns: &[ColumnInfo]) -> Option<String> {
    let texts: Vec<String> = columns
        .iter()
        .filter(|column| nested(&column.data_type))
        .map(|column| {
            let name = quote_identifier(&column.name);
            format!("{} AS {name}", text_sql(&name))
        })
        .collect();
    (!texts.is_empty()).then(|| format!("REPLACE ({})", texts.join(", ")))
}

/// A type of each nested kind, for each feature's test: lists and arrays,
/// a struct, a map, a union, and a JSON Lines file's `JSON`, a nested key's
/// or one's whose values mix kinds.
#[cfg(test)]
pub(crate) const TYPES: &[&str] = &[
    "VARCHAR[]",
    "FLOAT[768]",
    "STRUCT(\"role\" VARCHAR, content VARCHAR)[]",
    "STRUCT(a INTEGER, b DOUBLE[])",
    "MAP(BIGINT, VARCHAR)",
    "UNION(n INTEGER, s VARCHAR)",
    "VARIANT",
    "GEOMETRY('OGC:CRS84')",
    "JSON",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_types_by_duckdbs_names() {
        for data_type in [
            "INTEGER[]",
            "DOUBLE[]",
            "FLOAT[768]",
            "DECIMAL(18,3)[]",
            "TIMESTAMP[]",
            "TIMESTAMP WITH TIME ZONE[]",
            "VARCHAR[][]",
            "STRUCT(\"role\" VARCHAR, content VARCHAR)[]",
            "STRUCT(a INTEGER, b STRUCT(c VARCHAR))",
            "TUPLE(INTEGER, VARCHAR)",
            "MAP(VARCHAR, INTEGER)",
            "UNION(n INTEGER, s VARCHAR)",
            "VARIANT",
            "GEOMETRY",
            "GEOMETRY('OGC:CRS84')",
            "JSON",
        ] {
            assert!(nested(data_type), "{data_type}");
        }
        for data_type in [
            "VARCHAR",
            "INTEGER",
            "DECIMAL(18,3)",
            "TIMESTAMP",
            "TIMESTAMP WITH TIME ZONE",
            "DATE",
            "BLOB",
            "UUID",
            "BOOLEAN",
        ] {
            assert!(!nested(data_type), "{data_type}");
        }
    }

    #[test]
    fn a_nested_columns_sort_is_refused_by_what_its_type_holds() {
        for (data_type, why) in [
            (
                "STRUCT(a INTEGER)[]",
                "holds lists: there's no order to sort them by",
            ),
            (
                "FLOAT[768]",
                "holds lists: there's no order to sort them by",
            ),
            (
                "STRUCT(a INTEGER[])",
                "holds objects: there's no order to sort them by",
            ),
            (
                "MAP(VARCHAR, INTEGER)",
                "holds objects: there's no order to sort them by",
            ),
            (
                "UNION(n INTEGER, s VARCHAR)",
                "holds nested values: there's no order to sort them by",
            ),
            ("JSON", "is kept as JSON: there's no order to sort it by"),
        ] {
            assert_eq!(
                Shape::of(data_type).map(Shape::no_order),
                Some(why),
                "{data_type}"
            );
        }
        assert_eq!(Shape::of("VARCHAR"), None);
    }

    #[test]
    fn a_nested_value_is_told_apart_by_its_whole_text() {
        let whole = |data_type| key_sql("c0", &ColumnInfo::new("x", data_type));
        assert_eq!(whole("DOUBLE[]"), "CAST(c0 AS VARCHAR)");
        assert_eq!(whole("JSON"), "CAST(c0 AS VARCHAR)");
        // DuckDB calls `1 month` and `30 days` equal; their texts differ.
        assert_eq!(whole("INTERVAL"), "CAST(c0 AS VARCHAR)");
        // A UUID's and any flat type's: the value itself.
        for flat in ["VARCHAR", "UUID", "DOUBLE"] {
            assert_eq!(whole(flat), "c0", "{flat}");
        }
    }

    #[test]
    fn a_types_name_is_cut_past_the_longest_flat_one() {
        assert_eq!(
            type_shown("TIMESTAMP WITH TIME ZONE"),
            "TIMESTAMP WITH TIME ZONE"
        );
        assert_eq!(type_shown("DECIMAL(18,3)[]"), "DECIMAL(18,3)[]");
        let wide = type_shown("STRUCT(\"role\" VARCHAR, content VARCHAR)[]");
        assert_eq!(wide, "STRUCT(\"role\" VARCHAR, …");
        assert_eq!(wide.chars().count(), TYPE_CHARS);
        let keys: Vec<String> = (0..2000).map(|at| format!("k{at} INTEGER")).collect();
        let struct_ = format!("STRUCT({})", keys.join(", "));
        assert_eq!(type_shown(&struct_).chars().count(), TYPE_CHARS);
        // 25 characters is past it; a name in characters past ASCII is cut
        // by characters.
        assert_eq!(type_shown(&"x".repeat(25)), format!("{}…", "x".repeat(23)));
        assert_eq!(type_shown(&"é".repeat(30)), format!("{}…", "é".repeat(23)));
    }

    #[test]
    fn the_words_of_a_cut_name_its_length() {
        let most = crate::row::MOST_CHARS;
        let written = format!("{},{:03}", most / 1000, most % 1000);
        for words in [KEEP_CUT, SHOW_CUT, COPY_CUT] {
            assert!(words.contains(&format!("{written} characters")), "{words}");
        }
    }

    #[test]
    fn a_nested_value_at_the_pages_cut_is_cut() {
        assert!(page_cut("VARCHAR[]", PAGE_CHARS));
        assert!(!page_cut("VARCHAR[]", crate::row::MOST_CHARS));
        assert!(!page_cut("VARCHAR", PAGE_CHARS + 5));
        assert!(page_cut("JSON", PAGE_CHARS));
    }

    #[test]
    fn the_replace_names_each_nested_column_by_its_quoted_name() {
        let columns = [
            ColumnInfo::new("id", "BIGINT"),
            ColumnInfo::new("tags", "VARCHAR[]"),
            ColumnInfo::new("label", "VARCHAR"),
            ColumnInfo::new("my \"meta\"", "STRUCT(lang VARCHAR)"),
        ];
        assert_eq!(
            replace(&columns).as_deref(),
            Some(
                "REPLACE (left(CAST(\"tags\" AS VARCHAR), 10001) AS \"tags\", \
                 left(CAST(\"my \"\"meta\"\"\" AS VARCHAR), 10001) AS \"my \"\"meta\"\"\")"
            )
        );
    }

    #[test]
    fn a_file_with_no_nested_column_has_no_replace() {
        let columns = [
            ColumnInfo::new("id", "BIGINT"),
            ColumnInfo::new("when", "TIMESTAMP"),
        ];
        assert_eq!(replace(&columns), None);
        assert_eq!(replace(&[]), None);
    }
}
