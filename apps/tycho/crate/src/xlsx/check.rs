//! What `data/xlsx-check.ts` runs on native DuckDB (`just tycho
//! xlsx-check`): every workbook of `data/fixtures-src/xlsx/` read by the
//! module that reads one (`tycho-xlsx`, natively), its rows made tables as the
//! load makes them, each statement and page the crate's.
//!
//! A workbook's types come from its cells and never from DuckDB's answers, so
//! one pass says it all: `print_xlsx_checks` prints a JSON line a workbook and
//! size of piece, its statements in order, its columns, and its page's SQL, or
//! why it's refused, then `{"cases": n}`. The pieces' bytes are written under
//! `TYCHO_XLSX_WORK` at the names the crate registered them under;
//! `TYCHO_XLSX_DIR` is the workbooks' folder. With small pieces the first chunk
//! is the fewest rows a sheet's start looks at, and the rest is another, so
//! what a later chunk changes is read too.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::PathBuf;

use serde_json::json;

use super::*;
use crate::chunked::testing::{created, memory, nothing, now};
use crate::chunked::{ATTACH_SQL, Chunks, Ingest};

/// A host that writes what it's given and keeps what it's sent.
struct Kept {
    work: PathBuf,
    sent: RefCell<Vec<String>>,
    /// The rows of the bytes last registered, which a chunk's `CREATE` makes.
    rows: Cell<i64>,
}

impl Host for &Kept {
    fn size(&self) -> f64 {
        1_000.0
    }

    fn now(&self) -> f64 {
        0.0
    }

    fn stopped(&self) -> bool {
        false
    }

    async fn read(&self, _: f64, _: f64) -> Result<Vec<u8>, EngineError> {
        unreachable!("a sheet is read by its pieces")
    }

    async fn register(&self, _: &str, _: f64, _: f64) -> Result<(), EngineError> {
        unreachable!("a sheet is registered by its parts")
    }

    async fn query(&self, sql: &str) -> Result<QueryResult, EngineError> {
        self.sent.borrow_mut().push(sql.to_owned());
        Ok(if sql.starts_with("CREATE TABLE") {
            created(self.rows.get())
        } else if sql.starts_with("SELECT") {
            memory(1_000)
        } else {
            nothing()
        })
    }
}

/// A piece's bytes, and its rows.
type Part = (Vec<u8>, i64);

impl Parts for &Kept {
    type Part = Part;

    async fn register_parts(&self, name: &str, parts: &[Part]) -> Result<(), EngineError> {
        self.rows.set(parts.iter().map(|(_, rows)| rows).sum());
        let bytes: Vec<u8> = parts.iter().flat_map(|(bytes, _)| bytes).copied().collect();
        let to = self.work.join(name);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(to, bytes).unwrap();
        Ok(())
    }

    async fn drop_parts(&self, _: &str) {}
}

struct Said(RefCell<VecDeque<Heard<Part>>>);

impl Source for Said {
    type Part = Part;

    async fn next(&self) -> Option<Heard<Part>> {
        self.0.borrow_mut().pop_front()
    }

    fn took(&self, _: u64) {}
}

/// The sheet the workbook `bytes` opens at, all the module says of it in
/// pieces of `size`; or why it isn't opened.
fn read(bytes: Vec<u8>, size: usize) -> Result<(String, Said), Refused> {
    let refused = |why: tycho_xlsx::Refused| Refused::parse(why.word()).unwrap();
    let mut book = tycho_xlsx::Book::open(bytes).map_err(refused)?;
    let sheets = book.sheets();
    let first = tycho_xlsx::first(&sheets).ok_or(Refused::NoCells)?;
    let sheet = sheets[first].name.clone();
    let mut said = VecDeque::new();
    let ended = book.read(&sheet, size, |heard| {
        said.push_back(heard_of(heard, |piece| {
            (piece.csv.as_bytes().to_vec(), piece.rows.into())
        }));
    });
    said.push_back(match ended {
        Ok(()) => Heard::Done,
        Err(_) => Heard::Failed(Refused::Damaged),
    });
    Ok((sheet, Said(RefCell::new(said))))
}

#[test]
#[ignore = "run by data/xlsx-check.ts (just tycho xlsx-check)"]
fn print_xlsx_checks() {
    let folder = PathBuf::from(std::env::var("TYCHO_XLSX_DIR").unwrap());
    let work = PathBuf::from(std::env::var("TYCHO_XLSX_WORK").unwrap());
    let mut names: Vec<String> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.contains(".xls"))
        .collect();
    names.sort();
    println!("{}", json!({ "setup": [ATTACH_SQL] }));
    let mut cases = 0;
    let mut open = 0;
    for name in &names {
        for size in [tycho_xlsx::PIECE, 256] {
            open += 1;
            cases += 1;
            let bytes = std::fs::read(folder.join(name)).unwrap();
            let (sheet, said) = match read(bytes, size) {
                Ok(read) => read,
                Err(why) => {
                    println!("{}", json!({ "case": name, "refused": why.words(name) }));
                    continue;
                }
            };
            let kept = Kept {
                work: work.clone(),
                sent: RefCell::default(),
                rows: Cell::default(),
            };
            let host = Rows::new(&kept, said);
            let (reader, first) = now(start(
                &host,
                open,
                name,
                &sheet,
                Vec::new(),
                &Corrections::default(),
            ))
            .unwrap();
            let mut ingest = Ingest::new(host, reader, open, first);
            let mut chunks = Chunks::new(ingest.own_names());
            while let Some(chunk) = now(ingest.next()) {
                chunks.take(&chunk.unwrap());
            }
            chunks.finish();
            let reading = ingest.reader().reading();
            // What the opening says that isn't as the workbook shows it, a
            // line each as the log draws it.
            let said: Vec<String> = reading
                .said()
                .iter()
                .map(|said| {
                    let gap = match () {
                        () if said.column.is_empty() || said.text.starts_with(':') => "",
                        () => " ",
                    };
                    format!("{}{gap}{}", said.column, said.text)
                })
                .collect();
            let columns: Vec<_> = reading
                .columns
                .iter()
                .map(|column| json!([column.name, column.data_type()]))
                .collect();
            println!(
                "{}",
                json!({
                    "case": name,
                    "size": size,
                    "sheet": sheet,
                    "header": reading.header,
                    "said": said,
                    "chunks": chunks.len(),
                    "statements": *kept.sent.borrow(),
                    "columns": columns,
                    "page": chunks.page_sql(0..chunks.rows()),
                })
            );
        }
    }
    println!("{}", json!({ "cases": cases }));
}
