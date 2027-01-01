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
    Heard::Start(Start {
        header: Some(1),
        names: names.iter().map(|name| (*name).to_owned()).collect(),
        ..Start::default()
    })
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
    module_as(name, size, &Corrections::default())
}

/// The same, read as the visitor said.
fn module_as(name: &str, size: usize, read: &Corrections) -> Vec<Heard<Vec<u8>>> {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/fixtures-src/xlsx");
    let bytes = std::fs::read(format!("{folder}/{name}")).unwrap();
    let mut book = tycho_xlsx::Book::open(bytes).unwrap();
    let sheets = book.sheets();
    let sheet = sheets[tycho_xlsx::first(&sheets).unwrap()].name.clone();
    let mut said = Vec::new();
    let (header, columns) = asked(read);
    let how = tycho_xlsx::How {
        header: match header {
            ..0 => tycho_xlsx::Header::Found,
            0 => tycho_xlsx::Header::None,
            row => tycho_xlsx::Header::Row(row as u32),
        },
        columns: columns
            .into_iter()
            .map(|(name, word)| {
                let read = match word {
                    "text" => tycho_xlsx::As::Text,
                    "numbers" => tycho_xlsx::As::Numbers,
                    _ => tycho_xlsx::As::Dates,
                };
                (name.to_owned(), read)
            })
            .collect(),
    };
    let ended = book.read_as(&sheet, size, &how, |heard| {
        said.push(heard_of(heard, |piece| piece.csv.as_bytes().to_vec()));
    });
    said.push(match ended {
        Ok(()) => Heard::Done,
        Err(why) => Heard::Failed(Refused::parse(why).unwrap()),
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
    let (reader, first) = now(start(
        &host,
        1,
        "a.xlsx",
        "Orders",
        sheets,
        &Corrections::default(),
    ))
    .unwrap();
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
    now(start(
        &host,
        1,
        "a.xlsx",
        "Orders",
        Vec::new(),
        &Corrections::default(),
    ))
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
        let (reader, first) = now(start(
            &host,
            1,
            "a.xlsx",
            "Orders",
            Vec::new(),
            &Corrections::default(),
        ))
        .unwrap();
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

/// The reading of the workbook `name`'s first sheet, read as `read` says,
/// as the load ends with it.
fn reading_as(name: &str, read: &Corrections) -> Reading {
    let fake = duckdb();
    let told = told(module_as(name, tycho_xlsx::PIECE, read));
    let host = Rows::new(&*fake, &told);
    let sheets = vec![Sheet {
        name: "Sheet1".into(),
        hidden: false,
        chart: false,
        cells: true,
    }];
    let (reader, first) = now(start(&host, 1, name, "Sheet1", sheets, read)).unwrap();
    let mut ingest = Ingest::new(host, reader, 1, first);
    while let Some(next) = now(ingest.next()) {
        next.unwrap();
    }
    ingest.reader().reading()
}

fn reading(name: &str) -> Reading {
    reading_as(name, &Corrections::default())
}

/// A reading's lines, each as the log draws it: the column, the words, and
/// the button where it has one.
fn lines(reading: &Reading) -> Vec<String> {
    let line = |said: &Said| {
        let gap = if said.column.is_empty() || said.text.starts_with(':') {
            ""
        } else {
            " "
        };
        let button = match said.button {
            "" => String::new(),
            button => format!(" [{button} → {}]", said.action),
        };
        format!("{}{gap}{}{button}", said.column, said.text)
    };
    reading.said().iter().map(line).collect()
}

fn facts(reading: &Reading) -> Vec<(String, String)> {
    let facts = reading.facts(None);
    assert_eq!(
        facts.foot,
        "Each cell's kind is the workbook's own. Each column's type is in the column list."
    );
    facts
        .rows
        .into_iter()
        .map(|fact| (fact.label, fact.value))
        .collect()
}

fn pairs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(label, value)| ((*label).to_owned(), (*value).to_owned()))
        .collect()
}

#[test]
fn a_plain_sheet_says_nothing_of_how_it_was_read() {
    let plain = reading("text-only.xlsx");
    assert_eq!(lines(&plain), [] as [&str; 0]);
    assert_eq!(plain.notice(), None);
    assert_eq!(
        facts(&plain),
        pairs(&[("Sheet", "Sheet1, the only one"), ("Header row", "1")])
    );
    assert_eq!(plain.opened_said(), "Opened the sheet \"Sheet1\"");
}

#[test]
fn the_rows_above_the_header_are_said_with_the_way_to_another() {
    let title = reading("title.xlsx");
    let said = "Columns are named from the sheet's row 4. 2 rows above it aren't shown, the first \"Regional sales report\".";
    assert_eq!(
        lines(&title),
        [format!("{said} [Read it differently… → header]")]
    );
    assert_eq!(title.notice(), Some(Noticed::Above(said.into())));
    assert_eq!(
        facts(&title),
        pairs(&[
            ("Sheet", "Sheet1, the only one"),
            ("Header row", "4 · 2 rows above it not shown"),
        ])
    );
    // One row above it is quoted whole; the visitor's row says whose it is.
    let asked = Corrections {
        header: Some(2),
        ..Corrections::default()
    };
    let second = reading_as("title.xlsx", &asked);
    assert_eq!(
        lines(&second)[0],
        "Columns are named from the sheet's row 2. 1 row above it isn't shown: \"Regional sales report\". [Read it differently… → header]"
    );
    assert_eq!(
        facts(&second)[1],
        (
            "Header row".into(),
            "2 · 1 row above it not shown · by you".into()
        )
    );
    assert!(
        lines(&second)
            .iter()
            .any(|line| line == "1 blank row is left out.")
    );
}

#[test]
fn a_sheet_with_no_row_of_names_says_so_unless_the_visitor_chose_it() {
    let found = reading("no-header.xlsx");
    assert_eq!(
        lines(&found),
        [
            "No row names the columns, so every row is shown as data, its columns column0 on. [Read it differently… → header]"
        ]
    );
    assert_eq!(found.notice(), None);
    assert_eq!(facts(&found)[1], ("Header row".into(), "None".into()));
    let asked = Corrections {
        header: Some(0),
        ..Corrections::default()
    };
    let none = reading_as("text-only.xlsx", &asked);
    assert_eq!(lines(&none), [] as [&str; 0]);
    assert_eq!(
        facts(&none)[1],
        ("Header row".into(), "None · by you".into())
    );
    assert_eq!(none.columns[0].name, "column0");
}

#[test]
fn a_column_of_mixed_cells_names_the_cell_that_did_it() {
    let mixed = reading("mixed.xlsx");
    assert_eq!(
        lines(&mixed),
        [
            "amount is text: 1 of its 2,000 cells isn't a number (\"n/a\", cell A1501). [Read it as numbers… → numbers]",
            "due is text: 1 of its 2,000 cells isn't a date (\"TBD\", cell B1502). [Read it as dates… → as-dates]",
        ]
    );
    // `note` is text with two strays of other kinds, and `seen` dates and
    // date-times: neither is text for a stray.
    assert_eq!(
        facts(&mixed)[2..],
        pairs(&[("Text, not all of one kind", "amount, due")])
    );
    assert_eq!(mixed.notice(), None);
}

#[test]
fn a_column_read_as_the_visitor_said_says_what_it_emptied() {
    let mut asked = Corrections::default();
    asked.read_as_numbers("amount");
    asked.read_as_dates("due");
    asked.read_as_text("seen");
    let read = reading_as("mixed.xlsx", &asked);
    assert_eq!(lines(&read), [] as [&str; 0]);
    assert_eq!(types(&read), ["DOUBLE", "DATE", "VARCHAR", "VARCHAR"]);
    assert_eq!(
        facts(&read)[2..],
        pairs(&[
            ("Read as text by you", "seen"),
            ("Read as numbers by you", "amount · 1 cell empty (\"n/a\")"),
            ("Read as dates by you", "due · 1 cell empty (\"TBD\")"),
        ])
    );
    assert_eq!(
        read.emptied("note", ColumnRead::Dates),
        Some((
            1_999,
            "\"note 2\", \"note 3\", \"note 4\", and 1,996 more".into()
        ))
    );
    let note = read.columns.iter().position(|c| c.name == "note").unwrap();
    let held = read.held().unwrap();
    assert_eq!((held[note], held.len()), ((1, 1), read.columns.len()));
    let unread = Reading {
        totals: None,
        ..read.clone()
    };
    assert_eq!(unread.held(), None);
    assert_eq!(read.emptied("nothing", ColumnRead::Dates), None);
}

/// An export says of each of the file's columns it holds what the reading
/// left empty there: a stray of one read as numbers or dates, an error of one
/// that isn't text. One it doesn't hold isn't named, and a sheet read in part
/// counted none.
#[test]
fn an_export_says_which_of_its_columns_cells_were_read_as_empty() {
    let mut asked = Corrections::default();
    asked.read_as_numbers("amount");
    asked.read_as_dates("due");
    asked.read_as_dates("note");
    asked.read_as_text("seen");
    let mut read = reading_as("mixed.xlsx", &asked);
    let due = r#""due": 1 cell of the file was read as empty ("TBD")"#;
    assert_eq!(read.emptied_lines(["due", "seen", "gone"]), [due]);
    assert_eq!(
        read.emptied_lines(["note", "amount"]),
        [
            r#""note": 1,999 cells of the file were read as empty ("note 2", "note 3", "note 4", and 1,996 more)"#,
            r#""amount": 1 cell of the file was read as empty ("n/a")"#,
        ]
    );
    let errors = reading("errors.xlsx");
    let all: Vec<String> = errors
        .columns
        .iter()
        .map(|column| column.name.clone())
        .collect();
    assert_eq!(
        errors.emptied_lines(all.iter().map(String::as_str)),
        [r#""amount": 1 cell of the file was read as empty (#N/A)"#]
    );
    // Read as numbers, all it holds are: the error alone is quoted.
    let mut asked = Corrections::default();
    asked.read_as_numbers("amount");
    assert_eq!(
        reading_as("errors.xlsx", &asked).emptied_lines(["amount"]),
        [r#""amount": 1 cell of the file was read as empty (#N/A)"#]
    );
    // Both in one column, each quoted.
    let mut both = errors.clone();
    both.read.read_as_dates("amount");
    both.columns
        .iter_mut()
        .for_each(|column| column.kinds = Kinds::of("d"));
    let line = &both.emptied_lines(["amount"])[0];
    assert!(
        line.contains("cells of the file were read as empty ("),
        "{line}"
    );
    assert!(line.ends_with("; #N/A)"), "{line}");
    // As found, nothing was emptied.
    assert_eq!(
        reading("mixed.xlsx").emptied_lines(["due", "amount"]),
        [] as [&str; 0]
    );

    read.totals = None;
    let part = "some cells of the file were read as empty, not counted: the sheet was read in part";
    assert_eq!(
        read.emptied_lines(["due", "seen"]),
        [format!("\"due\": {part}")]
    );
    let mut errors = errors;
    errors.totals = None;
    assert_eq!(
        errors.emptied_lines(all.iter().map(String::as_str)),
        [format!("\"amount\": {part}")]
    );
}

#[test]
fn zeros_errors_and_what_the_workbook_hides_and_merges() {
    let types = reading("types.xlsx");
    assert_eq!(
        lines(&types),
        ["zip_number is text: its numbers are shown with zeros in front (00501)."]
    );
    assert_eq!(
        facts(&types)[2..],
        pairs(&[("Text, shown with zeros in front", "zip_number")])
    );
    let errors = reading("errors.xlsx");
    // The first column is text, where an error is its text.
    assert_eq!(
        lines(&errors),
        ["amount: 1 cell holds an error (#N/A), read as empty."]
    );
    assert_eq!(
        facts(&errors)[2..],
        pairs(&[("Errors, read as empty", "amount: 1")])
    );
    let hidden = reading("hidden.xlsx");
    assert_eq!(
        lines(&hidden),
        [
            "2 rows hidden in the workbook are shown.",
            "cost is hidden in the workbook, and shown.",
        ]
    );
    assert_eq!(
        facts(&hidden)[2..],
        pairs(&[("Hidden in the workbook, shown", "2 rows, cost")])
    );
    let merged = reading("merged.xlsx");
    // The header's rule takes the upper of its two rows, so the lower is a
    // row of text in two columns of numbers: said, where it can be mended.
    assert_eq!(
        lines(&merged),
        [
            "region has 1 merged block: only its first cell holds its value.",
            "sales is text: 1 of its 5 cells isn't a number (\"units\", cell B2). [Read it as numbers… → numbers]",
            "column2 is text: 1 of its 5 cells isn't a number (\"amount\", cell C2). [Read it as numbers… → numbers]",
        ]
    );
    assert_eq!(
        facts(&merged)[2..],
        pairs(&[
            ("Text, not all of one kind", "sales, column2"),
            ("Merged, first cell only", "region: 1 block"),
        ])
    );
    let blank = reading("blank-row.xlsx");
    assert_eq!(lines(&blank), ["4 blank rows are left out."]);
    assert_eq!(facts(&blank)[2..], pairs(&[("Blank rows left out", "4")]));
}

#[test]
fn a_column_of_formulas_with_no_result_is_the_notices() {
    let none = reading("no-result.xlsx");
    let said = "is empty: its 5 formulas were saved with no result. Open the workbook in a spreadsheet app, save it, then drop it here again.";
    assert_eq!(
        lines(&none),
        [
            format!("sum {said}"),
            "some: 1 formula was saved with no result, read as empty.".to_owned(),
        ]
    );
    assert_eq!(
        none.notice(),
        Some(Noticed::Unsaved(format!("\"sum\" {said}")))
    );
    assert_eq!(
        facts(&none)[2..],
        pairs(&[(
            "No saved result, read as empty",
            "sum: 5 formulas, some: 1 formula"
        )])
    );
}

#[test]
fn a_workbook_under_another_name_and_a_hidden_sheet_alone_are_said() {
    let mut named = reading("types.xlsx");
    named.file = "orders.CSV".into();
    assert_eq!(
        lines(&named)[1],
        "\"orders.CSV\" holds a workbook, whatever its name says, and is read as XLSX."
    );
    named.file = "Orders.XLSM".into();
    assert_eq!(lines(&named).len(), 1);
    let sheet = |name: &str, hidden: bool, cells: bool| Sheet {
        name: name.into(),
        hidden,
        chart: false,
        cells,
    };
    named.sheets = vec![sheet("Cover", false, false), sheet("Sheet1", true, true)];
    assert_eq!(
        lines(&named)[1],
        "This sheet is hidden in the workbook: no other has a cell to read."
    );
    // Chosen beside a visible one, it is the visitor's own choice.
    named.sheets[0].cells = true;
    assert_eq!(lines(&named).len(), 1);
    assert_eq!(named.sheet_said(), "Sheet1, 2 of 2");
    assert_eq!(named.opened_said(), "Opened the sheet \"Sheet1\", 2 of 2");
}

/// Nothing of the whole is said of a sheet not read to its end: its facts
/// are the sheet and the header's row, and where it stopped.
#[test]
fn a_sheet_read_in_part_says_what_its_start_knows() {
    let fake = duckdb();
    let mut said = module("mixed.xlsx", 4_096);
    said.truncate(3);
    said.push(Heard::Failed(Refused::Damaged));
    let told = told(said);
    let loaded = load(&fake, &told);
    assert_eq!(loaded.reading.totals, None);
    assert_eq!(lines(&loaded.reading), [] as [&str; 0]);
    assert_eq!(
        loaded.reading.facts(Some(120)).rows.last().unwrap().value,
        "The first 120 rows · stopped"
    );
    assert_eq!(loaded.reading.emptied("due", ColumnRead::Dates), None);
}

#[test]
fn the_editor_says_what_each_row_holds_and_what_a_reading_empties() {
    let mixed = reading("mixed.xlsx");
    let editor = mixed.editor(3, Some(140));
    assert_eq!(editor.title, "Read the sheet \"Sheet1\" with");
    assert_eq!(
        (editor.header, editor.listed, editor.last),
        (1, 70, Some(2001))
    );
    assert_eq!(editor.heads[0].text, "Row 1 holds: amount, due, note, seen");
    assert_eq!(editor.heads[1].row, 2);
    assert_eq!(
        editor.cost,
        "Reads the sheet again, about 0.1 s. Your 3 views stay."
    );
    assert_eq!(
        editor.anew,
        "Reads the sheet anew, about 0.1 s. This sheet's 3 views close; other sheets keep theirs."
    );
    assert_eq!(editor.loading_hint, "");
    let column = |name: &str| {
        editor
            .columns
            .iter()
            .find(|column| column.name == name)
            .unwrap()
    };
    assert_eq!(
        column("due").dates_hint,
        "1 of the 2,000 cells of \"due\" isn't a date and will be empty: \"TBD\"."
    );
    assert_eq!(column("due").numbers_hint, "\"due\" holds no numbers.");
    assert_eq!(
        column("seen").dates_hint,
        "Every cell of \"seen\" is a date."
    );
    assert_eq!(
        column("note").numbers_hint,
        "1,999 of the 2,000 cells of \"note\" aren't numbers and will be empty: \"note 2\", \"note 3\", \"note 4\", and 1,996 more."
    );
    // One view, and a read that took seconds.
    let slow = mixed.editor(1, Some(7_400));
    assert_eq!(slow.cost, "Reads the sheet again, about 7 s.");
    assert_eq!(slow.anew, "Reads the sheet anew, about 7 s.");
    assert_eq!(
        mixed.editor(1, Some(960)).cost,
        "Reads the sheet again, about 1 s."
    );
    assert_eq!(
        mixed.editor(1, Some(949)).cost,
        "Reads the sheet again, about 0.9 s."
    );
    assert_eq!(
        mixed.editor(1, Some(3)).cost,
        "Reads the sheet again, about 0.1 s."
    );
    assert_eq!(mixed.editor(0, None).cost, "Reads the sheet again.");
    // Still loading: the counts aren't known.
    let mut loading = mixed.clone();
    loading.totals = None;
    let editor = loading.editor(1, None);
    assert_eq!((editor.last, &*editor.columns[1].dates_hint), (None, ""));
    assert!(!editor.loading_hint.is_empty());
    // No header: none is its row.
    assert_eq!(reading("no-header.xlsx").editor(1, None).header, 0);
}

#[test]
fn how_a_sheet_is_asked_of_the_module() {
    assert_eq!(asked(&Corrections::default()), (-1, Vec::new()));
    let mut read = Corrections {
        header: Some(0),
        ..Corrections::default()
    };
    read.read_as_dates("due");
    read.read_as_text("id");
    read.read_as_numbers("zip");
    assert_eq!(
        asked(&read),
        (
            0,
            vec![("id", "text"), ("zip", "numbers"), ("due", "dates")]
        )
    );
    read.header = Some(12);
    assert_eq!(asked(&read).0, 12);
}

#[test]
fn a_header_row_that_names_nothing_is_refused_in_its_words() {
    let read = Corrections {
        header: Some(3),
        ..Corrections::default()
    };
    let fake = duckdb();
    let told = told(module_as("title.xlsx", tycho_xlsx::PIECE, &read));
    let host = Rows::new(&*fake, &told);
    let started = now(start(&host, 1, "title.xlsx", "Sheet1", Vec::new(), &read));
    let failed = started.map(drop).unwrap_err();
    assert_eq!(
        failed.to_string(),
        "title.xlsx: row 3 of the sheet \"Sheet1\" holds nothing, so it can't name the columns."
    );
    assert!(fake.sent.borrow().is_empty());
}

fn totals_of(kinds: &[(char, u32)]) -> ColumnTotals {
    let samples = kinds.iter().flat_map(|(kind, cells)| {
        (0..(*cells).min(3)).map(move |at| Sample {
            kind: *kind,
            text: format!("{kind}{at}"),
            cell: format!("A{}", at + 2),
        })
    });
    ColumnTotals {
        kinds: kinds.to_vec(),
        samples: samples.collect(),
        ..ColumnTotals::default()
    }
}

/// A column is mostly one kind where more than half its cells are and some
/// aren't; one with a number shown with zeros is text for that alone.
#[test]
fn what_a_column_mostly_is_and_how_many_cells_arent() {
    let mostly = |kinds: &[(char, u32)]| totals_of(kinds).mostly();
    assert_eq!(mostly(&[('i', 5), ('t', 2)]), Some((Mostly::Numbers, 2)));
    assert_eq!(
        mostly(&[('d', 3), ('s', 2), ('t', 1), ('e', 9)]),
        Some((Mostly::Dates, 1))
    );
    assert_eq!(mostly(&[('h', 2), ('t', 1)]), Some((Mostly::Times, 1)));
    // Half isn't most, and a column all of one kind has no stray.
    assert_eq!(mostly(&[('i', 2), ('t', 2)]), None);
    assert_eq!(mostly(&[('i', 3)]), None);
    assert_eq!(mostly(&[('i', 3), ('e', 2)]), None);
    assert_eq!(mostly(&[('i', 5), ('z', 1)]), None);
    assert_eq!(mostly(&[]), None);
}

/// Several strays are each quoted with their cells; past a few, counted.
#[test]
fn strays_are_quoted_with_their_cells_a_few_of_them() {
    let column = totals_of(&[('i', 9), ('t', 2), ('b', 3)]);
    let numbers = ColumnRead::Numbers;
    assert_eq!(
        quoted(column.strays(numbers), 5, true),
        "\"t0\", cell A2; \"t1\", cell A3; \"b0\", cell A2, and 2 more"
    );
    assert_eq!(
        quoted(column.strays(numbers), 5, false),
        "\"t0\", \"t1\", \"b0\", and 2 more"
    );
    let two = totals_of(&[('i', 9), ('t', 2)]);
    assert_eq!(
        quoted(two.strays(numbers), 2, true),
        "\"t0\", cell A2; \"t1\", cell A3"
    );
    // The same text twice is quoted once.
    let mut same = two.clone();
    same.samples[4].text = "t0".into();
    assert_eq!(quoted(same.strays(numbers), 2, false), "\"t0\"");
}

/// A column the visitor reads as text says nothing of what it mostly is,
/// and one that is only empty isn't taken for formulas with no result.
#[test]
fn what_the_visitor_chose_and_an_empty_column_are_not_said() {
    let mut asked = Corrections::default();
    asked.read_as_text("amount");
    let read = reading_as("mixed.xlsx", &asked);
    assert_eq!(
        lines(&read),
        [
            "due is text: 1 of its 2,000 cells isn't a date (\"TBD\", cell B1502). [Read it as dates… → as-dates]"
        ]
    );
    assert_eq!(
        facts(&read)[2..],
        pairs(&[
            ("Read as text by you", "amount"),
            ("Text, not all of one kind", "due"),
        ])
    );
    assert_eq!(read.infos().len(), read.columns.len());
    assert_eq!(read.infos()[1].data_type, "VARCHAR");
    // A column with a name and nothing under it.
    let mut empty = reading("types.xlsx");
    let totals = empty.totals.as_mut().unwrap();
    totals.columns[1] = ColumnTotals::default();
    assert!(lines(&empty).iter().all(|line| !line.contains("is empty")));
    assert_eq!(empty.notice(), None);
}

/// A read again says what each column read as numbers or as dates since
/// left empty, and the facts count several.
#[test]
fn a_read_again_says_what_it_emptied() {
    let mut asked = Corrections::default();
    asked.read_as_numbers("amount");
    asked.read_as_dates("due");
    asked.read_as_dates("seen");
    asked.read_as_dates("note");
    let read = reading_as("mixed.xlsx", &asked);
    assert_eq!(
        read.emptied_said(&Corrections::default()),
        [
            "\"amount\" as numbers: 1 cell isn't one (\"n/a\") and is empty.",
            "\"due\" as dates: 1 cell isn't one (\"TBD\") and is empty.",
            "\"seen\" as dates: every cell is one.",
            "\"note\" as dates: 1,999 cells aren't (\"note 2\", \"note 3\", \"note 4\", and 1,996 more) and are empty.",
        ]
    );
    // Only what this read changed.
    let mut before = Corrections::default();
    before.read_as_numbers("amount");
    before.read_as_numbers("due");
    assert_eq!(read.emptied_said(&before).len(), 3);
    assert_eq!(read.emptied_said(&asked), [] as [&str; 0]);
    assert_eq!(
        facts(&read)[3].1,
        "due · 1 cell empty (\"TBD\"), seen, note · 1,999 cells empty (\"note 2\", \"note 3\", \"note 4\", and 1,996 more)"
    );
}

#[test]
fn several_hidden_columns_are_named_a_few_of_them() {
    let mut hidden = reading("hidden.xlsx");
    let totals = hidden.totals.as_mut().unwrap();
    totals.hidden_columns = vec!["a".into(), "b".into()];
    assert_eq!(
        lines(&hidden)[1],
        "2 columns hidden in the workbook are shown: a, b."
    );
    let totals = hidden.totals.as_mut().unwrap();
    totals.hidden_columns = (0..5).map(|n| format!("c{n}")).collect();
    assert_eq!(
        lines(&hidden)[1],
        "5 columns hidden in the workbook are shown: c0, c1, c2, and 2 more."
    );
}
