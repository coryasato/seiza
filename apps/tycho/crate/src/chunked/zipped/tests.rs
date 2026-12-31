//! A compressed file held to the same file unzipped: the same chunks, sent
//! the same statements, for every test file of both formats; each way one
//! can be damaged, in one chunk and in several; the bounds; and no name left
//! with DuckDB. The fake's DuckDB answers from the bytes it was given
//! ([`json_duckdb`], [`csv_duckdb`]): a stand-in that types, counts, and
//! refuses as far as a load's path turns on it, held to nothing itself.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::Path;
use std::pin::pin;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use arrow::array::{ArrayRef, BooleanArray};
use serde_json::Value as Json;

use super::*;
use crate::chunked::testing::{Fake, Oracle, created, ints, memory, nothing, now};
use crate::chunked::{Chunk, Early, First, Ingest, Reader, Widening};
use crate::gzip::testing::{lines, member, trailer};
use crate::holds::HELD_SQL;
use crate::read::Corrections;
use crate::read::testing::{result, sniffed, strings};
use crate::{csv, jsonl};

type Answer = Result<QueryResult, EngineError>;

fn refused(message: String) -> Answer {
    Err(EngineError::Engine(message))
}

// ------------------------------------------------ the stand-ins for DuckDB

/// Reads `bytes` as JSON lines: what a load's statements ask of them.
fn json_duckdb(sql: &str, bytes: &[u8]) -> Answer {
    if sql == HELD_SQL {
        return Ok(memory(64 << 20));
    }
    // A test's lines repeat: each is parsed once.
    let mut parsed: HashMap<&[u8], Json> = HashMap::new();
    let mut rows = Vec::new();
    for (at, line) in bytes.split(|&byte| byte == b'\n').enumerate() {
        if line.trim_ascii().is_empty() {
            continue;
        }
        if !parsed.contains_key(line) {
            let Ok(value) = serde_json::from_slice(line) else {
                return refused(format!(
                    "Invalid Input Error: Malformed JSON in file \"f\", at byte 1 in line {}: invalid literal.",
                    at + 1
                ));
            };
            parsed.insert(line, value);
        }
        rows.push(line);
    }
    // Each key, its first row, and every different value it has.
    let mut keys: Vec<(&str, i64, Vec<&Json>)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (at, line) in rows.iter().enumerate() {
        if !seen.insert(*line) {
            continue;
        }
        let Json::Object(object) = &parsed[line] else {
            return refused(
                "Invalid Input Error: json_read expected records, but got non-record JSON instead."
                    .into(),
            );
        };
        for (name, value) in object {
            match keys.iter_mut().find(|(key, ..)| key == name) {
                Some((.., values)) => values.push(value),
                None => keys.push((name, at as i64, vec![value])),
            }
        }
    }
    let named = |of: fn(&Json) -> bool, values: &[&Json]| values.iter().any(|value| of(value));
    if sql.starts_with("DESCRIBE") {
        let types: Vec<Option<&str>> = keys
            .iter()
            .map(|(.., values)| {
                let nested = named(|value| value.is_object() || value.is_array(), values);
                let text = named(Json::is_string, values);
                let decimal = named(Json::is_f64, values);
                let whole = named(Json::is_i64, values);
                Some(match (nested, text, decimal, whole) {
                    (false, true, ..) => "VARCHAR",
                    (false, false, true, _) => "DOUBLE",
                    (false, false, false, true) => "BIGINT",
                    _ => "JSON",
                })
            })
            .collect();
        let names: Vec<Option<&str>> = keys.iter().map(|(name, ..)| Some(*name)).collect();
        Ok(result(vec![
            ("column_name", strings(&names)),
            ("column_type", strings(&types)),
        ]))
    } else if sql.starts_with("SELECT key") {
        let names: Vec<Option<&str>> = keys.iter().map(|(name, ..)| Some(*name)).collect();
        let first: Vec<i64> = keys.iter().map(|(_, at, _)| *at).collect();
        Ok(result(vec![
            ("key", strings(&names)),
            ("line", ints(&first)),
        ]))
    } else if sql.starts_with("SELECT count(") {
        // Every column holds a value; none is a word, a time, or a number.
        let counts: Vec<String> = aliases(sql);
        Ok(result(
            counts
                .iter()
                .map(|name| (name.as_str(), ints(&[i64::from(name.starts_with('v'))])))
                .collect(),
        ))
    } else if sql.starts_with("CREATE TABLE") {
        for (at, name) in columns(sql).iter().enumerate() {
            let Some((.., values)) = keys.iter().find(|(key, ..)| key == name) else {
                continue;
            };
            let guard = |kind: &str| sql.contains(&format!("tycho-json {kind} {at}'"));
            let kind = if guard("pending") && !named(Json::is_null, values) {
                "pending"
            } else if guard("decimal") && named(Json::is_f64, values) {
                "decimal"
            } else if guard("value")
                && !sql.contains(&format!("CAST(\"{name}\" AS BOOLEAN)"))
                && named(Json::is_string, values)
            {
                "value"
            } else {
                continue;
            };
            return refused(format!("Invalid Input Error: tycho-json {kind} {at}"));
        }
        Ok(created(rows.len() as i64))
    } else {
        Ok(nothing())
    }
}

/// Reads `bytes` as a CSV, a line a record, no quote read: its first line
/// the names, a column of whole numbers by its first row.
fn csv_duckdb(sql: &str, bytes: &[u8]) -> Answer {
    if sql == HELD_SQL {
        return Ok(memory(64 << 20));
    }
    if sql.contains("FROM sniff_csv(") && std::str::from_utf8(bytes).is_err() {
        return refused("Invalid Input Error: Invalid unicode (byte sequence mismatch)".into());
    }
    let text = String::from_utf8_lossy(bytes);
    let mut rows = text.lines().filter(|line| !line.is_empty());
    let zeros = |value: &str| value.len() > 1 && value.starts_with('0');
    let whole = |value: &str| value.parse::<i64>().is_ok();
    if sql.contains("FROM sniff_csv(") {
        let first = rows.next().unwrap_or_default();
        let delimiter = ["\t", ";", "|", ","]
            .into_iter()
            .max_by_key(|delimiter| first.matches(delimiter).count())
            .unwrap();
        let second = rows.next().unwrap_or(first);
        let columns: Vec<(&str, &str)> = first
            .split(delimiter)
            .zip(second.split(delimiter))
            .map(|(name, value)| {
                let number = whole(value) && !zeros(value);
                (name, if number { "BIGINT" } else { "VARCHAR" })
            })
            .collect();
        Ok(sniffed(
            delimiter,
            !sql.contains("header = false"),
            None,
            None,
            &columns,
        ))
    } else if sql.starts_with("CREATE TABLE") {
        if sql.contains("header = true") {
            rows.next();
        }
        let delimiter = sql.split("delim = '").nth(1).unwrap().split('\'').next();
        let guarded: Vec<usize> = (0..64)
            .filter(|at| sql.contains(&format!("tycho-guard zeros {at}'")))
            .collect();
        let mut count = 0;
        for row in rows {
            count += 1;
            if guarded.is_empty() {
                continue;
            }
            for (at, value) in row.split(delimiter.unwrap()).enumerate() {
                let kind = match guarded.contains(&at) {
                    true if zeros(value) => "zeros",
                    true if !whole(value) => "value",
                    _ => continue,
                };
                return refused(format!("Invalid Input Error: tycho-guard {kind} {at}"));
            }
        }
        Ok(created(count))
    } else if sql.starts_with("SELECT ") {
        // The numbers' types and the opening's read.
        let names = aliases(sql);
        let answer = |name: &String| -> ArrayRef {
            if name.starts_with('n') || name.contains('_') {
                Arc::new(BooleanArray::from(vec![true]))
            } else {
                strings(&[None])
            }
        };
        Ok(result(
            names
                .iter()
                .map(|name| (name.as_str(), answer(name)))
                .collect(),
        ))
    } else {
        Ok(nothing())
    }
}

/// The names a statement gives what it counts: `v0`, `z1_digits`, `e`.
fn aliases(sql: &str) -> Vec<String> {
    let list = sql.split(" FROM read_").next().unwrap();
    list.split(" AS ")
        .skip(1)
        .map(|rest| rest.split([',', ' ', ')']).next().unwrap().to_owned())
        .filter(|name| name.starts_with(char::is_lowercase))
        .collect()
}

/// The columns a `CREATE` reads, from its `columns = {'id': 'JSON', …}`.
fn columns(sql: &str) -> Vec<String> {
    let list = sql.split("columns = {").nth(1).unwrap_or_default();
    let words: Vec<&str> = list.split('\'').collect();
    words
        .iter()
        .skip(1)
        .step_by(4)
        .map(|name| (*name).to_owned())
        .collect()
}

// ------------------------------------------------ a load, and what it made

/// What a load made and sent.
#[derive(Debug, PartialEq, Default)]
struct Loaded {
    /// Each chunk's rows, its columns widened and late, and whether it's
    /// the last.
    chunks: Vec<(u64, Vec<Widening>, Vec<String>, bool)>,
    /// Why it was refused, or stopped.
    why: Option<String>,
    /// The bytes given to DuckDB, by name, and every statement.
    given: Vec<(String, Vec<u8>)>,
    sent: Vec<String>,
    /// How much of the file was read at each chunk.
    read: Vec<f64>,
}

impl Loaded {
    fn rows(&self) -> u64 {
        self.chunks.iter().map(|(rows, ..)| rows).sum()
    }

    /// Every chunk's bytes, as one.
    fn text(&self) -> Vec<u8> {
        self.given
            .iter()
            .flat_map(|(_, bytes)| bytes.clone())
            .collect()
    }

    /// But for how much of the file was read: a compressed one's differs.
    fn same(&self, other: &Self, of: &str) {
        assert_eq!(self.chunks, other.chunks, "{of}: its chunks");
        assert_eq!(self.why, other.why, "{of}: why it stopped");
        assert!(self.given == other.given, "{of}: DuckDB's bytes");
        assert_eq!(self.sent, other.sent, "{of}: the statements");
    }
}

/// How a file is read.
#[derive(Clone)]
enum As {
    Lines,
    Csv(Corrections),
}

impl As {
    fn duckdb(&self) -> Oracle {
        match self {
            Self::Lines => json_duckdb,
            Self::Csv(_) => csv_duckdb,
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Self::Lines => "evals.jsonl.gz",
            Self::Csv(_) => "rows.csv.gz",
        }
    }
}

fn next_chunks<H: Host, R: Reader>(host: H, started: (R, First), loaded: &mut Loaded) {
    let (reader, first) = started;
    let mut ingest = Ingest::new(host, reader, 1, first);
    while let Some(next) = now(ingest.next()) {
        match next {
            Ok(Chunk {
                rows,
                widened,
                late,
                last,
                bytes_read,
                ..
            }) => {
                let late = late.into_iter().map(|column| column.name).collect();
                loaded.chunks.push((rows, widened, late, last));
                loaded.read.push(bytes_read);
            }
            Err(error) => {
                loaded.why = Some(error.to_string());
                break;
            }
        }
    }
}

/// `host`'s file loaded to its end, over `fake`.
fn load<H: Host + Clone>(host: H, fake: &Fake, read: &As) -> Loaded {
    let mut loaded = Loaded::default();
    let failed = match read {
        As::Lines => match now(jsonl::start(&host, 1, read.name())) {
            Ok(started) => {
                next_chunks(host, started, &mut loaded);
                None
            }
            Err(error) => Some(error),
        },
        As::Csv(corrections) => match now(csv::start(&host, 1, read.name(), corrections.clone())) {
            Ok(started) => {
                next_chunks(host, started, &mut loaded);
                None
            }
            Err(error) => Some(error),
        },
    };
    loaded.why = failed.map(|error| error.to_string()).or(loaded.why);
    loaded.given = fake.given.borrow().clone();
    loaded.sent = fake.sent.borrow().clone();
    loaded
}

fn load_plain(bytes: &[u8], read: &As) -> Loaded {
    let fake = Fake::reading(bytes, read.duckdb());
    load(&*fake, &fake, read)
}

/// The compressed `file` loaded within `most` and `limit`, no name left with
/// DuckDB after it, whatever its end.
fn load_within(file: &[u8], read: &As, most: u64, limit: u64) -> Loaded {
    let fake = Fake::reading(file, read.duckdb());
    let loaded = load(Zipped::within(&*fake, most, limit), &fake, read);
    let left: Vec<String> = fake.names.borrow().keys().cloned().collect();
    assert!(left.is_empty(), "left with DuckDB: {left:?}");
    assert!(loaded.read.is_sorted(), "{:?}", loaded.read);
    assert!(loaded.read.iter().all(|read| *read <= file.len() as f64));
    loaded
}

fn load_zipped(file: &[u8], read: &As) -> Loaded {
    load_within(file, read, MOST_HELD, crate::limits::MAX_COPIED_BYTES)
}

/// `bytes` as three members, cut anywhere.
fn members(bytes: &[u8]) -> Vec<u8> {
    let (a, b) = (bytes.len() / 3, bytes.len() / 2);
    [&bytes[..a], &bytes[a..b], &bytes[b..]]
        .map(member)
        .concat()
}

/// `text` over and over, past a first chunk's size.
fn repeated(text: &[u8]) -> Vec<u8> {
    let mut whole = text.to_vec();
    if !whole.ends_with(b"\n") {
        whole.push(b'\n');
    }
    whole.repeat(1_100_000 / whole.len() + 1)
}

fn fixtures(folder: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../data/fixtures-src")
        .join(folder)
}

// ------------------------------------------------ the same, zipped and not

/// Each case's file as it is, of one chunk, then past a chunk's size with
/// its later file after it: loaded unzipped, as one member, and as three.
fn held_to_unzipped(name: &str, bytes: &[u8], read: &As) -> Loaded {
    let plain = load_plain(bytes, read);
    for file in [member(bytes), members(bytes)] {
        let zipped = load_zipped(&file, read);
        zipped.same(&plain, name);
        if plain.why.is_none() {
            assert_eq!(zipped.read.last(), Some(&(file.len() as f64)), "{name}");
        }
    }
    plain
}

#[test]
fn every_json_lines_test_file_loads_as_it_does_unzipped() {
    let folder = fixtures("jsonl");
    let mut names: Vec<String> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert!(names.len() > 25, "{}", names.len());
    let bytes = |name: &str| std::fs::read(folder.join(name)).unwrap();
    let (mut several, mut widened, mut late, mut refused) = (0, 0, 0, 0);
    let mut tally = |loaded: Loaded| {
        several += usize::from(loaded.chunks.len() > 1);
        refused += usize::from(loaded.chunks.is_empty());
        for (_, wide, found, _) in &loaded.chunks {
            widened += wide.len();
            late += found.len();
        }
    };
    for name in &names {
        tally(held_to_unzipped(name, &bytes(name), &As::Lines));
        let long = repeated(&bytes(name));
        tally(held_to_unzipped(name, &long, &As::Lines));
        let stem = name.split('.').next().unwrap();
        for later in names
            .iter()
            .filter(|later| later.starts_with(&format!("{stem}-later")))
        {
            let both = [long.clone(), bytes(later)].concat();
            tally(held_to_unzipped(later, &both, &As::Lines));
        }
    }
    // The cases reach what a load can meet.
    assert!(several > 20 && widened > 2 && late > 0 && refused > 4);
}

#[test]
fn every_csv_case_loads_as_it_does_unzipped() {
    let folder = fixtures("read");
    let bytes = |name: &str| std::fs::read(folder.join(name)).unwrap();
    let (mut several, mut widened) = (0, 0);
    for case in crate::read::check::cases() {
        let read = As::Csv(case.corrections);
        held_to_unzipped(case.name, &bytes(case.file), &read);
        let file = bytes(case.file);
        let header = file.iter().position(|&byte| byte == b'\n').unwrap() + 1;
        let mut long = file[..header].to_vec();
        long.extend(repeated(&file[header..]));
        long.extend(case.later.map(bytes).unwrap_or_default());
        let loaded = held_to_unzipped(case.name, &long, &read);
        several += usize::from(loaded.chunks.len() > 1);
        widened += loaded
            .chunks
            .iter()
            .map(|(_, wide, ..)| wide.len())
            .sum::<usize>();
    }
    assert!(several > 15 && widened > 0, "{several}, {widened}");
}

/// A quote in a file that has none (the sniffer finds a TSV unquoted) opens
/// a field to RFC 4180's eyes: that scan gives up at the bound, or at the
/// file's cut, and refuses nothing; the chunk is cut again.
#[test]
fn a_stray_quote_in_a_tsv_without_quotes_refuses_nothing() {
    let mut tsv = b"\"id\tname\n1\ta\n".to_vec();
    let row = [b"22\t", &[b'-'; 86][..], b"\n"].concat();
    tsv.extend(row.repeat(30_000));
    let read = As::Csv(Corrections::default());
    let plain = load_plain(&tsv, &read);
    assert_eq!((plain.rows(), plain.why.clone()), (30_001, None));
    for file in [member(&tsv), members(&tsv)] {
        let most = 2 << 20;
        let zipped = load_within(&file, &read, most, u64::MAX);
        assert_eq!(zipped.chunks, plain.chunks);
        // The lines the bound let it read are what's sniffed; the chunks are
        // the unzipped file's.
        let sniffed = &zipped.given[0].1;
        assert!(sniffed.ends_with(b"\n"));
        assert!((most - row.len() as u64..=most).contains(&(sniffed.len() as u64)));
        assert_eq!(zipped.given[1].0, "tycho/file-1-0b.csv");
        assert!(zipped.given[1..] == plain.given[1..]);
    }
    let cut = member(&tsv);
    let cut = load_zipped(&cut[..cut.len() - 4], &read);
    assert_eq!(cut.rows(), 30_001);
    assert_eq!(cut.why.as_deref(), Some(&*stopped(30_001, CUT_SHORT)));

    // Cut inside a character of its last row: the sniff never reads the torn
    // line, in a file of one chunk or of several, nor at the bound.
    for count in [40, 30_000] {
        let mut torn = b"\"id\tname\n".to_vec();
        torn.extend(row.repeat(count));
        torn.extend(b"23\t\xC3");
        let file = member(&torn);
        let loaded = load_zipped(&file[..file.len() - 4], &read);
        assert_eq!(loaded.why, Some(stopped(count as u64, CUT_SHORT)));
        assert_eq!(loaded.rows(), count as u64);
    }
    let wide = ["\"id\tnames\n", &"22\t\u{e9}\u{e9}\u{e9}\n".repeat(200_000)].concat();
    let most = 1 << 20;
    assert!(!wide.is_char_boundary(most));
    let loaded = load_within(&member(wide.as_bytes()), &read, most as u64, u64::MAX);
    assert_eq!((loaded.rows(), loaded.why), (200_000, None));
}

/// DuckDB's sniffer refuses a file where a quote runs on past its 32 MB
/// buffer, so what it's given is bounded, compressed or not; the chunk is cut
/// whole after it.
#[test]
fn a_quote_that_runs_on_is_sniffed_by_its_first_lines_alone() {
    let read = As::Csv(Corrections::default());
    let row = [b"22\t", &[b'-'; 86][..], b"\n"].concat();
    // A stray quote in a TSV that has none, never closed.
    let tsv = [b"\"id\tname\n", &row.repeat(70_000)[..]].concat();
    // A record that closes past it, in a file whose quotes are the usual:
    // the whole of it is the first chunk's.
    let row = [b"22,", &[b'-'; 86][..], b"\n"].concat();
    let csv = [b"\"id,name\n", &row.repeat(50_000)[..], b"22\"\n", &row].concat();
    for (file, chunk) in [(&tsv, None), (&csv, Some(csv.len()))] {
        let plain = load_plain(file, &read);
        for loaded in [&plain, &load_zipped(&member(file), &read)] {
            assert_eq!(loaded.why, None);
            let (_, sniffed) = &loaded.given[0];
            assert!(sniffed.ends_with(b"\n") && file.starts_with(sniffed));
            assert!(((4 << 20) - 90..=4 << 20).contains(&sniffed.len()));
            assert_eq!(loaded.given[1].0, "tycho/file-1-0b.csv");
            assert!(file.starts_with(&loaded.given[1].1));
            if let Some(chunk) = chunk {
                assert_eq!(loaded.given[1].1.len(), chunk);
            }
            assert_eq!(loaded.rows(), plain.rows());
        }
    }
    assert_eq!(load_plain(&tsv, &read).rows(), 70_000);
}

/// A first line past what is sniffed is cut there between characters, never
/// through one, which DuckDB would call a file that isn't UTF-8.
#[test]
fn a_long_first_line_is_sniffed_to_a_whole_character() {
    let read = As::Csv(Corrections::default());
    for character in ["\u{e9}", "\u{1f600}"] {
        for pad in 0..character.len() {
            let long = character.repeat((5 << 20) / character.len());
            let file = format!("id,{}{long}\n1,2\n", "x".repeat(pad));
            let loaded = load_plain(file.as_bytes(), &read);
            assert_eq!((loaded.why.as_deref(), loaded.rows()), (None, 1));
            let sniffed = std::str::from_utf8(&loaded.given[0].1).unwrap();
            assert!((4 << 20) - sniffed.len() < character.len());
        }
    }
}

// ------------------------------------------------ damage

const CUT_SHORT: &str = "the compressed file ends early. It may not have been downloaded whole.";
const BROKEN: &str = "the compressed file is damaged from there. The rows before it are shown.";
const CHECKSUM: &str = "a checksum partway through the compressed file doesn't match its contents. Some of these rows may be wrong, and the rest aren't read.";
const NOT_GZIP: &str = "the file goes on with bytes that aren't gzip. Rows may be missing.";

fn stopped(rows: u64, why: &str) -> String {
    let rows = crate::dataset::format_count(rows);
    format!("Stopped reading after row {rows}: {why}")
}

/// A member of `bytes` whose checksum is another's.
fn wrong(bytes: &[u8]) -> Vec<u8> {
    let mut file = member(bytes);
    let at = file.len() - 8;
    file[at..at + 4].copy_from_slice(&trailer(b"else")[..4]);
    file
}

/// `text`, then each kind of damage, with what the stop says.
fn damaged(text: &[u8]) -> Vec<(Vec<u8>, &'static str)> {
    let whole = member(text);
    // A header, then a block of a type deflate doesn't have.
    let block = [&member(b"")[..10], &[0xFF; 20]].concat();
    vec![
        // Every byte there, its trailer cut.
        (whole[..whole.len() - 3].to_vec(), CUT_SHORT),
        (
            [whole.clone(), member(b"")[..6].to_vec()].concat(),
            CUT_SHORT,
        ),
        ([whole.clone(), block].concat(), BROKEN),
        ([wrong(text), member(b"{\"id\":1}\n")].concat(), CHECKSUM),
        ([whole, b"left over".to_vec()].concat(), NOT_GZIP),
    ]
}

/// A count of [`records`] past a first chunk's size, as few as hold it.
const SEVERAL: usize = 7_000;

/// `count` records of `read`'s format, 200 bytes or so each, no line end
/// after the last.
fn records(read: &As, count: usize) -> (Vec<u8>, u64) {
    let long = "-".repeat(180);
    let mut text = match read {
        As::Lines => (0..count)
            .map(|n| format!("{{\"id\":{n},\"name\":\"{long}{n}\"}}\n"))
            .collect::<String>(),
        As::Csv(_) => {
            let rows: String = (1..count).map(|n| format!("{n},{long}{n}\n")).collect();
            format!("id,name\n{rows}")
        }
    }
    .into_bytes();
    text.pop();
    let header = matches!(read, As::Csv(_));
    (text, count as u64 - u64::from(header))
}

#[test]
fn damage_keeps_the_whole_records_before_it() {
    for read in [As::Lines, As::Csv(Corrections::default())] {
        for count in [40, SEVERAL] {
            // The last record torn: dropped, and never DuckDB's to refuse.
            let (text, rows) = records(&read, count);
            let torn = &text[..text.len() - 1];
            let whole = torn.iter().rposition(|&byte| byte == b'\n').unwrap() + 1;
            for (file, why) in damaged(torn) {
                let loaded = load_zipped(&file, &read);
                assert_eq!(loaded.why, Some(stopped(rows - 1, why)));
                assert_eq!(loaded.rows(), rows - 1, "{why}");
                assert!(loaded.text() == torn[..whole], "{why}");
                assert_eq!(loaded.chunks.len() > 1, count > 40);
                assert!(loaded.chunks.last().unwrap().3, "{why}");
            }
            // Whole, but with no line end after it: an object says it's
            // whole, a CSV's record doesn't.
            let kept = match read {
                As::Lines => rows,
                As::Csv(_) => rows - 1,
            };
            for (file, why) in damaged(&text) {
                let loaded = load_zipped(&file, &read);
                assert_eq!(loaded.why, Some(stopped(kept, why)));
                assert_eq!(loaded.rows(), kept, "{why}");
            }
            // Its line end there: every row.
            let ended = [&text[..], b"\n"].concat();
            for (file, why) in damaged(&ended) {
                assert_eq!(load_zipped(&file, &read).rows(), rows, "{why}");
            }
        }
    }
}

#[test]
fn a_file_cut_short_anywhere_keeps_the_lines_that_came() {
    let (mut text, _) = records(&As::Lines, SEVERAL);
    text.push(b'\n');
    let file = member(&text);
    for part in [2, 3, 7] {
        let cut = &file[..file.len() / part];
        let loaded = load_zipped(cut, &As::Lines);
        let kept = loaded.text();
        assert!(text.starts_with(&kept) && kept.ends_with(b"\n"));
        let rows = kept.iter().filter(|&&byte| byte == b'\n').count() as u64;
        assert!(rows > 0 && loaded.rows() == rows);
        assert_eq!(loaded.why, Some(stopped(rows, CUT_SHORT)));
        assert_eq!(loaded.read.last(), Some(&(cut.len() as f64)));
    }
}

/// A wrong checksum at the file's end is no stop, and zeros are nothing: the
/// host says so once the load has ended.
#[test]
fn a_wrong_checksum_at_the_end_and_zeros_stop_nothing() {
    for count in [40, SEVERAL] {
        let (text, _) = records(&As::Lines, count);
        let zeros = [member(&text), vec![0; 512]].concat();
        for (file, how, padded) in [
            (wrong(&text), Ended::WrongChecksum, false),
            (zeros, Ended::Whole, true),
        ] {
            let fake = Fake::reading(&file[..], json_duckdb);
            let host = Zipped::new(&*fake);
            let loaded = load(host.clone(), &fake, &As::Lines);
            assert_eq!((loaded.rows(), &loaded.why), (count as u64, &None));
            assert!(loaded.chunks.last().unwrap().3);
            assert_eq!(loaded.read.last(), Some(&(file.len() as f64)));
            let at = text.len() as f64;
            assert_eq!(host.ending(), Some(Ending { at, how }));
            let known = Unzipped {
                bytes: at,
                zeros: padded,
            };
            assert_eq!(host.unzipped(), Some(known));
        }
    }
}

/// DuckDB's refusal of a line comes before a checksum that isn't known yet.
#[test]
fn a_line_duckdb_refuses_is_said_in_its_words() {
    let mut text = lines(90_000);
    text.extend(b"not json\n");
    let loaded = load_zipped(&wrong(&text), &As::Lines);
    let why = loaded.why.clone().unwrap();
    assert!(why.ends_with("a line after it isn't JSON. The rows before it are shown."));
    assert!(loaded.rows() > 0);
}

#[test]
fn a_file_cut_before_its_first_whole_record_is_refused() {
    let csv = As::Csv(Corrections::default());
    for (read, text, name) in [
        (&As::Lines, &b"{\"id\": 1, \"na"[..], "evals.jsonl.gz"),
        (&csv, &b"id,na"[..], "rows.csv.gz"),
    ] {
        let why: Vec<String> = damaged(text)
            .into_iter()
            .map(|(file, _)| {
                let loaded = load_zipped(&file, read);
                assert!(loaded.chunks.is_empty());
                loaded.why.unwrap()
            })
            .collect();
        let early = format!(
            "{name} ends early, before its first row. It may not have been downloaded whole."
        );
        let broken = format!("{name} is damaged before the end of its first row.");
        let more =
            format!("{name} goes on with bytes that aren't gzip before the end of its first row.");
        assert_eq!(why, [early.clone(), early, broken.clone(), broken, more]);
        // The first screen shows each as the file's refusal.
        assert!(why.iter().all(|why| why.starts_with(name)));
    }
}

// ------------------------------------------------ the bounds

const MOST: u64 = 3 << 20;

#[test]
fn a_record_with_no_end_is_given_up_at_the_bound() {
    let csv = As::Csv(Corrections::default());
    let endless = vec![b'x'; 12 << 20];
    // A first record: refused.
    let line = [b"{\"a\":\"", &endless[..]].concat();
    assert_eq!(
        load_within(&member(&line), &As::Lines, MOST, u64::MAX)
            .why
            .as_deref(),
        Some(
            "evals.jsonl.gz starts with a line that runs on past 64.0 MiB, the most Tycho unzips to find its end."
        )
    );
    let quote = [b"\"id,name\n", &endless[..]].concat();
    assert_eq!(
        load_within(&member(&quote), &csv, MOST, u64::MAX)
            .why
            .as_deref(),
        Some(
            "rows.csv.gz starts with a line or a quoted field that runs on past 64.0 MiB, the most Tycho unzips to find its end."
        )
    );
    // A later one: the rows before it kept.
    let (rows, count) = records(&csv, SEVERAL);
    let quote = [&rows[..], b"\n7,\"", &endless[..]].concat();
    let loaded = load_within(&member(&quote), &csv, MOST, u64::MAX);
    assert_eq!(loaded.rows(), count);
    assert_eq!(
        loaded.why,
        Some(stopped(
            count,
            "a line or a quoted field after it runs on past 64.0 MiB. The rows before it are shown."
        ))
    );
    let text = [lines(90_000), line].concat();
    let loaded = load_within(&member(&text), &As::Lines, MOST, u64::MAX);
    assert_eq!(loaded.rows(), 90_000);
    assert_eq!(
        loaded.why,
        Some(stopped(
            90_000,
            "a line after it runs on past 64.0 MiB. The rows before it are shown."
        ))
    );
    // One that ends within it is read whole.
    let long = [
        b"{\"a\":\"",
        &endless[..2 << 20],
        b"\"}\n",
        b"{\"a\":\"b\"}\n",
    ]
    .concat();
    assert_eq!(
        load_within(&member(&long), &As::Lines, MOST, u64::MAX).rows(),
        2
    );
}

#[test]
fn a_file_that_unzips_past_the_limit_stops_with_its_rows() {
    let text = lines(120_000);
    let limit = 2_500_000;
    let loaded = load_within(&member(&text), &As::Lines, MOST, limit);
    let kept = loaded.text();
    assert!(text.starts_with(&kept) && kept.len() as u64 <= limit);
    assert!(kept.len() as u64 > limit - 100);
    assert_eq!(
        loaded.why,
        Some(stopped(
            loaded.rows(),
            "the file unzips to more than 6.0 GB, the most Tycho loads. The rows before it are shown."
        ))
    );
    // At the limit, whole.
    let loaded = load_within(&member(&text), &As::Lines, MOST, text.len() as u64);
    assert_eq!((loaded.rows(), loaded.why), (120_000, None));
}

// ------------------------------------------------ what's held

/// No more is held than the chunk being made and the next, and nothing once
/// the load ends.
#[test]
fn the_bytes_are_let_go_chunk_by_chunk() {
    let (text, _) = records(&As::Lines, 60_000);
    let fake = Fake::reading(member(&text), json_duckdb);
    let host = Zipped::new(&*fake);
    let (reader, first) = now(jsonl::start(&host, 1, "evals.jsonl.gz")).unwrap();
    let mut ingest = Ingest::new(host.clone(), reader, 1, first);
    let mut chunks = 0;
    while let Some(chunk) = now(ingest.next()) {
        chunk.unwrap();
        chunks += 1;
        let held = host.0.state.borrow().held.len() as u64;
        assert!(held <= crate::chunked::Sizer::MAX + gzip::RING as u64);
        assert!(fake.names.borrow().is_empty());
    }
    assert!(chunks > 2, "{chunks}");
    let state = host.0.state.borrow();
    assert!(state.held.is_empty(), "{} held", state.held.len());
    // The last bytes' mark, and the trailer's after it, which unzips to none.
    let marks: Vec<_> = state
        .marks
        .iter()
        .map(|mark| (mark.from, mark.to))
        .collect();
    let end = text.len() as u64;
    assert!(
        marks.len() <= 2 && marks.iter().all(|(_, to)| *to == end),
        "{marks:?}"
    );
}

/// `future` polled to its end, `each` called at every wait: the fake's
/// pauses alone wait.
fn waited<F: Future>(future: F, mut each: impl FnMut()) -> F::Output {
    let mut context = Context::from_waker(Waker::noop());
    let mut future = pin!(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(output) => return output,
            Poll::Pending => each(),
        }
    }
}

/// Every chunk after `started`, `each` called at every wait.
fn all_waited<H: Host, R: Reader>(host: H, (reader, first): (R, First), each: impl Fn()) {
    let mut ingest = Ingest::new(host, reader, 1, first);
    while let Some(Ok(_)) = waited(ingest.next(), &each) {}
}

/// However far the file is compressed, and over bytes held already, only so
/// much is inflated and scanned between two waits.
#[test]
fn a_frame_may_be_drawn_every_stretch() {
    let quote = [b"id\tname\n1\t5\"\n".repeat(40_000), vec![b'x'; 8 << 20]].concat();
    let line = [lines(90_000), vec![b'x'; 8 << 20]].concat();
    let blank = [lines(10), vec![b'\n'; 24 << 20]].concat();
    for (text, read) in [
        (quote, As::Csv(Corrections::default())),
        (line, As::Lines),
        (blank, As::Lines),
    ] {
        let fake = Fake::reading(member(&text), read.duckdb());
        fake.pauses.set(true);
        let host = Zipped::within(&*fake, MOST, u64::MAX);
        let waits = Cell::new(0);
        let each = || {
            waits.set(waits.get() + 1);
            let state = host.0.state.borrow();
            let most = STRETCH + (crate::chunked::WINDOW as u64).max(gzip::RING as u64);
            assert!(state.worked <= most, "{} at once", state.worked);
        };
        match &read {
            As::Lines => {
                let started = waited(jsonl::start(&host, 1, read.name()), each);
                all_waited(host.clone(), started.unwrap(), each);
            }
            As::Csv(corrections) => {
                let started = csv::start(&host, 1, read.name(), corrections.clone());
                all_waited(host.clone(), waited(started, each).unwrap(), each);
            }
        }
        let read = host.0.state.borrow().length();
        let least = read / (STRETCH + gzip::RING as u64);
        assert!(waits.get() >= least, "{} waits in {read}", waits.get());
    }
}

/// Stopped at a wait, nothing more is inflated.
#[test]
fn a_stop_is_heard_between_two_stretches() {
    let fake = Fake::new(
        member(&vec![b'x'; 32 << 20]),
        Box::new(|_| panic!("nothing is asked")),
    );
    fake.pauses.set(true);
    let host = Zipped::new(&fake);
    let reached = waited(host.reach((24 << 20) as f64), || fake.stopped.set(true));
    assert!(matches!(reached, Err(EngineError::Cancelled)));
    assert!(host.0.state.borrow().length() <= STRETCH + gzip::RING as u64);
}

/// Stopped, or given up with its task, a load leaves no name.
#[test]
fn a_load_that_is_stopped_or_given_up_leaves_no_name() {
    let file = member(&records(&As::Lines, SEVERAL).0);
    let start = |fake: &Rc<Fake>| {
        // The fake outlives every host over it.
        let fake: &'static Fake = Box::leak(Box::new(fake.clone()));
        let host = Zipped::new(fake);
        let (reader, first) = now(jsonl::start(&host, 1, "evals.jsonl.gz")).unwrap();
        Ingest::new(host, reader, 1, first)
    };
    let fake = Fake::reading(&file[..], json_duckdb);
    let ingest = start(&fake);
    assert_eq!(fake.names.borrow().len(), 1);
    drop(ingest);
    assert!(fake.names.borrow().is_empty());

    let fake = Fake::reading(&file[..], json_duckdb);
    let mut ingest = start(&fake);
    fake.stopped.set(true);
    assert!(matches!(
        now(ingest.next()),
        Some(Err(EngineError::Cancelled))
    ));
    assert!(fake.names.borrow().is_empty());
}

/// A load its limit stops hasn't stopped at the cut, though its
/// scan has met it.
#[test]
fn a_load_out_of_memory_did_not_stop_at_the_cut() {
    let (mut text, _) = records(&As::Lines, 40);
    text.push(b'\n');
    let file = [member(&text), b"left over".to_vec()].concat();
    let full: Oracle = |sql, bytes| match sql {
        HELD_SQL => Ok(memory(2 << 30)),
        _ => json_duckdb(sql, bytes),
    };
    let fake = Fake::reading(file, full);
    let host = Zipped::new(&*fake);
    let (reader, first) = now(jsonl::start(&host, 1, "evals.jsonl.gz")).unwrap();
    let mut ingest = Ingest::new(host, reader, 1, first);
    let error = now(ingest.next()).unwrap().unwrap_err();
    assert!(ingest.cut().is_some());
    assert_eq!(ingest.met_end(), None);
    assert_eq!(ingest.early(&error), Early::Full);
    assert!(fake.names.borrow().is_empty());
}

/// Its rows lost to the checkpoint that ended the database, a load of a cut
/// file isn't one read as far as it can be.
#[test]
fn a_load_whose_rows_were_lost_did_not_stop_at_the_cut() {
    const ENDED: &str = "IO Error: Checkpoint failed for database \"tycho_csv\". The database has been invalidated. Original error: could not allocate block of size 256.0 KiB (511.7 MiB/512.0 MiB used)";
    let (mut text, _) = records(&As::Lines, 40);
    text.push(b'\n');
    let file = [member(&text), b"left over".to_vec()].concat();
    let ending: Oracle = |sql, bytes| match sql {
        crate::chunked::CHECKPOINT_SQL => Err(EngineError::Engine(ENDED.into())),
        _ => json_duckdb(sql, bytes),
    };
    let fake = Fake::reading(file, ending);
    let host = Zipped::new(&*fake);
    let (reader, first) = now(jsonl::start(&host, 1, "evals.jsonl.gz")).unwrap();
    let mut ingest = Ingest::new(host, reader, 1, first);
    let error = loop {
        if let Err(error) = now(ingest.next()).unwrap() {
            break error;
        }
    };
    let note = error.to_string();
    assert!(note.ends_with("and none of them are kept."), "{note}");
    assert!(ingest.cut().is_some());
    assert_eq!(ingest.met_end(), None);
    assert_eq!(ingest.early(&error), Early::Full);
}

/// Read again after DuckDB's stop, with its columns fixed, from its start.
#[test]
fn a_compressed_file_is_read_again_from_its_start() {
    let (mut text, rows) = records(&As::Lines, SEVERAL);
    text.push(b'\n');
    let file = [member(&text), b"left over".to_vec()].concat();
    let fake = Fake::reading(&file[..], json_duckdb);
    let host = Zipped::new(&*fake);
    let (reader, first) = now(jsonl::start(&host, 1, "evals.jsonl.gz")).unwrap();
    let mut ingest = Ingest::new(host, reader, 1, first);
    while now(ingest.next()).unwrap().is_ok() {}
    let cut = Cut::Damaged(gzip::Damage::NotGzip);
    assert_eq!(ingest.met_end(), Some(Ended::Cut(cut)));
    let reading = ingest.reader().reading().clone();

    let host = Zipped::new(&*fake);
    let started = now(jsonl::start_again(
        &host,
        2,
        "evals.jsonl.gz",
        reading.clone(),
    ))
    .unwrap();
    let mut again = Loaded::default();
    next_chunks(host.clone(), started, &mut again);
    assert_eq!(again.rows(), rows);
    assert_eq!(again.why, Some(stopped(rows, NOT_GZIP)));

    // A first chunk with a key its columns don't have: another file.
    let other = Fake::reading(member(b"{\"id\":1,\"else\":2}\n"), json_duckdb);
    let host = Zipped::new(&*other);
    assert!(matches!(
        now(jsonl::start_again(&host, 3, "evals.jsonl.gz", reading)),
        Err(jsonl::Unread::Changed)
    ));
    assert!(other.names.borrow().is_empty());
}

// ------------------------------------------------ the host's own answers

/// A host over `file` that DuckDB is asked nothing through.
fn unasked(file: Vec<u8>) -> Fake {
    Fake::new(file, Box::new(|_| panic!("nothing is asked")))
}

/// How much of the file a place in it took is said by marks about 64 KiB
/// of unzipped bytes apart: a step far from the last mark's start is a mark
/// of its own, and a near one joins the last.
#[test]
fn what_was_read_is_marked_about_every_64_kib_unzipped() {
    let (a, b) = (member(&[b'a'; 100_000]), member(&[b'b'; 100_000]));
    let (c, d) = (member(&[b'c'; 1_000]), member(&[b'd'; 1_000]));
    let file = [&a[..], &b, &c, &d].concat();
    let size = file.len() as u64;
    let (first, second) = (a.len() as u64 - 8, (a.len() + b.len()) as u64 - 8);
    let fake = unasked(file);
    let host = Zipped::new(&fake);
    let whole = Ending {
        at: 202_000.0,
        how: Ended::Whole,
    };
    assert_eq!(now(host.reach(1_000_000.0)), Ok(Some(whole)));
    // Each member's bytes come in one step, which has read as far as the
    // member's trailer and no further: 8 bytes short of its end. The two
    // small members are within 64 KiB of the third mark's start, and the
    // last trailer unzips to nothing, so all three join it.
    let marks: Vec<(u64, u64, u64)> = host
        .0
        .state
        .borrow()
        .marks
        .iter()
        .map(|mark| (mark.from, mark.to, mark.spent))
        .collect();
    assert_eq!(
        marks,
        [
            (0, 100_000, first),
            (100_000, 200_000, second),
            (200_000, 202_000, size)
        ]
    );
    // A place is said by the first mark that reaches it; the file's end,
    // read whole, by the file's size.
    assert_eq!(host.spent(50_000.0), first as f64);
    assert_eq!(host.spent(100_000.0), first as f64);
    assert_eq!(host.spent(150_000.0), second as f64);
    assert_eq!(host.spent(202_000.0), size as f64);
}

/// The clock is the file's own host's.
#[test]
fn the_clock_is_the_hosts_under_it() {
    let fake = Fake::new(member(b"{\"id\":1}\n"), Box::new(|_| Ok(nothing())));
    let host = Zipped::new(&fake);
    assert_eq!(Host::now(&host), 0.0);
    // The fake's every statement takes 10 ms.
    now(host.query("SELECT 1")).unwrap();
    now(host.query("SELECT 1")).unwrap();
    assert_eq!(Host::now(&host), 20.0);
}

/// Bytes held already and handed out again count toward a stretch as those
/// inflated do: four stretches read, a wait between each two.
#[test]
fn bytes_handed_out_again_wait_every_stretch() {
    let fake = unasked(member(&vec![b'x'; 1 << 20]));
    fake.pauses.set(true);
    let host = Zipped::new(&fake);
    waited(host.reach(1_048_576.0), || {}).unwrap();
    host.0.state.borrow_mut().worked = 0;
    let waits = Cell::new(0);
    for part in 0..4 {
        let start = f64::from(part) * 262_144.0;
        let read = host.read(start, start + 262_144.0);
        let bytes = waited(read, || waits.set(waits.get() + 1)).unwrap();
        assert_eq!(bytes.len(), 262_144);
    }
    assert_eq!(waits.get(), 3);
}

/// A name DuckDB is done with is dropped, and it alone: another still
/// registered is dropped when the load goes away.
#[test]
fn a_name_done_with_is_dropped_and_no_other() {
    let fake = unasked(member(b"{\"id\":1}\n{\"id\":2}\n"));
    let names = || fake.names.borrow().keys().cloned().collect::<Vec<_>>();
    let host = Zipped::new(&fake);
    now(host.register("tycho/file-1-0", 0.0, 9.0)).unwrap();
    now(host.register("tycho/file-1-1", 9.0, 18.0)).unwrap();
    now(host.unregister("tycho/file-1-0"));
    assert_eq!(names(), ["tycho/file-1-1"]);
    drop(host);
    assert!(names().is_empty(), "{:?}", names());
}

/// A file's end is known only once a byte past the place asked is, or the
/// end itself: at the file's last byte, it's read on to the end.
#[test]
fn a_reach_to_the_files_length_says_it_ends_there() {
    let fake = unasked(member(b"{\"id\":1}\n{\"id\":2}\n"));
    let host = Zipped::new(&fake);
    // A byte past 17 is known, and no end yet.
    assert_eq!(now(host.reach(17.0)), Ok(None));
    let whole = Ending {
        at: 18.0,
        how: Ended::Whole,
    };
    assert_eq!(now(host.reach(18.0)), Ok(Some(whole)));
}

/// Zeros after a member that run past one read of the file (256 KiB) are
/// read past, and the member after them read: a step that used bytes and
/// unzipped none is no end. The size shown is the file's on disk.
#[test]
fn zeros_past_a_read_of_the_file_are_skipped_to_the_next_member() {
    let (a, b) = (member(b"{\"id\":1}\n"), member(b"{\"id\":2}\n"));
    let zeros = vec![0; 400_000 - a.len() - b.len()];
    let file = [&a[..], &zeros, &b].concat();
    let fake = Fake::reading(file, json_duckdb);
    let host = Zipped::new(&*fake);
    assert_eq!(host.size(), 400_000.0);
    let (reader, first) = now(jsonl::start(&host, 1, "evals.jsonl.gz")).unwrap();
    let mut ingest = Ingest::new(host, reader, 1, first);
    assert_eq!(ingest.size(), 400_000.0);
    let chunk = now(ingest.next()).unwrap().unwrap();
    assert_eq!((chunk.rows, chunk.last), (2, true));
    assert_eq!(chunk.bytes_read, 400_000.0);
    assert_eq!(now(ingest.next()), None);
    assert_eq!(ingest.met_end(), Some(Ended::Whole));
    assert_eq!(
        ingest.unzipped(),
        Some(Unzipped {
            bytes: 18.0,
            zeros: true
        })
    );
    assert_eq!(fake.given.borrow()[0].1, b"{\"id\":1}\n{\"id\":2}\n");
}

/// The room unzipped bytes took is kept from one chunk to the next, under
/// 24 MiB of it: 2 MiB unzipped and half let go leaves room for 2 MiB.
#[test]
fn the_room_for_unzipped_bytes_is_kept_between_chunks() {
    let fake = unasked(member(&vec![b'x'; 2 << 20]));
    let host = Zipped::new(&fake);
    now(host.reach(2_097_152.0)).unwrap();
    host.let_go(1_048_576.0);
    let state = host.0.state.borrow();
    assert_eq!(state.held.len(), 1_048_576);
    assert!(
        state.held.capacity() >= 2_097_152,
        "{}",
        state.held.capacity()
    );
}

/// A last chunk before a cut says the file read as far as the cut, not as
/// far as its own last line: here both members, but for the 8 bytes of the
/// second's trailer, read after its bytes were unzipped.
#[test]
fn a_last_chunk_before_a_cut_has_read_the_file_to_the_cut() {
    let whole = lines(4_000);
    let torn = [&b"{\"a\":\""[..], &[b'x'; 100_000]].concat();
    let (a, b) = (member(&whole), member(&torn));
    let file = [&a[..], &b, b"left over"].concat();
    let loaded = load_zipped(&file, &As::Lines);
    assert_eq!(loaded.chunks, [(4_000, vec![], vec![], true)]);
    assert_eq!(loaded.read, [(a.len() + b.len() - 8) as f64]);
    assert_eq!(loaded.why, Some(stopped(4_000, NOT_GZIP)));
}

/// A line with no end is looked for as far as the bound past its chunk's
/// start, wherever that start is: from 1 MiB, with 3 MiB the most, to 4 MiB.
#[test]
fn a_lines_end_is_looked_for_the_bound_past_its_start() {
    let text = [vec![b'\n'; 1 << 20], vec![b'x'; 12 << 20]].concat();
    let fake = unasked(member(&text));
    let host = Zipped::within(&fake, 3 << 20, u64::MAX);
    let end = now(crate::chunked::Scan::end(
        &jsonl::LineScan,
        &host,
        1_048_576.0,
        2_097_152.0,
    ));
    assert_eq!(
        end,
        Ok(crate::chunked::ChunkEnd::Never { read: 4_194_304.0 })
    );
}
