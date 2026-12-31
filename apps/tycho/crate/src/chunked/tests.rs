//! The chunked load's cases: its tables, their pages, the sizer, the
//! limit, and the loop over a reader on a host of the test's own.

use std::sync::Arc;

use arrow::array::Int64Array;

use super::*;
use crate::chunked::testing::now;
use crate::read::testing::result;

#[test]
fn a_late_column_is_read_once_shown_and_null_in_the_tables_before_it() {
    // A JSON Lines file: `error` first appears in the second chunk and
    // `retry` in the third; `n` widens to decimals in the third, and
    // `error` to text in the fourth.
    let mut chunks = Chunks::new(OwnNames::of(&[ColumnInfo::new("n", "BIGINT")]));
    chunks.push(table(1, 0), 10);
    chunks.add_late(ColumnInfo::new("error", "VARCHAR"));
    chunks.push(table(1, 1), 10);
    chunks.add_late(ColumnInfo::new("retry", "BIGINT"));
    chunks.widen_to("n", "DOUBLE");
    chunks.push(table(1, 2), 10);
    chunks.widen("error");
    chunks.push(table(1, 3), 10);
    // While the file loads, a page reads none of them: a table that
    // holds them leaves them out.
    assert_eq!(
        chunks.page_sql(0..10),
        "SELECT * REPLACE (CAST(\"n\" AS DOUBLE) AS \"n\") FROM tycho_csv.f1.c0 \
         WHERE rowid >= 0 AND rowid < 10 ORDER BY rowid"
    );
    assert_eq!(
        chunks.page_sql(20..30),
        "SELECT * EXCLUDE (\"error\", \"retry\") REPLACE (CAST(\"n\" AS DOUBLE) AS \"n\") \
         FROM tycho_csv.f1.c2 WHERE rowid >= 0 AND rowid < 10 ORDER BY rowid"
    );
    assert_eq!(
        chunks.late(),
        &[
            ColumnInfo::new("error", "VARCHAR"),
            ColumnInfo::new("retry", "BIGINT")
        ]
    );
    // At the load's end, every one: last, NULL in the tables before it,
    // each cast where it widened.
    chunks.show_late();
    assert_eq!(
        chunks.page_sql(0..10),
        "SELECT * REPLACE (CAST(\"n\" AS DOUBLE) AS \"n\"), CAST(NULL AS VARCHAR) AS \"error\", \
         CAST(NULL AS BIGINT) AS \"retry\" FROM tycho_csv.f1.c0 \
         WHERE rowid >= 0 AND rowid < 10 ORDER BY rowid"
    );
    assert_eq!(
        chunks.page_sql(15..25),
        "SELECT * EXCLUDE (tycho_part, tycho_row) FROM (\
         SELECT 0 AS tycho_part, rowid AS tycho_row, * REPLACE (CAST(\"n\" AS DOUBLE) AS \"n\", \
         CAST(\"error\" AS VARCHAR) AS \"error\"), CAST(NULL AS BIGINT) AS \"retry\" FROM tycho_csv.f1.c1 \
         WHERE rowid >= 5 AND rowid < 10 \
         UNION ALL \
         SELECT 1 AS tycho_part, rowid AS tycho_row, * REPLACE (CAST(\"n\" AS DOUBLE) AS \"n\", \
         CAST(\"error\" AS VARCHAR) AS \"error\") FROM tycho_csv.f1.c2 \
         WHERE rowid >= 0 AND rowid < 5) ORDER BY tycho_part, tycho_row"
    );
    assert_eq!(
        chunks.numbered_sql(Some(5..12)),
        "SELECT 0 + rowid AS __seiza_row, * REPLACE (CAST(\"n\" AS DOUBLE) AS \"n\"), \
         CAST(NULL AS VARCHAR) AS \"error\", CAST(NULL AS BIGINT) AS \"retry\" \
         FROM tycho_csv.f1.c0 WHERE rowid >= 5 AND rowid < 10 \
         UNION ALL \
         SELECT 10 + rowid AS __seiza_row, * REPLACE (CAST(\"n\" AS DOUBLE) AS \"n\", \
         CAST(\"error\" AS VARCHAR) AS \"error\"), CAST(NULL AS BIGINT) AS \"retry\" \
         FROM tycho_csv.f1.c1 WHERE rowid >= 0 AND rowid < 2"
    );
}

#[test]
fn a_file_with_its_own_rowid_numbers_its_rows() {
    let column = |name: &str| ColumnInfo::new(name, "BIGINT");
    assert_eq!(OwnNames::of(&[column("a"), column("b")]).number(), None);
    let numbered = OwnNames::of(&[column("a"), column("RowID")]);
    assert_eq!(numbered.number(), Some(NUMBER_COLUMN));
    assert_eq!(
        crate::csv::create_sql("t", "f.csv", "o", numbered.number()),
        "CREATE TABLE t AS SELECT row_number() OVER () - 1 AS __tycho_row, * FROM read_csv('f.csv', o)"
    );
    assert_eq!(
        crate::csv::create_sql("t", "f.csv", "o", None),
        "CREATE TABLE t AS SELECT * FROM read_csv('f.csv', o)"
    );
    let mut chunks = Chunks::new(numbered);
    chunks.push(table(1, 0), 100);
    chunks.push(table(1, 1), 100);
    assert_eq!(
        chunks.page_sql(10..20),
        "SELECT * EXCLUDE (__tycho_row) FROM tycho_csv.f1.c0 WHERE __tycho_row >= 10 AND __tycho_row < 20 ORDER BY __tycho_row"
    );
    chunks.widen("pdes");
    let across = chunks.page_sql(90..110);
    assert!(across.contains(
        "SELECT 1 AS tycho_part, __tycho_row AS tycho_row, * EXCLUDE (__tycho_row) REPLACE (CAST(\"pdes\" AS VARCHAR) AS \"pdes\") \
         FROM tycho_csv.f1.c1 WHERE __tycho_row >= 0 AND __tycho_row < 10"
    ));
}

#[test]
fn a_files_columns_never_share_a_name_of_tychos_own() {
    // DuckDB matches names without regard to ASCII case: beside a
    // column named alike, it renames one (`__TYCHO_ROW_1`, read back
    // under a name the table doesn't know) and reads the other.
    let column = |name: &str| ColumnInfo::new(name, "BIGINT");
    let names = OwnNames::of(&[
        column("rowid"),
        column("__TYCHO_ROW"),
        column("__tycho_row_1"),
        column("Tycho_Part"),
        column("TYCHO_ROW"),
    ]);
    assert_eq!(names.number(), Some("__tycho_row_2"));
    assert_eq!(
        crate::csv::create_sql("t", "f.csv", "o", names.number()),
        "CREATE TABLE t AS SELECT row_number() OVER () - 1 AS __tycho_row_2, * FROM read_csv('f.csv', o)"
    );
    let mut chunks = Chunks::new(names);
    chunks.push(table(1, 0), 100);
    chunks.push(table(1, 1), 100);
    assert_eq!(
        chunks.page_sql(90..110),
        "SELECT * EXCLUDE (tycho_part_1, tycho_row_1) FROM (\
         SELECT 0 AS tycho_part_1, __tycho_row_2 AS tycho_row_1, * EXCLUDE (__tycho_row_2) \
         FROM tycho_csv.f1.c0 WHERE __tycho_row_2 >= 90 AND __tycho_row_2 < 100 UNION ALL \
         SELECT 1 AS tycho_part_1, __tycho_row_2 AS tycho_row_1, * EXCLUDE (__tycho_row_2) \
         FROM tycho_csv.f1.c1 WHERE __tycho_row_2 >= 0 AND __tycho_row_2 < 10) \
         ORDER BY tycho_part_1, tycho_row_1"
    );
    // A file with none of them reads as it always has.
    let plain = OwnNames::of(&[column("a")]);
    assert_eq!(
        (plain.row.as_str(), plain.part.as_str(), plain.at.as_str()),
        ("rowid", "tycho_part", "tycho_row")
    );
}

/// DuckDB-Wasm's words (2.0.1, its limit and its spill's cap lowered) as a
/// checkpoint ends its database, and of every statement over it since, each
/// before why: no room under the limit, or under the cap.
const ENDED_BY_CHECKPOINT: &str = "IO Error: Checkpoint failed for database \"tycho_csv\". The database has been invalidated. Original error: ";
const ENDED_SINCE: &str = "IO Error: Database \"tycho_csv\" has been invalidated because checkpointing failed. It is an in-memory database, so its data cannot be recovered. Original error: ";
const FULL: &str = "could not allocate block of size 256.0 KiB (511.7 MiB/512.0 MiB used)\nDatabase is launched in in-memory mode and no temporary directory is specified.\nUnused blocks cannot be offloaded to disk.";
const CAP_FULL: &str = "failed to offload data block of size 256.0 KiB (255.8 MiB/256.0 MiB used).\nThis limit was set by the 'max_temp_directory_size' setting.\nBy default, this setting utilizes the available disk space on the drive where the 'temp_directory' is located.";

/// Each as DuckDB said it: DuckDB-Wasm the commit's and those of a database
/// that ended, the rest native, its memory limit lowered.
#[test]
fn memory_running_out_is_told_in_each_way_duckdb_says_it() {
    let advice =
        "\nDatabase is launched in in-memory mode and no temporary directory is specified.";
    let block = "could not allocate block of size 256.0 KiB (11.8 MiB/12.0 MiB used)";
    for said in [
        format!("Out of Memory Error: {block}{advice}"),
        format!("TransactionContext Error: Failed to commit: {block}{advice}"),
        format!("FATAL Error: Failed to create checkpoint because of error: {block}{advice}"),
        format!(
            "FATAL Error: Failed: database has been invalidated because of a previous fatal error. The database must be restarted prior to being used again.\nOriginal error: \"Failed to create checkpoint because of error: {block}{advice}\""
        ),
        format!("{STOPPED}9,000: Out of Memory Error: {block}. The rows before it are shown."),
        NOT_HELD.to_owned(),
        format!("{ENDED_BY_CHECKPOINT}{FULL}"),
        format!("{ENDED_BY_CHECKPOINT}{CAP_FULL}"),
        format!("{ENDED_SINCE}{FULL}"),
        format!("{ENDED_SINCE}{CAP_FULL}"),
        format!("Out of Memory Error: {CAP_FULL}"),
        lost_note(9_000, &format!("{ENDED_SINCE}{FULL}")),
    ] {
        assert!(out_of_memory(&said), "{said}");
    }
    // The file's own words, and an error of those classes that isn't
    // memory's.
    for said in [
        "Expected Number of Columns: 2 Found: 1, in the line \"Out of Memory Error: could not allocate block\"",
        "Invalid Input Error: JSON transform error in line 1: Object {\"a\":\"could not allocate block\"} has duplicate key \"a\"",
        "Stopped reading after row 9,000: a line after it holds the key \"Out of Memory Error\" twice. The rows before it are shown.",
        "TransactionContext Error: Cannot CHECKPOINT: there are other write transactions active",
        "IO Error: No files found that match the pattern \"could not allocate block\"",
        "IO Error: Database \"tycho_csv\" has been invalidated because checkpointing failed. Original error: a disk's",
    ] {
        assert!(!out_of_memory(said), "{said}");
    }
}

/// Both halves of DuckDB's sentence, or the database is still there: an
/// error that shares its opening, or only quotes its end, isn't one.
#[test]
fn a_database_has_ended_only_where_duckdb_says_the_whole_of_it() {
    for said in [ENDED_BY_CHECKPOINT, ENDED_SINCE] {
        assert!(ended_database(said), "{said}");
    }
    for said in [
        "IO Error: Checkpoint failed for database \"tycho_csv\". Try again",
        "IO Error: Database \"tycho_csv\" is attached in read-only mode",
        "Binder Error: no column \"The database has been invalidated\"",
        "Binder Error: no column \"has been invalidated because checkpointing failed\"",
    ] {
        assert!(!ended_database(said), "{said}");
    }
}

#[test]
fn a_load_stops_at_its_limit_and_says_which() {
    assert_eq!(check_held(0), Ok(()));
    assert_eq!(check_held(LOAD_LIMIT - 1), Ok(()));
    assert_eq!(
        check_held(LOAD_LIMIT).unwrap_err(),
        "the rows so far take 2.0 GiB of DuckDB's memory, Tycho's limit for a file it reads in"
    );
}

#[test]
fn sizer_aims_at_the_target_and_stays_in_bounds() {
    let mut sizer = Sizer::new();
    assert_eq!(sizer.next(), Sizer::FIRST);
    // 1 MiB in 10 ms: 200 ms would hold 20 MiB. Halfway (geometrically),
    // then capped.
    sizer.record(1 << 20, 10.0);
    assert_eq!(
        sizer.next(),
        (((1u64 << 20) as f64 * (20u64 << 20) as f64).sqrt() as u64).min(Sizer::MAX)
    );
    for _ in 0..10 {
        sizer.record(sizer.next(), 10.0);
    }
    assert_eq!(sizer.next(), Sizer::MAX);
    // Very slow chunks (throttled CPU): down to the floor, not below.
    for _ in 0..20 {
        sizer.record(sizer.next(), 5_000.0);
    }
    // 1 MiB, written out: the floor itself is held, not only that the
    // sizer stops at it.
    assert_eq!(sizer.next(), 1_048_576);
}

#[test]
fn no_chunk_table_is_an_empty_load() {
    let mut chunks = Chunks::new(OwnNames::of(&[ColumnInfo::new("n", "BIGINT")]));
    assert!(chunks.is_empty());
    chunks.push(table(1, 0), 10);
    assert!(!chunks.is_empty());
}

fn chunks() -> Chunks {
    let mut chunks = Chunks::new(OwnNames::of(&[]));
    chunks.push(table(1, 0), 100);
    chunks.push(table(1, 1), 0);
    chunks.push(table(1, 2), 50);
    chunks
}

#[test]
fn the_files_rows_numbered_across_its_chunks() {
    let mut chunks = chunks();
    // Every row: each chunk, numbered from its first.
    assert_eq!(
        chunks.numbered_sql(None),
        "SELECT 0 + rowid AS __seiza_row, * FROM tycho_csv.f1.c0 UNION ALL \
         SELECT 100 + rowid AS __seiza_row, * FROM tycho_csv.f1.c1 UNION ALL \
         SELECT 100 + rowid AS __seiza_row, * FROM tycho_csv.f1.c2"
    );
    // A range reads only its chunks, by their own row numbers.
    assert_eq!(
        chunks.numbered_sql(Some(90..120)),
        "SELECT 0 + rowid AS __seiza_row, * FROM tycho_csv.f1.c0 WHERE rowid >= 90 AND rowid < 100 UNION ALL \
         SELECT 100 + rowid AS __seiza_row, * FROM tycho_csv.f1.c2 WHERE rowid >= 0 AND rowid < 20"
    );
    // An empty range keeps the columns.
    assert_eq!(
        chunks.numbered_sql(Some(0..0)),
        "SELECT 0::BIGINT AS __seiza_row, * FROM tycho_csv.f1.c0 LIMIT 0"
    );
    // A widened column is cast in every chunk.
    chunks.widen("pdes");
    assert!(chunks.numbered_sql(Some(0..1)).contains(
        "SELECT 0 + rowid AS __seiza_row, * REPLACE (CAST(\"pdes\" AS VARCHAR) AS \"pdes\") FROM tycho_csv.f1.c0"
    ));
    // Loading until it's finished: then it can be sorted and filtered.
    assert!(chunks.loading());
    chunks.finish();
    assert!(!chunks.loading());
}

#[test]
fn many_chunks_read_as_a_balanced_union() {
    // The 1 GB CSV's 131 chunk tables: a chain of them ran out of stack
    // in WebKit, so they nest, each still once and in order.
    let mut chunks = Chunks::new(OwnNames::of(&[]));
    for k in 0..131 {
        chunks.push(table(1, k), 10);
    }
    let sql = chunks.numbered_sql(None);
    assert!(sql.contains(" UNION ALL SELECT * FROM ("), "{sql}");
    let starts: Vec<u64> = sql
        .match_indices(" + rowid AS __seiza_row")
        .map(|(at, _)| sql[..at].rsplit(' ').next().unwrap().parse().unwrap())
        .collect();
    assert_eq!(starts, (0..131).map(|k| k * 10).collect::<Vec<_>>());
    // A range of a few chunks stays a chain.
    assert!(!chunks.numbered_sql(Some(5..25)).contains('('));
}

#[test]
fn a_page_inside_one_chunk() {
    let chunks = chunks();
    assert_eq!((chunks.rows(), chunks.len()), (150, 3));
    assert_eq!(
        chunks.page_sql(10..20),
        "SELECT * FROM tycho_csv.f1.c0 WHERE rowid >= 10 AND rowid < 20 ORDER BY rowid"
    );
    assert_eq!(
        chunks.page_sql(120..150),
        "SELECT * FROM tycho_csv.f1.c2 WHERE rowid >= 20 AND rowid < 50 ORDER BY rowid"
    );
}

#[test]
fn a_page_across_chunks_skips_empty_ones() {
    let mut chunks = chunks();
    chunks.widen("pdes");
    chunks.widen("pdes");
    assert_eq!(
        chunks.page_sql(90..110),
        "SELECT * EXCLUDE (tycho_part, tycho_row) FROM (\
         SELECT 0 AS tycho_part, rowid AS tycho_row, * REPLACE (CAST(\"pdes\" AS VARCHAR) AS \"pdes\") \
         FROM tycho_csv.f1.c0 WHERE rowid >= 90 AND rowid < 100 UNION ALL \
         SELECT 1 AS tycho_part, rowid AS tycho_row, * REPLACE (CAST(\"pdes\" AS VARCHAR) AS \"pdes\") \
         FROM tycho_csv.f1.c2 WHERE rowid >= 0 AND rowid < 10) ORDER BY tycho_part, tycho_row"
    );
}

#[test]
fn a_page_past_the_end_reads_nothing() {
    assert_eq!(
        chunks().page_sql(150..160),
        "SELECT * FROM tycho_csv.f1.c0 LIMIT 0"
    );
    assert_eq!(
        Chunks::new(OwnNames::of(&[])).page_sql(0..10),
        "SELECT NULL LIMIT 0"
    );
}

#[test]
fn created_rows_reads_the_count() {
    let answer = result(vec![("Count", Arc::new(Int64Array::from(vec![7792])))]);
    assert_eq!(created_rows(&answer), Ok(7792));
}

#[test]
fn names() {
    assert_eq!(table(3, 12), "tycho_csv.f3.c12");
    assert_eq!(schema_sql(3), "CREATE SCHEMA IF NOT EXISTS tycho_csv.f3");
    assert_eq!(drop_sql(3), "DROP SCHEMA IF EXISTS tycho_csv.f3 CASCADE");
}

#[test]
fn a_chunk_taken_adds_its_late_columns_then_widens_then_grows() {
    let chunk = |index: u64, late: Vec<ColumnInfo>, widened: &[&str]| Chunk {
        table: table(1, index),
        rows: 10,
        bytes_read: 0.0,
        last: false,
        ms: 0.0,
        widened: widened
            .iter()
            .map(|column| Widening {
                column: (*column).into(),
                data_type: "VARCHAR".into(),
                why: crate::read::Why::Value,
                respell: None,
            })
            .collect(),
        late,
        memory: 7,
    };
    let mut chunks = Chunks::new(OwnNames::of(&[ColumnInfo::new("n", "BIGINT")]));
    // A first chunk's widened column is its type from the start: nothing
    // before it to cast.
    chunks.take(&chunk(0, Vec::new(), &["n"]));
    assert_eq!(
        chunks.page_sql(0..10),
        "SELECT * FROM tycho_csv.f1.c0 WHERE rowid >= 0 AND rowid < 10 ORDER BY rowid"
    );
    // A late column widened in the chunk that found it.
    chunks.take(&chunk(
        1,
        vec![ColumnInfo::new("error", "BIGINT")],
        &["error"],
    ));
    assert_eq!((chunks.rows(), chunks.memory()), (20, 7));
    assert_eq!(chunks.late(), &[ColumnInfo::new("error", "VARCHAR")]);
    // Shown at the load's end: NULL of its type now in the table before
    // it, cast in the table that holds it.
    chunks.finish();
    assert_eq!(
        chunks.page_sql(0..10),
        "SELECT *, CAST(NULL AS VARCHAR) AS \"error\" \
         FROM tycho_csv.f1.c0 WHERE rowid >= 0 AND rowid < 10 ORDER BY rowid"
    );
    assert_eq!(
        chunks.page_sql(10..20),
        "SELECT * REPLACE (CAST(\"error\" AS VARCHAR) AS \"error\") \
         FROM tycho_csv.f1.c1 WHERE rowid >= 0 AND rowid < 10 ORDER BY rowid"
    );
}

/// How a load ended by itself, in the notice and the log (Gzip 2 to 4).
#[test]
fn a_loads_end_is_said_in_the_notice_and_the_log() {
    let said = |notice: &str, head: &str, reply: &str| EndSaid {
        notice: notice.into(),
        head: head.into(),
        reply: reply.into(),
    };
    let head = "Stopped reading after row 22,140";
    let cut = |damage| stop_said(Cut::Damaged(damage).stopped(22_140));
    assert_eq!(
        cut(Damage::CutShort),
        said(
            "Stopped reading after row 22,140: the compressed file ends early. It may not have been downloaded whole.",
            head,
            "The compressed file ends early. It may not have been downloaded whole.",
        )
    );
    assert_eq!(
        cut(Damage::NotGzip).reply,
        "The file goes on with bytes that aren't gzip. Rows may be missing."
    );
    // An unzipped file's stops too, a colon of their own in why.
    let full = check_held(LOAD_LIMIT).unwrap_err();
    for (note, reply) in [
        (
            crate::csv::stopped_words(22_140, &full),
            "The rows so far take 2.0 GiB of DuckDB's memory, Tycho's limit for a file it reads in. The rows before it are shown.",
        ),
        (
            crate::jsonl::stopped_words(22_140, "a line after it isn't JSON", None),
            "A line after it isn't JSON. The rows before it are shown.",
        ),
    ] {
        assert_eq!(stop_said(note.clone()), said(&note, head, reply));
    }

    let checksum = "The file's checksum doesn't match";
    assert_eq!(
        wrong_checksum_said(48_200),
        said(
            "Read all 48,200 rows, but the file's checksum doesn't match its contents. Some of these rows may be wrong.",
            checksum,
            "All 48,200 rows were read. Some of them may be wrong.",
        )
    );
    assert_eq!(
        wrong_checksum_said(1),
        said(
            "Read its 1 row, but the file's checksum doesn't match its contents. That row may be wrong.",
            checksum,
            "Its 1 row was read. It may be wrong.",
        )
    );
    assert_eq!(
        wrong_checksum_said(0),
        said(
            "Read the whole file, but the file's checksum doesn't match its contents.",
            checksum,
            "It was read whole, and has no rows.",
        )
    );
}

/// A compressed file's unzipped size among its facts (Gzip 5 and 6): after
/// what a JSON Lines file is read as, before a CSV's dialect.
#[test]
fn a_compressed_files_size_is_a_fact_once_its_load_ends() {
    use crate::read::{Fact, Facts, READ_AS};

    let unzipped = Unzipped {
        bytes: 212.0 * 1024.0 * 1024.0,
        zeros: false,
    };
    let labels = |first: &str| -> Vec<String> {
        let fact = |label: &str| Fact {
            label: label.into(),
            value: String::new(),
        };
        let facts = Facts {
            rows: vec![fact(first), fact("Read")],
            foot: String::new(),
        };
        let facts = facts.with_compressed(unzipped.fact(false));
        facts.rows.into_iter().map(|fact| fact.label).collect()
    };
    assert_eq!(labels(READ_AS), [READ_AS, "Compressed with gzip", "Read"]);
    assert_eq!(
        labels("Delimiter"),
        ["Compressed with gzip", "Delimiter", "Read"]
    );
    assert_eq!(unzipped.fact(false).value, "222 MB unzipped");
    assert_eq!(
        unzipped.fact(true).value,
        "222 MB unzipped before it stopped"
    );
}

/// A sample's windows: each read from the tables it falls in, by their own
/// row numbers.
#[test]
fn a_samples_windows_are_read_from_their_chunks() {
    let mut chunks = Chunks::new(OwnNames::of(&[ColumnInfo::new("n", "BIGINT")]));
    chunks.push(table(1, 0), 100);
    chunks.push(table(1, 1), 100);
    let sql = chunks.windows_sql(vec![10..20, 95..105]);
    assert_eq!(sql.matches("SELECT 0 + rowid").count(), 2, "{sql}");
    assert_eq!(sql.matches("SELECT 100 + rowid").count(), 1, "{sql}");
    for range in [
        "rowid >= 10 AND rowid < 20",
        "rowid >= 95 AND rowid < 100",
        "rowid >= 0 AND rowid < 5",
    ] {
        assert!(sql.contains(range), "{range}: {sql}");
    }
}

/// A format that checkpoints none of its chunks itself: what's sent is the
/// load's own.
struct Plain;

impl Reader for Plain {
    type Scan = crate::jsonl::LineScan;

    fn scan(&self) -> Self::Scan {
        crate::jsonl::LineScan
    }

    fn chunk_file(&self, open: u64, index: u64) -> String {
        format!("tycho/file-{open}-{index}")
    }

    fn columns(&self) -> Vec<ColumnInfo> {
        vec![ColumnInfo::new("a", "BIGINT")]
    }

    async fn create<H: Host>(
        &mut self,
        host: &H,
        chunk: Making<'_>,
    ) -> Result<Created, EngineError> {
        host.query(&format!("CREATE TABLE {}", chunk.table)).await?;
        Ok(Created {
            rows: 1,
            ..Created::default()
        })
    }

    async fn after<H: Host>(&mut self, _host: &H, _made: Made) -> Result<(), EngineError> {
        Ok(())
    }
}

#[test]
fn a_loads_end_checkpoints_its_tables_however_it_ends() {
    use super::testing::{Fake, created, memory, nothing};

    const MEMORY: &str = "Out of Memory Error: could not allocate block of size 256.0 KiB";
    const MISREAD: &str = "Invalid Input Error: a value";
    // Two chunks: the first a line, the second the rest. `second` answers
    // the second's `CREATE`, `held` DuckDB's memory after it.
    let run = |second: Result<(), &'static str>, held: u64, settled: bool| {
        let mut made = 0;
        let fake = Fake::new(
            b"{\"a\":1}\n{\"a\":2}\n".to_vec(),
            Box::new(move |sql| {
                if sql.starts_with("CREATE") {
                    made += 1;
                    match second {
                        Err(why) if made == 2 => Err(EngineError::Engine(why.into())),
                        _ => Ok(created(1)),
                    }
                } else if sql == HELD_SQL {
                    Ok(memory(if made == 2 { held as i64 } else { 0 }))
                } else {
                    Ok(nothing())
                }
            }),
        );
        let first = First {
            start: 0.0,
            end: ChunkEnd::At {
                at: 8.0,
                last: false,
            },
            file: "tycho/file-1-0".into(),
        };
        let mut ingest = Ingest::new(&fake, Plain, 1, first);
        assert!(now(ingest.next()).unwrap().is_ok());
        assert!(fake.sent_starting("CHECKPOINT").is_empty(), "not mid-load");
        if settled {
            now(ingest.settle()).unwrap();
        } else {
            while let Some(Ok(_)) = now(ingest.next()) {}
        }
        fake.sent_starting("CHECKPOINT")
    };
    let once = [CHECKPOINT_SQL];
    assert_eq!(run(Ok(()), 0, false), once, "read whole");
    // Compacted before it's believed full, and settled after.
    assert_eq!(
        run(Ok(()), LOAD_LIMIT + 1, false),
        [CHECKPOINT_SQL, CHECKPOINT_SQL],
        "at its limit"
    );
    assert_eq!(run(Err(MISREAD), 0, false), once, "a chunk refused");
    assert_eq!(run(Ok(()), 0, true), once, "the visitor's Stop");
    // A checkpoint that fails for memory ends the database.
    assert!(run(Err(MEMORY), 0, false).is_empty(), "DuckDB's memory out");
    // The browser's memory out is no fault of DuckDB's.
    assert_eq!(run(Err(NOT_HELD), 0, false), once, "the browser's");
}

/// How a load of one chunk went ([`one_chunk`]).
struct OneChunk {
    /// What its chunk and its end answer.
    chunk: Result<Chunk, EngineError>,
    end: Option<Result<Chunk, EngineError>>,
    /// What the load then says DuckDB holds.
    held: u64,
    /// The checkpoints sent.
    sent: usize,
}

/// A load of one chunk, its `CREATE` answering `rows` rows, DuckDB holding
/// `before` until a checkpoint, answered with `checkpoint`, and `after`
/// once one is taken.
fn one_chunk(
    bytes: usize,
    rows: i64,
    (before, after): (u64, u64),
    checkpoint: Result<(), EngineError>,
) -> OneChunk {
    use super::testing::{Fake, created, memory, nothing};

    let mut held = before;
    let fake = Fake::new(
        vec![b'\n'; bytes],
        Box::new(move |sql| {
            if sql.starts_with("CREATE") {
                return Ok(created(rows));
            }
            if sql == CHECKPOINT_SQL {
                checkpoint.clone()?;
                held = after;
            }
            Ok(if sql == HELD_SQL {
                memory(held as i64)
            } else {
                nothing()
            })
        }),
    );
    let first = First {
        start: 0.0,
        end: ChunkEnd::At {
            at: bytes as f64,
            last: true,
        },
        file: "tycho/file-1-0".into(),
    };
    let mut ingest = Ingest::new(&fake, Counted(rows as u64), 1, first);
    let chunk = now(ingest.next()).unwrap();
    let end = chunk.is_ok().then(|| now(ingest.next())).flatten();
    OneChunk {
        chunk,
        end,
        held: ingest.held(),
        sent: fake.sent_starting("CHECKPOINT").len(),
    }
}

/// [`Plain`], each chunk of so many rows.
struct Counted(u64);

impl Reader for Counted {
    type Scan = crate::jsonl::LineScan;

    fn scan(&self) -> Self::Scan {
        crate::jsonl::LineScan
    }

    fn chunk_file(&self, open: u64, index: u64) -> String {
        Plain.chunk_file(open, index)
    }

    fn columns(&self) -> Vec<ColumnInfo> {
        Plain.columns()
    }

    async fn create<H: Host>(
        &mut self,
        host: &H,
        chunk: Making<'_>,
    ) -> Result<Created, EngineError> {
        let created = Plain.create(host, chunk).await?;
        Ok(Created {
            rows: self.0,
            ..created
        })
    }

    async fn after<H: Host>(&mut self, _host: &H, _made: Made) -> Result<(), EngineError> {
        Ok(())
    }
}

#[test]
fn a_load_ends_with_the_memory_its_settled_tables_hold() {
    let load = one_chunk(10, 1, (900, 600), Ok(()));
    assert_eq!(load.chunk.unwrap().memory, 900);
    assert_eq!((load.end, load.held), (None, 600));
}

#[test]
fn a_last_checkpoint_that_ends_the_database_is_the_loads_end() {
    let run = |error: EngineError| one_chunk(10, 1, (900, 600), Err(error)).end;
    let engine = |message: &str| EngineError::Engine(message.into());
    let lost = |why: &str| {
        Some(Err(engine(&format!(
            "Stopped reading after row 1: {why}, and none of them are kept."
        ))))
    };
    for full in [
        format!("{ENDED_BY_CHECKPOINT}{FULL}"),
        format!("{ENDED_BY_CHECKPOINT}{CAP_FULL}"),
        format!("{ENDED_SINCE}{FULL}"),
        "FATAL Error: Failed to create checkpoint because of error: Out of Memory Error: failed"
            .into(),
    ] {
        assert_eq!(run(engine(&full)), lost(LOST), "{full}");
    }
    // Ended for another cause: DuckDB's first line.
    assert_eq!(
        run(engine("FATAL Error: a bug.\nmore")),
        lost("FATAL Error: a bug")
    );
    let stopped = EngineError::Stopped("terminated".into());
    assert_eq!(run(stopped.clone()), Some(Err(stopped)));
    // Any other leaves the tables as they were, uncompressed.
    for error in [
        engine("TransactionContext Error: Cannot CHECKPOINT: there are other write transactions"),
        EngineError::Cancelled,
    ] {
        assert_eq!(run(error), None);
    }
}

/// A chunk of blank lines, however large and however much DuckDB holds.
#[test]
fn a_chunk_of_no_rows_is_only_that() {
    let load = one_chunk(5000, 0, (LOAD_LIMIT - 1, 1), Ok(()));
    assert_eq!(load.chunk.unwrap().rows, 0);
    assert_eq!((load.end, load.sent), (None, 1));
}

/// The compaction at the limit ends the database: the chunk's own `CREATE`
/// was taken, and it is no chunk of the file's.
#[test]
fn a_compaction_at_the_limit_that_ends_the_database_ends_the_load() {
    let error = EngineError::Engine(format!("{ENDED_BY_CHECKPOINT}{FULL}"));
    let load = one_chunk(10, 1, (LOAD_LIMIT, 1), Err(error.clone()));
    // Its first chunk's: the open's failure, in DuckDB's words.
    assert_eq!((load.chunk, load.sent), (Err(error), 1));
}

/// A database that ends in the middle of a load, its checkpoint's error
/// dropped there: heard at the next chunk's `CREATE`, or, with none after
/// it, at the load's last checkpoint. Its rows aren't said to be kept.
#[test]
fn a_database_ended_mid_load_is_heard_and_its_rows_not_said_to_be_kept() {
    use super::testing::{Fake, created, memory, nothing};

    for (full, creates) in [(FULL, 1), (CAP_FULL, 1), (FULL, 2)] {
        let mut made = 0;
        let fake = Fake::new(
            b"{\"a\":1}\n{\"a\":2}\n".to_vec(),
            Box::new(move |sql| {
                let ended = made == creates;
                if sql.starts_with("CREATE") && !ended {
                    made += 1;
                    return Ok(created(1));
                }
                if sql.starts_with("CREATE") || sql == CHECKPOINT_SQL {
                    return Err(EngineError::Engine(format!("{ENDED_SINCE}{full}")));
                }
                Ok(if sql == HELD_SQL {
                    memory(0)
                } else {
                    nothing()
                })
            }),
        );
        let first = First {
            start: 0.0,
            end: ChunkEnd::At {
                at: 8.0,
                last: false,
            },
            file: "tycho/file-1-0".into(),
        };
        let mut ingest = Ingest::new(&fake, Plain, 1, first);
        for _ in 0..creates {
            assert!(now(ingest.next()).unwrap().is_ok());
        }
        let error = now(ingest.next()).unwrap().unwrap_err();
        let note = format!(
            "Stopped reading after row {creates}: DuckDB ran out of memory storing the rows, and none of them are kept."
        );
        assert_eq!(error.to_string(), note);
        // Said whole by either format, and in the log.
        assert_eq!(crate::csv::stopped_words(creates, &note), note);
        assert_eq!(crate::jsonl::stopped_note(creates, &note), note);
        assert_eq!(
            stop_said(note).reply,
            "DuckDB ran out of memory storing the rows, and none of them are kept."
        );
        assert_eq!(ingest.early(&error), Early::Full);
        assert_eq!(ingest.met_end(), None);
        // Nothing is compacted in a database that is gone.
        let sent = usize::from(creates == 2);
        assert_eq!(fake.sent_starting("CHECKPOINT").len(), sent);
    }
}

/// Chunks not compressed yet are over the limit and fit once they are: the
/// load goes on.
#[test]
fn a_load_at_its_limit_is_compacted_before_it_is_stopped() {
    use super::testing::{Fake, created, memory, nothing};

    for (compressed, whole) in [(1, true), (LOAD_LIMIT, false)] {
        let mut held = LOAD_LIMIT;
        let fake = Fake::new(
            b"{\"a\":1}\n".to_vec(),
            Box::new(move |sql| {
                if sql.starts_with("CREATE") {
                    return Ok(created(1));
                }
                if sql == CHECKPOINT_SQL {
                    held = compressed;
                }
                Ok(if sql == HELD_SQL {
                    memory(held as i64)
                } else {
                    nothing()
                })
            }),
        );
        let first = First {
            start: 0.0,
            end: ChunkEnd::At {
                at: 8.0,
                last: true,
            },
            file: "tycho/file-1-0".into(),
        };
        let mut ingest = Ingest::new(&fake, Plain, 1, first);
        let chunk = now(ingest.next()).unwrap();
        assert_eq!(chunk.is_ok(), whole, "{compressed}");
        // Its first chunk never in, there's nothing to settle.
        assert_eq!(fake.sent_starting("CHECKPOINT").len(), 1, "{compressed}");
        if let Ok(chunk) = chunk {
            assert_eq!(chunk.memory, compressed);
        }
    }
}

#[test]
fn a_checkpoint_refused_is_tried_again_and_the_load_goes_on_if_it_stays_refused() {
    const REFUSED: &str =
        "TransactionContext Error: Cannot CHECKPOINT: there are other write transactions active";
    let run = |answers: Vec<Result<(), EngineError>>| {
        let mut answers = answers.into_iter();
        let mut sent = Vec::new();
        let taken = now(checkpoint(|sql| {
            sent.push(sql);
            std::future::ready(answers.next().unwrap())
        }));
        (taken, sent.len())
    };
    assert_eq!(run(vec![Ok(())]), (Ok(()), 1));
    assert_eq!(
        run(vec![Err(EngineError::Engine(REFUSED.into())), Ok(())]),
        (Ok(()), 2)
    );
    // Refused every time: given up after three, and the load goes on.
    assert_eq!(
        run(vec![
            Err(EngineError::Engine(REFUSED.into())),
            Err(EngineError::Engine(REFUSED.into())),
            Err(EngineError::Engine(REFUSED.into())),
        ]),
        (Err(EngineError::Engine(REFUSED.into())), CHECKPOINT_TRIES)
    );
    // Any other answer is the last.
    assert_eq!(
        run(vec![Err(EngineError::Cancelled)]),
        (Err(EngineError::Cancelled), 1)
    );
    assert_eq!(
        run(vec![Err(EngineError::Engine("Out of Memory Error".into()))]),
        (Err(EngineError::Engine("Out of Memory Error".into())), 1)
    );
    assert_eq!(CHECKPOINT_SQL, "CHECKPOINT tycho_csv");
}

/// Every name the tables' SQL gives a column of its own, a sheet's errors
/// among them.
#[test]
fn the_names_no_late_column_may_take() {
    let columns = [ColumnInfo::new("a", "BIGINT")];
    let plain = OwnNames::of(&columns);
    assert!(plain.names().eq([ROWID, "tycho_part", "tycho_row"]));
    let sheets = OwnNames::with_errors(&columns);
    assert!(
        sheets
            .names()
            .eq([ROWID, "tycho_part", "tycho_row", ERRORS_COLUMN])
    );
}

/// A file read to its end isn't cut, its checksum right or wrong.
#[test]
fn only_a_file_ended_before_its_end_is_cut() {
    assert!(!Ended::Whole.is_cut() && !Ended::WrongChecksum.is_cut());
    assert!(Ended::Cut(Cut::TooLarge).is_cut());
}

/// A scan whose answers are the test's own, in order, each ask of it kept:
/// where a chunk starts and the size aimed at.
#[derive(Clone, Default)]
struct Scripted {
    answers: std::rc::Rc<std::cell::RefCell<Vec<Result<ChunkEnd, EngineError>>>>,
    asked: std::rc::Rc<std::cell::RefCell<Vec<(f64, f64)>>>,
}

impl Scan for Scripted {
    const RECORD: &'static str = "a line";

    async fn end<H: Host>(
        &self,
        _host: &H,
        start: f64,
        target: f64,
    ) -> Result<ChunkEnd, EngineError> {
        self.asked.borrow_mut().push((start, target));
        self.answers.borrow_mut().remove(0)
    }
}

/// [`Plain`] over a [`Scripted`] scan, each chunk taking 200 ms, the time
/// the sizer aims at.
struct Timed(Scripted);

impl Reader for Timed {
    type Scan = Scripted;

    fn scan(&self) -> Self::Scan {
        self.0.clone()
    }

    fn chunk_file(&self, open: u64, index: u64) -> String {
        Plain.chunk_file(open, index)
    }

    fn columns(&self) -> Vec<ColumnInfo> {
        Plain.columns()
    }

    async fn create<H: Host>(
        &mut self,
        host: &H,
        chunk: Making<'_>,
    ) -> Result<Created, EngineError> {
        let created = Plain.create(host, chunk).await?;
        Ok(Created {
            ms: 200.0,
            ..created
        })
    }

    async fn after<H: Host>(&mut self, _host: &H, _made: Made) -> Result<(), EngineError> {
        Ok(())
    }
}

/// The next chunk is aimed at by what the last one's bytes took, a scan
/// that failed beside a chunk's read is made again from the same start, and
/// one that then finds no whole record left ends the load with no chunk
/// made of nothing.
#[test]
fn a_failed_scan_is_made_again_and_a_file_with_nothing_left_ends_there() {
    use super::testing::{Fake, created, memory, nothing};

    let at = |at: f64, last: bool| Ok(ChunkEnd::At { at, last });
    let scan = Scripted::default();
    *scan.answers.borrow_mut() = vec![
        // Beside the first chunk's read: the second ends at 8 MiB.
        at(8_388_608.0, false),
        // Beside the second's: the scan fails.
        Err(EngineError::Engine("the browser couldn't read it".into())),
        // Made again: no whole record follows.
        at(8_388_608.0, true),
    ];
    let fake = Fake::new(
        vec![b'\n'; 8 << 20],
        Box::new(|sql| {
            Ok(if sql.starts_with("CREATE") {
                created(1)
            } else if sql == HELD_SQL {
                memory(0)
            } else {
                nothing()
            })
        }),
    );
    let first = First {
        start: 0.0,
        end: ChunkEnd::At {
            at: 4_194_304.0,
            last: false,
        },
        file: "tycho/file-1-0".into(),
    };
    let mut ingest = Ingest::new(&fake, Timed(scan.clone()), 1, first);
    assert_eq!(ingest.size(), 8_388_608.0);
    assert_eq!(ingest.unzipped(), None);
    assert!(!now(ingest.next()).unwrap().unwrap().last);
    assert!(!now(ingest.next()).unwrap().unwrap().last);
    assert_eq!(now(ingest.next()), None);
    // 4 MiB in 200 ms after a first aim of 1 MiB: 2 MiB next, the
    // geometric mean. Then 4 MiB in 200 ms again: 2 MiB times the square
    // root of 2, 2,965,820 bytes, past the second chunk's end at 8,388,608.
    assert_eq!(
        *scan.asked.borrow(),
        [
            (4_194_304.0, 5_242_880.0),
            (8_388_608.0, 10_485_760.0),
            (8_388_608.0, 11_354_428.0)
        ]
    );
    // The first chunk came registered; the second alone was registered
    // here, and no third.
    assert_eq!(
        *fake.registered.borrow(),
        [("tycho/file-1-1".to_owned(), 4_194_304.0, 8_388_608.0)]
    );
    assert_eq!(fake.sent_starting("CREATE").len(), 2);
}
