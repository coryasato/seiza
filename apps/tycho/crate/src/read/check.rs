//! What `data/read-check.ts` runs on native DuckDB (`just tycho
//! read-check`): the test files in `data/fixtures-src/read/` read as the
//! crate reads a CSV, each statement the crate's and each answer read by
//! the crate, against values the script holds by hand.
//!
//! A reading is written from the answers before it (the sniff, then the
//! dates' candidates, the numbers' types, each chunk's `CREATE` and what
//! its failure widens), so `print_read_checks` is run until it asks for
//! nothing: each run prints, a JSON line a case, the next statement the
//! case needs (`{"case", "ask", "sql"}`), or what it read once it has
//! every answer (`{"case", "done", …}`), then `{"cases": n}`. The answers
//! so far are `TYCHO_READ_ANSWERS`, a JSON file: for each `case/ask`, its
//! `columns` and `rows` (each value as JSON gives it), or its `error`.
//! `TYCHO_READ_DIR` is the test files' folder. A case of one file also
//! prints the copied SQL over it compressed (`compressed`:
//! `export::check::compressed_copies`, written in `TYCHO_READ_WORK`), which
//! the script holds to the case's page.
//!
//! It also prints, for each of the numbers' settings and each family of
//! number, then for each other type, a chunk's `CREATE` as `read_csv` reads the column itself and as
//! the guard reads it (`{"marks", "plain", "guarded"}`, the file's name
//! `@FILE@`): the script runs both on a file a value and fails where they
//! differ but where the guard means to, since it writes `read_csv`'s rules.

use std::collections::BTreeMap;
use std::sync::Arc;

use arrow::array::{ArrayRef, BooleanArray, Int64Array, StringArray};
use seiza_duckdb::arrow::QueryResult;
use seiza_duckdb::sql::ColumnInfo;
use serde_json::{Value as Json, json};

use super::testing::result;
use super::{
    Corrections, DateOrder, Delimiter, FirstRow, Numbers, Reading, best, date_candidates, widen,
};
use crate::chunked::Chunks;
use crate::csv::{self, Dialect};
use crate::export::FileRead;
use crate::export::check::compressed_copies;
use crate::view::SourceKind;

pub(crate) struct Case {
    pub name: &'static str,
    pub file: &'static str,
    /// A file with no header, read as the chunk after it.
    pub later: Option<&'static str>,
    pub corrections: Corrections,
}

pub(crate) fn cases() -> Vec<Case> {
    let case = |name, file, later, corrections| Case {
        name,
        file,
        later,
        corrections,
    };
    let none = Corrections::default;
    let text = |name: &str| {
        let mut corrections = none();
        corrections.read_as_text(name);
        corrections
    };
    let numbers = |name: &str| {
        let mut corrections = none();
        corrections.read_as_numbers(name);
        corrections
    };
    let dates = |order| Corrections {
        dates: Some(order),
        ..none()
    };
    let marks = |numbers| Corrections {
        numbers: Some(numbers),
        ..none()
    };
    vec![
        case("zeros", "zeros.csv", Some("zeros-later.csv"), none()),
        case(
            "zeros, postal_code as numbers",
            "zeros.csv",
            Some("zeros-later.csv"),
            numbers("postal_code"),
        ),
        case(
            "zeros, order_id as text",
            "zeros.csv",
            None,
            text("order_id"),
        ),
        case(
            "zeros' edges",
            "zeros-edges.csv",
            Some("zeros-edges-later.csv"),
            none(),
        ),
        case(
            "zeros' edges, lead_dec as numbers",
            "zeros-edges.csv",
            None,
            numbers("lead_dec"),
        ),
        case("dates day first", "dates-day-first.csv", None, none()),
        case("dates month first", "dates-month-first.csv", None, none()),
        case(
            "dates month first, said",
            "dates-month-first.csv",
            None,
            dates(DateOrder::Month),
        ),
        case(
            "dates day first, read month first",
            "dates-day-first.csv",
            None,
            dates(DateOrder::Month),
        ),
        case(
            "dates both",
            "dates-both.csv",
            Some("dates-both-later.csv"),
            none(),
        ),
        case(
            "dates both, read month first",
            "dates-both.csv",
            Some("dates-both-later.csv"),
            dates(DateOrder::Month),
        ),
        case("decimal comma, as found", "decimal-comma.csv", None, none()),
        case(
            "decimal comma",
            "decimal-comma.csv",
            None,
            marks(Numbers::DecimalComma),
        ),
        case(
            "decimal comma with thousands",
            "decimal-comma-thousands.csv",
            None,
            marks(Numbers::DecimalComma),
        ),
        case(
            "thousands",
            "thousands.csv",
            None,
            marks(Numbers::DecimalPoint),
        ),
        case("tab", "tab.tsv", None, none()),
        case("pipe", "pipe.csv", None, none()),
        case("semicolon missed", "semicolon-missed.csv", None, none()),
        case(
            "semicolon",
            "semicolon-missed.csv",
            None,
            Corrections {
                delimiter: Some(Delimiter::Semicolon),
                ..none()
            },
        ),
        case(
            "first row data, as found",
            "first-row-data.csv",
            None,
            none(),
        ),
        case(
            "first row as data",
            "first-row-data.csv",
            None,
            Corrections {
                first_row: Some(FirstRow::Data),
                ..none()
            },
        ),
        // A header whose quote never closes: DuckDB reads no rows and says
        // nothing, so the open is refused.
        case("a quote that never closes", "quote-opens.csv", None, none()),
        // Cells holding the guard's words and DuckDB's, and a later chunk's
        // date that doesn't read on a line holding both: the date's column
        // widens, never the one the words name.
        case(
            "the guard's words in a cell",
            "guard-words.csv",
            Some("guard-words-later.csv"),
            none(),
        ),
        // An ISO column's odd dates, and a later chunk's date with a time
        // after it, which a cast alone would drop.
        case(
            "odd dates",
            "odd-dates.csv",
            Some("odd-dates-later.csv"),
            none(),
        ),
        case("odd dates, one chunk", "odd-dates.csv", None, none()),
        // A quote after one space opens a field, and after two is its text.
        case("quotes after a space", "quoted-spaced.csv", None, none()),
        // The words `strptime` reads as 1900 under any format.
        case(
            "words in dates day first",
            "dates-words.csv",
            Some("dates-words-later.csv"),
            none(),
        ),
        // `""` in a column of each type, beside fields with nothing.
        case(
            "quoted empty fields",
            "quoted-empty.csv",
            Some("quoted-empty-later.csv"),
            none(),
        ),
        case(
            "quoted empty fields, one chunk",
            "quoted-empty.csv",
            None,
            none(),
        ),
        case(
            "quoted empty fields, units as text",
            "quoted-empty.csv",
            None,
            text("units"),
        ),
        // Whole numbers past 64 bits, in the first chunk and a later one.
        case(
            "long numbers",
            "long-numbers.csv",
            Some("long-numbers-later.csv"),
            none(),
        ),
        case(
            "long numbers, order_no as numbers",
            "long-numbers.csv",
            None,
            numbers("order_no"),
        ),
        case(
            "a header as data",
            "header.csv",
            None,
            Corrections {
                first_row: Some(FirstRow::Data),
                ..none()
            },
        ),
    ]
}

/// An answer as the script wrote it, as the engine's reader gives one:
/// booleans, the counts DuckDB writes as integers, and text.
fn answer(columns: &[Json], rows: &[Json]) -> QueryResult {
    let arrays: Vec<(String, ArrayRef)> = columns
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let name = name.as_str().unwrap_or_default().to_owned();
            let cells: Vec<&Json> = rows.iter().map(|row| &row[index]).collect();
            let array: ArrayRef = if name == "SkipRows" || name == "Count" {
                Arc::new(Int64Array::from(
                    cells
                        .iter()
                        .map(|cell| match cell {
                            Json::Number(number) => number.as_i64(),
                            Json::String(text) => text.parse().ok(),
                            _ => None,
                        })
                        .collect::<Vec<_>>(),
                ))
            } else if cells.iter().any(|cell| cell.is_boolean()) {
                Arc::new(BooleanArray::from(
                    cells.iter().map(|cell| cell.as_bool()).collect::<Vec<_>>(),
                ))
            } else {
                Arc::new(StringArray::from(
                    cells
                        .iter()
                        .map(|cell| match cell {
                            Json::Null => None,
                            Json::String(text) => Some(text.clone()),
                            other => Some(other.to_string()),
                        })
                        .collect::<Vec<_>>(),
                ))
            };
            (name, array)
        })
        .collect();
    // A statement that answers nothing (a schema's).
    if arrays.is_empty() {
        return result(vec![(
            "none",
            Arc::new(StringArray::from(vec![None::<&str>])) as ArrayRef,
        )]);
    }
    result(
        arrays
            .iter()
            .map(|(name, array)| (name.as_str(), array.clone()))
            .collect(),
    )
}

/// The next statement a case needs.
struct Ask {
    key: String,
    sql: String,
}

/// A case's answers so far.
struct Answers<'a> {
    case: &'static str,
    all: &'a BTreeMap<String, Json>,
}

impl Answers<'_> {
    /// `key`'s answer: its result, or DuckDB's error; else the ask.
    fn get(&self, key: &str, sql: String) -> Result<Result<QueryResult, String>, Ask> {
        match self.all.get(&format!("{}/{key}", self.case)) {
            None => Err(Ask {
                key: key.to_owned(),
                sql,
            }),
            Some(given) => Ok(match given.get("error") {
                Some(error) => Err(error.as_str().unwrap_or_default().to_owned()),
                None => Ok(answer(
                    given["columns"].as_array().expect("an answer's columns"),
                    given["rows"].as_array().expect("an answer's rows"),
                )),
            }),
        }
    }

    /// `key`'s result, a failure of it the case's.
    fn must(&self, key: &str, sql: String) -> Result<QueryResult, Ask> {
        Ok(self
            .get(key, sql)?
            .unwrap_or_else(|error| panic!("{}/{key} failed: {error}", self.case)))
    }
}

/// Whether the load's scan of `file`'s records met a quoted empty field.
fn scanned_empty(file: &str, dialect: &Dialect) -> bool {
    let mut records = dialect.records();
    records.scan(&std::fs::read(file).expect("the test file"));
    records.met_quoted_empty()
}

fn order_word(order: DateOrder) -> String {
    format!("{} first", order.word())
}

/// One case as the ingest reads a file (`csv.rs`, `Ingest`): the sniff
/// with the corrections, the dates' candidates, the numbers' types, the
/// opening's read, then each chunk's guarded `CREATE`, going again while a
/// failure widens a column, and the page of every row. A first chunk of
/// lines that became no rows ends it refused (`csv::first_chunk_rows`).
fn run(open: u64, case: &Case, dir: &str, answers: &Answers) -> Result<Json, Ask> {
    let file = format!("{dir}/{}", case.file);
    let corrections = &case.corrections;
    answers.must("schema", crate::chunked::schema_sql(open))?;
    let sniff = answers.must("sniff", corrections.sniff_sql(&file, None))?;
    let (mut dialect, mut sniffed) = Dialect::from_sniff(&sniff).expect("the sniff's answer");
    if let Some(order) = corrections.dates {
        let mut found = Vec::new();
        for (index, formats) in date_candidates(&dialect, order).iter().enumerate() {
            let sniff = answers.must(
                &format!("dates {index}"),
                corrections.sniff_sql(&file, Some(formats)),
            )?;
            found.push(Dialect::from_sniff(&sniff).expect("a candidate's answer"));
        }
        let columns: Vec<Vec<ColumnInfo>> =
            found.iter().map(|(_, columns)| columns.clone()).collect();
        (dialect, sniffed) = found.swap_remove(best(&columns));
    }
    let mut reading = Reading::new(corrections.clone(), dialect, sniffed);
    reading.quoted_empty.set(
        std::iter::once(case.file)
            .chain(case.later)
            .any(|file| scanned_empty(&format!("{dir}/{file}"), &reading.dialect)),
    );
    let opening = match reading.opening_sql(&file) {
        Some(sql) => reading
            .opening(&answers.must("opening", sql)?)
            .expect("the opening's answer"),
        None => Default::default(),
    };
    if let Some(sql) = reading.numbers_sql(&file) {
        let types = answers.must("numbers", sql)?;
        reading.take_numbers(&types).expect("the numbers' types");
    }
    let mut columns = reading.columns();
    let names = crate::chunked::OwnNames::of(&columns);
    let mut chunks = Chunks::new(names.clone());
    let mut widened = Vec::new();
    let files =
        std::iter::once(file.clone()).chain(case.later.map(|later| format!("{dir}/{later}")));
    for (index, file) in files.enumerate() {
        let table = crate::chunked::table(open, index as u64);
        let mut attempt = 0;
        let rows = loop {
            let sql = reading.create_sql(&table, &file, &columns, index == 0, names.number());
            match answers.get(&format!("chunk {index}, try {attempt}"), sql)? {
                Ok(created) => {
                    break crate::chunked::created_rows(&created).expect("a chunk's rows");
                }
                // The guard's words or DuckDB's in a cell widen nothing but
                // the column DuckDB's own error names.
                Err(error) => {
                    let found = widen(&mut columns, &error)
                        .unwrap_or_else(|| panic!("{}: chunk {index} failed: {error}", case.name));
                    let name = columns[found.column].name.clone();
                    chunks.widen(&name);
                    widened.push(json!({
                        "column": name,
                        "chunk": index,
                        "why": found.why.word(),
                    }));
                    attempt += 1;
                }
            }
        };
        if index == 0 && rows == 0 {
            let bytes = std::fs::read(&file).expect("the test file");
            if let Err(why) = csv::first_chunk_rows(&bytes, &reading.dialect) {
                return Ok(json!({ "refused": why }));
            }
        }
        chunks.push(table, rows);
    }
    chunks.finish();
    answers.must("page", chunks.page_sql(0..chunks.rows()))?;
    // The copied SQL over the same file compressed, or named as if it were:
    // where the page's rows are one file's.
    let compressed = match (case.later, std::env::var("TYCHO_READ_WORK")) {
        (None, Ok(work)) => compressed_copies(
            std::path::Path::new(&work),
            &format!("case-{open}"),
            &std::fs::read(&file).expect("the test file"),
            (SourceKind::Csv, &columns),
            |unzipped| FileRead::Csv {
                read: reading.copied(&columns),
                unzipped,
            },
        ),
        _ => Vec::new(),
    };
    // And over the chunks as the one file they'd be, its columns as the load
    // ended with them.
    let joined = match (case.later, std::env::var("TYCHO_READ_WORK")) {
        (Some(later), Ok(work)) => {
            let mut bytes = std::fs::read(&file).expect("the test file");
            bytes.extend(std::fs::read(format!("{dir}/{later}")).expect("the test file"));
            Some(crate::export::check::copied_over(
                &std::path::Path::new(&work).join(format!("case-{open}-joined.csv")),
                &bytes,
                (SourceKind::Csv, &columns),
                &FileRead::Csv {
                    read: reading.copied(&columns),
                    unzipped: None,
                },
            ))
        }
        _ => None,
    };
    Ok(json!({
        "joined": joined,
        "delimiter": reading.dialect.delimiter,
        "header": reading.dialect.header,
        "dates": reading.dialect.date_format,
        "timestamps": reading.dialect.timestamp_format,
        "columns": columns
            .iter()
            .map(|column| json!([column.name, column.data_type]))
            .collect::<Vec<_>>(),
        "rows": chunks.rows(),
        "widened": widened,
        "compressed": compressed,
        "zeros": opening
            .zeros
            .iter()
            .map(|zeros| json!([zeros.column, zeros.example]))
            .collect::<Vec<_>>(),
        "long": opening
            .long
            .iter()
            .map(|long| json!([long.column, long.example]))
            .collect::<Vec<_>>(),
        "bothWays": opening
            .dates
            .iter()
            .map(|dates| json!([dates.column, dates.example, order_word(dates.read)]))
            .collect::<Vec<_>>(),
        // The facts' "Dates" row: the first date column's first value as
        // the file writes it, and the order it was read in.
        "firstDate": match &opening.first_date {
            Some(date) => format!(
                "{} {}",
                date.example.as_deref().unwrap_or("no value"),
                date.order.map_or("no order".to_owned(), order_word)
            ),
            None => "none".to_owned(),
        },
    }))
}

/// A chunk of one column, `v`, read as `data_type` under each of the
/// numbers' settings, then as each other type: `read_csv`'s own read, and
/// the guard's.
fn marks() -> Vec<Json> {
    let mut lines = Vec::new();
    for (setting, numbers) in [
        ("as found", None),
        ("decimal point", Some(Numbers::DecimalPoint)),
        ("decimal comma", Some(Numbers::DecimalComma)),
    ] {
        for data_type in ["BIGINT", "DOUBLE"] {
            let reading = Reading::new(
                Corrections {
                    numbers,
                    ..Corrections::default()
                },
                Dialect {
                    delimiter: ";".into(),
                    header: false,
                    ..Dialect::default()
                },
                vec![ColumnInfo::new("v", data_type)],
            );
            let columns = reading.columns();
            lines.push(json!({
                "marks": format!("{setting}, {data_type}"),
                "plain": csv::create_sql(
                    "marks_plain",
                    "@FILE@",
                    &reading.read_options(&columns, false),
                    None,
                ),
                "guarded": reading.create_sql("marks_guarded", "@FILE@", &columns, false, None),
            }));
        }
    }
    // The other types, a date and a timestamp in the sniffer's formats.
    for (name, data_type, date, timestamp) in [
        ("DATE, year first", "DATE", Some("%Y-%m-%d"), None),
        ("DATE, day first", "DATE", Some("%d/%m/%Y"), None),
        ("TIMESTAMP", "TIMESTAMP", None, None),
        (
            "TIMESTAMP, day first",
            "TIMESTAMP",
            None,
            Some("%d/%m/%Y %H:%M:%S"),
        ),
        (
            "TIMESTAMP WITH TIME ZONE",
            "TIMESTAMP WITH TIME ZONE",
            None,
            None,
        ),
        ("TIME", "TIME", None, None),
        ("BOOLEAN", "BOOLEAN", None, None),
    ] {
        let reading = Reading::new(
            Corrections::default(),
            Dialect {
                delimiter: ";".into(),
                header: false,
                date_format: date.map(str::to_owned),
                timestamp_format: timestamp.map(str::to_owned),
                ..Dialect::default()
            },
            vec![ColumnInfo::new("v", data_type)],
        );
        let columns = reading.columns();
        lines.push(json!({
            "marks": name,
            "plain": csv::create_sql(
                "marks_plain",
                "@FILE@",
                &reading.read_options(&columns, false),
                None,
            ),
            "guarded": reading.create_sql("marks_guarded", "@FILE@", &columns, false, None),
        }));
    }
    lines
}

#[test]
#[ignore]
fn print_read_checks() {
    let dir = std::env::var("TYCHO_READ_DIR").expect("TYCHO_READ_DIR, the test files' folder");
    let all: BTreeMap<String, Json> = match std::env::var("TYCHO_READ_ANSWERS") {
        Ok(path) => serde_json::from_str(&std::fs::read_to_string(path).expect("the answers"))
            .expect("the answers as JSON"),
        Err(_) => BTreeMap::new(),
    };
    println!("{}", json!({ "setup": [crate::chunked::ATTACH_SQL] }));
    for line in marks() {
        println!("{line}");
    }
    let cases = cases();
    for (index, case) in cases.iter().enumerate() {
        let answers = Answers {
            case: case.name,
            all: &all,
        };
        let line = match run(index as u64 + 1, case, &dir, &answers) {
            Ok(read) => json!({ "case": case.name, "done": read }),
            Err(ask) => json!({ "case": case.name, "ask": ask.key, "sql": ask.sql }),
        };
        println!("{line}");
    }
    println!("{}", json!({ "cases": cases.len() }));
}
