//! A nested column's profile (`docs/DECISIONS.md`, "Scope", 2026-12-21, "A
//! list's profile is its lengths, an object's its first-level keys; neither
//! has Distinct"): its SQL, its answer, and the rule for an object keyed by
//! ids. Its words are `crate::panel`'s.
//!
//! **One query a stage, whatever the column holds.** A `JSON` column's kind
//! is what most of its values are, known only once they're read, and a
//! second read would fetch a remote file's column again past the figure its
//! ask named. So its query groups the values once, each by its first
//! characters and, past them, a hash of the whole (never the whole text,
//! which a grouping would hold for each value), with its length or its keys
//! beside it, and answers for the kind they come to. A list's, a map's, and a
//! struct's read less, and answer in the same columns ([`COLUMNS`]).

use seiza_duckdb::arrow::QueryResult;
use seiza_duckdb::sql::{ColumnInfo, quote_identifier, string_literal};
use serde::Serialize;

use super::{BINS, Distinct, Profile, Stage, TOP, Unreadable, VALUE_MOST, count, text};
use crate::nested::{Shape as Holds, types};

/// A list's lengths, over the rows read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Lengths {
    /// The rows that hold a list; with none, every other figure is 0.
    pub lists: u64,
    pub lo: u64,
    pub hi: u64,
    /// The least length that half of the lists or more are no longer than.
    pub median: u64,
    /// The lists of exactly the median's length.
    pub at_median: u64,
    /// The lists by length, low to high: a bar a length, or, over a range
    /// of more than [`BINS`], a bar for each few, as many lengths in each.
    pub bins: Vec<u64>,
}

/// An object's first-level keys, over the rows read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Keys {
    /// The rows that hold an object.
    pub objects: u64,
    /// How many different keys.
    pub different: u64,
    /// The keys the most rows hold, and those rows, most first, at most
    /// [`TOP`]: a struct's key is held where its value isn't NULL, a map's
    /// or a JSON object's where it's there.
    pub top: Vec<(String, u64)>,
}

/// Past this many different keys, none in half the objects, an object looks
/// keyed by an id.
const ID_KEYS: u64 = 100;

impl Keys {
    /// Whether the keys look like ids: past [`ID_KEYS`] of them, the most
    /// common in under half of the objects. Of the rows that hold an
    /// object, never of every row: a column that is mostly NULL, its 150
    /// keys in each object it has, isn't keyed by an id.
    pub fn by_id(&self) -> bool {
        self.different > ID_KEYS && self.most() * 2 < self.objects
    }

    /// The rows that hold the most common key.
    pub fn most(&self) -> u64 {
        self.top.first().map_or(0, |(_, rows)| *rows)
    }
}

/// What every nested column's query answers, a row a bar, a key, or a
/// value (one row with none of them where there's none): what the values
/// are (`lists`, `objects`, `values`), the rows, those with a value, those
/// that hold the kind; a list's least, greatest, and median length and the
/// lists of that; how many keys or values differ, how many values repeat;
/// then the row's own: its key or value, its bar, and its rows. `place`
/// orders a struct's keys as its type does.
const COLUMNS: [&str; 14] = [
    "kind",
    "n",
    "present",
    "held",
    "lo",
    "hi",
    "median",
    "at_median",
    "different",
    "repeated",
    "label",
    "bar",
    "c",
    "place",
];

/// A `SELECT` list of [`COLUMNS`]: each named here an expression, the rest
/// NULL.
fn answer(kind: &str, given: &[(&str, &str)]) -> String {
    COLUMNS
        .iter()
        .map(|&name| {
            let value = match name {
                "kind" => format!("'{kind}'"),
                _ => given
                    .iter()
                    .find(|(given, _)| *given == name)
                    .map_or("NULL", |(_, value)| value)
                    .to_owned(),
            };
            let data_type = match name {
                "kind" | "label" => "VARCHAR",
                _ => "BIGINT",
            };
            format!("CAST({value} AS {data_type}) AS {name}")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// What a nested column's query reads of each row, as `v`: of a grouping's
/// table where `grouped`.
pub(super) fn value_sql(column: &ColumnInfo, grouped: bool) -> String {
    let name = quote_identifier(&column.name);
    match form(column, grouped) {
        Form::Lengths => format!("len({name})"),
        Form::Fields(_) => name,
        Form::Keys => format!("list_distinct(CAST(map_keys({name}) AS VARCHAR[]))"),
        Form::Json | Form::Text => format!("CAST({name} AS VARCHAR)"),
    }
}

/// How a nested column is read.
enum Form {
    Lengths,
    /// A struct's keys, its type's.
    Fields(Vec<String>),
    /// A map's.
    Keys,
    Json,
    /// A union, a struct whose type isn't read, or a grouping's key, which
    /// its table holds as text: a text column's profile.
    Text,
}

fn form(column: &ColumnInfo, grouped: bool) -> Form {
    match Holds::of(&column.data_type) {
        // Its text is JSON in a grouping's table too.
        Some(Holds::Json) => Form::Json,
        _ if grouped => Form::Text,
        Some(Holds::List) => Form::Lengths,
        Some(Holds::Object) if column.data_type.starts_with("MAP(") => Form::Keys,
        Some(Holds::Object) => {
            types::struct_keys(&column.data_type).map_or(Form::Text, Form::Fields)
        }
        Some(Holds::Union | Holds::Geometry) | None => Form::Text,
    }
}

/// `column`'s profile over `rows`, a relation of [`value_sql`] as `v`.
pub(super) fn profile_sql(column: &ColumnInfo, grouped: bool, rows: &str) -> String {
    match form(column, grouped) {
        Form::Lengths => format!(
            "WITH l AS MATERIALIZED (SELECT v AS len, count(*) AS c FROM ({rows}) GROUP BY v), \
             t AS (SELECT sum(c) AS n, sum(c) FILTER (len IS NOT NULL) AS present FROM l), \
             {} {} ORDER BY bar",
            lengths_ctes(),
            lengths_answer("present"),
        ),
        Form::Fields(keys) => {
            let names: Vec<String> = keys.iter().map(|key| string_literal(key)).collect();
            let counts: Vec<String> = (1..=keys.len())
                .map(|at| format!("count(struct_extract_at(v, {at}))"))
                .collect();
            format!(
                "WITH t AS MATERIALIZED (SELECT count(*) AS n, count(v) AS present, [{counts}] AS cs FROM ({rows})), \
                 k AS (SELECT unnest([{names}]) AS key, unnest(range({len})) AS place, unnest(cs) AS c FROM t), \
                 {} {} ORDER BY c DESC NULLS LAST, place",
                keys_ctes(),
                keys_answer("present"),
                counts = counts.join(", "),
                names = names.join(", "),
                len = keys.len(),
            )
        }
        Form::Keys => format!(
            "WITH g AS MATERIALIZED (SELECT v AS ks, count(*) AS c FROM ({rows}) GROUP BY v), \
             t AS (SELECT sum(c) AS n, sum(c) FILTER (ks IS NOT NULL) AS present FROM g), \
             {UNNESTED}, {} {} ORDER BY c DESC NULLS LAST, label",
            keys_ctes(),
            keys_answer("present"),
        ),
        Form::Json => json_sql(
            rows,
            "CASE WHEN first = '[' THEN TRY(CAST(json_array_length(v) AS BIGINT)) END",
            "CASE WHEN first = '{' THEN TRY(list_distinct(json_keys(v))) END",
        ),
        Form::Text => json_sql(rows, "CAST(NULL AS BIGINT)", "CAST(NULL AS VARCHAR[])"),
    }
}

/// The keys of `g`, each with its rows.
const UNNESTED: &str = "k AS (SELECT key, 0 AS place, sum(c) AS c FROM \
                        (SELECT unnest(ks) AS key, c FROM g) GROUP BY key)";

/// The figures (`r`), the median (`m`), and the bars (`b`) of `l`, lengths
/// `len` with their rows `c`. A bar holds the same number of lengths as
/// every other but the last.
fn lengths_ctes() -> String {
    format!(
        "r AS (SELECT sum(c) AS lists, min(len) AS lo, max(len) AS hi, \
         (max(len) - min(len)) // {BINS} + 1 AS width FROM l WHERE len IS NOT NULL), \
         m AS (SELECT len AS median, c AS at_median FROM \
         (SELECT len, c, sum(c) OVER (ORDER BY len) AS upto FROM l WHERE len IS NOT NULL), r \
         WHERE upto * 2 >= lists ORDER BY len LIMIT 1), \
         b AS (SELECT (len - lo) // width AS bar, sum(c) AS c FROM l, r WHERE len IS NOT NULL GROUP BY 1)"
    )
}

/// The lengths' answer, `held` the rows that hold a list.
fn lengths_answer(held: &str) -> String {
    format!(
        "SELECT {} FROM t CROSS JOIN r LEFT JOIN m ON true LEFT JOIN b ON true",
        answer(
            "lists",
            &[
                ("n", "t.n"),
                ("present", "t.present"),
                ("held", &format!("t.{held}")),
                ("lo", "r.lo"),
                ("hi", "r.hi"),
                ("median", "m.median"),
                ("at_median", "m.at_median"),
                ("bar", "b.bar"),
                ("c", "b.c"),
            ],
        )
    )
}

/// How many keys `k` holds (`d`), and its most common (`q`).
fn keys_ctes() -> String {
    format!(
        "d AS (SELECT count(*) AS different FROM k), \
         q AS (SELECT key, place, c FROM k ORDER BY c DESC, place, key LIMIT {TOP})"
    )
}

/// The keys' answer, `held` the rows that hold an object.
fn keys_answer(held: &str) -> String {
    format!(
        "SELECT {} FROM t CROSS JOIN d LEFT JOIN q ON true",
        answer(
            "objects",
            &[
                ("n", "t.n"),
                ("present", "t.present"),
                ("held", &format!("t.{held}")),
                ("different", "d.different"),
                ("label", &super::value_cut_sql("q.key")),
                ("c", "q.c"),
                ("place", "q.place"),
            ],
        )
    )
}

/// The profile of values whose kind is read with them: a list where
/// `length` isn't NULL, an object where `keys` isn't, each an expression
/// over the text `v` and its `first` character. The column is what most
/// values are, a tie the first of lists, objects, and neither.
fn json_sql(rows: &str, length: &str, keys: &str) -> String {
    format!(
        "WITH g AS MATERIALIZED (SELECT start, hashed, any_value(len) AS len, any_value(ks) AS ks, count(*) AS c FROM \
         (SELECT {start} AS start, CASE WHEN length(v) > {VALUE_MOST} THEN hash(v) END AS hashed, {length} AS len, {keys} AS ks FROM \
         (SELECT v, left(ltrim(v, ' ' || chr(9) || chr(10) || chr(13)), 1) AS first FROM ({rows}))) GROUP BY start, hashed), \
         t AS MATERIALIZED (SELECT *, present - lists - objects AS others, \
         CASE WHEN lists >= objects AND lists >= others THEN 'lists' WHEN objects >= others THEN 'objects' ELSE 'values' END AS kind FROM \
         (SELECT sum(c) AS n, coalesce(sum(c) FILTER (start IS NOT NULL), 0) AS present, \
         coalesce(sum(c) FILTER (len IS NOT NULL), 0) AS lists, coalesce(sum(c) FILTER (ks IS NOT NULL), 0) AS objects FROM g)), \
         l AS (SELECT len, sum(c) AS c FROM g WHERE len IS NOT NULL GROUP BY len), \
         {UNNESTED}, {lengths}, {keys_ctes}, \
         e AS (SELECT count(start) AS different, count(*) FILTER (c > 1) AS repeated FROM g), \
         p AS (SELECT start, c FROM g WHERE start IS NOT NULL ORDER BY c DESC, start LIMIT {TOP}) \
         {union} ORDER BY c DESC NULLS LAST, label",
        start = super::value_cut_sql("v"),
        lengths = lengths_ctes(),
        keys_ctes = keys_ctes(),
        union = seiza_duckdb::sql::union_all(&[
            format!("{} WHERE t.kind = 'lists'", lengths_answer("lists")),
            format!("{} WHERE t.kind = 'objects'", keys_answer("objects")),
            format!(
                "SELECT {} FROM t CROSS JOIN e LEFT JOIN p ON true WHERE t.kind = 'values'",
                answer(
                    "values",
                    &[
                        ("n", "t.n"),
                        ("present", "t.present"),
                        ("held", "t.others"),
                        ("different", "e.different"),
                        ("repeated", "e.repeated"),
                        ("label", "p.start"),
                        ("c", "p.c"),
                    ],
                )
            ),
        ]),
    )
}

/// [`profile_sql`]'s answer.
pub(super) fn read(result: &QueryResult, stage: Stage) -> Result<Profile, Unreadable> {
    if result.num_rows() == 0 {
        return Err(Unreadable("no figures".into()));
    }
    let at = |name: &str| COLUMNS.iter().position(|column| *column == name).unwrap();
    // A sum over no rows is NULL: none of them.
    let figure = |row: usize, name: &str| match result.value(row, at(name)) {
        Some(seiza_duckdb::arrow::Value::Null) => Ok(0),
        _ => count(result, row, at(name)),
    };
    let labels = || {
        (0..result.num_rows())
            .filter_map(|row| {
                let label = text(result, row, at("label"))?;
                Some(figure(row, "c").map(|rows| (label, rows)))
            })
            .collect::<Result<Vec<_>, _>>()
    };
    let (rows, held) = (figure(0, "n")?, figure(0, "held")?);
    let (mut distinct, mut repeated) = (None, None);
    let shape = match text(result, 0, at("kind")).as_deref() {
        Some("lists") => {
            let (lo, hi) = (figure(0, "lo")?, figure(0, "hi")?);
            let width = (hi - lo.min(hi)) / BINS as u64 + 1;
            let mut bins = match held {
                0 => Vec::new(),
                _ => vec![0; ((hi - lo.min(hi)) / width + 1) as usize],
            };
            for row in 0..result.num_rows() {
                if held > 0 {
                    let bar = figure(row, "bar")? as usize;
                    *bins
                        .get_mut(bar)
                        .ok_or_else(|| Unreadable(format!("bar {bar}")))? = figure(row, "c")?;
                }
            }
            super::Shape::Lengths(Lengths {
                lists: held,
                lo,
                hi,
                median: figure(0, "median")?,
                at_median: figure(0, "at_median")?,
                bins,
            })
        }
        Some("objects") => super::Shape::Keys(Keys {
            objects: held,
            different: figure(0, "different")?,
            top: labels()?,
        }),
        Some("values") => {
            distinct = Some(Distinct::Exact(figure(0, "different")?));
            // A sample's counts can't say a value repeats.
            if stage == Stage::Exact {
                repeated = Some(figure(0, "repeated")?);
            }
            super::Shape::Top(labels()?)
        }
        other => return Err(Unreadable(format!("a kind read as {other:?}"))),
    };
    Ok(Profile {
        stage,
        rows,
        nulls: Some(rows - figure(0, "present")?),
        nonfinite: 0,
        lo: None,
        hi: None,
        mean: None,
        median: None,
        distinct,
        repeated,
        shape: Some(shape),
        shape_stage: Some(stage),
        span: None,
    })
}
