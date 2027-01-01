//! An export: the view in front written as a file, CSV, XLSX, Parquet, or
//! JSONL, and the same view as SQL text to run in another tool (`docs/DECISIONS.md`,
//! "Scope", 2026-12-09). Pure: no GPUI, no engine; the workbench runs what
//! it writes.
//!
//! - **The file** is one `COPY` of what the view already built
//!   ([`copy_sql`]), its rows read as a page reads them
//!   (`crate::view_rows::ViewRows::whole_sql`: the source, a filter's
//!   rows, a sort's copy, or a grouping's stored table) and its columns
//!   those drawn, in the order drawn, under the names the table heads
//!   them ([`columns`]): hidden ones left out, the row number never, a
//!   pivot's spread columns by their headers. A grouping's stored table
//!   holds a period key as its date and `share` as a number, and no
//!   totals row, so the file does too. The CSV is DuckDB's own form (its
//!   byte-order mark is the save's, never the `COPY`'s); Parquet is zstd;
//!   JSONL is each row's line built as text ([`jsonl`]). **An XLSX file is no
//!   `COPY`:** the same rows go to Tycho's module in batches ([`xlsx`]).
//!   Written to a file of the browser's storage registered under its
//!   name, it needs `USE_TMP_FILE false` (the engine's gotchas).
//! - **Its name** ([`file_name`]): the file's stem and the view's name, a
//!   download's with its date and time ([`download_name`]).
//! - **Its size, estimated** before the write, reading no more than a page
//!   of rows ([`Estimate`]): a CSV's from the text of the view's first
//!   [`SAMPLE_ROWS`] rows, read as a page reads them ([`csv_sample_sql`]),
//!   or on a remote file from the rows the table already holds, measured
//!   here with no query ([`Sample::of_rows`]); a JSONL file's from its own
//!   lines over the same rows ([`jsonl::sample_sql`], [`jsonl::held`]); an
//!   XLSX file's from a workbook of them ([`xlsx::Sized`]); a
//!   Parquet file's from the
//!   source's footer ([`footer_sql`]), and none for a Parquet file from
//!   anything else; said "about", to two figures ([`about`]).
//! - **Whether it fits** ([`fits`]): a workbook's rows and columns in a
//!   sheet, and the estimate against the storage's free room, or, in a
//!   window with no storage, against [`MEMORY_CAP`] ([`room`]).
//! - **What a JSONL file has written as text** ([`texts`]): NaN and the
//!   infinities, counted and said.
//! - **The view as SQL** ([`as_sql`]): one `SELECT` over the file by its
//!   name, in DuckDB's dialect.

use seiza_duckdb::sql::{ColumnInfo, added, quote_identifier, string_literal};
use serde::{Deserialize, Serialize};

use self::texts::Texts;
use crate::chunked::Unzipped;
use crate::filter::Direction;
use crate::profile::Scan;
use crate::view::{Controller, Of};

/// A file's format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Csv,
    Xlsx,
    Parquet,
    Jsonl,
}

impl Format {
    /// Every format, in the order Share's menu lists them.
    pub const ALL: [Self; 4] = [Self::Csv, Self::Xlsx, Self::Parquet, Self::Jsonl];

    /// As a command writes it, and the file's extension.
    pub fn as_str(self) -> &'static str {
        match self {
            Format::Csv => "csv",
            Format::Xlsx => "xlsx",
            Format::Parquet => "parquet",
            Format::Jsonl => "jsonl",
        }
    }

    pub fn read(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|format| word.eq_ignore_ascii_case(format.as_str()))
    }

    /// `COPY`'s options for it: DuckDB's defaults for a CSV (a comma, a
    /// header, quotes where needed, `\n`), zstd with DuckDB's row groups
    /// for Parquet, and for JSONL each line as it is. A workbook is no
    /// `COPY` ([`xlsx`]): DuckDB has no such format here, and says so.
    fn options(self) -> &'static str {
        match self {
            Format::Csv => "FORMAT csv",
            Format::Xlsx => "FORMAT xlsx",
            Format::Parquet => "FORMAT parquet, COMPRESSION zstd",
            Format::Jsonl => jsonl::OPTIONS,
        }
    }
}

/// Where a `COPY` writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// A file of the browser's storage the page made and registered under
    /// the name: `USE_TMP_FILE false`, or the `COPY` writes a buffer in
    /// the heap and leaves the file empty.
    Storage,
    /// DuckDB's own file system, read out whole after (a window with no
    /// storage).
    Memory,
}

/// A column a file holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    /// Its table's SQL name.
    pub sql: String,
    /// The name the table heads it with (a pivot's spread columns, `c0`,
    /// `c1`, …, by their labels).
    pub label: String,
    /// The type of the values its table holds.
    pub data_type: String,
}

/// The view's columns as the file holds them, in the order drawn, hidden
/// ones left out.
pub fn columns(view: &Controller) -> Vec<Column> {
    let sql = view.sql_columns();
    let grouped = matches!(view.of(), Some(Of::Grouping(_)));
    shown(view)
        .into_iter()
        .map(|index| {
            let data_type = &sql[index].data_type;
            // A grouping's nested key, or an interval's, says its column's
            // type and holds its text (`crate::nested::key_sql`): JSON
            // where that is.
            let text = grouped
                && data_type != "JSON"
                && (crate::nested::nested(data_type) || data_type == "INTERVAL");
            Column {
                sql: sql[index].name.clone(),
                label: view.columns()[index].name.clone(),
                data_type: if text {
                    "VARCHAR".into()
                } else {
                    data_type.clone()
                },
            }
        })
        .collect()
}

/// The file's columns whose values the view's file holds, each once: those
/// drawn, or, of a grouping, the ones it groups by, spreads across, and
/// summarizes.
pub fn sources(view: &Controller) -> Vec<String> {
    let Some(Of::Grouping(grouping)) = view.of() else {
        return columns(view).into_iter().map(|column| column.sql).collect();
    };
    let keys = grouping.keys.iter().map(|key| key.column.as_str());
    let across = grouping.across.iter().map(|across| across.column.as_str());
    let summaries = grouping
        .summaries
        .iter()
        .filter_map(crate::group::Summary::column);
    let mut sources: Vec<String> = Vec::new();
    for column in keys.chain(across).chain(summaries) {
        if !sources.iter().any(|source| source == column) {
            sources.push(column.to_owned());
        }
    }
    sources
}

/// What an export's file is named after: the open file, and of a workbook
/// of several sheets its `sheet` too (`docs/DECISIONS.md`, "Scope",
/// 2026-12-30, "What the forms left…", (6)): `sales-2026.xlsx`'s sheet
/// Orders saves `sales-2026-orders-all-rows.csv`.
pub fn named_after(file: &str, sheet: Option<&str>) -> String {
    match sheet {
        None => file.to_owned(),
        Some(sheet) => {
            let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
            format!("{stem} {sheet}.xlsx")
        }
    }
}

/// The columns [`columns`] writes, by their place in the view's pages.
pub fn shown(view: &Controller) -> Vec<usize> {
    view.order()
        .iter()
        .copied()
        .filter(|&index| !view.is_hidden(index))
        .collect()
}

/// `columns` read from `rows`, each under its header: the select list
/// a CSV, a Parquet file, and the copied SQL write.
fn select_list(columns: &[Column]) -> String {
    if columns.is_empty() {
        // DuckDB refuses a `SELECT` of nothing; a view always shows a
        // column (the controller hides no last one), so this is a guard.
        return "*".into();
    }
    columns
        .iter()
        .map(|Column { sql, label, .. }| {
            if sql == label {
                quote_identifier(sql)
            } else {
                format!("{} AS {}", quote_identifier(sql), quote_identifier(label))
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The `SELECT` of the view's rows as the file holds them: `whole`, the
/// view's rows in its order (`ViewRows::whole_sql`), its `columns`
/// ([`columns`]). No `ORDER BY`: DuckDB keeps `whole`'s order.
pub fn rows_sql(whole: &str, columns: &[Column]) -> String {
    format!("SELECT {} FROM ({whole})", select_list(columns))
}

/// The `COPY` that writes the view: [`rows_sql`] to `path` as `format`, or
/// for JSONL each row's line ([`jsonl::line_sql`]). A Parquet file's row
/// groups are of `row_group` rows, where its rows are too wide for DuckDB's
/// default (`crate::peak::Group::cut`).
pub fn copy_sql(
    whole: &str,
    columns: &[Column],
    format: Format,
    path: &str,
    target: Target,
    row_group: Option<u64>,
) -> String {
    let group = row_group
        .filter(|_| format == Format::Parquet)
        .map_or_else(String::new, |rows| format!(", ROW_GROUP_SIZE {rows}"));
    let tmp = match target {
        Target::Storage => ", USE_TMP_FILE false",
        Target::Memory => "",
    };
    let rows = match format {
        Format::Csv | Format::Xlsx | Format::Parquet => rows_sql(whole, columns),
        Format::Jsonl => format!("SELECT {} AS line FROM ({whole})", jsonl::line_sql(columns)),
    };
    format!(
        "COPY ({rows}) TO {} ({}{group}{tmp})",
        string_literal(path),
        format.options()
    )
}

/// The most characters of a file's name, its extension included.
pub const NAME_MOST: usize = 120;

/// The most bytes of a file's name as UTF-8, its extension included: most
/// file systems name 255, and a browser's download adds " (1)" to a name
/// it finds taken.
pub const NAME_BYTES: usize = 240;

/// The date and time a download's name ends in, in a file's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dated {
    /// None: the name the save dialog is filled in with.
    No,
    /// Not known until the press: said as [`WHEN`], before the export.
    Later,
    /// As [`stamp`] writes it.
    At(String),
}

/// Where a download's date and time go, said before they're known.
pub const WHEN: &str = "[date and time]";

/// The characters a name keeps for `-` and [`stamp`]'s, so a name is cut
/// alike whichever [`Dated`] it's written with.
const STAMP_ROOM: usize = 18;

/// A time on the visitor's clock as a file's name holds it, no character
/// a file system refuses: `2026-12-25-143205`.
pub fn stamp([year, month, day]: [u32; 3], [hour, minute, second]: [u32; 3]) -> String {
    format!("{year:04}-{month:02}-{day:02}-{hour:02}{minute:02}{second:02}")
}

/// The name of a download asked at `when` ([`stamp`]) that no other of
/// this visit's has (`taken`): two asked within a second are told apart by
/// a number (`…-143205-2.csv`). Dated since Safari may put a download in
/// the place of an earlier one of its name, unasked (`docs/DECISIONS.md`,
/// "Scope", 2026-12-25).
pub fn download_name(
    file: &str,
    view: &str,
    when: &str,
    format: Format,
    taken: impl Fn(&str) -> bool,
) -> String {
    let mut name = file_name(file, view, &Dated::At(when.to_owned()), format);
    let mut count = 2;
    while taken(&name) {
        name = file_name(file, view, &Dated::At(format!("{when}-{count}")), format);
        count += 1;
    }
    name
}

/// `words`, said before the press, with the download's `name` in the place
/// of the one they gave: dated by [`WHEN`], or not dated at all where the
/// room wasn't read yet and a save dialog was expected.
pub fn words_named(words: &str, file: &str, view: &str, name: &str, format: Format) -> String {
    [Dated::Later, Dated::No]
        .iter()
        .map(|dated| file_name(file, view, dated, format))
        .find(|before| words.contains(before.as_str()))
        .map_or_else(
            || words.to_owned(),
            |before| words.replacen(&before, name, 1),
        )
}

/// The file's name: the stem of the file's name and the view's name, in
/// lower case, what a file name can't hold (a path's separators, a
/// reserved character, a control, a space) made `-`, runs of `-`
/// collapsed and none at either end, cut at [`NAME_MOST`] characters and
/// [`NAME_BYTES`] bytes with the extension; then, for a download, its
/// date and time (`dated`), never cut. `gcat.parquet`'s "All rows" as CSV is
/// `gcat-all-rows.csv`, and so is `gcat.csv.gz`'s.
pub fn file_name(file: &str, view: &str, dated: &Dated, format: Format) -> String {
    let file = crate::files::inner_name(file);
    let stem = match file.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => file,
    };
    let mut name = String::new();
    for c in format!("{stem} {view}")
        .chars()
        .flat_map(char::to_lowercase)
    {
        let kept = !(c.is_whitespace()
            || c.is_control()
            || matches!(
                c,
                '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '-'
            ));
        if kept {
            name.push(c);
        } else if !name.is_empty() && !name.ends_with('-') {
            name.push('-');
        }
    }
    // A name of dots alone is no name to a file system.
    let mut name = name.trim_matches(['-', '.']).to_owned();
    if name.is_empty() {
        name = "export".into();
    }
    let extension = format!(".{}", format.as_str());
    let (when, held) = match dated {
        Dated::No => (String::new(), 0),
        Dated::Later => (format!("-{WHEN}"), STAMP_ROOM),
        Dated::At(when) => (format!("-{when}"), STAMP_ROOM.max(when.len() + 1)),
    };
    let room = NAME_MOST - extension.len() - held;
    let bytes = NAME_BYTES - extension.len() - held;
    if name.chars().count() > room || name.len() > bytes {
        let mut cut = String::new();
        for c in name.chars().take(room) {
            if cut.len() + c.len_utf8() > bytes {
                break;
            }
            cut.push(c);
        }
        name = cut.trim_end_matches(['-', '.']).to_owned();
    }
    name + &when + &extension
}

/// Why Tycho couldn't open the file `format` saves of `view` again, if so:
/// a JSONL file whose keys differ only by case, which only a pivot's
/// headers can (DuckDB's column names ignore case, so a file's and a
/// grouping's never do). The names are written as they are, since JSON
/// tells them apart (`docs/DECISIONS.md`, "Scope", 2026-12-25); a CSV and a
/// Parquet file open, DuckDB's readers renaming the second.
pub fn not_reopened(view: &Controller, format: Format) -> Option<String> {
    if format != Format::Jsonl || !matches!(view.of(), Some(Of::Grouping(_))) {
        return None;
    }
    let columns = columns(view);
    let labels = columns.iter().map(|column| column.label.as_str());
    let Some(crate::jsonl::Unnamable::Case(keys)) = crate::jsonl::unnamable(labels) else {
        return None;
    };
    let keys: Vec<String> = keys.iter().map(|key| crate::command::said(key)).collect();
    Some(format!(
        "Tycho can't open it again: {} differ only by case. It opens the CSV and the Parquet file",
        crate::command::list(keys.iter().map(String::as_str), "and")
    ))
}

/// The rows a CSV's or a JSONL file's estimate reads the text of: two
/// DuckDB vectors.
pub const SAMPLE_ROWS: u64 = 2048;

/// The text of the view's first [`SAMPLE_ROWS`] rows, as a CSV writes
/// them: their count (`n`) and their bytes (`bytes`), each field's text,
/// two quotes where one is needed (a delimiter, a quote, a line end, an
/// empty string), a quote inside doubled, a comma between, and a line
/// end. Read by [`Sample::read`].
///
/// `first` is those rows as a page reads them
/// (`ViewRows::range_rows(0..SAMPLE_ROWS)`, a filter's through its
/// index's bounds), so the sample reads a page's worth, a few
/// milliseconds. Never `whole_sql`: under a filter that keeps fewer rows
/// than the sample, its `CASE` runs over every row of the file before the
/// `LIMIT` is met. The `LIMIT` here is a guard. Any relation of the
/// view's rows in its order gives the same answer, which is how the
/// native check runs it.
pub fn csv_sample_sql(first: &str, columns: &[Column]) -> String {
    let fields: Vec<String> = columns
        .iter()
        .map(|Column { sql, .. }| {
            let text = format!("CAST({} AS VARCHAR)", quote_identifier(sql));
            format!(
                "coalesce(strlen({text}) + CASE WHEN {text} = '' OR regexp_matches({text}, '[,\"\\n\\r]') \
                 THEN 2 + strlen({text}) - strlen(replace({text}, '\"', '')) ELSE 0 END, 0)"
            )
        })
        .collect();
    let row = if fields.is_empty() {
        "0".to_owned()
    } else {
        added(&fields)
    };
    let separators = columns.len().max(1);
    format!(
        "SELECT count(*)::BIGINT AS n, coalesce(sum({row} + {separators}), 0)::BIGINT AS bytes \
         FROM (SELECT * FROM ({first}) LIMIT {SAMPLE_ROWS})"
    )
}

/// A field's bytes in a CSV, as [`csv_sample_sql`] counts them: its text,
/// two quotes where one is needed (a delimiter, a quote, a line end, an
/// empty string), and a quote inside doubled.
fn field_bytes(text: &str) -> u64 {
    let quoted = text.is_empty() || text.contains([',', '"', '\n', '\r']);
    let quotes = if quoted {
        2 + text.matches('"').count()
    } else {
        0
    };
    (text.len() + quotes) as u64
}

/// A CSV header's bytes: the names, each quoted where DuckDB would, a
/// comma between, and a line end.
pub fn header_bytes(columns: &[Column]) -> u64 {
    let names: u64 = columns
        .iter()
        .map(|Column { label, .. }| {
            let quoted = label.is_empty() || label.contains([',', '"', '\n', '\r']);
            let quotes = label.matches('"').count();
            (label.len() + quotes + if quoted { 2 } else { 0 }) as u64
        })
        .sum();
    names + columns.len().max(1) as u64
}

/// What [`csv_sample_sql`] or [`jsonl::sample_sql`] answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sample {
    pub rows: u64,
    pub bytes: u64,
}

impl Sample {
    pub fn read(result: &seiza_duckdb::arrow::QueryResult) -> Result<Self, String> {
        use seiza_duckdb::arrow::Value;
        use seiza_duckdb::sql::column;

        let read = |name: &str| -> Result<u64, String> {
            match result.value(0, column(result, name)?) {
                Some(Value::Int(n)) => u64::try_from(n).map_err(|_| format!("{name} below 0")),
                Some(Value::UInt(n)) => Ok(n),
                _ => Err(format!("no {name}")),
            }
        };
        Ok(Self {
            rows: read("n")?,
            bytes: read("bytes")?,
        })
    }

    /// The text of rows the table already holds, as [`csv_sample_sql`]
    /// counts it, measured here: on a remote file, whose sample read by a
    /// query would fetch (a filter's 2,048th kept row can lie a gigabyte
    /// into the file; `docs/DECISIONS.md`, "Scope", 2026-12-11). Each of
    /// `rows` is a page and its rows' places in it; `columns`, the shown
    /// columns' places in a page ([`shown`]). A value's text is the
    /// table's own (`CellValue`'s), near DuckDB's cast: a float's exponent
    /// is written `1e300` for its `1e+300`, a byte off in an estimate.
    pub fn of_rows<'a, P: seiza_tall_table::TallTablePage + 'a>(
        rows: impl IntoIterator<Item = (&'a P, std::ops::Range<usize>)>,
        columns: &[usize],
    ) -> Self {
        let separators = columns.len().max(1) as u64;
        let mut sample = Self { rows: 0, bytes: 0 };
        for (page, places) in rows {
            for at in places {
                sample.rows += 1;
                sample.bytes += separators;
                for &column in columns {
                    sample.bytes += match page.value(at, column) {
                        None | Some(seiza_tall_table::CellValue::Null) => 0,
                        Some(value) => field_bytes(&value.to_string()),
                    };
                }
            }
        }
        sample
    }

    /// The CSV of `rows` rows with a header of `header` bytes: the
    /// sample's bytes a row for every row, the header alone for none.
    pub fn csv_bytes(self, header: u64, rows: u64) -> u64 {
        header + self.lines_bytes(rows)
    }

    /// The JSONL file of `rows` rows, which has no header: the sample's
    /// bytes a row for every row.
    pub fn lines_bytes(self, rows: u64) -> u64 {
        if self.rows == 0 {
            return 0;
        }
        (self.bytes as f64 / self.rows as f64 * rows as f64).round() as u64
    }
}

/// The footer of Parquet file `name`, grouped by column in one read (never
/// an arm a column: `docs/DECISIONS.md`, "Engine and bridge",
/// 2026-12-09): each column's path (`name`) and its compressed bytes in
/// every row group (`bytes`), and what a row of it holds in memory: its
/// values (`items`) and their bytes by their Parquet type, a text's its
/// header and its uncompressed pages' (`held`), each the widest row group's
/// average, or the file's where that is more. A row group of fewer rows
/// than a vector counts as one, so a last row alone never stands for the
/// rest. `mean`, the file's average of the same, for what holds every row
/// (a sort's copy): a text's no more than its header where its pages are
/// smaller, since a short one is held in it. Read by [`Footer::read`].
pub fn footer_sql(name: &str) -> String {
    let file = string_literal(name);
    let a_row = |sum: &str| {
        format!(
            "ceil(greatest(max({sum} / greatest(row_group_num_rows, {SAMPLE_ROWS})), \
             sum({sum}) / greatest(sum(row_group_num_rows), 1)))::BIGINT"
        )
    };
    format!(
        "SELECT path_in_schema AS name, sum(total_compressed_size)::BIGINT AS bytes, \
         {} AS items, {} AS held, ceil(sum(coalesce(fixed_bytes, \
         greatest(16 * num_values, total_uncompressed_size))) / \
         greatest(sum(row_group_num_rows), 1))::BIGINT AS mean, \
         max(CASE WHEN (SELECT any_value(created_by) FROM parquet_file_metadata({file})) \
         LIKE 'DuckDB%' THEN greatest(total_uncompressed_size, coalesce(fixed_bytes, 0)) \
         ELSE least(total_uncompressed_size, {PAGE}) END)::BIGINT AS page FROM (SELECT *, \
         coalesce(fixed_bytes, 16 * num_values + total_uncompressed_size) AS held_bytes \
         FROM (SELECT *, \
         CASE WHEN type = 'BOOLEAN' THEN num_values WHEN type IN ('INT32', 'FLOAT') \
         THEN 4 * num_values WHEN type IN ('INT64', 'DOUBLE', 'INT96') THEN 8 * num_values \
         END AS fixed_bytes FROM parquet_metadata({file}))) GROUP BY path_in_schema",
        a_row("num_values"),
        a_row("held_bytes"),
    )
}

/// A column's path in the footer, and what [`footer_sql`] says of it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Leaf {
    pub path: String,
    /// Its compressed bytes.
    pub bytes: u64,
    /// A row's values, and the bytes they take in memory.
    pub items: u64,
    pub held: u64,
    /// The bytes they take as a sort's copy holds them, over the file.
    pub mean: u64,
    /// The most of it a query holds unzipped at once: DuckDB writes a
    /// column's chunk as one page, any other program in pages of up to
    /// [`PAGE`].
    pub page: u64,
}

/// The bytes of a page every other program cuts a column's chunk by, as
/// Parquet's own libraries set it (1,000,000 numbers pyarrow wrote, 201 to a
/// row, held 51 MiB for DuckDB's 1,629).
const PAGE: u64 = 1 << 20;

/// What [`footer_sql`] answered: each column's leaves.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Footer(pub Vec<Leaf>);

impl Footer {
    pub fn read(result: &seiza_duckdb::arrow::QueryResult) -> Result<Self, String> {
        use seiza_duckdb::arrow::Value;
        use seiza_duckdb::sql::column;

        let name = column(result, "name")?;
        let [bytes, items, held, mean, page] =
            ["bytes", "items", "held", "mean", "page"].map(|name| column(result, name));
        let (bytes, items, held, mean, page) = (bytes?, items?, held?, mean?, page?);
        let count = |row: usize, at: usize| match result.value(row, at) {
            Some(Value::Int(n)) => u64::try_from(n).unwrap_or(0),
            Some(Value::UInt(n)) => n,
            _ => 0,
        };
        (0..result.num_rows())
            .map(|row| {
                let path = match result.value(row, name) {
                    Some(Value::Str(path)) => path.to_owned(),
                    _ => return Err("a column with no path".to_owned()),
                };
                Ok(Leaf {
                    path,
                    bytes: count(row, bytes),
                    items: count(row, items),
                    held: count(row, held),
                    mean: count(row, mean),
                    page: count(row, page),
                })
            })
            .collect::<Result<_, _>>()
            .map(Self)
    }

    /// The Parquet file of `rows` of the source's `source_rows`, its
    /// columns `kept` of the file's `names` (its top-level columns): the
    /// kept columns' compressed bytes by the share of rows. A nested
    /// column is the sum of its leaves, each path its names joined by
    /// `, ` (`a, b` under `a`). A path that is itself a column's name is
    /// that column's, and a leaf is the longest name it starts with, so a
    /// column named `a, b` or `a.b` is never counted under `a`.
    pub fn parquet_bytes(&self, kept: &[&str], names: &[&str], rows: u64, source_rows: u64) -> u64 {
        let bytes: u64 = self
            .0
            .iter()
            .filter(|leaf| owner(&leaf.path, names).is_some_and(|name| kept.contains(&name)))
            .map(|leaf| leaf.bytes)
            .sum();
        if source_rows == 0 {
            return 0;
        }
        (bytes as f64 * rows as f64 / source_rows as f64).round() as u64
    }

    /// What a row of the file holds in memory, of its columns `kept` of
    /// `names`, as [`Self::parquet_bytes`] tells them: a
    /// nested column's values are counted as a list's, a struct's own few
    /// fields among them. A text that repeats is held once in the footer
    /// and may be held whole, so a sample of the rows goes with it where
    /// one can be read ([`width::sample_sql`]).
    pub fn row(&self, kept: &[&str], names: &[&str]) -> crate::peak::Row {
        let (mut bytes, mut items) = (0u64, 0u64);
        for leaf in &self.0 {
            let Some(name) = owner(&leaf.path, names).filter(|name| kept.contains(name)) else {
                continue;
            };
            bytes = bytes.saturating_add(leaf.held);
            if name != leaf.path {
                items = items.saturating_add(leaf.items);
            }
        }
        crate::peak::Row { bytes, items }
    }

    /// The pages a query of its columns `kept` of `names` holds at once
    /// (`crate::peak::Sheet`).
    pub fn pages(&self, kept: &[&str], names: &[&str]) -> u64 {
        self.0
            .iter()
            .filter(|leaf| owner(&leaf.path, names).is_some_and(|name| kept.contains(&name)))
            .fold(0, |sum: u64, leaf| sum.saturating_add(leaf.page))
    }

    /// What a row holds of its columns `kept` of `names` in a sort's copy,
    /// the file's average. As [`Self::row`]'s, a text that repeats is far
    /// more than this.
    pub fn mean(&self, kept: &[&str], names: &[&str]) -> u64 {
        self.0
            .iter()
            .filter(|leaf| owner(&leaf.path, names).is_some_and(|name| kept.contains(&name)))
            .fold(0, |sum: u64, leaf| sum.saturating_add(leaf.mean))
    }
}

/// The top-level column of `names` a footer's `path` is of: a path that is
/// itself a column's name is that column's, and a leaf is the longest name
/// it starts with before `, ` (`a, b` under `a`), so a column named `a, b`
/// or `a.b` is never counted under `a`.
pub fn owner<'a>(path: &'a str, names: &[&'a str]) -> Option<&'a str> {
    if names.contains(&path) {
        return Some(path);
    }
    names
        .iter()
        .copied()
        .filter(|name| {
            path.strip_prefix(name)
                .is_some_and(|rest| rest.starts_with(", "))
        })
        .max_by_key(|name| name.len())
}

/// An export's estimated size, before its write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Estimate {
    /// Its bytes, about.
    Bytes(u64),
    /// None to go by: a Parquet file from a CSV, or from a grouped view's
    /// table (`docs/DECISIONS.md`, "Scope", 2026-12-09). The CSV's
    /// estimate of the same view is what it's judged on, and its bar's
    /// whole is that over [`UNKNOWN_SHARE`].
    Unknown { csv: u64 },
}

/// What a Parquet file whose size isn't known says of it.
const UNKNOWN: &str = "smaller than the CSV";

/// A Parquet file's bar, where its size isn't known: its whole the CSV's
/// estimate over this.
pub const UNKNOWN_SHARE: u64 = 5;

impl Estimate {
    /// The bytes it's judged on for room and the cap: the CSV's where a
    /// Parquet file's isn't known (always the larger).
    pub fn judged(self) -> u64 {
        match self {
            Estimate::Bytes(bytes) | Estimate::Unknown { csv: bytes } => bytes,
        }
    }

    /// The bar's whole.
    pub fn bar(self) -> u64 {
        match self {
            Estimate::Bytes(bytes) => bytes,
            Estimate::Unknown { csv } => csv / UNKNOWN_SHARE,
        }
    }

    /// Its size in words, "about 8.1 MB"; none where it isn't known.
    pub fn words(self) -> Option<String> {
        match self {
            Estimate::Bytes(bytes) => Some(about(bytes)),
            Estimate::Unknown { .. } => None,
        }
    }
}

/// `bytes` in decimal units to two figures: `8.1 MB`, `480 MB`, `1.2 GB`,
/// a size under a kilobyte in bytes.
pub fn size(bytes: u64) -> String {
    // Two figures, rounded: a value that rounds to 1,000 moves up.
    match scaled(bytes) {
        (_, None) => format!("{bytes} B"),
        (value, Some(unit)) => format!("{} {}", figures(value), UNITS[unit]),
    }
}

/// `value` (at least 1) to two significant figures.
fn round_two(value: f64) -> f64 {
    if value <= 0.0 {
        return 0.0;
    }
    let scale = 10f64.powi(1 - value.log10().floor() as i32);
    (value * scale).round() / scale
}

/// An estimate's size: "about 8.1 MB".
pub fn about(bytes: u64) -> String {
    format!("about {}", size(bytes))
}

/// The most rows a spreadsheet opens (Excel's and others' sheet).
pub const SPREADSHEET_ROWS: u64 = 1_048_576;

/// A CSV's line on a spreadsheet: whether one opens all `rows` rows (the
/// header is a row too).
pub fn spreadsheet_line(rows: u64) -> &'static str {
    if rows < SPREADSHEET_ROWS {
        "A spreadsheet opens it"
    } else {
        "More rows than a spreadsheet opens"
    }
}

/// The largest file built in DuckDB's memory, in a window with no
/// storage: 95 MB of CSV took the worker's heap from 120 to 805 MiB
/// (`docs/DECISIONS.md`, "Scope", 2026-12-09).
pub const MEMORY_CAP: u64 = 100_000_000;

/// Where the browser keeps an export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Storage {
    /// The origin's storage, with `free` bytes left (`navigator.storage
    /// .estimate()`: quota less usage) and a kept copy of `kept` bytes,
    /// which the export removes first.
    Room { free: u64, kept: u64 },
    /// A private window of Firefox or Safari: none.
    None,
}

/// The page's answer of the storage's room (`web/src/frame/export.ts`,
/// `Room`), its type held to this by the frame's fixture: read by its
/// keys, so one missing or renamed is no answer, never a 0 of free bytes
/// that refuses every export for room.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RoomAnswer {
    pub free: f64,
    pub kept: f64,
}

impl RoomAnswer {
    /// The room in `json`, the page's answer as JSON text.
    pub fn read(json: &str) -> Result<Storage, String> {
        let answer: Self = serde_json::from_str(json).map_err(|error| error.to_string())?;
        // `as` saturates: a negative or NaN figure is 0.
        Ok(Storage::Room {
            free: answer.free as u64,
            kept: answer.kept as u64,
        })
    }
}

/// Whether an export fits, judged on its estimate before the write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Room {
    Fits,
    /// Not in the storage's room: what it needs and what's free.
    NoRoom {
        needs: u64,
        free: u64,
    },
    /// Over [`MEMORY_CAP`], in a window with no storage.
    OverCap {
        needs: u64,
    },
    /// More rows, or columns, than a workbook's sheet holds.
    OverRows {
        rows: u64,
    },
    OverColumns {
        columns: usize,
    },
}

/// Whether `estimate` fits `storage`: the bytes it's judged on against the
/// room free, a kept copy counted as free; with no storage, against
/// [`MEMORY_CAP`]. The copy to a picked file needs no more room.
pub fn room(estimate: Estimate, storage: Storage) -> Room {
    let needs = estimate.judged();
    match storage {
        Storage::Room { free, kept } => {
            let free = free.saturating_add(kept);
            if needs > free {
                Room::NoRoom { needs, free }
            } else {
                Room::Fits
            }
        }
        Storage::None if needs > MEMORY_CAP => Room::OverCap { needs },
        Storage::None => Room::Fits,
    }
}

/// Whether a view of `rows` rows, where they're counted, and `columns`
/// columns is saved as `format`: first whether the format holds them, then
/// [`room`], where its estimate and the storage are known.
pub fn fits(
    format: Format,
    rows: Option<u64>,
    columns: usize,
    estimate: Option<Estimate>,
    storage: Option<Storage>,
) -> Room {
    if format == Format::Xlsx {
        let sheet = xlsx::fits(rows, columns);
        if sheet != Room::Fits {
            return sheet;
        }
    }
    match (estimate, storage) {
        (Some(estimate), Some(storage)) => room(estimate, storage),
        _ => Room::Fits,
    }
}

impl Room {
    /// Why it's refused, in the item's line and the panel; none if it
    /// fits.
    pub fn refusal(self) -> Option<String> {
        match self {
            Room::Fits => None,
            Room::NoRoom { needs, free } => Some(format!(
                "Needs {} and the browser's storage has {} free",
                about(needs),
                size(free)
            )),
            Room::OverCap { needs } => Some(format!(
                "A private window keeps no files, and a file built in memory is kept under {}: this one is {}",
                size(MEMORY_CAP),
                about(needs)
            )),
            Room::OverRows { rows } => Some(format!(
                "{} rows, more than the {} a sheet holds",
                crate::dataset::format_count(rows),
                crate::dataset::format_count(xlsx::ROWS)
            )),
            Room::OverColumns { columns } => Some(format!(
                "{} columns, more than the {} a sheet holds",
                crate::dataset::format_count(columns as u64),
                crate::dataset::format_count(xlsx::COLUMNS as u64)
            )),
        }
    }
}

/// How the file a view is of is read, by its name, in [`as_sql`].
#[derive(Debug, Clone, PartialEq)]
pub enum FileRead {
    /// A Parquet file.
    Parquet,
    /// A Parquet file of a workbook's sheet, which the visitor exports
    /// first ([`FileRead::sheet`]): its name, and the comment's lines above
    /// the SQL that say so.
    Exported { name: String, note: Vec<String> },
    /// A CSV, with `read_csv`'s options as Tycho ended with them: its
    /// dialect, the visitor's corrections, and each column's type, or the
    /// casts to it (`crate::read::Reading::copied` over the file's columns
    /// now).
    Csv {
        read: crate::read::Copied,
        /// What its load knows of a compressed file.
        unzipped: Option<Unzipped>,
    },
    /// A JSON Lines file, read with its columns as Tycho ended with them,
    /// late and widened ones among them (`crate::jsonl::Reading::columns`),
    /// and whether it starts with UTF-8's byte-order mark, which DuckDB's
    /// JSON reader refuses (`crate::jsonl::Reader::marked`): the SQL says
    /// so in a comment line.
    Jsonl {
        columns: Vec<crate::jsonl::Column>,
        marked: bool,
        /// As a CSV's.
        unzipped: Option<Unzipped>,
    },
}

impl FileRead {
    /// A view of `sheet`, of the workbook `file`, as SQL over a Parquet file
    /// of the sheet's rows (`docs/DECISIONS.md`, "Scope", 2026-12-30, "\"Copy
    /// as SQL\" on a workbook…"): the steps that write it in a comment, and
    /// the name to give it, since a download's ends in its date. `part`, the
    /// sheet was read in part. A name here is text from outside, and a line
    /// end in one would end the comment: each is said as a reply says one,
    /// or is a file's name, which holds none.
    pub fn sheet(file: &str, sheet: &str, part: bool) -> Self {
        use crate::command::said;

        let name = file_name(file, sheet, &Dated::No, Format::Parquet);
        let mut note = vec![
            format!(
                "-- This reads a Parquet file of the sheet {} of {}, which you export first.",
                said(sheet),
                said(file)
            ),
            format!(
                "-- In Tycho: New view of all rows, then Export as Parquet. Name that file {name}."
            ),
        ];
        if part {
            note.push(
                "-- Tycho read only part of this sheet, so that file holds the rows it read."
                    .into(),
            );
        }
        Self::Exported { name, note }
    }

    /// What the load knows of a compressed file; none of any other.
    fn unzipped(&self) -> Option<Unzipped> {
        match self {
            Self::Parquet | Self::Exported { .. } => None,
            Self::Csv { unzipped, .. } | Self::Jsonl { unzipped, .. } => *unzipped,
        }
    }
}

/// The copied SQL's line over a gzip file with zeros after a compressed
/// part of it, which DuckDB refuses whole where the load reads past them.
pub const ZEROS_NOTE: &str = "-- Zeros follow the compressed data in the file, which DuckDB refuses: unzip it and compress it again, then run this.";

/// The option the copied SQL needs for DuckDB to read the file named
/// `name`, gzip or not. DuckDB unzips by the name's `.gz` alone, in lower
/// case, so a gzip file named otherwise says it is one, and a plain file
/// that kept its `.gz` (a browser may unzip a download and leave its name)
/// says it isn't. `uncompressed` is the word both readers take: `read_json`
/// refuses `none`.
fn compression(name: &str, gzip: bool) -> &'static str {
    if gzip && !name.ends_with(".gz") {
        ", compression = 'gzip'"
    } else if !gzip && crate::files::inner_name(name) != name {
        ", compression = 'uncompressed'"
    } else {
        ""
    }
}

/// The relation's name in [`as_sql`]'s text, where an `ORDER BY` term
/// must read through it.
const VIEW: &str = "v";

/// Why a view isn't written as SQL text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unwritten(pub String);

impl std::fmt::Display for Unwritten {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// The view as one `SELECT` in DuckDB's dialect, over the file by its own
/// name (`view.source().name`), read as `read`; `file` the file's columns
/// (what a grouping reads). The columns as drawn, under their headers;
/// the filters as the view's own SQL writes them; a grouping as the
/// aggregates Tycho runs (a pivot's spread columns one `FILTER` each, cap
/// and "Other" included), then its view's filters; the sort, NULLs last.
/// Ties under a sort of a file's rows come in no promised order. Refused,
/// with the reason, for a view it can't express.
pub fn as_sql(
    view: &Controller,
    file: &[ColumnInfo],
    read: &FileRead,
) -> Result<String, Unwritten> {
    let (name, note) = bracketed(match read {
        FileRead::Exported { name, .. } => name,
        _ => &view.source().name,
    });
    let name = &name;
    let unzipped = read.unzipped();
    let compression = compression(name, unzipped.is_some());
    let from = match read {
        FileRead::Parquet | FileRead::Exported { .. } => {
            format!("read_parquet({})", string_literal(name))
        }
        FileRead::Csv { read, .. } => {
            let options = &read.options;
            let from = format!("read_csv({}, {options}{compression})", string_literal(name));
            match &read.star {
                Some(star) => format!("(SELECT {star} FROM {from})"),
                None => from,
            }
        }
        FileRead::Jsonl { columns, .. } => crate::jsonl::copied_sql(name, columns, compression),
    };
    let rows = view.source().rows;
    let scan = || match read {
        FileRead::Parquet | FileRead::Exported { .. } => Scan::parquet(name, rows),
        FileRead::Csv { .. } | FileRead::Jsonl { .. } => {
            Scan::relation(&format!("SELECT * FROM {from}"), rows)
        }
    };
    let refused = |why: String| Unwritten(why);
    let own = view.where_sql().map_err(|why| refused(why.to_string()))?;
    let (relation, condition, stored_order) = match view.of() {
        None => (from.clone(), own, None),
        Some(Of::AllRows { grouping, filters }) => {
            let groups = grouping
                .all_rows_sql(scan(), view.columns(), filters)
                .map_err(|why| refused(why.to_string()))?;
            let condition = match own {
                Some(own) => format!("({own}) AND {groups}"),
                None => groups,
            };
            (from.clone(), Some(condition), None)
        }
        Some(Of::Grouping(grouping)) => {
            let sql = grouping
                .sql(scan(), file)
                .map_err(|why| refused(why.to_string()))?;
            // The stored table's own order, which a sort's copy keeps for
            // its ties: the count most first, then the keys, NULLs last.
            let sql_columns = view.sql_columns();
            let keys = grouping.keys.len();
            let order = std::iter::once((sql_columns[keys].name.clone(), "DESC"))
                .chain(
                    sql_columns[..keys]
                        .iter()
                        .map(|column| (column.name.clone(), "NULLS LAST")),
                )
                .collect::<Vec<_>>();
            (format!("({sql})"), own, Some(order))
        }
    };
    let columns = columns(view);
    // Each term its column's SQL name and the rest.
    let mut order: Vec<(String, &str)> = Vec::new();
    // The view's own sort, if any, is the first term, written as the view
    // writes it.
    let mut sorted = None;
    if let Some((index, direction)) = view.sort() {
        let column = view.sql_columns()[index].name.clone();
        sorted = Some((direction == Direction::Desc, view.sorted_as(index)));
        order.push((column, ""));
    }
    if let Some(stored) = stored_order {
        // The stored order breaks the sort's ties; with the sort its own
        // first term, it's the order alone. Intervals of one length (`1
        // month`, `30 days`) are ties their own text breaks.
        let lengths = matches!(sorted, Some((_, crate::filter::Sorted::Intervals)));
        for (column, rest) in stored {
            if lengths || !order.iter().any(|(written, _)| *written == column) {
                order.push((column, rest));
            }
        }
    }
    // DuckDB binds an `ORDER BY` name to the select list's aliases before
    // the relation's columns: where a term's name is another column's
    // header (a pivot's spread value `c1`, or `count`), the relation is
    // named and the terms read through it.
    let shadowed = order.iter().any(|(name, _)| {
        columns
            .iter()
            .any(|column| column.label == *name && column.sql != *name)
    });
    let (relation, through) = if shadowed {
        (format!("{relation} AS {VIEW}"), format!("{VIEW}."))
    } else {
        (relation, String::new())
    };
    let mut sql = note.map(|note| format!("{note}\n")).unwrap_or_default();
    if let FileRead::Exported { note, .. } = read {
        for line in note {
            sql.push_str(line);
            sql.push('\n');
        }
    }
    if matches!(read, FileRead::Jsonl { marked: true, .. }) {
        sql.push_str(crate::jsonl::MARK_NOTE);
        sql.push('\n');
    }
    if unzipped.is_some_and(|unzipped| unzipped.zeros) {
        sql.push_str(ZEROS_NOTE);
        sql.push('\n');
    }
    sql.push_str(&format!("SELECT {} FROM {relation}", select_list(&columns)));
    if let Some(condition) = condition {
        sql.push_str(&format!(" WHERE {condition}"));
    }
    if !order.is_empty() {
        let terms: Vec<String> = order
            .iter()
            .enumerate()
            .map(|(at, (column, rest))| {
                let name = format!("{through}{}", quote_identifier(column));
                match sorted.filter(|_| at == 0) {
                    Some((descending, sorted)) => {
                        crate::filter::order_sql(&name, descending, sorted)
                    }
                    None => format!("{name} {rest}"),
                }
            })
            .collect();
        sql.push_str(&format!(" ORDER BY {}", terms.join(", ")));
    }
    Ok(sql)
}

/// A file's name as the copied SQL reads it, with the line above the SQL
/// that says why where it changed: each `[`, `*`, and `?`, which DuckDB
/// reads in a path as a pattern (`r[1].parquet` reads `r1.parquet`),
/// written in brackets so it reads as itself (`docs/DECISIONS.md`,
/// "Scope", 2026-12-13, "The copied SQL brackets…"). Tycho's own SQL names
/// the file by a name of its own and holds none.
pub fn bracketed(name: &str) -> (String, Option<String>) {
    const PATTERN: [char; 3] = ['[', '*', '?'];
    let mut written = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            '[' => written.push_str("[[]"),
            '*' => written.push_str("[*]"),
            '?' => written.push_str("[?]"),
            c => written.push(c),
        }
    }
    let said: Vec<String> = PATTERN
        .iter()
        .filter(|c| name.contains(**c))
        .map(|c| match c {
            '[' => "[ is written [[]".to_owned(),
            c => format!("{c} is written [{c}]"),
        })
        .collect();
    let note = (!said.is_empty())
        .then(|| format!("-- {} so DuckDB reads the name as itself", said.join(", ")));
    (written, note)
}

/// `bytes` scaled to a decimal unit, two figures: its value and the unit's
/// index in `size`'s units (none under a kilobyte).
fn scaled(bytes: u64) -> (f64, Option<usize>) {
    if bytes < 1000 {
        return (bytes as f64, None);
    }
    let mut value = bytes as f64 / 1000.0;
    let mut unit = 0;
    while round_two(value) >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    (round_two(value), Some(unit))
}

/// A value to two figures as `size` writes it: `3.4`, `48`.
fn figures(value: f64) -> String {
    if value < 10.0 {
        let text = format!("{value:.1}");
        text.trim_end_matches(".0").to_owned()
    } else {
        format!("{value:.0}")
    }
}

/// The units `size` says.
const UNITS: [&str; 4] = ["kB", "MB", "GB", "TB"];

/// How far a write has come, in its whole's unit: "3.4 of about 8 MB";
/// where the size isn't known (a Parquet file from a CSV), the bytes so
/// far, "3.4 MB so far".
pub fn progress_words(done: u64, estimate: Estimate) -> String {
    match estimate {
        Estimate::Bytes(whole) => {
            let (_, unit) = scaled(whole);
            let done = match unit {
                // The bytes so far in the whole's unit, two figures.
                Some(unit) => {
                    let value = done as f64 / 1000f64.powi(unit as i32 + 1);
                    figures(if value > 0.0 { round_two(value) } else { 0.0 })
                }
                None => done.to_string(),
            };
            format!("{done} of {}", about(whole))
        }
        Estimate::Unknown { .. } => format!("{} so far", size(done)),
    }
}

/// An export's task's name in the list: "Writing gcat-all-rows.csv"
/// (Export 4).
pub fn task_label(name: &str) -> String {
    format!("Writing {name}")
}

/// It as the next task's wait says it: "the export of gcat-all-rows.csv".
pub fn task_noun(name: &str) -> String {
    format!("the export of {name}")
}

/// What its task says under its name as it writes: under its bar, "3.4
/// of about 8 MB"; in DuckDB's memory, where
/// nothing is counted, "Writes gcat-all-rows.csv in memory · about 8 MB".
pub fn task_reads(name: &str, done: Option<u64>, estimate: Option<Estimate>) -> String {
    match (done, estimate) {
        (Some(done), Some(estimate)) => {
            // Under its bar, beside the name the task's label gives
            // (Export 4 and 6).
            progress_words(done, estimate)
        }
        (Some(done), None) => format!("Writes {name} · {} so far", size(done)),
        (None, Some(estimate)) => match estimate.words() {
            Some(about) => format!("Writes {name} in memory · {about}"),
            None => format!("Writes {name} in memory"),
        },
        (None, None) => format!("Writes {name} in memory"),
    }
}

/// Where a saved file went: a download is handed over, never saved
/// ([`Said::Sent`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Saved {
    /// To the place picked in the save dialog, under the name picked.
    Picked(String),
}

/// An export's log entry, as it goes (`docs/DECISIONS.md`, "Scope",
/// 2026-12-09, "An export's commands, name, and words").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    /// Waiting its turn behind another task.
    Waiting {
        name: String,
    },
    /// Writing: its bytes so far where they're counted (none in memory).
    Writing {
        name: String,
        done: Option<u64>,
        estimate: Option<Estimate>,
    },
    /// Saved, `bytes` in all, `kept` while its stored copy is kept for
    /// "Save again" and `gone` once it was removed.
    Saved {
        name: String,
        to: Saved,
        bytes: u64,
        copy: Copy,
        texts: Texts,
        /// What it says of cells the file's reading emptied, a line a
        /// column (`crate::xlsx::Reading::emptied_lines`).
        emptied: Vec<String>,
    },
    Stopped,
    /// It failed, `why`; the entry names its file as the notice does
    /// (Export 12).
    Failed {
        name: String,
        why: String,
    },
    /// Measuring its size at its turn, before anything is written
    /// (Export 11; `crate::export::machine`).
    Measuring {
        name: String,
        /// Built in DuckDB's memory (a window with no storage), not in the
        /// browser's storage: what its task's line says it's judged by.
        in_memory: bool,
    },
    /// What writes an XLSX file being fetched, at its turn.
    Loading {
        name: String,
    },
    /// Counting the values it writes as text, judged and not yet written
    /// ([`Texts`]).
    Counting {
        name: String,
    },
    /// Past DuckDB, copied to the file picked, `bytes` where they were
    /// counted: no Stop (Export 10).
    Saving {
        name: String,
        bytes: Option<u64>,
    },
    /// Handed to the browser's downloads, which the page can't follow
    /// further (`docs/DECISIONS.md`, "Scope", 2026-12-13, "A download's
    /// end says it was handed over…").
    Sent {
        name: String,
        bytes: u64,
        copy: Copy,
        texts: Texts,
        /// As [`Said::Saved`]'s.
        emptied: Vec<String>,
    },
    /// Its size couldn't be measured: nothing was written.
    Unmeasured {
        name: String,
        why: String,
    },
    /// The opened `file` it read isn't the one opened any more: nothing was
    /// written, and the file and its views stay (`docs/DECISIONS.md`,
    /// "Scope", 2026-12-22, "An export that fails because its file
    /// changed…").
    Changed {
        file: String,
    },
}

/// A downloaded export's stored copy, which "Save again" saves from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copy {
    /// None was kept: the file was copied to the place picked, or built
    /// in memory.
    None,
    Kept,
    /// Kept, then removed (the next export, the file's close, the next
    /// start).
    Gone,
}

/// What a kept copy's entry says beside its "Save again" (Export 7).
pub const COPY_KEPT: &str =
    "A copy stays in this browser until the next export, or until the file is closed.";

/// What a kept copy's entry says once it's removed.
pub const COPY_GONE: &str = "The copy for Save again is no longer kept.";

/// What a kept copy's entry says once "Save again" failed: its own words,
/// then why (the copy stays kept, so it can be pressed again).
pub fn save_again_failed(said: &Said, why: &str) -> String {
    format!(
        "{}. Couldn't save it again: {}.",
        said.words(),
        why.trim_end_matches('.')
    )
}

impl Said {
    /// The entry's reply: its file's name as a reply says it
    /// (`crate::command::said`).
    pub fn words(&self) -> String {
        let mut said = self.clone();
        match &mut said {
            Said::Waiting { name }
            | Said::Writing { name, .. }
            | Said::Saved { name, .. }
            | Said::Failed { name, .. }
            | Said::Measuring { name, .. }
            | Said::Counting { name }
            | Said::Loading { name }
            | Said::Saving { name, .. }
            | Said::Sent { name, .. }
            | Said::Unmeasured { name, .. }
            | Said::Changed { file: name } => *name = crate::command::said(name),
            Said::Stopped => {}
        }
        said.plain_words()
    }

    fn plain_words(&self) -> String {
        match self {
            Said::Waiting { name } => format!("Waiting its turn to write {name}"),
            Said::Writing {
                name,
                done: Some(done),
                estimate: Some(estimate),
            } => format!("Writing {name} · {}", progress_words(*done, *estimate)),
            Said::Writing {
                name,
                done: Some(done),
                estimate: None,
            } => format!("Writing {name} · {} so far", size(*done)),
            Said::Writing {
                name,
                done: None,
                estimate,
            } => match estimate.and_then(Estimate::words) {
                Some(about) => format!("Writing {name} in memory · {about}"),
                None => format!("Writing {name} in memory"),
            },
            Said::Saved {
                to, bytes, copy, ..
            } => {
                let Saved::Picked(picked) = to;
                let p = crate::command::said(picked);
                let saved = format!("Saved {p} · {}", size(*bytes));
                match copy {
                    Copy::Gone => format!("{saved}. {COPY_GONE}"),
                    Copy::None | Copy::Kept => saved,
                }
            }
            Said::Stopped => "Stopped. Nothing was saved.".into(),
            Said::Failed { name, why } => format!(
                "Couldn't write {name}: {}. Nothing was saved.",
                why.trim_end_matches('.')
            ),
            Said::Measuring { name, .. } => format!("Measuring {name} before it's written"),
            Said::Loading { name } => format!("Loading XLSX support to write {name}"),
            Said::Counting { name } => {
                format!("Counting any NaN and infinity in {name} before it's written")
            }
            Said::Saving {
                name,
                bytes: Some(bytes),
            } => format!(
                "Saving {name} · copying {} to the file you picked",
                size(*bytes)
            ),
            Said::Saving { name, bytes: None } => {
                format!("Saving {name} · copying it to the file you picked")
            }
            Said::Sent {
                name, bytes, copy, ..
            } => {
                let sent = format!("Sent {name} to your downloads · {}", size(*bytes));
                match copy {
                    Copy::Gone => format!("{sent}. {COPY_GONE}"),
                    Copy::None | Copy::Kept => sent,
                }
            }
            Said::Unmeasured { name, why } => format!(
                "Couldn't measure the size of {name}: {}. Nothing was saved.",
                why.trim_end_matches('.')
            ),
            Said::Changed { file } => format!(
                "{file} changed since it was opened, so it can't be exported: open it as it is now."
            ),
        }
    }

    /// The entry's lines under its reply, kept through "Save again": the
    /// values the file has written as text ([`Texts::lines`]), then the cells
    /// it holds as empty that the file doesn't, the first [`texts::MOST_LINES`]
    /// columns' each.
    pub fn lines(&self) -> Vec<String> {
        match self {
            Said::Saved { texts, emptied, .. } | Said::Sent { texts, emptied, .. } => {
                let mut lines = texts.lines();
                lines.extend(emptied.iter().take(texts::MOST_LINES).cloned());
                let more = emptied.len().saturating_sub(texts::MOST_LINES);
                lines.extend(texts::more(more).map(|more| format!("and {more}")));
                lines
            }
            _ => Vec::new(),
        }
    }

    /// What its task's line says: while it measures, what it's measured
    /// for (Export 11), and while it counts, what it counts; else its entry's words with the file's name bare,
    /// as every task's name is (`docs/DECISIONS.md`, "Scope", 2026-12-15,
    /// "What a column's number names…").
    pub fn task_line(&self) -> String {
        match self {
            Said::Measuring {
                in_memory: true, ..
            } => format!(
                "Measuring its size first: a file built in memory is kept under {}",
                size(MEMORY_CAP)
            ),
            Said::Measuring {
                in_memory: false, ..
            } => "Measuring its size first: it's written only if it fits in this browser's storage"
                .into(),
            Said::Loading { .. } => "Loading XLSX support first: it's fetched once".into(),
            Said::Counting { .. } => {
                "Counting any NaN and infinity first: they're written as text".into()
            }
            _ => self.plain_words(),
        }
    }

    /// What the notice over the table's foot says of its end
    /// (`docs/DECISIONS.md`, "Scope", 2026-12-09, "An export's end is said
    /// in the notice"): as its entry says it, a failure with the file's
    /// name; nothing for a Stop, whose press was the answer, or while it
    /// goes. A saved file's values written as text are said after it.
    pub fn notice(&self) -> Option<String> {
        match self {
            Said::Saved { texts, .. } | Said::Sent { texts, .. } => {
                let words = self.words();
                Some(match texts.notice() {
                    Some(texts) => format!("{words}. {texts}"),
                    None => words,
                })
            }
            Said::Failed { .. } | Said::Unmeasured { .. } | Said::Changed { .. } => {
                Some(self.words())
            }
            Said::Waiting { .. }
            | Said::Writing { .. }
            | Said::Measuring { .. }
            | Said::Counting { .. }
            | Said::Loading { .. }
            | Said::Saving { .. }
            | Said::Stopped => None,
        }
    }

    /// What the notice says of the exports DuckDB's stop failed, `names`
    /// the running one first: none for none; the first by its name and
    /// the rest counted.
    pub fn stopped_notice(names: &[String]) -> Option<String> {
        let (first, rest) = names.split_first()?;
        let more = match rest.len() {
            0 => String::new(),
            n => format!(" and {n} more"),
        };
        Some(format!(
            "Couldn't write {first}{more}: DuckDB stopped. Nothing was saved."
        ))
    }

    /// What the live region says of it, once: its start, then its end.
    pub fn news(&self) -> Option<String> {
        match self {
            Said::Waiting { .. }
            | Said::Measuring { .. }
            | Said::Counting { .. }
            | Said::Loading { .. }
            | Said::Saving { .. } => None,
            Said::Writing { name, .. } => Some(format!("Writing {name}.")),
            Said::Saved { .. } | Said::Sent { .. } => self.notice(),
            Said::Stopped
            | Said::Failed { .. }
            | Said::Unmeasured { .. }
            | Said::Changed { .. } => Some(self.words()),
        }
    }
}

/// An item of the Share menu, as its line says it: the file it saves, its
/// rows and its size, and why it can't be saved now; and the panel a
/// refused one opens (Export 3 and 8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub name: String,
    /// "29,118 rows · about 8 MB · A spreadsheet opens it"; a Parquet
    /// file from a CSV, "29,118 rows · smaller than the CSV".
    pub line: String,
    /// Why it can't be saved now: no room, or over a private window's cap,
    /// as the bar refuses it.
    pub refused: Option<String>,
    /// The panel's facts: the rows, the columns, the values, the size.
    pub facts: Vec<String>,
    /// The panel's refusal and the menu's line in the item's, where it's
    /// refused for its size.
    pub refusal: Option<Refusal>,
}

impl Item {
    /// It with `note` ([`not_reopened`]) said after its line, and with the
    /// panel's facts.
    pub fn noted(mut self, note: Option<String>) -> Self {
        if let Some(note) = note {
            self.line = format!("{} · {note}", self.line);
            self.facts.push(note);
        }
        self
    }
}

/// What a refused item says: in the menu, in place of its line, and in
/// the panel it opens, with the ways around it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Refusal {
    /// "About 480 MB, over the 100 MB a private window can save. See the
    /// ways around it."
    pub line: String,
    /// "Too large to save from a private window".
    pub title: String,
    pub body: String,
}

/// What the panel says of the view an item saves: its columns drawn of
/// all it has, and whether it's sorted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Shape {
    pub shown: usize,
    pub total: usize,
    pub sorted: bool,
    /// A JSONL file's size can't be told from the rows held, a remote
    /// file's, where a nested value was cut ([`jsonl::held`]): it's measured
    /// as it's exported.
    pub cut: bool,
    /// An XLSX file's size can't be told yet: what writes one isn't in, or a
    /// remote file's first rows would be read for it.
    pub unsized_xlsx: bool,
}

impl Shape {
    /// Whether `format`'s size waits for the export to measure it.
    fn sized_later(self, format: Format) -> bool {
        match format {
            Format::Csv | Format::Parquet => false,
            Format::Xlsx => self.unsized_xlsx,
            Format::Jsonl => self.cut,
        }
    }
}

/// What an item says in place of a size that can't be told until the export
/// measures it ([`Shape::sized_later`]).
const SIZED_LATER: &str = "its size is measured when you export";

impl Format {
    /// As the menu and the panel name it.
    pub fn label(self) -> &'static str {
        match self {
            Format::Csv => "CSV",
            Format::Xlsx => "XLSX",
            Format::Parquet => "Parquet",
            Format::Jsonl => "JSONL",
        }
    }

    /// What its item's line and the panel's size say it is, past its rows
    /// and size: whether a spreadsheet opens a CSV's `rows`, what a workbook
    /// holds, and how a JSONL file is laid out.
    fn about(self, rows: Option<u64>) -> Option<&'static str> {
        match self {
            Format::Csv => rows.map(spreadsheet_line),
            Format::Xlsx => Some("A plain new workbook: values on one sheet"),
            Format::Parquet => None,
            Format::Jsonl => Some("One object on each line"),
        }
    }
}

/// The smallest format other than `format` that holds the view's `rows` and
/// `columns` and whose estimate fits `storage`, a way around its refusal; one whose size isn't known goes by the CSV's it's
/// judged on, and before the CSV, being the smaller (`docs/DECISIONS.md`,
/// "Scope", 2026-12-22, "An export refused for its size offers…").
pub fn smallest_other(
    format: Format,
    rows: Option<u64>,
    columns: usize,
    estimates: machine::Estimates,
    storage: Storage,
) -> Option<(Format, Estimate)> {
    Format::ALL
        .into_iter()
        .filter(|&other| other != format)
        .filter_map(|other| Some((other, estimates.of(other)?)))
        .filter(|&(other, estimate)| {
            fits(other, rows, columns, Some(estimate), Some(storage)) == Room::Fits
        })
        .min_by_key(|(_, estimate)| (estimate.judged(), matches!(estimate, Estimate::Bytes(_))))
}

/// `text` with its first letter in upper case.
fn capital(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Format `format`'s item: `rows` in view (none while they're counted),
/// its `estimate` (none before it's read), `room` once the storage's is
/// known, the view's `shape`, and `switch`, another format with its
/// estimate, a way around a refusal ([`smallest_other`]).
pub fn item(
    name: String,
    format: Format,
    rows: Option<u64>,
    estimate: Option<Estimate>,
    room: Option<Room>,
    shape: Shape,
    switch: Option<(Format, Estimate)>,
) -> Item {
    let mut parts = Vec::new();
    if let Some(rows) = rows {
        let s = if rows == 1 { "" } else { "s" };
        parts.push(format!("{} row{s}", crate::dataset::format_count(rows)));
    }
    match estimate {
        Some(Estimate::Bytes(bytes)) => parts.push(about(bytes)),
        Some(Estimate::Unknown { .. }) => parts.push(UNKNOWN.into()),
        None if shape.sized_later(format) => parts.push(SIZED_LATER.into()),
        None => {}
    }
    parts.extend(format.about(rows).map(str::to_owned));
    Item {
        name,
        line: parts.join(" · "),
        refused: room.and_then(Room::refusal),
        facts: facts(format, rows, estimate, room, shape),
        refusal: room.and_then(|room| refusal(format, estimate, room, switch)),
    }
}

/// The panel's facts (Export 3): "1,204,566 rows, in the order they're
/// sorted here", "All 6 columns", "Values in full, not as rounded here",
/// "About 480 MB · more rows than a spreadsheet opens", or a JSONL file's
/// "About 570 MB · one object on each line" (Export 14). One more than a
/// sheet holds has no size to say: none is ever read.
fn facts(
    format: Format,
    rows: Option<u64>,
    estimate: Option<Estimate>,
    room: Option<Room>,
    shape: Shape,
) -> Vec<String> {
    let order = if shape.sorted {
        "in the order they're sorted here"
    } else {
        "in the order shown here"
    };
    let rows_line = match rows {
        Some(1) => format!("1 row, {order}"),
        Some(rows) => format!("{} rows, {order}", crate::dataset::format_count(rows)),
        None => format!("The rows in view, {order}"),
    };
    let columns = match (shape.shown, shape.total) {
        (1, 1) => "The 1 column".to_owned(),
        (shown, total) if shown == total => format!("All {total} columns"),
        (shown, total) => format!("{shown} of {total} columns"),
    };
    let over = matches!(room, Some(Room::OverRows { .. } | Room::OverColumns { .. }));
    let size = match estimate {
        _ if over => None,
        Some(Estimate::Bytes(bytes)) => Some(capital(&about(bytes))),
        Some(Estimate::Unknown { .. }) => Some(capital(UNKNOWN)),
        None if shape.sized_later(format) => Some(capital(SIZED_LATER)),
        None => Some("Its size is being estimated".to_owned()),
    };
    let size = match (size, format.about(rows)) {
        (Some(size), Some(about)) => format!("{size} · {}", about.to_lowercase()),
        (None, Some(about)) => about.to_owned(),
        (size, None) => size.unwrap_or_default(),
    };
    vec![
        rows_line,
        columns,
        "Values in full, not as rounded here".to_owned(),
        size,
    ]
}

/// What a refused item says (Export 2, 3, 8, and 14), another format
/// offered where one fits.
fn refusal(
    format: Format,
    estimate: Option<Estimate>,
    room: Room,
    switch: Option<(Format, Estimate)>,
) -> Option<Refusal> {
    // The menu's line: "about 480 MB", or for a size not known, the
    // CSV's it's judged on.
    let sized = |needs: u64| match estimate {
        Some(Estimate::Unknown { .. }) => {
            format!("judged on the CSV's size, {}", about(needs))
        }
        _ => about(needs),
    };
    let switch = switch.map(|(other, estimate)| match estimate.words() {
        Some(size) => format!("switch to {} ({size})", other.label()),
        None => format!("switch to {} ({UNKNOWN})", other.label()),
    });
    let around = |first: &str| match &switch {
        Some(switch) => format!("{first}, hide columns, or {switch}"),
        None => format!("{first} or hide columns"),
    };
    let sql = format!(
        "To take all of it as {}, copy the view as SQL and run it in your own tool.",
        format.label()
    );
    let see = "See the ways around it.";
    // What a sheet doesn't hold: `first` makes it fit.
    let sheet = |title: &str, first: &str| {
        let around = match &switch {
            Some(switch) => format!("{first}, or {switch}"),
            None => first.to_owned(),
        };
        let over = room.refusal().unwrap_or_default();
        Refusal {
            line: format!("{over}. {see}"),
            title: title.into(),
            body: format!(
                "An XLSX file is saved as one sheet, and this view has {over}. {around}. To take all of it, copy the view as SQL and run it in your own tool.",
            ),
        }
    };
    match room {
        Room::Fits => None,
        Room::OverRows { .. } => Some(sheet("Too many rows for a sheet", "Filter the view")),
        Room::OverColumns { .. } => Some(sheet("Too many columns for a sheet", "Hide columns")),
        Room::NoRoom { needs, free } => Some(Refusal {
            line: format!(
                "{}, more than the {} free in this browser's storage. {see}",
                capital(&sized(needs)),
                size(free)
            ),
            title: "Not enough room in this browser's storage".into(),
            body: format!(
                "{}, and this browser has {} free for Tycho. {}. {sql}",
                match estimate {
                    Some(Estimate::Unknown { .. }) => format!(
                        "Its size isn't known until it's written, so it's judged on the CSV's, {}",
                        about(needs)
                    ),
                    _ => format!("The file is {}", about(needs)),
                },
                size(free),
                capital(&around("filter the view"))
            ),
        }),
        Room::OverCap { needs } => Some(Refusal {
            line: format!(
                "{}, over the {} a private window can save. {see}",
                capital(&sized(needs)),
                size(MEMORY_CAP)
            ),
            title: "Too large to save from a private window".into(),
            body: format!(
                "A private window gives Tycho nowhere to write a file, so it is built in memory, up to {}. Open Tycho in a regular window to save all of it, or {}. {sql}",
                size(MEMORY_CAP),
                around("filter the view")
            ),
        }),
    }
}

/// Share's export items and what an export's write asks and says, as the
/// page reads them (`web/src/frame/state.ts`, `ExportView`), kept by the
/// workbench (`crate::workbench::exporting`).
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportView {
    /// Share's items; none with no file open.
    pub csv: Option<Item>,
    pub xlsx: Option<Item>,
    pub parquet: Option<Item>,
    pub jsonl: Option<Item>,
    /// Why nothing can be saved now (DuckDB restarting).
    pub refused: Option<String>,
    /// The views an export is being written of: closing one asks first.
    pub writing: Vec<crate::views::ViewId>,
    /// The question held for its answer (`App.export_stop_answer`).
    pub asking: Option<String>,
    /// What the live region says once, a new number each time.
    pub news: Option<(u32, String)>,
}

pub mod jsonl;
pub mod machine;
pub mod texts;
pub mod width;
pub mod xlsx;

#[cfg(test)]
pub(crate) mod check;
#[cfg(test)]
mod tests;
