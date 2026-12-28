//! What `data/jsonl-check.ts` runs on native DuckDB (`just tycho
//! jsonl-check`): the test files in `data/fixtures-src/jsonl/` read as the
//! crate reads a JSON Lines file (`jsonl::start`, then each chunk's
//! [`Reader`]: its keys, its guarded `CREATE`, a misfit widened, a late key,
//! the checkpoint), each statement the crate's and each answer read by the
//! crate, against values the script holds by hand.
//!
//! A case is a file read as its first chunk, then each later file as the
//! chunk after it (a test file is far under a chunk's size). Every
//! statement is written from the answers before it, so
//! `print_jsonl_checks` is run until it asks for nothing: each run replays
//! every case from its start on a host that answers each statement in
//! order from `TYCHO_JSONL_ANSWERS` (a JSON file: for each `case/n`, the
//! statement and its `columns`, `types`, and `rows`, or its `error`), and
//! prints, a JSON line a case, the next statement it needs (`{"case",
//! "ask", "sql"}`) or what it read once it has every answer (`{"case",
//! "done", …}`), then `{"cases": n}`. A registered chunk's bytes are
//! written under `TYCHO_JSONL_WORK` at the name the crate gave it, where
//! the script's DuckDB, run from that folder, reads it. `TYCHO_JSONL_DIR`
//! is the test files' folder.
//!
//! The cases in [`AGAIN`] are also read again as after DuckDB's stop
//! (`jsonl::start_again`, with the reading the load ended with), their
//! files as one chunk, so the read again cuts its chunks elsewhere: each
//! printed as `<case>, read again`, which the script holds to the case's
//! own values, with the copied SQL over the same file (`copied`), and over
//! it compressed (`compressed`: `export::check::compressed_copies`), which it
//! holds to the page's every cell.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use arrow::array::{ArrayRef, BooleanArray, Int64Array, StringArray};
use seiza_duckdb::EngineError;
use seiza_duckdb::arrow::QueryResult;
use serde_json::{Value as Json, json};

use super::{Reading, chunk_file, start, start_again};
use crate::chunked::{
    ATTACH_SQL, Chunk, ChunkEnd, Chunks, Host, Made, Making, OwnNames, Reader as _, table,
};
use crate::export::FileRead;
use crate::export::check::compressed_copies;
use crate::read::testing::result;
use crate::view::SourceKind;

struct Case {
    name: &'static str,
    /// The first chunk's file, then each later chunk's.
    files: &'static [&'static str],
}

const CASES: &[Case] = &[
    Case {
        name: "types",
        files: &["sniff.jsonl"],
    },
    Case {
        name: "types, a time back to text",
        files: &["sniff.jsonl", "times-later.jsonl"],
    },
    Case {
        name: "keys",
        files: &["keys.jsonl", "keys-later.jsonl"],
    },
    Case {
        name: "type changes, text",
        files: &["type-changes.jsonl", "type-changes-later.jsonl"],
    },
    Case {
        name: "type changes, a decimal",
        files: &["type-changes.jsonl", "type-changes-later-float.jsonl"],
    },
    Case {
        name: "type changes, an object",
        files: &["type-changes.jsonl", "type-changes-later-object.jsonl"],
    },
    Case {
        name: "nested deep, a key inside it later",
        files: &["nested-deep.jsonl", "keys-nested-later.jsonl"],
    },
    Case {
        name: "nested lists",
        files: &["nested-lists.jsonl"],
    },
    Case {
        name: "nested text",
        files: &["nested-text.jsonl"],
    },
    Case {
        name: "nested empty",
        files: &["nested-empty.jsonl"],
    },
    Case {
        name: "nulls, then text",
        files: &["nulls.jsonl", "nulls-later.jsonl"],
    },
    Case {
        name: "blank lines",
        files: &["lines-blank.jsonl"],
    },
    Case {
        name: "not JSON",
        files: &["lines-not-json.jsonl"],
    },
    Case {
        name: "not objects",
        files: &["lines-not-objects.jsonl"],
    },
    Case {
        name: "one object, pretty",
        files: &["one-object-pretty.json"],
    },
    Case {
        name: "keys by case",
        files: &["names-case.jsonl"],
    },
    Case {
        name: "an empty key",
        files: &["names-empty.jsonl"],
    },
    Case {
        name: "words",
        files: &["words.jsonl"],
    },
    Case {
        name: "words, later",
        files: &["words.jsonl", "words-later.jsonl"],
    },
    // GCAT as Tycho's own JSONL export writes it ([`writes`]), its first
    // chunk the load's, the rest one chunk more.
    Case {
        name: "GCAT, exported",
        files: &["exported/gcat.jsonl"],
    },
    // Sorted by its apogee, largest first, the first chunk cut where the
    // infinities end.
    Case {
        name: "GCAT, exported sorted",
        files: &[
            "exported/gcat-sorted.jsonl",
            "exported/gcat-sorted-rest.jsonl",
        ],
    },
];

/// The cases read again after their load, as after DuckDB's stop: a time
/// back to text (the rows before it as their UTC text), whole numbers to
/// text and to decimals, late keys, and a key null through the first chunk.
const AGAIN: &[&str] = &[
    "types, a time back to text",
    "keys",
    "type changes, text",
    "type changes, a decimal",
    "nulls, then text",
    "words, later",
];

/// The setup the script runs first: the chunk tables' database, as the
/// lockdown attaches it, and UTC, as an engine with no ICU reads a time.
fn setup() -> Vec<String> {
    vec![ATTACH_SQL.to_owned(), "SET TimeZone = 'UTC'".to_owned()]
}

/// The `COPY`s that write GCAT as a JSONL export does (`crate::export`), as
/// the case each is for and its SQL: `TYCHO_JSONL_GCAT` holds its path and
/// its columns, each a name and a type.
fn writes() -> Vec<Json> {
    use crate::export::{Column, Format, Target, copy_sql};
    use seiza_duckdb::sql::string_literal;

    let given = std::env::var("TYCHO_JSONL_GCAT").expect("TYCHO_JSONL_GCAT, GCAT's columns");
    let (path, columns): (String, Vec<(String, String)>) =
        serde_json::from_str(&given).expect("GCAT's path and columns as JSON");
    let columns: Vec<Column> = columns
        .into_iter()
        .map(|(name, data_type)| Column {
            sql: name.clone(),
            label: name,
            data_type,
        })
        .collect();
    let rows = format!("SELECT * FROM read_parquet({})", string_literal(&path));
    let sorted = format!("{rows} ORDER BY apogee_km DESC NULLS LAST");
    [("gcat.jsonl", rows), ("gcat-sorted-whole.jsonl", sorted)]
        .into_iter()
        .map(|(file, rows)| {
            let sql = copy_sql(&rows, &columns, Format::Jsonl, file, Target::Memory, None);
            json!({ "file": file, "sql": sql })
        })
        .collect()
}

/// A case's file: an export's under the work folder, where the script wrote
/// it, any other a test file.
fn case_bytes(dir: &str, work: &str, file: &str) -> Vec<u8> {
    let folder = if file.starts_with("exported/") {
        work
    } else {
        dir
    };
    std::fs::read(format!("{folder}/{file}")).expect("a case's file")
}

/// An answer as the script wrote it, typed by DuckDB's own types: its
/// integers, its booleans, and the rest as text.
fn answer(given: &Json) -> QueryResult {
    let columns = given["columns"].as_array().expect("an answer's columns");
    let types = given["types"].as_array().expect("an answer's types");
    let rows = given["rows"].as_array().expect("an answer's rows");
    let arrays: Vec<(String, ArrayRef)> = columns
        .iter()
        .zip(types)
        .enumerate()
        .map(|(index, (name, data_type))| {
            let cells: Vec<&Json> = rows.iter().map(|row| &row[index]).collect();
            let data_type = data_type.as_str().unwrap_or_default();
            let array: ArrayRef = if data_type.ends_with("INT") || data_type.ends_with("INTEGER") {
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
            } else if data_type == "BOOLEAN" {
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
            (name.as_str().unwrap_or_default().to_owned(), array)
        })
        .collect();
    // A statement that answers nothing (a schema's, a checkpoint's).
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

/// A case's host: its first file's bytes, every statement answered in
/// order from the answers so far, the first unanswered one asked.
struct Replay<'a> {
    case: String,
    bytes: Vec<u8>,
    work: PathBuf,
    answers: &'a BTreeMap<String, Json>,
    sent: Cell<usize>,
    asked: RefCell<Option<(usize, String)>>,
}

impl Replay<'_> {
    /// `bytes` where the script's DuckDB reads `name`.
    fn place(&self, name: &str, bytes: &[u8]) {
        let path = self.work.join(name);
        std::fs::create_dir_all(path.parent().expect("a chunk's folder")).expect("its folder");
        std::fs::write(path, bytes).expect("a chunk's bytes");
    }
}

impl Host for &Replay<'_> {
    fn size(&self) -> f64 {
        self.bytes.len() as f64
    }

    fn now(&self) -> f64 {
        0.0
    }

    fn stopped(&self) -> bool {
        false
    }

    async fn read(&self, start: f64, end: f64) -> Result<Vec<u8>, EngineError> {
        Ok(self.bytes[start as usize..end as usize].to_vec())
    }

    async fn register(&self, name: &str, start: f64, end: f64) -> Result<(), EngineError> {
        self.place(name, &self.bytes[start as usize..end as usize]);
        Ok(())
    }

    async fn query(&self, sql: &str) -> Result<QueryResult, EngineError> {
        let n = self.sent.get();
        self.sent.set(n + 1);
        let Some(given) = self.answers.get(&format!("{}/{n}", self.case)) else {
            *self.asked.borrow_mut() = Some((n, sql.to_owned()));
            return std::future::pending().await;
        };
        assert_eq!(
            given["sql"].as_str(),
            Some(sql),
            "{}: statement {n} isn't the one answered: its answers are stale",
            self.case
        );
        match given.get("error") {
            Some(error) => Err(EngineError::Engine(
                error.as_str().unwrap_or_default().to_owned(),
            )),
            None => Ok(answer(given)),
        }
    }
}

/// An error's words.
fn words(error: EngineError) -> String {
    match error {
        EngineError::Engine(message) => message,
        other => panic!("not DuckDB's refusal: {other:?}"),
    }
}

/// One case as the load reads it: the start (the sniff, the keys, the
/// schema), each chunk as its reader makes it and checkpoints it, then the
/// load's end, its late columns shown. A refusal of the open ends it; a
/// chunk's stops the read there, the rows before it kept.
async fn run(host: &Replay<'_>, open: u64, case: &Case, dir: &str) -> (Json, Option<Reading>) {
    let (mut reader, first) = match start(&host, open, case.files[0]).await {
        Ok(started) => started,
        Err(error) => return (json!({ "refused": words(error) }), None),
    };
    let own = OwnNames::of(&reader.columns());
    let mut chunks = Chunks::new(own.clone());
    let mut stopped = None;
    // Each chunk's bytes past the first: what the first left of its file
    // (one longer than a chunk), then each later file.
    let ChunkEnd::At { at, .. } = first.end else {
        panic!("a first chunk with no end is refused");
    };
    let left = &host.bytes[at as usize..];
    let mut later: Vec<Vec<u8>> = Vec::new();
    if !left.is_empty() {
        later.push(left.to_vec());
    }
    let work = host.work.to_string_lossy();
    later.extend(
        case.files[1..]
            .iter()
            .map(|file| case_bytes(dir, &work, file)),
    );
    for index in 0..=later.len() as u64 {
        let name = if index == 0 {
            first.file.clone()
        } else {
            let name = chunk_file(open, index);
            host.place(&name, &later[index as usize - 1]);
            name
        };
        let table = table(open, index);
        let making = Making {
            table: &table,
            file: &name,
            index,
            rows_before: chunks.rows(),
            own: &own,
        };
        match reader.create(&host, making).await {
            Ok(created) => {
                let made = Made {
                    index,
                    start: 0.0,
                    end: 0.0,
                    rows: created.rows,
                };
                reader.after(&host, made).await.expect("a checkpoint");
                chunks.take(&Chunk {
                    table,
                    rows: created.rows,
                    bytes_read: 0.0,
                    last: index == later.len() as u64,
                    ms: created.ms,
                    widened: created.widened,
                    late: created.late,
                    memory: 0,
                });
            }
            Err(error) => {
                stopped = Some(words(error));
                break;
            }
        }
    }
    chunks.finish();
    let done = read(&reader, &chunks, stopped.clone());
    (done, stopped.is_none().then(|| reader.reading().clone()))
}

/// A load's end as the script reads it: its columns, its late and widened
/// columns, its rows, and its page.
fn read(reader: &super::Reader, chunks: &Chunks, stopped: Option<String>) -> Json {
    let columns = reader.columns();
    let page = chunks.page_sql(0..chunks.rows());
    let page = match crate::nested::replace(&columns) {
        Some(texts) => format!("SELECT * {texts} FROM ({page})"),
        None => page,
    };
    let reading = reader.reading();
    json!({
        "columns": columns.iter().map(|column| [&column.name, &column.data_type]).collect::<Vec<_>>(),
        "late": reading.late.iter().map(|late| json!([late.column, late.row])).collect::<Vec<_>>(),
        "widened": reading
            .widened
            .iter()
            .map(|widened| json!([widened.column, widened.data_type, widened.rows]))
            .collect::<Vec<_>>(),
        "words": reading
            .columns
            .iter()
            .filter(|column| column.spells())
            .map(|column| &column.name)
            .collect::<Vec<_>>(),
        "rows": chunks.rows(),
        "stopped": stopped,
        "page": page,
    })
}

/// A case's file read again whole, as one chunk, with the reading its
/// load ended with fixed from the first row (`start_again`).
async fn run_again(host: &Replay<'_>, open: u64, case: &Case, reading: Reading) -> Json {
    let (mut reader, first) = match start_again(&host, open, case.files[0], reading).await {
        Ok(started) => started,
        Err(unread) => return json!({ "refused": format!("{unread:?}") }),
    };
    let own = OwnNames::of(&reader.columns());
    let mut chunks = Chunks::new(own.clone());
    let table = table(open, 0);
    let making = Making {
        table: &table,
        file: &first.file,
        index: 0,
        rows_before: 0,
        own: &own,
    };
    let created = match reader.create(&host, making).await {
        Ok(created) => created,
        Err(error) => return json!({ "refused": words(error) }),
    };
    let made = Made {
        index: 0,
        start: 0.0,
        end: 0.0,
        rows: created.rows,
    };
    reader.after(&host, made).await.expect("a checkpoint");
    chunks.take(&Chunk {
        table,
        rows: created.rows,
        bytes_read: 0.0,
        last: true,
        ms: created.ms,
        widened: created.widened,
        late: created.late,
        memory: 0,
    });
    chunks.finish();
    let mut done = read(&reader, &chunks, None);
    // The copied SQL over the same file, whole: what "Copy as SQL" names.
    done["copied"] = json!(super::copied_sql(
        &first.file,
        &reader.reading().columns,
        ""
    ));
    // And as it names the same file compressed, or named as if it were.
    done["compressed"] = json!(compressed_copies(
        &host.work.join("compressed"),
        &format!("case-{open}"),
        &host.bytes,
        (SourceKind::Jsonl, &reader.columns()),
        |unzipped| FileRead::Jsonl {
            columns: reader.reading().columns.clone(),
            marked: reader.marked(),
            unzipped,
        },
    ));
    done
}

#[test]
#[ignore]
fn print_jsonl_checks() {
    let dir = std::env::var("TYCHO_JSONL_DIR").expect("TYCHO_JSONL_DIR, the test files' folder");
    let work = std::env::var("TYCHO_JSONL_WORK").expect("TYCHO_JSONL_WORK, the chunks' folder");
    let all: BTreeMap<String, Json> = match std::env::var("TYCHO_JSONL_ANSWERS") {
        Ok(path) => serde_json::from_str(&std::fs::read_to_string(path).expect("the answers"))
            .expect("the answers as JSON"),
        Err(_) => BTreeMap::new(),
    };
    println!("{}", json!({ "setup": setup(), "writes": writes() }));
    // The first run writes the exports' `COPY`s, which the script runs
    // before the cases over their files.
    let exported = PathBuf::from(&work).join("exported/gcat.jsonl").exists();
    if !exported {
        println!("{}", json!({ "cases": 0 }));
        return;
    }
    let mut again = 0;
    for (index, case) in CASES.iter().enumerate() {
        let host = Replay {
            case: case.name.to_owned(),
            bytes: case_bytes(&dir, &work, case.files[0]),
            work: PathBuf::from(&work),
            answers: &all,
            sent: Cell::new(0),
            asked: RefCell::new(None),
        };
        let running = run(&host, index as u64 + 1, case, &dir);
        let (line, reading) = match pin!(running).poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready((done, reading)) => (json!({ "case": case.name, "done": done }), reading),
            Poll::Pending => {
                let (n, sql) = host.asked.borrow_mut().take().expect("a statement asked");
                (json!({ "case": case.name, "ask": n, "sql": sql }), None)
            }
        };
        println!("{line}");
        // Read again once its load is in, its files as one chunk.
        let (true, Some(reading)) = (AGAIN.contains(&case.name), reading) else {
            continue;
        };
        let name = format!("{}, read again", case.name);
        let mut bytes = Vec::new();
        for file in case.files {
            bytes.extend(std::fs::read(format!("{dir}/{file}")).expect("a case's file"));
            if bytes.last() != Some(&b'\n') {
                bytes.push(b'\n');
            }
        }
        let host = Replay {
            case: name.clone(),
            bytes,
            work: PathBuf::from(&work),
            answers: &all,
            sent: Cell::new(0),
            asked: RefCell::new(None),
        };
        let running = run_again(&host, 100 + index as u64, case, reading);
        let line = match pin!(running).poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(done) => json!({ "case": name, "done": done }),
            Poll::Pending => {
                let (n, sql) = host.asked.borrow_mut().take().expect("a statement asked");
                json!({ "case": name, "ask": n, "sql": sql })
            }
        };
        println!("{line}");
        again += 1;
    }
    println!("{}", json!({ "cases": CASES.len() + again }));
}
