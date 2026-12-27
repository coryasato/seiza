//! Small helpers for writing SQL and reading DuckDB's answers: string
//! literals, a column as DuckDB describes it, and typed reads of metadata
//! results.

use crate::arrow::{QueryResult, Value};

/// A column as DuckDB describes it (`DESCRIBE`, `sniff_csv`).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ColumnInfo {
    pub name: String,
    /// DuckDB's type name, e.g. `BIGINT`, `VARCHAR`, `DECIMAL(18,3)`.
    pub data_type: String,
}

impl ColumnInfo {
    pub fn new(name: impl Into<String>, data_type: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            data_type: data_type.into(),
        }
    }
}

/// The memory DuckDB holds and can't let go of, in bytes (one row,
/// `bytes`): what a host's budget counts. All of `duckdb_memory()` but the
/// external file cache, the bytes DuckDB keeps of the files it has read:
/// DuckDB evicts those when it needs the room, and they only grow as a
/// file is read (163 MiB after every column of a 1 GB Parquet file), so a
/// budget that counted them would fill up from reading alone
/// (`docs/DECISIONS.md`, "Table source").
pub const MEMORY_SQL: &str = "SELECT sum(memory_usage_bytes)::BIGINT AS bytes FROM duckdb_memory() WHERE tag <> 'EXTERNAL_FILE_CACHE'";

/// `text` as a SQL string literal.
pub fn string_literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// `name` as a SQL identifier (`"…"`, quotes doubled).
pub fn quote_identifier(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Whether DuckDB reads `a` and `b` as one column's name: it matches an
/// identifier, quoted or not, without regard to ASCII case alone (`"Count"`
/// is `count`; `"É"` and `"é"` are two). The one test of whether a name of
/// a file's is one a query gives its own column: a check that compares
/// exactly lets `Count` through as a name `count` reads.
pub fn same_name(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// Whether `name` starts with `prefix` as DuckDB matches names
/// ([`same_name`]).
pub fn name_starts(name: &str, prefix: &str) -> bool {
    name.get(..prefix.len())
        .is_some_and(|head| same_name(head, prefix))
}

/// Whether `condition` holds for a row, as a value a Parquet scan can't
/// push down: `CASE WHEN … THEN true ELSE false END`, never NULL. Keep the
/// rows where it's true rather than writing `condition` in a `WHERE`: on
/// DuckDB-Wasm 1.32.0 a text comparison pushed into a Parquet scan ran about
/// 10× slower. On DuckDB 2.0 it doesn't; the form is right on both
/// (`docs/DECISIONS.md`, "Table source", 2026-11-27).
pub fn keep_case(condition: &str) -> String {
    format!("CASE WHEN {condition} THEN true ELSE false END")
}

/// How many parts [`union_all`] and [`added`] chain flat before they nest.
const FLAT_UNION: usize = 16;

/// `parts` (each a whole `SELECT`, the first naming the columns) as one
/// `UNION ALL`, in order. Up to [`FLAT_UNION`] parts are chained as written;
/// past that, runs of that many are joined as a balanced tree of subqueries,
/// so the statement's depth grows with the log of its parts. DuckDB parses
/// a chain as one level per part, and in WebKit a chain of 72 ran out of
/// stack ("Maximum call stack size exceeded"; Chromium, about 768), where a
/// tree of 2,048 read in both (`docs/DECISIONS.md`, "Engine and bridge",
/// 2026-12-09). On DuckDB 2.0 a chain of 2,000 read in WebKit; the tree stays. Empty for no parts.
pub fn union_all(parts: &[String]) -> String {
    balanced(parts, " UNION ALL ", "SELECT * FROM (")
}

/// `terms` added up, in order, nested as [`union_all`] nests a union: a
/// chain of `+` is one level a term too, and in WebKit 77 to 126 terms ran
/// out of stack (`docs/DECISIONS.md`, "Engine and bridge", 2026-12-09). Empty for
/// no terms.
pub fn added(terms: &[String]) -> String {
    balanced(terms, " + ", "(")
}

/// `parts` joined by `join` up to [`FLAT_UNION`] of them, and past that as a
/// balanced tree of runs, each side but a left run alone wrapped in `open`
/// and `)`: the right side always, so it never lengthens the chain before it.
fn balanced(parts: &[String], join: &str, open: &str) -> String {
    fn tree(runs: &[&[String]], join: &str, open: &str) -> String {
        match runs {
            [run] => run.join(join),
            runs => {
                let (left, right) = runs.split_at(runs.len().div_ceil(2));
                let left = match left {
                    [run] => run.join(join),
                    left => format!("{open}{})", tree(left, join, open)),
                };
                format!("{left}{join}{open}{})", tree(right, join, open))
            }
        }
    }
    if parts.len() <= FLAT_UNION {
        return parts.join(join);
    }
    let runs: Vec<&[String]> = parts.chunks(FLAT_UNION).collect();
    tree(&runs, join, open)
}

/// The index of `result`'s column named `name`.
pub fn column(result: &QueryResult, name: &str) -> Result<usize, String> {
    result
        .fields
        .iter()
        .position(|field| field.name == name)
        .ok_or_else(|| format!("metadata query has no `{name}` column"))
}

/// A text value of `result`.
pub fn text(result: &QueryResult, row: usize, column: usize) -> Result<String, String> {
    match result.value(row, column) {
        Some(Value::Str(text)) => Ok(text.to_owned()),
        other => Err(format!("expected text, got {other:?}")),
    }
}

/// A count in `result`'s first row: a non-negative integer, signed or not.
pub fn count(result: &QueryResult, column: usize) -> Result<u64, String> {
    match result.value(0, column) {
        Some(Value::Int(value)) if value >= 0 => Ok(value as u64),
        Some(Value::UInt(value)) => Ok(value),
        other => Err(format!("expected a count, got {other:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_double_quotes() {
        assert_eq!(string_literal("it's"), "'it''s'");
        assert_eq!(quote_identifier("a\"b"), "\"a\"\"b\"");
    }

    #[test]
    fn names_match_as_duckdb_matches_them() {
        assert!(same_name("Count", "count"));
        assert!(same_name("__SEIZA_ROW", "__seiza_row"));
        // DuckDB folds ASCII alone: `"É"` and `"é"` are two columns.
        assert!(!same_name("É", "é"));
        assert!(!same_name("count ", "count"));
        assert!(name_starts("__TYCHO_G0", "__tycho_g"));
        assert!(!name_starts("__tycho", "__tycho_g"));
        // A prefix that would end inside a character isn't met.
        assert!(!name_starts("__tychÉ", "__tych_"));
    }

    fn parts(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("SELECT {i}")).collect()
    }

    /// The deepest nesting of `sql`'s subqueries.
    fn depth(sql: &str) -> usize {
        let (mut at, mut most) = (0usize, 0);
        for c in sql.chars() {
            match c {
                '(' => {
                    at += 1;
                    most = most.max(at);
                }
                ')' => at -= 1,
                _ => {}
            }
        }
        most
    }

    #[test]
    fn many_terms_are_added_as_a_balanced_tree() {
        let terms: Vec<String> = (0..40).map(|i| format!("t{i}")).collect();
        assert_eq!(added(&terms[..3]), "t0 + t1 + t2");
        let sql = added(&terms);
        let chain = |run: std::ops::Range<usize>| terms[run].join(" + ");
        // Three runs: the left two nested, the right one wrapped.
        assert_eq!(
            sql,
            format!(
                "({} + ({})) + ({})",
                chain(0..16),
                chain(16..32),
                chain(32..40)
            )
        );
    }

    #[test]
    fn a_short_union_is_one_chain() {
        assert_eq!(union_all(&[]), "");
        assert_eq!(union_all(&parts(1)), "SELECT 0");
        assert_eq!(
            union_all(&parts(3)),
            "SELECT 0 UNION ALL SELECT 1 UNION ALL SELECT 2"
        );
        assert!(!union_all(&parts(FLAT_UNION)).contains('('));
    }

    #[test]
    fn a_long_union_is_a_balanced_tree_of_chains_in_order() {
        assert_eq!(
            union_all(&parts(FLAT_UNION + 1)),
            format!(
                "{} UNION ALL SELECT * FROM (SELECT 16)",
                union_all(&parts(FLAT_UNION))
            )
        );
        for n in [17, 33, 131, 1000, 4096] {
            let sql = union_all(&parts(n));
            // Every part once, in order.
            let order: Vec<usize> = sql
                .match_indices("SELECT ")
                .filter_map(|(at, _)| sql[at + 7..].split([' ', ')']).next()?.parse().ok())
                .collect();
            assert_eq!(order, (0..n).collect::<Vec<_>>(), "{n} parts");
            // No chain longer than a run, nested by the log of the runs (one
            // more: a right side of one run is wrapped too).
            assert!(
                sql.split(['(', ')'])
                    .all(|piece| piece.matches("UNION ALL").count() <= FLAT_UNION)
            );
            let runs = n.div_ceil(FLAT_UNION);
            assert!(
                depth(&sql) <= runs.next_power_of_two().ilog2() as usize + 1,
                "{n} parts nest {}",
                depth(&sql)
            );
        }
    }
}
