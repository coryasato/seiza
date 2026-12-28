//! A nested value read whole, for the Row tab's tree (`docs/DECISIONS.md`,
//! "Scope", 2026-12-21, "The Row tab reads a nested value whole and draws it
//! as a tree" and "The tree: what is open, its limits, and its copy"): the
//! SQL that reads one row's nested values as JSON, one level of a value as
//! the page draws it, a long text in one, and the value as its copy writes
//! it. The page is given a level's lines, never the JSON.
//!
//! **Each leaf is DuckDB's own text.** A `JSON` column's value is its text as
//! it is; a typed one is cast to its own type with every leaf `VARCHAR`
//! ([`super::types::read`]) and then written by `to_json`, so a `FLOAT`'s
//! digits, a decimal's zeros, NaN, and the infinities survive, and what a
//! leaf is comes from the type, never from the JSON.
//!
//! **A level is split here, not by `serde_json`,** which refuses what DuckDB
//! reads and keeps in a `JSON` column: a bare `NaN` or `Infinity` (Python's
//! `json.dumps` writes them) and a comma before a closing bracket. The split
//! keeps a number's digits, a repeated key, and the keys' order, and takes
//! no stack for a value's depth.

use std::borrow::Cow;
use std::collections::HashMap;
use std::rc::Rc;

use seiza_duckdb::arrow::{QueryResult, Value as Cell};
use seiza_duckdb::sql::{ColumnInfo, name_starts, quote_identifier};
use serde::{Deserialize, Serialize};

use super::Shape;
use super::types::{self, Type};
use crate::dataset::format_count;

/// The most characters of a value read as a tree: past it the query
/// answers its length alone.
pub const MOST: u64 = 4_000_000;

/// A level's lines at first.
pub const LINES: usize = 100;

/// The most lines a press adds, and the most "Show all" shows at once.
pub const MORE_LINES: usize = 1_000;

/// A list of numbers' items at first.
pub const NUMBERS: usize = 8;

/// The most items of a list drawn open at first.
pub const OPEN_ITEMS: usize = 20;

/// The characters of a text, a key, or a number a line draws.
pub const TEXT: usize = 300;

/// `column`'s value whole, as the JSON its tree is read from. None for a
/// column that isn't nested, or whose type isn't read.
fn json_sql(column: &ColumnInfo) -> Option<String> {
    let name = quote_identifier(&column.name);
    if !super::nested(&column.data_type) {
        return None;
    }
    if column.data_type == "JSON" {
        return Some(format!("CAST({name} AS VARCHAR)"));
    }
    if super::variant(&column.data_type) {
        return Some(format!("CAST(to_json({name}) AS VARCHAR)"));
    }
    // A shape is its text, with no parts to open.
    if Shape::of(&column.data_type) == Some(Shape::Geometry) {
        return None;
    }
    let (_, text) = types::read(&column.data_type)?;
    Some(format!("CAST(to_json(CAST({name} AS {text})) AS VARCHAR)"))
}

/// Whether `column`'s values can be read as trees: it is nested, and its
/// type is one [`types::read`] reads.
pub fn reads(column: &ColumnInfo) -> bool {
    json_sql(column).is_some()
}

/// Each of `values` as `j0`, `j1`, …, their names starting with `name`.
fn values_sql(values: &[String], name: &str) -> String {
    let named = |(at, value): (usize, &String)| format!("{value} AS {name}j{at}");
    let named: Vec<String> = values.iter().enumerate().map(named).collect();
    named.join(", ")
}

/// Each of `count` values of [`values_sql`] as its length in characters
/// and, up to [`MOST`], itself.
fn held_sql(count: usize, name: &str) -> String {
    let held = |at: usize| {
        format!(
            "CAST(length({name}j{at}) AS BIGINT) AS {name}n{at}, CASE WHEN length({name}j{at}) <= {MOST} THEN {name}j{at} END AS {name}v{at}"
        )
    };
    (0..count).map(held).collect::<Vec<_>>().join(", ")
}

/// The query that reads every nested value of `row`, a relation of one row
/// holding `columns` by their names: for each column that has a tree, in
/// order, its length in characters and, up to [`MOST`], the value. None when
/// no column has one. [`read`] takes its answer.
pub fn row_sql(columns: &[ColumnInfo], row: &str) -> Option<String> {
    let values: Vec<String> = columns.iter().filter_map(json_sql).collect();
    if values.is_empty() {
        return None;
    }
    let (held, inner) = (held_sql(values.len(), ""), values_sql(&values, ""));
    Some(format!("SELECT {held} FROM (SELECT {inner} FROM ({row}))"))
}

/// The query that reads `row` as a page does, its columns through `texts`
/// (`crate::view_rows::ViewRows::set_texts`), and in the same read every
/// nested value of it, as [`row_sql`] does, in columns after the page's
/// own: a row whose page was never read is read once. [`read`] takes its
/// answer. With no column that has a tree, the page's read alone. `every`
/// is every column `row` holds, nested or not: its own columns are named as
/// none of them is, or the file's would be left out in their place.
pub fn beside_sql(
    columns: &[ColumnInfo],
    every: &[ColumnInfo],
    texts: Option<&str>,
    row: &str,
) -> String {
    let texts = texts.map_or(String::new(), |texts| format!(" {texts}"));
    let values: Vec<String> = columns.iter().filter_map(json_sql).collect();
    if values.is_empty() {
        return format!("SELECT *{texts} FROM ({row})");
    }
    // Names no column of the file starts with, as DuckDB matches them.
    let mut name = "__tycho_".to_owned();
    while every.iter().any(|column| name_starts(&column.name, &name)) {
        name.push('_');
    }
    let held = held_sql(values.len(), &name);
    let own: Vec<String> = (0..values.len()).map(|at| format!("{name}j{at}")).collect();
    let (own, inner) = (own.join(", "), values_sql(&values, &name));
    format!("SELECT * EXCLUDE ({own}), {held} FROM (SELECT *{texts}, {inner} FROM ({row}))")
}

/// One nested value of a row, as [`row_sql`] read it.
#[derive(Debug, Clone, PartialEq)]
pub enum Held {
    Null,
    /// Past [`MOST`]: this many characters, and no tree.
    Past(u64),
    /// A plain value in a `JSON` column (`1`, `"a"`), or text that isn't
    /// JSON: shown as its cell's text is.
    Plain,
    Tree(Tree),
}

/// [`row_sql`]'s answer for the same `columns`, or [`beside_sql`]'s: each
/// value by its column's index. None for an answer that isn't one row of
/// them.
pub fn read(columns: &[ColumnInfo], result: &QueryResult) -> Option<HashMap<usize, Held>> {
    let read: Vec<usize> = (0..columns.len())
        .filter(|&index| json_sql(&columns[index]).is_some())
        .collect();
    if result.num_rows() != 1 {
        return None;
    }
    // After the page's own columns, where it read them too.
    let first = result.fields.len().checked_sub(read.len() * 2)?;
    read.into_iter()
        .enumerate()
        .map(|(at, index)| {
            let at = first + at * 2;
            let length = match result.value(0, at)? {
                Cell::Int(length) => u64::try_from(length).ok()?,
                Cell::Null => return Some((index, Held::Null)),
                _ => return None,
            };
            let json = match result.value(0, at + 1)? {
                Cell::Str(json) => json.to_string(),
                Cell::Null => return Some((index, Held::Past(length))),
                _ => return None,
            };
            Some((index, Held::of(&columns[index].data_type, json)))
        })
        .collect()
}

impl Held {
    /// A value of `data_type` from its JSON.
    fn of(data_type: &str, json: String) -> Self {
        let kind = if data_type == "JSON" {
            None
        } else {
            match types::read(data_type) {
                Some((kind, _)) => Some(Rc::new(kind)),
                None => return Self::Plain,
            }
        };
        if kind.is_some() && json == "null" {
            return Self::Null;
        }
        // Its first level read to its end, so it is there to draw.
        let nested = {
            let raw = json.trim_ascii();
            raw.starts_with(['[', '{']) && Split::new(raw).end() == Some(raw.len())
        };
        if nested {
            Self::Tree(Tree { json, kind })
        } else {
            Self::Plain
        }
    }
}

/// Why a value past [`MOST`] has no tree, `length` its characters.
pub fn past_words(length: u64) -> String {
    format!(
        "{} characters: too long to open as a tree.",
        format_count(length)
    )
}

/// A step into a value: a key's `n`th entry of that name, 0-based (JSON may
/// repeat one), which holds from one row to the next; or an entry by its
/// place. As the page sends it: `["model", 0]`, or `3`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Step {
    At(usize),
    Key(String, usize),
}

/// What a level holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum What {
    Object,
    List,
    /// A list whose every item is a number or NULL, one number at least.
    Numbers,
}

/// Some lines of one level of a value, as the page draws them.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Level {
    pub what: What,
    /// "3 fields", "4 items", "no items", "768 numbers, 2 of them NULL,
    /// 1 NaN".
    pub counted: String,
    /// Whether it is drawn open at first, where it is the value's own.
    pub opens: bool,
    /// The place of the first line here: 0, or the lines the page had.
    pub from: usize,
    pub lines: Vec<Line>,
    /// The press for the lines after these: "Show all 768", "Show 1,000
    /// more of 24,000".
    pub more: Option<String>,
    /// A list of numbers' least and greatest finite ones, in their own
    /// digits: compared as doubles, so of two alike in their first 15
    /// digits either may be named.
    pub ends: Option<(String, String)>,
}

/// One entry of a level.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    /// Its place in the level: a list's index.
    pub at: usize,
    /// An object's key, cut at [`TEXT`] characters with "…".
    pub key: Option<String>,
    /// The step to it.
    pub step: Step,
    pub value: Shown,
}

/// A line's value.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Shown {
    Null,
    /// A leaf's own text, its first [`TEXT`] characters.
    Leaf {
        text: String,
        /// Drawn in quotes: neither a number nor a boolean.
        quoted: bool,
        /// The press for the rest of it ([`Tree::text`]).
        more: Option<String>,
    },
    /// "no items", "no fields".
    Empty {
        counted: &'static str,
    },
    /// A level of its own, closed: "3 fields", "768 numbers".
    Closed {
        counted: String,
    },
}

/// A nested value, held whole.
#[derive(Debug, Clone, PartialEq)]
pub struct Tree {
    json: String,
    /// A typed value's type; none for a `JSON` column's own text.
    kind: Option<Rc<Type>>,
}

impl Tree {
    /// A `JSON` column's value.
    #[cfg(test)]
    pub(crate) fn json(json: &str) -> Self {
        Self {
            json: json.into(),
            kind: None,
        }
    }

    /// The level at `path` (none, the value's own): its first lines, or,
    /// where the page has `have` of them, the next. None where no level is
    /// there (a path kept from another row).
    pub fn level(&self, path: &[Step], have: usize) -> Option<Level> {
        let Token::Nested(raw, kind) = self.at(path)? else {
            return None;
        };
        let most = have.saturating_add(if have == 0 { LINES } else { MORE_LINES });
        let mut lines = Vec::new();
        let mut tally = Tally::default();
        // How often each key came before its line, as far as lines go.
        let mut seen: HashMap<Cow<str>, usize> = HashMap::new();
        let mut split = Split::new(&raw);
        for (key, value) in split.by_ref() {
            let at = tally.count;
            let key = key.map(decoded);
            let value = token(value, child(kind, key.as_deref(), at));
            tally.add(&value);
            if at >= most {
                continue;
            }
            let nth = key.clone().map_or(0, |key| {
                let next = seen.entry(key).or_default();
                *next += 1;
                *next - 1
            });
            if at < have {
                continue;
            }
            lines.push(Line {
                at,
                step: match &key {
                    Some(key) if key.chars().nth(TEXT).is_none() => {
                        Step::Key(key.clone().into_owned(), nth)
                    }
                    _ => Step::At(at),
                },
                key: key.as_deref().map(shortened),
                value: shown(&value),
            });
        }
        if split.broken {
            return None;
        }
        let what = tally.what(split.object);
        if have == 0 && what == What::Numbers {
            lines.truncate(NUMBERS);
        }
        let count = tally.count;
        let left = count.saturating_sub(have + lines.len());
        Some(Level {
            what,
            counted: tally.words(what),
            opens: match what {
                What::Object => count > 0,
                What::List => (1..=OPEN_ITEMS).contains(&count),
                What::Numbers => true,
            },
            from: have,
            lines,
            more: (left > 0).then(|| {
                let of = format_count(count as u64);
                if count <= MORE_LINES {
                    format!("Show all {of}")
                } else {
                    let next = format_count(left.min(MORE_LINES) as u64);
                    format!("Show {next} more of {of}")
                }
            }),
            ends: tally
                .ends
                .filter(|_| what == What::Numbers)
                .map(|((_, least), (_, greatest))| (shortened(&least), shortened(&greatest))),
        })
    }

    /// The leaf at `path` past its line's first characters: up to
    /// [`crate::row::MOST_CHARS`] of it, and, where it goes on, what is
    /// said of that. None where no leaf is there.
    pub fn text(&self, path: &[Step]) -> Option<(String, Option<String>)> {
        let text = match self.at(path)? {
            Token::Text(text) | Token::Number(text) | Token::Boolean(text) => text,
            // Not JSON inside its brackets: a leaf, as `shown` draws it.
            Token::Nested(raw, _) if Split::new(&raw).end().is_none() => raw,
            Token::Nested(..) | Token::Null => return None,
        };
        let most = crate::row::MOST_CHARS;
        let (start, cut) = first(&text, most);
        let said = cut.then(|| {
            format!(
                "The first {} of {} characters.",
                format_count(most as u64),
                format_count(text.chars().count() as u64)
            )
        });
        Some((start.to_owned(), said))
    }

    /// The whole value as "Copy this value" writes it: a `JSON` column's own
    /// text; a typed value as JSON, its numbers and booleans bare, NaN and
    /// the infinities as `"NaN"`, `"Infinity"`, and `"-Infinity"`, since JSON
    /// has no form for them.
    pub fn copy(&self) -> Cow<'_, str> {
        let Some(kind) = &self.kind else {
            return Cow::Borrowed(&self.json);
        };
        let mut out = String::with_capacity(self.json.len());
        write_json(&self.json, Some(kind), &mut out);
        Cow::Owned(out)
    }

    /// What `path` leads to.
    fn at(&self, path: &[Step]) -> Option<Token<'_, '_>> {
        let mut here = token(&self.json, self.kind.as_deref());
        for step in path {
            let Token::Nested(raw, kind) = here else {
                return None;
            };
            here = match raw {
                Cow::Borrowed(raw) => step_into(raw, kind, step)?,
                Cow::Owned(raw) => step_into(&raw, kind, step)?.into_owned(),
            };
        }
        Some(here)
    }
}

/// The entry of `raw` that `step` names.
fn step_into<'r, 't>(raw: &'r str, kind: Option<&'t Type>, step: &Step) -> Option<Token<'r, 't>> {
    let mut before = 0;
    for (at, (key, value)) in Split::new(raw).enumerate() {
        let key = key.map(decoded);
        let found = match step {
            Step::At(place) => at == *place,
            Step::Key(name, nth) => {
                key.as_deref() == Some(name) && {
                    before += 1;
                    before - 1 == *nth
                }
            }
        };
        if found {
            return Some(token(value, child(kind, key.as_deref(), at)));
        }
    }
    None
}

/// The type of an entry of a `kind`: a list's items', a map's values', a
/// struct's field's (at its own place, or a union's one member by name).
fn child<'t>(kind: Option<&'t Type>, key: Option<&str>, at: usize) -> Option<&'t Type> {
    match kind? {
        Type::List(item) | Type::Map(item) => Some(item),
        Type::Object(fields) | Type::Union(fields) => {
            let key = key?;
            fields
                .get(at)
                .filter(|(name, _)| name == key)
                .or_else(|| fields.iter().find(|(name, _)| name == key))
                .map(|(_, kind)| kind)
        }
        _ => None,
    }
}

/// One value read as far as its line needs.
enum Token<'r, 't> {
    Null,
    Number(Cow<'r, str>),
    Boolean(Cow<'r, str>),
    Text(Cow<'r, str>),
    /// A list or an object: its JSON, and its type (none for JSON's own).
    Nested(Cow<'r, str>, Option<&'t Type>),
}

impl<'t> Token<'_, 't> {
    fn into_owned(self) -> Token<'static, 't> {
        let own = |text: Cow<str>| Cow::Owned(text.into_owned());
        match self {
            Self::Null => Token::Null,
            Self::Number(text) => Token::Number(own(text)),
            Self::Boolean(text) => Token::Boolean(own(text)),
            Self::Text(text) => Token::Text(own(text)),
            Self::Nested(raw, kind) => Token::Nested(own(raw), kind),
        }
    }
}

/// `raw`, one JSON value, read as `kind` says, or as JSON where it says
/// nothing. A `JSON` leaf of a typed value is that JSON as a text, so it
/// is read again as its own.
fn token<'r, 't>(raw: &'r str, kind: Option<&'t Type>) -> Token<'r, 't> {
    // A `VARIANT` leaf is its JSON itself, which says what it holds.
    let kind = kind.filter(|kind| **kind != Type::Variant);
    match raw.trim_ascii_start().as_bytes().first() {
        Some(b'[' | b'{') => Token::Nested(Cow::Borrowed(raw), kind),
        Some(b'"') => {
            let text = decoded(raw);
            match kind {
                Some(Type::Number(_)) => Token::Number(text),
                Some(Type::Boolean) => Token::Boolean(text),
                Some(Type::Json) => match text {
                    Cow::Borrowed(text) => token(text, None),
                    Cow::Owned(text) => token(&text, None).into_owned(),
                },
                _ => Token::Text(text),
            }
        }
        _ => match raw {
            "null" => Token::Null,
            "true" | "false" => Token::Boolean(Cow::Borrowed(raw)),
            _ => Token::Number(Cow::Borrowed(raw)),
        },
    }
}

/// A value as its line draws it.
fn shown(value: &Token) -> Shown {
    let leaf = |text: &str, quoted| {
        let (start, cut) = first(text, TEXT);
        let more = cut.then(|| {
            let most = crate::row::MOST_CHARS;
            if text.chars().nth(most).is_some() {
                format!("Show the first {} characters", format_count(most as u64))
            } else {
                let length = text.chars().count();
                format!("Show all {} characters", format_count(length as u64))
            }
        });
        Shown::Leaf {
            text: start.to_owned(),
            quoted,
            more,
        }
    };
    match value {
        Token::Null => Shown::Null,
        Token::Number(text) | Token::Boolean(text) => leaf(text, false),
        Token::Text(text) => leaf(text, true),
        Token::Nested(raw, kind) => {
            let mut tally = Tally::default();
            let mut split = Split::new(raw);
            while let Some((key, value)) = split.next() {
                // An object's entries are counted, never read.
                let kind = if split.object {
                    None
                } else {
                    child(*kind, key, tally.count)
                };
                tally.add(&token(value, kind));
            }
            let what = tally.what(split.object);
            if split.broken {
                leaf(raw, false)
            } else if tally.count == 0 {
                Shown::Empty {
                    counted: if split.object {
                        "no fields"
                    } else {
                        "no items"
                    },
                }
            } else {
                Shown::Closed {
                    counted: tally.unit(what),
                }
            }
        }
    }
}

/// `text`'s first `most` characters, and whether it goes on.
fn first(text: &str, most: usize) -> (&str, bool) {
    match text.char_indices().nth(most) {
        Some((at, _)) => (&text[..at], true),
        None => (text, false),
    }
}

/// `text` cut at [`TEXT`] characters, with "…" where it goes on.
fn shortened(text: &str) -> String {
    match first(text, TEXT) {
        (start, true) => format!("{start}…"),
        (whole, false) => whole.to_owned(),
    }
}

/// A list's least and greatest numbers, each as a double and in its own
/// digits.
type Ends<'r> = ((f64, Cow<'r, str>), (f64, Cow<'r, str>));

/// What a level's entries are, counted as it's split.
#[derive(Default)]
struct Tally<'r> {
    count: usize,
    nulls: usize,
    numbers: usize,
    nans: usize,
    infinite: usize,
    ends: Option<Ends<'r>>,
}

impl<'r> Tally<'r> {
    fn add(&mut self, value: &Token<'r, '_>) {
        self.count += 1;
        match value {
            Token::Null => self.nulls += 1,
            Token::Number(text) => {
                self.numbers += 1;
                let value = text.parse::<f64>().unwrap_or(f64::NAN);
                if value.is_nan() {
                    self.nans += 1;
                } else if value.is_infinite() {
                    self.infinite += 1;
                } else {
                    let ends = self
                        .ends
                        .get_or_insert_with(|| ((value, text.clone()), (value, text.clone())));
                    if value < ends.0.0 {
                        ends.0 = (value, text.clone());
                    }
                    if value > ends.1.0 {
                        ends.1 = (value, text.clone());
                    }
                }
            }
            _ => {}
        }
    }

    fn what(&self, object: bool) -> What {
        if object {
            What::Object
        } else if self.numbers > 0 && self.numbers + self.nulls == self.count {
            What::Numbers
        } else {
            What::List
        }
    }

    /// "4 items", "1 field", "768 numbers".
    fn unit(&self, what: What) -> String {
        let unit = match what {
            What::Object => "field",
            What::List => "item",
            What::Numbers => "number",
        };
        let s = if self.count == 1 { "" } else { "s" };
        format!("{} {unit}{s}", format_count(self.count as u64))
    }

    /// The same, an empty level said, and what a list of numbers holds
    /// besides them.
    fn words(&self, what: What) -> String {
        if self.count == 0 {
            return match what {
                What::Object => "no fields".into(),
                _ => "no items".into(),
            };
        }
        let mut words = self.unit(what);
        if what == What::Numbers {
            let mut of_them = " of them";
            for (count, name) in [
                (self.nulls, "NULL"),
                (self.nans, "NaN"),
                (self.infinite, "infinite"),
            ] {
                if count > 0 {
                    words += &format!(", {}{of_them} {name}", format_count(count as u64));
                    of_them = "";
                }
            }
        }
        words
    }
}

/// `raw`, a value of `kind` with its leaves as text, written as JSON.
fn write_json(raw: &str, kind: Option<&Type>, out: &mut String) {
    if kind == Some(&Type::Json) {
        // A `JSON` leaf's own text, or its `null`.
        out.push_str(&decoded(raw));
        return;
    }
    if kind == Some(&Type::Variant) {
        return write_quoted(raw, out);
    }
    match token(raw, kind) {
        Token::Null => out.push_str("null"),
        Token::Boolean(text) => out.push_str(&text),
        Token::Number(text) => match bare(&text) {
            Some(number) => out.push_str(&number),
            None => match unwritable(&text) {
                Some(word) => {
                    out.push('"');
                    out.push_str(word);
                    out.push('"');
                }
                None => out.push_str(raw),
            },
        },
        Token::Text(_) => out.push_str(raw),
        Token::Nested(raw, kind) => {
            let mut split = Split::new(&raw);
            out.push(if split.object { '{' } else { '[' });
            for (at, (key, value)) in split.by_ref().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                if let Some(key) = key {
                    out.push_str(key);
                    out.push(':');
                }
                let kind = child(kind, key.map(decoded).as_deref(), at);
                write_json(value, kind, out);
            }
            out.push(if split.object { '}' } else { ']' });
        }
    }
}

/// `raw`, a `VARIANT`'s JSON, with the words it has bare for NaN and the
/// infinities in quotes. One pass, never a call a level: a type's depth is
/// bounded as it's read (`types::read`), a `VARIANT`'s value's is not.
fn write_quoted(raw: &str, out: &mut String) {
    let mut rest = raw;
    while let Some(at) = rest.find(['"', 'N', 'I', '-']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let word = [NAN, INFINITY, NEGATIVE_INFINITY]
            .into_iter()
            .find(|word| rest.starts_with(word));
        let taken = match word {
            Some(word) => {
                out.push('"');
                out.push_str(word);
                out.push('"');
                rest = &rest[word.len()..];
                continue;
            }
            None if rest.starts_with('"') => string_end(rest),
            None => 1,
        };
        out.push_str(&rest[..taken]);
        rest = &rest[taken..];
    }
    out.push_str(rest);
}

/// Where the JSON string `raw` starts with ends, past its closing quote.
fn string_end(raw: &str) -> usize {
    let mut escaped = false;
    for (at, byte) in raw.bytes().enumerate().skip(1) {
        match byte {
            _ if escaped => escaped = false,
            b'\\' => escaped = true,
            b'"' => return at + 1,
            _ => {}
        }
    }
    raw.len()
}

/// The word a number JSON has no form for is written as, in quotes, from
/// DuckDB's text of it (`-nan` too, which it prints): the copy's, and a
/// JSONL export's (`docs/DECISIONS.md`, "Scope", 2026-12-22).
fn unwritable(text: &str) -> Option<&'static str> {
    match text {
        "nan" | "-nan" => Some(NAN),
        "inf" => Some(INFINITY),
        "-inf" => Some(NEGATIVE_INFINITY),
        _ => None,
    }
}

/// NaN and the infinities as Tycho's JSON writes them, in quotes.
pub const NAN: &str = "NaN";
pub const INFINITY: &str = "Infinity";
pub const NEGATIVE_INFINITY: &str = "-Infinity";

/// A number as JSON writes one, in DuckDB's digits: a `DECIMAL(2,2)`'s
/// `.10` gains the zero JSON asks for. None for NaN and the infinities.
fn bare(text: &str) -> Option<Cow<'_, str>> {
    let (sign, digits) = match text.strip_prefix('-') {
        Some(digits) => ("-", digits),
        None => ("", text),
    };
    if digits.starts_with('.') {
        return Some(Cow::Owned(format!("{sign}0{digits}")));
    }
    digits
        .starts_with(|c: char| c.is_ascii_digit())
        .then_some(Cow::Borrowed(text))
}

/// A JSON text's characters, its quotes and escapes read; as written where
/// an escape can't be.
fn decoded(raw: &str) -> Cow<'_, str> {
    let raw = raw.trim_ascii();
    let inner = raw
        .strip_prefix('"')
        .and_then(|raw| raw.strip_suffix('"'))
        .unwrap_or(raw);
    if !inner.contains('\\') {
        return Cow::Borrowed(inner);
    }
    serde_json::from_str::<String>(raw).map_or(Cow::Borrowed(inner), Cow::Owned)
}

/// A list's or an object's entries, one at a time: each its key as written
/// (an object's), and its value's own text.
struct Split<'r> {
    raw: &'r str,
    at: usize,
    object: bool,
    begun: bool,
    /// Ended: at its bracket, or where it isn't JSON (`broken`).
    ended: bool,
    broken: bool,
}

impl<'r> Split<'r> {
    /// Of `raw`, which starts with its bracket.
    fn new(raw: &'r str) -> Self {
        let raw = raw.trim_ascii_start();
        Self {
            raw,
            at: 1,
            object: raw.starts_with('{'),
            begun: false,
            ended: false,
            broken: false,
        }
    }

    /// Every entry read, where its closing bracket ends; none where it isn't
    /// JSON.
    fn end(mut self) -> Option<usize> {
        self.by_ref().for_each(drop);
        (!self.broken).then_some(self.at + 1)
    }

    /// Past white space, the byte there.
    fn byte(&mut self) -> Option<u8> {
        let bytes = self.raw.as_bytes();
        while bytes.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
        bytes.get(self.at).copied()
    }

    /// The value here, to its end.
    fn value(&mut self) -> Option<&'r str> {
        self.byte()?;
        let start = self.at;
        self.at = skip(self.raw.as_bytes(), start)?;
        Some(&self.raw[start..self.at])
    }

    /// The next entry; none at the closing bracket; an error where the text
    /// isn't JSON.
    fn entry(&mut self) -> Result<Option<(Option<&'r str>, &'r str)>, ()> {
        let close = if self.object { b'}' } else { b']' };
        if self.begun && self.byte() == Some(b',') {
            self.at += 1;
        } else if self.begun && self.byte() != Some(close) {
            return Err(());
        }
        // DuckDB takes a comma before the bracket.
        if self.byte().ok_or(())? == close {
            return Ok(None);
        }
        self.begun = true;
        let key = if self.object {
            if self.byte() != Some(b'"') {
                return Err(());
            }
            let key = self.value().ok_or(())?;
            if self.byte() != Some(b':') {
                return Err(());
            }
            self.at += 1;
            Some(key)
        } else {
            None
        };
        Ok(Some((key, self.value().ok_or(())?)))
    }
}

impl<'r> Iterator for Split<'r> {
    type Item = (Option<&'r str>, &'r str);

    fn next(&mut self) -> Option<Self::Item> {
        if self.ended {
            return None;
        }
        let entry = self.entry();
        self.broken = entry.is_err();
        self.ended = !matches!(entry, Ok(Some(_)));
        entry.ok().flatten()
    }
}

/// Where the JSON value that starts at `at` ends: a text at its quote, a
/// list or an object at the bracket that closes it, however deep, anything
/// else at white space, a comma, or a bracket.
fn skip(bytes: &[u8], mut at: usize) -> Option<usize> {
    let mut depth = 0usize;
    loop {
        match bytes.get(at)? {
            b'"' => {
                at += 1;
                while *bytes.get(at)? != b'"' {
                    at += if bytes[at] == b'\\' { 2 } else { 1 };
                }
                at += 1;
            }
            b'[' | b'{' => {
                depth += 1;
                at += 1;
                continue;
            }
            b']' | b'}' => {
                depth = depth.checked_sub(1)?;
                at += 1;
            }
            _ if depth > 0 => {
                at += 1;
                continue;
            }
            _ => {
                let start = at;
                while bytes.get(at).is_some_and(|byte| {
                    !byte.is_ascii_whitespace() && !matches!(byte, b',' | b']' | b'}' | b':')
                }) {
                    at += 1;
                }
                return (at > start).then_some(at);
            }
        }
        if depth == 0 {
            return Some(at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(data_type: &str, json: &str) -> Tree {
        match Held::of(data_type, json.into()) {
            Held::Tree(tree) => tree,
            other => panic!("{json}: {other:?}"),
        }
    }

    fn key(name: &str) -> Step {
        Step::Key(name.into(), 0)
    }

    fn numbers(count: usize) -> String {
        let numbers: Vec<String> = (0..count).map(|n| n.to_string()).collect();
        format!("[{}]", numbers.join(","))
    }

    fn texts(count: usize) -> String {
        let texts: Vec<String> = (0..count).map(|n| format!("\"t{n}\"")).collect();
        format!("[{}]", texts.join(","))
    }

    #[test]
    fn the_row_is_read_once_each_value_with_its_length_and_none_past_the_limit() {
        let columns = [
            ColumnInfo::new("id", "BIGINT"),
            ColumnInfo::new("my \"meta\"", "STRUCT(a FLOAT, b DATE[])"),
            ColumnInfo::new("extra", "JSON"),
            // Not read: no tree, and no column in the query.
            ColumnInfo::new("pair", "STRUCT(INTEGER, INTEGER)"),
        ];
        assert_eq!(
            row_sql(&columns, "SELECT * FROM t").unwrap(),
            "SELECT CAST(length(j0) AS BIGINT) AS n0, CASE WHEN length(j0) <= 4000000 THEN j0 END AS v0, \
             CAST(length(j1) AS BIGINT) AS n1, CASE WHEN length(j1) <= 4000000 THEN j1 END AS v1 FROM \
             (SELECT CAST(to_json(CAST(\"my \"\"meta\"\"\" AS STRUCT(a VARCHAR, b VARCHAR[]))) AS VARCHAR) AS j0, \
             CAST(\"extra\" AS VARCHAR) AS j1 FROM (SELECT * FROM t))"
        );
        assert_eq!(row_sql(&columns[..1], "SELECT * FROM t"), None);
        assert_eq!(row_sql(&[], "SELECT * FROM t"), None);
        // Every type a file or a JSON Lines key gives has one, but a shape.
        for data_type in crate::nested::TYPES {
            assert_eq!(
                json_sql(&ColumnInfo::new("v", *data_type)).is_some(),
                !data_type.starts_with("GEOMETRY"),
                "{data_type}"
            );
        }
        // A `VARIANT` says its own type, so its JSON is asked of it whole.
        assert_eq!(
            json_sql(&ColumnInfo::new("v", "VARIANT")).unwrap(),
            "CAST(to_json(\"v\") AS VARCHAR)"
        );
        assert_eq!(
            Held::of("VARIANT", "{\"a\":1}".into()),
            Held::Tree(Tree {
                json: "{\"a\":1}".into(),
                kind: Some(Rc::new(Type::Variant)),
            })
        );
    }

    #[test]
    fn a_variants_copy_quotes_its_words_however_deep_it_is() {
        let copied = |data_type: &str, json: &str| match Held::of(data_type, json.into()) {
            Held::Tree(tree) => tree.copy().into_owned(),
            held => panic!("{held:?}"),
        };
        assert_eq!(
            copied(
                "VARIANT",
                r#"{"NaN":NaN,"a":[-Infinity,Infinity,-1.50,null],"b\\\"NaN":"-Infinity é\\","c":true}"#
            ),
            r#"{"NaN":"NaN","a":["-Infinity","Infinity",-1.50,null],"b\\\"NaN":"-Infinity é\\","c":true}"#
        );
        // A sign is a number's own, never where a string starts.
        assert_eq!(copied("VARIANT", "[-1,NaN]"), "[-1,\"NaN\"]");
        // One inside a typed value, its neighbors by their own types.
        assert_eq!(
            copied(
                "STRUCT(v VARIANT, n DOUBLE)",
                r#"{"v":[NaN,"x"],"n":"inf"}"#
            ),
            r#"{"v":["NaN","x"],"n":"Infinity"}"#
        );
        // Deeper than a call a level could go.
        let deep = 200_000;
        let nested = format!("{}NaN{}", "[".repeat(deep), "]".repeat(deep));
        assert_eq!(copied("VARIANT", &nested), nested.replace("NaN", "\"NaN\""));
    }

    #[test]
    fn a_row_never_read_is_read_as_a_page_with_its_values_beside_it() {
        let columns = [
            ColumnInfo::new("id", "BIGINT"),
            ColumnInfo::new("tags", "VARCHAR[]"),
        ];
        assert_eq!(
            beside_sql(
                &columns,
                &columns,
                Some("REPLACE (left(\"tags\") AS \"tags\")"),
                "SELECT * FROM t"
            ),
            "SELECT * EXCLUDE (__tycho_j0), CAST(length(__tycho_j0) AS BIGINT) AS __tycho_n0, \
             CASE WHEN length(__tycho_j0) <= 4000000 THEN __tycho_j0 END AS __tycho_v0 FROM \
             (SELECT * REPLACE (left(\"tags\") AS \"tags\"), \
             CAST(to_json(CAST(\"tags\" AS VARCHAR[])) AS VARCHAR) AS __tycho_j0 FROM (SELECT * FROM t))"
        );
        // A row with none is read as its page alone.
        assert_eq!(
            beside_sql(&columns[..1], &columns, None, "SELECT * FROM t"),
            "SELECT * FROM (SELECT * FROM t)"
        );
        // A file's own column may start as these do, in any case, one with
        // no tree too.
        let every = [
            ColumnInfo::new("__TYCHO_j0", "VARCHAR"),
            ColumnInfo::new("tags", "VARCHAR[]"),
        ];
        let sql = beside_sql(&every[1..], &every, None, "SELECT * FROM t");
        assert!(sql.contains("EXCLUDE (__tycho__j0)"), "{sql}");
    }

    #[test]
    fn a_level_opens_at_100_lines_then_all_of_them_or_1000_a_press() {
        let level = |count: usize, have: usize| {
            let level = tree("JSON", &texts(count)).level(&[], have).unwrap();
            let places: Vec<usize> = level.lines.iter().map(|line| line.at).collect();
            assert_eq!(places, (have..have + places.len()).collect::<Vec<_>>());
            assert_eq!(level.from, have);
            (places.len(), level.more)
        };
        assert_eq!(level(100, 0), (100, None));
        assert_eq!(level(101, 0), (100, Some("Show all 101".into())));
        assert_eq!(level(101, 100), (1, None));
        assert_eq!(level(1_000, 0), (100, Some("Show all 1,000".into())));
        assert_eq!(level(1_000, 100), (900, None));
        assert_eq!(
            level(1_001, 0),
            (100, Some("Show 901 more of 1,001".into()))
        );
        assert_eq!(
            level(24_000, 0),
            (100, Some("Show 1,000 more of 24,000".into()))
        );
        assert_eq!(
            level(24_000, 100),
            (1_000, Some("Show 1,000 more of 24,000".into()))
        );
        assert_eq!(
            level(24_000, 22_100),
            (1_000, Some("Show 900 more of 24,000".into()))
        );
        assert_eq!(level(24_000, 23_100), (900, None));
        assert_eq!(level(3, 3), (0, None));
        assert_eq!(level(3, 50).0, 0);
    }

    #[test]
    fn a_list_of_numbers_is_its_first_eight_with_its_ends() {
        let list = tree(
            "FLOAT[]",
            "[\"0.5\",\"nan\",null,\"-0.412\",\"inf\",\"1e-07\",\"3\",\"2\",\"0.388\",null]",
        );
        let level = list.level(&[], 0).unwrap();
        assert_eq!(level.what, What::Numbers);
        assert_eq!(
            level.counted,
            "10 numbers, 2 of them NULL, 1 NaN, 1 infinite"
        );
        assert_eq!(level.lines.len(), NUMBERS);
        assert_eq!(level.more.as_deref(), Some("Show all 10"));
        assert_eq!(level.ends, Some(("-0.412".into(), "3".into())));
        assert_eq!(list.level(&[], 8).unwrap().lines.len(), 2);

        let embedding = tree("JSON", &numbers(768)).level(&[], 0).unwrap();
        assert_eq!(embedding.counted, "768 numbers");
        assert_eq!(embedding.more.as_deref(), Some("Show all 768"));
        let long = tree("JSON", &numbers(24_000));
        assert_eq!(
            long.level(&[], 0).unwrap().more.as_deref(),
            Some("Show 1,000 more of 24,000")
        );
        assert_eq!(long.level(&[], 8).unwrap().lines.len(), 1_000);
        // Eight are all of them.
        assert_eq!(tree("JSON", &numbers(8)).level(&[], 0).unwrap().more, None);
        // No finite one has no ends; every one NULL is a list of NULLs; a
        // text or a list among them, a list.
        let nans = tree("JSON", "[NaN,null]").level(&[], 0).unwrap();
        assert_eq!((nans.what, nans.ends), (What::Numbers, None));
        for (data_type, json) in [
            ("DOUBLE[]", "[null,null]"),
            ("JSON", "[1,\"2\"]"),
            ("JSON", "[1,[2]]"),
            ("VARCHAR[]", "[\"1\",\"2\"]"),
        ] {
            let level = tree(data_type, json).level(&[], 0).unwrap();
            assert_eq!((level.what, level.ends), (What::List, None), "{json}");
        }
    }

    #[test]
    fn what_opens_at_first_is_an_object_a_short_list_and_a_list_of_numbers() {
        for (json, opens) in [
            ("{\"a\":1}".to_owned(), true),
            ("{}".into(), false),
            ("[]".into(), false),
            (texts(1), true),
            (texts(20), true),
            (texts(21), false),
            (numbers(5), true),
            (numbers(5_000), true),
        ] {
            let level = tree("JSON", &json).level(&[], 0).unwrap();
            assert_eq!(level.opens, opens, "{} of {json:.40}", level.counted);
        }
    }

    #[test]
    fn a_closed_line_says_what_it_holds_and_an_empty_one_that() {
        let value = tree(
            "JSON",
            r#"{"o":{"a":1,"b":2},"one":{"a":[]},"l":["a","b"],"n":[1,null],"e":[],"f":{},"z":null}"#,
        );
        let level = value.level(&[], 0).unwrap();
        assert_eq!(level.counted, "7 fields");
        let said: Vec<String> = level
            .lines
            .iter()
            .map(|line| match &line.value {
                Shown::Closed { counted } => counted.clone(),
                Shown::Empty { counted } => format!("({counted})"),
                other => format!("{other:?}"),
            })
            .collect();
        assert_eq!(
            said,
            [
                "2 fields",
                "1 field",
                "2 items",
                "2 numbers",
                "(no items)",
                "(no fields)",
                "Null"
            ]
        );
    }

    #[test]
    fn a_path_holds_from_one_row_to_the_next_by_its_keys() {
        let path = [key("model"), key("limits"), Step::At(1)];
        for json in [
            r#"{"model":{"limits":[1,{"x":2}]}}"#,
            r#"{"new":0,"model":{"name":"a","limits":[{},{"x":3},4]}}"#,
        ] {
            let level = tree("JSON", json).level(&path, 0).unwrap();
            assert_eq!(level.counted, "1 field", "{json}");
        }
        // A row without it, or with a plain value or a shorter list there.
        for json in [
            r#"{"other":1}"#,
            r#"{"model":"a"}"#,
            r#"{"model":{"limits":[1]}}"#,
            r#"{"model":{"limits":[1,2]}}"#,
        ] {
            assert_eq!(tree("JSON", json).level(&path, 0), None, "{json}");
        }
    }

    #[test]
    fn a_repeated_key_is_two_lines_each_with_its_own_step() {
        let value = tree("JSON", r#"{"a":[1],"b":0,"a":["x","y"],"\u0061":[2,3,4]}"#);
        let level = value.level(&[], 0).unwrap();
        assert_eq!(level.counted, "4 fields");
        let steps: Vec<Step> = level.lines.iter().map(|line| line.step.clone()).collect();
        assert_eq!(steps[0], key("a"));
        assert_eq!(steps[2], Step::Key("a".into(), 1));
        assert_eq!(steps[3], Step::Key("a".into(), 2));
        for (step, counted) in [(0, "1 number"), (2, "2 items"), (3, "3 numbers")] {
            let level = value.level(&[steps[step].clone()], 0).unwrap();
            assert_eq!(level.counted, counted);
        }
        // Counted among the lines the page has already, too.
        let many = format!("{{\"a\":0,{}\"a\":[1]}}", "\"b\":1,".repeat(150));
        let rest = tree("JSON", &many).level(&[], 100).unwrap();
        assert_eq!(rest.lines.last().unwrap().step, Step::Key("a".into(), 1));
    }

    #[test]
    fn a_step_crosses_as_a_key_or_a_place() {
        for (step, json) in [(Step::Key("a".into(), 1), r#"["a",1]"#), (Step::At(3), "3")] {
            assert_eq!(serde_json::to_string(&step).unwrap(), json);
            assert_eq!(serde_json::from_str::<Step>(json).unwrap(), step);
        }
    }

    #[test]
    fn a_long_text_is_its_first_300_characters_then_10000() {
        let text = |length: usize| {
            let value = tree("VARCHAR[]", &format!("[\"{}\"]", "é".repeat(length)));
            let level = value.level(&[], 0).unwrap();
            let Shown::Leaf { text, quoted, more } = &level.lines[0].value else {
                panic!("a text");
            };
            assert!(quoted);
            let (whole, said) = value.text(&[level.lines[0].step.clone()]).unwrap();
            (
                text.chars().count(),
                more.clone(),
                whole.chars().count(),
                said,
            )
        };
        assert_eq!(text(300), (300, None, 300, None));
        assert_eq!(
            text(1_012),
            (300, Some("Show all 1,012 characters".into()), 1_012, None)
        );
        assert_eq!(
            text(10_000).1.as_deref(),
            Some("Show all 10,000 characters")
        );
        assert_eq!(
            text(48_201),
            (
                300,
                Some("Show the first 10,000 characters".into()),
                10_000,
                Some("The first 10,000 of 48,201 characters.".into())
            )
        );
        // A level has no text, nor has a path that leads nowhere.
        let value = tree("JSON", "[[1],null]");
        for step in [0, 1, 2] {
            assert_eq!(value.text(&[Step::At(step)]), None);
        }
        assert_eq!(value.text(&[]), None);
    }

    #[test]
    fn hostile_text_in_a_key_is_text_and_a_long_one_is_reached_by_its_place() {
        let long = "k".repeat(TEXT + 1);
        let json = format!(
            r#"{{"</script><b>":[1],"\u202e\"{{[,:":[1,2],"":[1,2,3],"{long}":[1,2,3,4]}}"#
        );
        let value = tree("JSON", &json);
        let level = value.level(&[], 0).unwrap();
        let keys: Vec<&str> = level
            .lines
            .iter()
            .map(|line| line.key.as_deref().unwrap())
            .collect();
        let cut = format!("{}…", "k".repeat(TEXT));
        assert_eq!(keys, ["</script><b>", "\u{202e}\"{[,:", "", &cut]);
        assert_eq!(level.lines[3].step, Step::At(3));
        for (at, line) in level.lines.iter().enumerate() {
            let inner = value.level(std::slice::from_ref(&line.step), 0).unwrap();
            assert_eq!(inner.lines.len(), at + 1);
        }
        assert_eq!(value.copy(), json);
    }

    #[test]
    fn a_value_as_deep_as_it_likes_takes_no_stack() {
        let depth = 200_000;
        let value = tree(
            "JSON",
            &format!("{}{}", "[".repeat(depth), "]".repeat(depth)),
        );
        assert_eq!(value.level(&[], 0).unwrap().counted, "1 item");
        let path = vec![Step::At(0); 50];
        assert_eq!(value.level(&path, 0).unwrap().counted, "1 item");
    }

    #[test]
    fn text_that_isnt_json_is_plain_or_a_line_never_a_wrong_level() {
        for json in [
            "",
            " ",
            "[",
            "[1,2",
            "{\"a\":1",
            "[1]]",
            "[1] 2",
            "]",
            "\"a",
            "1",
            "\"[1]\"",
            "[\"a]",
            "[\"a\\",
            "[1}",
            "{'a': 1}",
            "\u{a0}[1]",
            "[1]\u{a0}",
            "\u{2003}{}",
        ] {
            assert_eq!(Held::of("JSON", json.into()), Held::Plain, "{json}");
        }
        // JSON's own white space is around it still.
        let level = tree("JSON", " \t\r\n[1]\n ").level(&[], 0).unwrap();
        assert_eq!(level.counted, "1 number");
        // Its brackets close and its inside is wrong: plain, and inside
        // another, the text as it is.
        for json in ["{\"a\" 1}", "{1:2}", "[1 2]", "[,1]", "{\"a\":}", "[1,,2]"] {
            assert_eq!(Held::of("JSON", json.into()), Held::Plain, "{json}");
            let around = tree("JSON", &format!("[{json}]"));
            let level = around.level(&[], 0).unwrap();
            assert_eq!(
                level.lines[0].value,
                Shown::Leaf {
                    text: json.into(),
                    quoted: false,
                    more: None
                }
            );
        }
        // A long one's press gives the rest of it.
        let long = format!("{{'k': '{}'}}", "x".repeat(400));
        let around = tree("JSON", &format!("[{long}, [\u{a0}]]"));
        let level = around.level(&[], 0).unwrap();
        let Shown::Leaf { more, .. } = &level.lines[0].value else {
            panic!("a leaf");
        };
        assert_eq!(more.as_deref(), Some("Show all 409 characters"));
        assert_eq!(around.text(&[Step::At(0)]), Some((long, None)));
    }

    #[test]
    fn a_number_is_written_bare_where_json_has_a_form_for_it() {
        for (text, json) in [
            ("1", Some("1")),
            ("-0.0", Some("-0.0")),
            ("1e-07", Some("1e-07")),
            (".10", Some("0.10")),
            ("-.05", Some("-0.05")),
            ("nan", None),
            ("-nan", None),
            ("inf", None),
            ("-inf", None),
        ] {
            assert_eq!(bare(text).as_deref(), json, "{text}");
        }
        // What the copy writes of a typed value, any JSON parser reads.
        let value = tree(
            "STRUCT(a DECIMAL(2,2)[], b BOOLEAN, c VARCHAR, d DOUBLE[], e VARCHAR)",
            r#"{"a":[".10","-.05",null],"b":"true","c":"true","d":["nan","-nan","inf","-inf"],"e":"nan"}"#,
        );
        let copy = value.copy();
        assert_eq!(
            copy,
            r#"{"a":[0.10,-0.05,null],"b":true,"c":"true","d":["NaN","NaN","Infinity","-Infinity"],"e":"nan"}"#
        );
        assert!(serde_json::from_str::<serde_json::Value>(&copy).is_ok());
    }

    #[test]
    fn a_value_past_the_limit_says_its_length() {
        assert_eq!(
            past_words(12_400_000),
            "12,400,000 characters: too long to open as a tree."
        );
    }
}
