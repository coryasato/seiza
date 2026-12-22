//! What `data/nested-check.ts` runs on native DuckDB (`just tycho
//! nested-check`): a nested column's profile and one row's nested values
//! read whole, the crate's SQL and its read of what DuckDB answers. The
//! script makes the tables and holds the values written by hand; it hands
//! the cases in (`TYCHO_NESTED_CASES`: each a relation, its columns, and
//! what is asked of it), in two passes:
//!
//! 1. `print_nested_sql`: each case's query.
//! 2. `print_nested_read` (`TYCHO_NESTED_ANSWERS`, each query's rows, each
//!    value as text): a profile as the panel's words and its figures; a
//!    row's values each as its whole tree, opened to its leaves, and its
//!    copy.
//!
//! Each prints a JSON line a case, then `{"cases": n}`.

use std::collections::HashMap;
use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array, StringArray};
use arrow::ipc::writer::StreamWriter;
use arrow::record_batch::RecordBatch;
use seiza_duckdb::arrow::QueryResult;
use seiza_duckdb::sql::ColumnInfo;
use serde_json::{Value, json};

use super::tree::{self, Held, Shown, Step, Tree};
use crate::panel::{HeldShown, PanelProfile};
use crate::profile::{ProfileFacts, Scan, exact_sql, read_exact, read_sample, sample_sql};

struct Case {
    name: String,
    /// `profile`, `sample` (of every row), `grouped` (a profile of a
    /// grouping's table), `row`, or `beside`.
    ask: String,
    from: String,
    condition: Option<String>,
    columns: Vec<ColumnInfo>,
}

fn json_of(var: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(std::env::var(var).unwrap()).unwrap()).unwrap()
}

fn cases() -> Vec<Case> {
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    json_of("TYCHO_NESTED_CASES")
        .as_array()
        .unwrap()
        .iter()
        .map(|case| Case {
            name: text(&case["case"]),
            ask: text(&case["ask"]),
            from: text(&case["from"]),
            condition: case["condition"].as_str().map(str::to_owned),
            columns: case["columns"]
                .as_array()
                .unwrap()
                .iter()
                .map(|column| ColumnInfo::new(text(&column[0]), text(&column[1])))
                .collect(),
        })
        .collect()
}

impl Case {
    fn sql(&self) -> String {
        let scan = Scan::relation(&self.from, 0).filtered(self.condition.clone());
        match self.ask.as_str() {
            "profile" => exact_sql(&scan, &self.columns[0]),
            "grouped" => exact_sql(&Scan::grouped(&self.from, 0), &self.columns[0]),
            "sample" => sample_sql(&scan, &self.columns[0], 100.0),
            "row" => tree::row_sql(&self.columns, &self.from).unwrap(),
            // As a row the table never read is: a page's text, and beside it
            // each value whole.
            "beside" => {
                let texts = super::replace(&self.columns);
                // As the workbench asks: the columns with trees, and every
                // name.
                let trees = self.columns.iter().filter(|column| tree::reads(column));
                let nested: Vec<ColumnInfo> = trees.cloned().collect();
                tree::beside_sql(&nested, &self.columns, texts.as_deref(), &self.from)
            }
            other => panic!("no ask named {other}"),
        }
    }
}

/// An answer's rows, each value's text in a `BIGINT` or a `VARCHAR`.
fn answer(given: &Value) -> QueryResult {
    let rows = given["rows"].as_array().unwrap();
    let columns: Vec<(&str, ArrayRef)> = given["fields"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(at, field)| {
            let texts = rows.iter().map(|row| row[at].as_str());
            let array: ArrayRef = match field[1].as_str().unwrap() {
                "BIGINT" => Arc::new(Int64Array::from_iter(
                    texts.map(|text| text.map(|text| text.parse::<i64>().unwrap())),
                )),
                "VARCHAR" => Arc::new(StringArray::from_iter(texts)),
                other => panic!("{field}: the page reads a count or a text, not {other}"),
            };
            (field[0].as_str().unwrap(), array)
        })
        .collect();
    let batch = RecordBatch::try_from_iter(columns).unwrap();
    let mut out = Vec::new();
    let mut writer = StreamWriter::try_new(&mut out, &batch.schema()).unwrap();
    writer.write(&batch).unwrap();
    writer.finish().unwrap();
    drop(writer);
    seiza_duckdb::arrow::decode(out).unwrap()
}

/// `tree` opened to its leaves, a line each, a level's own words first and
/// two spaces in for each level.
fn opened(tree: &Tree, path: &mut Vec<Step>, out: &mut Vec<String>) {
    let level = tree.level(path, 0).unwrap();
    let indent = "  ".repeat(path.len());
    let ends = level
        .ends
        .map(|(least, greatest)| format!(", {least} to {greatest}"))
        .unwrap_or_default();
    out.push(format!("{indent}{}{ends}", level.counted));
    for line in level.lines {
        let key = line.key.unwrap_or_else(|| line.at.to_string());
        let mut leaf = |text: &str| out.push(format!("{indent}{key}: {text}"));
        match line.value {
            Shown::Null => leaf("NULL"),
            Shown::Empty { counted } => leaf(counted),
            Shown::Leaf { text, quoted, .. } if quoted => leaf(&json!(text).to_string()),
            Shown::Leaf { text, .. } => leaf(&text),
            Shown::Closed { .. } => {
                leaf("");
                path.push(line.step);
                opened(tree, path, out);
                path.pop();
            }
        }
    }
}

#[test]
#[ignore]
fn print_nested_sql() {
    let cases = cases();
    for case in &cases {
        println!("{}", json!({ "case": case.name, "sql": case.sql() }));
    }
    println!("{}", json!({ "cases": cases.len() }));
}

#[test]
#[ignore]
fn print_nested_read() {
    let cases = cases();
    let answers = json_of("TYCHO_NESTED_ANSWERS");
    for case in &cases {
        let result = answer(&answers[&case.name]);
        let column = &case.columns[0];
        let read = if matches!(case.ask.as_str(), "row" | "beside") {
            let held = tree::read(&case.columns, &result).unwrap();
            let values: serde_json::Map<String, Value> = held
                .into_iter()
                .map(|(index, held)| {
                    let value = match held {
                        Held::Null => json!("NULL"),
                        Held::Plain => json!("plain"),
                        Held::Past(length) => json!(tree::past_words(length)),
                        Held::Tree(tree) => {
                            let mut lines = Vec::new();
                            opened(&tree, &mut Vec::new(), &mut lines);
                            json!({ "tree": lines, "copy": tree.copy() })
                        }
                    };
                    (case.columns[index].name.clone(), value)
                })
                .collect();
            json!({ "values": values })
        } else {
            let profile = match case.ask.as_str() {
                "sample" => read_sample(column, 100.0, &result).unwrap(),
                _ => read_exact(column, &result).unwrap().0,
            };
            let facts = ProfileFacts {
                column: column.name.clone(),
                profile: Some(profile),
                reading: false,
                next: None,
                waiting: None,
                failed: None,
                asks: None,
            };
            let panel = PanelProfile::of(&facts, column, &HashMap::new());
            let figure = |label: &str| {
                let figure = panel.figures.iter().find(|figure| figure.label == label);
                figure.map(|figure| figure.value.clone())
            };
            // What stands in the values' place, a text column's of plain
            // values among them, as one shape.
            let (line, top) = match panel.held {
                Some(HeldShown::Lengths { line }) => (Some(line), Vec::new()),
                Some(HeldShown::Keys { keys, line, .. }) => (Some(line), keys),
                None => (panel.top_line, panel.top.unwrap_or_default()),
            };
            json!({
                "line": line,
                "bins": panel.bins,
                "range": panel.range,
                "top": top.iter().map(|top| [&top.value, &top.words]).collect::<Vec<_>>(),
                "note": panel.note,
                "nulls": figure("Nulls"),
                "distinct": figure("Distinct"),
            })
        };
        println!("{}", json!({ "case": case.name, "read": read }));
    }
    println!("{}", json!({ "cases": cases.len() }));
}
