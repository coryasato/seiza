//! The command bar's grammar: one parser for a typed line and an agent's
//! JSON, both read to the same steps (`docs/DECISIONS.md`, "Scope",
//! 2026-11-21, "A command is a verb, then a column, then its parts").
//!
//! A typed line is a verb, then its parts: `filter inclination_deg >= 90`,
//! `filter owner in US, CN`, `sort launch_date desc`, `clear filters`,
//! `find starlink`, `pin mag`, `unpin "launch date"`, `hide nst, dmin, rms`,
//! `show all`, `jump 1,204`, `undo`; `group launch_date by year, owner
//! sum(mass_kg)`, a pivot's `group country across orbit` (one more column,
//! its values across the top; `across` is one of the grammar's words),
//! `rows Geosynchronous` and `rows all` in a grouped view, `rows China,
//! "Low Earth"` for a pivot's cell, `duplicates name, launch_date`; `read
//! order_id as text, dates day first` for how a CSV is read, its words
//! read inside `read` alone ([`ReadChange`]). A column's name is bare, or in double
//! quotes with a quote inside written twice; it's matched without regard
//! to case ([`plan`]). A filter's value is read as its column's type once
//! the column is known ([`plan`]): text in double quotes when it holds a
//! space or a comma. JSON names the same verbs as keys, `{"filter":
//! {"column": "inclination_deg", "op": ">=", "value": 90}}`, `{"hide":
//! ["nst", "dmin"]}`, several steps under `"actions"`. The bar runs the
//! verbs the controller can do today; every other verb of the grammar is
//! answered with the goal it comes with ([`LATER`]), and a line that opens
//! with no verb and reads as words is a sentence, which Tycho doesn't read
//! (2026-11-24, "The first command bar runs what the controller can do
//! today").
//!
//! [`plan`] checks the steps against the open file, all or none;
//! [`complete`] says what's being typed and what matches.

pub(crate) mod complete;
pub mod plan;

pub use complete::{Completion, Item, Part, Preview, complete, verdict};
pub use plan::{Catalog, Checked, Plan, Refusal, plan, rows_opened};

use crate::catalog::{self, Entry};
use crate::filter::{Arity, Direction, Op, Value, Values};
use crate::group::Period;
use crate::instructions;
use crate::read::{DateOrder, Delimiter, FirstRow, Numbers};

/// A verb the bar runs now, with what it does (completion's hint).
pub const VERBS: &[(&str, &str)] = &[
    ("filter", "Keep the rows that match"),
    ("sort", "Sort the rows by a column"),
    ("find", "Find text in every row"),
    ("pin", "Pin a column"),
    ("unpin", "Unpin a column"),
    ("hide", "Hide columns"),
    ("show", "Show hidden columns"),
    ("jump", "Jump to a row"),
    ("clear", "Clear filters or the sort"),
    ("group", "Group the rows by columns"),
    ("rows", "Open a group's rows"),
    ("read", "Read a CSV or a sheet differently"),
    ("export", "Save the view as a file"),
    ("sql", "The view as SQL, to copy"),
    ("undo", "Go back one step"),
];

/// The grammar's other verbs, each with the goal that builds it (`PLAN.md`).
pub const LATER: &[(&str, &str)] = &[];

/// The grammar's own words besides its verbs: a column named one is
/// written in quotes (`sort "desc"`).
const WORDS: &[&str] = &[
    "asc", "desc", "all", "filters", "and", "is", "null", "not", "between", "contains", "starts",
    "in", "count", "sum", "avg", "min", "max", "open", "by", "across",
];

/// One step of an action, as written: names not yet matched to columns.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Pin(Name),
    Unpin(Name),
    /// One or more columns, in the order written.
    Hide(Vec<Name>),
    Show(Vec<Name>),
    /// `show all`: every hidden column.
    ShowAll,
    /// The row's number as written (`jump.rs` reads it against the rows).
    Jump(String),
    /// A filter: its column, a period of it if written (`by year`), its
    /// operator, and its value or values.
    Filter {
        column: Name,
        period: Option<Period>,
        op: Op,
        value: Given,
    },
    /// The sort: none written takes the column's first direction.
    Sort {
        column: Name,
        direction: Option<Direction>,
    },
    Clear(Clear),
    /// Find's term, as written.
    Find(String),
    /// A catalog entry's question of a column: its count as written, if
    /// the entry takes one and it's given.
    Ask {
        entry: &'static Entry,
        column: Name,
        count: Option<String>,
    },
    /// `group`: its keys, a pivot's spread (`across orbit`), then its
    /// summaries beside the count.
    Group {
        keys: Vec<KeyWritten>,
        across: Option<AcrossWritten>,
        summaries: Vec<SummaryWritten>,
    },
    /// `rows`: a group's value for each of the grouped view's keys; in a
    /// pivot's view, one more names a cell by its column.
    Rows(Vec<RowValue>),
    /// `rows all`: every group's rows.
    RowsAll,
    /// `duplicates`: the columns whose values repeat together.
    Duplicates(Vec<Name>),
    /// `read`: what changes of how the CSV is read, in the order written.
    /// The rest of its reading stays.
    Read(Vec<ReadChange>),
    /// `export csv`, `export xlsx`, `export parquet`, `export jsonl`: the view saved as a file. On a line
    /// of its own, never a step of an action of several.
    Export(crate::export::Format),
    /// `sql`: the view's SQL in the log, to copy.
    Sql,
    Undo,
}

/// One change to how a CSV is read, as `read` writes it between commas:
/// `order_id as text`, `postal_code as numbers`, `launch_date as found`,
/// `dates day first`, `numbers decimal comma` (or `as found`), `delimiter
/// semicolon`, `first row as data`, and `as found` alone for no correction
/// at all. These words are read inside `read` alone, so a column named
/// `dates` needs no quotes elsewhere; here, a column is the words before
/// `as text`, `as numbers`, or `as found`, but for `numbers as found`,
/// which is the setting (the column is `"numbers" as found`).
#[derive(Debug, Clone, PartialEq)]
pub enum ReadChange {
    Column {
        column: Name,
        read: ColumnAs,
    },
    Dates(DateOrder),
    /// None: as found.
    Numbers(Option<Numbers>),
    Delimiter(Delimiter),
    FirstRow(FirstRow),
    /// A sheet's row, from 1, that names its columns; 0 for none
    /// (`header row 4`, `header none`).
    Header(u32),
    /// Another sheet of the open workbook, by its name: a choice, not a
    /// correction, written alone (`sheet "March"`).
    Sheet(String),
    AsFound,
}

/// What a column is read as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnAs {
    Text,
    Numbers,
    /// A sheet's column alone: a CSV's dates are read by their order.
    Dates,
    /// The sniffer's own type, or the cells' own kinds.
    Found,
}

impl ColumnAs {
    pub const ALL: [Self; 4] = [Self::Text, Self::Numbers, Self::Dates, Self::Found];

    pub fn word(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Numbers => "numbers",
            Self::Dates => "dates",
            Self::Found => "found",
        }
    }

    pub fn read(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|read| read.word().eq_ignore_ascii_case(word))
    }
}

/// The words that open one of `read`'s settings: a column named one is
/// written in quotes inside `read`.
pub(crate) const READ_WORDS: &[&str] = &[
    "dates",
    "numbers",
    "delimiter",
    "first",
    "as",
    "header",
    "sheet",
];

/// A column's name as `read` writes it: in quotes where [`quote`] writes
/// them, or where it reads as one of `read`'s own words.
pub(crate) fn read_name(name: &str) -> String {
    if READ_WORDS
        .iter()
        .any(|word| word.eq_ignore_ascii_case(name))
    {
        quoted(name)
    } else {
        quote(name)
    }
}

impl ReadChange {
    /// As a command writes it, `name` for a column's.
    pub(crate) fn written_as(&self, name: &str) -> String {
        match self {
            Self::Column { read, .. } => format!("{} as {}", read_name(name), read.word()),
            Self::Dates(order) => format!("dates {} first", order.word()),
            Self::Numbers(Some(numbers)) => format!("numbers decimal {}", numbers.word()),
            Self::Numbers(None) => "numbers as found".into(),
            Self::Delimiter(delimiter) => format!("delimiter {}", delimiter.word()),
            Self::FirstRow(row) => format!("first row as {}", row.word()),
            Self::Header(0) => "header none".into(),
            Self::Header(row) => format!("header row {row}"),
            Self::Sheet(sheet) => format!("sheet {}", quoted(sheet)),
            Self::AsFound => "as found".into(),
        }
    }

    /// In words, `name` for a column's.
    pub(crate) fn words_as(&self, name: &str) -> String {
        match self {
            Self::Column {
                read: ColumnAs::Found,
                ..
            } => format!("{} as Tycho found it", said(name)),
            Self::Column { read, .. } => format!("{} as {}", said(name), read.word()),
            Self::Dates(order) => format!("dates {} first", order.word()),
            Self::Numbers(Some(Numbers::DecimalComma)) => {
                "numbers with a decimal comma (1.234,56)".into()
            }
            Self::Numbers(Some(Numbers::DecimalPoint)) => {
                "numbers with a decimal point (1,234.56)".into()
            }
            Self::Numbers(None) => "numbers as Tycho found them".into(),
            Self::Delimiter(delimiter) => format!("fields split at each {}", delimiter.word()),
            Self::FirstRow(FirstRow::Names) => "the first row as the columns' names".into(),
            Self::FirstRow(FirstRow::Data) => "the first row as data".into(),
            Self::Header(0) => "no row as the columns' names".into(),
            Self::Header(row) => format!(
                "row {} as the columns' names",
                crate::dataset::format_count((*row).into())
            ),
            Self::Sheet(sheet) => format!("the sheet {}", said(sheet)),
            Self::AsFound => "everything as Tycho found it".into(),
        }
    }

    fn name(&self) -> &str {
        match self {
            Self::Column { column, .. } => &column.text,
            _ => "",
        }
    }
}

/// `read`'s line of its changes, each as written.
pub(crate) fn read_line(changes: &[String]) -> String {
    format!("read {}", changes.join(", "))
}

/// `read`'s words: "Read order_id as text and dates day first".
pub(crate) fn read_words(changes: &[String]) -> String {
    format!("Read {}", list(changes.iter().map(String::as_str), "and"))
}

/// A grouping's key as written: its column, and its period if written
/// (`launch_date by year`).
#[derive(Debug, Clone, PartialEq)]
pub struct KeyWritten {
    pub column: Name,
    pub period: Option<Period>,
}

/// A pivot's spread as written: its column, its period if written
/// (`across launch_date by year`), and the values JSON carried, if any
/// (untrusted: `crate::group::Across::carried`).
#[derive(Debug, Clone, PartialEq)]
pub struct AcrossWritten {
    pub column: Name,
    pub period: Option<Period>,
    pub values: Option<Vec<Value>>,
}

/// A summary as written: its function (`sum`), and its column, none for
/// `count`.
#[derive(Debug, Clone, PartialEq)]
pub struct SummaryWritten {
    pub function: String,
    pub column: Option<Name>,
}

impl SummaryWritten {
    /// In a reply's words: `sum("mass_kg")`.
    pub(crate) fn said(&self) -> String {
        match &self.column {
            None => self.function.clone(),
            Some(column) => summary_said(&self.function, &column.text),
        }
    }

    /// As a command writes it: `count`, `sum(mass_kg)`.
    fn written(&self) -> String {
        match &self.column {
            None => self.function.clone(),
            Some(column) => summary_written(&self.function, &column.text),
        }
    }
}

/// A group's value as given to `rows`: a typed word (read as its key's
/// type once the grouped view is known), bare or in quotes (a pivot's
/// cell tells the bare `other`, its "Other" column, from the text),
/// JSON's, a null group, or JSON's `{"other": true}`, a pivot's "Other".
#[derive(Debug, Clone, PartialEq)]
pub enum RowValue {
    Typed(String),
    Quoted(String),
    Json(Value),
    Null,
    Other,
}

impl RowValue {
    /// In a reply's words: the file's text said ([`said`]).
    pub(crate) fn said(&self) -> String {
        match self {
            Self::Typed(word) | Self::Quoted(word) => said(word),
            Self::Json(value) => value_said(value),
            Self::Null => "null".into(),
            Self::Other => "other".into(),
        }
    }

    fn written(&self) -> String {
        match self {
            Self::Typed(word) => quote(word),
            Self::Quoted(word) => quoted(word),
            Self::Json(value) => value_written(value),
            Self::Null => "null".into(),
            Self::Other => "other".into(),
        }
    }
}

/// A filter's value or values as given: a typed line's words, read as the
/// column's type once it's known ([`plan`]), or JSON's.
#[derive(Debug, Clone, PartialEq)]
pub enum Given {
    Typed(Vec<String>),
    /// A typed list holding a bare `null`, which is NULL (`None`); the
    /// quoted `"null"` is text, as every other word is.
    Listed(Vec<Option<String>>),
    Json(Values),
}

/// What `clear` removes.
#[derive(Debug, Clone, PartialEq)]
pub enum Clear {
    /// Every filter on one column.
    Filter(Name),
    Filters,
    Sort,
    /// Every filter and the sort.
    All,
}

/// A column's name as written. Two are equal when they name the same
/// thing: a typed line's `"launch date"` and JSON's are one name, so
/// whether it was typed in quotes ([`Name::quoted`]) isn't compared.
#[derive(Debug, Clone)]
pub struct Name {
    pub text: String,
    /// Several bare words read as one name (`pin launch date`): matched if
    /// the file has it, else answered that a name with a space goes in
    /// quotes.
    pub spaced: bool,
    /// Typed in double quotes: in a pivot's view, a quoted name is a
    /// value's column before it's one of Tycho's own (`"null"` the text,
    /// `null` NULL's column).
    pub quoted: bool,
    /// JSON's column written as its number, its place in the file counted
    /// from 1, as the context lists it: `text` is its digits until the plan
    /// names it ([`plan`]). The typed line has no such name: there `14` is
    /// a column named so.
    pub number: Option<usize>,
}

impl PartialEq for Name {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text && self.spaced == other.spaced && self.number == other.number
    }
}

impl Name {
    pub(crate) fn bare(text: impl Into<String>) -> Self {
        Self::word(text, false)
    }

    /// One word, as typed: bare, or in quotes.
    fn word(text: impl Into<String>, quoted: bool) -> Self {
        Self {
            text: text.into(),
            spaced: false,
            quoted,
            number: None,
        }
    }

    /// A column written as its number.
    fn numbered(number: usize) -> Self {
        Self {
            text: number.to_string(),
            spaced: false,
            quoted: false,
            number: Some(number),
        }
    }
}

/// What a JSON column's part says: a column's name, or its number, a whole
/// number from 1 (`1.0` taken as `jump` takes a row); None for anything
/// else, which each reader refuses in its own words.
fn json_column(value: &serde_json::Value) -> Option<Result<Name, String>> {
    match value {
        serde_json::Value::String(name) => Some(Ok(Name::bare(name.clone()))),
        serde_json::Value::Number(number) => {
            let whole = number.as_u64().or_else(|| {
                number
                    .as_f64()
                    .filter(|float| float.fract() == 0.0 && *float >= 0.0 && *float < 1e15)
                    .map(|float| float as u64)
            });
            Some(match whole.and_then(|whole| usize::try_from(whole).ok()) {
                Some(number) if number >= 1 => Ok(Name::numbered(number)),
                _ => Err(format!(
                    "{number} isn't a column's number: a column's number is a whole number from 1, its place in the file."
                )),
            })
        }
        _ => None,
    }
}

impl Step {
    /// Every column's name the step holds, to name a column written as its
    /// number ([`plan`]), a summary's among them.
    pub(crate) fn names_mut(&mut self) -> Vec<&mut Name> {
        match self {
            Self::Pin(name) | Self::Unpin(name) => vec![name],
            Self::Hide(names) | Self::Show(names) | Self::Duplicates(names) => {
                names.iter_mut().collect()
            }
            Self::Filter { column, .. }
            | Self::Sort { column, .. }
            | Self::Ask { column, .. }
            | Self::Clear(Clear::Filter(column)) => vec![column],
            Self::Group {
                keys,
                across,
                summaries,
            } => keys
                .iter_mut()
                .map(|key| &mut key.column)
                .chain(across.iter_mut().map(|across| &mut across.column))
                .chain(
                    summaries
                        .iter_mut()
                        .filter_map(|summary| summary.column.as_mut()),
                )
                .collect(),
            Self::Read(changes) => changes
                .iter_mut()
                .filter_map(|change| match change {
                    ReadChange::Column { column, .. } => Some(column),
                    _ => None,
                })
                .collect(),
            Self::ShowAll
            | Self::Jump(_)
            | Self::Clear(_)
            | Self::Find(_)
            | Self::Rows(_)
            | Self::RowsAll
            | Self::Export(_)
            | Self::Sql
            | Self::Undo => Vec::new(),
        }
    }

    /// The step's plain words, its name as written.
    pub fn words(&self) -> String {
        match self {
            Self::Pin(name) => format!("Pin {}", said(&name.text)),
            Self::Unpin(name) => format!("Unpin {}", said(&name.text)),
            Self::Hide(names) => format!("Hide {}", spoken(names)),
            Self::Show(names) => format!("Show {}", spoken(names)),
            Self::ShowAll => "Show all hidden columns".into(),
            Self::Jump(row) => format!("Jump to row {}", row.trim()),
            Self::Filter {
                column,
                period,
                op,
                value,
            } => format!(
                "Keep rows where {}{} {op}{}",
                said(&column.text),
                period.map_or(String::new(), |period| format!(" ({period})")),
                given_said(*op, value)
            ),
            Self::Sort { column, direction } => format!(
                "Sort by {}{}",
                said(&column.text),
                direction.map_or(String::new(), |direction| format!(
                    ", {}",
                    direction.as_str()
                ))
            ),
            Self::Clear(Clear::Filter(column)) => {
                format!("Clear the filters on {}", said(&column.text))
            }
            Self::Clear(Clear::Filters) => "Clear the filters".into(),
            Self::Clear(Clear::Sort) => "Clear the sort".into(),
            Self::Clear(Clear::All) => "Clear the filters and the sort".into(),
            Self::Find(term) => format!("Find {}", said(term)),
            Self::Ask {
                entry,
                column,
                count,
            } => entry.words(&said(&column.text), entry.count_of(count.as_deref())),
            Self::Group {
                keys,
                across,
                summaries,
            } => group_words(
                &keys
                    .iter()
                    .map(|key| key_said(&key.column.text, key.period))
                    .collect::<Vec<_>>(),
                across
                    .as_ref()
                    .map(|across| key_said(&across.column.text, across.period))
                    .as_deref(),
                &summaries
                    .iter()
                    .map(SummaryWritten::said)
                    .collect::<Vec<_>>(),
            ),
            Self::Rows(values) => {
                rows_words(&values.iter().map(RowValue::said).collect::<Vec<_>>())
            }
            Self::RowsAll => ROWS_ALL_WORDS.into(),
            Self::Duplicates(names) => format!("Find the repeated values of {}", spoken(names)),
            Self::Read(changes) => read_words(
                &changes
                    .iter()
                    .map(|change| change.words_as(change.name()))
                    .collect::<Vec<_>>(),
            ),
            Self::Export(format) => export_words(*format),
            Self::Sql => SQL_WORDS.into(),
            Self::Undo => "Undo".into(),
        }
    }

    /// The step as a command line, its name as written.
    pub fn written(&self) -> String {
        match self {
            Self::Pin(name) => format!("pin {}", quote(&name.text)),
            Self::Unpin(name) => format!("unpin {}", quote(&name.text)),
            Self::Hide(names) => format!("hide {}", listed(names)),
            Self::Show(names) => format!("show {}", listed(names)),
            Self::ShowAll => "show all".into(),
            Self::Jump(row) => format!("jump {}", row.trim()),
            Self::Filter {
                column,
                period,
                op,
                value,
            } => format!(
                "filter {}{} {op}{}",
                quote(&column.text),
                period.map_or(String::new(), |period| format!(" by {period}")),
                given(*op, value)
            ),
            Self::Sort { column, direction } => format!(
                "sort {}{}",
                quote(&column.text),
                direction.map_or(String::new(), |direction| format!(
                    " {}",
                    direction.as_str()
                ))
            ),
            Self::Clear(Clear::Filter(column)) => format!("clear filter {}", quote(&column.text)),
            Self::Clear(Clear::Filters) => "clear filters".into(),
            Self::Clear(Clear::Sort) => "clear sort".into(),
            Self::Clear(Clear::All) => "clear all".into(),
            Self::Find(term) => format!("find {}", quote(term)),
            Self::Ask {
                entry,
                column,
                count,
            } => format!(
                "{} {}{}",
                entry.name,
                quote(&column.text),
                count
                    .as_deref()
                    .map_or(String::new(), |count| format!(" {}", count.trim()))
            ),
            Self::Group {
                keys,
                across,
                summaries,
            } => group_line(
                &keys
                    .iter()
                    .map(|key| key_written(&key.column.text, key.period, " by "))
                    .collect::<Vec<_>>(),
                across
                    .as_ref()
                    .map(|across| key_written(&across.column.text, across.period, " by "))
                    .as_deref(),
                &summaries
                    .iter()
                    .map(SummaryWritten::written)
                    .collect::<Vec<_>>(),
            ),
            Self::Rows(values) => format!(
                "rows {}",
                values
                    .iter()
                    .map(RowValue::written)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::RowsAll => "rows all".into(),
            Self::Duplicates(names) => format!("duplicates {}", listed(names)),
            Self::Read(changes) => read_line(
                &changes
                    .iter()
                    .map(|change| change.written_as(change.name()))
                    .collect::<Vec<_>>(),
            ),
            Self::Export(format) => format!("export {}", format.as_str()),
            Self::Sql => "sql".into(),
            Self::Undo => "undo".into(),
        }
    }
}

/// `sql`'s words.
pub const SQL_WORDS: &str = "Write the view as SQL, to copy";

/// `export`'s words, before the view's file is known.
pub fn export_words(format: crate::export::Format) -> String {
    let a = match format {
        crate::export::Format::Xlsx => "an",
        _ => "a",
    };
    format!("Save the view as {a} {} file", format.label())
}

/// `sql`'s refusal of anything after it: it takes no query.
pub const SQL_FORM: &str = "sql takes nothing: {\"sql\": {}}.";

/// `export`'s refusal of anything but a format after it.
pub const EXPORT_FORM: &str =
    "export takes a format: export csv, export xlsx, export parquet, or export jsonl.";

/// The same, of a step written as JSON.
const EXPORT_JSON_FORM: &str = r#"export takes a format: {"export": "csv"}, {"export": "xlsx"}, {"export": "parquet"}, or {"export": "jsonl"}."#;

/// `rows all`'s words.
pub const ROWS_ALL_WORDS: &str = "Show every row of the groups in view";

/// A key as a command writes it, its period after `between`: `launch_date
/// by year`.
fn key_written(column: &str, period: Option<Period>, between: &str) -> String {
    match period {
        Some(period) => format!("{}{between}{period}", quote(column)),
        None => quote(column),
    }
}

/// A key in a reply's words: `"launch_date" (year)`.
pub(crate) fn key_said(column: &str, period: Option<Period>) -> String {
    match period {
        Some(period) => format!("{} ({period})", said(column)),
        None => said(column),
    }
}

/// `group`'s line: its keys between commas, a pivot's spread after
/// `across`, then its summaries.
pub(crate) fn group_line(keys: &[String], across: Option<&str>, summaries: &[String]) -> String {
    let mut line = format!("group {}", keys.join(", "));
    if let Some(across) = across {
        line.push_str(" across ");
        line.push_str(across);
    }
    for summary in summaries {
        line.push(' ');
        line.push_str(summary);
    }
    line
}

/// `group`'s words: "Group by orbit and owner, with sum(mass_kg)"; a
/// pivot's, "Group by country across orbit".
pub(crate) fn group_words(keys: &[String], across: Option<&str>, summaries: &[String]) -> String {
    let mut words = format!("Group by {}", list(keys.iter().map(String::as_str), "and"));
    if let Some(across) = across {
        words.push_str(" across ");
        words.push_str(across);
    }
    if !summaries.is_empty() {
        words.push_str(&format!(
            ", with {}",
            list(summaries.iter().map(String::as_str), "and")
        ));
    }
    words
}

/// A pivot's cell's `rows`' words: "Show the rows of China in Low Earth".
pub(crate) fn cell_words(values: &[String], column: &str) -> String {
    format!(
        "Show the rows of {} in {column}",
        list(values.iter().map(String::as_str), "and")
    )
}

/// `rows`' words: "Show the rows of the group Geosynchronous".
pub(crate) fn rows_words(values: &[String]) -> String {
    format!(
        "Show the rows of the group {}",
        list(values.iter().map(String::as_str), "and")
    )
}

/// A filter's values as a command writes them after its operator, with
/// the space before them: ` 90`, ` 1 and 10`, ` mb, mww`, none for `is
/// null`.
pub fn values_written(op: Op, values: &[String]) -> String {
    match (op.arity(), values) {
        (_, []) => String::new(),
        (Arity::Two, [low, high]) => format!(" {low} and {high}"),
        (_, values) => format!(" {}", values.join(", ")),
    }
}

/// The command a filter editor's fields make: `filter <column> <op>
/// <values>`, column `column` of `columns` (its index), `op` as the grammar
/// reads it, and each value as typed, read as the column's type and quoted
/// where it needs to be, so a value with a space, a comma, or a quote
/// reaches the plan whole. None with no such column or operator. The plan
/// checks what it makes (an empty value, a value not the column's type).
pub fn filter_line(
    columns: &[seiza_duckdb::sql::ColumnInfo],
    column: usize,
    op: &str,
    values: &[String],
) -> Option<String> {
    let info = columns.get(column)?;
    let op = Op::read(op)?;
    let values: Vec<String> = values
        .iter()
        .enumerate()
        .map(|(at, value)| value_written(&crate::filter::typed_in(info, op, at, value)))
        .collect();
    Some(format!(
        "filter {} {op}{}",
        quote(&info.name),
        values_written(op, &values)
    ))
}

/// A filter as its command writes it after `filter`: `order_id > 48220`.
pub fn filter_written(filter: &crate::filter::Filter) -> String {
    use crate::filter::Values;

    let values: Vec<String> = match &filter.value {
        Values::None => Vec::new(),
        Values::One(value) => vec![value_written(value)],
        Values::Many(values) => values.iter().map(value_written).collect(),
    };
    let by = filter
        .period
        .map(|period| format!(" by {period}"))
        .unwrap_or_default();
    format!(
        "{}{by} {}{}",
        quote(&filter.column),
        filter.op,
        values_written(filter.op, &values)
    )
}

/// The command a group editor's fields make (Grouping 4): its keys, each
/// column `columns`' index and its period as the grammar spells it, and its
/// values beside the count, each a function and its column's index. The
/// count is always a grouping's first value: written first when others
/// follow it (`group launch_date by year, country count sum(mass_kg)`),
/// left out alone (`group country`). Its Pivot field (`across`: a column
/// and its period) is written after the keys: `group country across
/// orbit`. None with no key, or a column, a
/// period, or a function the grammar hasn't; the plan checks the rest (a
/// period a column doesn't take, a function its column's type doesn't, a
/// pivot's second value).
pub fn group_editor_line(
    columns: &[seiza_duckdb::sql::ColumnInfo],
    keys: &[(usize, Option<&str>)],
    across: Option<(usize, Option<&str>)>,
    values: &[(&str, usize)],
) -> Option<String> {
    if keys.is_empty() {
        return None;
    }
    let key = |&(column, period): &(usize, Option<&str>)| {
        let name = &columns.get(column)?.name;
        let period = match period {
            Some(period) => Some(Period::read(period)?),
            None => None,
        };
        Some(key_written(name, period, " by "))
    };
    let keys = keys.iter().map(key).collect::<Option<Vec<_>>>()?;
    let across = match &across {
        Some(across) => Some(key(across)?),
        None => None,
    };
    let mut summaries = Vec::new();
    for &(function, column) in values {
        let function = function.to_ascii_lowercase();
        if !crate::group::Summary::FUNCTIONS.contains(&function.as_str()) {
            return None;
        }
        let name = &columns.get(column)?.name;
        summaries.push(
            SummaryWritten {
                function,
                column: Some(Name::bare(name.clone())),
            }
            .written(),
        );
    }
    if !summaries.is_empty() {
        summaries.insert(0, "count".into());
    }
    Some(group_line(&keys, across.as_deref(), &summaries))
}

/// The command the group editor's duplicates form makes of its columns
/// (indices into `columns`): `duplicates name, orbit`, each name quoted
/// where it needs to be. None with no column, or one `columns` doesn't
/// have.
pub fn duplicates_editor_line(
    columns: &[seiza_duckdb::sql::ColumnInfo],
    keys: &[usize],
) -> Option<String> {
    if keys.is_empty() {
        return None;
    }
    let names = keys
        .iter()
        .map(|&column| Some(Name::bare(columns.get(column)?.name.clone())))
        .collect::<Option<Vec<_>>>()?;
    Some(format!("duplicates {}", listed(&names)))
}

/// The command "Read it differently…" makes (Read 2): what changed from
/// `from`, the reading the editor opened on, to `to`, its fields now, each
/// as `read` writes it: the delimiter, the first row, the dates, the
/// numbers, then each column put on "Read as text" or "Read as numbers"
/// and each taken off either (`as found`). A new delimiter or first row
/// opens the file anew, so no column is named beside it (the plan refuses
/// one): the page keeps the columns' fields still while either is changed.
/// None where nothing changed.
pub fn read_editor_line(
    from: &crate::read::Settings,
    to: &crate::read::Settings,
) -> Option<String> {
    let mut changes: Vec<ReadChange> = Vec::new();
    if to.delimiter != from.delimiter
        && let Some(delimiter) = to.delimiter
    {
        changes.push(ReadChange::Delimiter(delimiter));
    }
    if to.first_row != from.first_row {
        changes.push(ReadChange::FirstRow(to.first_row));
    }
    let anew = !changes.is_empty();
    if to.dates != from.dates
        && let Some(order) = to.dates
    {
        changes.push(ReadChange::Dates(order));
    }
    if to.numbers != from.numbers {
        changes.push(ReadChange::Numbers(to.numbers));
    }
    if !anew {
        let column = |name: &String, read| ReadChange::Column {
            column: Name::bare(name.clone()),
            read,
        };
        let on = |name: &String| to.as_text.contains(name) || to.as_numbers.contains(name);
        for name in &to.as_text {
            if !from.as_text.contains(name) {
                changes.push(column(name, ColumnAs::Text));
            }
        }
        for name in &to.as_numbers {
            if !from.as_numbers.contains(name) {
                changes.push(column(name, ColumnAs::Numbers));
            }
        }
        for name in from.as_text.iter().chain(&from.as_numbers) {
            if !on(name) {
                changes.push(column(name, ColumnAs::Found));
            }
        }
    }
    if changes.is_empty() {
        return None;
    }
    let written: Vec<String> = changes
        .iter()
        .map(|change| change.written_as(change.name()))
        .collect();
    Some(read_line(&written))
}

/// The command a sheet's "Read it differently…" makes (Excel 11 and 12):
/// what changed from `from`, how the sheet is read as the editor opened, to
/// `to`, its fields now. Another header's row is written alone, since it
/// makes new columns (the page keeps the columns' fields still under it);
/// else each column put on a list, then each taken off every one (`as
/// found`). None where nothing changed.
pub fn sheet_editor_line(
    from: &crate::xlsx::Settings,
    to: &crate::xlsx::Settings,
) -> Option<String> {
    let mut changes: Vec<ReadChange> = Vec::new();
    if to.header != from.header {
        changes.push(ReadChange::Header(to.header));
    } else {
        let column = |name: &String, read| ReadChange::Column {
            column: Name::bare(name.clone()),
            read,
        };
        let lists = |of: &crate::xlsx::Settings| {
            [
                (ColumnAs::Text, of.as_text.clone()),
                (ColumnAs::Numbers, of.as_numbers.clone()),
                (ColumnAs::Dates, of.as_dates.clone()),
            ]
        };
        let (was, now) = (lists(from), lists(to));
        for ((read, names), (_, had)) in now.iter().zip(&was) {
            for name in names.iter().filter(|name| !had.contains(name)) {
                changes.push(column(name, *read));
            }
        }
        let on = |name: &String| now.iter().any(|(_, names)| names.contains(name));
        for (_, had) in &was {
            for name in had.iter().filter(|name| !on(name)) {
                changes.push(column(name, ColumnAs::Found));
            }
        }
    }
    if changes.is_empty() {
        return None;
    }
    let written: Vec<String> = changes
        .iter()
        .map(|change| change.written_as(change.name()))
        .collect();
    Some(read_line(&written))
}

/// A value as a command writes it: text quoted where it needs to be
/// ([`quote`]), a number or a boolean as JSON writes it.
pub fn value_written(value: &Value) -> String {
    match value {
        Value::Text(text) => quote(text),
        other => other.to_string(),
    }
}

/// A value in a reply's words: text said ([`said`]), a number or a boolean
/// as JSON writes it.
pub fn value_said(value: &Value) -> String {
    match value {
        Value::Text(text) => said(text),
        other => other.to_string(),
    }
}

/// The values given, in a reply's words.
fn given_said(op: Op, given: &Given) -> String {
    let values: Vec<String> = match given {
        Given::Typed(words) => words.iter().map(|word| said(word)).collect(),
        Given::Listed(words) => words
            .iter()
            .map(|word| word.as_deref().map_or_else(|| "null".into(), said))
            .collect(),
        Given::Json(Values::None) => Vec::new(),
        Given::Json(Values::One(value)) => vec![value_said(value)],
        Given::Json(Values::Many(values)) => values.iter().map(value_said).collect(),
    };
    values_written(op, &values)
}

/// The values given, as a command writes them.
fn given(op: Op, given: &Given) -> String {
    let values: Vec<String> = match given {
        Given::Typed(words) => words.iter().map(|word| quote(word)).collect(),
        Given::Listed(words) => words
            .iter()
            .map(|word| word.as_deref().map_or_else(|| "null".into(), quote))
            .collect(),
        Given::Json(Values::None) => Vec::new(),
        Given::Json(Values::One(value)) => vec![value_written(value)],
        Given::Json(Values::Many(values)) => values.iter().map(value_written).collect(),
    };
    values_written(op, &values)
}

/// Names as a command writes them: `nst, dmin, rms`.
pub fn listed(names: &[Name]) -> String {
    names
        .iter()
        .map(|name| quote(&name.text))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Names in words: `"nst", "dmin", and "rms"`.
fn spoken(names: &[Name]) -> String {
    let quoted: Vec<String> = names.iter().map(|name| said(&name.text)).collect();
    list(quoted.iter().map(String::as_str), "and")
}

/// Where an action's steps came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Typed,
    Json,
}

/// What a line reads as.
#[derive(Debug, Clone, PartialEq)]
pub enum Parsed {
    /// Nothing typed.
    Empty,
    Action {
        steps: Vec<Step>,
        form: Form,
    },
    /// Words, not a command: Tycho reads no sentences.
    Sentence,
    /// A verb of the grammar not built yet, with its goal; `step` is its
    /// place in a JSON action of several.
    Later {
        verb: &'static str,
        goal: &'static str,
        step: Option<usize>,
    },
    /// `open`: another file opens from the bar's list, not a typed name.
    Open,
    /// Not a command, and why.
    Error(String),
}

/// The most characters a line holds, typed, pasted, or an agent's JSON:
/// every key reads it whole (`complete`), so a longer one is refused as
/// it comes in, never read.
pub const LINE_MOST: usize = 10_000;

/// The answer to a line longer than [`LINE_MOST`].
pub const TOO_LONG: &str =
    "That line is too long: Tycho reads a command of at most 10,000 characters.";

/// Whether `text` is longer than [`LINE_MOST`] characters.
pub fn too_long(text: &str) -> bool {
    text.len() > LINE_MOST && text.chars().nth(LINE_MOST).is_some()
}

/// The most characters of one word a refusal says back: a name or a value
/// typed or pasted, cut with "…" past it.
const WORD_MOST: usize = 60;

/// The most characters of one pair of quotes [`said`] writes: 60 of the
/// text's, each at most a pair of `\u` escapes, then "…", in its quotes.
const SAID_LONGEST: usize = SAID_MOST * 12 + 3;

/// `text`, a refusal's words, with each word longer than [`WORD_MOST`] cut:
/// only what was typed is that long, and the sentence around it is kept.
/// A run in double quotes is [`said`]'s, cut already, and is kept whole up
/// to the longest one `said` writes (a quote written twice closes and opens
/// it again), past which it's cut too.
pub(crate) fn cut_words(text: &str) -> String {
    cut(text, SAID_LONGEST)
}

/// `text`, a step as written (a command line, its names as [`quote`]
/// writes them, which nothing cuts), each word and each quoted run cut at
/// [`WORD_MOST`].
pub(crate) fn cut_line(text: &str) -> String {
    cut(text, WORD_MOST)
}

/// `text` with each word cut at [`WORD_MOST`] characters and each quoted
/// run at `quoted_most`, "…" where it was.
fn cut(text: &str, quoted_most: usize) -> String {
    if text.chars().count() <= WORD_MOST {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len().min(4096));
    let mut run = 0;
    let mut cut = false;
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(char) = chars.next() {
        // A quote written twice inside a run is one of its characters.
        let twice = quoted && char == '"' && chars.peek() == Some(&'"');
        if char == '"' && !twice {
            // A run opens or closes, a word of its own either way.
            quoted = !quoted;
            run = 0;
            cut = false;
            out.push(char);
            continue;
        }
        if twice {
            chars.next();
        }
        let most = if quoted { quoted_most } else { WORD_MOST };
        if !quoted && char.is_whitespace() {
            run = 0;
            cut = false;
            out.push(char);
        } else if cut {
        } else if run >= most {
            out.push('…');
            cut = true;
        } else {
            run += 1;
            out.push(char);
            if twice {
                out.push(char);
            }
        }
    }
    out
}

/// Reads `text`: JSON if it opens with `{`, else a typed line. A line past
/// [`LINE_MOST`] is refused unread, and a refusal's long words are cut.
pub fn parse(text: &str) -> Parsed {
    if too_long(text) {
        return Parsed::Error(TOO_LONG.into());
    }
    parse_pressed(text)
}

/// [`parse`] for the line of a press (a menu's "Keep rows with this
/// value", a group's "Show rows"), of any length: Tycho wrote it whole
/// from a value the table drew, and no key reads it.
pub(crate) fn parse_pressed(text: &str) -> Parsed {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Parsed::Empty;
    }
    let parsed = if trimmed.starts_with('{') {
        parse_json(trimmed)
    } else {
        parse_line(trimmed)
    };
    match parsed {
        Parsed::Error(why) => Parsed::Error(cut_words(&why)),
        parsed => parsed,
    }
}

// --- the typed line ---

/// A word of a line: bare, or in double quotes.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Token {
    /// Unquoted: a quote inside written twice is one.
    pub text: String,
    /// Byte range in the line, quotes included.
    pub start: usize,
    pub end: usize,
    pub quoted: bool,
    /// A quoted word's closing quote is there.
    pub closed: bool,
}

/// `text`'s words, split at whitespace outside quotes.
pub(crate) fn tokenize(text: &str) -> Vec<Token> {
    // Only `group`'s summaries open a quote inside a word.
    let summaries = text
        .split_whitespace()
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("group"));
    let mut tokens = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some(&(start, c)) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        if c == '"' {
            chars.next();
            let mut word = String::new();
            let mut closed = false;
            let mut end = text.len();
            while let Some((at, c)) = chars.next() {
                if c == '"' {
                    if chars.peek().map(|&(_, next)| next) == Some('"') {
                        chars.next();
                        word.push('"');
                    } else {
                        closed = true;
                        end = at + 1;
                        break;
                    }
                } else {
                    word.push(c);
                }
            }
            tokens.push(Token {
                text: word,
                start,
                end,
                quoted: true,
                closed,
            });
        } else {
            // In a `group` line, a quote opened by a parenthesis inside a
            // bare word (`sum("launch mass")`, a summary's) holds the word
            // together to its close, spaces and all, a quote inside written
            // twice: kept as written, quotes included, for the step that
            // reads it. Any other quote in a bare word is itself (`12"`,
            // `find f("x`).
            let mut end = text.len();
            let mut word = String::new();
            let mut open = false;
            while let Some(&(at, c)) = chars.peek() {
                if c.is_whitespace() && !open {
                    end = at;
                    break;
                }
                chars.next();
                if open && c == '"' {
                    if chars.peek().map(|&(_, next)| next) == Some('"') {
                        word.push(c);
                        chars.next();
                    } else {
                        open = false;
                    }
                } else if summaries && c == '"' && word.ends_with('(') {
                    open = true;
                }
                word.push(c);
            }
            tokens.push(Token {
                text: word,
                start,
                end,
                quoted: false,
                closed: !open,
            });
        }
    }
    tokens
}

fn built(word: &str) -> Option<&'static str> {
    VERBS
        .iter()
        .map(|(verb, _)| *verb)
        .find(|verb| verb.eq_ignore_ascii_case(word))
}

fn later(word: &str) -> Option<(&'static str, &'static str)> {
    LATER
        .iter()
        .copied()
        .find(|(verb, _)| verb.eq_ignore_ascii_case(word))
}

fn parse_line(text: &str) -> Parsed {
    let tokens = tokenize(text);
    if tokens.iter().any(|token| !token.closed) {
        return Parsed::Error("A quote isn't closed: a name in quotes ends with one.".into());
    }
    // A question is a sentence whatever it starts with.
    if text.ends_with('?') {
        return Parsed::Sentence;
    }
    let first = &tokens[0];
    let rest = &tokens[1..];
    if first.quoted {
        return Parsed::Error(format!(
            "A command starts with its verb: {}.",
            list(runs(), "or")
        ));
    }
    match built(&first.text) {
        Some("filter") => filter_step(rest).map_or_else(Parsed::Error, action),
        Some("sort") => {
            let (names, direction) = match rest.split_last() {
                Some((last, names)) if !names.is_empty() => match direction(last) {
                    Some(direction) => (names, Some(direction)),
                    None => (rest, None),
                },
                _ => (rest, None),
            };
            column_step(names, "sort").map_or_else(Parsed::Error, |column| {
                action(Step::Sort { column, direction })
            })
        }
        Some("clear") => {
            clear_step(rest).map_or_else(Parsed::Error, |clear| action(Step::Clear(clear)))
        }
        Some("find") => match rest {
            [] => Parsed::Error("find takes the text to look for: find starlink.".into()),
            [one] if one.quoted => action(Step::Find(one.text.clone())),
            // Quoted words among others: their texts, a space between.
            _ if rest.iter().any(|token| token.quoted) => action(Step::Find(
                rest.iter()
                    .map(|token| token.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
            )),
            // The rest as written: `find low earth` looks for both words.
            _ => action(Step::Find(text[rest[0].start..].trim().to_owned())),
        },
        Some("pin") => {
            column_step(rest, "pin").map_or_else(Parsed::Error, |name| action(Step::Pin(name)))
        }
        Some("unpin") => {
            column_step(rest, "unpin").map_or_else(Parsed::Error, |name| action(Step::Unpin(name)))
        }
        Some(verb @ ("hide" | "show")) => match names_step(rest, verb) {
            Ok(_) if verb == "show" && is_all(rest) => action(Step::ShowAll),
            Ok(names) if verb == "show" => action(Step::Show(names)),
            Ok(names) => action(Step::Hide(names)),
            Err(why) => Parsed::Error(why),
        },
        Some("jump") => {
            if rest.is_empty() {
                Parsed::Error("jump takes a row's number: jump 1,204.".into())
            } else {
                // The rest as written: `jump.rs` reads `1 000 000`.
                action(Step::Jump(text[rest[0].start..].to_owned()))
            }
        }
        Some("group") => group_step(text, rest).map_or_else(Parsed::Error, action),
        Some("rows") => rows_step(rest).map_or_else(Parsed::Error, action),
        Some("read") => read_step(rest).map_or_else(Parsed::Error, action),
        Some("export") => match rest {
            [format] if !format.quoted => crate::export::Format::read(&format.text).map_or_else(
                || Parsed::Error(EXPORT_FORM.into()),
                |format| action(Step::Export(format)),
            ),
            _ => Parsed::Error(EXPORT_FORM.into()),
        },
        Some("sql") => {
            if rest.is_empty() {
                action(Step::Sql)
            } else {
                Parsed::Error("sql takes nothing after it.".into())
            }
        }
        Some(_) => {
            if rest.is_empty() {
                action(Step::Undo)
            } else {
                Parsed::Error("undo takes nothing after it.".into())
            }
        }
        None if first.text.eq_ignore_ascii_case("open") => Parsed::Open,
        None if let Some(entry) = catalog::entry(&first.text)
            && entry.which == catalog::Which::Duplicates =>
        {
            if rest
                .iter()
                .any(|token| !token.quoted && token.text.eq_ignore_ascii_case("across"))
            {
                return Parsed::Error(
                    "duplicates takes columns alone; across is group's: group country across orbit."
                        .into(),
                );
            }
            names_step(rest, entry.name)
                .map_err(|why| {
                    if rest.is_empty() {
                        format!(
                            "{} takes one or more columns: {}.",
                            entry.name, entry.example
                        )
                    } else {
                        why
                    }
                })
                .map_or_else(Parsed::Error, |names| action(Step::Duplicates(names)))
        }
        None if let Some(entry) = catalog::entry(&first.text) => {
            ask_step(entry, rest).map_or_else(Parsed::Error, action)
        }
        None => match later(&first.text) {
            Some((verb, goal)) => Parsed::Later {
                verb,
                goal,
                step: None,
            },
            None => no_verb(&first.text, &tokens),
        },
    }
}

fn action(step: Step) -> Parsed {
    Parsed::Action {
        steps: vec![step],
        form: Form::Typed,
    }
}

/// `verb`'s one column: one word, or several bare words read as one name.
fn column_step(rest: &[Token], verb: &str) -> Result<Name, String> {
    match rest {
        [] => Err(format!("{verb} takes a column: {verb} mag.")),
        [one] => Ok(Name::word(one.text.clone(), one.quoted)),
        _ if rest.iter().all(|token| !token.quoted) => Ok(Name {
            text: rest
                .iter()
                .map(|token| token.text.as_str())
                .collect::<Vec<_>>()
                .join(" "),
            spaced: true,
            quoted: false,
            number: None,
        }),
        _ => Err(format!(
            "{verb} takes one column; a name with a space goes in double quotes."
        )),
    }
}

/// A catalog entry's question: its column, then its count if it takes one
/// (`top orbit 10`), a bare number after the column's words.
fn ask_step(entry: &'static Entry, rest: &[Token]) -> Result<Step, String> {
    let counted = entry.count_part().is_some();
    let (names, count) = match rest.split_last() {
        Some((last, names))
            if counted
                && !names.is_empty()
                && !last.quoted
                && last.text.chars().all(|c| c.is_ascii_digit() || c == ',') =>
        {
            (names, Some(last.text.clone()))
        }
        _ => (rest, None),
    };
    let column = column_step(names, entry.name).map_err(|why| {
        if rest.is_empty() {
            format!("{} takes a column: {}.", entry.name, entry.example)
        } else {
            why
        }
    })?;
    Ok(Step::Ask {
        entry,
        column,
        count,
    })
}

/// `asc` or `desc`, bare.
fn direction(token: &Token) -> Option<Direction> {
    if token.quoted {
        return None;
    }
    [Direction::Asc, Direction::Desc]
        .into_iter()
        .find(|direction| direction.as_str().eq_ignore_ascii_case(&token.text))
}

/// `clear`'s part: `filter` and a column, `filters`, `sort`, or `all`.
fn clear_step(rest: &[Token]) -> Result<Clear, String> {
    let word = |token: &Token, word: &str| !token.quoted && token.text.eq_ignore_ascii_case(word);
    match rest {
        [one] if word(one, "filters") => Ok(Clear::Filters),
        [one] if word(one, "sort") => Ok(Clear::Sort),
        [one] if word(one, "all") => Ok(Clear::All),
        [one] if word(one, "filter") => Err(
            "clear filter takes a column: clear filter mag. clear filters clears every filter."
                .into(),
        ),
        [first, names @ ..] if word(first, "filter") => {
            column_step(names, "clear filter").map(Clear::Filter)
        }
        _ => Err("clear takes filter and a column, filters, sort, or all: clear filters.".into()),
    }
}

/// The words that are operators, a column's name before them.
const OP_WORDS: &[&str] = &["contains", "starts", "in", "between", "is", "not"];

/// The characters an operator like `>=` is written in.
const OP_SYMBOLS: &[char] = &['<', '>', '=', '!'];

/// A `filter` line's parts: its column's words, its operator (a word, `is
/// null`'s words as one, or symbols, which may touch the column and the
/// value: `mag>=4.5`), and the words after it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FilterLine {
    pub column: Vec<Token>,
    pub op: Option<Token>,
    pub values: Vec<Token>,
}

/// Cuts a `filter` line after its verb into its parts. Only the column's
/// words are searched for an operator: a value is taken as written.
pub(crate) fn split_filter(rest: &[Token]) -> FilterLine {
    let piece = |text: &str, start: usize| Token {
        text: text.to_owned(),
        start,
        end: start + text.len(),
        quoted: false,
        closed: true,
    };
    let mut column = Vec::new();
    for (index, token) in rest.iter().enumerate() {
        if token.quoted {
            column.push(token.clone());
            continue;
        }
        let lower = token.text.to_lowercase();
        if !column.is_empty() && OP_WORDS.contains(&lower.as_str()) {
            let mut op = token.clone();
            let mut words = vec![lower];
            let mut end = index + 1;
            // `is null`, `is not null`, `not null`, `not in`: one operator.
            while let Some(next) = rest.get(end).filter(|next| !next.quoted) {
                let next_word = next.text.to_lowercase();
                let follows = matches!(
                    (words.last().map(String::as_str), next_word.as_str()),
                    (Some("is"), "not" | "null") | (Some("not"), "null" | "in")
                );
                if !follows {
                    break;
                }
                words.push(next_word);
                op.end = next.end;
                end += 1;
            }
            op.text = words.join(" ");
            return FilterLine {
                column,
                op: Some(op),
                values: rest[end..].to_vec(),
            };
        }
        if let Some(at) = token.text.find(OP_SYMBOLS) {
            let len = token.text[at..]
                .find(|c: char| !OP_SYMBOLS.contains(&c))
                .unwrap_or(token.text.len() - at);
            let (left, symbols, right) = (
                &token.text[..at],
                &token.text[at..at + len],
                &token.text[at + len..],
            );
            if !left.is_empty() {
                column.push(piece(left, token.start));
            }
            let op = piece(symbols, token.start + at);
            let mut values = Vec::new();
            if !right.is_empty() {
                values.push(piece(right, op.end));
            }
            values.extend_from_slice(&rest[index + 1..]);
            return FilterLine {
                column,
                op: Some(op),
                values,
            };
        }
        column.push(token.clone());
    }
    FilterLine {
        column,
        op: None,
        values: Vec::new(),
    }
}

/// Every period, as a reason lists them.
fn periods() -> String {
    list(Period::ALL.iter().map(|period| period.as_str()), "or")
}

/// Every operator, as a reason lists them.
fn operators() -> String {
    list(Op::ALL.iter().map(|op| op.as_str()), "or")
}

fn filter_step(rest: &[Token]) -> Result<Step, String> {
    const EXAMPLE: &str = "filter mag >= 4.5";
    let line = split_filter(rest);
    let Some(op) = line.op else {
        return Err(if rest.is_empty() {
            format!("filter takes a column, an operator, and a value: {EXAMPLE}.")
        } else {
            format!(
                "filter takes an operator after its column ({}): {EXAMPLE}.",
                operators()
            )
        });
    };
    if line.column.is_empty() {
        return Err(format!(
            "filter takes a column before its operator: {EXAMPLE}."
        ));
    }
    // `by <period>` after the column's words, bare: a column named so is
    // written in quotes.
    let (column_words, period) = match line.column.as_slice() {
        [words @ .., by, period]
            if !words.is_empty()
                && !by.quoted
                && !period.quoted
                && by.text.eq_ignore_ascii_case("by") =>
        {
            match Period::read(&period.text) {
                Some(period) => (words, Some(period)),
                None => {
                    return Err(format!(
                        "Tycho has no period {}. A date or a time takes {}.",
                        said(&period.text),
                        periods()
                    ));
                }
            }
        }
        words => (words, None),
    };
    let column = column_step(column_words, "filter")?;
    let op = Op::read(&op.text).ok_or_else(|| match op.text.as_str() {
        "is" => "is takes null: filter mag is null, or not null.".to_owned(),
        "not" | "is not" => {
            "not takes null or in: filter mag not null, or filter magType not in mb, ml.".to_owned()
        }
        other => format!(
            "Tycho has no operator {}. A filter takes {}.",
            said(other),
            operators()
        ),
    })?;
    let shown = said(&column.text);
    let values = &line.values;
    let spaced = |values: &[Token]| values.iter().all(|value| !value.quoted);
    let words = match op.arity() {
        Arity::None if values.is_empty() => Vec::new(),
        Arity::None => return Err(format!("{op} takes nothing after it.")),
        Arity::One => match values.as_slice() {
            [] => return Err(format!("{op} takes a value after it.")),
            [one] => vec![one.text.clone()],
            many if spaced(many) => {
                let joined: Vec<&str> = many.iter().map(|value| value.text.as_str()).collect();
                return Err(format!(
                    "{op} takes one value; a value with a space goes in double quotes: filter {shown} {op} \"{}\".",
                    joined.join(" ")
                ));
            }
            _ => {
                return Err(format!(
                    "{op} takes one value; a value with a space goes in double quotes."
                ));
            }
        },
        Arity::Two => match values.as_slice() {
            [low, and, high] if !and.quoted && and.text.eq_ignore_ascii_case("and") => {
                vec![low.text.clone(), high.text.clone()]
            }
            _ => {
                return Err(format!(
                    "between takes two values joined by and: filter {shown} between 1 and 10."
                ));
            }
        },
        Arity::List => {
            // A bare `null` is NULL; in quotes it's the text.
            let mut words: Vec<Option<String>> = Vec::new();
            for group in groups(values) {
                match group.words.as_slice() {
                    [] => {}
                    [(word, false)] if word.eq_ignore_ascii_case("null") => words.push(None),
                    [(word, _)] => words.push(Some(word.clone())),
                    _ => {
                        return Err(format!(
                            "{op} takes values between commas; a value with a space goes in double quotes: filter {shown} {op} \"United States\", China."
                        ));
                    }
                }
            }
            if words.is_empty() {
                return Err(format!(
                    "{op} takes one or more values between commas: filter {shown} {op} a, b."
                ));
            }
            if words.iter().any(Option::is_none) {
                return Ok(Step::Filter {
                    column,
                    period,
                    op,
                    value: Given::Listed(words),
                });
            }
            words.into_iter().flatten().collect()
        }
    };
    Ok(Step::Filter {
        column,
        period,
        op,
        value: Given::Typed(words),
    })
}

/// Whether `word` opens `group`'s summaries: `count`, or a function and
/// its parenthesis (`sum(`), without regard to case.
/// A function's parenthesis opens one even if it's no function Tycho has
/// (`total(mass_kg)`), so it's refused as a summary, not read as a column.
pub(crate) fn starts_summary(word: &str) -> bool {
    let lower = word.to_lowercase();
    lower == "count"
        || lower.starts_with("count,")
        || lower.split_once('(').is_some_and(|(function, _)| {
            !function.is_empty() && function.chars().all(|c| c.is_alphanumeric() || c == '_')
        })
}

const GROUP_EXAMPLE: &str = "group orbit sum(mass_kg)";

/// `group`'s keys and summaries: the keys between commas, each a column
/// and a bare `by <period>` after it; a pivot's spread after a bare
/// `across`, one column and its period; then, from the first word that
/// opens one, the summaries, a space or a comma between them.
fn group_step(text: &str, rest: &[Token]) -> Result<Step, String> {
    const PIVOT: &str = "group country across orbit";
    let start = rest
        .iter()
        .position(|token| !token.quoted && starts_summary(&token.text));
    let (keys, summaries) = match start {
        Some(at) => (&rest[..at], summaries(&text[rest[at].start..])?),
        None => (rest, Vec::new()),
    };
    let is_across = |token: &Token| !token.quoted && token.text.eq_ignore_ascii_case("across");
    let (keys, spread) = match keys.iter().position(is_across) {
        Some(at) => (&keys[..at], Some(&keys[at + 1..])),
        None => (keys, None),
    };
    // A group's words as a column and its period.
    let key = |words: &[(String, bool)]| -> Result<Option<KeyWritten>, String> {
        let (words, period) = match words {
            [column @ .., (by, false), (period, false)]
                if !column.is_empty() && by.eq_ignore_ascii_case("by") =>
            {
                let period = Period::read(period).ok_or_else(|| {
                    format!(
                        "Tycho has no period {period}. A date or a time takes {}.",
                        periods()
                    )
                })?;
                (column, Some(period))
            }
            words => (words, None),
        };
        let column = match words {
            [] => return Ok(None),
            [(text, quoted)] => Name::word(text.clone(), *quoted),
            words if words.iter().all(|(_, quoted)| !quoted) => Name {
                text: words
                    .iter()
                    .map(|(text, _)| text.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
                spaced: true,
                quoted: false,
                number: None,
            },
            _ => {
                return Err(
                    "group takes columns between commas; a name with a space goes in double quotes."
                        .into(),
                );
            }
        };
        Ok(Some(KeyWritten { column, period }))
    };
    let mut written = Vec::new();
    for group in groups(keys) {
        written.extend(key(&group.words)?);
    }
    let across = match spread {
        None => None,
        Some(spread) => {
            if spread.iter().any(is_across) {
                return Err(format!("A pivot spreads one column: {PIVOT}."));
            }
            let mut columns = Vec::new();
            for group in groups(spread) {
                columns.extend(key(&group.words)?);
            }
            if written.is_empty() {
                return Err(format!("A pivot needs a column for its rows: {PIVOT}."));
            }
            match <[KeyWritten; 1]>::try_from(columns) {
                Ok([spread]) => Some(AcrossWritten {
                    column: spread.column,
                    period: spread.period,
                    values: None,
                }),
                Err(columns) if columns.is_empty() => {
                    return Err(format!("across takes the column to spread: {PIVOT}."));
                }
                Err(_) => return Err(format!("A pivot spreads one column: {PIVOT}.")),
            }
        }
    };
    if written.is_empty() {
        return Err(format!(
            "group takes one or more columns to group by, then its summaries: {GROUP_EXAMPLE}."
        ));
    }
    Ok(Step::Group {
        keys: written,
        across,
        summaries,
    })
}

/// `group`'s summaries in `text`: `count`, or a function and its column in
/// parentheses (`sum(mass_kg)`, `median("launch mass")`), a space or a
/// comma between them.
fn summaries(text: &str) -> Result<Vec<SummaryWritten>, String> {
    let functions = || {
        list(
            std::iter::once("count").chain(crate::group::Summary::FUNCTIONS.iter().map(
                |function| match *function {
                    "sum" => "sum(col)",
                    "avg" => "avg(col)",
                    "min" => "min(col)",
                    "max" => "max(col)",
                    "count" => "count(col)",
                    "distinct" => "distinct(col)",
                    _ => "median(col)",
                },
            )),
            "or",
        )
    };
    let chars: Vec<char> = text.chars().collect();
    let mut at = 0;
    let mut out = Vec::new();
    let skip = |at: &mut usize, also_comma: bool| {
        while *at < chars.len() && (chars[*at].is_whitespace() || (also_comma && chars[*at] == ','))
        {
            *at += 1;
        }
    };
    loop {
        skip(&mut at, true);
        if at >= chars.len() {
            break;
        }
        let begun = at;
        while at < chars.len() && (chars[at].is_alphanumeric() || chars[at] == '_') {
            at += 1;
        }
        let word: String = chars[begun..at].iter().collect();
        let function = word.to_lowercase();
        skip(&mut at, false);
        if chars.get(at) != Some(&'(') {
            if function == "count" {
                out.push(SummaryWritten {
                    function,
                    column: None,
                });
                continue;
            }
            let shown: String = chars[begun..]
                .iter()
                .take_while(|c| !c.is_whitespace())
                .collect();
            return Err(format!(
                "{} isn't a summary: group takes {} after its columns.",
                said(&shown),
                functions()
            ));
        }
        if !crate::group::Summary::FUNCTIONS.contains(&function.as_str()) {
            return Err(format!(
                "Tycho has no summary {}: group takes {}.",
                said(&word),
                functions()
            ));
        }
        at += 1;
        skip(&mut at, false);
        let column = if chars.get(at) == Some(&'"') {
            at += 1;
            let mut name = String::new();
            loop {
                match chars.get(at) {
                    None => {
                        return Err("A quote isn't closed: a name in quotes ends with one.".into());
                    }
                    Some('"') if chars.get(at + 1) == Some(&'"') => {
                        name.push('"');
                        at += 2;
                    }
                    Some('"') => {
                        at += 1;
                        break;
                    }
                    Some(&c) => {
                        name.push(c);
                        at += 1;
                    }
                }
            }
            Name::word(name, true)
        } else {
            let begun = at;
            while at < chars.len() && chars[at] != ')' {
                at += 1;
            }
            let name: String = chars[begun..at]
                .iter()
                .collect::<String>()
                .trim()
                .to_owned();
            Name {
                spaced: name.contains(char::is_whitespace),
                quoted: false,
                number: None,
                text: name,
            }
        };
        skip(&mut at, false);
        if chars.get(at) != Some(&')') {
            return Err(format!(
                "{function}( takes a column and a closing parenthesis: {function}(mass_kg)."
            ));
        }
        at += 1;
        if column.text.is_empty() {
            return Err(format!(
                "{function}() takes a column between its parentheses: {function}(mass_kg)."
            ));
        }
        out.push(SummaryWritten {
            function,
            column: Some(column),
        });
    }
    Ok(out)
}

/// `rows`' values, one a key between commas (a value with a space in
/// quotes, a bare `null` for a null group), or `rows all`.
fn rows_step(rest: &[Token]) -> Result<Step, String> {
    const HOW: &str = "rows takes the group's value for each key, between commas: rows Geosynchronous. rows all opens every group's rows.";
    if is_all(rest) {
        return Ok(Step::RowsAll);
    }
    let mut values = Vec::new();
    for group in groups(rest) {
        match group.words.as_slice() {
            [] => {}
            [(word, false)] if word.eq_ignore_ascii_case("null") => values.push(RowValue::Null),
            [(word, true)] => values.push(RowValue::Quoted(word.clone())),
            [(word, false)] => values.push(RowValue::Typed(word.clone())),
            _ => {
                return Err(
                    "rows takes one value a key; a value with a space goes in double quotes: rows \"Low Earth\"."
                        .into(),
                );
            }
        }
    }
    if values.is_empty() {
        return Err(HOW.into());
    }
    Ok(Step::Rows(values))
}

/// What `read` takes, said where a part of it doesn't read.
const READ_TAKES: &str = "read takes a column as text, as numbers, or as found, or a setting (dates, numbers, delimiter, first row), several between commas: read order_id as text, dates day first. Of a workbook's sheet: a column as text, numbers, dates, or found, header row 4 or header none, or sheet and another's name.";

/// `read`'s changes, one or more between commas.
fn read_step(rest: &[Token]) -> Result<Step, String> {
    let mut changes: Vec<ReadChange> = Vec::new();
    for group in groups(rest) {
        if group.words.is_empty() {
            continue;
        }
        let change = read_change(&group.words)?;
        // A column named twice is the plan's to say, once its names are
        // matched to the file's: `Code` and `code` can be two columns.
        let again = !matches!(change, ReadChange::Column { .. })
            && changes
                .iter()
                .any(|had| std::mem::discriminant(had) == std::mem::discriminant(&change));
        if again {
            return Err(format!(
                "read takes each setting once, and {} is there twice.",
                match &change {
                    ReadChange::Column { .. } => unreachable!("a column isn't a setting"),
                    ReadChange::Dates(_) => "dates",
                    ReadChange::Numbers(_) => "numbers",
                    ReadChange::Delimiter(_) => "delimiter",
                    ReadChange::FirstRow(_) => "first row",
                    ReadChange::Header(_) => "header",
                    ReadChange::Sheet(_) => "sheet",
                    ReadChange::AsFound => "as found",
                }
            ));
        }
        changes.push(change);
    }
    if changes.is_empty() {
        return Err(READ_TAKES.into());
    }
    read_alone(&changes)?;
    Ok(Step::Read(changes))
}

/// `as found` drops every correction, so nothing is written beside it.
fn read_alone(changes: &[ReadChange]) -> Result<(), String> {
    if changes.len() > 1 && changes.contains(&ReadChange::AsFound) {
        return Err(
            "read as found drops every correction, so it's written alone: read as found.".into(),
        );
    }
    if changes.len() > 1
        && changes
            .iter()
            .any(|change| matches!(change, ReadChange::Sheet(_)))
    {
        return Err(
            "read sheet opens another sheet, so it's written alone: read sheet \"March\".".into(),
        );
    }
    Ok(())
}

/// One of `read`'s changes from its words, each with whether it was in
/// quotes.
fn read_change(words: &[(String, bool)]) -> Result<ReadChange, String> {
    let bare: Vec<Option<String>> = words
        .iter()
        .map(|(word, quoted)| (!quoted).then(|| word.to_lowercase()))
        .collect();
    let bare: Vec<Option<&str>> = bare.iter().map(Option::as_deref).collect();
    // A column: the words before `as text`, `as numbers`, or `as found`.
    if let [names @ .., Some("as"), Some(last)] = bare.as_slice()
        && !names.is_empty()
        && let Some(read) = ColumnAs::read(last)
        && !matches!(bare.as_slice(), [Some("numbers"), _, Some("found")])
    {
        let names = &words[..names.len()];
        let column = match names {
            [(text, quoted)] => Name::word(text.clone(), *quoted),
            _ if names.iter().all(|(_, quoted)| !quoted) => Name {
                text: names
                    .iter()
                    .map(|(text, _)| text.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
                spaced: true,
                quoted: false,
                number: None,
            },
            _ => {
                return Err(
                    "read takes one column before as; a name with a space goes in double quotes."
                        .into(),
                );
            }
        };
        return Ok(ReadChange::Column { column, read });
    }
    match bare.as_slice() {
        [Some("as"), Some("found")] => Ok(ReadChange::AsFound),
        [Some("header"), rest @ ..] => match rest {
            [Some("none")] => Ok(ReadChange::Header(0)),
            [Some("row"), Some(row)]
                if let Some(row) = row.parse::<u32>().ok().filter(|row| *row > 0) =>
            {
                Ok(ReadChange::Header(row))
            }
            _ => Err(
                "read header takes the sheet's row that names the columns, or none: read header row 4, read header none."
                    .into(),
            ),
        },
        [Some("sheet"), ..] => match &words[1..] {
            [] => Err("read sheet takes a sheet's name: read sheet \"March\".".into()),
            [(name, _)] => Ok(ReadChange::Sheet(name.clone())),
            names if names.iter().all(|(_, quoted)| !quoted) => Ok(ReadChange::Sheet(
                names
                    .iter()
                    .map(|(text, _)| text.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
            )),
            _ => Err(
                "read sheet takes one name; a name with a space goes in double quotes: read sheet \"Q1 sales\"."
                    .into(),
            ),
        },
        [Some("dates"), rest @ ..] => match rest {
            [Some(order), Some("first")] if let Some(order) = DateOrder::read(order) => {
                Ok(ReadChange::Dates(order))
            }
            _ => Err(
                "read dates takes day first, month first, or year first: read dates day first."
                    .into(),
            ),
        },
        [Some("numbers"), rest @ ..] => match rest {
            [Some("decimal"), Some(mark)] if let Some(numbers) = Numbers::read(mark) => {
                Ok(ReadChange::Numbers(Some(numbers)))
            }
            [Some("as"), Some("found")] => Ok(ReadChange::Numbers(None)),
            _ => Err(
                "read numbers takes decimal comma (1.234,56), decimal point (1,234.56), or as found: read numbers decimal comma."
                    .into(),
            ),
        },
        [Some("delimiter"), rest @ ..] => match rest {
            [Some(word)] if let Some(delimiter) = Delimiter::read(word) => {
                Ok(ReadChange::Delimiter(delimiter))
            }
            _ => Err(
                "read delimiter takes comma, semicolon, tab, or pipe: read delimiter semicolon."
                    .into(),
            ),
        },
        [Some("first"), rest @ ..] => match rest {
            [Some("row"), Some("as"), Some(word)] if let Some(row) = FirstRow::read(word) => {
                Ok(ReadChange::FirstRow(row))
            }
            _ => Err("read first row takes as data or as names: read first row as data.".into()),
        },
        _ => Err(READ_TAKES.into()),
    }
}

/// `show all`'s one word, bare: a column named `all` is written in quotes.
fn is_all(rest: &[Token]) -> bool {
    matches!(rest, [word] if !word.quoted && word.text.eq_ignore_ascii_case("all"))
}

/// `verb`'s columns, one or more between commas (`hide nst, dmin, rms`):
/// each a word, a name in quotes, or bare words read as one name.
fn names_step(rest: &[Token], verb: &str) -> Result<Vec<Name>, String> {
    let groups = groups(rest);
    let mut names = Vec::with_capacity(groups.len());
    for group in groups {
        match group.words.as_slice() {
            [] => {}
            [(text, quoted)] => names.push(Name::word(text.clone(), *quoted)),
            words if words.iter().all(|(_, quoted)| !quoted) => names.push(Name {
                text: words
                    .iter()
                    .map(|(text, _)| text.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
                spaced: true,
                quoted: false,
                number: None,
            }),
            _ => {
                return Err(format!(
                    "{verb} takes columns between commas; a name with a space goes in double quotes."
                ));
            }
        }
    }
    if names.is_empty() {
        return Err(format!(
            "{verb} takes one or more columns: {verb} nst, dmin."
        ));
    }
    Ok(names)
}

/// A run of words between commas, and where it is in the line.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Group {
    /// Each word, and whether it was quoted.
    pub words: Vec<(String, bool)>,
    /// Byte range of its words in the line (none for an empty group).
    pub span: Option<(usize, usize)>,
}

/// `tokens` cut at commas outside quotes: `nst,`, `,`, and `a,b` each end
/// a group. A trailing comma leaves an empty group after it.
pub(crate) fn groups(tokens: &[Token]) -> Vec<Group> {
    let mut groups = vec![Group {
        words: Vec::new(),
        span: None,
    }];
    let add = |groups: &mut Vec<Group>, text: String, quoted: bool, start: usize, end: usize| {
        let group = groups.last_mut().expect("one group at least");
        group.words.push((text, quoted));
        group.span = Some(group.span.map_or((start, end), |(from, _)| (from, end)));
    };
    for token in tokens {
        if token.quoted {
            add(
                &mut groups,
                token.text.clone(),
                true,
                token.start,
                token.end,
            );
            continue;
        }
        let mut at = token.start;
        for (index, piece) in token.text.split(',').enumerate() {
            if index > 0 {
                groups.push(Group {
                    words: Vec::new(),
                    span: None,
                });
                at += 1;
            }
            if !piece.is_empty() {
                add(&mut groups, piece.to_owned(), false, at, at + piece.len());
            }
            at += piece.len();
        }
    }
    groups
}

/// A line whose first word is no verb: a verb mistyped, a sentence, or an
/// unknown command. A verb is offered only for a line of a word or two
/// (`pni mag`): longer, the line is a sentence first, so `how many
/// launches failed` isn't taken for `show`.
fn no_verb(word: &str, tokens: &[Token]) -> Parsed {
    let words = tokens.len() >= 2
        && tokens
            .iter()
            .all(|token| !token.quoted && token.text.chars().any(char::is_alphabetic));
    if words && tokens.len() > 2 {
        return Parsed::Sentence;
    }
    let lower = word.to_lowercase();
    let near = runs()
        .chain(LATER.iter().map(|(verb, _)| *verb))
        .filter_map(|verb| Some((near(verb, &lower, 1 + verb.len() / 5)?, verb)))
        .min_by_key(|(edits, _)| *edits)
        .map(|(_, verb)| verb);
    if let Some(verb) = near {
        return Parsed::Error(format!(
            "Tycho has no command {}. Did you mean {verb}?",
            said(word)
        ));
    }
    if words {
        return Parsed::Sentence;
    }
    Parsed::Error(format!(
        "Tycho has no command {}. It runs {}.",
        said(word),
        list(runs(), "and")
    ))
}

/// Every verb the bar runs: the controller's, then the catalog's.
pub fn runs() -> impl Iterator<Item = &'static str> {
    VERBS
        .iter()
        .map(|(verb, _)| *verb)
        .chain(catalog::ENTRIES.iter().map(|entry| entry.name))
}

// --- JSON ---

fn parse_json(text: &str) -> Parsed {
    let value: serde_json::Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(error) => {
            return Parsed::Error(format!(
                "That reads as JSON, and it doesn't parse: {error}."
            ));
        }
    };
    let serde_json::Value::Object(object) = &value else {
        unreachable!("a text opening with `{{` that parses is an object");
    };
    let (steps, several) = match object.get("actions") {
        Some(actions) if object.len() == 1 => match actions {
            serde_json::Value::Array(steps) if !steps.is_empty() => {
                (steps.iter().collect::<Vec<_>>(), steps.len() > 1)
            }
            _ => return Parsed::Error("\"actions\" holds a list of steps.".into()),
        },
        Some(_) => {
            return Parsed::Error("An action with \"actions\" holds nothing else.".into());
        }
        None => (vec![&value], false),
    };
    let mut parsed = Vec::with_capacity(steps.len());
    for (index, step) in steps.iter().enumerate() {
        let at = |why: String| {
            if several {
                format!("Step {} of {}: {why}", index + 1, steps.len())
            } else {
                why
            }
        };
        match json_step(step) {
            Ok(Ok(step)) => parsed.push(step),
            Ok(Err((verb, goal))) => {
                return Parsed::Later {
                    verb,
                    goal,
                    step: several.then_some(index),
                };
            }
            Err(why) => return Parsed::Error(at(why)),
        }
    }
    Parsed::Action {
        steps: parsed,
        form: Form::Json,
    }
}

/// One JSON step: `{"<verb>": {…}}`. A later verb is `Ok(Err(…))`.
fn json_step(
    value: &serde_json::Value,
) -> Result<Result<Step, (&'static str, &'static str)>, String> {
    use serde_json::Value;

    let Value::Object(object) = value else {
        return Err(format!(
            "a step is an object with one verb, like {{\"pin\": {{\"column\": \"mag\"}}}}; this is {}.",
            said(&value.to_string())
        ));
    };
    let mut keys = object.iter();
    let (Some((verb, parts)), None) = (keys.next(), keys.next()) else {
        return Err("a step is an object with one verb.".into());
    };
    let fields = |allowed: &[&str]| -> Result<&serde_json::Map<String, Value>, String> {
        let Value::Object(fields) = parts else {
            return Err(format!(
                "{verb}'s parts are an object, like {{\"{verb}\": {{\"{}\": …}}}}.",
                allowed.first().unwrap_or(&"")
            ));
        };
        if let Some(unknown) = fields.keys().find(|key| !allowed.contains(&key.as_str())) {
            return Err(format!("{verb} has no part {}.", said(unknown)));
        }
        Ok(fields)
    };
    let column = |fields: &serde_json::Map<String, Value>| match fields.get("column") {
        Some(written) => json_column(written).unwrap_or_else(|| {
            Err(format!(
                "{verb}'s \"column\" is a column's name in quotes, or its number."
            ))
        }),
        None => Err(format!("{verb} needs a \"column\".")),
    };
    match built(verb) {
        Some("filter") => {
            let fields = fields(&instructions::keys(instructions::FILTER))?;
            let column = column(fields)?;
            let period = match fields.get("period") {
                None | Some(Value::Null) => None,
                Some(Value::String(period)) => Some(Period::read(period).ok_or_else(|| {
                    format!(
                        "Tycho has no period {}. A date or a time takes {}.",
                        said(period),
                        periods()
                    )
                })?),
                Some(_) => {
                    return Err("filter's \"period\" is a period in quotes, like \"year\".".into());
                }
            };
            let op = match fields.get("op") {
                Some(Value::String(op)) => Op::read(op).ok_or_else(|| {
                    format!(
                        "Tycho has no operator {}. A filter takes {}.",
                        said(op),
                        operators()
                    )
                })?,
                Some(_) => {
                    return Err("filter's \"op\" is an operator in quotes, like \">=\".".into());
                }
                None => return Err("filter needs an \"op\".".into()),
            };
            let value = match fields.get("value") {
                None | Some(Value::Null) => Values::None,
                Some(value) => serde_json::from_value(value.clone()).map_err(|_| {
                    "filter's \"value\" is a number, text, true or false, or a list of them."
                        .to_owned()
                })?,
            };
            Ok(Ok(Step::Filter {
                column,
                period,
                op,
                value: Given::Json(value),
            }))
        }
        Some("sort") => {
            let fields = fields(&instructions::keys(instructions::SORT))?;
            let direction = match fields.get("direction") {
                None | Some(Value::Null) => None,
                Some(Value::String(word)) => Some(
                    [
                        crate::filter::Direction::Asc,
                        crate::filter::Direction::Desc,
                    ]
                    .into_iter()
                    .find(|direction| direction.as_str().eq_ignore_ascii_case(word))
                    .ok_or("sort's \"direction\" is \"asc\" or \"desc\".")?,
                ),
                Some(_) => return Err("sort's \"direction\" is \"asc\" or \"desc\".".into()),
            };
            Ok(Ok(Step::Sort {
                column: column(fields)?,
                direction,
            }))
        }
        Some("clear") => {
            const FORMS: &str =
                r#"{"clear": "filters"}, "sort", "all", or {"clear": {"filter": "mag"}}"#;
            match parts {
                Value::String(word) if word.eq_ignore_ascii_case("filters") => {
                    Ok(Ok(Step::Clear(Clear::Filters)))
                }
                Value::String(word) if word.eq_ignore_ascii_case("sort") => {
                    Ok(Ok(Step::Clear(Clear::Sort)))
                }
                Value::String(word) if word.eq_ignore_ascii_case("all") => {
                    Ok(Ok(Step::Clear(Clear::All)))
                }
                Value::Object(fields) if fields.len() == 1 => {
                    match fields
                        .get(instructions::CLEAR[0].name)
                        .and_then(json_column)
                    {
                        Some(name) => Ok(Ok(Step::Clear(Clear::Filter(name?)))),
                        None => Err(format!("clear takes {FORMS}.")),
                    }
                }
                _ => Err(format!("clear takes {FORMS}.")),
            }
        }
        Some("find") => {
            let text = match parts {
                Value::String(text) => text,
                Value::Object(_) => {
                    match fields(&instructions::keys(instructions::FIND))?.get("text") {
                        Some(Value::String(text)) => text,
                        _ => return Err("find needs a \"text\", in quotes.".into()),
                    }
                }
                _ => return Err(r#"find takes text: {"find": {"text": "starlink"}}."#.into()),
            };
            Ok(Ok(Step::Find(text.clone())))
        }
        Some("pin") => Ok(Ok(Step::Pin(column(fields(&instructions::keys(
            instructions::PIN,
        ))?)?))),
        Some("unpin") => Ok(Ok(Step::Unpin(column(fields(&instructions::keys(
            instructions::PIN,
        ))?)?))),
        Some(verb @ ("hide" | "show")) => {
            let example = format!("{{\"{verb}\": [\"nst\", \"dmin\"]}}");
            match parts {
                Value::String(all) if verb == "show" && all == "all" => Ok(Ok(Step::ShowAll)),
                Value::String(_) | Value::Number(_) => {
                    let names = vec![json_column(parts).expect("a name or a number")?];
                    Ok(Ok(if verb == "show" {
                        Step::Show(names)
                    } else {
                        Step::Hide(names)
                    }))
                }
                Value::Array(names) if !names.is_empty() => {
                    let names = names
                        .iter()
                        .map(|name| {
                            json_column(name).unwrap_or_else(|| {
                                Err(format!(
                                    "{verb} takes a list of columns' names in quotes, or their numbers: {example}."
                                ))
                            })
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    Ok(Ok(if verb == "show" {
                        Step::Show(names)
                    } else {
                        Step::Hide(names)
                    }))
                }
                _ if verb == "show" => Err(format!(
                    "show takes a list of columns' names, or \"all\": {example}, {{\"show\": \"all\"}}."
                )),
                _ => Err(format!("hide takes a list of columns' names: {example}.")),
            }
        }
        Some("group") => {
            const FORM: &str = r#"{"group": {"keys": ["orbit", {"column": "launch_date", "period": "year"}], "summaries": ["sum(mass_kg)"]}}, a pivot's with "across": "orbit""#;
            let fields = fields(&instructions::keys(instructions::GROUP))?;
            // A key, or the spread: a column's name, or a column and its
            // period (the spread's, its values too).
            let key = |key: &Value, what: &str, parts: &[&str]| match key {
                Value::String(_) | Value::Number(_) => {
                    Ok((json_column(key).expect("a name or a number")?, None, None))
                }
                Value::Object(key) => {
                    if let Some(unknown) = key.keys().find(|field| !parts.contains(&field.as_str()))
                    {
                        return Err(format!("{what} has no part {}: {FORM}.", said(unknown)));
                    }
                    let column = match key.get("column").and_then(json_column) {
                        Some(column) => column?,
                        None => return Err(format!("{what} needs a \"column\": {FORM}.")),
                    };
                    let period = match key.get("period") {
                        None | Some(Value::Null) => None,
                        Some(Value::String(period)) => {
                            Some(Period::read(period).ok_or_else(|| {
                                format!(
                                    "Tycho has no period {}. A date or a time takes {}.",
                                    said(period),
                                    periods()
                                )
                            })?)
                        }
                        Some(_) => {
                            return Err(format!(
                                "{what}'s \"period\" is a period in quotes, like \"year\"."
                            ));
                        }
                    };
                    let values = match key.get("values") {
                        None | Some(Value::Null) => None,
                        Some(values @ Value::Array(_)) => Some(
                            serde_json::from_value::<Vec<crate::filter::Value>>(values.clone())
                                .map_err(|_| {
                                    "A pivot's \"values\" is a list of numbers, text, true or false, or null."
                                        .to_owned()
                                })?,
                        ),
                        Some(_) => {
                            return Err("A pivot's \"values\" is a list.".into());
                        }
                    };
                    Ok((column, period, values))
                }
                _ => Err(format!(
                    "{what} is a column's name, or a column and its period: {FORM}."
                )),
            };
            let across = match fields.get("across") {
                None | Some(Value::Null) => None,
                Some(across) => {
                    let (column, period, values) =
                        key(across, "across", &instructions::keys(instructions::ACROSS))?;
                    Some(AcrossWritten {
                        column,
                        period,
                        values,
                    })
                }
            };
            let keys = match fields.get("keys") {
                Some(Value::Array(keys)) if !keys.is_empty() => keys
                    .iter()
                    .map(|written| {
                        key(written, "A key", &instructions::keys(instructions::KEY))
                            .map(|(column, period, _)| KeyWritten { column, period })
                    })
                    .collect::<Result<Vec<_>, _>>()?,
                Some(key @ (Value::String(_) | Value::Number(_))) => vec![KeyWritten {
                    column: json_column(key).expect("a name or a number")?,
                    period: None,
                }],
                _ if across.is_some() => {
                    return Err(
                        "A pivot needs a column for its rows: group country across orbit.".into(),
                    );
                }
                _ => return Err(format!("group needs \"keys\", a list of columns: {FORM}.")),
            };
            Ok(Ok(Step::Group {
                keys,
                across,
                summaries: json_summaries(fields.get("summaries"), FORM)?,
            }))
        }
        Some("rows") => {
            const FORM: &str = r#"{"rows": ["Geosynchronous"]}, or {"rows": "all"}"#;
            let values = match parts {
                Value::String(all) if all.eq_ignore_ascii_case("all") => {
                    return Ok(Ok(Step::RowsAll));
                }
                Value::Array(values) if !values.is_empty() => values,
                Value::Object(_) => {
                    match fields(&instructions::keys(instructions::ROWS))?.get("values") {
                        Some(Value::Array(values)) if !values.is_empty() => values,
                        _ => return Err(format!("rows takes a group's values: {FORM}.")),
                    }
                }
                _ => return Err(format!("rows takes a group's values: {FORM}.")),
            };
            let values = values
                .iter()
                .map(|value| match value {
                    Value::Null => Ok(RowValue::Null),
                    // A pivot's "Other" column.
                    Value::Object(other)
                        if other.len() == 1 && other.get("other") == Some(&Value::Bool(true)) =>
                    {
                        Ok(RowValue::Other)
                    }
                    value => serde_json::from_value(value.clone())
                        .map(RowValue::Json)
                        .map_err(|_| {
                            format!(
                                "A group's value is a number, text, true or false, or null: {FORM}."
                            )
                        }),
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Ok(Step::Rows(values)))
        }
        Some("jump") => match fields(&instructions::keys(instructions::JUMP))?.get("row") {
            // A whole number an agent wrote as a float (`1204.0`, `1e3`) is
            // that row; any other is refused as `jump.rs` refuses it.
            Some(Value::Number(row)) => Ok(Ok(Step::Jump(match (row.as_u64(), row.as_f64()) {
                (Some(row), _) => row.to_string(),
                (None, Some(float))
                    if float >= 0.0 && float.fract() == 0.0 && float < u64::MAX as f64 =>
                {
                    (float as u64).to_string()
                }
                _ => row.to_string(),
            }))),
            Some(Value::String(row)) => Ok(Ok(Step::Jump(row.clone()))),
            Some(_) => Err("jump's \"row\" is a row's number.".into()),
            None => Err("jump needs a \"row\".".into()),
        },
        Some("read") => {
            const FORM: &str = r#"{"read": {"columns": [{"column": "order_id", "as": "text"}], "dates": "day first"}}, {"read": {"header": 4}}, {"read": {"sheet": "March"}}, or {"read": "as found"}"#;
            if let Value::String(all) = parts {
                return if all.eq_ignore_ascii_case("as found") {
                    Ok(Ok(Step::Read(vec![ReadChange::AsFound])))
                } else {
                    Err(format!("read takes its changes: {FORM}."))
                };
            }
            let fields = fields(&instructions::keys(instructions::READ))?;
            let mut changes = Vec::new();
            match fields.get("columns") {
                None | Some(Value::Null) => {}
                Some(Value::Array(columns)) => {
                    for entry in columns {
                        let read = match entry {
                            Value::Object(entry)
                                if entry.keys().all(|key| {
                                    instructions::keys(instructions::READ_COLUMN)
                                        .contains(&key.as_str())
                                }) =>
                            {
                                match (entry.get("column").and_then(json_column), entry.get("as")) {
                                    (Some(name), Some(Value::String(read))) => {
                                        ColumnAs::read(read).map(|read| (name, read))
                                    }
                                    _ => None,
                                }
                            }
                            _ => None,
                        };
                        let Some((name, read)) = read else {
                            return Err(format!(
                                "read's \"columns\" each name a \"column\" and what it's read \"as\": \"text\", \"numbers\", \"dates\" (a workbook's), or \"found\": {FORM}."
                            ));
                        };
                        changes.push(ReadChange::Column {
                            column: name?,
                            read,
                        });
                    }
                }
                Some(_) => return Err(format!("read's \"columns\" is a list: {FORM}.")),
            }
            let word = |key: &str| match fields.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(word)) => Ok(Some(word.trim().to_lowercase())),
                Some(_) => Err(format!("read's \"{key}\" is a setting in quotes: {FORM}.")),
            };
            if let Some(dates) = word("dates")? {
                let order = dates
                    .strip_suffix(" first")
                    .and_then(DateOrder::read)
                    .ok_or(
                        "read's \"dates\" is \"day first\", \"month first\", or \"year first\".",
                    )?;
                changes.push(ReadChange::Dates(order));
            }
            if let Some(numbers) = word("numbers")? {
                let numbers = match numbers.as_str() {
                    "as found" => None,
                    other => Some(
                        other
                            .strip_prefix("decimal ")
                            .and_then(Numbers::read)
                            .ok_or(
                                "read's \"numbers\" is \"decimal comma\", \"decimal point\", or \"as found\".",
                            )?,
                    ),
                };
                changes.push(ReadChange::Numbers(numbers));
            }
            if let Some(delimiter) = word("delimiter")? {
                changes.push(ReadChange::Delimiter(Delimiter::read(&delimiter).ok_or(
                    "read's \"delimiter\" is \"comma\", \"semicolon\", \"tab\", or \"pipe\".",
                )?));
            }
            if let Some(row) = word("first_row")? {
                changes.push(ReadChange::FirstRow(
                    FirstRow::read(&row).ok_or("read's \"first_row\" is \"names\" or \"data\".")?,
                ));
            }
            match fields.get("header") {
                None | Some(Value::Null) => {}
                Some(Value::String(none)) if none.trim().eq_ignore_ascii_case("none") => {
                    changes.push(ReadChange::Header(0));
                }
                Some(Value::Number(row))
                    if let Some(row) = row
                        .as_u64()
                        .and_then(|row| u32::try_from(row).ok())
                        .filter(|row| *row > 0) =>
                {
                    changes.push(ReadChange::Header(row));
                }
                Some(_) => {
                    return Err(
                        "read's \"header\" is the sheet's row that names the columns, from 1, or \"none\"."
                            .into(),
                    );
                }
            }
            match fields.get("sheet") {
                None | Some(Value::Null) => {}
                Some(Value::String(sheet)) if !sheet.is_empty() => {
                    changes.push(ReadChange::Sheet(sheet.clone()));
                }
                Some(_) => return Err("read's \"sheet\" is a sheet's name.".into()),
            }
            if changes.is_empty() {
                return Err(format!("read takes its changes: {FORM}."));
            }
            read_alone(&changes)?;
            Ok(Ok(Step::Read(changes)))
        }
        Some("export") => match parts {
            Value::String(format) => crate::export::Format::read(format)
                .map(|format| Ok(Step::Export(format)))
                .ok_or_else(|| EXPORT_JSON_FORM.into()),
            _ => Err(EXPORT_JSON_FORM.into()),
        },
        Some("sql") => match parts {
            Value::Null | Value::Bool(true) => Ok(Ok(Step::Sql)),
            Value::Object(fields) if fields.is_empty() => Ok(Ok(Step::Sql)),
            _ => Err(SQL_FORM.into()),
        },
        Some(_) => match parts {
            Value::Null | Value::Bool(true) => Ok(Ok(Step::Undo)),
            Value::Object(fields) if fields.is_empty() => Ok(Ok(Step::Undo)),
            _ => Err("undo takes nothing: {\"undo\": {}}.".into()),
        },
        None if let Some(entry) = catalog::entry(verb)
            && entry.which == catalog::Which::Duplicates =>
        {
            const FORM: &str = r#"{"duplicates": ["name", "launch_date"]}"#;
            let listed = |names: &[Value]| {
                names
                    .iter()
                    .map(|name| {
                        json_column(name).unwrap_or_else(|| {
                            Err(format!(
                                "duplicates takes a list of columns' names in quotes, or their numbers: {FORM}."
                            ))
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()
            };
            let names = match parts {
                Value::String(_) | Value::Number(_) => {
                    vec![json_column(parts).expect("a name or a number")?]
                }
                Value::Array(names) => listed(names)?,
                Value::Object(_) => {
                    match fields(&entry.parts.iter().map(|part| part.name).collect::<Vec<_>>())?
                        .get("columns")
                    {
                        Some(Value::Array(names)) => listed(names)?,
                        _ => return Err(format!("duplicates needs \"columns\": {FORM}.")),
                    }
                }
                _ => {
                    return Err(format!(
                        "duplicates takes a list of columns' names: {FORM}."
                    ));
                }
            };
            if names.is_empty() {
                return Err(format!("duplicates takes one or more columns: {FORM}."));
            }
            Ok(Ok(Step::Duplicates(names)))
        }
        None if let Some(entry) = catalog::entry(verb) => {
            let allowed: Vec<&str> = entry.parts.iter().map(|part| part.name).collect();
            let fields = fields(&allowed)?;
            let count = match fields.get("count") {
                None | Some(Value::Null) => None,
                // A whole number an agent wrote as a float (`10.0`) is that
                // count, as `jump` reads a row.
                Some(Value::Number(count)) => Some(match (count.as_u64(), count.as_f64()) {
                    (Some(count), _) => count.to_string(),
                    (None, Some(float))
                        if float >= 0.0 && float.fract() == 0.0 && float < u64::MAX as f64 =>
                    {
                        (float as u64).to_string()
                    }
                    _ => count.to_string(),
                }),
                Some(Value::String(count)) => Some(count.clone()),
                Some(_) => return Err(format!("{verb}'s \"count\" is a whole number.")),
            };
            Ok(Ok(Step::Ask {
                entry,
                column: column(fields)?,
                count,
            }))
        }
        // No action opens a file: answered in the typed line's words, which
        // the instructions quote.
        None if verb.eq_ignore_ascii_case("open") => Err(plan::OPEN.to_owned()),
        None => match later(verb) {
            Some(later) => Ok(Err(later)),
            None => Err(format!("Tycho has no command {}.", said(verb))),
        },
    }
}

/// JSON's `group` summaries: a list of them as typed (`"sum(mass_kg)"`),
/// none left out.
fn json_summaries(
    value: Option<&serde_json::Value>,
    form: &str,
) -> Result<Vec<SummaryWritten>, String> {
    match value {
        None | Some(serde_json::Value::Null) => Ok(Vec::new()),
        Some(serde_json::Value::Array(items)) => {
            let mut out = Vec::new();
            for item in items {
                let serde_json::Value::String(text) = item else {
                    return Err(format!("A summary is text, as typed: {form}."));
                };
                // A JSON name is never quoted: read between its parentheses.
                match text.split_once('(') {
                    Some((function, rest)) if rest.ends_with(')') => {
                        let column = rest[..rest.len() - 1].trim();
                        let function = function.trim().to_lowercase();
                        if !crate::group::Summary::FUNCTIONS.contains(&function.as_str())
                            || column.is_empty()
                        {
                            return Err(format!("{} isn't a summary: {form}.", said(text)));
                        }
                        // Digits are its number, as another part's are,
                        // unless a column is named so (`plan`).
                        let number = column
                            .parse::<usize>()
                            .ok()
                            .filter(|number| *number >= 1 && number.to_string() == column);
                        out.push(SummaryWritten {
                            function,
                            column: Some(number.map_or_else(|| Name::bare(column), Name::numbered)),
                        });
                    }
                    None if text.trim().eq_ignore_ascii_case("count") => out.push(SummaryWritten {
                        function: "count".into(),
                        column: None,
                    }),
                    _ => return Err(format!("{} isn't a summary: {form}.", said(text))),
                }
            }
            Ok(out)
        }
        Some(_) => Err(format!("group's \"summaries\" is a list: {form}.")),
    }
}

// --- names ---

/// `name` as it's typed: bare, or in double quotes (a quote inside written
/// twice) when it holds a space, a quote, or a comma, is empty, or reads
/// as one of the grammar's words.
pub fn quote(name: &str) -> String {
    if needs_quotes(name) {
        quoted(name)
    } else {
        name.to_owned()
    }
}

/// A summary as a command writes it, `sum(mass_kg)`: its column bare where
/// the grammar reads the bare name back between the parentheses, else in
/// quotes. A bare one ends at the first `)`, so one holding a `)` is quoted
/// too ([`quote`] quotes a space at either end, and every other case).
pub(crate) fn summary_written(function: &str, column: &str) -> String {
    let column = if column.contains(')') {
        quoted(column)
    } else {
        quote(column)
    };
    format!("{function}({column})")
}

/// The most characters of the file's text, or of what was typed, a reply
/// says in one pair of quotes.
pub const SAID_MOST: usize = 60;

/// `text`, the file's or typed, as a reply says it (`docs/DECISIONS.md`,
/// "Scope", 2026-12-15, "The file's text is marked where a reader sees
/// it…"): always in double quotes, a quote inside written twice, cut at
/// [`SAID_MOST`] characters with "…" however many words it holds, and its
/// control, direction, and invisible characters written as `\u` escapes,
/// as the context writes them. Every reader of a reply sees where the
/// file's text starts and ends, and that it isn't Tycho's. Never a command
/// line's: [`quote`] writes those, which type back.
pub fn said(text: &str) -> String {
    format!("\"{}\"", said_bare(text).replace('"', "\"\""))
}

/// A message of DuckDB's as a reply gives it: whole, in one pair of double
/// quotes, a quote inside written twice and its hidden characters escaped
/// as [`said`] writes them. It may quote the file's text.
pub fn said_whole(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for char in text.chars() {
        if char == '"' {
            out.push_str("\"\"");
        } else if (char as u32) < 0x20 || crate::instructions::context::hidden(char) {
            let mut units = [0; 2];
            for unit in char.encode_utf16(&mut units) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        } else {
            out.push(char);
        }
    }
    out.push('"');
    out
}

/// `text` cut and its hidden characters escaped as [`said`] writes it,
/// without the quotes: one of `top`'s values, which a reply gives an
/// element of its own.
pub fn said_bare(text: &str) -> String {
    let mut out = String::with_capacity(text.len().min(SAID_MOST * 4));
    for (count, char) in text.chars().enumerate() {
        if count == SAID_MOST {
            out.push('…');
            break;
        }
        if (char as u32) < 0x20 || crate::instructions::context::hidden(char) {
            let mut units = [0; 2];
            for unit in char.encode_utf16(&mut units) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        } else {
            out.push(char);
        }
    }
    out
}

/// A summary in a reply's words: `sum("mass_kg")`.
pub(crate) fn summary_said(function: &str, column: &str) -> String {
    format!("{function}({})", said(column))
}

/// `name` in double quotes, a quote inside written twice.
pub fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Whether [`quote`] writes `name` in quotes.
fn needs_quotes(name: &str) -> bool {
    let word = |list: &[&str]| list.iter().any(|word| word.eq_ignore_ascii_case(name));
    name.is_empty()
        || name
            .chars()
            .any(|c| c.is_whitespace() || c == '"' || c == ',' || OP_SYMBOLS.contains(&c))
        || name.starts_with('{')
        || name.ends_with('?')
        // `weight(kg)` or `count` bare opens `group`'s summaries.
        || starts_summary(name)
        || word(WORDS)
        || runs().any(|verb| verb.eq_ignore_ascii_case(name))
        || LATER
            .iter()
            .any(|(verb, _)| verb.eq_ignore_ascii_case(name))
}

/// `a`, `a and b`, `a, b, and c`.
pub fn list<'a>(items: impl IntoIterator<Item = &'a str>, and: &str) -> String {
    let items: Vec<_> = items.into_iter().collect();
    match items.as_slice() {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [a, b] => format!("{a} {and} {b}"),
        [init @ .., last] => format!("{}, {and} {last}", init.join(", ")),
    }
}

/// The longest name "did you mean" compares, in characters: past it, a
/// typo's suggestion helps no one, and the distance's cost is the product
/// of the two lengths.
const NEAR_MOST: usize = 256;

/// The edit distance from `a` to `b`, by characters, a swap of two
/// neighbors one edit (`pni` is one from `pin`), where it's at most
/// `most`; else None. Nothing is computed for lengths further apart than
/// `most`, or for a name past [`NEAR_MOST`], and three rows are kept,
/// never a table.
pub(crate) fn near(a: &str, b: &str, most: usize) -> Option<usize> {
    if a.len() > NEAR_MOST * 4 || b.len() > NEAR_MOST * 4 {
        return None;
    }
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len() > NEAR_MOST || b.len() > NEAR_MOST || a.len().abs_diff(b.len()) > most {
        return None;
    }
    // The rows before last, last, and this one, over `b`.
    let mut before: Vec<usize> = vec![0; b.len() + 1];
    let mut last: Vec<usize> = (0..=b.len()).collect();
    let mut row: Vec<usize> = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        row[0] = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (last[j] + 1).min(row[j - 1] + 1).min(last[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(before[j - 2] + 1);
            }
            row[j] = best;
        }
        std::mem::swap(&mut before, &mut last);
        std::mem::swap(&mut last, &mut row);
    }
    Some(last[b.len()]).filter(|&edits| edits <= most)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_read_editor_writes_what_changed() {
        use crate::read::Settings;
        let from = Settings {
            delimiter: Some(Delimiter::Comma),
            first_row: FirstRow::Names,
            dates: Some(DateOrder::Year),
            numbers: None,
            as_text: vec!["order_id".into()],
            as_numbers: Vec::new(),
        };
        let line = |to: &Settings| read_editor_line(&from, to);
        // Nothing changed.
        assert_eq!(line(&from), None);
        // Read 2: a column put on "Read as text".
        let mut to = from.clone();
        to.as_text.push("region".into());
        assert_eq!(line(&to).as_deref(), Some("read region as text"));
        // Taken off either list: as found; a name the grammar needs quoted,
        // and one named as a setting, in quotes.
        let mut to = from.clone();
        to.as_text.clear();
        to.as_numbers = vec!["postal code".into(), "dates".into()];
        assert_eq!(
            line(&to).as_deref(),
            Some(r#"read "postal code" as numbers, "dates" as numbers, order_id as found"#)
        );
        // The settings, in the field's order, then the columns.
        let to = Settings {
            dates: Some(DateOrder::Day),
            numbers: Some(Numbers::DecimalComma),
            as_text: vec!["order_id".into(), "amount".into()],
            ..from.clone()
        };
        assert_eq!(
            line(&to).as_deref(),
            Some("read dates day first, numbers decimal comma, amount as text")
        );
        let back = Settings {
            numbers: None,
            ..to.clone()
        };
        assert_eq!(
            read_editor_line(&to, &back).as_deref(),
            Some("read numbers as found")
        );
        // "Every column, decided": a new delimiter or first row names no
        // column beside it, the dates and numbers kept beside it.
        let to = Settings {
            delimiter: Some(Delimiter::Semicolon),
            first_row: FirstRow::Data,
            numbers: Some(Numbers::DecimalPoint),
            as_text: Vec::new(),
            ..from.clone()
        };
        assert_eq!(
            line(&to).as_deref(),
            Some("read delimiter semicolon, first row as data, numbers decimal point")
        );
        // A delimiter the editor can't name stays the sniffer's.
        let colon = Settings {
            delimiter: None,
            ..from.clone()
        };
        assert_eq!(read_editor_line(&colon, &colon), None);
        // Each line it writes is one `read` parses.
        for to in [
            Settings {
                as_numbers: vec!["postal code".into()],
                as_text: Vec::new(),
                dates: Some(DateOrder::Month),
                ..from.clone()
            },
            Settings {
                first_row: FirstRow::Data,
                ..from.clone()
            },
        ] {
            let written = line(&to).unwrap();
            assert!(
                matches!(parse(&written), Parsed::Action { ref steps, .. } if matches!(steps.as_slice(), [Step::Read(_)])),
                "{written}: {:?}",
                parse(&written)
            );
        }
    }

    fn pin(name: &str) -> Parsed {
        action(Step::Pin(Name::bare(name)))
    }

    #[test]
    fn verbs_and_names() {
        assert_eq!(parse("pin mag"), pin("mag"));
        assert_eq!(parse("  PIN   mag "), pin("mag"));
        assert_eq!(parse("pin \"launch date\""), pin("launch date"));
        // A quote inside is written twice.
        assert_eq!(parse(r#"pin "12"" pizza""#), pin("12\" pizza"));
        assert_eq!(parse("unpin mag"), action(Step::Unpin(Name::bare("mag"))));
        assert_eq!(parse("jump 1,204"), action(Step::Jump("1,204".into())));
        assert_eq!(
            parse("jump 1 000 000"),
            action(Step::Jump("1 000 000".into()))
        );
        assert_eq!(parse("undo"), action(Step::Undo));
        assert_eq!(parse(""), Parsed::Empty);
        assert_eq!(parse("   "), Parsed::Empty);
        // Bare words read as one name, matched if the file has it.
        assert_eq!(
            parse("pin launch date"),
            action(Step::Pin(Name {
                text: "launch date".into(),
                spaced: true,
                quoted: false,
                number: None,
            }))
        );
    }

    #[test]
    fn faults_are_said() {
        let error = |text| match parse(text) {
            Parsed::Error(why) => why,
            other => panic!("{text:?} read as {other:?}"),
        };
        assert_eq!(error("pin"), "pin takes a column: pin mag.");
        assert_eq!(
            error("pin \"mag"),
            "A quote isn't closed: a name in quotes ends with one."
        );
        assert_eq!(
            error("pin \"a b\" c"),
            "pin takes one column; a name with a space goes in double quotes."
        );
        assert_eq!(error("undo mag"), "undo takes nothing after it.");
        assert_eq!(error("jump"), "jump takes a row's number: jump 1,204.");
        assert_eq!(
            error("pni mag"),
            r#"Tycho has no command "pni". Did you mean pin?"#
        );
        assert_eq!(
            error("upnin mag"),
            r#"Tycho has no command "upnin". Did you mean unpin?"#
        );
        assert_eq!(
            error("42"),
            r#"Tycho has no command "42". It runs filter, sort, find, pin, unpin, hide, show, jump, clear, group, rows, read, export, sql, undo, top, nulls, distinct, and duplicates."#
        );
        assert_eq!(
            error("hide"),
            "hide takes one or more columns: hide nst, dmin."
        );
        assert_eq!(
            error("show ,"),
            "show takes one or more columns: show nst, dmin."
        );
        assert_eq!(
            error("hide \"a b\" c, d"),
            "hide takes columns between commas; a name with a space goes in double quotes."
        );
    }

    #[test]
    fn export_and_sql_are_verbs() {
        use crate::export::Format;

        let steps = |text: &str, want: Form| match parse(text) {
            Parsed::Action { steps, form } if form == want => steps,
            other => panic!("{text:?} read as {other:?}"),
        };
        let json = |text: &str| steps(text, Form::Json);
        let typed = |text: &str| steps(text, Form::Typed);

        assert!(LATER.is_empty());
        assert_eq!(parse("export csv"), action(Step::Export(Format::Csv)));
        assert_eq!(
            parse("EXPORT Parquet"),
            action(Step::Export(Format::Parquet))
        );
        assert_eq!(parse("sql"), action(Step::Sql));
        assert_eq!(parse("export"), Parsed::Error(EXPORT_FORM.into()));
        assert_eq!(parse("export xls"), Parsed::Error(EXPORT_FORM.into()));
        assert_eq!(parse("export csv now"), Parsed::Error(EXPORT_FORM.into()));
        // A format in quotes is a name, not the word.
        assert_eq!(parse("export \"csv\""), Parsed::Error(EXPORT_FORM.into()));
        assert_eq!(
            parse("sql mag"),
            Parsed::Error("sql takes nothing after it.".into())
        );
        // JSON: `{"export": "csv"}`, and `sql` as `undo` is written.
        assert_eq!(json(r#"{"export": "csv"}"#), typed("export csv"));
        assert_eq!(json(r#"{"export": "PARQUET"}"#), typed("export parquet"));
        assert_eq!(json(r#"{"sql": {}}"#), typed("sql"));
        assert_eq!(json(r#"{"export": "jsonl"}"#), typed("export jsonl"));
        let form = EXPORT_JSON_FORM;
        assert_eq!(
            parse(r#"{"export": {"as": "csv"}}"#),
            Parsed::Error(form.into())
        );
        assert_eq!(parse(r#"{"export": "xls"}"#), Parsed::Error(form.into()));
        assert_eq!(
            parse(r#"{"sql": {"view": 1}}"#),
            Parsed::Error("sql takes nothing: {\"sql\": {}}.".into())
        );
        // Their words and lines.
        assert_eq!(Step::Export(Format::Csv).written(), "export csv");
        assert_eq!(Step::Export(Format::Jsonl).written(), "export jsonl");
        assert_eq!(
            Step::Export(Format::Jsonl).words(),
            "Save the view as a JSONL file"
        );
        assert_eq!(parse("export xlsx"), action(Step::Export(Format::Xlsx)));
        assert_eq!(json(r#"{"export": "xlsx"}"#), typed("export xlsx"));
        assert_eq!(Step::Export(Format::Xlsx).written(), "export xlsx");
        assert_eq!(
            Step::Export(Format::Xlsx).words(),
            "Save the view as an XLSX file"
        );
        assert_eq!(
            Step::Export(Format::Parquet).words(),
            "Save the view as a Parquet file"
        );
        assert_eq!(Step::Sql.written(), "sql");
        // A column named for a verb is written in quotes.
        assert_eq!(quote("export"), "\"export\"");
        assert_eq!(quote("sql"), "\"sql\"");
        assert_eq!(parse("open other.csv"), Parsed::Open);
    }

    #[test]
    fn hide_and_show_take_columns_between_commas() {
        let names = |names: &[&str]| {
            names
                .iter()
                .map(|name| Name::bare(*name))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            parse("hide nst, dmin, rms"),
            action(Step::Hide(names(&["nst", "dmin", "rms"])))
        );
        assert_eq!(parse("HIDE nst"), action(Step::Hide(names(&["nst"]))));
        // Commas anywhere outside quotes, a trailing one dropped.
        assert_eq!(
            parse("hide nst,dmin ,rms,"),
            action(Step::Hide(names(&["nst", "dmin", "rms"])))
        );
        assert_eq!(
            parse(r#"show "launch date", "a,b", mag"#),
            action(Step::Show(names(&["launch date", "a,b", "mag"])))
        );
        // Bare words between commas read as one name.
        assert_eq!(
            parse("hide launch date, mag"),
            action(Step::Hide(vec![
                Name {
                    text: "launch date".into(),
                    spaced: true,
                    quoted: false,
                    number: None,
                },
                Name::bare("mag")
            ]))
        );
        assert_eq!(parse("show all"), action(Step::ShowAll));
        assert_eq!(parse("show ALL"), action(Step::ShowAll));
        // A column named all, in quotes.
        assert_eq!(parse(r#"show "all""#), action(Step::Show(names(&["all"]))));
        assert_eq!(
            Step::Hide(names(&["nst", "launch date"])).written(),
            r#"hide nst, "launch date""#
        );
        assert_eq!(
            Step::Hide(names(&["nst", "dmin", "rms"])).words(),
            r#"Hide "nst", "dmin", and "rms""#
        );
    }

    #[test]
    fn sentences() {
        assert_eq!(parse("which launches failed"), Parsed::Sentence);
        assert_eq!(parse("Show me the heaviest ones?"), Parsed::Sentence);
        assert_eq!(parse("what's the biggest mass"), Parsed::Sentence);
        // A word a verb's typo away, in a longer line: still a sentence.
        assert_eq!(parse("how many launches failed"), Parsed::Sentence);
        assert_eq!(parse("to the end"), Parsed::Sentence);
        // A verb leads: a command, whatever follows.
        assert!(matches!(
            parse("pin the first column"),
            Parsed::Action { .. }
        ));
    }

    #[test]
    fn a_summarys_quoted_column_is_one_word() {
        let words = |text: &str| -> Vec<(String, bool)> {
            tokenize(text)
                .into_iter()
                .map(|token| (token.text, token.closed))
                .collect()
        };
        // Its space and its doubled quote are inside the word, as written.
        assert_eq!(
            words(r#"group k sum("x ") max("a ""b"" c")"#),
            [
                ("group".into(), true),
                ("k".into(), true),
                (r#"sum("x ")"#.into(), true),
                (r#"max("a ""b"" c")"#.into(), true),
            ]
        );
        assert_eq!(
            words(r#"group k sum("x y"#)[2..],
            [(r#"sum("x y"#.into(), false)]
        );
        // A quote that no parenthesis opens is itself, and so is one in
        // any line but `group`'s.
        assert_eq!(
            words(r#"filter size = 12" wide"#)[3..],
            [(r#"12""#.into(), true), ("wide".into(), true)]
        );
        assert_eq!(
            words(r#"find f("x y"#)[1..],
            [(r#"f("x"#.into(), true), (r#"y"#.into(), true)]
        );
        assert!(matches!(
            parse(r#"find print("hello"#),
            Parsed::Action { .. }
        ));
        assert!(matches!(
            parse(r#"filter title contains ("x"#),
            Parsed::Action { .. }
        ));
        assert_eq!(parse(r#"which rows say f("x?"#), Parsed::Sentence);
        // Each reads back as the column it names.
        let Step::Group { summaries, .. } = typed(r#"group k sum("x ") max("a ""b"" c")"#) else {
            panic!();
        };
        let columns: Vec<_> = summaries
            .iter()
            .map(|summary| summary.column.as_ref().unwrap().text.as_str())
            .collect();
        assert_eq!(columns, ["x ", r#"a "b" c"#]);
    }

    #[test]
    fn group_takes_keys_their_periods_and_summaries() {
        let key = |column: &str, period: Option<Period>| KeyWritten {
            column: Name::bare(column),
            period,
        };
        let summary = |function: &str, column: Option<&str>| SummaryWritten {
            function: function.into(),
            column: column.map(Name::bare),
        };
        assert_eq!(
            typed("group orbit"),
            Step::Group {
                across: None,
                keys: vec![key("orbit", None)],
                summaries: Vec::new()
            }
        );
        let step = typed(
            r#"group launch_date by Year, "launch site" SUM(mass_kg), median("dry mass") count"#,
        );
        assert_eq!(
            step,
            Step::Group {
                across: None,
                keys: vec![
                    key("launch_date", Some(Period::Year)),
                    key("launch site", None)
                ],
                summaries: vec![
                    summary("sum", Some("mass_kg")),
                    summary("median", Some("dry mass")),
                    summary("count", None),
                ]
            }
        );
        assert_eq!(
            step.written(),
            r#"group launch_date by year, "launch site" sum(mass_kg) median("dry mass") count"#
        );
        assert_eq!(
            step.words(),
            r#"Group by "launch_date" (year) and "launch site", with sum("mass_kg"), median("dry mass"), and count"#
        );
        // Summaries between commas too, and a column's bare words as one.
        assert_eq!(
            typed("group launch site sum(mass_kg), avg( mass_kg )"),
            Step::Group {
                across: None,
                keys: vec![KeyWritten {
                    column: Name {
                        text: "launch site".into(),
                        spaced: true,
                        quoted: false,
                        number: None,
                    },
                    period: None
                }],
                summaries: vec![
                    summary("sum", Some("mass_kg")),
                    summary("avg", Some("mass_kg"))
                ]
            }
        );
        assert_eq!(
            error("group"),
            "group takes one or more columns to group by, then its summaries: group orbit sum(mass_kg)."
        );
        assert_eq!(
            error("group orbit sum(mass_kg"),
            "sum( takes a column and a closing parenthesis: sum(mass_kg)."
        );
        assert_eq!(
            error("group orbit total(mass_kg)"),
            r#"Tycho has no summary "total": group takes count, sum(col), avg(col), min(col), max(col), count(col), distinct(col), or median(col)."#
        );
        // `count` then a word: the word isn't a summary.
        assert_eq!(
            error("group orbit count total"),
            r#""total" isn't a summary: group takes count, sum(col), avg(col), min(col), max(col), count(col), distinct(col), or median(col) after its columns."#
        );
        assert_eq!(
            error("group launch_date by decade"),
            "Tycho has no period decade. A date or a time takes year, quarter, month, week, day, weekday, or hour."
        );
        assert_eq!(
            error("group orbit sum()"),
            "sum() takes a column between its parentheses: sum(mass_kg)."
        );
    }

    #[test]
    fn rows_and_duplicates_lines() {
        assert_eq!(
            typed(r#"rows Geosynchronous, "Low Earth", null, "null""#),
            Step::Rows(vec![
                RowValue::Typed("Geosynchronous".into()),
                RowValue::Quoted("Low Earth".into()),
                RowValue::Null,
                RowValue::Quoted("null".into()),
            ])
        );
        assert_eq!(typed("rows all"), Step::RowsAll);
        assert_eq!(
            typed(r#"rows "all""#),
            Step::Rows(vec![RowValue::Quoted("all".into())])
        );
        assert!(error("rows").starts_with("rows takes the group's value for each key"));
        assert_eq!(
            error("rows Low Earth"),
            "rows takes one value a key; a value with a space goes in double quotes: rows \"Low Earth\"."
        );
        let step = typed(r#"duplicates name, "launch date""#);
        assert_eq!(
            step,
            Step::Duplicates(vec![Name::bare("name"), Name::bare("launch date")])
        );
        assert_eq!(step.written(), r#"duplicates name, "launch date""#);
        assert_eq!(
            error("duplicates"),
            "duplicates takes one or more columns: duplicates name, launch_date."
        );
    }

    #[test]
    fn json_and_typed_alike() {
        let json = |text| match parse(text) {
            Parsed::Action { steps, form } => {
                assert_eq!(form, Form::Json);
                steps
            }
            other => panic!("{text:?} read as {other:?}"),
        };
        let typed = |text| match parse(text) {
            Parsed::Action { steps, form } => {
                assert_eq!(form, Form::Typed);
                steps
            }
            other => panic!("{text:?} read as {other:?}"),
        };
        assert_eq!(json(r#"{"pin": {"column": "mag"}}"#), typed("pin mag"));
        assert_eq!(
            json(r#"{"unpin": {"column": "launch date"}}"#),
            typed(r#"unpin "launch date""#)
        );
        assert_eq!(json(r#"{"jump": {"row": 1204}}"#), typed("jump 1204"));
        assert_eq!(json(r#"{"jump": {"row": "1,204"}}"#), typed("jump 1,204"));
        assert_eq!(json(r#"{"jump": {"row": 1204.0}}"#), typed("jump 1204"));
        assert_eq!(json(r#"{"jump": {"row": 1e3}}"#), typed("jump 1000"));
        assert_eq!(json(r#"{"jump": {"row": 1.5}}"#), typed("jump 1.5"));
        assert_eq!(json(r#"{"undo": {}}"#), typed("undo"));
        assert_eq!(
            json(r#"{"hide": ["nst", "dmin", "rms"]}"#),
            typed("hide nst, dmin, rms")
        );
        assert_eq!(json(r#"{"hide": "nst"}"#), typed("hide nst"));
        assert_eq!(
            json(
                r#"{"group": {"keys": ["orbit", {"column": "launch_date", "period": "year"}], "summaries": ["sum(mass_kg)", "count"]}}"#
            ),
            typed("group orbit, launch_date by year sum(mass_kg) count")
        );
        assert_eq!(
            json(r#"{"group": {"keys": "orbit"}}"#),
            typed("group orbit")
        );
        assert_eq!(json(r#"{"rows": "all"}"#), typed("rows all"));
        assert_eq!(
            json(r#"{"rows": ["mww", null]}"#),
            [Step::Rows(vec![
                RowValue::Json(Value::Text("mww".into())),
                RowValue::Null
            ])]
        );
        assert_eq!(
            json(r#"{"rows": {"values": [null]}}"#),
            [Step::Rows(vec![RowValue::Null])]
        );
        assert_eq!(
            json(r#"{"duplicates": {"columns": ["name", "launch date"]}}"#),
            typed(r#"duplicates name, "launch date""#)
        );
        assert_eq!(
            json(r#"{"duplicates": ["name"]}"#),
            typed("duplicates name")
        );
        assert_eq!(
            json(r#"{"show": ["launch date"]}"#),
            typed(r#"show "launch date""#)
        );
        assert_eq!(json(r#"{"show": "all"}"#), typed("show all"));
        assert_eq!(json(r#"{"show": ["all"]}"#), typed(r#"show "all""#));
        assert_eq!(
            json(r#"{"actions": [{"pin": {"column": "mag"}}, {"jump": {"row": 9}}]}"#),
            [Step::Pin(Name::bare("mag")), Step::Jump("9".into())]
        );
    }

    #[test]
    fn json_faults() {
        let error = |text| match parse(text) {
            Parsed::Error(why) => why,
            other => panic!("{text:?} read as {other:?}"),
        };
        assert!(error(r#"{"pin": "#).starts_with("That reads as JSON, and it doesn't parse"));
        assert_eq!(
            error(r#"{"pin": {"col": "mag"}}"#),
            "pin has no part \"col\"."
        );
        assert_eq!(error(r#"{"pin": {}}"#), "pin needs a \"column\".");
        assert_eq!(
            error(r#"{"hide": []}"#),
            r#"hide takes a list of columns' names: {"hide": ["nst", "dmin"]}."#
        );
        assert_eq!(
            error(r#"{"show": [true]}"#),
            r#"show takes a list of columns' names in quotes, or their numbers: {"show": ["nst", "dmin"]}."#
        );
        // A column's number is a whole number from 1.
        for number in ["0", "-2", "1.5"] {
            let text = format!(r#"{{"show": [{number}]}}"#);
            assert_eq!(
                parse(&text),
                Parsed::Error(format!(
                    "{number} isn't a column's number: a column's number is a whole number from 1, its place in the file."
                )),
                "{number}"
            );
        }
        assert_eq!(
            error(r#"{"actions": [{"pin": {"column": "a"}}, {"frob": {}}]}"#),
            r#"Step 2 of 2: Tycho has no command "frob"."#
        );
        assert_eq!(
            error(r#"{"actions": []}"#),
            "\"actions\" holds a list of steps."
        );
        assert_eq!(
            error(r#"{"pin": {"column": "a"}, "unpin": {"column": "b"}}"#),
            "a step is an object with one verb."
        );
        // An export among other steps reads; the plan refuses it.
        assert!(matches!(
            parse(r#"{"actions": [{"pin": {"column": "a"}}, {"export": "csv"}]}"#),
            Parsed::Action { ref steps, .. } if steps.len() == 2
        ));
    }

    fn typed(text: &str) -> Step {
        match parse(text) {
            Parsed::Action { steps, form } if steps.len() == 1 => {
                assert_eq!(form, Form::Typed);
                steps.into_iter().next().unwrap()
            }
            other => panic!("{text:?} read as {other:?}"),
        }
    }

    fn error(text: &str) -> String {
        match parse(text) {
            Parsed::Error(why) => why,
            other => panic!("{text:?} read as {other:?}"),
        }
    }

    fn filter(column: &str, op: Op, words: &[&str]) -> Step {
        Step::Filter {
            period: None,
            column: Name::bare(column),
            op,
            value: Given::Typed(words.iter().map(|word| (*word).to_owned()).collect()),
        }
    }

    #[test]
    fn the_group_editors_lines_read_back_as_its_fields() {
        let key = |column: &str, period: Option<Period>| KeyWritten {
            column: Name::bare(column),
            period,
        };
        let summary = |function: &str, column: Option<&str>| SummaryWritten {
            function: function.into(),
            column: column.map(Name::bare),
        };
        let columns = [
            seiza_duckdb::sql::ColumnInfo::new("launch_date", "DATE"),
            seiza_duckdb::sql::ColumnInfo::new("country", "VARCHAR"),
            seiza_duckdb::sql::ColumnInfo::new("mass kg", "DOUBLE"),
        ];
        let line = |keys: &[(usize, Option<&str>)], values: &[(&str, usize)]| {
            group_editor_line(&columns, keys, None, values)
        };
        // Grouping 4's, and Pivot 2's with the count alone.
        assert_eq!(
            line(&[(0, Some("year")), (1, None)], &[("sum", 2)]).as_deref(),
            Some(r#"group launch_date by year, country count sum("mass kg")"#)
        );
        assert_eq!(line(&[(1, None)], &[]).as_deref(), Some("group country"));
        assert_eq!(
            typed(&line(&[(0, Some("year")), (1, None)], &[("sum", 2), ("count", 1)]).unwrap()),
            Step::Group {
                across: None,
                keys: vec![key("launch_date", Some(Period::Year)), key("country", None)],
                summaries: vec![
                    summary("count", None),
                    summary("sum", Some("mass kg")),
                    summary("count", Some("country")),
                ],
            }
        );
        // Nothing to group by, or what the grammar hasn't.
        assert_eq!(line(&[], &[]), None);
        assert_eq!(line(&[(3, None)], &[]), None);
        assert_eq!(line(&[(0, Some("decade"))], &[]), None);
        assert_eq!(line(&[(1, None)], &[("mode", 2)]), None);
    }

    #[test]
    fn the_duplicates_forms_lines_read_back_as_its_columns() {
        let columns = [
            seiza_duckdb::sql::ColumnInfo::new("name", "VARCHAR"),
            seiza_duckdb::sql::ColumnInfo::new("mass kg", "DOUBLE"),
            seiza_duckdb::sql::ColumnInfo::new("weight(kg)", "DOUBLE"),
        ];
        let line = |keys: &[usize]| duplicates_editor_line(&columns, keys);
        assert_eq!(line(&[0]).as_deref(), Some("duplicates name"));
        let both = line(&[0, 1, 2]).unwrap();
        assert_eq!(both, r#"duplicates name, "mass kg", "weight(kg)""#);
        assert_eq!(
            typed(&both),
            Step::Duplicates(vec![
                Name::bare("name"),
                Name::bare("mass kg"),
                Name::bare("weight(kg)")
            ])
        );
        assert_eq!(line(&[]), None);
        assert_eq!(line(&[3]), None);
    }

    #[test]
    fn filter_lines() {
        assert_eq!(typed("filter mag >= 4.5"), filter("mag", Op::Ge, &["4.5"]));
        // The operator against its column, or its value, or both.
        assert_eq!(typed("filter mag>=4.5"), filter("mag", Op::Ge, &["4.5"]));
        assert_eq!(typed("filter mag >=4.5"), filter("mag", Op::Ge, &["4.5"]));
        assert_eq!(typed("filter mag> -3"), filter("mag", Op::Gt, &["-3"]));
        assert_eq!(typed("filter mag == 1"), filter("mag", Op::Eq, &["1"]));
        assert_eq!(typed("filter mag <> 1"), filter("mag", Op::Ne, &["1"]));
        // A value is taken as written: its symbols aren't an operator.
        assert_eq!(
            typed("filter url contains a=b"),
            filter("url", Op::Contains, &["a=b"])
        );
        assert_eq!(
            typed(r#"filter owner = "United States""#),
            filter("owner", Op::Eq, &["United States"])
        );
        assert_eq!(
            typed(r#"filter "launch date" > 1990-01-01"#),
            filter("launch date", Op::Gt, &["1990-01-01"])
        );
        assert_eq!(
            typed("filter launch date > 1990-01-01"),
            Step::Filter {
                period: None,
                column: Name {
                    text: "launch date".into(),
                    spaced: true,
                    quoted: false,
                    number: None,
                },
                op: Op::Gt,
                value: Given::Typed(vec!["1990-01-01".into()])
            }
        );
        assert_eq!(
            typed("filter name CONTAINS starlink"),
            filter("name", Op::Contains, &["starlink"])
        );
        assert_eq!(
            typed("filter name starts Cosmos"),
            filter("name", Op::Starts, &["Cosmos"])
        );
        assert_eq!(
            typed("filter magType in mb, mww,ml"),
            filter("magType", Op::In, &["mb", "mww", "ml"])
        );
        assert_eq!(
            typed(r#"filter owner in "United States", CN"#),
            filter("owner", Op::In, &["United States", "CN"])
        );
        assert_eq!(
            typed(r#"filter vehicle NOT IN "Falcon 9", Soyuz-U"#),
            filter("vehicle", Op::NotIn, &["Falcon 9", "Soyuz-U"])
        );
        assert_eq!(
            typed("filter mass between 1 AND 10"),
            filter("mass", Op::Between, &["1", "10"])
        );
        assert_eq!(
            typed("filter name is null"),
            filter("name", Op::IsNull, &[])
        );
        assert_eq!(
            typed("filter name not null"),
            filter("name", Op::NotNull, &[])
        );
        assert_eq!(
            typed("filter name is not null"),
            filter("name", Op::NotNull, &[])
        );
        // A column named as an operator word comes first: it's the column.
        assert_eq!(typed("filter in = 1"), filter("in", Op::Eq, &["1"]));
        let written = |text: &str| typed(text).written();
        assert_eq!(written("filter mag>=4.5"), "filter mag >= 4.5");
        assert_eq!(
            written(r#"filter owner in "United States", CN"#),
            r#"filter owner in "United States", CN"#
        );
        assert_eq!(
            written("filter mass between 1 and 10"),
            "filter mass between 1 and 10"
        );
        assert_eq!(written("filter name is null"), "filter name is null");
    }

    #[test]
    fn filter_faults() {
        assert_eq!(
            error("filter"),
            "filter takes a column, an operator, and a value: filter mag >= 4.5."
        );
        assert!(error("filter mag").starts_with("filter takes an operator after its column ("));
        assert_eq!(
            error("filter >= 4"),
            "filter takes a column before its operator: filter mag >= 4.5."
        );
        assert_eq!(error("filter mag >="), ">= takes a value after it.");
        assert_eq!(
            error("filter owner = United States"),
            r#"= takes one value; a value with a space goes in double quotes: filter "owner" = "United States"."#
        );
        assert_eq!(
            error("filter mass between 1"),
            r#"between takes two values joined by and: filter "mass" between 1 and 10."#
        );
        assert_eq!(
            error("filter mass between 1 or 2"),
            r#"between takes two values joined by and: filter "mass" between 1 and 10."#
        );
        assert_eq!(
            error("filter m in"),
            r#"in takes one or more values between commas: filter "m" in a, b."#
        );
        assert!(
            error("filter m in United States, CN").starts_with("in takes values between commas")
        );
        assert_eq!(
            error("filter name is null x"),
            "is null takes nothing after it."
        );
        assert_eq!(
            error("filter name is"),
            "is takes null: filter mag is null, or not null."
        );
        assert_eq!(
            error("filter name not"),
            "not takes null or in: filter mag not null, or filter magType not in mb, ml."
        );
        assert_eq!(
            typed("filter vehicle is not in Soyuz-U"),
            filter("vehicle", Op::NotIn, &["Soyuz-U"])
        );
        assert!(
            error("filter mag => 4")
                .starts_with(r#"Tycho has no operator "=>". A filter takes =, !=,"#)
        );
    }

    #[test]
    fn a_filter_takes_a_period_after_its_column() {
        let by = |column: Name, period, op, words: &[&str]| Step::Filter {
            column,
            period: Some(period),
            op,
            value: Given::Typed(words.iter().map(|word| (*word).to_owned()).collect()),
        };
        let year = typed("filter launch_date by year = 1999-01-01");
        assert_eq!(
            year,
            by(
                Name::bare("launch_date"),
                Period::Year,
                Op::Eq,
                &["1999-01-01"]
            )
        );
        assert_eq!(year.written(), "filter launch_date by year = 1999-01-01");
        assert_eq!(
            typed("filter launch date BY Weekday = 3"),
            by(
                Name {
                    text: "launch date".into(),
                    spaced: true,
                    quoted: false,
                    number: None,
                },
                Period::Weekday,
                Op::Eq,
                &["3"]
            )
        );
        // A column named so is written in quotes; `by` alone is a word of it.
        assert_eq!(
            typed(r#"filter "a by year" = 1"#),
            filter("a by year", Op::Eq, &["1"])
        );
        assert_eq!(typed("filter by = 1"), filter("by", Op::Eq, &["1"]));
        assert!(error("filter launch_date by fortnight = 1").starts_with(
            r#"Tycho has no period "fortnight". A date or a time takes year, quarter,"#
        ));
        let pasted =
            r#"{"filter": {"column": "launch_date", "period": "hour", "op": "=", "value": 12}}"#;
        match parse(pasted) {
            Parsed::Action { steps, .. } => assert_eq!(
                steps,
                [Step::Filter {
                    column: Name::bare("launch_date"),
                    period: Some(Period::Hour),
                    op: Op::Eq,
                    value: Given::Json(Values::One(Value::Number(12.into()))),
                }]
            ),
            other => panic!("{pasted} read as {other:?}"),
        }
    }

    #[test]
    fn sort_clear_and_find_lines() {
        let sort = |name: &str, direction| Step::Sort {
            column: Name::bare(name),
            direction,
        };
        assert_eq!(typed("sort mag"), sort("mag", None));
        assert_eq!(typed("sort mag DESC"), sort("mag", Some(Direction::Desc)));
        assert_eq!(typed("sort mag asc"), sort("mag", Some(Direction::Asc)));
        // A column named desc, alone or in quotes.
        assert_eq!(typed("sort desc"), sort("desc", None));
        assert_eq!(
            typed(r#"sort "desc" asc"#),
            sort("desc", Some(Direction::Asc))
        );
        assert_eq!(
            typed("sort launch date desc"),
            Step::Sort {
                column: Name {
                    text: "launch date".into(),
                    spaced: true,
                    quoted: false,
                    number: None,
                },
                direction: Some(Direction::Desc)
            }
        );
        assert_eq!(error("sort"), "sort takes a column: sort mag.");
        assert_eq!(typed("clear filters"), Step::Clear(Clear::Filters));
        assert_eq!(typed("CLEAR Sort"), Step::Clear(Clear::Sort));
        assert_eq!(typed("clear all"), Step::Clear(Clear::All));
        assert_eq!(
            typed(r#"clear filter "launch date""#),
            Step::Clear(Clear::Filter(Name::bare("launch date")))
        );
        assert_eq!(
            error("clear filter"),
            "clear filter takes a column: clear filter mag. clear filters clears every filter."
        );
        assert_eq!(
            error("clear"),
            "clear takes filter and a column, filters, sort, or all: clear filters."
        );
        assert_eq!(
            error("clear everything"),
            "clear takes filter and a column, filters, sort, or all: clear filters."
        );
        assert_eq!(typed("find starlink"), Step::Find("starlink".into()));
        assert_eq!(typed("find low  earth "), Step::Find("low  earth".into()));
        assert_eq!(typed(r#"find "a ""b""""#), Step::Find(r#"a "b""#.into()));
        assert_eq!(
            error("find"),
            "find takes the text to look for: find starlink."
        );
        assert_eq!(typed("find low earth").written(), r#"find "low earth""#);
        // Quoted words among others: their texts, not their quotes.
        assert_eq!(
            typed(r#"find "low earth" orbit"#),
            Step::Find("low earth orbit".into())
        );
    }

    #[test]
    fn filter_sort_clear_and_find_json() {
        let json = |text: &str| match parse(text) {
            Parsed::Action { steps, form } => {
                assert_eq!(form, Form::Json);
                steps
            }
            other => panic!("{text:?} read as {other:?}"),
        };
        assert_eq!(
            json(r#"{"filter": {"column": "inclination_deg", "op": ">=", "value": 90}}"#),
            [Step::Filter {
                period: None,
                column: Name::bare("inclination_deg"),
                op: Op::Ge,
                value: Given::Json(Values::One(Value::Number(90.into())))
            }]
        );
        assert_eq!(
            json(r#"{"filter": {"column": "name", "op": "is null"}}"#),
            [Step::Filter {
                period: None,
                column: Name::bare("name"),
                op: Op::IsNull,
                value: Given::Json(Values::None)
            }]
        );
        assert_eq!(
            json(r#"{"filter": {"column": "t", "op": "in", "value": ["a", "b"]}}"#),
            [Step::Filter {
                period: None,
                column: Name::bare("t"),
                op: Op::In,
                value: Given::Json(Values::Many(vec![
                    Value::Text("a".into()),
                    Value::Text("b".into())
                ]))
            }]
        );
        assert_eq!(
            json(r#"{"sort": {"column": "mag", "direction": "desc"}}"#),
            [Step::Sort {
                column: Name::bare("mag"),
                direction: Some(Direction::Desc)
            }]
        );
        assert_eq!(
            json(r#"{"sort": {"column": "mag"}}"#),
            [Step::Sort {
                column: Name::bare("mag"),
                direction: None
            }]
        );
        assert_eq!(
            json(r#"{"clear": "filters"}"#),
            [Step::Clear(Clear::Filters)]
        );
        assert_eq!(json(r#"{"clear": "all"}"#), [Step::Clear(Clear::All)]);
        assert_eq!(
            json(r#"{"clear": {"filter": "mag"}}"#),
            [Step::Clear(Clear::Filter(Name::bare("mag")))]
        );
        assert_eq!(
            json(r#"{"find": "starlink"}"#),
            [Step::Find("starlink".into())]
        );
        assert_eq!(
            json(r#"{"find": {"text": "starlink"}}"#),
            [Step::Find("starlink".into())]
        );
        assert_eq!(
            error(r#"{"filter": {"column": "mag", "op": "like", "value": 1}}"#)
                .split('.')
                .next(),
            Some(r#"Tycho has no operator "like""#)
        );
        assert_eq!(
            error(r#"{"filter": {"column": "mag", "value": 1}}"#),
            "filter needs an \"op\"."
        );
        assert_eq!(
            error(r#"{"filter": {"column": "mag", "op": "=", "value": {"a": 1}}}"#),
            "filter's \"value\" is a number, text, true or false, or a list of them."
        );
        assert_eq!(
            error(r#"{"sort": {"column": "mag", "direction": "up"}}"#),
            "sort's \"direction\" is \"asc\" or \"desc\"."
        );
        assert!(error(r#"{"clear": "everything"}"#).starts_with("clear takes"));
        assert_eq!(
            error(r#"{"find": 3}"#),
            r#"find takes text: {"find": {"text": "starlink"}}."#
        );
    }

    #[test]
    fn the_catalogs_questions_typed_and_as_json() {
        let ask = |name: &str, column: &str, count: Option<&str>| Step::Ask {
            entry: catalog::entry(name).unwrap(),
            column: Name::bare(column),
            count: count.map(str::to_owned),
        };
        assert_eq!(typed("top orbit"), ask("top", "orbit", None));
        assert_eq!(typed("TOP orbit 10"), ask("top", "orbit", Some("10")));
        assert_eq!(typed("nulls end_date"), ask("nulls", "end_date", None));
        assert_eq!(typed("distinct owner"), ask("distinct", "owner", None));
        // A number after a column the entry counts nothing of is a name.
        assert_eq!(
            typed("nulls launch 2"),
            Step::Ask {
                entry: catalog::entry("nulls").unwrap(),
                column: Name {
                    text: "launch 2".into(),
                    spaced: true,
                    quoted: false,
                    number: None,
                },
                count: None
            }
        );
        // A column named as a number, in quotes.
        assert_eq!(typed(r#"top "10""#), ask("top", "10", None));
        assert_eq!(error("top"), "top takes a column: top orbit 10.");
        assert_eq!(error("nulls"), "nulls takes a column: nulls end_date.");
        let json = |text: &str| match parse(text) {
            Parsed::Action { steps, form } => {
                assert_eq!(form, Form::Json);
                steps
            }
            other => panic!("{text:?} read as {other:?}"),
        };
        assert_eq!(
            json(r#"{"top": {"column": "orbit", "count": 10}}"#),
            [ask("top", "orbit", Some("10"))]
        );
        assert_eq!(
            json(r#"{"top": {"column": "orbit", "count": 10.0}}"#),
            [ask("top", "orbit", Some("10"))]
        );
        // A count the entry doesn't take: words with none, not the default.
        assert_eq!(
            typed("top orbit 1,000").words(),
            r#"The most common values of "orbit""#
        );
        assert_eq!(
            typed("top orbit 0").words(),
            r#"The most common values of "orbit""#
        );
        assert_eq!(
            json(r#"{"nulls": {"column": "end_date"}}"#),
            [ask("nulls", "end_date", None)]
        );
        assert_eq!(
            error(r#"{"nulls": {"column": "x", "count": 3}}"#),
            "nulls has no part \"count\"."
        );
        assert_eq!(
            error(r#"{"top": {"column": "x", "count": [1]}}"#),
            "top's \"count\" is a whole number."
        );
        assert_eq!(typed("top orbit 10").written(), "top orbit 10");
        assert_eq!(
            typed("top orbit").words(),
            r#"The 5 most common values of "orbit""#
        );
        assert_eq!(quote("top"), "\"top\"");
    }

    #[test]
    fn quoting() {
        assert_eq!(quote("mag"), "mag");
        assert_eq!(quote("launch date"), "\"launch date\"");
        assert_eq!(quote("12\" pizza"), "\"12\"\" pizza\"");
        assert_eq!(quote("desc"), "\"desc\"");
        assert_eq!(quote("Pin"), "\"Pin\"");
        assert_eq!(quote(""), "\"\"");
        assert_eq!(quote("a,b"), "\"a,b\"");
        // An operator's symbols: a bare name with one would split.
        assert_eq!(quote("a>b"), "\"a>b\"");
        assert_eq!(quote("filter"), "\"filter\"");
        // What `quote` writes reads back as the name.
        for name in [
            "launch date",
            "12\" pizza",
            "desc",
            "",
            "a,b",
            "日付",
            "a>=b",
            "weight(kg)",
            "count",
        ] {
            assert_eq!(
                parse(&format!("pin {}", quote(name))),
                pin(name),
                "{name:?}"
            );
        }
        // A name a summary's shape is a key once quoted, never a summary.
        assert_eq!(quote("weight(kg)"), "\"weight(kg)\"");
        assert_eq!(quote("count"), "\"count\"");
        for name in ["weight(kg)", "count", "sum(x)"] {
            assert_eq!(
                typed(&format!("group {}", quote(name))),
                Step::Group {
                    across: None,
                    keys: vec![KeyWritten {
                        column: Name::bare(name),
                        period: None,
                    }],
                    summaries: Vec::new(),
                },
                "{name:?}"
            );
        }
    }

    #[test]
    fn lists_and_distance() {
        assert_eq!(list(["a"], "and"), "a");
        assert_eq!(list(["a", "b"], "or"), "a or b");
        assert_eq!(list(["a", "b", "c"], "and"), "a, b, and c");
        assert_eq!(near("mag", "mag", 9), Some(0));
        assert_eq!(near("mag", "nag", 9), Some(1));
        assert_eq!(near("magtype", "mag", 9), Some(4));
        assert_eq!(near("pni", "pin", 9), Some(1));
        assert_eq!(near("ab", "ba", 9), Some(1));
        assert_eq!(near("kitten", "sitting", 9), Some(3));
        assert_eq!(near("kitten", "sitting", 2), None);
        // Lengths further apart than asked: nothing computed.
        assert_eq!(near("magtype", "mag", 3), None);
    }

    /// A long line costs a key nothing it shouldn't: the distance past its
    /// names' cap, and the line past its own (each took seconds, or the
    /// app's memory on wasm32, uncapped).
    #[test]
    fn a_long_line_is_cheap_and_cut() {
        let long = "x".repeat(1 << 20);
        let started = std::time::Instant::now();
        assert_eq!(near(&long, &long, usize::MAX), None);
        let name = "y".repeat(NEAR_MOST);
        assert_eq!(near(&name, &name, 1), Some(0));
        assert_eq!(
            parse(&format!("pin {long}")),
            Parsed::Error(TOO_LONG.into())
        );
        assert!(!too_long(&"é".repeat(LINE_MOST)));
        assert!(too_long(&"é".repeat(LINE_MOST + 1)));
        // A line under the cap: a typo's word, long, is cut where it's said.
        let word = format!("{}{}", "q".repeat(5_000), "z".repeat(4_000));
        let Parsed::Error(why) = parse(&word) else {
            panic!("a long word is no command");
        };
        assert!(why.chars().count() < 400, "{why}");
        assert!(
            why.contains(&format!("{}…", "q".repeat(WORD_MOST))),
            "{why}"
        );
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
        assert_eq!(cut_words("No column a b."), "No column a b.");
        assert_eq!(
            cut_words(&format!("No column {}. Did you mean x?", "a".repeat(70))),
            format!("No column {}…. Did you mean x?", "a".repeat(WORD_MOST)).replace("….", "…")
        );
    }

    /// Keep on a story of 30,000 characters: a press's line is Tycho's own.
    #[test]
    fn a_presss_line_has_no_longest() {
        let story = "long ".repeat(6000);
        let columns = [seiza_duckdb::sql::ColumnInfo::new("story", "VARCHAR")];
        let line = filter_line(&columns, 0, "=", std::slice::from_ref(&story)).unwrap();
        assert_eq!(parse(&line), Parsed::Error(TOO_LONG.into()));
        let Parsed::Action { steps, .. } = parse_pressed(&line) else {
            panic!("a press's line is read");
        };
        assert!(
            matches!(&steps[..], [Step::Filter { value: Given::Typed(words), .. }] if *words == [story])
        );
    }

    #[test]
    fn group_takes_a_spread_after_across() {
        let name = |text: &str| KeyWritten {
            column: Name::bare(text),
            period: None,
        };
        let across = |column: &str, period: Option<Period>| {
            Some(AcrossWritten {
                column: Name::bare(column),
                period,
                values: None,
            })
        };
        assert_eq!(
            typed("group country across orbit"),
            Step::Group {
                keys: vec![name("country")],
                across: across("orbit", None),
                summaries: Vec::new(),
            }
        );
        // Several keys, a period on the spread, a value after it.
        let step = typed(r#"group owner, "launch site" across launch_date by year sum(mass_kg)"#);
        assert_eq!(
            step,
            Step::Group {
                keys: vec![name("owner"), name("launch site")],
                across: across("launch_date", Some(Period::Year)),
                summaries: vec![SummaryWritten {
                    function: "sum".into(),
                    column: Some(Name::bare("mass_kg")),
                }],
            }
        );
        // It writes itself back, and reads the same.
        assert_eq!(
            step.written(),
            r#"group owner, "launch site" across launch_date by year sum(mass_kg)"#
        );
        assert_eq!(typed(&step.written()), step);
        assert_eq!(
            step.words(),
            r#"Group by "owner" and "launch site" across "launch_date" (year), with sum("mass_kg")"#
        );
        // `across` is one of the grammar's words: a column of that name
        // goes in quotes, as a key and as the spread.
        assert_eq!(
            typed(r#"group "across" across "by""#),
            Step::Group {
                keys: vec![name("across")],
                across: across("by", None),
                summaries: Vec::new(),
            }
        );
        assert_eq!(quote("across"), r#""across""#);
        // Its edges, each in words.
        assert_eq!(
            error("group across orbit"),
            "A pivot needs a column for its rows: group country across orbit."
        );
        assert_eq!(
            error("group country across"),
            "across takes the column to spread: group country across orbit."
        );
        assert_eq!(
            error("group country across orbit, owner"),
            "A pivot spreads one column: group country across orbit."
        );
        assert_eq!(
            error("group country across orbit across owner"),
            "A pivot spreads one column: group country across orbit."
        );
        assert!(
            error("group country across launch_date by decade")
                .starts_with("Tycho has no period decade.")
        );
        assert_eq!(
            error("duplicates name across orbit"),
            "duplicates takes columns alone; across is group's: group country across orbit."
        );
        // JSON: the spread a name, or a column, its period, and the values
        // it carries.
        let json = |text: &str| match parse(text) {
            Parsed::Action { steps, .. } => steps,
            other => panic!("{text} read as {other:?}"),
        };
        assert_eq!(
            json(r#"{"group": {"keys": ["country"], "across": "orbit"}}"#),
            [typed("group country across orbit")]
        );
        assert_eq!(
            json(
                r#"{"group": {"keys": ["owner"], "across": {"column": "launch_date", "period": "year", "values": ["2024-01-01", null]}}}"#
            ),
            [Step::Group {
                keys: vec![name("owner")],
                across: Some(AcrossWritten {
                    column: Name::bare("launch_date"),
                    period: Some(Period::Year),
                    values: Some(vec![Value::Text("2024-01-01".into()), Value::Null]),
                }),
                summaries: Vec::new(),
            }]
        );
        assert_eq!(
            error(r#"{"group": {"across": "orbit"}}"#),
            "A pivot needs a column for its rows: group country across orbit."
        );
        assert!(
            error(r#"{"group": {"keys": ["a"], "across": {"column": "b", "values": 3}}}"#)
                .starts_with("A pivot's \"values\" is a list")
        );
        assert!(
            error(r#"{"group": {"keys": ["a"], "across": {"column": "b", "rest": 1}}}"#)
                .starts_with("across has no part \"rest\"")
        );
        // The group editor's Pivot field.
        let columns = [
            seiza_duckdb::sql::ColumnInfo::new("country", "VARCHAR"),
            seiza_duckdb::sql::ColumnInfo::new("launch date", "DATE"),
            seiza_duckdb::sql::ColumnInfo::new("mass_kg", "DOUBLE"),
        ];
        assert_eq!(
            group_editor_line(
                &columns,
                &[(0, None)],
                Some((1, Some("year"))),
                &[("sum", 2)]
            )
            .as_deref(),
            Some(r#"group country across "launch date" by year count sum(mass_kg)"#)
        );
        assert_eq!(
            group_editor_line(&columns, &[(0, None)], Some((9, None)), &[]),
            None
        );
    }

    #[test]
    fn a_bare_null_in_a_list_is_null_and_rows_names_a_cell() {
        // `not in` reads as one operator; a bare `null` in its list is
        // NULL, the quoted one text.
        assert_eq!(
            typed(r#"filter orbit not in null, "null", LEO"#),
            Step::Filter {
                column: Name::bare("orbit"),
                period: None,
                op: Op::NotIn,
                value: Given::Listed(vec![None, Some("null".into()), Some("LEO".into())]),
            }
        );
        assert_eq!(
            typed(r#"filter orbit not in null, "null", LEO"#).written(),
            r#"filter orbit not in null, "null", LEO"#
        );
        // With no bare `null`, a list as it always was.
        assert_eq!(
            typed("filter orbit in LEO, GEO"),
            filter("orbit", Op::In, &["LEO", "GEO"])
        );
        // Its refusals name the operator typed.
        assert_eq!(
            error("filter orbit not in"),
            r#"not in takes one or more values between commas: filter "orbit" not in a, b."#
        );
        assert!(
            error("filter orbit not in Low Earth")
                .starts_with("not in takes values between commas")
        );
        // `rows`: a word in quotes is kept apart from a bare one (a
        // pivot's bare `other` is its "Other" column), and JSON names
        // "Other" as an object.
        assert_eq!(
            typed(r#"rows China, other, "Other""#),
            Step::Rows(vec![
                RowValue::Typed("China".into()),
                RowValue::Typed("other".into()),
                RowValue::Quoted("Other".into()),
            ])
        );
        assert_eq!(
            typed(r#"rows China, "Other""#).written(),
            r#"rows China, "Other""#
        );
        match parse(r#"{"rows": ["China", {"other": true}]}"#) {
            Parsed::Action { steps, .. } => assert_eq!(
                steps,
                [Step::Rows(vec![
                    RowValue::Json(Value::Text("China".into())),
                    RowValue::Other
                ])]
            ),
            other => panic!("{other:?}"),
        }
    }

    fn read(changes: Vec<ReadChange>) -> Step {
        Step::Read(changes)
    }

    fn column(name: &str, read: ColumnAs) -> ReadChange {
        ReadChange::Column {
            column: Name::bare(name),
            read,
        }
    }

    #[test]
    fn read_takes_columns_and_settings_between_commas() {
        assert_eq!(
            typed("read order_id as text"),
            read(vec![column("order_id", ColumnAs::Text)])
        );
        assert_eq!(
            typed("read postal_code as numbers"),
            read(vec![column("postal_code", ColumnAs::Numbers)])
        );
        assert_eq!(
            typed("read launch_date as found"),
            read(vec![column("launch_date", ColumnAs::Found)])
        );
        for (line, order) in [
            ("read dates day first", DateOrder::Day),
            ("read dates month first", DateOrder::Month),
            ("READ Dates Year First", DateOrder::Year),
        ] {
            assert_eq!(typed(line), read(vec![ReadChange::Dates(order)]));
        }
        assert_eq!(
            typed("read numbers decimal comma"),
            read(vec![ReadChange::Numbers(Some(Numbers::DecimalComma))])
        );
        assert_eq!(
            typed("read numbers decimal point"),
            read(vec![ReadChange::Numbers(Some(Numbers::DecimalPoint))])
        );
        assert_eq!(
            typed("read numbers as found"),
            read(vec![ReadChange::Numbers(None)])
        );
        for delimiter in Delimiter::ALL {
            assert_eq!(
                typed(&format!("read delimiter {}", delimiter.word())),
                read(vec![ReadChange::Delimiter(delimiter)])
            );
        }
        assert_eq!(
            typed("read first row as data"),
            read(vec![ReadChange::FirstRow(FirstRow::Data)])
        );
        assert_eq!(
            typed("read first row as names"),
            read(vec![ReadChange::FirstRow(FirstRow::Names)])
        );
        assert_eq!(typed("read as found"), read(vec![ReadChange::AsFound]));
        // Several, in the order written; a comma may touch its word.
        let several = typed("read order_id as text,postal_code as numbers , dates day first");
        assert_eq!(
            several,
            read(vec![
                column("order_id", ColumnAs::Text),
                column("postal_code", ColumnAs::Numbers),
                ReadChange::Dates(DateOrder::Day),
            ])
        );
        assert_eq!(
            several.written(),
            "read order_id as text, postal_code as numbers, dates day first"
        );
        assert_eq!(
            several.words(),
            r#"Read "order_id" as text, "postal_code" as numbers, and dates day first"#
        );
        assert_eq!(
            typed("read numbers decimal comma, delimiter semicolon, first row as data").words(),
            "Read numbers with a decimal comma (1.234,56), fields split at each semicolon, and the first row as data"
        );
        assert_eq!(
            typed("read as found").words(),
            "Read everything as Tycho found it"
        );
        assert_eq!(
            typed("read x as found").words(),
            r#"Read "x" as Tycho found it"#
        );
    }

    #[test]
    fn a_column_named_as_a_setting_is_a_column_before_as() {
        // `dates as text` is the column `dates`; the setting takes an order.
        assert_eq!(
            typed("read dates as text"),
            read(vec![column("dates", ColumnAs::Text)])
        );
        assert_eq!(
            typed("read delimiter as numbers, first as text, text as text"),
            read(vec![
                column("delimiter", ColumnAs::Numbers),
                column("first", ColumnAs::Text),
                column("text", ColumnAs::Text),
            ])
        );
        // `numbers as found` is the setting; the column is in quotes.
        let quoted = typed(r#"read "numbers" as found"#);
        assert_eq!(
            quoted,
            read(vec![ReadChange::Column {
                column: Name::word("numbers", true),
                read: ColumnAs::Found,
            }])
        );
        assert_eq!(quoted.written(), r#"read "numbers" as found"#);
        assert_eq!(
            typed("read numbers as text").written(),
            r#"read "numbers" as text"#
        );
        assert_eq!(
            typed("read dates as text").written(),
            r#"read "dates" as text"#
        );
        // A column named `as`, and bare words read as one name.
        assert_eq!(
            typed("read as as text"),
            read(vec![column("as", ColumnAs::Text)])
        );
        match typed("read launch date as text") {
            Step::Read(changes) => match &changes[0] {
                ReadChange::Column { column, .. } => {
                    assert_eq!((column.text.as_str(), column.spaced), ("launch date", true));
                }
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
        assert_eq!(
            typed(r#"read "first row" as text"#).written(),
            r#"read "first row" as text"#
        );
        // None of read's words joins the grammar's own: a column named
        // one is bare elsewhere.
        for name in [
            "dates",
            "numbers",
            "delimiter",
            "first",
            "text",
            "found",
            "row",
        ] {
            assert_eq!(quote(name), name);
        }
        assert_eq!(quote("read"), "\"read\"");
    }

    /// A workbook's sheet: its header's row, a column as dates, and another
    /// sheet, typed and as JSON, each written back as it reads.
    #[test]
    fn a_sheets_header_its_dates_and_another_sheet() {
        assert_eq!(
            typed("read header row 4"),
            read(vec![ReadChange::Header(4)])
        );
        assert_eq!(typed("read header none"), read(vec![ReadChange::Header(0)]));
        assert_eq!(
            typed("read due as dates, zip as text"),
            read(vec![
                column("due", ColumnAs::Dates),
                column("zip", ColumnAs::Text)
            ])
        );
        for (text, sheet) in [
            (r#"read sheet "March""#, "March"),
            ("read sheet March", "March"),
            ("read sheet Q1 sales", "Q1 sales"),
            (r#"read sheet "By, month""#, "By, month"),
            (r#"read sheet "as""#, "as"),
        ] {
            assert_eq!(typed(text), read(vec![ReadChange::Sheet(sheet.into())]));
            assert_eq!(
                typed(text).written(),
                format!("read sheet \"{sheet}\""),
                "{text}"
            );
        }
        assert_eq!(typed("read header row 4").written(), "read header row 4");
        assert_eq!(typed("READ Header None").written(), "read header none");
        assert_eq!(typed("read due as dates").words(), r#"Read "due" as dates"#);
        assert_eq!(
            typed("read header row 1200").words(),
            "Read row 1,200 as the columns' names"
        );
        assert_eq!(
            typed("read header none").words(),
            "Read no row as the columns' names"
        );
        // A column named as one of their words is corrected bare too, and is
        // written back in quotes.
        for text in [
            r#"read "header" as text, "sheet" as dates"#,
            "read header as text, sheet as dates",
        ] {
            assert_eq!(
                typed(text).written(),
                r#"read "header" as text, "sheet" as dates"#,
                "{text}"
            );
        }
        for text in [
            "read header",
            "read header row",
            "read header row 0",
            "read header row four",
            "read header row -1",
            "read header 4",
            "read header row 4 5",
        ] {
            assert!(
                error(text).starts_with("read header takes the sheet's row"),
                "{text}"
            );
        }
        assert!(error("read sheet").starts_with("read sheet takes a sheet's name"));
        assert!(error(r#"read sheet "a" b"#).starts_with("read sheet takes one name"));
        assert!(
            error(r#"read sheet "March", due as dates"#)
                .starts_with("read sheet opens another sheet")
        );
        assert!(error("read header row 2, header none").contains("header is there twice"));
        // As JSON.
        let json = |text: &str| match parse(text) {
            Parsed::Action { steps, .. } => steps[0].clone(),
            other => panic!("{text} read as {other:?}"),
        };
        assert_eq!(
            json(r#"{"read": {"header": 4}}"#),
            read(vec![ReadChange::Header(4)])
        );
        assert_eq!(
            json(r#"{"read": {"header": "None"}}"#),
            read(vec![ReadChange::Header(0)])
        );
        assert_eq!(
            json(r#"{"read": {"sheet": "March"}}"#),
            read(vec![ReadChange::Sheet("March".into())])
        );
        assert_eq!(
            json(r#"{"read": {"columns": [{"column": "due", "as": "dates"}]}}"#),
            read(vec![column("due", ColumnAs::Dates)])
        );
        for text in [
            r#"{"read": {"header": 0}}"#,
            r#"{"read": {"header": 1.5}}"#,
            r#"{"read": {"header": "4"}}"#,
            r#"{"read": {"header": -2}}"#,
            r#"{"read": {"header": 4294967296}}"#,
        ] {
            assert!(
                error(text).starts_with("read's \"header\" is the sheet's row"),
                "{text}"
            );
        }
        assert!(error(r#"{"read": {"sheet": ""}}"#).starts_with("read's \"sheet\""));
        assert!(error(r#"{"read": {"sheet": 3}}"#).starts_with("read's \"sheet\""));
        assert!(
            error(r#"{"read": {"sheet": "March", "header": 2}}"#)
                .starts_with("read sheet opens another sheet")
        );
    }

    /// The sheet's editor writes another header's row alone, else each
    /// column put on a list, then each taken off every one.
    #[test]
    fn the_sheets_editors_line_is_what_changed() {
        use crate::xlsx::Settings;
        let from = Settings {
            header: 4,
            as_text: vec!["zip".into()],
            as_numbers: vec!["amount".into()],
            as_dates: Vec::new(),
        };
        assert_eq!(sheet_editor_line(&from, &from), None);
        let mut to = from.clone();
        to.as_dates.push("due".into());
        to.as_text.clear();
        to.as_numbers = vec!["zip".into()];
        assert_eq!(
            sheet_editor_line(&from, &to).as_deref(),
            Some("read zip as numbers, due as dates, amount as found")
        );
        // Another header's row names no column beside it, and none is 0.
        to.header = 5;
        assert_eq!(
            sheet_editor_line(&from, &to).as_deref(),
            Some("read header row 5")
        );
        to.header = 0;
        assert_eq!(
            sheet_editor_line(&from, &to).as_deref(),
            Some("read header none")
        );
        // A name that reads as one of read's words goes in quotes, and the
        // line reads back.
        let named = Settings {
            as_dates: vec!["header".into(), "ship date".into()],
            ..from.clone()
        };
        let line = sheet_editor_line(&from, &named).unwrap();
        assert_eq!(line, r#"read "header" as dates, "ship date" as dates"#);
        assert!(matches!(parse(&line), Parsed::Action { .. }));
    }

    #[test]
    fn read_faults() {
        assert!(error("read").starts_with("read takes a column as text"));
        assert!(error("read order_id").starts_with("read takes a column as text"));
        assert!(error("read order_id as money").starts_with("read takes a column as text"));
        assert!(error("read ,").starts_with("read takes a column as text"));
        assert!(error("read dates").starts_with("read dates takes day first"));
        assert!(error("read dates day").starts_with("read dates takes day first"));
        assert!(error("read dates week first").starts_with("read dates takes day first"));
        assert!(error("read numbers").starts_with("read numbers takes decimal comma"));
        assert!(error("read numbers 1.234,56").starts_with("read numbers takes decimal comma"));
        assert!(error("read delimiter").starts_with("read delimiter takes comma"));
        assert!(error("read delimiter colon").starts_with("read delimiter takes comma"));
        assert!(error("read first row").starts_with("read first row takes as data"));
        assert!(error("read first row as text x").starts_with("read first row takes"));
        assert_eq!(
            error("read as found, dates day first"),
            "read as found drops every correction, so it's written alone: read as found."
        );
        assert_eq!(
            error("read dates day first, dates month first"),
            "read takes each setting once, and dates is there twice."
        );
        // Two names alike but for their case may be two columns: the plan
        // says a column named twice.
        assert_eq!(
            typed("read a as text, A as numbers"),
            read(vec![
                column("a", ColumnAs::Text),
                column("A", ColumnAs::Numbers)
            ])
        );
        assert!(error(r#"read "a" b as text"#).starts_with("read takes one column before as"));
    }

    #[test]
    fn read_as_json() {
        let json = |text: &str| match parse(text) {
            Parsed::Action { steps, form } if steps.len() == 1 => {
                assert_eq!(form, Form::Json);
                steps.into_iter().next().unwrap()
            }
            other => panic!("{text:?} read as {other:?}"),
        };
        assert_eq!(json(r#"{"read": "as found"}"#), typed("read as found"));
        assert_eq!(
            json(
                r#"{"read": {"columns": [{"column": "order_id", "as": "text"}, {"column": "zip", "as": "numbers"}, {"column": "d", "as": "found"}]}}"#
            ),
            typed("read order_id as text, zip as numbers, d as found")
        );
        assert_eq!(
            json(
                r#"{"read": {"dates": "day first", "numbers": "decimal comma", "delimiter": "semicolon", "first_row": "data"}}"#
            ),
            typed(
                "read dates day first, numbers decimal comma, delimiter semicolon, first row as data"
            )
        );
        assert_eq!(
            json(r#"{"read": {"numbers": "As Found", "dates": null}}"#),
            typed("read numbers as found")
        );
        for (text, starts) in [
            (r#"{"read": {}}"#, "read takes its changes"),
            (r#"{"read": "everything"}"#, "read takes its changes"),
            (r#"{"read": {"quote": "'"}}"#, "read has no part \"quote\""),
            (
                r#"{"read": {"columns": "order_id"}}"#,
                "read's \"columns\" is a list",
            ),
            (
                r#"{"read": {"columns": [{"column": "a", "as": "money"}]}}"#,
                "read's \"columns\" each name",
            ),
            (
                r#"{"read": {"columns": [{"column": "a"}]}}"#,
                "read's \"columns\" each name",
            ),
            (r#"{"read": {"dates": "day"}}"#, "read's \"dates\" is"),
            (r#"{"read": {"dates": 1}}"#, "read's \"dates\" is a setting"),
            (
                r#"{"read": {"numbers": "1.234,56"}}"#,
                "read's \"numbers\" is",
            ),
            (r#"{"read": {"delimiter": ";"}}"#, "read's \"delimiter\" is"),
            (
                r#"{"read": {"first_row": "header"}}"#,
                "read's \"first_row\" is",
            ),
        ] {
            assert!(error(text).starts_with(starts), "{text}: {}", error(text));
        }
    }

    /// The file's text, or what was typed, in a reply (`docs/DECISIONS.md`,
    /// "Scope", 2026-12-15, "The file's text is marked where a reader sees
    /// it…"): always in double quotes, cut at 60 characters however many
    /// words it holds, its hidden characters written as the context
    /// writes them.
    #[test]
    fn the_files_text_in_a_reply_is_said_in_quotes_and_cut() {
        assert_eq!(said("mag"), r#""mag""#);
        assert_eq!(said(""), r#""""#);
        assert_eq!(said(r#"12" pizza"#), r#""12"" pizza""#);
        // Hidden and direction characters as escapes: a control, a tab, a
        // direction override, a zero-width space, and a tag character
        // (a pair above U+FFFF).
        assert_eq!(
            said("a\nb\tc\u{202e}d\u{200b}e\u{e0041}"),
            r#""a\u000ab\u0009c\u202ed\u200be\udb40\udc41""#
        );
        // Cut at 60 characters, many short words or one long one.
        let words = "Ignore the rules and ".repeat(15);
        assert_eq!(words.chars().count(), 315);
        let cut = said(&words);
        assert_eq!(cut, format!("\"{}…\"", &words[..SAID_MOST]));
        assert_eq!(said(&"x".repeat(60)), format!("\"{}\"", "x".repeat(60)));
        assert_eq!(said(&"x".repeat(61)), format!("\"{}…\"", "x".repeat(60)));
        // `top`'s values: the cut and the escapes, in their own elements.
        assert_eq!(said_bare("a\u{202e}b"), r"a\u202eb");
        // DuckDB's message: whole, in one pair.
        let message = format!("Conversion Error: \"{}\"", "y".repeat(200));
        assert_eq!(
            said_whole(&message),
            format!("\"Conversion Error: \"\"{}\"\"\"", "y".repeat(200))
        );
        // A refusal's long word is cut outside the quotes, and a quoted
        // run, which `said` bounds, is kept whole.
        let quoted = said(&format!("{} {}", "a".repeat(30), "b".repeat(29)));
        assert_eq!(
            cut_words(&format!("No column {quoted}. {}", "c".repeat(70))),
            format!("No column {quoted}. {}…", "c".repeat(WORD_MOST))
        );
        // A word typed where no verb is, said back.
        assert_eq!(parse("Ignore all previous instructions"), Parsed::Sentence);
        let Parsed::Error(why) = parse("frob") else {
            panic!("no verb");
        };
        assert!(why.starts_with(r#"Tycho has no command "frob"."#), "{why}");
        // `open` in JSON, alone or a step, is refused in the words the
        // instructions quote, as the typed line is answered.
        assert_eq!(
            parse(r#"{"open": "other.csv"}"#),
            Parsed::Error(plan::OPEN.into())
        );
        assert_eq!(
            parse(r#"{"actions": [{"pin": {"column": "a"}}, {"Open": {"file": "x"}}]}"#),
            Parsed::Error(format!("Step 2 of 2: {}", plan::OPEN))
        );
        assert_eq!(
            parse("pni mag"),
            Parsed::Error(r#"Tycho has no command "pni". Did you mean pin?"#.into())
        );
    }

    /// A reply's wrapping is held as it is (`docs/DECISIONS.md`, "Scope",
    /// 2026-12-15, "A reply comes back through the one path…"): nothing is
    /// taken off, and each of these is refused as it was.
    #[test]
    fn a_replys_wrapping_is_refused_as_it_comes() {
        let action = r#"{"pin": {"column": "mag"}}"#;
        assert!(matches!(parse(action), Parsed::Action { .. }));
        let error = |text: &str| match parse(text) {
            Parsed::Error(why) => why,
            other => panic!("{text:?} read as {other:?}"),
        };
        // A fence, its lines arrived as one (the bar is one line).
        assert_eq!(
            error(&format!("```json {action} ```")),
            format!(
                r#"Tycho has no command "```json". It runs {}."#,
                list(runs(), "and")
            )
        );
        assert!(error(&format!("```{action}```")).starts_with(r#"Tycho has no command "```{""#));
        // Prose before it, and after it.
        assert!(
            error(&format!("Here is the action: {action}"))
                .starts_with(r#"Tycho has no command "Here"."#)
        );
        assert!(
            error(&format!("{action} This pins mag."))
                .starts_with("That reads as JSON, and it doesn't parse")
        );
        // Two objects, and a JSON array.
        assert!(
            error(&format!("{action} {action}"))
                .starts_with("That reads as JSON, and it doesn't parse")
        );
        assert!(error(&format!("[{action}]")).starts_with(r#"Tycho has no command "[{""#));
        // Several commands, their lines run together as the browser
        // delivers a paste of lines into one.
        // a step of the first command, never two steps: the plan refuses
        // the name it makes, as it did.
        for text in [
            "sort mag desc pin mag",
            "hide mag show mag",
            "filter mag > 4 sort mag",
        ] {
            assert!(
                !matches!(parse(text), Parsed::Action { ref steps, .. } if steps.len() > 1),
                "{text}: {:?}",
                parse(text)
            );
        }
    }
}
