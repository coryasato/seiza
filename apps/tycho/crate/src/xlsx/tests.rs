use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

use super::*;
use crate::chunked::testing::{Fake, created, memory, nothing, now};
use crate::chunked::{Chunks, Early, Ingest};

/// Said beforehand, and handed over one at a time: a test's module.
struct Told {
    said: RefCell<VecDeque<Heard<Vec<u8>>>>,
    took: Cell<u64>,
    /// How many were asked for.
    asked: Cell<usize>,
}

impl Source for &Told {
    type Part = Vec<u8>;

    async fn next(&self) -> Option<Heard<Vec<u8>>> {
        self.asked.set(self.asked.get() + 1);
        self.said.borrow_mut().pop_front()
    }

    fn took(&self, bytes: u64) {
        self.took.set(self.took.get() + bytes);
    }
}

fn told(said: impl IntoIterator<Item = Heard<Vec<u8>>>) -> Told {
    Told {
        said: RefCell::new(said.into_iter().collect()),
        took: Cell::default(),
        asked: Cell::default(),
    }
}

fn starts(names: &[&str]) -> Heard<Vec<u8>> {
    Heard::Start {
        header: Some(1),
        names: names.iter().map(|name| (*name).to_owned()).collect(),
    }
}

/// A piece of `rows` lines whose columns held `kinds`, `found` in it, `share`
/// of the sheet read.
fn piece(rows: usize, kinds: &[&str], found: &[&str], share: f64) -> Heard<Vec<u8>> {
    let part = ",1\n".repeat(rows).into_bytes();
    Heard::Piece(Piece {
        bytes: part.len() as u64,
        part,
        kinds: kinds.iter().map(|kinds| Kinds::of(kinds)).collect(),
        found: found.iter().map(|name| (*name).to_owned()).collect(),
        longest: 3,
        share,
    })
}

/// What `tycho-xlsx` really says of a workbook of the fixtures.
fn module(name: &str, size: usize) -> Vec<Heard<Vec<u8>>> {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/fixtures-src/xlsx");
    let bytes = std::fs::read(format!("{folder}/{name}")).unwrap();
    let mut book = tycho_xlsx::Book::open(bytes).unwrap();
    let sheets = book.sheets();
    let sheet = sheets[tycho_xlsx::first(&sheets).unwrap()].name.clone();
    let mut said = Vec::new();
    let ended = book.read(&sheet, size, |heard| {
        said.push(match heard {
            tycho_xlsx::Said::Start(start) => Heard::Start {
                header: start.header,
                names: start.names.clone(),
            },
            tycho_xlsx::Said::Piece(piece) => Heard::Piece(Piece {
                part: piece.csv.as_bytes().to_vec(),
                bytes: piece.csv.len() as u64,
                kinds: piece.kinds.iter().map(|kinds| Kinds::of(kinds)).collect(),
                found: piece.found.to_vec(),
                longest: piece.longest as u64,
                share: piece.share,
            }),
        });
    });
    said.push(match ended {
        Ok(()) => Heard::Done,
        Err(_) => Heard::Failed(Refused::Damaged),
    });
    said
}

/// DuckDB, which makes a row of every line it's given.
fn duckdb() -> std::rc::Rc<Fake> {
    Fake::reading(vec![0; 1_000], |sql, bytes| {
        Ok(if sql.starts_with("CREATE TABLE") {
            created(bytes.iter().filter(|byte| **byte == b'\n').count() as i64)
        } else if sql.starts_with("SELECT") {
            memory(1_000)
        } else {
            nothing()
        })
    })
}

/// A sheet's load over `fake`, to its end: its tables, its chunks, its
/// reading, and why it stopped.
struct Loaded {
    chunks: Chunks,
    made: Vec<crate::chunked::Chunk>,
    reading: Reading,
    stopped: Option<(String, Early)>,
}

fn load(fake: &Fake, told: &Told) -> Loaded {
    let host = Rows::new(fake, told);
    let sheets = vec![Sheet {
        name: "Orders".into(),
        hidden: false,
        chart: false,
        cells: true,
    }];
    let (reader, first) = now(start(&host, 1, "a.xlsx", "Orders", sheets)).unwrap();
    let mut ingest = Ingest::new(host, reader, 1, first);
    let mut chunks = Chunks::new(ingest.own_names());
    let mut made = Vec::new();
    let mut stopped = None;
    while let Some(next) = now(ingest.next()) {
        match next {
            Ok(chunk) => {
                chunks.take(&chunk);
                made.push(chunk);
            }
            Err(error) => {
                stopped = Some((error.to_string(), ingest.early(&error)));
                break;
            }
        }
    }
    chunks.finish();
    // Each was given back as its table was in, the load itself still here.
    assert!(fake.names.borrow().is_empty());
    Loaded {
        chunks,
        made,
        reading: ingest.reader().reading().clone(),
        stopped,
    }
}

fn types(reading: &Reading) -> Vec<&'static str> {
    reading.columns.iter().map(Column::data_type).collect()
}

#[test]
fn a_columns_type_is_what_its_cells_share() {
    let of = |letters: &str| Kinds::of(letters).data_type();
    for (letters, data_type) in [
        ("i", "BIGINT"),
        ("n", "DOUBLE"),
        ("in", "DOUBLE"),
        ("ie", "BIGINT"),
        ("d", "DATE"),
        ("s", "TIMESTAMP"),
        ("sde", "TIMESTAMP"),
        ("h", "TIME"),
        ("l", "INTERVAL"),
        ("b", "BOOLEAN"),
        ("t", "VARCHAR"),
        ("z", "VARCHAR"),
        ("iz", "VARCHAR"),
        ("id", "VARCHAR"),
        ("hl", "VARCHAR"),
        ("dh", "VARCHAR"),
        ("ib", "VARCHAR"),
        // One this build doesn't know holds anything.
        ("i?", "VARCHAR"),
        ("??", "VARCHAR"),
    ] {
        assert_eq!(of(letters), Some(data_type), "{letters}");
    }
    assert_eq!(of(""), None);
    assert_eq!(of("e"), None);
    assert!(Kinds::of("ie").errors() && !Kinds::of("in").errors());
    // The same kind in two pieces is that kind still.
    assert_eq!(Kinds::of("ie").with(Kinds::of("ine")), Kinds::of("ine"));
}

/// The module's own pieces of a workbook, its columns typed by their cells.
#[test]
fn a_workbook_as_the_module_hands_it_over() {
    let fake = duckdb();
    let told = told(module("types.xlsx", tycho_xlsx::PIECE));
    let loaded = load(&fake, &told);
    assert_eq!(loaded.stopped, None);
    assert_eq!(loaded.chunks.rows(), 3);
    assert_eq!(
        types(&loaded.reading),
        [
            "BIGINT",
            "VARCHAR",
            "VARCHAR",
            "VARCHAR",
            "DATE",
            "TIMESTAMP",
            "TIME",
            "DOUBLE",
            "DOUBLE",
            "BOOLEAN",
            "DOUBLE"
        ]
    );
    let sql = &fake.sent_starting("CREATE TABLE")[0];
    assert!(
        sql.starts_with(
            "CREATE TABLE tycho_csv.f1.c0 AS SELECT * FROM read_csv('tycho/file-1-0.sheet', "
        ),
        "{sql}"
    );
    assert!(
        sql.contains(
            "columns = {'__tycho_errors': 'VARCHAR', 'id': 'BIGINT', 'customer': 'VARCHAR', "
        ),
        "{sql}"
    );
    assert!(!sql.contains("max_line_size"), "{sql}");
    // Nothing is left with DuckDB, and all of it was let go.
    assert!(fake.names.borrow().is_empty());
    assert_eq!(loaded.made.last().unwrap().bytes_read, 1_000.0);
    // The errors' column is no page's.
    assert_eq!(
        loaded.chunks.page_sql(0..3),
        "SELECT * EXCLUDE (__tycho_errors) FROM tycho_csv.f1.c0 WHERE rowid >= 0 AND rowid < 3 ORDER BY rowid"
    );
}

/// Each of the first chunk's pieces after it, until one ends by the size
/// aimed at: `n` lines a piece.
fn pieces(kinds: &[&[&str]]) -> Vec<Heard<Vec<u8>>> {
    // Past the smallest chunk, so each is a chunk by itself.
    let lines = (1 << 20) / 3 + 1;
    let of = kinds.len() as f64;
    kinds
        .iter()
        .enumerate()
        .map(|(at, kinds)| piece(lines, kinds, &[], (at + 1) as f64 / of))
        .collect()
}

fn sheet_of(names: &[&str], kinds: &[&[&str]]) -> Told {
    let mut said = vec![starts(names)];
    said.extend(pieces(kinds));
    said.push(Heard::Done);
    told(said)
}

#[test]
fn a_column_turned_to_text_reads_its_earlier_rows_as_their_cells() {
    let fake = duckdb();
    let told = sheet_of(&["n"], &[&["i"], &["ne"], &["t"]]);
    let loaded = load(&fake, &told);
    let first = loaded.made[0].rows;
    assert_eq!(types(&loaded.reading), ["VARCHAR"]);
    let widened: Vec<(&str, Option<Respell>)> = loaded
        .made
        .iter()
        .flat_map(|chunk| &chunk.widened)
        .map(|widened| (widened.data_type.as_str(), widened.respell))
        .collect();
    assert_eq!(
        widened,
        [("DOUBLE", None), ("VARCHAR", Some(Respell::Cells(0)))]
    );
    let respelled = "coalesce(regexp_replace(CAST(\"n\" AS VARCHAR), '\\.0$| 00:00:00$', ''), \
                     nullif(regexp_extract(__tycho_errors, '\\|0=([^|]*)', 1), '')) AS \"n\"";
    for row in [0, first] {
        let sql = loaded.chunks.page_sql(row..row + 1);
        assert!(sql.contains(respelled), "{sql}");
    }
    // The chunk that did it holds text already.
    let sql = loaded.chunks.page_sql(first * 2..first * 2 + 1);
    assert!(
        sql.contains("REPLACE (CAST(\"n\" AS VARCHAR) AS \"n\")"),
        "{sql}"
    );
}

/// A column of text puts each error's text back as its table is made; one of
/// anything else leaves it empty.
#[test]
fn an_error_is_put_back_in_text_alone() {
    let fake = duckdb();
    load(&fake, &sheet_of(&["a", "b"], &[&["te", "ie"], &["t", "i"]]));
    let made = fake.sent_starting("CREATE TABLE");
    assert!(made[0].contains(
        "SELECT * REPLACE (coalesce(\"a\", nullif(regexp_extract(__tycho_errors, '\\|0=([^|]*)', 1), '')) AS \"a\") FROM"
    ), "{}", made[0]);
    assert!(made[1].contains("SELECT * FROM"), "{}", made[1]);
}

/// A named column with no value yet takes its first one's type, its rows so
/// far empty: errors among them are text no such type reads.
#[test]
fn a_column_with_no_value_yet_takes_its_firsts_type() {
    let fake = duckdb();
    let told = sheet_of(&["n", "m"], &[&["", "e"], &["", ""], &["d", "t"]]);
    let loaded = load(&fake, &told);
    let columns = |sql: &str| sql.split("columns = ").nth(1).unwrap().to_owned();
    let made = fake.sent_starting("CREATE TABLE");
    assert!(columns(&made[0]).contains("'n': 'VARCHAR', 'm': 'VARCHAR'"));
    assert_eq!(types(&loaded.reading), ["DATE", "VARCHAR"]);
    let widened = &loaded.made[2].widened;
    assert_eq!(widened.len(), 1, "a column of text stays one: {widened:?}");
    assert_eq!(widened[0].respell, Some(Respell::Empty));
    let sql = loaded.chunks.page_sql(0..1);
    assert!(
        sql.contains("REPLACE (CAST(NULL AS DATE) AS \"n\")"),
        "{sql}"
    );
}

#[test]
fn a_column_found_after_the_first_rows_is_given_at_the_end() {
    let fake = duckdb();
    let lines = (1 << 20) / 3 + 1;
    let told = told([
        starts(&["id"]),
        piece(lines, &["i"], &[], 0.3),
        piece(lines, &["i", "i"], &["column4"], 0.6),
        piece(lines, &["i", "t"], &[], 1.0),
        Heard::Done,
    ]);
    let loaded = load(&fake, &told);
    assert_eq!(loaded.made[1].late, [ColumnInfo::new("column4", "BIGINT")]);
    // One found widens nothing: it had no table before.
    assert!(loaded.made[1].widened.is_empty());
    assert_eq!(
        loaded.reading.late_columns(),
        [ColumnInfo::new("column4", "VARCHAR")]
    );
    let first = loaded.chunks.page_sql(0..1);
    assert!(
        first.contains("CAST(NULL AS VARCHAR) AS \"column4\""),
        "{first}"
    );
    let rows = loaded.made[0].rows;
    let second = loaded.chunks.page_sql(rows..rows + 1);
    assert!(second.contains("'\\|1=([^|]*)'"), "{second}");
    let (notice, head, reply) = loaded.reading.late_said().unwrap();
    assert_eq!(
        notice,
        "1 column with no name has a value after the first rows, and was added: column4."
    );
    assert_eq!(head, "1 column added: column4");
    assert!(
        reply.ends_with("It is the last column, empty in the rows before."),
        "{reply}"
    );
}

/// Pieces are joined up to the size a chunk aims at, and DuckDB told of a
/// line past the longest it reads by itself.
#[test]
fn small_pieces_are_one_chunk_and_a_long_line_is_told() {
    let fake = duckdb();
    let mut said = vec![starts(&["id"])];
    said.extend((1..=40).map(|at| piece(10_000, &["i"], &[], f64::from(at) / 40.0)));
    if let Some(Heard::Piece(piece)) = said.last_mut() {
        piece.longest = 5_000_000;
    }
    said.push(Heard::Done);
    let told = told(said);
    let loaded = load(&fake, &told);
    assert_eq!(loaded.chunks.rows(), 400_000);
    // The first piece alone, so rows show at once.
    assert_eq!(loaded.made[0].rows, 10_000);
    assert!(loaded.made.len() < 5, "{}", loaded.made.len());
    let made = fake.sent_starting("CREATE TABLE");
    assert!(made.last().unwrap().contains("max_line_size = 5000000"));
    // Every byte handed over was taken, so the module may go on.
    assert_eq!(told.took.get(), 1_200_000);
    // Its share of the workbook, whole at its end.
    let read: Vec<f64> = loaded.made.iter().map(|chunk| chunk.bytes_read).collect();
    assert_eq!(read[0], 25.0);
    assert!(
        read.is_sorted() && read.last() == Some(&1_000.0),
        "{read:?}"
    );
}

/// DuckDB 2.0.1 reads a line of 2,000,000 bytes by itself, and no more.
#[test]
fn a_line_just_past_duckdbs_most_is_told() {
    for (longest, told_of) in [(2_000_000, false), (2_000_001, true), (2_049_999, true)] {
        let fake = duckdb();
        let mut row = piece(1, &["t"], &[], 1.0);
        if let Heard::Piece(piece) = &mut row {
            piece.longest = longest;
        }
        load(&fake, &told([starts(&["id"]), row, Heard::Done]));
        let sql = &fake.sent_starting("CREATE TABLE")[0];
        let told = sql.contains(&format!("max_line_size = {longest}"));
        assert_eq!(told, told_of, "{sql}");
    }
}

/// What a column's change is said to be: one with no value yet takes a type,
/// and dates that meet a time stay times.
#[test]
fn a_columns_change_in_words() {
    let said = |was: &str, to: &str| widened_said("due", was, to, 10_000);
    let apart = |head: &str, reply: &str| (head.to_owned(), reply.to_owned());
    assert_eq!(
        said("VARCHAR", "BIGINT"),
        apart(
            "\"due\" is read as whole numbers",
            "The first rows hold no value of it. Its first value is after row 10,000."
        )
    );
    assert_eq!(
        said("VARCHAR", "INTERVAL").0,
        "\"due\" is read as lengths of time"
    );
    assert_eq!(
        said("DATE", "TIMESTAMP"),
        apart(
            "\"due\" is shown as dates and times",
            "A date after row 10,000 has a time of day."
        )
    );
    assert_eq!(
        said("BIGINT", "DOUBLE"),
        apart(
            "\"due\" is shown as decimals",
            "A value after row 10,000 isn't a whole number."
        )
    );
    assert_eq!(
        said("INTERVAL", "VARCHAR"),
        apart(
            "\"due\" is shown as text",
            "A value after row 10,000 isn't a length of time."
        )
    );
}

/// Damaged partway, or its worker gone: every whole row before it is in, and
/// the file counts as read no further than that. A read again ends where it's
/// damaged, and anywhere where its worker went.
#[test]
fn a_sheet_that_ends_early_keeps_its_rows() {
    for (why, early, said) in [
        (
            Refused::Damaged,
            Early::Cut,
            "Stopped reading after row 30,000: the sheet is damaged from there. The rows before it are shown.",
        ),
        (
            Refused::Gone,
            Early::Unread,
            "Stopped reading after row 30,000: the browser ended what reads the sheet, most likely for want of memory. The rows before it are shown.",
        ),
    ] {
        let fake = duckdb();
        let mut heard = vec![starts(&["id"])];
        heard.extend((0..3).map(|_| piece(10_000, &["i"], &[], 0.1)));
        heard.push(Heard::Failed(why));
        let loaded = load(&fake, &told(heard));
        assert_eq!(loaded.chunks.rows(), 30_000);
        assert_eq!(loaded.stopped, Some((said.to_owned(), early)));
        assert_eq!(loaded.made.last().unwrap().bytes_read, 100.0);
        assert!(fake.names.borrow().is_empty());
    }
}

fn start_of(told: &Told) -> Result<(Reader, First), EngineError> {
    let fake = duckdb();
    let host = Rows::new(&*fake, told);
    now(start(&host, 1, "a.xlsx", "Orders", Vec::new()))
}

/// Before its first row, that's the workbook's refusal.
#[test]
fn a_sheet_damaged_before_its_first_row_refuses_the_workbook() {
    for said in [
        vec![Heard::Failed(Refused::Damaged)],
        vec![starts(&["id"]), Heard::Failed(Refused::Damaged)],
    ] {
        let error = start_of(&told(said)).err().unwrap().to_string();
        assert_eq!(error, Refused::Damaged.words("a.xlsx"));
    }
    // The load was stopped while it waited.
    assert_eq!(start_of(&told([])).err(), Some(EngineError::Cancelled));
}

#[test]
fn a_header_alone_opens_with_no_rows() {
    let fake = duckdb();
    let loaded = load(&fake, &told([starts(&["id", "name"]), Heard::Done]));
    assert_eq!((loaded.chunks.rows(), loaded.made.len()), (0, 1));
    assert!(loaded.made[0].last && loaded.stopped.is_none());
    assert_eq!(types(&loaded.reading), ["VARCHAR", "VARCHAR"]);
}

/// Four pieces of 300 bytes, a tenth, two, three, and nine of the sheet read.
fn four() -> Told {
    let shares = [0.1, 0.2, 0.3, 0.9];
    let mut said: Vec<_> = shares.map(|share| piece(100, &["i"], &[], share)).into();
    said.push(Heard::Done);
    told(said)
}

/// The module is asked for no more than a chunk needs, and one more where a
/// piece ends right there: the sheet may end with it.
#[test]
fn a_piece_is_asked_for_as_it_is_needed() {
    let (fake, told) = (duckdb(), four());
    let host = Rows::new(&*fake, &told);
    for (to, asked) in [(299.0, 1), (100.0, 1), (300.0, 2), (650.0, 3)] {
        assert_eq!(now(host.reach(to)), Ok(None));
        assert_eq!(told.asked.get(), asked, "to {to}");
    }
    let whole = Ending {
        at: 1_200.0,
        how: Ended::Whole,
    };
    assert_eq!(now(host.reach(1_200.0)), Ok(Some(whole)));
    // Its end known, a share is still its place's; at the end, all of it.
    let spent = [300.0, 301.0, 900.0, 1_199.0, 1_200.0].map(|at| host.spent(at));
    assert_eq!(spent, [100.0, 200.0, 300.0, 900.0, 1_000.0]);
    assert!(now(host.read(0.0, 300.0)).is_err());
    assert!(!host.stopped());
    fake.stopped.set(true);
    assert!(host.stopped());
}

/// A chunk ends at the last piece's end by its size, else at the first past
/// it, and what it let go is looked at no more.
#[test]
fn a_chunk_ends_where_a_piece_does() {
    let (fake, told) = (duckdb(), four());
    let host = Rows::new(&*fake, &told);
    let scan = PieceScan(host.0.cuts.clone());
    let end = |start: f64, target: f64| now(scan.end(&host, start, target)).unwrap();
    let at = |at: f64, last: bool| ChunkEnd::At { at, last };
    assert_eq!(end(0.0, 650.0), at(600.0, false));
    host.let_go(600.0);
    assert_eq!(host.0.cuts.0.borrow().ends, [900]);
    assert_eq!(end(600.0, 700.0), at(900.0, false));
    host.let_go(900.0);
    assert_eq!(end(900.0, 5_000.0), at(1_200.0, true));
}

/// Dropped with chunks still registered, the load gives back those and no
/// other.
#[test]
fn a_load_dropped_gives_back_what_it_registered() {
    let (fake, told) = (duckdb(), four());
    let host = Rows::new(&*fake, &told);
    now(host.reach(600.0)).unwrap();
    now(host.register("a", 0.0, 300.0)).unwrap();
    now(host.register("b", 300.0, 600.0)).unwrap();
    now(host.unregister("a"));
    assert!(fake.names.borrow().keys().eq(["b"]));
    drop(host);
    assert!(fake.names.borrow().is_empty());
}

/// Each chunk's time is its table's alone, and the tables are written down
/// after every fourth, and at the load's end.
#[test]
fn a_chunks_time_and_the_checkpoints() {
    let fake = duckdb();
    let mut said = vec![starts(&["id"])];
    said.extend((1..=5).map(|at| piece(1, &["i"], &[], f64::from(at) / 5.0)));
    for heard in &mut said {
        if let Heard::Piece(piece) = heard {
            // Past the largest chunk, so each is one by itself.
            piece.bytes = crate::chunked::Sizer::MAX + 1;
        }
    }
    said.push(Heard::Done);
    let loaded = load(&fake, &told(said));
    assert_eq!(loaded.made.len(), 5);
    assert!(loaded.made.iter().all(|chunk| chunk.ms == 10.0));
    let mut tables = 0;
    let mut after = Vec::new();
    for sql in fake.sent.borrow().iter() {
        if sql.starts_with("CREATE TABLE") {
            tables += 1;
        } else if sql == crate::chunked::CHECKPOINT_SQL {
            after.push(tables);
        }
    }
    assert_eq!(after, [4, 5]);
}

/// Stopped mid-load, nothing more is asked of the module, and nothing stays
/// registered.
#[test]
fn a_load_given_up_leaves_nothing_registered() {
    let fake = duckdb();
    let told = sheet_of(&["id"], &[&["i"], &["i"], &["i"]]);
    {
        let host = Rows::new(&*fake, &told);
        let (reader, first) = now(start(&host, 1, "a.xlsx", "Orders", Vec::new())).unwrap();
        let mut ingest = Ingest::new(host, reader, 1, first);
        fake.stopped.set(true);
        let asked = told.asked.get();
        assert!(matches!(
            now(ingest.next()),
            Some(Err(EngineError::Cancelled))
        ));
        assert_eq!(told.asked.get(), asked);
    }
    assert!(fake.names.borrow().is_empty());
}

/// A file's own `rowid` hides DuckDB's: its tables number their rows, and the
/// errors' column is beside that.
#[test]
fn a_column_named_rowid_or_as_tychos_own() {
    let fake = duckdb();
    let names = &["rowid", "__tycho_errors"];
    let loaded = load(&fake, &sheet_of(names, &[&["i", "te"]]));
    let sql = &fake.sent_starting("CREATE TABLE")[0];
    assert!(
        sql.contains("SELECT row_number() OVER () - 1 AS __tycho_row, * REPLACE"),
        "{sql}"
    );
    assert!(
        sql.contains("columns = {'__tycho_errors_1': 'VARCHAR', 'rowid'"),
        "{sql}"
    );
    let page = loaded.chunks.page_sql(0..1);
    assert!(
        page.contains("* EXCLUDE (__tycho_row, __tycho_errors_1)"),
        "{page}"
    );
}

#[test]
fn the_facts_say_the_sheet_and_its_header() {
    let sheet = |name: &str, hidden: bool, chart: bool, cells: bool| Sheet {
        name: name.into(),
        hidden,
        chart,
        cells,
    };
    let reading = |sheets: Vec<Sheet>, header| Reading {
        sheet: "Returns".into(),
        sheets,
        header,
        ..Reading::default()
    };
    let rows = |reading: Reading, stopped| -> Vec<(String, String)> {
        let facts = reading.facts(stopped).rows;
        facts
            .into_iter()
            .map(|fact| (fact.label, fact.value))
            .collect()
    };
    let several = vec![
        sheet("Orders", false, false, true),
        sheet("By month", false, true, false),
        sheet("Returns", false, false, true),
        sheet("Empty", false, false, false),
        sheet("Rates", true, false, true),
    ];
    let said = |label: &str, value: &str| (label.to_owned(), value.to_owned());
    assert_eq!(
        rows(reading(several, Some(4)), None),
        [said("Sheet", "Returns, 2 of 3"), said("Header row", "4")]
    );
    let only = vec![sheet("Returns", false, false, true)];
    assert_eq!(
        rows(reading(only, None), Some(1_204)),
        [
            said("Sheet", "Returns, the only one"),
            said("Header row", "None"),
            said("Read", "The first 1,204 rows · stopped"),
        ]
    );
}

#[test]
fn every_refusal_has_its_word_and_its_words() {
    use tycho_xlsx::Refused as Module;
    for why in [
        Module::Password,
        Module::Old,
        Module::Other,
        Module::NotOne,
        Module::CutShort,
        Module::TooLarge,
        Module::NoCells,
        Module::Damaged,
    ] {
        assert!(Refused::parse(why.word()).is_some(), "{why:?}");
    }
    assert_eq!(Refused::parse("unfetched"), Some(Refused::Unfetched));
    assert_eq!(Refused::parse("gone"), Some(Refused::Gone));
    assert_eq!(Refused::parse("Failed to fetch"), None);
    assert_eq!(MOST_BYTES, tycho_xlsx::book::MOST);
    for (why, words) in [
        (
            Refused::Old,
            "a.xls is a kind of workbook Tycho doesn't read. Save it as .xlsx from your spreadsheet app, then drop that file here.",
        ),
        (
            Refused::NotOne,
            "a.xls is named as a workbook and isn't one. Save it as .xlsx from your spreadsheet app, then drop that file here.",
        ),
        (
            Refused::CutShort,
            "a.xls ends early. It may not have been downloaded whole.",
        ),
        (Refused::NoCells, "a.xls has no sheet with a cell to read."),
        (
            Refused::Damaged,
            "a.xls is damaged, and can't be read as a workbook. Save it as .xlsx from your spreadsheet app, then drop that file here.",
        ),
    ] {
        assert_eq!(why.words("a.xls"), words);
    }
}
