//! The reader's model test: written states made from a seed, as anyone
//! could write one, each read and checked against a file
//! (`docs/DECISIONS.md`, "Scope", 2026-12-19, "A link is input from
//! outside…").
//!
//! **What is held of every state** ([`hold`]):
//!
//! - the reader and the check never panic, on the state as generated and
//!   on its text cut or changed anywhere;
//! - a state that reads is written back as text that reads to the same
//!   state;
//! - **a state that opens yields no SQL that names anything but the
//!   file's own columns and literals:** every piece of text a generated
//!   state holds that isn't one of the file's column names carries
//!   [`MARK`], no column of the file does, and no SQL the opened view
//!   writes holds the mark outside a string literal (its rows' `WHERE`,
//!   its grouping's build, its count, a pivot's values' read, its row
//!   keys' and its build once they're read, and "Show all rows"'
//!   condition);
//! - a state that opens always writes that SQL: nothing the check lets
//!   through is refused later, where a build would fail;
//! - **no view that opens sorts by a nested column,** the file's or its
//!   grouping's key, and one that asks to is a misfit; and All rows takes
//!   the state of any view of the file's rows that opens, as a kept one is
//!   given back (`workbench/keeping.rs`, `kept_all_rows`).
//!
//! `cargo test -p tycho written::model` runs [`COUNT`] seeds from 1;
//! `WRITTEN_MODEL_SEED` and `WRITTEN_MODEL_COUNT` set the first and how
//! many. A failure prints its seed and the state's text.

use seiza_duckdb::sql::ColumnInfo;
use serde_json::{Value as Json, json};

use super::*;
use crate::filter::Op;
use crate::group::ValuesRead;
use crate::profile::Scan;

/// The seeds an ordinary run tries.
const COUNT: u64 = 20_000;

/// What every text from outside carries, and nothing of the file's does.
const MARK: &str = "ZZ";

/// The file's columns, some named as a hostile file's would be: they are
/// the file's own, so SQL may name them.
fn file() -> Vec<ColumnInfo> {
    [
        ("id", "BIGINT"),
        ("name", "VARCHAR"),
        ("we\"ird; DROP --", "VARCHAR"),
        ("it's", "VARCHAR"),
        ("mass", "DOUBLE"),
        ("launched", "DATE"),
        ("seen", "TIMESTAMP"),
        ("active", "BOOLEAN"),
        ("count", "BIGINT"),
        ("tags", "VARCHAR[]"),
        ("meta", "STRUCT(a INTEGER)"),
        ("extra", "JSON"),
    ]
    .into_iter()
    .map(|(name, data_type)| ColumnInfo::new(name, data_type))
    .collect()
}

/// Text from outside: each carries [`MARK`].
const HOSTILE: [&str; 12] = [
    "ZZ",
    "ZZ\"; DROP TABLE t; --",
    "ZZ' OR '1'='1",
    "\"ZZ\"",
    "'ZZ'",
    "ZZ) FROM read_parquet('https://example.com/ZZ.parquet') --",
    "ZZ\\",
    "ZZ''\"\"",
    "ZZ\u{202E}\u{0007}",
    "ZZ/*",
    "ZZ\n; ATTACH 'x' AS ZZ",
    "zzZZ$$ZZ$$",
];

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }

    fn one_in(&mut self, of: usize) -> bool {
        self.below(of) == 0
    }

    fn pick<'a, T: ?Sized>(&mut self, from: &[&'a T]) -> &'a T {
        from[self.below(from.len())]
    }

    fn hostile(&mut self) -> String {
        HOSTILE[self.below(HOSTILE.len())].to_owned()
    }

    /// A column's name: the file's most often, else text from outside.
    fn column(&mut self, names: &[String]) -> String {
        if self.one_in(12) {
            self.hostile()
        } else {
            names[self.below(names.len())].clone()
        }
    }

    fn value(&mut self) -> Json {
        match self.below(9) {
            0 => json!(self.below(2_000) as i64 - 1_000),
            1 => json!(self.below(1_000) as f64 / 7.0),
            2 => json!(self.one_in(2)),
            3 => json!(self.pick(&["2024-03-01", "2020-01-01", "2024-03-01T12:30:00"])),
            4 => Json::Null,
            5 => json!("1e400"),
            _ => json!(self.hostile()),
        }
    }

    fn filter(&mut self, names: &[String]) -> Json {
        let op = Op::ALL[self.below(Op::ALL.len())];
        let mut filter = json!({ "column": self.column(names), "op": op.as_str() });
        match self.below(4) {
            0 => {}
            1 | 2 => filter["value"] = self.value(),
            _ => {
                let count = self.below(4);
                filter["value"] = Json::Array((0..count).map(|_| self.value()).collect());
            }
        }
        if self.one_in(6) {
            filter["period"] = json!(self.pick(&["year", "month", "weekday", "hour"]));
        }
        filter
    }

    fn filters(&mut self, names: &[String], most: usize) -> Json {
        let count = self.below(most + 1);
        Json::Array((0..count).map(|_| self.filter(names)).collect())
    }

    fn grouping(&mut self, names: &[String]) -> Json {
        let keys: Vec<Json> = (0..=self.below(2))
            .map(|_| {
                let mut key = json!({ "column": self.column(names) });
                if self.one_in(4) {
                    key["period"] = json!(self.pick(&["year", "quarter", "day", "hour"]));
                }
                key
            })
            .collect();
        let mut grouping = json!({ "keys": keys });
        let summaries: Vec<Json> = (0..self.below(3))
            .map(|_| {
                let function = self.pick(&["sum", "avg", "min", "max", "count", "distinct"]);
                if self.one_in(5) {
                    json!("count")
                } else {
                    json!(format!("{function}({})", self.column(names)))
                }
            })
            .collect();
        if !summaries.is_empty() {
            grouping["summaries"] = Json::Array(summaries);
        }
        if self.one_in(3) {
            grouping["filters"] = self.filters(names, 2);
        }
        if self.one_in(5) {
            grouping["share"] = json!(false);
        }
        if self.one_in(3) {
            let mut across = json!({ "column": self.column(names) });
            if self.one_in(5) {
                across["period"] = json!("year");
            }
            // What a written pivot never holds, tried now and then.
            if self.one_in(15) {
                across["values"] = json!([self.hostile()]);
            }
            if self.one_in(30) {
                across["groups"] = json!(1);
            }
            grouping["across"] = across;
        }
        grouping
    }

    /// A state as anyone could write one.
    fn state(&mut self, file: &[String]) -> Json {
        let mut state = json!({
            "v": if self.one_in(40) { self.below(4) } else { 1 },
            "source": {
                "kind": self.pick(&["parquet", "csv", "jsonl", "url", "sample"]),
                "name": if self.one_in(3) { self.hostile() } else { "gcat.parquet".into() },
            },
        });
        // A workbook's, its sheet's name and its corrections anyone's; now
        // and then one that isn't says a sheet too.
        let workbook = self.one_in(5);
        if workbook {
            state["v"] = json!(2 - u32::from(self.one_in(20)));
            state["source"]["kind"] = json!("xlsx");
            if self.one_in(3) {
                state["source"]["read"] = json!({
                    "as_dates": [self.column(file)],
                    "header": self.below(5),
                });
            }
        }
        if workbook != self.one_in(40) {
            state["source"]["sheet"] = json!(self.hostile());
        }
        if self.one_in(3) {
            state["name"] = json!(self.hostile());
        }
        if !workbook && self.one_in(8) {
            state["source"]["read"] = json!({
                "as_text": [self.column(file)],
                "numbers": "decimal comma",
            });
        }
        // What the view's own filters, sort, and settings name: the
        // file's columns, or a grouping's table's.
        let mut table: Vec<String> = file.to_vec();
        match self.below(5) {
            0 | 1 => {}
            2 | 3 => {
                state["of"] = json!({ "grouping": self.grouping(file) });
                table.extend(
                    [
                        "share",
                        "sum(mass)",
                        "count 2",
                        "launched (year)",
                        "LEO",
                        "NULL",
                    ]
                    .map(String::from),
                );
            }
            _ => {
                let mut all = json!({ "grouping": self.grouping(file) });
                if self.one_in(2) {
                    all["filters"] = self.filters(&["count".into(), "share".into()], 2);
                }
                state["of"] = json!({ "allRows": all });
            }
        }
        if self.one_in(2) {
            state["filters"] = self.filters(&table, 3);
        }
        if self.one_in(3) {
            state["sort"] = json!({
                "column": self.column(&table),
                "direction": self.pick(&["asc", "desc"]),
            });
        }
        if self.one_in(3) {
            let columns: Vec<Json> = (0..=self.below(3))
                .map(|_| {
                    let mut column = json!({ "name": self.column(&table) });
                    if self.one_in(2) {
                        column["width"] = json!([64.0, 240.5, 1200.0, 1e9, -1.0][self.below(5)]);
                    }
                    if self.one_in(3) {
                        column["format"] = json!({ "decimals": self.below(24) });
                    }
                    if self.one_in(10) {
                        column["format"] = json!({ "suffix": self.hostile() });
                    }
                    if self.one_in(4) {
                        column["hidden"] = json!(true);
                    }
                    column
                })
                .collect();
            state["columns"] = Json::Array(columns);
        }
        if self.one_in(3) {
            let order: Vec<Json> = (0..=self.below(3))
                .map(|_| json!(self.column(&table)))
                .collect();
            state["pinned"] = json!(self.below(order.len() + 2));
            state["order"] = Json::Array(order);
        }
        if self.one_in(8) {
            state["shade"] = json!(self.pick(&["none", "size", "ZZ"]));
        }
        // A verb, an address, a field no state has.
        if self.one_in(25) {
            let field = self.pick(&["export", "sql", "open", "url", "ZZ"]);
            state[field] = json!(self.hostile());
        }
        state
    }
}

/// `sql` with each string literal's text taken out (a `'` inside one is
/// written twice), so what's left is everything SQL reads as code: a
/// quoted identifier among it, whole, a `'` inside one opening nothing.
fn code(sql: &str) -> String {
    let mut rest = String::with_capacity(sql.len());
    let mut chars = sql.chars().peekable();
    while let Some(c) = chars.next() {
        rest.push(c);
        if c != '\'' && c != '"' {
            continue;
        }
        loop {
            match chars.next() {
                Some(next) if next == c && chars.peek() == Some(&c) => {
                    chars.next();
                    if c == '"' {
                        rest.push_str("\"\"");
                    }
                }
                Some(next) if next == c => break,
                None => break,
                Some(inside) if c == '"' => rest.push(inside),
                Some(_) => {}
            }
        }
        rest.push(c);
    }
    rest
}

/// What became of one state.
#[derive(Debug, Default)]
struct Tally {
    read: u64,
    /// Opened over a workbook's sheet.
    sheets: u64,
    opened: u64,
    rows: u64,
    groupings: u64,
    pivots: u64,
    all_rows: u64,
    sql: u64,
    refused: u64,
    /// Refused for a nested column's sort: a view of the file's rows (All
    /// rows, kept, among them), and a grouped one.
    sorts: [u64; 2],
}

fn scan() -> Scan {
    Scan::parquet("tycho/file-1.parquet", 1_000)
}

/// A pivot's values' read: the file's own values, which no state holds.
fn values() -> ValuesRead {
    ValuesRead {
        values: vec![
            ("LEO".into(), 9),
            ("2024-01-01".into(), 5),
            ("7".into(), 3),
            ("true".into(), 2),
        ],
        nulls: 1,
        of: 4,
        groups: 12,
    }
}

/// Everything held of `text`, a state's: what became of it.
fn hold(text: &str, file: &[ColumnInfo], tally: &mut Tally) -> Result<(), String> {
    let Ok(written) = read(text, From::Link) else {
        tally.refused += 1;
        return Ok(());
    };
    tally.read += 1;
    let again = read(&written.text(), From::Link);
    if again.as_ref() != Ok(&written) {
        return Err(format!("written back, it reads as {again:?}"));
    }
    let opening = match written.over(file) {
        Ok(opening) => opening,
        Err(why) => {
            tally.refused += 1;
            if matches!(why, Misfit::Sort { .. }) {
                let grouped = matches!(written.of, Some(WrittenOf::Grouping(_)));
                tally.sorts[usize::from(grouped)] += 1;
            }
            return Ok(());
        }
    };
    tally.opened += 1;
    tally.sheets += u64::from(written.source.sheet.is_some());
    let source = SourceView {
        kind: written.source.kind,
        name: written.source.name.clone(),
        rows: 1_000,
        read: None,
        sheet: written.source.sheet.clone(),
    };
    let mut view = opening.made(source);
    if opening.is_pivot() {
        view.fit_to_table(crate::view::Room {
            table: 1_200.0,
            phone: false,
        });
    }
    opening
        .settle(&mut view)
        .map_err(|why| format!("checked, then refused as it settles: {why}"))?;
    if let Some((index, _)) = view.sort()
        && let Some(why) = view.no_order(index)
    {
        return Err(format!("it opened sorted by a column that {why}"));
    }
    if opening.of.is_none() {
        Controller::of_file(view.view().source, file)
            .restore(&view.view())
            .map_err(|why| format!("checked, and All rows refuses its state: {why}"))?;
    }
    let mut sql: Vec<String> = Vec::new();
    let said = |what: &str, why: GroupRefused| format!("checked, and {what} is refused: {why}");
    match &opening.of {
        None => tally.rows += 1,
        Some(Of::Grouping(grouping)) if grouping.across.is_none() => {
            tally.groupings += 1;
            sql.push(
                grouping
                    .sql(scan(), file)
                    .map_err(|why| said("the build", why))?,
            );
            sql.push(
                grouping
                    .rows_sql(scan(), file)
                    .map_err(|why| said("the count", why))?,
            );
        }
        Some(Of::Grouping(grouping)) => {
            tally.pivots += 1;
            sql.push(
                grouping
                    .across_values_sql(scan(), file)
                    .map_err(|why| said("the values' read", why))?,
            );
            sql.push(
                grouping
                    .row_keys_sql(scan(), file)
                    .map_err(|why| said("the row keys' read", why))?,
            );
            // Its values read, the pivot builds, and what the state says
            // of its spread columns is matched by label or refused.
            let mut read = grouping.clone();
            if let Some(across) = read.across.as_mut()
                && let Some(column) = file.iter().find(|info| info.name == across.column)
            {
                across.take(&values(), column);
            }
            sql.push(
                read.sql(scan(), file)
                    .map_err(|why| said("the pivot's build", why))?,
            );
            let columns = read.columns(file).map_err(|why| said("its columns", why))?;
            let labels = read.labels(file).map_err(|why| said("its labels", why))?;
            if !view.spread(&columns, labels, read) {
                return Err("the pivot's view didn't take its columns".into());
            }
            if opening.settle_spread(&mut view).is_err() {
                tally.refused += 1;
                return Ok(());
            }
        }
        Some(Of::AllRows { grouping, filters }) => {
            tally.all_rows += 1;
            sql.push(
                grouping
                    .all_rows_sql(scan(), file, filters)
                    .map_err(|why| said("every group's rows", why))?,
            );
        }
    }
    match view.where_sql() {
        Ok(Some(condition)) => sql.push(condition),
        Ok(None) => {}
        Err(why) => return Err(format!("checked, and its filters are refused: {why}")),
    }
    for sql in sql {
        tally.sql += 1;
        if code(&sql).contains(MARK) {
            return Err(format!("text from outside is in its SQL as code:\n{sql}"));
        }
    }
    Ok(())
}

fn from_env(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(default)
}

#[test]
fn the_marks_own_check_sees_text_outside_a_literal() {
    assert_eq!(code("a = 'ZZ'' OR ''1' AND \"b\""), "a = '' AND \"b\"");
    assert!(!code("x = 'it''s ZZ'").contains(MARK));
    assert!(code("x = 'a' OR \"ZZ\" = 1").contains(MARK));
    assert!(code("x = 'a''' ZZ 'b'").contains(MARK));
    assert_eq!(
        code(r#""it's" = 'ZZ' AND "a""'b" = 'ZZ'"#),
        r#""it's" = '' AND "a""'b" = ''"#
    );
    assert!(code(r#""it's ZZ" = 'a'"#).contains(MARK));
    assert!(file().iter().all(|info| !info.name.contains(MARK)));
    assert!(HOSTILE.iter().all(|text| text.contains(MARK)));
}

#[test]
fn no_written_state_names_anything_but_the_files_columns_and_literals() {
    let file = file();
    let names: Vec<String> = file.iter().map(|info| info.name.clone()).collect();
    let first = from_env("WRITTEN_MODEL_SEED", 1);
    let count = from_env("WRITTEN_MODEL_COUNT", COUNT);
    let mut tally = Tally::default();
    for seed in first..first.saturating_add(count) {
        let mut rng = Rng::new(seed);
        let text = rng.state(&names).to_string();
        if let Err(why) = hold(&text, &file, &mut tally) {
            panic!("seed {seed}: {why}\n{text}");
        }
        // The same text cut short, and with a character changed: read or
        // refused, never a panic, and held to the same things if it reads.
        let mut unused = Tally::default();
        let mut cut = rng.below(text.len());
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        if let Err(why) = hold(&text[..cut], &file, &mut unused) {
            panic!("seed {seed}, cut at {cut}: {why}\n{text}");
        }
        let at = rng.below(text.len());
        let changed: String = text
            .char_indices()
            .map(|(index, c)| if index == at { '"' } else { c })
            .collect();
        if let Err(why) = hold(&changed, &file, &mut unused) {
            panic!("seed {seed}, changed at {at}: {why}\n{changed}");
        }
    }
    // An ordinary run reads, opens, and writes the SQL of every kind of
    // view: a generator that only makes refusals would hold nothing.
    if count >= COUNT {
        let Tally {
            read,
            sheets,
            opened,
            rows,
            groupings,
            pivots,
            all_rows,
            sql,
            refused,
            sorts,
        } = tally;
        assert!(read > count / 2, "{tally:?}");
        assert!(opened > count / 10, "{tally:?}");
        assert!(refused > count / 10, "{tally:?}");
        for (kind, seen) in [
            ("sheets", sheets),
            ("rows", rows),
            ("groupings", groupings),
            ("pivots", pivots),
            ("every group's rows", all_rows),
            ("a nested column's sort", sorts[0]),
        ] {
            assert!(seen > count / 200, "{kind}: {tally:?}");
        }
        assert!(sorts[1] > 0, "{tally:?}");
        assert!(sql > opened / 4, "{tally:?}");
    }
}
