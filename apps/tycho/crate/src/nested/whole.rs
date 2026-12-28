//! The Row tab's row, its nested values read whole (`docs/DECISIONS.md`,
//! "Scope", 2026-12-21, "The Row tab reads a nested value whole and draws it
//! as a tree"): which of its values are read, where their one read stands,
//! what the page is told of each, and what "Copy this value" writes. Pure:
//! no GPUI, no engine; the workbench (`workbench/nesting.rs`) makes the read
//! and settles its answer here.
//!
//! - **What is read** ([`due`]): a value with a tree to draw. NULL, and a
//!   plain value in a `JSON` column, are shown as their cell's text, and
//!   nothing is read for them.
//! - **One read a row.** Its values are asked for ([`Whole::values`]) and a
//!   copy pressed ([`Whole::copy`]) while it's out wait for it; dropped with
//!   the row, they answer nothing.
//! - **Where there is no tree** the cell's text stays, with why in words
//!   ([`Line`]) and a press where there is one ([`Press`]). Its copy is that
//!   text, at most its first [`MOST_CHARS`] characters, and never fetches.

use std::collections::HashMap;

use futures::channel::oneshot::Sender;
use seiza_duckdb::sql::ColumnInfo;
use serde::Serialize;

use super::tree::{Held, Level, Step, past_words};
use crate::frame::Line;
use crate::row::{Field, MOST_CHARS, RowValues};

/// A value read whole: its column, and what its cell's text holds of it.
#[derive(Debug, Clone, PartialEq)]
struct Due {
    index: usize,
    text: String,
    /// The text is only the value's start ([`Field::cut`]).
    cut: bool,
}

/// Where the row's read stands.
#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Reading,
    /// Read: each value by its column's index.
    Read(HashMap<usize, Held>),
    /// A remote file's row not allowed: reading it fetches this many bytes.
    NotAllowed(u64),
    /// Its read failed, and why.
    Failed(String),
}

/// A column that has trees: its index in the view, and its table's name
/// and type for it.
pub type TreeColumn = (usize, ColumnInfo);

/// The Row tab's row.
pub struct Whole {
    /// The rows `row` counts (`Workbench::rows_name`).
    rows: String,
    row: u64,
    /// The view's columns that have trees: other ones (a column widened)
    /// are another read.
    columns: Vec<TreeColumn>,
    /// Its values that have a tree, in the view's order: none until the
    /// row's own values are in.
    due: Option<Vec<Due>>,
    state: State,
    waiting: Vec<Sender<Option<NestedValues>>>,
    copies: Vec<(usize, Sender<Option<String>>)>,
}

/// A row's nested values, as the page reads them (`web/src/frame/state.ts`,
/// `NestedValues`): one for each field its values mark
/// ([`Field::whole`]), in their order.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NestedValues {
    pub rows: String,
    pub row: u64,
    pub fields: Vec<NestedField>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NestedField {
    /// The column's index in the file.
    pub index: usize,
    pub value: NestedValue,
}

/// How a field draws its nested value.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum NestedValue {
    /// As its cell's text, as any other field: it turned out to be plain.
    Plain,
    /// A tree: its own first level.
    Tree { level: Level },
    /// Its cell's text, with what is said under it: no tree.
    Text {
        lines: Vec<Line>,
        #[serde(skip_serializing_if = "Option::is_none")]
        press: Option<Press>,
    },
}

/// The row's one button, under its first value with no tree.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Press {
    /// "Read about 22 MB", "Try again".
    pub label: String,
    /// The bytes it allows, given back with the press; none for a try
    /// again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
}

/// What a copy answered.
#[derive(Debug)]
pub enum Copied {
    /// Here, now or once the read is in.
    Answered,
    /// Not a value read whole: copied as any other, by the caller.
    NotHere(Sender<Option<String>>),
}

/// Whether `field`, a value of a column that has trees, is read whole: not
/// NULL, and in a `JSON` or a `VARIANT` column a list or an object by its
/// text's start.
fn is_due(column: &ColumnInfo, field: &Field) -> bool {
    field.value.as_deref().is_some_and(|text| {
        let any = column.data_type == "JSON" || crate::nested::variant(&column.data_type);
        !any || text.trim_ascii_start().starts_with(['[', '{'])
    })
}

/// Marks `values`' fields read whole ([`Field::whole`]), of the view's
/// `columns` that have trees.
pub fn mark(columns: &[TreeColumn], values: &mut RowValues) {
    for field in &mut values.fields {
        field.whole = columns
            .iter()
            .any(|(index, column)| *index == field.index && is_due(column, field));
    }
}

/// What a copy of column `column` writes of a row read again for it, whose
/// nested values the tab no longer holds (the row before, still drawn while
/// the next one reads): its text, or none for a value drawn as a tree. The
/// text isn't what the tree's copy writes, and this row's may be cut.
pub fn copy_unheld(
    columns: &[TreeColumn],
    values: &mut RowValues,
    column: usize,
) -> Option<String> {
    mark(columns, values);
    let tree = values
        .fields
        .iter()
        .any(|field| field.index == column && field.whole);
    (!tree)
        .then(|| crate::row::copy_text(values, Some(column)))
        .flatten()
}

fn line(text: impl Into<String>) -> Line {
    Line {
        text: text.into(),
        error: false,
    }
}

/// What a read fetches: "about 22 MB", or "under 0.1 MB" where that rounds
/// to none.
fn figure(bytes: u64) -> String {
    let said = crate::remote::mb(bytes);
    if said.starts_with("0 ") {
        "under 0.1 MB".into()
    } else {
        format!("about {said}")
    }
}

/// `why`, an engine's error, as a sentence's end: its first line.
fn reason(why: &str) -> &str {
    let why = why.trim().lines().next().unwrap_or_default();
    why.trim_end_matches(['.', ' '])
}

impl Due {
    /// What copying it writes while it has no tree: said of a whole text.
    /// A cut one's own line ([`Due::cut_line`]) says it.
    fn copies(&self) -> &'static str {
        if self.cut {
            "Copy this value copies the first 10,000."
        } else {
            "Copy this value copies this text."
        }
    }

    /// A cut value's own line, over any other.
    fn cut_line(&self) -> Option<Line> {
        self.cut.then(|| {
            line("The first 10,000 characters of a longer value. Copy this value copies these 10,000.")
        })
    }

    fn drawn(&self, state: &State, first: bool) -> NestedValue {
        let text = |lines: Vec<Line>, press: Option<Press>| NestedValue::Text { lines, press };
        match state {
            // Never asked while reading.
            State::Reading => NestedValue::Plain,
            State::Read(held) => match held.get(&self.index) {
                Some(Held::Tree(tree)) => match tree.level(&[], 0) {
                    Some(level) => NestedValue::Tree { level },
                    None => NestedValue::Plain,
                },
                Some(Held::Past(length)) => text(
                    vec![line(format!("{} {}", past_words(*length), self.copies()))],
                    None,
                ),
                Some(Held::Null | Held::Plain) | None => NestedValue::Plain,
            },
            // Its figure and its press are the row's, said once.
            State::NotAllowed(bytes) => {
                let mut lines: Vec<Line> = self.cut_line().into_iter().collect();
                if !first {
                    return text(lines, None);
                }
                let figure = figure(*bytes);
                let mut said = format!("Reading this row's nested values whole fetches {figure}.");
                if !self.cut {
                    said.push_str(" Until then, ");
                    said.push_str(self.copies());
                }
                lines.push(line(said));
                text(
                    lines,
                    Some(Press {
                        label: format!("Read {figure}"),
                        bytes: Some(*bytes),
                    }),
                )
            }
            // Every value failed, the reason and the press the row's.
            State::Failed(why) => {
                let mut lines: Vec<Line> = self.cut_line().into_iter().collect();
                lines.push(Line {
                    text: match reason(why) {
                        why if first && !why.is_empty() => {
                            format!("Couldn't read this value whole: {why}.")
                        }
                        _ => "Couldn't read this value whole.".into(),
                    },
                    error: true,
                });
                if !self.cut {
                    lines.push(line(self.copies()));
                }
                text(
                    lines,
                    first.then(|| Press {
                        label: "Try again".into(),
                        bytes: None,
                    }),
                )
            }
        }
    }
}

impl Whole {
    /// Row `row` of the rows named `rows`, of a view whose `columns` have
    /// trees: its read to be made.
    pub fn new(rows: String, row: u64, columns: Vec<TreeColumn>) -> Self {
        Self {
            rows,
            row,
            columns,
            due: None,
            state: State::Reading,
            waiting: Vec::new(),
            copies: Vec::new(),
        }
    }

    /// Whether this is row `row` of the rows named `rows`.
    pub fn is(&self, rows: &str, row: u64) -> bool {
        self.row == row && self.rows == rows
    }

    /// Whether a read of row `row` for `columns` would read what this one
    /// did, or is reading.
    pub fn stands(&self, rows: &str, row: u64, columns: &[TreeColumn]) -> bool {
        self.is(rows, row) && self.columns == columns
    }

    /// Whether the row's own values are in: the page draws it.
    pub fn drawn(&self) -> bool {
        self.due.is_some()
    }

    pub fn rows(&self) -> &str {
        &self.rows
    }

    pub fn row(&self) -> u64 {
        self.row
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// The row's own values are in: which are read whole, in their order
    /// (marked by [`mark`]).
    pub fn fields(&mut self, values: &RowValues) {
        let due = values.fields.iter().filter(|field| field.whole);
        self.due = Some(
            due.map(|field| Due {
                index: field.index,
                text: field.value.clone().unwrap_or_default(),
                cut: field.cut,
            })
            .collect(),
        );
    }

    /// The columns whose values are read, once the row's own are in.
    pub fn read_columns(&self) -> Vec<TreeColumn> {
        let due = self.due.as_deref().unwrap_or_default();
        self.columns
            .iter()
            .filter(|(index, _)| due.iter().any(|due| due.index == *index))
            .cloned()
            .collect()
    }

    /// Its read starts, again after a press.
    pub fn reading(&mut self) {
        self.state = State::Reading;
    }

    /// Its read came out: whoever waited is answered.
    pub fn settle(&mut self, state: State) {
        self.state = state;
        if self.state == State::Reading {
            return;
        }
        for waiting in std::mem::take(&mut self.waiting) {
            let _ = waiting.send(Some(self.shown()));
        }
        for (column, answer) in std::mem::take(&mut self.copies) {
            let _ = answer.send(self.copy_text(column));
        }
    }

    /// The row's nested values for the page, now or once the read is in.
    pub fn values(&mut self, answer: Sender<Option<NestedValues>>) {
        if self.state == State::Reading {
            self.waiting.push(answer);
        } else {
            let _ = answer.send(Some(self.shown()));
        }
    }

    fn shown(&self) -> NestedValues {
        let due = self.due.as_deref().unwrap_or_default();
        NestedValues {
            rows: self.rows.clone(),
            row: self.row,
            fields: due
                .iter()
                .enumerate()
                .map(|(at, due)| NestedField {
                    index: due.index,
                    value: due.drawn(&self.state, at == 0),
                })
                .collect(),
        }
    }

    /// "Copy this value" on column `column`, now or once the read is in.
    pub fn copy(&mut self, column: usize, answer: Sender<Option<String>>) -> Copied {
        let due = self.due.as_deref().unwrap_or_default();
        if !due.iter().any(|due| due.index == column) {
            return Copied::NotHere(answer);
        }
        if self.state == State::Reading {
            self.copies.push((column, answer));
        } else {
            let _ = answer.send(self.copy_text(column));
        }
        Copied::Answered
    }

    /// A tree's whole value as JSON, else the text its field shows.
    fn copy_text(&self, column: usize) -> Option<String> {
        if let State::Read(held) = &self.state
            && let Some(Held::Tree(tree)) = held.get(&column)
        {
            return Some(tree.copy().into_owned());
        }
        let due = self
            .due
            .as_deref()?
            .iter()
            .find(|due| due.index == column)?;
        Some(match due.text.char_indices().nth(MOST_CHARS) {
            Some((at, _)) => due.text[..at].to_owned(),
            None => due.text.clone(),
        })
    }

    fn tree(&self, column: usize) -> Option<&super::tree::Tree> {
        match &self.state {
            State::Read(held) => match held.get(&column)? {
                Held::Tree(tree) => Some(tree),
                _ => None,
            },
            _ => None,
        }
    }

    /// The level at `path` of column `column`'s tree, after the `have` lines
    /// the page has of it ([`super::tree::Tree::level`]).
    pub fn level(&self, column: usize, path: &[Step], have: usize) -> Option<Level> {
        self.tree(column)?.level(path, have)
    }

    /// The text at `path` of column `column`'s tree, past its line's start
    /// ([`super::tree::Tree::text`]).
    pub fn text(&self, column: usize, path: &[Step]) -> Option<LongText> {
        let (text, line) = self.tree(column)?.text(path)?;
        Some(LongText { text, line })
    }
}

/// A long text in a tree, shown on its "Show all": `NestedText` on the page.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LongText {
    pub text: String,
    /// "The first 10,000 of 12,400 characters.", where it goes on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
}

#[cfg(test)]
mod tests {
    use futures::channel::oneshot;

    use super::*;
    use crate::nested::tree::{Shown, Tree};

    fn field(index: usize, data_type: &str, value: Option<&str>, cut: bool) -> Field {
        Field {
            index,
            name: format!("c{index}"),
            drawn: format!("c{index}"),
            kind: "nested",
            data_type: data_type.into(),
            hidden: false,
            value: value.map(str::to_owned),
            length: value.map_or(0, |value| value.chars().count()),
            cut,
            whole: false,
            shown: None,
        }
    }

    fn columns() -> Vec<TreeColumn> {
        vec![
            (0, ColumnInfo::new("meta", "JSON")),
            (1, ColumnInfo::new("tags", "VARCHAR[]")),
            (2, ColumnInfo::new("extra", "JSON")),
            (3, ColumnInfo::new("none", "VARCHAR[]")),
        ]
    }

    /// A row whose view puts `tags` first: `extra` is a plain value, `none`
    /// is NULL, and `id` has no tree.
    fn whole(meta_cut: bool) -> Whole {
        let mut values = RowValues {
            rows: "7.1".into(),
            row: 5,
            fields: vec![
                field(1, "VARCHAR[]", Some("[a, b]"), false),
                field(0, "JSON", Some(" {\"a\":1}"), meta_cut),
                field(2, "JSON", Some("12"), false),
                field(3, "VARCHAR[]", None, false),
                field(4, "BIGINT", Some("12"), false),
            ],
        };
        mark(&columns(), &mut values);
        let marked: Vec<usize> = values
            .fields
            .iter()
            .filter(|field| field.whole)
            .map(|field| field.index)
            .collect();
        assert_eq!(marked, [1, 0]);
        let mut whole = Whole::new("7.1".into(), 5, columns());
        whole.fields(&values);
        whole
    }

    #[test]
    fn a_row_no_longer_held_copies_no_nested_value_as_its_text() {
        let mut values = RowValues {
            rows: "7.1".into(),
            row: 5,
            fields: vec![
                field(0, "JSON", Some("{\"a\":1}"), true),
                field(1, "VARCHAR[]", Some("[a, b]"), false),
                field(2, "JSON", Some("12"), false),
                field(3, "VARCHAR[]", None, false),
                field(4, "BIGINT", Some("12"), false),
            ],
        };
        let mut copy = |column| copy_unheld(&columns(), &mut values, column);
        assert_eq!(copy(0), None);
        assert_eq!(copy(1), None);
        // Drawn as their text, so copied as it.
        assert_eq!(copy(2).as_deref(), Some("12"));
        assert_eq!(copy(3).as_deref(), Some(""));
        assert_eq!(copy(4).as_deref(), Some("12"));
        assert_eq!(copy(9), None);
    }

    fn tree(json: &str) -> Held {
        Held::Tree(Tree::json(json))
    }

    fn now<T>(ask: impl FnOnce(oneshot::Sender<Option<T>>)) -> Option<Option<T>> {
        let (answer, mut answered) = oneshot::channel();
        ask(answer);
        answered.try_recv().expect("not dropped")
    }

    fn shown(whole: &mut Whole) -> Vec<(usize, NestedValue)> {
        let values = now(|answer| whole.values(answer)).flatten().expect("in");
        assert_eq!((values.rows.as_str(), values.row), ("7.1", 5));
        values
            .fields
            .into_iter()
            .map(|field| (field.index, field.value))
            .collect()
    }

    fn text(lines: &[(&str, bool)], press: Option<(&str, Option<u64>)>) -> NestedValue {
        NestedValue::Text {
            lines: lines
                .iter()
                .map(|(text, error)| Line {
                    text: (*text).into(),
                    error: *error,
                })
                .collect(),
            press: press.map(|(label, bytes)| Press {
                label: label.into(),
                bytes,
            }),
        }
    }

    fn copied(whole: &mut Whole, column: usize) -> Option<String> {
        now(|answer| assert!(matches!(whole.copy(column, answer), Copied::Answered)))
            .expect("answered")
    }

    #[test]
    fn only_a_value_with_a_tree_is_read() {
        let whole = whole(false);
        let read: Vec<usize> = whole.read_columns().iter().map(|(at, _)| *at).collect();
        assert_eq!(read, [0, 1]);
        assert!(whole.stands("7.1", 5, &columns()));
        assert!(!whole.stands("7.2", 5, &columns()), "other rows");
        assert!(!whole.stands("7.1", 6, &columns()), "another row");
        assert!(!whole.stands("7.1", 5, &columns()[1..]), "a column widened");
    }

    #[test]
    fn what_waits_for_the_read_is_answered_by_it() {
        let mut whole = whole(false);
        let (values, mut valued) = oneshot::channel();
        whole.values(values);
        let (copy, mut copied) = oneshot::channel();
        assert!(matches!(whole.copy(0, copy), Copied::Answered));
        assert_eq!(valued.try_recv(), Ok(None), "waits");
        assert_eq!(copied.try_recv(), Ok(None), "waits");
        let held = HashMap::from([(0, tree("{\"a\":1}")), (1, Held::Plain)]);
        whole.settle(State::Read(held));
        let values = valued.try_recv().unwrap().flatten().unwrap();
        assert_eq!(values.fields[0].value, NestedValue::Plain);
        let NestedValue::Tree { level } = &values.fields[1].value else {
            panic!("{values:?}");
        };
        assert_eq!(level.counted, "1 field");
        assert!(matches!(level.lines[0].value, Shown::Leaf { .. }));
        assert_eq!(copied.try_recv(), Ok(Some(Some("{\"a\":1}".into()))));
        // A row left with its read out answers nothing.
        whole.reading();
        let (values, mut valued) = oneshot::channel();
        whole.values(values);
        drop(whole);
        assert!(valued.try_recv().is_err());
    }

    #[test]
    fn a_copy_is_the_tree_as_json_or_the_text_shown() {
        let mut whole = whole(false);
        whole.settle(State::Read(HashMap::from([
            (0, tree(" {\"a\":1}")),
            (1, Held::Past(5_000_000)),
        ])));
        assert_eq!(copied(&mut whole, 0).as_deref(), Some(" {\"a\":1}"));
        assert_eq!(copied(&mut whole, 1).as_deref(), Some("[a, b]"));
        for state in [State::NotAllowed(9), State::Failed("x".into())] {
            whole.settle(state);
            assert_eq!(copied(&mut whole, 1).as_deref(), Some("[a, b]"));
        }
        // A value not read whole is copied as any other.
        let (answer, _answered) = oneshot::channel();
        assert!(matches!(whole.copy(2, answer), Copied::NotHere(_)));
    }

    #[test]
    fn past_the_limit_says_its_length_and_its_copy() {
        let mut whole = whole(true);
        whole.settle(State::Read(HashMap::from([
            (0, Held::Past(12_400_000)),
            (1, Held::Past(4_000_001)),
        ])));
        assert_eq!(
            shown(&mut whole),
            [
                (
                    1,
                    text(
                        &[(
                            "4,000,001 characters: too long to open as a tree. Copy this value copies this text.",
                            false
                        )],
                        None
                    )
                ),
                (
                    0,
                    text(
                        &[(
                            "12,400,000 characters: too long to open as a tree. Copy this value copies the first 10,000.",
                            false
                        )],
                        None
                    )
                ),
            ]
        );
    }

    #[test]
    fn a_row_not_allowed_says_its_figure_once_with_one_press() {
        let mut whole = whole(true);
        whole.settle(State::NotAllowed(22_000_000));
        assert_eq!(
            shown(&mut whole),
            [
                (
                    1,
                    text(
                        &[(
                            "Reading this row's nested values whole fetches about 22 MB. Until then, Copy this value copies this text.",
                            false
                        )],
                        Some(("Read about 22 MB", Some(22_000_000)))
                    )
                ),
                (
                    0,
                    text(
                        &[(
                            "The first 10,000 characters of a longer value. Copy this value copies these 10,000.",
                            false
                        )],
                        None
                    )
                ),
            ]
        );
        // A small one is said in kB, never as none.
        whole.settle(State::NotAllowed(30_000));
        let small = format!("{:?}", shown(&mut whole)[0]);
        assert!(small.contains("whole fetches about 30 kB."), "{small}");
        assert!(small.contains("\"Read about 30 kB\""), "{small}");
    }

    #[test]
    fn a_failed_read_says_why_once_and_each_value_says_it_failed() {
        let mut whole = whole(true);
        whole.settle(State::Failed("IO Error: gone.\n\nLINE 1: SELECT".into()));
        assert_eq!(
            shown(&mut whole),
            [
                (
                    1,
                    text(
                        &[
                            ("Couldn't read this value whole: IO Error: gone.", true),
                            ("Copy this value copies this text.", false)
                        ],
                        Some(("Try again", None))
                    )
                ),
                (
                    0,
                    text(
                        &[
                            (
                                "The first 10,000 characters of a longer value. Copy this value copies these 10,000.",
                                false
                            ),
                            ("Couldn't read this value whole.", true)
                        ],
                        None
                    )
                ),
            ]
        );
    }

    #[test]
    fn a_level_and_a_long_text_are_read_of_a_tree_alone() {
        let mut whole = whole(false);
        let long = "x".repeat(10_001);
        whole.settle(State::Read(HashMap::from([
            (0, tree(&format!("{{\"a\":[1,\"{long}\"]}}"))),
            (1, Held::Plain),
        ])));
        let a = Step::Key("a".into(), 0);
        let level = whole.level(0, std::slice::from_ref(&a), 0).unwrap();
        assert_eq!(level.counted, "2 items");
        let text = whole.text(0, &[a, Step::At(1)]).unwrap();
        assert_eq!(text.text.len(), 10_000);
        assert_eq!(
            text.line.as_deref(),
            Some("The first 10,000 of 10,001 characters.")
        );
        assert_eq!(whole.level(1, &[], 0), None);
        assert_eq!(whole.level(0, &[Step::At(7)], 0), None);
        whole.reading();
        assert_eq!(whole.level(0, &[], 0), None);
    }
}
