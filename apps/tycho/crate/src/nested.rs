//! A nested value's text in its cell (`docs/DECISIONS.md`, "Scope",
//! 2026-12-20, "A JSON Lines file's nested value is kept as the file's own
//! JSON; every nested cell shows its text…"): a list, an array, a struct, a
//! map, a union, or a JSON value is read by a page as its text, cut where
//! the popover cuts any text ([`crate::row::MOST_CHARS`]), and one character
//! more, so a cut is known. A Parquet file's text is DuckDB's own
//! (`[{'role': user, …}]`), a `JSON` column's its JSON. The engine's reader
//! is unchanged: the page's SQL writes the text, Tycho's over the engine's
//! page SQL and in the view's reads of a filtered view's pages and a sort's
//! copy (`crate::view_rows::ViewRows::set_texts`), so the core's SQL and
//! the observatory's fixture don't change. Only the page is read so: a
//! filter, find, the profile, and a pivot's spread cast the whole value as
//! they cast any text kind DuckDB doesn't store as `VARCHAR`, and a sort, a
//! grouping's key, and an export read the value itself.

use seiza_duckdb::sql::{ColumnInfo, quote_identifier};

/// Whether DuckDB's type `data_type` is nested: a list or an array (`[]`,
/// `[3]` at its end, whatever its items' type), a struct, a map, a union,
/// or `JSON` (a JSON Lines file's nested key, its JSON text).
pub fn nested(data_type: &str) -> bool {
    data_type.ends_with(']')
        || ["STRUCT(", "MAP(", "UNION("]
            .iter()
            .any(|start| data_type.starts_with(start))
        || data_type == "JSON"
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
            "MAP(VARCHAR, INTEGER)",
            "UNION(n INTEGER, s VARCHAR)",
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
