//! The column profile: what a column holds, read in stages that each
//! replace the last (`docs/DECISIONS.md`, "Scope", 2026-11-20 and
//! 2026-11-27).
//!
//! - **Stage 1, the footer:** a Parquet file's null counts and ranges, every
//!   column at once ([`footer_sql`]). It covers the whole file, so only an
//!   unfiltered view of a Parquet file shows it; a range missing a row
//!   group's end waits for the next stage.
//! - **Stage 2, a sample:** about [`SAMPLE_ROWS`] rows, every figure and the
//!   shape ([`sample_sql`]). A source of [`SMALL_ROWS`] or fewer skips it.
//! - **Stage 3, every row in view:** a number's or a timestamp's figures,
//!   then its bins over the finite range they found ([`exact_sql`],
//!   [`bins_sql`]); a text column's in one query, and a nested one's
//!   lengths or keys in one of its own (`nested`).
//!
//! The view's filters reach every query as a `CASE` projection the query
//! keeps the rows of, never a `WHERE`: DuckDB-Wasm pushes a text comparison
//! into a Parquet scan and runs it about 10× slower (the engine's
//! `sql::keep_case`, which the filters' index is written with too). Every
//! name is quoted by `quote_identifier` and every value written by
//! `filter::literal`, through the filters' SQL. Infinities and NaN are left
//! out of a number's figures and counted. Each query is sent in the engine's
//! background, so page reads go first (`Profiling`).

mod nested;

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::{Bounds, Pixels};
use seiza_duckdb::arrow::{QueryResult, Value};
use seiza_duckdb::sql::{ColumnInfo, keep_case, quote_identifier, string_literal, union_all};
use serde::Serialize;

use crate::filter::Kind;
pub use nested::{Keys, Lengths};

/// A source of this many rows or fewer is read whole after its footer: no
/// sample (GCAT whole answers in 60 ms; 4.7 M rows in 0.2–1.2 s).
pub const SMALL_ROWS: u64 = 2_000_000;

/// About how many rows a sample reads. On 42 M rows a sample costs the same
/// at 0.12% as at 0.47%: the row groups' setup dominates.
pub const SAMPLE_ROWS: u64 = 200_000;

/// A histogram's bins.
pub const BINS: usize = 20;

/// The most common values a text column's profile lists: the panel shows
/// a few, and the filter editor's checklist every value of a column with
/// at most this many (`crate::panel::PanelProfile::values`).
pub const TOP: usize = 20;

/// The most characters of one value Tycho reads back of a column's values
/// (the profile's top values, the catalog's `top`, a pivot's spread): each
/// is read as `left(v, VALUE_MOST + 1)` ([`value_cut_sql`]), so a cell of
/// a megabyte never crosses whole, and one that comes back longer than
/// this was cut ([`cut`]).
pub const VALUE_MOST: usize = 1_000;

/// `value`, a text expression, cut to one character past [`VALUE_MOST`].
pub fn value_cut_sql(value: &str) -> String {
    format!("left({value}, {})", VALUE_MOST + 1)
}

/// Whether `value`, read through [`value_cut_sql`], was cut: it isn't the
/// value, and no filter or literal may be written of it.
pub fn cut(value: &str) -> bool {
    value.chars().nth(VALUE_MOST).is_some()
}

/// `value` as it's shown: a cut one ends in "…".
pub fn shown_value(value: &str) -> String {
    match value.char_indices().nth(VALUE_MOST) {
        Some((at, _)) => format!("{}…", &value[..at]),
        None => value.to_owned(),
    }
}

/// Whether text `value` can't be told from another where a column's values
/// are listed: empty, or with white space at an end (`NY` and `NY `); or in
/// quotes of its own, as those are drawn.
pub fn odd(value: &str) -> bool {
    let edge = |char: Option<char>| char.is_none_or(char::is_whitespace);
    edge(value.chars().next())
        || edge(value.chars().next_back())
        || (value.len() > 1 && value.starts_with('"') && value.ends_with('"'))
}

/// `value` as a list of a text column's values draws it (a profile, the
/// filter's checklist, `top`'s answer, a grouping's keys, a pivot's
/// headers): an odd one ([`odd`]) in double quotes, a quote inside written
/// twice, as the command bar writes it (`docs/DECISIONS.md`, "Scope",
/// 2026-12-23).
pub fn listed(value: &str) -> std::borrow::Cow<'_, str> {
    if odd(value) {
        format!("\"{}\"", value.replace('"', "\"\"")).into()
    } else {
        value.into()
    }
}

/// `drawn` on one line: a line break as the table's `¶`.
pub fn one_line(drawn: &str) -> String {
    drawn.replace("\r\n", "¶").replace(['\n', '\r'], "¶")
}

/// The sample's seed, so a stage read twice reads the same rows.
const SEED: u32 = 42;

/// Where a profile reads its rows: the source, its row count, and the
/// view's filters as one condition.
#[derive(Debug, Clone, PartialEq)]
pub struct Scan {
    /// The source as a relation: a Parquet file's `read_parquet(…)`, or a
    /// CSV's tables as a subquery.
    from: String,
    /// The source's rows, before any filter.
    rows: u64,
    /// The filters, combined with `AND`; none keeps every row.
    condition: Option<String>,
    /// Whether it's a grouping's table, which holds a nested key as its
    /// text under the type it was grouped from.
    grouped: bool,
    /// The sample of a source kept in several tables, as a relation of its
    /// own, and its rows ([`Scan::sampled`]); none for one DuckDB samples.
    sample: Option<(String, u64)>,
    /// The source as `from` has it, each row's number beside it, and that
    /// number's column; none for one whose rows aren't numbered.
    numbered: Option<(String, &'static str)>,
    index: Index,
}

/// The view's own index, where a read of its rows takes it in place of the
/// condition ([`Scan::indexed`]). No part of what a scan reads, only of how,
/// so two scans that differ in it alone are equal: an index built again
/// under another name (`crate::recovery`) reads no profile again.
#[derive(Debug, Clone, Default)]
struct Index(Option<String>);

impl PartialEq for Index {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Scan {
    /// A registered Parquet file of `rows` rows, read as `name`.
    pub fn parquet(name: &str, rows: u64) -> Self {
        Self {
            from: format!("read_parquet({})", string_literal(name)),
            rows,
            condition: None,
            grouped: false,
            sample: None,
            numbered: Some((
                format!(
                    "read_parquet({}, file_row_number = true)",
                    string_literal(name)
                ),
                "file_row_number",
            )),
            index: Index::default(),
        }
    }

    /// A CSV's tables, `rows` rows numbered as `RowSource::numbered_sql`
    /// writes them.
    pub fn numbered(sql: &str, rows: u64) -> Self {
        let scan = Self::relation(sql, rows);
        Self {
            numbered: Some((scan.from.clone(), crate::view_rows::ROW)),
            ..scan
        }
    }

    /// A relation's rows, `rows` of them.
    pub fn relation(sql: &str, rows: u64) -> Self {
        Self {
            from: format!("({sql})"),
            rows,
            condition: None,
            grouped: false,
            sample: None,
            numbered: None,
            index: Index::default(),
        }
    }

    /// A grouping's table, as [`Scan::relation`] reads one: its nested keys
    /// are text.
    pub fn grouped(sql: &str, rows: u64) -> Self {
        Self {
            grouped: true,
            ..Self::relation(sql, rows)
        }
    }

    /// Its sample is `sql`'s `rows` rows ([`sample_windows`]), read in place
    /// of DuckDB's own: a `TABLESAMPLE` over a union of tables draws from
    /// each on its own, so a chunk could give none or most of the sample
    /// (`docs/DECISIONS.md`, "Scope", 2026-12-23).
    pub fn sampled(mut self, sql: &str, rows: u64) -> Self {
        self.sample = Some((format!("({sql})"), rows));
        self
    }

    /// The view's filters, as `filter::where_sql` writes them.
    pub fn filtered(mut self, condition: Option<String>) -> Self {
        self.condition = condition;
        self
    }

    /// Read by the view's own `index`
    /// (`ViewRows::kept_index`) in place of the condition, which still says
    /// what the rows are.
    pub fn indexed(mut self, index: Option<&str>) -> Self {
        self.index = Index(index.map(str::to_owned));
        self
    }

    /// Whether the view keeps every row.
    pub fn unfiltered(&self) -> bool {
        self.condition.is_none()
    }

    /// The sample's share of the source, in percent, or none when the
    /// source is small enough to read whole. Set from the rows, never a
    /// fixed share: DuckDB samples whole 2,048-row vectors, so 1% of a
    /// small file is often no rows.
    pub fn sample_percent(&self) -> Option<f64> {
        if self.rows <= SMALL_ROWS {
            return None;
        }
        if let Some((_, rows)) = &self.sample {
            return Some(*rows as f64 / self.rows as f64 * 100.0);
        }
        let percent = SAMPLE_ROWS as f64 / self.rows as f64 * 100.0;
        // Two significant figures, rounded up, at least 0.01%.
        let scale = 10f64.powi(1 - percent.log10().floor() as i32);
        Some(((percent * scale).ceil() / scale).max(0.01))
    }

    /// `column` as `v` and whether the filters keep its row as `k`, from
    /// the source sampled at `percent` if given. A `CASE`, never a `WHERE`
    /// on the source: see the module's note.
    fn rows_sql(&self, column: &str, percent: Option<f64>) -> String {
        let (whole, keep) = self.read();
        let from = match (percent, &self.sample) {
            (None, _) => whole.to_owned(),
            // Its windows' rows are numbered as the source's are.
            (Some(_), Some((sample, _))) => sample.clone(),
            (Some(percent), None) => {
                format!("{whole} TABLESAMPLE {percent}% (system, {SEED})")
            }
        };
        format!("SELECT {column} AS v, {keep} AS k FROM {from}")
    }

    /// `value` as `v` for every row in view: the source read whole, the
    /// filters' `CASE` kept to its true rows (none to keep unfiltered). The
    /// one way an exact query reads the rows in view, the catalog's too.
    pub(crate) fn kept(&self, value: &str) -> String {
        let inner = self.rows_sql(value, None);
        if self.unfiltered() {
            format!("SELECT v FROM ({inner})")
        } else {
            format!("SELECT v FROM ({inner}) WHERE k")
        }
    }

    /// Several values for every row in view, each an expression over the
    /// source and its alias, as [`Scan::kept`] reads one: a grouping's keys
    /// and the columns its summaries read (`crate::group`).
    pub(crate) fn kept_columns(&self, columns: &[(String, String)]) -> String {
        let list = columns
            .iter()
            .map(|(expression, alias)| format!("{expression} AS {alias}"))
            .collect::<Vec<_>>()
            .join(", ");
        let names = columns
            .iter()
            .map(|(_, alias)| alias.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let (from, keep) = self.read();
        let inner = format!("SELECT {list}, {keep} AS k FROM {from}");
        if self.unfiltered() {
            format!("SELECT {names} FROM ({inner})")
        } else {
            format!("SELECT {names} FROM ({inner}) WHERE k")
        }
    }

    /// The source, and whether a row of it is in view, as a value the scan
    /// can't push down: by the view's index where it has one to read, else
    /// by the condition.
    fn read(&self) -> (&str, String) {
        match (&self.condition, &self.index.0, &self.numbered) {
            (Some(_), Some(index), Some((from, row))) => {
                let keeps = crate::view_rows::index_keeps_sql(row, index);
                (from, keep_case(&keeps))
            }
            (Some(condition), ..) => (&self.from, keep_case(condition)),
            (None, ..) => (&self.from, "true".into()),
        }
    }
}

/// The rows of one of a sample's windows: one of DuckDB's vectors.
const WINDOW_ROWS: u64 = 2_048;

/// The windows of rows a sample of `rows` rows reads, in order: about
/// [`SAMPLE_ROWS`] in all, one window in each equal part of the rows, at a
/// place in it that moves from part to part (a fixed one would read the
/// same rows of a file that repeats at the parts' length), so every
/// stretch of the file weighs the same, however its tables fall. The same
/// every time.
pub fn sample_windows(rows: u64) -> Vec<std::ops::Range<u64>> {
    let parts = SAMPLE_ROWS.div_ceil(WINDOW_ROWS).min(rows);
    (0..parts)
        .map(|part| {
            let (from, to) = (part * rows / parts, (part + 1) * rows / parts);
            let free = (to - from).saturating_sub(WINDOW_ROWS);
            // The golden ratio's multiples fall evenly over a part.
            let place = (part as f64 * 0.618_033_988_749_895).fract();
            let start = from + (free as f64 * place) as u64;
            start..to.min(start + WINDOW_ROWS)
        })
        .collect()
}

/// How a profile reads a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Read {
    /// Figures, and bins over the finite range.
    Numeric { time: bool },
    /// Figures, and the most common values as text.
    Values,
    /// A list's lengths, an object's keys, or, for a `JSON` column of
    /// neither, the most common values (`nested`).
    Nested,
}

impl Read {
    fn of(column: &ColumnInfo) -> Self {
        match Kind::of(column) {
            Kind::Number => Self::Numeric { time: false },
            Kind::Time => Self::Numeric { time: true },
            Kind::Text | Kind::Boolean => Self::Values,
            Kind::Nested => Self::Nested,
        }
    }
}

/// `column`'s value as the profile reads it: a text kind DuckDB doesn't
/// store as `VARCHAR` (a UUID, a boolean) as the text the table shows.
fn value_sql(scan: &Scan, column: &ColumnInfo, read: Read) -> String {
    let name = quote_identifier(&column.name);
    match read {
        Read::Values if column.data_type != "VARCHAR" => format!("CAST({name} AS VARCHAR)"),
        Read::Nested => nested::value_sql(column, scan.grouped),
        Read::Numeric { time: true } => time_sql(name, column),
        _ => name,
    }
}

/// `operand`, a value of `column`, with a zoned time as its UTC
/// `TIMESTAMP`: `epoch` and `isfinite` of a `TIMESTAMPTZ` are the ICU
/// extension's, which DuckDB-Wasm doesn't have. Any other value as it is.
pub(crate) fn time_sql(operand: String, column: &ColumnInfo) -> String {
    if column.data_type == ZONED {
        format!("CAST({operand} AS TIMESTAMP)")
    } else {
        operand
    }
}

const ZONED: &str = "TIMESTAMP WITH TIME ZONE";

/// `end`, a figure that is one of `column`'s values, as the text DuckDB
/// writes of the column's type: a zoned time's, read as its UTC time
/// ([`time_sql`]), says so again.
fn text_sql(end: &str, zoned: bool) -> String {
    if zoned {
        format!("CAST({end} AS VARCHAR) || '+00'")
    } else {
        format!("CAST({end} AS VARCHAR)")
    }
}

/// `v` as a number to bin and to test for finite: a number as `DOUBLE`, a
/// date or a timestamp as its seconds since the epoch.
fn position(time: bool) -> &'static str {
    if time {
        "epoch(v)"
    } else {
        "CAST(v AS DOUBLE)"
    }
}

/// Whether `v` is a finite value: a date or a timestamp can be infinite too.
pub(crate) fn finite(time: bool) -> &'static str {
    if time {
        "v IS NOT NULL AND isfinite(v)"
    } else {
        "v IS NOT NULL AND isfinite(CAST(v AS DOUBLE))"
    }
}

/// The least, greatest, and middle of `column`'s finite values, as text.
fn figures_sql(finite: &str, column: &ColumnInfo) -> [String; 3] {
    ["min", "max", "median"].map(|function| {
        text_sql(
            &format!("{function}(v) FILTER ({finite})"),
            column.data_type == ZONED,
        )
    })
}

/// The mean of a number's finite values, as text; none for a time. By
/// `favg`, which carries what each addition of doubles lost: `avg` was off
/// from the 13th digit over 6,000 whole numbers near 2^63.
fn mean(time: bool, finite: &str) -> String {
    if time {
        "CAST(NULL AS VARCHAR)".into()
    } else {
        format!("CAST(favg(CAST(v AS DOUBLE)) FILTER ({finite}) AS VARCHAR)")
    }
}

/// A footer arm's row groups of one column: the metadata's rows the column
/// joined, none for a column it has no row for.
const ROW_GROUPS: &str = "count(m.path_in_schema)";

/// The most types whose columns' ranges the footer reads, each an arm, so
/// its arms stay well under the ~105 that ran WebKit out of stack.
const RANGE_ARMS: usize = 32;

/// Stage 1: every column's null count and, for a number or a time, its
/// range, from `file`'s footer (one row a column: `name`, `nulls`,
/// `nulls_known`, `lo`, `hi`, `range_known`). A row group that doesn't
/// record a figure leaves it unknown (GCAT's `apogee_km` has no maximum
/// where its values are infinite), and so does an infinite end, or a
/// column the footer has no row for (a nested one, whose rows are its
/// leaves'), which still answers a row.
///
/// One arm a type, not a column: a number's or a time's columns by their
/// type, which its range is cast to, and every other column in one arm.
/// Each arm reads the metadata's one `MATERIALIZED` copy, and in WebKit a
/// fresh page ran out of stack past about 105 arms that read it (Tycho's
/// `docs/DECISIONS.md`, "Scope", 2026-12-09), so the arms grow with the
/// file's types, and at most [`RANGE_ARMS`] of them read a range: a column
/// of a type past those (a file of many decimals' scales, say) has its null
/// count alone, its range left to the next stage. An arm lists its names
/// and joins the metadata to them, so a name with no row in it is a row of
/// its own, with nothing known.
pub fn footer_sql(file: &str, columns: &[ColumnInfo]) -> Option<String> {
    // The type a range is cast to, whether it's a time, and whether a zoned
    // one, which the footer writes in UTC (`time_sql`); none for no range.
    type Cast<'a> = Option<(&'a str, bool, bool)>;
    // The arms in the order their first column comes, each with its names.
    let mut arms: Vec<(Cast, Vec<&str>)> = Vec::new();
    for column in columns {
        let cast = match Read::of(column) {
            Read::Numeric { time } if column.data_type == ZONED => Some(("TIMESTAMP", time, true)),
            Read::Numeric { time } => Some((column.data_type.as_str(), time, false)),
            Read::Values | Read::Nested => None,
        }
        .filter(|cast| {
            arms.iter().any(|(arm, _)| *arm == Some(*cast))
                || arms.iter().filter(|(arm, _)| arm.is_some()).count() < RANGE_ARMS
        });
        match arms.iter_mut().find(|(arm, _)| *arm == cast) {
            Some((_, names)) => names.push(&column.name),
            None => arms.push((cast, vec![&column.name])),
        }
    }
    let arms: Vec<String> = arms
        .into_iter()
        .map(|(cast, names)| {
            let (lo, hi, known) = match cast {
                Some((data_type, time, zoned)) => {
                    let cast = |side: &str| format!("TRY_CAST({side} AS {data_type})");
                    // A writer records an infinite end as any other: such a
                    // range isn't the finite one the profile shows.
                    let finite = |end: &str| {
                        if time {
                            format!("isfinite({end})")
                        } else {
                            format!("isfinite(CAST({end} AS DOUBLE))")
                        }
                    };
                    let (lo, hi) = (
                        format!("min({})", cast("stats_min")),
                        format!("max({})", cast("stats_max")),
                    );
                    (
                        text_sql(&lo, zoned),
                        text_sql(&hi, zoned),
                        format!(
                            "{ROW_GROUPS} > 0 AND {ROW_GROUPS} = count({}) AND {ROW_GROUPS} = count({}) AND {} AND {}",
                            cast("stats_min"),
                            cast("stats_max"),
                            finite(&lo),
                            finite(&hi),
                        ),
                    )
                }
                None => (
                    "CAST(NULL AS VARCHAR)".into(),
                    "CAST(NULL AS VARCHAR)".into(),
                    "false".into(),
                ),
            };
            let names = names
                .iter()
                .map(|name| format!("({})", string_literal(name)))
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "SELECT c.name, CAST(sum(stats_null_count) AS BIGINT) AS nulls, \
                 {ROW_GROUPS} > 0 AND {ROW_GROUPS} = count(stats_null_count) AS nulls_known, {lo} AS lo, {hi} AS hi, \
                 {known} AS range_known FROM (VALUES {names}) AS c(name) \
                 LEFT JOIN m ON m.path_in_schema = c.name GROUP BY c.name"
            )
        })
        .collect();
    (!arms.is_empty()).then(|| {
        format!(
            "WITH m AS MATERIALIZED (SELECT path_in_schema, stats_min, stats_max, stats_null_count \
             FROM parquet_metadata({})) {}",
            string_literal(file),
            union_all(&arms)
        )
    })
}

/// Stage 2: `column`'s figures and shape from a sample of `percent` of the
/// source, in one query. A number's or a time's: 20 rows, one a bin (`n`,
/// `present`, `nonfinite`, `lo`, `hi`, `mean`, `median`, `distinct`, then
/// `bin` and `c`, then the bins' range as positions, `lo_at` and `hi_at`); a text column's: a row a common value (`n`, `present`,
/// `distinct`, `v`, `c`), or one with no value when there's none. The
/// sample is small, so it's held once and read twice.
pub fn sample_sql(scan: &Scan, column: &ColumnInfo, percent: f64) -> String {
    let read = Read::of(column);
    let rows = format!(
        "SELECT v FROM ({}) WHERE k",
        scan.rows_sql(&value_sql(scan, column, read), Some(percent))
    );
    match read {
        Read::Numeric { time } => {
            let (finite, position) = (finite(time), position(time));
            let [lo, hi, median] = figures_sql(finite, column);
            format!(
                "WITH s AS MATERIALIZED ({rows}), \
                 a AS (SELECT count(*) AS n, count(v) AS present, \
                 count(*) FILTER (v IS NOT NULL AND NOT ({finite})) AS nonfinite FROM s), \
                 b AS (SELECT {lo} AS lo, {hi} AS hi, {mean} AS mean, {median} AS median, \
                 count(DISTINCT v) FILTER ({finite}) AS distinct_values, \
                 min({position}) FILTER ({finite}) AS lo_at, max({position}) FILTER ({finite}) AS hi_at FROM s), \
                 h AS (SELECT {bin} AS bin, count(*) AS c FROM s, b WHERE {finite} GROUP BY bin) \
                 SELECT a.n, a.present, a.nonfinite, b.lo, b.hi, b.mean, b.median, b.distinct_values, \
                 CAST(g.bin AS INTEGER) AS bin, coalesce(h.c, 0) AS c, b.lo_at, b.hi_at \
                 FROM a, b, range({BINS}) AS g(bin) LEFT JOIN h ON h.bin = g.bin ORDER BY g.bin",
                mean = mean(time, finite),
                bin = bin_sql(position, "b.lo_at", "b.hi_at"),
            )
        }
        Read::Values => values_sql(&rows),
        Read::Nested => nested::profile_sql(column, scan.grouped, &rows),
    }
}

/// Stage 3: every row in view. A number's or a time's figures alone, one
/// row (`n`, `present`, `nonfinite`, `lo`, `hi`, `mean`, `median`,
/// `distinct`, `lo_at`, `hi_at`); its bins follow from [`bins_sql`] over
/// `lo_at` and `hi_at`. A text column's figures and common values, as
/// [`sample_sql`]'s.
pub fn exact_sql(scan: &Scan, column: &ColumnInfo) -> String {
    let read = Read::of(column);
    let rows = scan.kept(&value_sql(scan, column, read));
    match read {
        Read::Numeric { time } => {
            let (finite, position) = (finite(time), position(time));
            let [lo, hi, median] = figures_sql(finite, column);
            format!(
                "SELECT count(*) AS n, count(v) AS present, \
                 count(*) FILTER (v IS NOT NULL AND NOT ({finite})) AS nonfinite, \
                 {lo} AS lo, {hi} AS hi, {mean} AS mean, {median} AS median, \
                 count(DISTINCT v) FILTER ({finite}) AS distinct_values, \
                 min({position}) FILTER ({finite}) AS lo_at, max({position}) FILTER ({finite}) AS hi_at \
                 FROM ({rows})",
                mean = mean(time, finite),
            )
        }
        Read::Values => values_sql(&rows),
        Read::Nested => nested::profile_sql(column, scan.grouped, &rows),
    }
}

/// Whether every row's stage of `column` reads it twice: its figures,
/// then its bins ([`bins_sql`], a number's or a time's), where a text or a
/// nested column's reads it once. What a remote file's figure of the stage counts.
pub fn reads_bins(column: &ColumnInfo) -> bool {
    matches!(Read::of(column), Read::Numeric { .. })
}

/// Stage 3's bins for a number or a time, over the finite range
/// [`exact_sql`] found (`lo_at` to `hi_at`): a row a bin with rows
/// (`bin`, `c`). None for a text column.
pub fn bins_sql(scan: &Scan, column: &ColumnInfo, lo_at: f64, hi_at: f64) -> Option<String> {
    let Read::Numeric { time } = Read::of(column) else {
        return None;
    };
    let inner = scan.rows_sql(&value_sql(scan, column, Read::Numeric { time }), None);
    let keep = if scan.unfiltered() { "" } else { "k AND " };
    Some(format!(
        "SELECT {bin} AS bin, count(*) AS c FROM ({inner}) WHERE {keep}{finite} GROUP BY bin ORDER BY bin",
        bin = bin_sql(position(time), &number(lo_at), &number(hi_at)),
        finite = finite(time),
    ))
}

/// The bin of `position` over `lo` to `hi`: 0 to 19, the top value in the
/// last; every value in the first when the range is one value.
fn bin_sql(position: &str, lo: &str, hi: &str) -> String {
    format!(
        "CAST(least({last}, CASE WHEN {hi} = {lo} THEN 0 ELSE floor(({position} - {lo}) / ({hi} - {lo}) * {BINS}) END) AS INTEGER)",
        last = BINS - 1
    )
}

/// `value` as a SQL number: Rust's shortest form that reads back the same.
fn number(value: f64) -> String {
    format!("CAST({value:?} AS DOUBLE)")
}

/// A text column's figures and its most common values from `rows` (a
/// relation of `v`), grouped once, and how many of its values repeat
/// (`repeated`, the null group among them as `duplicates` counts it).
fn values_sql(rows: &str) -> String {
    format!(
        "WITH g AS MATERIALIZED (SELECT v, count(*) AS c FROM ({rows}) GROUP BY v), \
         a AS (SELECT CAST(coalesce(sum(c), 0) AS BIGINT) AS n, \
         CAST(coalesce(sum(c) FILTER (v IS NOT NULL), 0) AS BIGINT) AS present, count(v) AS distinct_values, \
         count(*) FILTER (c > 1) AS repeated FROM g), \
         t AS (SELECT v, c FROM g WHERE v IS NOT NULL ORDER BY c DESC, v LIMIT {TOP}) \
         SELECT a.n, a.present, a.distinct_values, {v}, t.c, a.repeated FROM a LEFT JOIN t ON true ORDER BY t.c DESC, t.v",
        v = value_cut_sql("t.v"),
    )
}

/// A stage of a profile, as its line says where it came from.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    /// The file's footer: the range and nulls, no shape.
    Footer,
    /// A sample of this share of the source, in percent.
    Sample(f64),
    /// Every row in view.
    Exact,
}

/// How many different values a column holds, as far as it's known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Distinct {
    /// Every row in view was read.
    Exact(u64),
    /// A sample's count: the column holds at least this many. A rare value
    /// can be missing from a sample, so even a small count is a floor.
    AtLeast(u64),
    /// Every value of a sample of this many differed (likely an ID).
    AllUnique(u64),
}

/// A column's shape.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    /// A number's or a time's rows in each of [`BINS`] bins, low to high,
    /// over the figures' range.
    Bins(Vec<u64>),
    /// A text column's most common values and their rows, most first.
    Top(Vec<(String, u64)>),
    /// A list's lengths.
    Lengths(Lengths),
    /// An object's first-level keys.
    Keys(Keys),
}

/// What a stage read of a column.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub stage: Stage,
    /// The rows it read: every row in view, a sample's, or the file's for
    /// the footer.
    pub rows: u64,
    /// Rows with no value.
    pub nulls: Option<u64>,
    /// Infinities and NaN, left out of every other figure.
    pub nonfinite: u64,
    /// The finite range, as DuckDB writes the column's type.
    pub lo: Option<String>,
    pub hi: Option<String>,
    pub mean: Option<String>,
    pub median: Option<String>,
    pub distinct: Option<Distinct>,
    /// A text or boolean column's values that appear in more than one row,
    /// null among them as `duplicates` groups it (the profile's lead to
    /// duplicates, `docs/DECISIONS.md`, "Scope", 2026-11-28): known only
    /// once every row in view is read, never from a sample.
    pub repeated: Option<u64>,
    pub shape: Option<Shape>,
    /// The stage the shape came from: a sample's bars stay while every
    /// row's figures are in and its bins are still being read.
    pub shape_stage: Option<Stage>,
    /// A number's or a time's bins' range, as positions (a number as a
    /// `DOUBLE`, a time as seconds since the epoch): bin `i` of [`BINS`]
    /// holds `lo + i·w` up to `lo + (i+1)·w`, the last its top too. Read
    /// with the shape, so the filter editor knows which bars a filter
    /// keeps (`crate::preview`).
    pub span: Option<(f64, f64)>,
}

/// Why a profile's answer couldn't be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable(pub(crate) String);

impl std::fmt::Display for Unreadable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the profile's answer isn't readable: {}", self.0)
    }
}

pub(crate) fn count(result: &QueryResult, row: usize, column: usize) -> Result<u64, Unreadable> {
    match result.value(row, column) {
        Some(Value::Int(n)) => u64::try_from(n).map_err(|_| Unreadable(format!("a count of {n}"))),
        Some(Value::UInt(n)) => Ok(n),
        other => Err(Unreadable(format!("a count read as {other:?}"))),
    }
}

pub(crate) fn text(result: &QueryResult, row: usize, column: usize) -> Option<String> {
    match result.value(row, column) {
        Some(Value::Str(text)) => Some(text.to_string()),
        _ => None,
    }
}

fn float(result: &QueryResult, row: usize, column: usize) -> Option<f64> {
    match result.value(row, column) {
        Some(Value::Float(value)) => Some(value),
        Some(Value::Int(value)) => Some(value as f64),
        _ => None,
    }
}

fn boolean(result: &QueryResult, row: usize, column: usize) -> bool {
    matches!(result.value(row, column), Some(Value::Bool(true)))
}

/// What the footer says of one column.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FooterColumn {
    pub nulls: Option<u64>,
    /// The range, when every row group records both ends.
    pub range: Option<(String, String)>,
}

/// [`footer_sql`]'s answer, by column name.
pub fn read_footer(result: &QueryResult) -> Result<HashMap<String, FooterColumn>, Unreadable> {
    (0..result.num_rows())
        .map(|row| {
            let name =
                text(result, row, 0).ok_or_else(|| Unreadable("a footer row's name".into()))?;
            // Known, but NULL: no count to give, never a failed answer.
            let nulls = boolean(result, row, 2)
                .then(|| count(result, row, 1).ok())
                .flatten();
            let range = boolean(result, row, 5)
                .then(|| Some((text(result, row, 3)?, text(result, row, 4)?)))
                .flatten();
            Ok((name, FooterColumn { nulls, range }))
        })
        .collect()
}

impl FooterColumn {
    /// The footer as a column's stage 1, read of `rows` rows.
    pub fn profile(&self, rows: u64) -> Profile {
        Profile {
            stage: Stage::Footer,
            rows,
            nulls: self.nulls,
            nonfinite: 0,
            lo: self.range.as_ref().map(|(lo, _)| lo.clone()),
            hi: self.range.as_ref().map(|(_, hi)| hi.clone()),
            mean: None,
            median: None,
            distinct: None,
            repeated: None,
            shape: None,
            shape_stage: None,
            span: None,
        }
    }
}

/// [`sample_sql`]'s answer, a sample of `percent` of the source.
pub fn read_sample(
    column: &ColumnInfo,
    percent: f64,
    result: &QueryResult,
) -> Result<Profile, Unreadable> {
    let mut profile = match Read::of(column) {
        Read::Numeric { .. } => read_numeric(result, Stage::Sample(percent))?,
        Read::Values => read_values(result, Stage::Sample(percent))?,
        Read::Nested => nested::read(result, Stage::Sample(percent))?,
    };
    // Exact for the sample, a floor for the column.
    profile.distinct = profile.distinct.map(|distinct| match distinct {
        Distinct::Exact(n) => {
            let present = profile.rows - profile.nulls.unwrap_or(0) - profile.nonfinite;
            if n > 1 && n == present {
                Distinct::AllUnique(n)
            } else {
                Distinct::AtLeast(n)
            }
        }
        other => other,
    });
    Ok(profile)
}

/// [`exact_sql`]'s answer, and for a number or a time the range to ask
/// [`bins_sql`] over (none when it has no finite value).
pub fn read_exact(
    column: &ColumnInfo,
    result: &QueryResult,
) -> Result<(Profile, Option<(f64, f64)>), Unreadable> {
    match Read::of(column) {
        Read::Numeric { .. } => {
            let profile = read_figures(result, 0, Stage::Exact)?;
            let range = float(result, 0, 8).zip(float(result, 0, 9));
            // Nothing to bin with no finite value: the shape is empty.
            let profile = if range.is_none() {
                Profile {
                    shape: Some(Shape::Bins(vec![0; BINS])),
                    shape_stage: Some(Stage::Exact),
                    span: None,
                    ..profile
                }
            } else {
                profile
            };
            Ok((profile, range))
        }
        Read::Values => Ok((read_values(result, Stage::Exact)?, None)),
        Read::Nested => Ok((nested::read(result, Stage::Exact)?, None)),
    }
}

/// [`bins_sql`]'s answer as the shape.
pub fn read_bins(result: &QueryResult) -> Result<Shape, Unreadable> {
    let mut bins = vec![0; BINS];
    for row in 0..result.num_rows() {
        let bin = count(result, row, 0)? as usize;
        let slot = bins
            .get_mut(bin)
            .ok_or_else(|| Unreadable(format!("bin {bin}")))?;
        *slot = count(result, row, 1)?;
    }
    Ok(Shape::Bins(bins))
}

/// A number's or a time's figures from row `row` (`n`, `present`,
/// `nonfinite`, `lo`, `hi`, `mean`, `median`, `distinct`).
fn read_figures(result: &QueryResult, row: usize, stage: Stage) -> Result<Profile, Unreadable> {
    if result.num_rows() <= row {
        return Err(Unreadable("no figures".into()));
    }
    let rows = count(result, row, 0)?;
    let present = count(result, row, 1)?;
    Ok(Profile {
        stage,
        rows,
        nulls: Some(rows - present),
        nonfinite: count(result, row, 2)?,
        lo: text(result, row, 3),
        hi: text(result, row, 4),
        mean: text(result, row, 5),
        median: text(result, row, 6),
        distinct: Some(Distinct::Exact(count(result, row, 7)?)),
        repeated: None,
        shape: None,
        shape_stage: None,
        span: None,
    })
}

/// [`sample_sql`]'s 20 rows for a number or a time.
fn read_numeric(result: &QueryResult, stage: Stage) -> Result<Profile, Unreadable> {
    let mut profile = read_figures(result, 0, stage)?;
    let mut bins = vec![0; BINS];
    for row in 0..result.num_rows() {
        let bin = count(result, row, 8)? as usize;
        let slot = bins
            .get_mut(bin)
            .ok_or_else(|| Unreadable(format!("bin {bin}")))?;
        *slot = count(result, row, 9)?;
    }
    profile.shape = Some(Shape::Bins(bins));
    profile.shape_stage = Some(stage);
    profile.span = float(result, 0, 10).zip(float(result, 0, 11));
    Ok(profile)
}

/// A text column's figures and common values (`n`, `present`, `distinct`,
/// `v`, `c`, `repeated`): a row a value, or one with none. A sample's
/// `repeated` is left unread: its counts can't say a value repeats.
fn read_values(result: &QueryResult, stage: Stage) -> Result<Profile, Unreadable> {
    if result.num_rows() == 0 {
        return Err(Unreadable("no figures".into()));
    }
    let rows = count(result, 0, 0)?;
    let present = count(result, 0, 1)?;
    let top = (0..result.num_rows())
        .filter_map(|row| {
            let value = text(result, row, 3)?;
            Some(count(result, row, 4).map(|c| (value, c)))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Profile {
        stage,
        rows,
        nulls: Some(rows - present),
        nonfinite: 0,
        lo: None,
        hi: None,
        mean: None,
        median: None,
        distinct: Some(Distinct::Exact(count(result, 0, 2)?)),
        repeated: match stage {
            Stage::Exact => Some(count(result, 0, 5)?),
            _ => None,
        },
        shape: Some(Shape::Top(top)),
        shape_stage: Some(stage),
        span: None,
    })
}

/// How long a change to the rows in view waits before the profile reads
/// them again, so a run of changes (an undo pressed again and again) reads
/// once.
pub const PAUSE_MS: f64 = 300.0;

/// How recently the table scrolled for a profile query out to be said to
/// wait for it: page reads go first. Any move of the table's view is a
/// scroll (a drag, a wheel, `jump`, a find step, the Row tab's Next): each
/// reads its pages first.
pub const SCROLL_MS: f64 = 500.0;

/// What a profile waits for, as its line says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Waiting {
    /// A CSV still loading: its rows aren't all in.
    Loading,
    /// The filters' index is being built, in the foreground.
    Filter,
    /// A sort's copy is being built, in the foreground.
    Sort,
    /// Find's count or its place is out, in the foreground.
    Find,
    /// Page reads go first, and the table is reading them.
    Scrolling,
}

impl Waiting {
    pub fn words(self) -> &'static str {
        match self {
            Self::Loading => "waiting for the file to finish loading",
            Self::Filter => "waiting for the filter to finish",
            Self::Sort => "waiting for the sort to finish",
            Self::Find => "waiting for find to finish",
            Self::Scrolling => "waiting for scrolling to settle",
        }
    }
}

/// What a column's profile was read of: the table, its source as the
/// profile names it, and the filters applied. A change to any of them
/// reads the column again.
#[derive(Debug, Clone, PartialEq)]
pub struct Key {
    pub table: u64,
    pub scan: Scan,
}

/// What reads next for a column.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Next {
    Sample(f64),
    Exact,
    Bins(f64, f64),
    Done,
}

impl Next {
    fn first(scan: &Scan) -> Self {
        scan.sample_percent().map_or(Self::Exact, Self::Sample)
    }
}

/// One column's profile, as far as it has been read.
struct Entry {
    key: Key,
    profile: Option<Profile>,
    next: Next,
    /// Not before this page time: the rows in view changed just now.
    after: f64,
    /// Its next query is out.
    out: bool,
    /// Why its last query failed, if it did: read again when its rows
    /// change or it's asked again after it was closed.
    failed: Option<String>,
    /// Its next stage, on a remote file past the line, waits for the
    /// visitor's press (`Profiling::set_fetch`): what it asks.
    asks: Option<crate::task::Asks>,
}

/// What the frame and the probe read of one column's profile.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileFacts {
    pub column: String,
    pub profile: Option<Profile>,
    /// Whether a later stage is still to come.
    pub reading: bool,
    /// What reads next, while `reading`: the stage's line names it.
    pub next: Option<Reading>,
    pub waiting: Option<Waiting>,
    pub failed: Option<String>,
    /// Its next stage waits for the visitor's press: what it would fetch
    /// of a remote file, and the press ([`Profiling::allow`]).
    pub asks: Option<crate::task::Asks>,
}

/// Whether a stage of a column's profile, of rows read under the key
/// given as text, may read a remote file now: its ask where the ledger
/// holds it (`crate::consent`; its words `crate::remote::ask`'s,
/// `Step::Sample` or `Step::Exact`), what reads it where granted (none
/// where the ledger asks with no words to draw: read, and the probe of
/// ungranted queries judges it). Set by the workbench while the view in
/// front reads a remote file.
/// A stage's answer ([`Fetch::stage`]): what reads it, or its ask.
pub type Granted = Result<Option<Rc<crate::consent::Read>>, crate::task::Asks>;

/// Asks the ledger for a stage of a column, of rows read under the key
/// given as text ([`Fetch`]).
pub type StageAsk = Rc<dyn Fn(Reading, &str, &str) -> Granted>;

#[derive(Clone)]
pub struct Fetch {
    pub stage: StageAsk,
    /// The footer's stage: the open's grant covers it
    /// (`crate::consent::Door::Footer`).
    pub footer: std::rc::Rc<dyn Fn() -> crate::consent::Read>,
}

/// What the panel's profiles are drawn from (`Profiling::panel_key`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelKey {
    revision: u64,
    loading: bool,
    foreground: Option<Waiting>,
    scrolling: bool,
    refused: bool,
}

/// What a profile reads next, as its line says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Reading {
    /// A sample.
    Sample,
    /// Every row in view's figures.
    Rows,
    /// Every row in view's bins, the figures in.
    Shape,
}

impl Next {
    fn reading(self) -> Option<Reading> {
        match self {
            Self::Sample(_) => Some(Reading::Sample),
            Self::Exact => Some(Reading::Rows),
            Self::Bins(..) => Some(Reading::Shape),
            Self::Done => None,
        }
    }
}

/// A query a profile sends: for a column, or the footer.
#[derive(Debug, Clone, PartialEq)]
pub struct Due {
    /// The column it reads, or none for the footer.
    pub column: Option<String>,
    pub key: Key,
    pub sql: String,
    /// What the ledger handed out for it on a remote file, held until it's
    /// answered (`crate::consent::Read`).
    pub granted: Option<Rc<crate::consent::Read>>,
}

/// The footer's figures of every column, and what they were read of.
struct Footer {
    key: Key,
    /// None until its answer is in (or if it couldn't be read).
    columns: Option<HashMap<String, FooterColumn>>,
    /// Its query is out.
    out: bool,
}

/// The profiles of the columns asked for (the panel's open column, the
/// filter editor's), each read in stages; and the footer's figures of every
/// column, for the column list's null shares. Which query is due and what
/// its answer means is here; sending them, in the engine's background, and
/// canceling them is the workbench's (`web`).
#[derive(Default)]
pub struct Profiling {
    /// The columns asked for, by name.
    asked: Vec<String>,
    entries: HashMap<String, Entry>,
    /// The footer's figures, for the table and the file they were read of.
    footer: Option<Footer>,
    /// When the table last scrolled, in page time.
    scrolled: Option<f64>,
    /// The shown table's vertical scrollbar last reported: the table, its
    /// rows, its track, and its thumb (`scrollbar`).
    thumb: Option<(u64, u64, Bounds<Pixels>, Bounds<Pixels>)>,
    /// Whether the source's rows are all in (a CSV still loading isn't).
    loading: bool,
    /// Whether the view in front keeps every row: the footer speaks for it
    /// only then.
    unfiltered: bool,
    /// The asked columns the file doesn't have.
    missing: Vec<String>,
    /// Why the filters applied can't be written as SQL, if they can't (a
    /// column retyped since): nothing is read until they can.
    refused: Option<String>,
    /// The workbench's own long foreground query in flight (the filters'
    /// index, a sort's copy, find's count), which a query out waits behind.
    foreground: Option<Waiting>,
    /// Something changed that the next sync has to see (an ask, an answer,
    /// a wait ended), whatever the rows in view.
    changed: bool,
    /// The rows in view the last sync read for: what a profile must have
    /// been read of to speak for a column's line (`lines`).
    key: Option<Key>,
    /// Counts what `due` and `answer` may have changed, so the bar's
    /// column lines are written again only then (`lines`).
    revision: u64,
    /// The shown table's SQL name for each column whose name here isn't
    /// it (a pivot's `c0` under its label, `crate::view::Controller`):
    /// what its queries name the column by. A label is never an identifier.
    sql_names: HashMap<String, String>,
    /// What a stage would fetch of a remote file, while the view in
    /// front reads one ([`Fetch`]).
    fetch: Option<Fetch>,
    #[cfg(target_family = "wasm")]
    outs: web::Outs,
}

impl Profiling {
    /// The shown view's columns as it names them and as its table does
    /// (`Controller::columns`, `Controller::sql_columns`), before a sync.
    pub fn set_sql_names(&mut self, named: &[ColumnInfo], sql: &[ColumnInfo]) {
        self.sql_names = named
            .iter()
            .zip(sql)
            .filter(|(named, sql)| named.name != sql.name)
            .map(|(named, sql)| (named.name.clone(), sql.name.clone()))
            .collect();
    }

    /// The columns to profile, by name. Another's query out is no longer
    /// out (the workbench cancels it, `Profiling::dropped`); what it read
    /// is kept.
    /// A column asked again after it was closed is read again if its last
    /// query failed.
    pub fn ask(&mut self, columns: Vec<String>) {
        let before = std::mem::replace(&mut self.asked, columns);
        self.changed = true;
        self.revision += 1;
        for (name, entry) in &mut self.entries {
            if !self.asked.contains(name) {
                entry.out = false;
            } else if !before.contains(name) {
                entry.failed = None;
            }
        }
    }

    /// While the view in front reads a remote file, what each stage would
    /// fetch: a stage past the line waits for [`Profiling::allow`]. None
    /// for any other source. Set before a sync, as what it reads changes.
    pub fn set_fetch(&mut self, fetch: Option<Fetch>) {
        self.fetch = fetch;
    }

    /// The visitor allowed `column`'s next stage, asked before it fetched
    /// (the ledger's ask answered): it's asked again, and read, at the
    /// next sync.
    pub fn allow(&mut self, column: &str) {
        if let Some(entry) = self.entries.get_mut(column)
            && entry.asks.take().is_some()
        {
            self.changed = true;
            self.revision += 1;
        }
    }

    /// What `column`'s next stage asks, while it waits for the press: the
    /// ask the panel draws.
    pub fn asks_of(&self, column: &str) -> Option<&crate::task::Asks> {
        self.entries.get(column)?.asks.as_ref()
    }

    /// The file the columns were asked of is closed or replaced: they
    /// aren't asked of the next (a column of the same name in another file
    /// isn't the one asked for). An ask made while the next opens is kept.
    pub fn forget(&mut self) {
        self.ask(Vec::new());
        // Nothing read of it speaks for the next file's lines.
        self.key = None;
        self.revision += 1;
    }

    /// The file was read again, its columns' types as they are now: the
    /// columns asked stay asked, and nothing read of them as they were
    /// speaks for them.
    pub fn reread(&mut self) {
        self.key = None;
        self.revision += 1;
    }

    pub fn asked(&self) -> &[String] {
        &self.asked
    }

    /// The shown table's vertical scrollbar, as it reported at page time
    /// `now` with the table's `rows`: a thumb moved at the same size on the
    /// same track of the same table with the same rows is a scroll; any
    /// other change (rows, a resize, another table) isn't. The rows are
    /// compared too: on a large table the thumb is at its least size, and a
    /// new row count moves it without resizing it.
    pub fn scrollbar(
        &mut self,
        table: u64,
        rows: u64,
        track: Bounds<Pixels>,
        thumb: Bounds<Pixels>,
        now: f64,
    ) {
        let moved = self
            .thumb
            .is_some_and(|(last_table, last_rows, last_track, last_thumb)| {
                last_table == table
                    && last_rows == rows
                    && last_track == track
                    && last_thumb.size == thumb.size
                    && last_thumb.origin != thumb.origin
            });
        self.thumb = Some((table, rows, track, thumb));
        if moved {
            self.scrolled(now);
        }
    }

    /// The table scrolled at page time `now`. Only a scroll that starts a
    /// wait (a query out, no scroll within `SCROLL_MS`) has the next sync
    /// do anything: it schedules the wait's end, and each end the next
    /// (`due`), so the frames of a scroll sync nothing.
    pub fn scrolled(&mut self, now: f64) {
        let starts = self.scrolled.is_none_or(|at| now - at >= SCROLL_MS)
            && self.entries.values().any(|entry| entry.out);
        self.scrolled = Some(now);
        self.changed |= starts;
    }

    /// The workbench's own long foreground query in flight, if any: one of
    /// `Waiting`'s `Filter`, `Sort`, or `Find`. Read by `facts`.
    pub fn set_foreground(&mut self, query: Option<Waiting>) {
        self.foreground = query;
    }

    /// What `table`'s rows are read of: `scan` kept to the filters'
    /// `condition`. If the filters can't be written (a column retyped
    /// since), which rows are in view isn't known: nothing is read, what's
    /// out is canceled, and each asked column says why (`due`, `facts`)
    /// until they can.
    pub fn key_of(
        &mut self,
        table: u64,
        scan: Scan,
        condition: Result<Option<String>, String>,
    ) -> Key {
        let condition = match condition {
            Ok(condition) => {
                self.refused = None;
                condition
            }
            Err(why) => {
                self.refused = Some(why);
                None
            }
        };
        Key {
            table,
            scan: scan.filtered(condition),
        }
    }

    /// Whether something changed since the last sync that it has to see;
    /// clears it.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// A wait ended: the next sync has something to do.
    pub fn touch(&mut self) {
        self.changed = true;
    }

    /// Every column's null count and the rows it's of, from the footer,
    /// while the view is unfiltered: a filtered view's counts are only the
    /// profile's own.
    pub fn footer_nulls(&self) -> HashMap<String, (u64, u64)> {
        let Some(Footer {
            key,
            columns: Some(columns),
            ..
        }) = &self.footer
        else {
            return HashMap::new();
        };
        if !self.unfiltered {
            return HashMap::new();
        }
        columns
            .iter()
            .filter_map(|(name, column)| Some((name.clone(), (column.nulls?, key.scan.rows))))
            .collect()
    }

    /// Each asked column's profile, at page time `now`.
    pub fn facts(&self, now: f64) -> Vec<ProfileFacts> {
        self.asked
            .iter()
            .map(|column| {
                if self.missing.contains(column) {
                    return ProfileFacts {
                        column: column.clone(),
                        profile: None,
                        reading: false,
                        next: None,
                        waiting: None,
                        failed: Some(format!("there's no column {column}")),
                        asks: None,
                    };
                }
                if let Some(why) = &self.refused {
                    return ProfileFacts {
                        column: column.clone(),
                        profile: None,
                        reading: false,
                        next: None,
                        waiting: None,
                        failed: Some(format!("the filters can't be read: {why}")),
                        asks: None,
                    };
                }
                let entry = self.entries.get(column);
                let out = entry.is_some_and(|entry| entry.out);
                let scrolling = self.scrolled.is_some_and(|at| now - at < SCROLL_MS);
                let waiting = if self.loading {
                    Some(Waiting::Loading)
                } else if !out {
                    None
                } else if self.foreground.is_some() {
                    self.foreground
                } else {
                    scrolling.then_some(Waiting::Scrolling)
                };
                ProfileFacts {
                    column: column.clone(),
                    profile: entry
                        .and_then(|entry| entry.profile.clone())
                        .or_else(|| self.footer_profile(column)),
                    reading: entry
                        .is_none_or(|entry| entry.next != Next::Done && entry.failed.is_none()),
                    next: match entry {
                        Some(entry) if entry.failed.is_none() => entry.next.reading(),
                        Some(_) => None,
                        None => self
                            .key
                            .as_ref()
                            .and_then(|key| Next::first(&key.scan).reading()),
                    },
                    waiting,
                    failed: entry.and_then(|entry| entry.failed.clone()),
                    asks: entry.and_then(|entry| entry.asks.clone()),
                }
            })
            .collect()
    }

    /// Each column's rows with no value and the rows they're of, where
    /// that's known of every row in view: an exact profile of them, or,
    /// while the view is unfiltered, the footer. A sample's count is never
    /// one, nor a whole file's beside a filtered view.
    pub fn null_counts(&self) -> HashMap<String, (u64, u64)> {
        let mut counts = self.footer_nulls();
        if self.refused.is_some() || self.loading {
            return counts;
        }
        let Some(key) = &self.key else {
            return counts;
        };
        for (name, entry) in &self.entries {
            if entry.key != *key {
                continue;
            }
            if let Some(Profile {
                stage: Stage::Exact,
                rows,
                nulls: Some(nulls),
                ..
            }) = &entry.profile
            {
                counts.insert(name.clone(), (*nulls, *rows));
            }
        }
        counts
    }

    /// What the context says of the file's columns with no read of its
    /// own (`crate::instructions::context::Known`), by name: the footer's
    /// null count and range, which are the file's whatever the view's
    /// filters; over them, where the table shown reads the file's rows
    /// (`of_file`: not a grouping's) and the view keeps every row, what an
    /// exact profile read of every row, its range only where it holds no
    /// infinity or NaN (it's the finite values'). A sample's figures and a
    /// filtered view's are never the file's.
    pub fn known(&self, of_file: bool) -> HashMap<String, crate::instructions::context::Known> {
        use crate::instructions::context::Known;
        let mut known: HashMap<String, Known> = match &self.footer {
            Some(Footer {
                columns: Some(columns),
                ..
            }) => columns
                .iter()
                .map(|(name, column)| {
                    (
                        name.clone(),
                        Known {
                            nulls: column.nulls,
                            range: column.range.clone(),
                        },
                    )
                })
                .collect(),
            _ => HashMap::new(),
        };
        if !of_file || !self.unfiltered || self.loading || self.refused.is_some() {
            return known;
        }
        for (name, profile) in self.exact(of_file) {
            let entry = known.entry(name.clone()).or_default();
            if profile.nulls.is_some() {
                entry.nulls = profile.nulls;
            }
            // Its range is of the finite values: one holding an infinity
            // keeps the footer's.
            if let (Some(lo), Some(hi), 0) = (&profile.lo, &profile.hi, profile.nonfinite) {
                entry.range = Some((lo.clone(), hi.clone()));
            }
        }
        known
    }

    /// The most common values of each column an exact profile has read of
    /// the rows in view, most first, each with its rows: what the copy with
    /// sample rows adds. None of a grouping's table (`of_file` false), whose
    /// columns aren't the file's, and none from a sample, whose counts are
    /// the sample's.
    pub fn common(&self, of_file: bool) -> HashMap<String, Vec<(String, u64)>> {
        if self.loading || self.refused.is_some() {
            return HashMap::new();
        }
        self.exact(of_file)
            .filter_map(
                |(name, profile)| match (&profile.shape, profile.shape_stage) {
                    (Some(Shape::Top(top)), Some(Stage::Exact)) if !top.is_empty() => {
                        Some((name.clone(), top.clone()))
                    }
                    _ => None,
                },
            )
            .collect()
    }

    /// Each column's exact profile of the rows in view, where the table
    /// shown reads the file's rows.
    fn exact(&self, of_file: bool) -> impl Iterator<Item = (&String, &Profile)> {
        let key = self.key.as_ref().filter(|_| of_file);
        self.entries.iter().filter_map(move |(name, entry)| {
            let profile = entry.profile.as_ref()?;
            (Some(&entry.key) == key && profile.stage == Stage::Exact).then_some((name, profile))
        })
    }

    /// What `facts` and `null_counts` are drawn from at page time `now`,
    /// as a key compared cheaply: the panel's profiles are written again
    /// only when it changes, not on every frame of a scroll.
    pub fn panel_key(&self, now: f64) -> PanelKey {
        PanelKey {
            revision: self.revision,
            loading: self.loading,
            foreground: self.foreground,
            scrolling: self.scrolled.is_some_and(|at| now - at < SCROLL_MS),
            refused: self.refused.is_some(),
        }
    }

    /// What the bar's column lines may have changed since: a count.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Each column's line in the bar's list, where a profile read of the
    /// rows in view (or the footer, for an unfiltered view) knows it: a
    /// number's or a time's range, a text column's count of values
    /// (`docs/DECISIONS.md`, "Scope", 2026-11-27). A column with none keeps
    /// its type.
    pub fn lines(&self, columns: &[ColumnInfo]) -> HashMap<String, String> {
        let Some(key) = &self.key else {
            return HashMap::new();
        };
        if self.refused.is_some() || self.loading {
            return HashMap::new();
        }
        columns
            .iter()
            .filter_map(|column| {
                // A sample's range is the sample's, not the column's: the
                // footer's, if there's one, or the type until every row's.
                let profile = self
                    .entries
                    .get(&column.name)
                    .filter(|entry| entry.key == *key)
                    .and_then(|entry| entry.profile.clone())
                    .filter(|profile| {
                        !(matches!(profile.stage, Stage::Sample(_))
                            && matches!(Read::of(column), Read::Numeric { .. }))
                    })
                    .or_else(|| self.footer_profile(&column.name))?;
                Some((column.name.clone(), line(column, &profile)?))
            })
            .collect()
    }

    /// Each column's bins' range as positions (`Profile::span`), where a
    /// profile read of the rows in view has bins: the filter editor's
    /// bars are drawn from the same profile (`crate::preview`).
    pub fn spans(&self) -> HashMap<String, (f64, f64)> {
        let Some(key) = &self.key else {
            return HashMap::new();
        };
        if self.refused.is_some() || self.loading {
            return HashMap::new();
        }
        self.entries
            .iter()
            .filter(|(_, entry)| entry.key == *key)
            .filter_map(|(name, entry)| Some((name.clone(), entry.profile.as_ref()?.span?)))
            .collect()
    }

    /// Each column's count of different values where a profile has read
    /// one of the rows in view, a sample's a floor: what the group
    /// editor's Pivot field says while its own read is out
    /// (`crate::group_editor::spread_reading`). None for a column with
    /// infinities or NaN: the profile's count leaves them out, and the
    /// values' read counts each as a value.
    pub fn distincts(&self) -> HashMap<String, Distinct> {
        let Some(key) = &self.key else {
            return HashMap::new();
        };
        if self.refused.is_some() || self.loading {
            return HashMap::new();
        }
        self.entries
            .iter()
            .filter(|(_, entry)| entry.key == *key)
            .filter_map(|(name, entry)| {
                let profile = entry
                    .profile
                    .as_ref()
                    .filter(|profile| profile.nonfinite == 0)?;
                Some((name.clone(), profile.distinct?))
            })
            .collect()
    }

    /// The footer's stage 1 of `column`, if the view is unfiltered.
    fn footer_profile(&self, column: &str) -> Option<Profile> {
        let Footer {
            key,
            columns: Some(columns),
            ..
        } = self.footer.as_ref()?
        else {
            return None;
        };
        self.unfiltered
            .then(|| {
                columns
                    .get(column)
                    .map(|footer| footer.profile(key.scan.rows))
            })
            .flatten()
    }

    /// The queries due now for the table and its rows as `key` names them
    /// (none with no file), each marked out; a column read of anything else
    /// starts over, after a pause if only its rows changed. `parquet`: the
    /// file's name, whose footer is read once; `columns`: the file's;
    /// `loading`: a CSV whose rows aren't all in, which nothing reads.
    /// Returns the queries, and the page time the next is due if one waits
    /// for a pause or a scroll. The columns asked are kept with no key (a
    /// file opening): the workbench forgets them when a file closes
    /// (`forget`).
    pub fn due(
        &mut self,
        key: Option<&Key>,
        parquet: Option<&str>,
        columns: &[ColumnInfo],
        loading: bool,
        now: f64,
    ) -> (Vec<Due>, Option<f64>) {
        self.loading = loading;
        self.revision += 1;
        self.key = key.cloned();
        self.unfiltered = self.refused.is_none() && key.is_some_and(|key| key.scan.unfiltered());
        let Some(key) = key else {
            self.entries.clear();
            self.footer = None;
            self.missing.clear();
            return (Vec::new(), None);
        };
        // What was read of another table, or a footer this source hasn't,
        // never speaks for this one, loading or not.
        self.entries.retain(|_, entry| entry.key.table == key.table);
        if parquet.is_none()
            || self
                .footer
                .as_ref()
                .is_some_and(|footer| footer.key.table != key.table)
        {
            self.footer = None;
        }
        self.missing = self
            .asked
            .iter()
            .filter(|name| !columns.iter().any(|column| column.name == **name))
            .cloned()
            .collect();
        if loading || self.refused.is_some() {
            for entry in self.entries.values_mut() {
                entry.out = false;
            }
            return (Vec::new(), None);
        }
        let mut due = Vec::new();
        match parquet {
            Some(file) => {
                let footer_key = Key {
                    table: key.table,
                    scan: key.scan.clone().filtered(None),
                };
                if self
                    .footer
                    .as_ref()
                    .is_none_or(|footer| footer.key != footer_key)
                {
                    let sql = footer_sql(file, columns);
                    self.footer = Some(Footer {
                        key: footer_key.clone(),
                        columns: None,
                        out: sql.is_some(),
                    });
                    let granted = self.fetch.as_ref().map(|fetch| Rc::new((fetch.footer)()));
                    due.extend(sql.map(|sql| Due {
                        column: None,
                        key: footer_key,
                        sql,
                        granted,
                    }));
                }
            }
            None => self.footer = None,
        }
        let mut wake: Option<f64> = None;
        for name in self.asked.clone() {
            let Some(column) = columns.iter().find(|column| column.name == name) else {
                continue;
            };
            let stale = self
                .entries
                .get(&name)
                .is_none_or(|entry| entry.key != *key);
            if stale {
                let pause = self
                    .entries
                    .get(&name)
                    .is_some_and(|entry| entry.key.table == key.table);
                self.entries.insert(
                    name.clone(),
                    Entry {
                        key: key.clone(),
                        profile: None,
                        next: Next::first(&key.scan),
                        after: if pause { now + PAUSE_MS } else { now },
                        out: false,
                        failed: None,
                        asks: None,
                    },
                );
            }
            let entry = self.entries.get_mut(&name).expect("inserted");
            // The same rows by another index, or by none now: what's left
            // reads that, and what failed over one that went is read again
            // (one still out fails later: `answer`).
            if entry.key.scan.index.0 != key.scan.index.0 {
                entry.key = key.clone();
                entry.failed = None;
            }
            if entry.out || entry.failed.is_some() {
                continue;
            }
            if entry.after > now {
                wake = Some(wake.map_or(entry.after, |at: f64| at.min(entry.after)));
                continue;
            }
            let table_named;
            let column = match self.sql_names.get(&column.name) {
                Some(name) => {
                    table_named = ColumnInfo::new(name.clone(), column.data_type.clone());
                    &table_named
                }
                None => column,
            };
            // On a remote file a stage the ledger holds waits for the
            // press; every row's figures allowed cover their bins.
            // Its bins too, under every row's grant.
            let (asks, granted) = match (&self.fetch, entry.next.reading()) {
                (Some(fetch), Some(reading)) => {
                    match (fetch.stage)(reading, &name, &format!("{key:?}")) {
                        Ok(granted) => (None, granted),
                        Err(asks) => (Some(asks), None),
                    }
                }
                _ => (None, None),
            };
            if entry.asks != asks {
                entry.asks = asks;
                self.revision += 1;
            }
            if entry.asks.is_some() {
                continue;
            }
            if let Some(sql) = next_sql(entry, column) {
                entry.out = true;
                due.push(Due {
                    column: Some(name),
                    key: key.clone(),
                    sql,
                    granted,
                });
            }
        }
        // A query out while the table scrolled (one sent just now included)
        // says so until the scroll is over: the next sync, then, says it no
        // longer is.
        if let Some(at) = self.scrolled
            && at + SCROLL_MS > now
            && self.entries.values().any(|entry| entry.out)
        {
            let end = at + SCROLL_MS;
            wake = Some(wake.map_or(end, |at: f64| at.min(end)));
        }
        (due, wake)
    }

    /// A query's answer, or why it failed: kept if it's still the one
    /// out for what it was asked of.
    pub fn answer(
        &mut self,
        due: &Due,
        columns: &[ColumnInfo],
        result: Result<QueryResult, String>,
    ) {
        let Some(name) = &due.column else {
            if let Some(footer) = &mut self.footer
                && footer.key == due.key
            {
                footer.out = false;
                footer.columns = result.ok().and_then(|result| read_footer(&result).ok());
                self.changed = true;
                self.revision += 1;
            }
            return;
        };
        let Some(column) = columns.iter().find(|column| column.name == *name) else {
            return;
        };
        let Some(entry) = self.entries.get_mut(name) else {
            return;
        };
        if entry.key != due.key || !entry.out {
            return;
        }
        entry.out = false;
        self.changed = true;
        self.revision += 1;
        let read = result.and_then(|result| {
            match entry.next {
                Next::Sample(percent) => read_sample(column, percent, &result).map(|profile| {
                    entry.profile = Some(profile);
                    Next::Exact
                }),
                Next::Exact => read_exact(column, &result).map(|(mut profile, range)| {
                    let next = match range {
                        Some((lo, hi)) => {
                            // The sample's bars stay until every row's are in.
                            if let Some(previous) = entry.profile.take() {
                                profile.shape = previous.shape;
                                profile.shape_stage = previous.shape_stage;
                                profile.span = previous.span;
                            }
                            Next::Bins(lo, hi)
                        }
                        None => Next::Done,
                    };
                    entry.profile = Some(profile);
                    next
                }),
                Next::Bins(lo, hi) => read_bins(&result).map(|shape| {
                    if let Some(profile) = &mut entry.profile {
                        profile.shape = Some(shape);
                        profile.shape_stage = Some(Stage::Exact);
                        profile.span = Some((lo, hi));
                    }
                    Next::Done
                }),
                Next::Done => Ok(Next::Done),
            }
            .map_err(|unreadable| unreadable.to_string())
        });
        match read {
            Ok(next) => entry.next = next,
            // Over an index the rows are no longer read by, which may be why
            // it failed: sent again by what they're read by now.
            Err(_) if entry.key.scan.index.0 != due.key.scan.index.0 => {}
            Err(message) => entry.failed = Some(message),
        }
    }
}

/// `profile`'s facts as `column`'s line in the bar's list: `1957-10-04 to
/// 2026-11-22`, `1957 to 2026` for a timestamp across years, `0 to 179.6`,
/// `46 values`, `at least 2,249 values` from a sample. None with nothing
/// read that the line says.
pub(crate) fn line(column: &ColumnInfo, profile: &Profile) -> Option<String> {
    match Read::of(column) {
        Read::Numeric { time } => {
            let (lo, hi) = (profile.lo.as_deref()?, profile.hi.as_deref()?);
            let timestamp = time && column.data_type.starts_with("TIMESTAMP");
            use crate::panel::{date_text, year_text};
            let (lo, hi) = match (timestamp, year_text(lo), year_text(hi)) {
                (true, Some(from), Some(to)) if from != to => (from, to),
                (true, ..) => (date_text(lo), date_text(hi)),
                _ => (lo.to_owned(), hi.to_owned()),
            };
            Some(if lo == hi {
                lo
            } else {
                format!("{lo} to {hi}")
            })
        }
        // A list's or an object's has no count of values: its type stays.
        Read::Values | Read::Nested => {
            let (floor, n) = match profile.distinct? {
                Distinct::Exact(n) => (false, n),
                Distinct::AtLeast(n) | Distinct::AllUnique(n) => (true, n),
            };
            Some(format!(
                "{}{} value{}",
                if floor { "at least " } else { "" },
                crate::dataset::format_count(n),
                if n == 1 { "" } else { "s" }
            ))
        }
    }
}

/// The SQL an entry sends next, if any.
fn next_sql(entry: &Entry, column: &ColumnInfo) -> Option<String> {
    let scan = &entry.key.scan;
    match entry.next {
        Next::Sample(percent) => Some(sample_sql(scan, column, percent)),
        Next::Exact => Some(exact_sql(scan, column)),
        Next::Bins(lo, hi) => bins_sql(scan, column, lo, hi),
        Next::Done => None,
    }
}

/// Publishes `json` (the profiles, as the workbench writes them) to
/// `globalThis.__tychoProfile`, frozen: the checks read it.
#[cfg(target_family = "wasm")]
pub fn publish(json: &str) {
    use wasm_bindgen::JsValue;

    let value = js_sys::JSON::parse(json).unwrap_or(JsValue::NULL);
    crate::view::freeze(&value);
    let _ = js_sys::Reflect::set(
        &js_sys::global(),
        &JsValue::from_str("__tychoProfile"),
        &value,
    );
}

#[cfg(target_family = "wasm")]
pub(crate) use web::Out;

#[cfg(target_family = "wasm")]
mod web {
    use std::collections::HashMap;

    use gpui_kit::{AsyncApp, Context, Task, WeakEntity};
    use seiza_duckdb::sql::ColumnInfo;

    use super::{Due, Key, Profiling};
    use crate::Workbench;

    /// A query out: canceled in DuckDB when dropped, its task with it.
    /// The catalog's question is one too (`Workbench::ask`).
    pub(crate) struct Out {
        pub(crate) engine: seiza_duckdb::Engine,
        pub(crate) id: seiza_duckdb::RequestId,
        /// None once it has answered: nothing to cancel.
        pub(crate) task: Option<Task<()>>,
    }

    impl Drop for Out {
        fn drop(&mut self) {
            if self.task.is_some() {
                self.engine.cancel(self.id);
            }
        }
    }

    /// What's out, by column (none for the footer); and the task that
    /// wakes the workbench when a pause ends.
    #[derive(Default)]
    pub struct Outs {
        out: HashMap<Option<String>, (Due, Out)>,
        wake: Option<Task<()>>,
    }

    impl Profiling {
        /// Sends each query due, in the engine's background, and cancels
        /// any out that no longer is (a column no longer asked, rows that
        /// changed, another file). See [`Profiling::due`].
        pub fn sync(
            &mut self,
            key: Option<Key>,
            parquet: Option<&str>,
            columns: &[ColumnInfo],
            loading: bool,
            cx: &mut Context<Workbench>,
        ) {
            let now = seiza::marks::now();
            let (due, wake) = self.due(key.as_ref(), parquet, columns, loading, now);
            // Drop (cancel) what's out but no longer wanted.
            let wanted = |which: &Option<String>, asked: &Due| match which {
                None => self
                    .footer
                    .as_ref()
                    .is_some_and(|footer| footer.out && footer.key == asked.key),
                Some(name) => self
                    .entries
                    .get(name)
                    .is_some_and(|entry| entry.out && entry.key == asked.key),
            };
            let keep: Vec<Option<String>> = self
                .outs
                .out
                .iter()
                .filter(|(which, (asked, _))| wanted(which, asked))
                .map(|(which, _)| which.clone())
                .collect();
            self.outs.out.retain(|which, _| keep.contains(which));
            for due in due {
                let out = send(&due, columns.to_vec(), cx);
                self.outs.out.insert(due.column.clone(), (due, out));
            }
            self.outs.wake = wake.map(|at| {
                let wait = std::time::Duration::from_millis((at - now).max(0.0) as u64 + 1);
                cx.spawn(
                    async move |this: WeakEntity<Workbench>, cx: &mut AsyncApp| {
                        cx.background_executor().timer(wait).await;
                        let _ = this.update(cx, |this, cx| {
                            this.profiling().touch();
                            cx.notify();
                        });
                    },
                )
            });
        }
    }

    /// Sends `due` in the engine's background and gives its answer to the
    /// workbench's profiles. A canceled query answers nothing: its `Out`
    /// was dropped, and its task with it.
    fn send(due: &Due, columns: Vec<ColumnInfo>, cx: &mut Context<Workbench>) -> Out {
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        let (id, result) = engine.query_background(&due.sql);
        let asked = due.clone();
        let task = cx.spawn(
            async move |this: WeakEntity<Workbench>, cx: &mut AsyncApp| {
                let result = result.await.map_err(|error| error.to_string());
                let _ = this.update(cx, |this, cx| {
                    let profiling = this.profiling();
                    // Answered: nothing to cancel, and this task is the one
                    // running.
                    let ours = profiling
                        .outs
                        .out
                        .get(&asked.column)
                        .is_some_and(|(out, _)| *out == asked);
                    if ours
                        && let Some((_, mut out)) = profiling.outs.out.remove(&asked.column)
                        && let Some(task) = out.task.take()
                    {
                        task.detach();
                    }
                    profiling.answer(&asked, &columns, result);
                    cx.notify();
                });
            },
        );
        Out {
            engine,
            id,
            task: Some(task),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use arrow::array::{ArrayRef, BooleanArray, Float64Array, Int32Array, Int64Array, StringArray};
    use arrow::ipc::writer::StreamWriter;
    use arrow::record_batch::RecordBatch;
    use seiza_duckdb::arrow::decode;

    use super::*;

    fn result(columns: Vec<(&str, ArrayRef)>) -> QueryResult {
        let batch = RecordBatch::try_from_iter(columns).unwrap();
        let mut out = Vec::new();
        let mut writer = StreamWriter::try_new(&mut out, &batch.schema()).unwrap();
        writer.write(&batch).unwrap();
        writer.finish().unwrap();
        drop(writer);
        decode(out).unwrap()
    }

    fn column(name: &str, data_type: &str) -> ColumnInfo {
        ColumnInfo::new(name, data_type)
    }

    fn ints(values: &[i64]) -> ArrayRef {
        Arc::new(Int64Array::from(values.to_vec()))
    }

    fn strings(values: &[Option<&str>]) -> ArrayRef {
        Arc::new(StringArray::from(values.to_vec()))
    }

    /// Prints each stage's SQL over a file named by `TYCHO_PROFILE_FILE`,
    /// one JSON line each, to run against native DuckDB by hand: SQL a test
    /// pins as text is checked as text only.
    #[test]
    #[ignore]
    fn print_sql_for_a_file() {
        let file = std::env::var("TYCHO_PROFILE_FILE").unwrap();
        let columns = [
            column("apogee_km", "DOUBLE"),
            column("inclination_deg", "DOUBLE"),
            column("satcat_no", "INTEGER"),
            column("launch_date", "DATE"),
            column("launch_time", "TIMESTAMP"),
            column("orbit", "VARCHAR"),
            column("crewed", "BOOLEAN"),
            column("name", "VARCHAR"),
        ];
        let print = |label: String, sql: String| {
            println!("{}", serde_json::json!({ "label": label, "sql": sql }));
        };
        print("footer".into(), footer_sql(&file, &columns).unwrap());
        for filtered in [false, true] {
            let scan = Scan::parquet(&file, 71_431)
                .filtered(filtered.then(|| r#"("object_type" = 'Payload')"#.to_string()));
            for column in &columns {
                let tag = format!("{}{}", column.name, if filtered { " payloads" } else { "" });
                print(format!("exact {tag}"), exact_sql(&scan, column));
                print(format!("sample {tag}"), sample_sql(&scan, column, 100.0));
                if let Some(bins) = bins_sql(&scan, column, 0.0, 150.97) {
                    print(format!("bins {tag}"), bins);
                }
            }
        }
    }

    fn key(table: u64, rows: u64, condition: Option<&str>) -> Key {
        Key {
            table,
            scan: Scan::parquet("tycho/f.parquet", rows).filtered(condition.map(str::to_string)),
        }
    }

    fn sql_of(due: &[Due], column: Option<&str>) -> String {
        due.iter()
            .find(|due| due.column.as_deref() == column)
            .map(|due| due.sql.clone())
            .unwrap_or_default()
    }

    fn figures(n: i64, distinct: i64, lo_at: f64, hi_at: f64) -> QueryResult {
        result(vec![
            ("n", ints(&[n])),
            ("present", ints(&[n])),
            ("nonfinite", ints(&[0])),
            ("lo", strings(&[Some("0.0")])),
            ("hi", strings(&[Some("150.97")])),
            ("mean", strings(&[Some("68.6")])),
            ("median", strings(&[Some("70.0")])),
            ("distinct_values", ints(&[distinct])),
            ("lo_at", Arc::new(Float64Array::from(vec![lo_at]))),
            ("hi_at", Arc::new(Float64Array::from(vec![hi_at]))),
        ])
    }

    #[test]
    fn a_small_file_reads_its_footer_then_every_row_then_its_bins() {
        let columns = [column("inclination_deg", "DOUBLE")];
        let mut profiling = Profiling::default();
        profiling.ask(vec!["inclination_deg".into()]);
        let key = key(1, 71_431, None);
        let (due, wake) = profiling.due(Some(&key), Some("tycho/f.parquet"), &columns, false, 0.0);
        assert_eq!((due.len(), wake), (2, None));
        assert!(sql_of(&due, None).contains("parquet_metadata"));
        let exact = due.iter().find(|due| due.column.is_some()).unwrap().clone();
        assert!(exact.sql.contains("count(DISTINCT v)") && !exact.sql.contains("TABLESAMPLE"));
        // Nothing more is due while it's out.
        assert!(
            profiling
                .due(Some(&key), Some("tycho/f.parquet"), &columns, false, 1.0)
                .0
                .is_empty()
        );
        profiling.answer(&exact, &columns, Ok(figures(71_431, 6_382, 0.0, 150.97)));
        let facts = &profiling.facts(2.0)[0];
        let profile = facts.profile.as_ref().unwrap();
        assert_eq!(
            (profile.stage, profile.distinct),
            (Stage::Exact, Some(Distinct::Exact(6_382)))
        );
        assert!(facts.reading);
        let (due, _) = profiling.due(Some(&key), Some("tycho/f.parquet"), &columns, false, 3.0);
        assert!(sql_of(&due, Some("inclination_deg")).contains("CAST(150.97 AS DOUBLE)"));
        profiling.answer(
            &due[0],
            &columns,
            Ok(result(vec![
                ("bin", Arc::new(Int32Array::from(vec![0]))),
                ("c", ints(&[2_493])),
            ])),
        );
        let facts = &profiling.facts(4.0)[0];
        assert!(!facts.reading);
        assert_eq!(
            facts.profile.as_ref().unwrap().shape_stage,
            Some(Stage::Exact)
        );
        // The bins' range, for the filter editor's bars, with the shape.
        assert_eq!(facts.profile.as_ref().unwrap().span, Some((0.0, 150.97)));
        assert_eq!(profiling.spans()["inclination_deg"], (0.0, 150.97));
    }

    #[test]
    fn a_failed_footer_skips_its_stage_and_says_nothing() {
        // The footer's query refused (WebKit's stack, say): no footer stage,
        // no failure said of the column, the footer not sent again, and the
        // column read on to exact.
        let columns = [column("inclination_deg", "DOUBLE")];
        let mut profiling = Profiling::default();
        profiling.ask(vec!["inclination_deg".into()]);
        let key = key(1, 71_431, None);
        let (due, _) = profiling.due(Some(&key), Some("tycho/f.parquet"), &columns, false, 0.0);
        let footer = due.iter().find(|due| due.column.is_none()).unwrap().clone();
        let exact = due.iter().find(|due| due.column.is_some()).unwrap().clone();
        profiling.answer(
            &footer,
            &columns,
            Err("Maximum call stack size exceeded.".into()),
        );
        let facts = &profiling.facts(1.0)[0];
        assert_eq!(
            (facts.profile.clone(), facts.failed.clone(), facts.reading),
            (None, None, true)
        );
        assert!(profiling.footer_nulls().is_empty());
        assert!(
            profiling
                .due(Some(&key), Some("tycho/f.parquet"), &columns, false, 2.0)
                .0
                .is_empty()
        );
        profiling.answer(&exact, &columns, Ok(figures(71_431, 6_382, 0.0, 150.97)));
        let facts = &profiling.facts(3.0)[0];
        assert_eq!(facts.profile.as_ref().unwrap().stage, Stage::Exact);
        assert_eq!(facts.failed, None);
    }

    #[test]
    fn a_large_file_is_sampled_first_and_a_filter_reads_again_after_a_pause() {
        let columns = [column("H", "DOUBLE")];
        let mut profiling = Profiling::default();
        profiling.ask(vec!["H".into()]);
        let all = key(1, 42_323_121, None);
        let (due, _) = profiling.due(Some(&all), None, &columns, false, 0.0);
        assert!(sql_of(&due, Some("H")).contains("TABLESAMPLE 0.48%"));
        // A filter on the same table: stale, read again after the pause,
        // from the sample.
        let some = key(1, 42_323_121, Some(r#"("class" = 'MCA')"#));
        let (due, wake) = profiling.due(Some(&some), None, &columns, false, 10.0);
        assert!(due.is_empty());
        assert_eq!(wake, Some(10.0 + PAUSE_MS));
        let (due, _) = profiling.due(Some(&some), None, &columns, false, 10.0 + PAUSE_MS);
        assert!(sql_of(&due, Some("H")).contains("TABLESAMPLE 0.48%"));
        assert!(sql_of(&due, Some("H")).contains("CASE WHEN"));
        // The first answer, of the unfiltered rows, is stale: dropped.
        let stale = Due {
            column: Some("H".into()),
            key: all,
            sql: String::new(),
            granted: None,
        };
        profiling.answer(&stale, &columns, Ok(figures(10, 10, 0.0, 1.0)));
        assert_eq!(profiling.facts(400.0)[0].profile, None);
        // Another file: no pause.
        let other = key(2, 42_323_121, None);
        let (due, _) = profiling.due(Some(&other), None, &columns, false, 500.0);
        assert_eq!(due.len(), 1);
    }

    #[test]
    fn a_remote_files_stage_past_the_line_waits_for_its_press() {
        use crate::consent::{Answer, AskId, Consent, Press, Stage, Step};
        use crate::task::Asks;
        let columns = [column("H", "DOUBLE"), column("name", "VARCHAR")];
        let mut profiling = Profiling::default();
        profiling.ask(vec!["H".into(), "name".into()]);
        // H's stages each fetch past the line; name's under it. The
        // ledger decides, as the workbench's does.
        let consent = std::rc::Rc::new(std::cell::RefCell::new(Consent::new()));
        consent.borrow_mut().file(Some(1_000_000_000));
        let ledger = consent.clone();
        let footer = consent.clone();
        let stage = std::rc::Rc::new(move |reading, column: &str, rows: &str| {
            let bytes = if column == "H" {
                116_000_000
            } else {
                1_000_000
            };
            let stage = match reading {
                Reading::Sample => Stage::Sample,
                Reading::Rows | Reading::Shape => Stage::Exact,
            };
            let step = Step::Profile {
                view: 0,
                rows: rows.into(),
                column: column.into(),
                stage,
            };
            match ledger.borrow_mut().request(step, bytes) {
                Answer::Granted(read) => Ok(Some(std::rc::Rc::new(read))),
                Answer::Ask(id) => Err(Asks {
                    ask: id.0,
                    bytes,
                    line: format!("{reading:?} of {column}"),
                    button: "Read 116 MB".into(),
                }),
            }
        });
        profiling.set_fetch(Some(Fetch {
            stage,
            footer: std::rc::Rc::new(move || footer.borrow().door(crate::consent::Door::Footer)),
        }));
        // The panel's press: the ledger's ask answered, then the stage's.
        let allow = |profiling: &mut Profiling, at: f64| {
            let asks = profiling.facts(at)[0].asks.clone().expect("asks");
            let answered = consent
                .borrow_mut()
                .answer(AskId(asks.ask), asks.bytes, Press::Allow);
            assert!(answered.is_some_and(|answered| answered.allowed));
            profiling.allow("H");
        };
        let all = key(1, 42_323_121, None);
        let (due, _) = profiling.due(Some(&all), Some("tycho/f.parquet"), &columns, false, 0.0);
        // The footer and name's sample go; H's sample asks.
        assert!(sql_of(&due, None).contains("parquet_metadata"));
        assert!(sql_of(&due, Some("name")).contains("TABLESAMPLE"));
        assert_eq!(sql_of(&due, Some("H")), "");
        let facts = profiling.facts(1.0);
        assert_eq!(facts[0].asks.as_ref().unwrap().line, "Sample of H");
        assert!(facts[0].reading && facts[0].waiting.is_none());
        assert_eq!(facts[1].asks, None);
        // Asked again, it still waits: nothing is sent.
        let (due, _) = profiling.due(Some(&all), Some("tycho/f.parquet"), &columns, false, 2.0);
        assert_eq!(sql_of(&due, Some("H")), "");
        // Allowed: its sample is read, and every row's asks next.
        allow(&mut profiling, 2.0);
        assert_eq!(profiling.facts(3.0)[0].asks, None);
        let (due, _) = profiling.due(Some(&all), Some("tycho/f.parquet"), &columns, false, 3.0);
        let sample = due
            .iter()
            .find(|due| due.column.as_deref() == Some("H"))
            .unwrap()
            .clone();
        assert!(sample.sql.contains("TABLESAMPLE"));
        let mut counts = [0; BINS];
        counts[0] = 400;
        profiling.answer(
            &sample,
            &columns,
            Ok(numeric_rows(1000, 999, 0, 400, counts)),
        );
        let (due, _) = profiling.due(Some(&all), Some("tycho/f.parquet"), &columns, false, 4.0);
        assert_eq!(sql_of(&due, Some("H")), "");
        let facts = profiling.facts(4.0);
        assert_eq!(
            facts[0].asks.as_ref().map(|asks| asks.line.as_str()),
            Some("Rows of H"),
            "{facts:?}"
        );
        // Every row's allowed covers its bins.
        allow(&mut profiling, 4.0);
        let (due, _) = profiling.due(Some(&all), Some("tycho/f.parquet"), &columns, false, 5.0);
        let exact = due
            .iter()
            .find(|due| due.column.as_deref() == Some("H"))
            .unwrap()
            .clone();
        assert!(!exact.sql.contains("TABLESAMPLE"));
        profiling.answer(&exact, &columns, Ok(figures(42_323_121, 6_382, 0.0, 30.0)));
        let (due, _) = profiling.due(Some(&all), Some("tycho/f.parquet"), &columns, false, 6.0);
        let bins = sql_of(&due, Some("H"));
        assert!(bins.contains("CAST(30"), "{bins}");
        // A filter reads the column again: it asks again.
        let some = key(1, 42_323_121, Some(r#"("class" = 'MCA')"#));
        profiling.due(Some(&some), Some("tycho/f.parquet"), &columns, false, 10.0);
        let (due, _) = profiling.due(
            Some(&some),
            Some("tycho/f.parquet"),
            &columns,
            false,
            10.0 + PAUSE_MS,
        );
        assert_eq!(sql_of(&due, Some("H")), "");
        // Another source (a dropped file): nothing asks.
        profiling.set_fetch(None);
        let (due, _) = profiling.due(
            Some(&some),
            Some("tycho/f.parquet"),
            &columns,
            false,
            11.0 + PAUSE_MS,
        );
        assert!(sql_of(&due, Some("H")).contains("TABLESAMPLE"));
        assert_eq!(profiling.facts(12.0 + PAUSE_MS)[0].asks, None);
    }

    #[test]
    fn a_csv_loading_reads_nothing_and_says_so() {
        let columns = [column("H", "DOUBLE")];
        let mut profiling = Profiling::default();
        profiling.ask(vec!["H".into()]);
        let key = Key {
            table: 1,
            scan: Scan::relation("SELECT 1", 10),
        };
        let (due, _) = profiling.due(Some(&key), None, &columns, true, 0.0);
        assert!(due.is_empty());
        assert_eq!(profiling.facts(0.0)[0].waiting, Some(Waiting::Loading));
        let (due, _) = profiling.due(Some(&key), None, &columns, false, 1.0);
        assert_eq!(due.len(), 1);
        assert_eq!(profiling.facts(1.0)[0].waiting, None);
        // Scrolling just now, with its query out: it waits for the pages.
        profiling.scrolled(1.0);
        assert_eq!(profiling.facts(100.0)[0].waiting, Some(Waiting::Scrolling));
        assert_eq!(profiling.facts(1.0 + SCROLL_MS)[0].waiting, None);
    }

    #[test]
    fn a_column_no_longer_asked_is_not_out_and_keeps_what_it_read() {
        let columns = [column("H", "DOUBLE"), column("class", "VARCHAR")];
        let mut profiling = Profiling::default();
        profiling.ask(vec!["H".into()]);
        let key = key(1, 100, None);
        let (due, _) = profiling.due(Some(&key), None, &columns, false, 0.0);
        profiling.answer(&due[0], &columns, Ok(figures(100, 50, 0.0, 1.0)));
        profiling.due(Some(&key), None, &columns, false, 1.0);
        profiling.ask(vec!["class".into()]);
        assert!(profiling.entries["H"].profile.is_some());
        assert!(!profiling.entries["H"].out);
        // Asked again, it goes on from where it was: its bins.
        profiling.ask(vec!["H".into()]);
        let (due, _) = profiling.due(Some(&key), None, &columns, false, 2.0);
        assert!(sql_of(&due, Some("H")).contains("GROUP BY bin"));
        // A failure is kept and said; nothing more is sent.
        profiling.answer(&due[0], &columns, Err("Out of memory".into()));
        assert_eq!(
            profiling.facts(3.0)[0].failed.as_deref(),
            Some("Out of memory")
        );
        assert!(
            profiling
                .due(Some(&key), None, &columns, false, 3.0)
                .0
                .is_empty()
        );
    }

    #[test]
    fn the_footers_null_counts_are_the_unfiltered_views_alone() {
        let columns = [column("orbit", "VARCHAR")];
        let mut profiling = Profiling::default();
        let all = key(1, 71_431, None);
        let (due, _) = profiling.due(Some(&all), Some("tycho/f.parquet"), &columns, false, 0.0);
        profiling.answer(
            &due[0],
            &columns,
            Ok(result(vec![
                ("name", strings(&[Some("orbit")])),
                ("nulls", ints(&[86])),
                ("nulls_known", Arc::new(BooleanArray::from(vec![true]))),
                ("lo", strings(&[None])),
                ("hi", strings(&[None])),
                ("range_known", Arc::new(BooleanArray::from(vec![false]))),
            ])),
        );
        assert_eq!(profiling.footer_nulls()["orbit"], (86, 71_431));
        let some = key(1, 71_431, Some("true"));
        profiling.due(Some(&some), Some("tycho/f.parquet"), &columns, false, 1.0);
        assert!(profiling.footer_nulls().is_empty());
    }

    #[test]
    fn what_the_context_knows_is_the_footers_and_every_rows_of_the_file_alone() {
        use crate::instructions::context::Known;
        let columns = [
            column("apogee_km", "DOUBLE"),
            column("inclination_deg", "DOUBLE"),
            column("orbit", "VARCHAR"),
        ];
        let mut profiling = Profiling::default();
        profiling.ask(vec!["inclination_deg".into(), "orbit".into()]);
        let all = key(1, 71_431, None);
        let (due, _) = profiling.due(Some(&all), Some("tycho/f.parquet"), &columns, false, 0.0);
        let footer = due.iter().find(|due| due.column.is_none()).unwrap().clone();
        profiling.answer(
            &footer,
            &columns,
            Ok(result(vec![
                (
                    "name",
                    strings(&[Some("apogee_km"), Some("inclination_deg")]),
                ),
                ("nulls", ints(&[61, 0])),
                (
                    "nulls_known",
                    Arc::new(BooleanArray::from(vec![true, true])),
                ),
                ("lo", strings(&[None, Some("0.0")])),
                ("hi", strings(&[None, Some("151.0")])),
                (
                    "range_known",
                    Arc::new(BooleanArray::from(vec![false, true])),
                ),
            ])),
        );
        let footer_only = |known: &HashMap<String, Known>| {
            known["apogee_km"]
                == Known {
                    nulls: Some(61),
                    range: None,
                }
                && known["inclination_deg"]
                    == Known {
                        nulls: Some(0),
                        range: Some(("0.0".into(), "151.0".into())),
                    }
        };
        assert!(footer_only(&profiling.known(true)));
        assert!(profiling.common(true).is_empty());
        // Every row read: its range over the footer's, its values common.
        let exact = |due: &[Due], name: &str| {
            due.iter()
                .find(|due| due.column.as_deref() == Some(name))
                .unwrap()
                .clone()
        };
        profiling.answer(
            &exact(&due, "inclination_deg"),
            &columns,
            Ok(figures(71_431, 6_382, 0.0, 150.97)),
        );
        let values = result(vec![
            ("n", ints(&[71_431, 71_431])),
            ("present", ints(&[71_345, 71_345])),
            ("distinct_values", ints(&[9, 9])),
            ("v", strings(&[Some("Low Earth"), Some("Geosynchronous")])),
            ("c", ints(&[60_000, 1_364])),
            ("repeated", ints(&[9, 9])),
        ]);
        profiling.answer(&exact(&due, "orbit"), &columns, Ok(values.clone()));
        let known = profiling.known(true);
        assert_eq!(
            known["inclination_deg"],
            Known {
                nulls: Some(0),
                range: Some(("0.0".into(), "150.97".into()))
            }
        );
        assert_eq!(known["orbit"].nulls, Some(86));
        assert_eq!(
            profiling.common(true)["orbit"],
            [
                ("Low Earth".to_owned(), 60_000),
                ("Geosynchronous".to_owned(), 1_364)
            ]
        );
        // A grouping's table: its profiles aren't the file's columns.
        assert!(footer_only(&profiling.known(false)));
        assert!(profiling.common(false).is_empty());
        // A filter: the footer is still the file's; a profile of the rows
        // in view isn't, until it's read of them, and then only its values.
        let some = key(1, 71_431, Some("true"));
        profiling.due(Some(&some), Some("tycho/f.parquet"), &columns, false, 1.0);
        assert!(footer_only(&profiling.known(true)));
        assert!(profiling.common(true).is_empty());
        let (due, _) = profiling.due(
            Some(&some),
            Some("tycho/f.parquet"),
            &columns,
            false,
            1.0 + PAUSE_MS,
        );
        profiling.answer(&exact(&due, "orbit"), &columns, Ok(values));
        assert!(footer_only(&profiling.known(true)));
        assert_eq!(profiling.common(true)["orbit"].len(), 2);
    }

    #[test]
    fn a_finite_range_never_stands_for_a_column_holding_an_infinity() {
        use crate::instructions::context::Known;
        let columns = [column("H", "DOUBLE")];
        let mut profiling = Profiling::default();
        profiling.ask(vec!["H".into()]);
        let all = key(1, 1_000, None);
        let (due, _) = profiling.due(Some(&all), Some("tycho/f.parquet"), &columns, false, 0.0);
        let footer = due.iter().find(|due| due.column.is_none()).unwrap().clone();
        let exact = due.iter().find(|due| due.column.is_some()).unwrap().clone();
        profiling.answer(
            &footer,
            &columns,
            Ok(result(vec![
                ("name", strings(&[Some("H")])),
                ("nulls", ints(&[0])),
                ("nulls_known", Arc::new(BooleanArray::from(vec![true]))),
                ("lo", strings(&[Some("0.0")])),
                ("hi", strings(&[Some("inf")])),
                ("range_known", Arc::new(BooleanArray::from(vec![true]))),
            ])),
        );
        // Every row read: 3 infinities, counted apart from its range.
        profiling.answer(
            &exact,
            &columns,
            Ok(result(vec![
                ("n", ints(&[1_000])),
                ("present", ints(&[1_000])),
                ("nonfinite", ints(&[3])),
                ("lo", strings(&[Some("0.0")])),
                ("hi", strings(&[Some("150.97")])),
                ("mean", strings(&[Some("68.6")])),
                ("median", strings(&[Some("70.0")])),
                ("distinct_values", ints(&[900])),
                ("lo_at", Arc::new(Float64Array::from(vec![0.0]))),
                ("hi_at", Arc::new(Float64Array::from(vec![150.97]))),
            ])),
        );
        assert_eq!(
            profiling.facts(1.0)[0].profile.as_ref().unwrap().nonfinite,
            3
        );
        assert_eq!(
            profiling.known(true)["H"],
            Known {
                nulls: Some(0),
                range: Some(("0.0".into(), "inf".into()))
            }
        );
    }

    #[test]
    fn null_counts_are_of_every_row_in_view_never_a_sample_or_the_file_beside_a_filter() {
        let columns = [column("H", "DOUBLE")];
        let mut profiling = Profiling::default();
        profiling.ask(vec!["H".into()]);
        let some = key(1, 42_323_121, Some(r#"("class" = 'MCA')"#));
        let (due, _) = profiling.due(Some(&some), None, &columns, false, 0.0);
        // 12 nulls in the sample.
        let sample = numeric_rows(200_000, 199_988, 0, 50, [9_999; BINS]);
        profiling.answer(&due[0], &columns, Ok(sample));
        assert_eq!(profiling.facts(1.0)[0].next, Some(Reading::Rows));
        assert!(profiling.null_counts().is_empty());
        let (due, _) = profiling.due(Some(&some), None, &columns, false, 2.0);
        profiling.answer(&due[0], &columns, Ok(figures(813_348, 2_735, 0.0, 1.0)));
        assert_eq!(profiling.null_counts()["H"], (0, 813_348));
        assert_eq!(profiling.facts(3.0)[0].next, Some(Reading::Shape));
        // The filters changed: what was read of the last rows isn't these.
        let other = key(1, 42_323_121, Some(r#"("class" = 'APO')"#));
        profiling.due(Some(&other), None, &columns, false, 4.0);
        assert!(profiling.null_counts().is_empty());
        assert_eq!(profiling.facts(5.0)[0].next, Some(Reading::Sample));
    }

    #[test]
    fn a_column_the_footer_has_no_row_for_costs_the_others_nothing() {
        // A nested column's name finds no row: a row of its own, no count,
        // known or not.
        let sql = footer_sql("tycho/f.parquet", &[column("tags", "VARCHAR[]")]).unwrap();
        assert!(
            sql.contains(
                "count(m.path_in_schema) > 0 AND count(m.path_in_schema) = count(stats_null_count)"
            ),
            "{sql}"
        );
        assert!(
            sql.contains("FROM (VALUES ('tags')) AS c(name) LEFT JOIN m"),
            "{sql}"
        );
        let footer = read_footer(&result(vec![
            ("name", strings(&[Some("tags"), Some("orbit")])),
            ("nulls", Arc::new(Int64Array::from(vec![None, Some(86)]))),
            (
                "nulls_known",
                Arc::new(BooleanArray::from(vec![true, true])),
            ),
            ("lo", strings(&[None, None])),
            ("hi", strings(&[None, None])),
            (
                "range_known",
                Arc::new(BooleanArray::from(vec![false, false])),
            ),
        ]))
        .unwrap();
        assert_eq!(
            (footer["tags"].nulls, footer["orbit"].nulls),
            (None, Some(86))
        );
        // An infinite end is no range.
        let sql = footer_sql(
            "tycho/f.parquet",
            &[column("H", "DOUBLE"), column("d", "DATE")],
        )
        .unwrap();
        assert!(
            sql.contains("isfinite(CAST(max(TRY_CAST(stats_max AS DOUBLE)) AS DOUBLE))"),
            "{sql}"
        );
        assert!(
            sql.contains("isfinite(min(TRY_CAST(stats_min AS DATE)))"),
            "{sql}"
        );
    }

    #[test]
    fn the_footer_reads_one_arm_a_type_not_a_column() {
        // Its arms grow with the file's types, never its columns: each reads
        // the metadata's copy, and WebKit's stack ends a long list of them.
        let mut columns: Vec<ColumnInfo> = (0..1_000)
            .map(|i| {
                let data_type = ["DOUBLE", "INTEGER", "DATE", "VARCHAR", "BOOLEAN"][i % 5];
                column(&format!("c{i}"), data_type)
            })
            .collect();
        columns.push(column("tags", "VARCHAR[]"));
        let sql = footer_sql("tycho/f.parquet", &columns).unwrap();
        // DOUBLE, INTEGER, DATE, and one arm for the rest.
        assert_eq!(sql.matches("LEFT JOIN m").count(), 4, "{sql}");
        assert_eq!(sql.matches("MATERIALIZED").count(), 1);
        assert!(sql.contains("TRY_CAST(stats_min AS INTEGER)"), "{sql}");
        // The rest's arm lists text, booleans, and the nested column alike.
        assert!(
            sql.contains("('c3'), ('c4'), ('c8'), ('c9')") && sql.contains("('tags')"),
            "{sql}"
        );
        // A type a column, as many decimals' scales can be: past
        // `RANGE_ARMS` types, a column's null count alone, in the rest's arm.
        let columns: Vec<ColumnInfo> = (0..200)
            .map(|i| column(&format!("d{i}"), &format!("DECIMAL(38,{})", i % 100)))
            .chain([column("t", "VARCHAR")])
            .collect();
        let sql = footer_sql("tycho/f.parquet", &columns).unwrap();
        assert_eq!(sql.matches("LEFT JOIN m").count(), RANGE_ARMS + 1);
        assert!(sql.contains("AS DECIMAL(38,31))"), "{sql}");
        assert!(!sql.contains("AS DECIMAL(38,32))"), "{sql}");
        // d32 and d132 lead the rest's arm, the text column with them.
        assert!(
            sql.contains("(VALUES ('d32'), ('d33')") && sql.contains("('d132')"),
            "{sql}"
        );
        assert!(sql.contains("('d31'), ('d131'))"), "{sql}");
    }

    #[test]
    fn another_tables_profiles_never_speak_for_a_csv_loading() {
        let columns = [column("name", "VARCHAR")];
        let mut profiling = Profiling::default();
        profiling.ask(vec!["name".into()]);
        let parquet = key(1, 100, None);
        let (due, _) = profiling.due(
            Some(&parquet),
            Some("tycho/f.parquet"),
            &columns,
            false,
            0.0,
        );
        let values = result(vec![
            ("n", ints(&[100])),
            ("present", ints(&[100])),
            ("distinct_values", ints(&[1])),
            ("v", strings(&[Some("x")])),
            ("c", ints(&[100])),
            ("repeated", ints(&[1])),
        ]);
        let exact = due.iter().find(|due| due.column.is_some()).unwrap();
        profiling.answer(exact, &columns, Ok(values));
        assert!(profiling.facts(1.0)[0].profile.is_some());
        let csv = Key {
            table: 2,
            scan: Scan::relation("SELECT 1", 10),
        };
        profiling.due(Some(&csv), None, &columns, true, 2.0);
        let facts = &profiling.facts(2.0)[0];
        assert_eq!(
            (facts.profile.clone(), facts.waiting),
            (None, Some(Waiting::Loading))
        );
        assert!(profiling.footer_nulls().is_empty());
    }

    #[test]
    fn a_column_the_file_doesnt_have_is_said_and_never_read() {
        let mut profiling = Profiling::default();
        profiling.ask(vec!["nope".into()]);
        let (due, _) = profiling.due(
            Some(&key(1, 10, None)),
            None,
            &[column("H", "DOUBLE")],
            false,
            0.0,
        );
        assert!(due.is_empty());
        let facts = &profiling.facts(0.0)[0];
        assert!(!facts.reading);
        assert_eq!(facts.failed.as_deref(), Some("there's no column nope"));
    }

    #[test]
    fn a_scroll_wakes_the_profile_when_its_wait_is_over() {
        let columns = [column("H", "DOUBLE")];
        let mut profiling = Profiling::default();
        profiling.ask(vec!["H".into()]);
        let key = key(1, 10, None);
        profiling.due(Some(&key), None, &columns, false, 0.0);
        assert!(profiling.take_changed());
        profiling.scrolled(100.0);
        assert!(profiling.take_changed());
        let (_, wake) = profiling.due(Some(&key), None, &columns, false, 150.0);
        assert_eq!(wake, Some(100.0 + SCROLL_MS));
        assert_eq!(profiling.facts(150.0)[0].waiting, Some(Waiting::Scrolling));
    }

    #[test]
    fn a_profile_asked_while_scrolling_is_woken_when_the_scroll_is_over() {
        let columns = [column("H", "DOUBLE")];
        let mut profiling = Profiling::default();
        profiling.scrolled(100.0);
        profiling.ask(vec!["H".into()]);
        let (due, wake) = profiling.due(Some(&key(1, 10, None)), None, &columns, false, 150.0);
        assert_eq!(due.len(), 1);
        assert_eq!(profiling.facts(150.0)[0].waiting, Some(Waiting::Scrolling));
        assert_eq!(wake, Some(100.0 + SCROLL_MS));
    }

    #[test]
    fn only_a_scroll_that_starts_a_wait_has_the_sync_do_anything() {
        let columns = [column("H", "DOUBLE")];
        let mut profiling = Profiling::default();
        // Nothing out: a scroll changes nothing a sync would see.
        profiling.scrolled(0.0);
        assert!(!profiling.take_changed());
        profiling.ask(vec!["H".into()]);
        profiling.due(Some(&key(1, 10, None)), None, &columns, false, 1_000.0);
        assert!(profiling.take_changed());
        profiling.scrolled(1_000.0);
        assert!(profiling.take_changed());
        for frame in 1..30 {
            profiling.scrolled(1_000.0 + 16.0 * f64::from(frame));
            assert!(!profiling.take_changed(), "frame {frame}");
        }
        // Its end is scheduled from the last move.
        let (_, wake) = profiling.due(Some(&key(1, 10, None)), None, &columns, false, 1_500.0);
        assert_eq!(wake, Some(1_000.0 + 16.0 * 29.0 + SCROLL_MS));
        // A scroll after that one settled starts another wait.
        profiling.scrolled(3_000.0);
        assert!(profiling.take_changed());
    }

    #[test]
    fn a_scroll_is_the_thumb_moved_on_one_table_with_the_same_rows() {
        let bounds = |y: f32, h: f32| Bounds {
            origin: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(y)),
            size: gpui_kit::size(gpui_kit::px(10.), gpui_kit::px(h)),
        };
        let track = bounds(0., 800.);
        let mut profiling = Profiling::default();
        profiling.scrollbar(1, 100, track, bounds(300., 40.), 0.0);
        // Another table's first report, its thumb at the top: no scroll.
        profiling.scrollbar(2, 100, track, bounds(0., 40.), 10.0);
        assert_eq!(profiling.scrolled, None);
        // New rows (another size) or a resize (another track): no scroll.
        profiling.scrollbar(2, 90, track, bounds(20., 60.), 20.0);
        profiling.scrollbar(2, 90, bounds(0., 700.), bounds(30., 60.), 30.0);
        assert_eq!(profiling.scrolled, None);
        // A filter on a large table: the thumb at its least size, moved to
        // the top by the new rows, isn't a scroll.
        profiling.scrollbar(2, 42_000_000, bounds(0., 700.), bounds(300., 24.), 35.0);
        profiling.scrollbar(2, 813_348, bounds(0., 700.), bounds(0., 24.), 36.0);
        assert_eq!(profiling.scrolled, None);
        // The same thumb moved on the same track, whatever moved it.
        profiling.scrollbar(2, 813_348, bounds(0., 700.), bounds(90., 24.), 40.0);
        assert_eq!(profiling.scrolled, Some(40.0));
    }

    #[test]
    fn a_failed_profile_is_read_again_when_it_is_asked_again() {
        let columns = [column("H", "DOUBLE")];
        let mut profiling = Profiling::default();
        let key = key(1, 10, None);
        profiling.ask(vec!["H".into()]);
        let (due, _) = profiling.due(Some(&key), None, &columns, false, 0.0);
        profiling.answer(&due[0], &columns, Err("out of memory".into()));
        assert_eq!(
            profiling.facts(1.0)[0].failed.as_deref(),
            Some("out of memory")
        );
        // Still open: said, not sent again.
        profiling.ask(vec!["H".into()]);
        assert!(
            profiling
                .due(Some(&key), None, &columns, false, 2.0)
                .0
                .is_empty()
        );
        // Closed, then asked again: read again.
        profiling.ask(Vec::new());
        profiling.due(Some(&key), None, &columns, false, 3.0);
        profiling.ask(vec!["H".into()]);
        let (due, _) = profiling.due(Some(&key), None, &columns, false, 4.0);
        assert_eq!(due.len(), 1);
        assert_eq!(profiling.facts(4.0)[0].failed, None);
    }

    #[test]
    fn filters_that_cant_be_written_read_nothing_and_say_why() {
        let columns = [column("H", "DOUBLE"), column("e", "DOUBLE")];
        let mut profiling = Profiling::default();
        let scan = || Scan::parquet("tycho/f.parquet", 10);
        let some = profiling.key_of(1, scan(), Ok(Some(r#"("H" > 1)"#.into())));
        profiling.ask(vec!["H".into()]);
        let (due, _) = profiling.due(Some(&some), Some("tycho/f.parquet"), &columns, false, 0.0);
        assert_eq!(due.len(), 2);
        // A column retyped since: the rows in view aren't known. Nothing is
        // read, what's out is no longer out (so canceled), an ask is kept,
        // and each column says why; the footer speaks for no filtered view.
        let refused = profiling.key_of(1, scan(), Err("there's no column H".into()));
        profiling.ask(vec!["H".into(), "e".into()]);
        let (due, _) = profiling.due(
            Some(&refused),
            Some("tycho/f.parquet"),
            &columns,
            false,
            1.0,
        );
        assert!(due.iter().all(|due| due.column.is_none()));
        assert!(!profiling.entries["H"].out);
        let facts = profiling.facts(1.0);
        assert!(facts.iter().all(|facts| facts.failed.as_deref()
            == Some("the filters can't be read: there's no column H")
            && facts.profile.is_none()
            && !facts.reading));
        assert!(profiling.footer_nulls().is_empty());
        // Written again: `e`, never read, at once; `H`, read before of
        // these rows' table, after the pause.
        let again = profiling.key_of(1, scan(), Ok(Some(r#"("H" > 2)"#.into())));
        let (due, _) = profiling.due(Some(&again), Some("tycho/f.parquet"), &columns, false, 2.0);
        assert_eq!(
            due.iter()
                .filter_map(|due| due.column.as_deref())
                .collect::<Vec<_>>(),
            ["e"]
        );
        let (due, _) = profiling.due(
            Some(&again),
            Some("tycho/f.parquet"),
            &columns,
            false,
            2.0 + PAUSE_MS,
        );
        assert_eq!(
            due.iter()
                .filter_map(|due| due.column.as_deref())
                .collect::<Vec<_>>(),
            ["H"]
        );
    }

    #[test]
    fn a_closed_file_forgets_the_columns_asked_and_an_ask_while_opening_is_kept() {
        let columns = [column("H", "DOUBLE")];
        let mut profiling = Profiling::default();
        profiling.ask(vec!["H".into()]);
        profiling.due(Some(&key(1, 10, None)), None, &columns, false, 0.0);
        // Closed: forgotten, so a column of the same name in the next file
        // isn't read.
        profiling.forget();
        profiling.due(None, None, &[], false, 1.0);
        let (due, _) = profiling.due(Some(&key(2, 10, None)), None, &columns, false, 2.0);
        assert!(due.is_empty() && profiling.asked().is_empty());
        // Asked while the next file opens (no key, render after render):
        // read once it's open.
        profiling.forget();
        profiling.ask(vec!["H".into()]);
        profiling.due(None, None, &[], false, 3.0);
        profiling.due(None, None, &[], false, 4.0);
        let (due, _) = profiling.due(Some(&key(3, 10, None)), None, &columns, false, 5.0);
        assert_eq!(due.len(), 1);
    }

    #[test]
    fn a_query_out_says_which_foreground_query_it_waits_behind() {
        let columns = [column("H", "DOUBLE")];
        let mut profiling = Profiling::default();
        profiling.set_foreground(Some(Waiting::Find));
        profiling.ask(vec!["H".into()]);
        // Nothing out yet: nothing waits.
        assert_eq!(profiling.facts(0.0)[0].waiting, None);
        profiling.due(Some(&key(1, 10, None)), None, &columns, false, 0.0);
        profiling.scrolled(0.0);
        assert_eq!(profiling.facts(1.0)[0].waiting, Some(Waiting::Find));
        profiling.set_foreground(Some(Waiting::Sort));
        assert_eq!(profiling.facts(1.0)[0].waiting, Some(Waiting::Sort));
        profiling.set_foreground(None);
        assert_eq!(profiling.facts(1.0)[0].waiting, Some(Waiting::Scrolling));
        assert_eq!(Waiting::Filter.words(), "waiting for the filter to finish");
    }

    #[test]
    fn a_small_source_is_read_whole_and_a_large_one_sampled_by_its_rows() {
        assert_eq!(
            Scan::parquet("tycho/f.parquet", 71_431).sample_percent(),
            None
        );
        assert_eq!(
            Scan::parquet("tycho/f.parquet", SMALL_ROWS).sample_percent(),
            None
        );
        // 200,000 of 4,702,569 is 4.25%: 4.3, rounded up.
        assert_eq!(
            Scan::parquet("tycho/f.parquet", 4_702_569).sample_percent(),
            Some(4.3)
        );
        // Of 42,323,121, 0.4726%: 0.48.
        assert_eq!(
            Scan::parquet("tycho/f.parquet", 42_323_121).sample_percent(),
            Some(0.48)
        );
        // Never under 0.01%.
        assert_eq!(
            Scan::parquet("tycho/f.parquet", 1 << 40).sample_percent(),
            Some(0.01)
        );
    }

    #[test]
    fn a_samples_windows_weigh_every_stretch_the_same() {
        let rows = 13_000_000;
        let windows = sample_windows(rows);
        assert_eq!(windows, sample_windows(rows));
        let read: u64 = windows.iter().map(|window| window.end - window.start).sum();
        assert!((SAMPLE_ROWS..SAMPLE_ROWS + WINDOW_ROWS).contains(&read));
        assert!(windows.last().unwrap().end <= rows);
        assert!(windows.windows(2).all(|pair| pair[0].end <= pair[1].start));
        // Each tenth of the rows gives a tenth of the sample, give or take
        // a window at either edge.
        for tenth in 0..10 {
            let (from, to) = (tenth * rows / 10, (tenth + 1) * rows / 10);
            let given: u64 = windows
                .iter()
                .map(|window| window.end.min(to).saturating_sub(window.start.max(from)))
                .sum();
            assert!(
                given.abs_diff(read / 10) <= 2 * WINDOW_ROWS,
                "{tenth}: {given}"
            );
        }
        // Its share is what is read, and the exact stage reads every row.
        let scan = Scan::relation("SELECT 1", rows).sampled("SELECT 2", read);
        assert_eq!(
            scan.sample_percent(),
            Some(read as f64 / rows as f64 * 100.0)
        );
        let h = column("H", "DOUBLE");
        let sample = sample_sql(&scan, &h, 1.5);
        assert!(sample.contains("FROM (SELECT 2)") && !sample.contains("TABLESAMPLE"));
        assert!(exact_sql(&scan, &h).contains("FROM (SELECT 1)"));
    }

    /// `epoch` and `isfinite` of a zoned time are the ICU extension's.
    #[test]
    fn a_zoned_time_is_read_as_its_utc_timestamp() {
        let at = column("at", "TIMESTAMP WITH TIME ZONE");
        let scan = Scan::parquet("tycho/f.parquet", 10);
        for sql in [exact_sql(&scan, &at), sample_sql(&scan, &at, 1.0)] {
            assert!(sql.contains("CAST(\"at\" AS TIMESTAMP) AS v"), "{sql}");
            assert!(sql.contains("AS VARCHAR) || '+00' AS lo"), "{sql}");
        }
        let footer = footer_sql("tycho/f.parquet", &[at]).unwrap();
        assert!(
            footer.contains("TRY_CAST(stats_min AS TIMESTAMP)")
                && footer.contains("|| '+00' AS lo"),
            "{footer}"
        );
    }

    #[test]
    fn a_filter_is_a_case_the_scan_cant_push_down() {
        let scan =
            Scan::parquet("tycho/f.parquet", 10).filtered(Some(r#"("class" = 'MCA')"#.into()));
        let sql = exact_sql(&scan, &column("H", "DOUBLE"));
        assert!(
            sql.contains(r#"CASE WHEN ("class" = 'MCA') THEN true ELSE false END AS k"#),
            "{sql}"
        );
        assert!(sql.contains(") WHERE k)"), "{sql}");
        assert!(!sql.contains(r#"WHERE ("class""#), "{sql}");
        // Unfiltered, no condition at all.
        let sql = exact_sql(
            &Scan::parquet("tycho/f.parquet", 10),
            &column("H", "DOUBLE"),
        );
        assert!(!sql.contains("WHERE k"), "{sql}");
    }

    /// A view whose index is read for its condition: every stage by the
    /// source's row numbers, the condition written nowhere; an unfiltered
    /// view, and a source whose rows aren't numbered, as without one.
    #[test]
    fn a_views_index_is_read_in_place_of_its_condition() {
        let h = column("H", "DOUBLE");
        let index = Some("tycho_view.v0");
        let again = || Some("EXISTS (SELECT 1)".to_owned());
        let stages = |scan: &Scan| {
            [
                sample_sql(scan, &h, 1.5),
                exact_sql(scan, &h),
                bins_sql(scan, &h, 1.0, 2.0).unwrap(),
                scan.kept_columns(&[("1".into(), "a".into())]),
            ]
        };
        let file = || Scan::parquet("tycho/f.parquet", 10);
        let csv = || Scan::numbered("SELECT 1", 10).sampled("SELECT 2", 5);
        for (scan, row, from) in [
            (
                file(),
                "file_row_number",
                "read_parquet('tycho/f.parquet', file_row_number = true)",
            ),
            (csv(), "__seiza_row", "(SELECT 1)"),
        ] {
            let sql = stages(&scan.filtered(again()).indexed(index));
            for sql in &sql {
                assert!(!sql.contains("EXISTS"), "{sql}");
                assert!(
                    sql.contains(&format!(
                        "CASE WHEN {row} IN (SELECT __seiza_row FROM tycho_view.v0) THEN"
                    )),
                    "{sql}"
                );
            }
            for sql in &sql[1..] {
                assert!(sql.contains(from), "{sql}");
            }
        }
        // The sample's own source: the file's, numbered; a CSV's windows.
        let sampled = |scan: Scan| stages(&scan.filtered(again()).indexed(index))[0].clone();
        assert!(sampled(file()).contains("file_row_number = true) TABLESAMPLE 1.5%"));
        assert!(sampled(csv()).contains("FROM (SELECT 2)"));
        // Nothing to keep by, and rows with no number.
        assert_eq!(stages(&file().indexed(index)), stages(&file()));
        let stored = || Scan::grouped("SELECT 1", 10).filtered(again());
        assert_eq!(stages(&stored().indexed(index)), stages(&stored()));
        // How a scan is read is no part of what it reads.
        let plain = file().filtered(again());
        assert_eq!(plain.clone().indexed(index), plain);
        assert_ne!(file().indexed(index), plain);
    }

    /// The same rows, their index built again under another name (or gone):
    /// what was read stays, what's left is read by it, and a read that
    /// failed over the one that went is sent again.
    #[test]
    fn an_index_built_again_reads_no_profile_again() {
        let columns = vec![column("H", "DOUBLE")];
        let key = |index| Key {
            table: 1,
            scan: Scan::parquet("tycho/f.parquet", 10)
                .filtered(Some("EXISTS (SELECT 1)".into()))
                .indexed(index),
        };
        let mut profiling = Profiling::default();
        profiling.ask(vec!["H".into()]);
        let (first, second) = (key(Some("v0")), key(Some("v1")));
        let due = |profiling: &mut Profiling, key: &Key| {
            profiling.due(Some(key), None, &columns, false, 0.0).0
        };
        let sent = due(&mut profiling, &first);
        assert_eq!(sent.len(), 1);
        assert!(sent[0].sql.contains("FROM v0)"), "{}", sent[0].sql);
        // Out still: nothing more is sent for the same rows. It fails once
        // they're read by another index: sent again by that one.
        assert!(due(&mut profiling, &second).is_empty());
        profiling.answer(&sent[0], &columns, Err("v0 is gone".into()));
        let sent = due(&mut profiling, &second);
        assert_eq!(sent.len(), 1);
        assert!(sent[0].sql.contains("FROM v1)"), "{}", sent[0].sql);
        // Failed over the index they're read by still, it stays failed.
        profiling.answer(&sent[0], &columns, Err("v1 is gone".into()));
        assert!(due(&mut profiling, &second).is_empty(), "it failed");
        // The index gone, then back: read again, by what there is.
        let sent = due(&mut profiling, &key(None));
        assert_eq!(sent.len(), 1);
        assert!(sent[0].sql.contains("EXISTS"), "{}", sent[0].sql);
        profiling.answer(&sent[0], &columns, Err("it fails".into()));
        let sent = due(&mut profiling, &first);
        assert_eq!(sent.len(), 1);
        assert!(sent[0].sql.contains("FROM v0)"), "{}", sent[0].sql);
    }

    #[test]
    fn names_and_files_are_quoted() {
        let scan = Scan::parquet("tycho/it's.parquet", 10);
        let odd = column(r#"say "hi""#, "VARCHAR");
        let sql = exact_sql(&scan, &odd);
        assert!(sql.contains(r#""say ""hi""""#), "{sql}");
        assert!(sql.contains("read_parquet('tycho/it''s.parquet')"), "{sql}");
        let footer = footer_sql("tycho/it's.parquet", &[odd]).unwrap();
        assert!(footer.contains(r#"(VALUES ('say "hi"'))"#), "{footer}");
        assert!(
            footer.contains("parquet_metadata('tycho/it''s.parquet')"),
            "{footer}"
        );
    }

    #[test]
    fn a_sample_is_taken_on_the_source_and_the_bins_are_numbers() {
        let scan = Scan::parquet("tycho/f.parquet", 42_323_121);
        let sql = sample_sql(&scan, &column("H", "DOUBLE"), 0.48);
        assert!(
            sql.contains("FROM read_parquet('tycho/f.parquet') TABLESAMPLE 0.48% (system, 42)"),
            "{sql}"
        );
        assert!(sql.contains("range(20)"), "{sql}");
        let bins = bins_sql(&scan, &column("first_obs", "DATE"), -5e9, 1.8e9).unwrap();
        assert!(bins.contains("epoch(v)"), "{bins}");
        assert!(bins.contains("CAST(-5000000000.0 AS DOUBLE)"), "{bins}");
        assert_eq!(bins_sql(&scan, &column("class", "VARCHAR"), 0.0, 1.0), None);
    }

    #[test]
    fn text_kinds_not_stored_as_text_are_read_as_text() {
        let scan = Scan::parquet("tycho/f.parquet", 10);
        assert!(
            exact_sql(&scan, &column("crewed", "BOOLEAN")).contains(r#"CAST("crewed" AS VARCHAR)"#)
        );
        assert!(!exact_sql(&scan, &column("orbit", "VARCHAR")).contains("CAST(\"orbit\""));
    }

    #[test]
    fn the_footer_gives_a_range_only_when_every_row_group_has_both_ends() {
        let footer = read_footer(&result(vec![
            (
                "name",
                strings(&[Some("apogee_km"), Some("inclination_deg"), Some("orbit")]),
            ),
            ("nulls", ints(&[1, 1, 86])),
            (
                "nulls_known",
                Arc::new(BooleanArray::from(vec![true, true, true])),
            ),
            ("lo", strings(&[Some("-4788696.0"), Some("0.0"), None])),
            ("hi", strings(&[Some("3971603.0"), Some("150.97"), None])),
            (
                "range_known",
                Arc::new(BooleanArray::from(vec![false, true, false])),
            ),
        ]))
        .unwrap();
        assert_eq!(
            footer["apogee_km"],
            FooterColumn {
                nulls: Some(1),
                range: None
            }
        );
        assert_eq!(
            footer["inclination_deg"].profile(71_431).hi.as_deref(),
            Some("150.97")
        );
        assert_eq!(footer["orbit"].nulls, Some(86));
    }

    fn numeric_rows(
        n: i64,
        present: i64,
        nonfinite: i64,
        distinct: i64,
        counts: [i64; BINS],
    ) -> QueryResult {
        let repeat = |value: i64| ints(&[value; BINS]);
        let text = |value: &str| strings(&[Some(value); BINS]);
        result(vec![
            ("n", repeat(n)),
            ("present", repeat(present)),
            ("nonfinite", repeat(nonfinite)),
            ("lo", text("0.0")),
            ("hi", text("150.97")),
            ("mean", text("62.869")),
            ("median", text("53.22")),
            ("distinct_values", repeat(distinct)),
            (
                "bin",
                Arc::new(Int32Array::from((0..BINS as i32).collect::<Vec<_>>())),
            ),
            ("c", ints(&counts)),
            ("lo_at", Arc::new(Float64Array::from(vec![0.0; BINS]))),
            ("hi_at", Arc::new(Float64Array::from(vec![150.97; BINS]))),
        ])
    }

    #[test]
    fn a_samples_distinct_count_is_a_floor_or_all_unique() {
        let inclination = column("inclination_deg", "DOUBLE");
        let mut counts = [0; BINS];
        counts[0] = 400;
        let profile =
            read_sample(&inclination, 0.48, &numeric_rows(1000, 999, 0, 400, counts)).unwrap();
        assert_eq!(profile.stage, Stage::Sample(0.48));
        assert_eq!(profile.nulls, Some(1));
        assert_eq!(profile.distinct, Some(Distinct::AtLeast(400)));
        assert_eq!(profile.median.as_deref(), Some("53.22"));
        assert!(matches!(&profile.shape, Some(Shape::Bins(bins)) if bins[0] == 400));
        // The bins' range, as positions, for the filter editor's bars.
        assert_eq!(profile.span, Some((0.0, 150.97)));
        // Every finite value differs: likely an ID, not a floor.
        let profile =
            read_sample(&inclination, 0.48, &numeric_rows(1000, 999, 9, 990, counts)).unwrap();
        assert_eq!(profile.distinct, Some(Distinct::AllUnique(990)));
        assert_eq!(profile.nonfinite, 9);
    }

    #[test]
    fn a_text_columns_values_are_read_most_first_and_none_is_no_value() {
        let orbit = column("orbit", "VARCHAR");
        let values = result(vec![
            ("n", ints(&[29_118, 29_118])),
            ("present", ints(&[29_035, 29_035])),
            ("distinct_values", ints(&[9, 9])),
            ("v", strings(&[Some("Low Earth"), Some("Geosynchronous")])),
            ("c", ints(&[26_382, 1_364])),
            ("repeated", ints(&[10, 10])),
        ]);
        let (profile, range) = read_exact(&orbit, &values).unwrap();
        assert_eq!(range, None);
        assert_eq!(profile.nulls, Some(83));
        assert_eq!(profile.distinct, Some(Distinct::Exact(9)));
        // The null group repeats too, as `duplicates` counts it.
        assert_eq!(profile.repeated, Some(10));
        assert_eq!(
            profile.shape,
            Some(Shape::Top(vec![
                ("Low Earth".into(), 26_382),
                ("Geosynchronous".into(), 1_364)
            ]))
        );
        // Every value null: the figures, and no values.
        let empty = result(vec![
            ("n", ints(&[5])),
            ("present", ints(&[0])),
            ("distinct_values", ints(&[0])),
            ("v", strings(&[None])),
            ("c", Arc::new(Int64Array::from(vec![None::<i64>]))),
            ("repeated", ints(&[1])),
        ]);
        let (profile, _) = read_exact(&orbit, &empty).unwrap();
        assert_eq!(profile.nulls, Some(5));
        assert_eq!(profile.repeated, Some(1));
        assert_eq!(profile.shape, Some(Shape::Top(Vec::new())));
    }

    #[test]
    fn a_nested_column_is_one_read_and_never_a_count_of_values() {
        for data_type in crate::nested::TYPES {
            let column = column("tags", data_type);
            // A remote file's figure of its stage counts one read.
            assert!(!reads_bins(&column), "{data_type}");
            let scan = Scan::parquet("tycho/f.parquet", 10).filtered(Some("(id = 1)".into()));
            assert_eq!(bins_sql(&scan, &column, 0.0, 1.0), None);
            let exact = exact_sql(&scan, &column);
            let sample = sample_sql(&scan, &column, 1.0);
            for sql in [&exact, &sample] {
                assert_eq!(sql.matches("read_parquet(").count(), 1, "{sql}");
                assert!(sql.contains("CASE WHEN"), "{sql}");
            }
            assert!(sample.contains("TABLESAMPLE 1% (system, 42)"));
        }
        // The bar's line of one whose profile has no count is its type's.
        let lengths = Profile {
            shape: Some(Shape::Lengths(Lengths {
                lists: 2,
                lo: 1,
                hi: 2,
                median: 1,
                at_median: 1,
                bins: vec![1, 1],
            })),
            ..FooterColumn::default().profile(2)
        };
        assert_eq!(line(&column("tags", "VARCHAR[]"), &lengths), None);
    }

    #[test]
    fn a_struct_whose_type_isnt_read_is_profiled_as_text() {
        let scan = Scan::parquet("tycho/f.parquet", 10);
        let sql = exact_sql(&scan, &column("pair", "STRUCT(INTEGER, INTEGER)"));
        assert!(sql.contains("CAST(\"pair\" AS VARCHAR)"), "{sql}");
        assert!(!sql.contains("struct_extract_at"), "{sql}");
    }

    #[test]
    fn a_grouped_views_nested_key_is_profiled_as_the_text_its_table_holds() {
        let scan = Scan::grouped("SELECT * FROM tycho_view.g1", 10);
        for data_type in crate::nested::TYPES {
            let key = column("tags", data_type);
            for sql in [exact_sql(&scan, &key), sample_sql(&scan, &key, 1.0)] {
                assert!(sql.contains("CAST(\"tags\" AS VARCHAR)"), "{sql}");
                // A JSON key's text is JSON still, read by what it holds.
                assert_eq!(sql.contains("json_keys"), *data_type == "JSON", "{sql}");
            }
        }
    }

    #[test]
    fn an_exact_number_gives_its_range_to_bin_over_and_then_its_bins() {
        let apogee = column("apogee_km", "DOUBLE");
        let figures = result(vec![
            ("n", ints(&[71_431])),
            ("present", ints(&[71_430])),
            ("nonfinite", ints(&[51])),
            ("lo", strings(&[Some("-4788696.0")])),
            ("hi", strings(&[Some("3971603.0")])),
            ("mean", strings(&[Some("5506.67")])),
            ("median", strings(&[Some("588.0")])),
            ("distinct_values", ints(&[7_931])),
            ("lo_at", Arc::new(Float64Array::from(vec![-4_788_696.0]))),
            ("hi_at", Arc::new(Float64Array::from(vec![3_971_603.0]))),
        ]);
        let (profile, range) = read_exact(&apogee, &figures).unwrap();
        assert_eq!((profile.nonfinite, profile.nulls), (51, Some(1)));
        assert_eq!(profile.distinct, Some(Distinct::Exact(7_931)));
        assert_eq!(range, Some((-4_788_696.0, 3_971_603.0)));
        let bins = read_bins(&result(vec![
            ("bin", Arc::new(Int32Array::from(vec![10, 19]))),
            ("c", ints(&[65_934, 2])),
        ]))
        .unwrap();
        let Shape::Bins(bins) = bins else { panic!() };
        assert_eq!(
            (bins[10], bins[19], bins.iter().sum::<u64>()),
            (65_934, 2, 65_936)
        );
    }

    #[test]
    fn a_columns_line_in_the_bar_is_its_range_or_its_values_where_read() {
        let columns = [
            column("launch_date", "DATE"),
            column("launch_time", "TIMESTAMP"),
            column("inclination_deg", "DOUBLE"),
            column("orbit", "VARCHAR"),
        ];
        let mut profiling = Profiling::default();
        profiling.ask(vec!["orbit".into()]);
        let all = key(1, 71_431, None);
        let (due, _) = profiling.due(Some(&all), Some("tycho/f.parquet"), &columns, false, 0.0);
        let footer = due.iter().find(|due| due.column.is_none()).unwrap().clone();
        let orbit = due.iter().find(|due| due.column.is_some()).unwrap().clone();
        assert!(profiling.lines(&columns).is_empty());
        let before = profiling.revision();
        profiling.answer(
            &footer,
            &columns,
            Ok(result(vec![
                (
                    "name",
                    strings(&[
                        Some("launch_date"),
                        Some("launch_time"),
                        Some("inclination_deg"),
                    ]),
                ),
                ("nulls", ints(&[0, 0, 3])),
                ("nulls_known", Arc::new(BooleanArray::from(vec![true; 3]))),
                (
                    "lo",
                    strings(&[Some("1957-10-04"), Some("1957-10-04 19:28:34"), Some("0.0")]),
                ),
                (
                    "hi",
                    strings(&[
                        Some("2026-11-22"),
                        Some("2026-11-22 03:00:00"),
                        Some("179.6"),
                    ]),
                ),
                ("range_known", Arc::new(BooleanArray::from(vec![true; 3]))),
            ])),
        );
        assert!(profiling.revision() > before);
        profiling.answer(
            &orbit,
            &columns,
            Ok(result(vec![
                ("n", ints(&[71_431, 71_431])),
                ("present", ints(&[71_345, 71_345])),
                ("distinct_values", ints(&[46, 46])),
                ("v", strings(&[Some("LEO/I"), Some("GEO/S")])),
                ("c", ints(&[40_000, 2_000])),
                ("repeated", ints(&[46, 46])),
            ])),
        );
        let lines = profiling.lines(&columns);
        assert_eq!(lines["launch_date"], "1957-10-04 to 2026-11-22");
        assert_eq!(lines["launch_time"], "1957 to 2026");
        assert_eq!(lines["inclination_deg"], "0.0 to 179.6");
        assert_eq!(lines["orbit"], "46 values");
        // Filtered: the footer no longer speaks, and the column read of
        // every row isn't of these rows.
        let some = key(1, 71_431, Some("true"));
        profiling.due(Some(&some), Some("tycho/f.parquet"), &columns, false, 1.0);
        assert!(profiling.lines(&columns).is_empty());
    }

    #[test]
    fn a_samples_range_is_never_a_columns_line_and_a_closed_files_lines_go_with_it() {
        let columns = [column("H", "DOUBLE")];
        let mut profiling = Profiling::default();
        profiling.ask(vec!["H".into()]);
        let all = key(1, 42_323_121, None);
        let (due, _) = profiling.due(Some(&all), Some("tycho/f.parquet"), &columns, false, 0.0);
        let footer = due.iter().find(|due| due.column.is_none()).unwrap().clone();
        let sample = due.iter().find(|due| due.column.is_some()).unwrap().clone();
        profiling.answer(
            &footer,
            &columns,
            Ok(result(vec![
                ("name", strings(&[Some("H")])),
                ("nulls", ints(&[0])),
                ("nulls_known", Arc::new(BooleanArray::from(vec![true]))),
                ("lo", strings(&[Some("-1.5")])),
                ("hi", strings(&[Some("33.2")])),
                ("range_known", Arc::new(BooleanArray::from(vec![true]))),
            ])),
        );
        // The sample's narrower range doesn't replace the footer's.
        profiling.answer(
            &sample,
            &columns,
            Ok(numeric_rows(200_000, 200_000, 0, 2_000, [10_000; BINS])),
        );
        assert!(matches!(
            profiling.facts(1.0)[0].profile.as_ref().unwrap().stage,
            Stage::Sample(_)
        ));
        assert_eq!(profiling.lines(&columns)["H"], "-1.5 to 33.2");
        // Filtered, with only a sample read: no line but the type.
        let some = key(1, 42_323_121, Some("true"));
        profiling.due(Some(&some), Some("tycho/f.parquet"), &columns, false, 2.0);
        assert!(profiling.lines(&columns).is_empty());
        // The file closed: nothing of it speaks for the next.
        profiling.due(Some(&all), Some("tycho/f.parquet"), &columns, false, 3.0);
        let before = profiling.revision();
        profiling.forget();
        assert!(profiling.revision() > before);
        assert!(profiling.lines(&columns).is_empty());
    }
}
