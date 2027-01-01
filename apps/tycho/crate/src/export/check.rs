//! What `just tycho export-check` runs (`data/export-check.ts`): each case
//! a view, as the crate writes its export and its SQL text, over a file on
//! native DuckDB. The script runs each case's `setup` (what the view built:
//! a CSV's table, a grouping's stored table, a sort's copy, as the engine
//! builds them), then its `copy` to a file of each format, and holds:
//!
//! - the file read back against `rows` (the view's rows read there
//!   directly), row for row in order, its header the view's `labels`, a
//!   Parquet file's types `rows`' own and its codec zstd;
//! - `as_sql`, run over the same source file by its name, against `rows`:
//!   the same rows (a multiset), and in the same order wherever the view's
//!   order is total;
//! - the estimate against the size written: `sample`'s bytes a row with
//!   `header`, and for a Parquet file of a Parquet file's rows `footer`'s
//!   `kept` columns by the share of rows;
//! - the JSONL file's lines, each parsed, against `rows`, and its size
//!   against its own estimates: `lines_sample`'s, and the one measured from
//!   the rows a table holds (`page`, those rows as a page holds them, read by
//!   the script and given back to `print_held_estimates`).
//!
//! - the rows a workbook is written of (`sheet`) against `rows`, row for row.
//!
//! `print_sheet_checks` writes what leaves DuckDB for a workbook of one value
//! at a time (`TYCHO_EXPORT_VALUES`), which `data/xlsx-write-check.ts` hands to
//! the module itself. `print_line_checks` writes the `COPY` of one value of a type at a time
//! (`TYCHO_EXPORT_VALUES`), for the types no file here holds.
//!
//! The source files' columns come from the script (`TYCHO_EXPORT_FILES`,
//! a JSON object of each file's path, its columns, and its rows), and the
//! cases' paths from it too, so the crate reads no file.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{Value as Json, json};

use seiza_duckdb::sql::{ColumnInfo, keep_case, quote_identifier, string_literal};

use super::{
    Column, FileRead, Format, SAMPLE_ROWS, Target, ZEROS_NOTE, as_sql, columns, copy_sql,
    csv_sample_sql, footer_sql, header_bytes, jsonl, rows_sql, texts, width, xlsx,
};
use crate::chunked::Unzipped;
use crate::csv::Dialect;
use crate::filter::{Direction, Filter, Filters, Op, Value, Values};
use crate::group::{Across, Grouping, Key, Period, Summary};
use crate::view::{Controller, Of, SourceKind, SourceView};

/// The engine's row number's column (`crate::view_rows::ROW`).
const ROW: &str = crate::view_rows::ROW;

#[derive(Deserialize)]
struct File {
    /// Its name, as the copied SQL reads it.
    path: String,
    /// Where what the view built reads it, where that isn't `path`: the
    /// app reads a file under a name of its own, so a name DuckDB would
    /// read as a pattern (`r[1].parquet`) meets only the copied SQL.
    #[serde(default)]
    read: Option<String>,
    columns: Vec<(String, String)>,
    rows: u64,
}

impl File {
    /// Where what the view built reads it.
    fn read(&self) -> &str {
        self.read.as_deref().unwrap_or(&self.path)
    }
}

/// How a case's source is read: a Parquet file where it lies, or a CSV
/// or a JSON Lines file copied into a table as Tycho's chunks are (a JSON
/// Lines file's columns as its reading holds them).
enum Source {
    Parquet,
    Csv(Dialect),
    Lines(Vec<crate::jsonl::Column>),
}

/// The file's columns as the view reads them: a JSON Lines file's as its
/// tables store them (a nested key's `JSON`), any other's as the script
/// gave them.
fn file_columns(case: &Case, file: &File) -> Vec<ColumnInfo> {
    match &case.source {
        Source::Lines(columns) => crate::jsonl::infos(columns),
        _ => infos(file),
    }
}

struct Case {
    name: &'static str,
    /// The key of its file in `TYCHO_EXPORT_FILES`.
    file: &'static str,
    source: Source,
    view: Controller,
    /// The order is total: `as_sql`'s rows come in the same order.
    total: bool,
    /// The file stands for the rows of a workbook's sheet of this name: its
    /// SQL reads a Parquet file of them, exported first ([`exported`]).
    sheet: Option<&'static str>,
}

/// The `COPY` of "New view of all rows" of the sheet `case` is of, where its
/// SQL says to write it first, and how that SQL reads it.
fn exported(case: &Case, file: &File) -> Option<(Json, FileRead)> {
    let FileRead::Exported { name, note } = FileRead::sheet("Sales 2026.xlsx", case.sheet?, false)
    else {
        unreachable!("a sheet's");
    };
    let folder = std::path::Path::new(&file.path).parent().unwrap();
    let path = folder.join(name).to_str().unwrap().to_owned();
    let every = Controller::of_file(source_view(file, SourceKind::Xlsx), &infos(file));
    let whole = format!(
        "SELECT * FROM read_parquet({})",
        string_literal(file.read())
    );
    let copy = copy_sql(
        &whole,
        &columns(&every),
        Format::Parquet,
        &path,
        Target::Memory,
        None,
    );
    Some((json!(copy), FileRead::Exported { name: path, note }))
}

fn filter(column: &str, op: Op, value: Values) -> Filter {
    Filter {
        column: column.into(),
        period: None,
        op,
        value,
    }
}

fn text(value: &str) -> Values {
    Values::One(Value::Text(value.into()))
}

fn number(value: i64) -> Values {
    Values::One(Value::Number(value.into()))
}

fn infos(file: &File) -> Vec<ColumnInfo> {
    file.columns
        .iter()
        .map(|(name, data_type)| ColumnInfo::new(name.clone(), data_type.clone()))
        .collect()
}

/// How Tycho ended reading a CSV: its dialect, its columns' types, and
/// whether its load met a quoted empty field.
fn csv_reading(dialect: &Dialect, file: &File) -> crate::read::Reading {
    let reading = crate::read::Reading::new(Default::default(), dialect.clone(), infos(file));
    let bytes = std::fs::read(file.read()).expect("the CSV");
    reading
        .quoted_empty
        .set(bytes.windows(2).any(|pair| pair == b"\"\""));
    reading
}

fn source_view(file: &File, kind: SourceKind) -> SourceView {
    SourceView {
        kind,
        name: file.path.clone(),
        rows: file.rows,
        read: None,
        sheet: None,
    }
}

/// The file's own view, with `filters`, the sort, and the columns hidden
/// and moved as `arrange` does.
fn rows_view(
    file: &File,
    kind: SourceKind,
    filters: Vec<Filter>,
    sort: Option<(&str, Direction)>,
    arrange: impl FnOnce(&mut crate::view::ViewState),
) -> Controller {
    let columns = infos(file);
    let mut view = Controller::of_file(source_view(file, kind), &columns);
    for filter in filters {
        view.add_filter(filter).expect("a filter its column takes");
    }
    if let Some((name, direction)) = sort {
        let index = columns.iter().position(|c| c.name == name).unwrap();
        view.set_sort(Some((index, direction)));
    }
    let mut state = view.view();
    arrange(&mut state);
    Controller::new(&state, &columns).expect("a view of the file")
}

/// A grouping's view, its own filters and sort, as the workbench makes one
/// (`made_of`, and a carried pivot's labels).
fn grouped_view(
    file: &File,
    grouping: Grouping,
    filters: Vec<Filter>,
    sort: Option<(&str, Direction)>,
) -> Controller {
    let source = infos(file);
    let columns = grouping.columns(&source).expect("a grouping of the file");
    let labels = grouping.labels(&source).expect("its labels");
    let mut view = Controller::made_of(
        source_view(file, SourceKind::Parquet),
        &columns,
        Of::Grouping(grouping),
    )
    .labeled(labels);
    for filter in filters {
        view.add_filter(filter).expect("a filter its column takes");
    }
    if let Some((name, direction)) = sort {
        let index = view.columns().iter().position(|c| c.name == name).unwrap();
        view.set_sort(Some((index, direction)));
    }
    view
}

fn cases(files: &BTreeMap<String, File>) -> Vec<Case> {
    let gcat = &files["gcat"];
    let odd = &files["odd"];
    let bracketed = &files["bracketed"];
    let parquet = |name, file: &'static str, view, total| Case {
        name,
        file,
        source: Source::Parquet,
        view,
        total,
        sheet: None,
    };
    // A sheet's kinds of column; its name ends a line, and holds what DuckDB
    // reads in a path as a pattern.
    let sheet = |name, view, total| Case {
        sheet: Some("Q1 [all]\nSELECT 1; --"),
        ..parquet(name, "sheet", view, total)
    };
    let of_sheet = &files["sheet"];
    let payloads = || filter("object_type", Op::Eq, text("Payload"));
    let mut cases = vec![
        parquet(
            "gcat, all rows",
            "gcat",
            rows_view(gcat, SourceKind::Sample, Vec::new(), None, |_| {}),
            true,
        ),
        parquet(
            "gcat, filtered and sorted, a column hidden and one moved",
            "gcat",
            rows_view(
                gcat,
                SourceKind::Sample,
                vec![payloads()],
                Some(("launch_date", Direction::Desc)),
                |state| {
                    state.columns[1].hidden = true;
                    let moved = state.columns.remove(3);
                    state.columns.insert(0, moved);
                },
            ),
            false,
        ),
        parquet(
            "gcat, no rows",
            "gcat",
            rows_view(
                gcat,
                SourceKind::Sample,
                vec![filter("mass_kg", Op::Lt, number(-1))],
                None,
                |_| {},
            ),
            true,
        ),
        parquet(
            "gcat, grouped by owner with a sum",
            "gcat",
            grouped_view(
                gcat,
                Grouping::new(
                    vec![Key::column("owner")],
                    vec![Summary::read("sum(mass_kg)").unwrap()],
                    Vec::<Filter>::new(),
                ),
                Vec::new(),
                None,
            ),
            true,
        ),
        parquet(
            "gcat, a period key: launch_date by year",
            "gcat",
            grouped_view(
                gcat,
                Grouping::new(
                    vec![Key::by("launch_date", Period::Year)],
                    Vec::new(),
                    Vec::<Filter>::new(),
                ),
                Vec::new(),
                None,
            ),
            true,
        ),
        parquet(
            "gcat, grouped under the view's filter and sorted by its key",
            "gcat",
            grouped_view(
                gcat,
                Grouping::new(vec![Key::column("orbit")], Vec::new(), vec![payloads()]),
                vec![filter("count", Op::Gt, number(10))],
                Some(("orbit", Direction::Asc)),
            ),
            true,
        ),
        parquet(
            "gcat, a pivot: country across orbit, its values carried",
            "gcat",
            grouped_view(
                gcat,
                Grouping {
                    across: Some(
                        Across::carried(
                            "orbit",
                            None,
                            ["LEO/I", "GEO/S", "", "Other", "country"]
                                .into_iter()
                                .map(|value| Value::Text(value.into()))
                                .collect(),
                        )
                        .unwrap(),
                    ),
                    ..Grouping::new(
                        vec![Key::column("country")],
                        Vec::new(),
                        Vec::<Filter>::new(),
                    )
                },
                Vec::new(),
                None,
            ),
            true,
        ),
        parquet(
            "gcat, a pivot whose headers differ only by case",
            "gcat",
            grouped_view(
                gcat,
                Grouping {
                    across: Some(
                        Across::carried(
                            "orbit",
                            None,
                            ["LEO/I", "leo/i", "GEO/S", "", "Other", "country"]
                                .into_iter()
                                .map(|value| Value::Text(value.into()))
                                .collect(),
                        )
                        .unwrap(),
                    ),
                    ..Grouping::new(
                        vec![Key::column("country")],
                        Vec::new(),
                        Vec::<Filter>::new(),
                    )
                },
                Vec::new(),
                None,
            ),
            true,
        ),
        parquet(
            "gcat, duplicates of name",
            "gcat",
            {
                let source = infos(gcat);
                let (grouping, repeated) =
                    crate::group::duplicates(&["name".into()], Filters::new(), &source).unwrap();
                grouped_view(gcat, grouping, vec![repeated], None)
            },
            true,
        ),
        parquet(
            "gcat, every row of orbit's groups over 1,000 rows",
            "gcat",
            {
                let source = infos(gcat);
                let grouping =
                    Grouping::new(vec![Key::column("orbit")], Vec::new(), Vec::<Filter>::new());
                let grouped: Filters = vec![filter("count", Op::Gt, number(1000))].into();
                Controller::made_of(
                    source_view(gcat, SourceKind::Sample),
                    &source,
                    Of::AllRows {
                        grouping,
                        filters: grouped,
                    },
                )
            },
            true,
        ),
        parquet(
            "odd values",
            "odd",
            rows_view(odd, SourceKind::Parquet, Vec::new(), None, |_| {}),
            true,
        ),
        sheet(
            "a sheet, all rows",
            rows_view(of_sheet, SourceKind::Xlsx, Vec::new(), None, |_| {}),
            true,
        ),
        sheet(
            "a sheet, filtered by a date and a text and sorted by a length of time",
            rows_view(
                of_sheet,
                SourceKind::Xlsx,
                vec![
                    filter("due", Op::Ge, text("2026-01-06")),
                    filter("region", Op::Ne, text("West")),
                ],
                Some(("took", Direction::Desc)),
                |state| state.columns[2].hidden = true,
            ),
            false,
        ),
        sheet(
            "a sheet, grouped by a time of day with a sum",
            grouped_view(
                of_sheet,
                Grouping::new(
                    vec![Key::column("at")],
                    vec![Summary::read("sum(amount)").unwrap()],
                    Vec::<Filter>::new(),
                ),
                Vec::new(),
                None,
            ),
            false,
        ),
        // Every type a JSONL line writes its own way, under names that need
        // escapes; a `JSON` column pretty-printed; and nested values.
        parquet(
            "a value of each type, its names in need of escapes",
            "types",
            rows_view(
                &files["types"],
                SourceKind::Parquet,
                Vec::new(),
                None,
                |_| {},
            ),
            true,
        ),
        parquet(
            "nested values whose types JSON has no form for",
            "nested_typed",
            rows_view(
                &files["nested_typed"],
                SourceKind::Parquet,
                Vec::new(),
                None,
                |_| {},
            ),
            true,
        ),
        // A decimal with no digit before its point, whose summaries the
        // grouping calls `DOUBLE`.
        parquet(
            "a grouping's least, most, and median of a decimal under one",
            "types",
            grouped_view(
                &files["types"],
                Grouping::new(
                    vec![Key::column("ok")],
                    ["min", "max", "median"]
                        .map(|of| Summary::read(&format!("{of}(a \"share\" of)")).unwrap())
                        .to_vec(),
                    Vec::<Filter>::new(),
                ),
                Vec::new(),
                None,
            ),
            false,
        ),
        parquet(
            "nested lists, grouped by one of them",
            "nested_lists",
            grouped_view(
                &files["nested_lists"],
                Grouping::new(
                    vec![Key::column("objects")],
                    Vec::new(),
                    Vec::<Filter>::new(),
                ),
                Vec::new(),
                None,
            ),
            false,
        ),
        parquet(
            "nested texts",
            "nested_text",
            rows_view(
                &files["nested_text"],
                SourceKind::Parquet,
                Vec::new(),
                None,
                |_| {},
            ),
            true,
        ),
        parquet(
            "nested values past what a page holds",
            "nested_long",
            rows_view(
                &files["nested_long"],
                SourceKind::Parquet,
                Vec::new(),
                None,
                |_| {},
            ),
            true,
        ),
        parquet(
            "embeddings, the first 1,000",
            "embeddings",
            rows_view(
                &files["embeddings"],
                SourceKind::Parquet,
                vec![filter("id", Op::Lt, number(1000))],
                None,
                |_| {},
            ),
            true,
        ),
        // Named `r[1].parquet` beside an `r1.parquet` of fewer rows: the
        // copied SQL reads the file named, not the other.
        parquet(
            "r[1].parquet, all rows, beside r1.parquet",
            "bracketed",
            rows_view(bracketed, SourceKind::Parquet, Vec::new(), None, |_| {}),
            true,
        ),
        parquet(
            "r[1].parquet, grouped by its day, beside r1.parquet",
            "bracketed",
            grouped_view(
                bracketed,
                Grouping::new(vec![Key::column("day")], Vec::new(), Vec::<Filter>::new()),
                Vec::new(),
                None,
            ),
            false,
        ),
    ];
    // The CSVs, each read as Tycho ended with it: its dialect and types.
    let csv = |name, file: &'static str, dialect: Dialect, sort| {
        let source = &files[file];
        Case {
            name,
            file,
            sheet: None,
            source: Source::Csv(dialect),
            view: rows_view(source, SourceKind::Csv, Vec::new(), sort, |_| {}),
            total: sort.is_none(),
        }
    };
    cases.push(csv(
        "a CSV, its zeros kept as text",
        "zeros",
        Dialect::default(),
        None,
    ));
    cases.push(csv(
        "a CSV, its dates day first, sorted",
        "dates",
        Dialect {
            date_format: Some("%d/%m/%Y".into()),
            timestamp_format: Some("%d/%m/%Y %H:%M:%S".into()),
            ..Dialect::default()
        },
        Some(("issued", Direction::Asc)),
    ));
    cases.push(csv(
        "a CSV, a NULL beside an empty string",
        "odd_csv",
        Dialect::default(),
        None,
    ));
    // The JSON Lines files, each read as a first chunk reads it (the
    // script gives their sniffed columns): a nested key kept as `JSON`.
    let lines = |name, file: &'static str, sort| {
        let source = &files[file];
        let columns: Vec<crate::jsonl::Column> = infos(source)
            .iter()
            .map(|info| {
                crate::jsonl::Column::of(
                    info,
                    &crate::jsonl::Held {
                        values: 1,
                        ..Default::default()
                    },
                )
            })
            .collect();
        let stored = crate::jsonl::infos(&columns);
        let mut view = Controller::of_file(source_view(source, SourceKind::Jsonl), &stored);
        if let Some((column, direction)) = sort {
            let index = stored.iter().position(|c| c.name == column).unwrap();
            view.set_sort(Some((index, direction)));
        }
        Case {
            name,
            file,
            sheet: None,
            source: Source::Lines(columns),
            view,
            total: sort.is_none(),
        }
    };
    cases.push(lines(
        "a JSONL file, its nested values as their JSON",
        "lines_text",
        None,
    ));
    cases.push(lines(
        "a JSONL file of lists, sorted",
        "lines_lists",
        Some(("id", Direction::Desc)),
    ));
    cases
}

/// What the view built, as the engine builds it, and its whole rows in
/// its order (`ViewRows::whole_sql`): the setup to run first.
fn built(at: usize, case: &Case, file: &File) -> (Vec<String>, String) {
    let mut setup = Vec::new();
    let view = &case.view;
    // The source's rows, numbered.
    let numbered = match (&case.source, view.of()) {
        (_, Some(Of::Grouping(grouping))) => {
            let scan = crate::profile::Scan::parquet(file.read(), file.rows);
            let table = format!("export_g{at}");
            setup.push(format!(
                "CREATE TABLE {table} AS {}",
                grouping.sql(scan, &infos(file)).unwrap()
            ));
            format!("SELECT rowid AS {ROW}, * FROM {table}")
        }
        (Source::Csv(dialect), _) => {
            let table = format!("export_c{at}");
            setup.push(csv_reading(dialect, file).create_sql(
                &table,
                file.read(),
                &infos(file),
                true,
                None,
            ));
            format!("SELECT rowid AS {ROW}, * FROM {table}")
        }
        (Source::Lines(columns), _) => {
            let table = format!("export_j{at}");
            setup.push(crate::jsonl::create_sql(&table, file.read(), columns, None));
            format!("SELECT rowid AS {ROW}, * FROM {table}")
        }
        (Source::Parquet, _) => format!(
            "SELECT file_row_number AS {ROW}, * EXCLUDE (file_row_number) \
             FROM read_parquet({}, file_row_number = true)",
            string_literal(file.read())
        ),
    };
    // A filter's rows, by its `CASE`, as the engine's `kept_sql`.
    let condition = match view.of() {
        Some(Of::AllRows { grouping, filters }) => {
            let groups = grouping
                .all_rows_sql(
                    crate::profile::Scan::parquet(file.read(), file.rows),
                    view.columns(),
                    filters,
                )
                .unwrap();
            Some(match view.where_sql().unwrap() {
                Some(own) => format!("({own}) AND {groups}"),
                None => groups,
            })
        }
        _ => view.where_sql().unwrap(),
    };
    let rows = match condition {
        Some(condition) => format!(
            "SELECT * EXCLUDE (k) FROM (SELECT *, {} AS k FROM ({numbered})) WHERE k",
            keep_case(&condition)
        ),
        None => numbered,
    };
    // A sort's copy, as the engine stores it.
    let whole = match view.sort() {
        Some((index, direction)) => {
            let table = format!("export_s{at}");
            let column = quote_identifier(&view.sql_columns()[index].name);
            let direction = match direction {
                Direction::Asc => "ASC",
                Direction::Desc => "DESC",
            };
            setup.push(format!(
                "CREATE TABLE {table} AS SELECT * FROM ({rows}) ORDER BY {column} {direction} NULLS LAST, {ROW}"
            ));
            format!("SELECT * FROM {table}")
        }
        None => rows,
    };
    (setup, whole)
}

/// A nested type with every leaf `VARCHAR`, which the script reads a value's
/// expected leaves by; none for a flat one.
fn text_type(data_type: &str) -> Option<String> {
    (data_type != "JSON" && crate::nested::nested(data_type)).then(|| {
        crate::nested::types::read(data_type)
            .expect("a type it reads")
            .1
    })
}

/// The first rows of `whole` as a page holds them, each value as text: a
/// nested one's cut where a page cuts it.
fn page_sql(whole: &str, columns: &[Column]) -> String {
    let values: Vec<String> = columns
        .iter()
        .map(|column| {
            let value = quote_identifier(&column.sql);
            if crate::nested::nested(&column.data_type) {
                crate::nested::text_sql(&value)
            } else {
                format!("CAST({value} AS VARCHAR)")
            }
        })
        .collect();
    format!(
        "SELECT {} FROM ({whole}) LIMIT {SAMPLE_ROWS}",
        values.join(", ")
    )
}

/// The `COPY` of each value of `TYCHO_EXPORT_VALUES` (its SQL and its type's
/// name) alone in a row, under `v`.
#[test]
#[ignore]
fn print_line_checks() {
    let values: Vec<(String, String)> = serde_json::from_str(
        &std::fs::read_to_string(std::env::var("TYCHO_EXPORT_VALUES").unwrap()).unwrap(),
    )
    .unwrap();
    for (value, data_type) in &values {
        let columns = [Column {
            sql: "v".into(),
            label: "v".into(),
            data_type: data_type.clone(),
        }];
        let copy = copy_sql(
            &format!("SELECT {value} AS v"),
            &columns,
            Format::Jsonl,
            "{OUT}",
            Target::Memory,
            None,
        );
        let row = format!("SELECT {value} AS v");
        let texts = texts::count_sql(&row, &columns);
        let width = width::sample_sql(&row, &columns);
        let copied = width::copied_sql(&[row], &varying(&columns));
        println!(
            "{}",
            json!({ "copy": copy, "texts": texts, "width": width, "copied": copied })
        );
    }
    println!("{}", json!({ "cases": values.len() }));
}

/// The rows a workbook of each value is written of, and its column's kind.
#[test]
#[ignore = "printed for `just tycho xlsx-write-check`"]
fn print_sheet_checks() {
    let values: Vec<(String, String)> = serde_json::from_str(
        &std::fs::read_to_string(std::env::var("TYCHO_EXPORT_VALUES").unwrap()).unwrap(),
    )
    .unwrap();
    for (value, data_type) in &values {
        let columns = [Column {
            sql: "v".into(),
            label: "v".into(),
            data_type: data_type.clone(),
        }];
        let sql = xlsx::rows_sql(&format!("SELECT {value} AS v"), &columns);
        println!("{}", json!({ "sql": sql, "kinds": xlsx::kinds(&columns) }));
    }
    println!("{}", json!({ "cases": values.len() }));
}

/// The columns a sort's rows are measured by.
fn varying(columns: &[Column]) -> Vec<Column> {
    let varying = columns.iter().filter(|column| width::varies(column));
    varying.cloned().collect()
}

/// A page of text cells, none for NULL.
#[derive(Deserialize)]
struct Page {
    types: Vec<String>,
    labels: Vec<String>,
    rows: Vec<Vec<Option<String>>>,
}

impl seiza_tall_table::TallTablePage for Page {
    fn value(&self, row: usize, column: usize) -> Option<seiza_tall_table::CellValue<'_>> {
        use seiza_tall_table::CellValue;
        Some(match self.rows.get(row)?.get(column)? {
            None => CellValue::Null,
            Some(text) => CellValue::Text(std::borrow::Cow::Borrowed(text)),
        })
    }

    fn heap_bytes(&self) -> usize {
        0
    }
}

/// What `jsonl::held` measures of each page of `TYCHO_EXPORT_PAGES`: its rows
/// and bytes, or none where a value was cut.
#[test]
#[ignore]
fn print_held_estimates() {
    let pages: Vec<Page> = serde_json::from_str(
        &std::fs::read_to_string(std::env::var("TYCHO_EXPORT_PAGES").unwrap()).unwrap(),
    )
    .unwrap();
    for page in &pages {
        let columns: Vec<(usize, Column)> = page
            .types
            .iter()
            .zip(&page.labels)
            .map(|(data_type, label)| Column {
                sql: label.clone(),
                label: label.clone(),
                data_type: data_type.clone(),
            })
            .enumerate()
            .collect();
        let held = jsonl::held(&[(page, 0..page.rows.len())], &columns);
        println!(
            "{}",
            json!({ "held": held.map(|sample| (sample.rows, sample.bytes)) })
        );
    }
    println!("{}", json!({ "cases": pages.len() }));
}

#[test]
#[ignore]
fn print_export_checks() {
    let files: BTreeMap<String, File> = serde_json::from_str(
        &std::fs::read_to_string(std::env::var("TYCHO_EXPORT_FILES").unwrap()).unwrap(),
    )
    .unwrap();
    let cases = cases(&files);
    for (at, case) in cases.iter().enumerate() {
        let file = &files[case.file];
        let (setup, whole) = built(at, case, file);
        let columns = columns(&case.view);
        let read = match &case.source {
            Source::Parquet => FileRead::Parquet,
            Source::Csv(dialect) => FileRead::Csv {
                read: csv_reading(dialect, file).copied(&infos(file)),
                unzipped: None,
            },
            Source::Lines(columns) => FileRead::Jsonl {
                columns: columns.clone(),
                marked: false,
                unzipped: None,
            },
        };
        let (exported, read) = match exported(case, file) {
            Some((copy, read)) => (copy, read),
            None => (Json::Null, read),
        };
        let copies: BTreeMap<&str, String> = Format::ALL
            .into_iter()
            .map(|format| {
                (
                    format.as_str(),
                    copy_sql(&whole, &columns, format, "{OUT}", Target::Memory, None),
                )
            })
            .collect();
        // The footer goes by a Parquet source of the file's own rows.
        let footer = (matches!(case.source, Source::Parquet) && case.view.of().is_none())
            .then(|| footer_sql(file.read()));
        let kept: Vec<&str> = columns.iter().map(|c| c.sql.as_str()).collect();
        println!(
            "{}",
            json!({
                "case": case.name,
                "setup": setup,
                "copy": copies,
                "rows": rows_sql(&whole, &columns),
                "sheet": xlsx::rows_sql(&whole, &columns),
                "labels": columns.iter().map(|c| &c.label).collect::<Vec<_>>(),
                "types": columns.iter().map(|c| &c.data_type).collect::<Vec<_>>(),
                "as_sql": as_sql(&case.view, &file_columns(case, file), &read).unwrap(),
                "exported": exported,
                "total": case.total,
                "sample": csv_sample_sql(&whole, &columns),
                "header": header_bytes(&columns),
                "lines_sample": jsonl::sample_sql(&whole, &columns),
                "width": width::sample_sql(&whole, &columns),
                "copied": width::copied_sql(std::slice::from_ref(&whole), &varying(&columns)),
                "cut": copy_sql(&whole, &columns, Format::Parquet, "{OUT}", Target::Memory, Some(2048)),
                "text_types": columns.iter().map(|c| text_type(&c.data_type)).collect::<Vec<_>>(),
                "page": page_sql(&whole, &columns),
                "footer": footer,
                "texts": texts::count_sql(&whole, &columns),
                "text_columns": texts::holders(&columns).iter().map(|(c, _)| &c.label).collect::<Vec<_>>(),
                "kept": kept,
                "source_rows": file.rows,
            })
        );
    }
    println!("{}", json!({ "cases": cases.len() }));
}

/// The copied SQL of every row of `bytes`, written to `path`.
pub(crate) fn copied_over(
    path: &std::path::Path,
    bytes: &[u8],
    (kind, columns): (SourceKind, &[ColumnInfo]),
    read: &FileRead,
) -> String {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).expect("the copies' folder");
    }
    std::fs::write(path, bytes).expect("a copy");
    let source = SourceView {
        kind,
        name: path.to_str().expect("a path of text").to_owned(),
        rows: 0,
        read: None,
        sheet: None,
    };
    let view = Controller::of_file(source, columns);
    as_sql(&view, columns, read).expect("the copied SQL")
}

/// The copied SQL over a file of `bytes` compressed, read as `read` says of
/// what its load knew: the file named `.gz`, one that isn't, one padded with
/// zeros (`refused`: DuckDB refuses it, as the line above its SQL says), and
/// one never compressed that kept its `.gz`. Each is written in `folder`,
/// as `name`; the scripts of a CSV's and a JSON Lines file's reading run
/// each and hold it to the page's own cells.
pub(crate) fn compressed_copies(
    folder: &std::path::Path,
    name: &str,
    bytes: &[u8],
    (kind, columns): (SourceKind, &[ColumnInfo]),
    read: impl Fn(Option<Unzipped>) -> FileRead,
) -> Vec<Json> {
    std::fs::create_dir_all(folder).expect("the copies' folder");
    let zipped = crate::gzip::testing::member(bytes);
    let padded = [&zipped[..], &[0; 512]].concat();
    let known = |zeros| {
        Some(Unzipped {
            bytes: bytes.len() as f64,
            zeros,
        })
    };
    [
        (format!("{name}.gz"), &zipped[..], known(false)),
        (format!("{name}.export"), &zipped, known(false)),
        (format!("{name}-padded.gz"), &padded, known(true)),
        (format!("{name}-plain.gz"), bytes, None),
    ]
    .into_iter()
    .map(|(name, bytes, unzipped)| {
        let sql = copied_over(&folder.join(name), bytes, (kind, columns), &read(unzipped));
        let refused = unzipped.is_some_and(|unzipped| unzipped.zeros);
        assert_eq!(refused, sql.starts_with(ZEROS_NOTE), "{sql}");
        json!({ "sql": sql, "refused": refused })
    })
    .collect()
}
