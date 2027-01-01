//! A view as it is written down: the short form a link and a kept view
//! hold (`docs/DECISIONS.md`, "Scope", 2026-12-19, "A view is written in
//! a short form of its own…", "A link is input from outside…", "A written
//! pivot holds its column and its period alone…", and "A kept file is
//! matched by its name, then checked by its columns…").
//!
//! - **The form** ([`Written`]) says what the visitor did, never the file:
//!   a version, the view's name, the source (its kind, its name, a
//!   workbook's sheet, a CSV's or a sheet's corrections; no row count),
//!   only the columns given a width, a
//!   format, or hidden, an `order` only where a column moved or the pin
//!   changed, and the filters, sort, grouping, and shade. What Tycho set
//!   by itself as the view opened is left out
//!   ([`crate::view::Controller::as_opened`]). A pivot's spread is its
//!   column and its period alone: its values are read again from the
//!   file. `ViewState`, the probe's and the log's form, is unchanged.
//! - **It holds no verb.** Every type here refuses a field it doesn't
//!   know, so a state that holds `export`, an address, a pivot's values or
//!   counts, or anything else no state has is refused whole.
//! - **One reader for input from outside** ([`read`]): one cap
//!   ([`VIEW_MOST`]) on the text, a later version said as one, the bounds
//!   no type holds (a width, a format's suffix and decimals, a pin past
//!   its run), and the names cleaned. Each refusal is whole, before
//!   anything is built ([`Unread`]).
//! - **The check against a file** ([`Written::over`]): what chooses or
//!   orders the rows decides whether the view opens ([`Misfit`]); a column
//!   named only for a width, a format, hiding, or a place is dropped
//!   without a word where the file lacks it. A grouping is checked by the
//!   one function a typed `group` meets ([`Grouping::asked`]), and each
//!   filter's values are made one against the file's column.
//! - **A view is made in two steps** ([`Opening::made`], then
//!   [`Opening::settle`]), so whoever opens it fits a pivot to its table
//!   between them; a pivot's spread columns take theirs once its values
//!   are read ([`Opening::settle_spread`]), nothing else touched then.
//!
//! How it rides an address is [`address`]; how a file's views are kept on
//! the device, [`entry`]; and how two tabs' are one set, [`merge`]. **A
//! field added to a view's state later** is added here too, read when
//! missing as the earlier builds meant it, or [`VERSION`] goes up, and
//! [`entry::ENTRY_VERSION`] with it. **A view is written at the version of
//! the first build that reads its kind** ([`version_of`]): a workbook's at
//! 2, every other file's at 1, so a tab or a link's reader of an older
//! build still reads those, and says a workbook's is a newer Tycho's.

use std::fmt;

use seiza_duckdb::sql::ColumnInfo;
use serde::{Deserialize, Serialize};

use crate::command::said;
use crate::filter::{Filter, FilterRefused, Filters, Kind, SortView};
use crate::group::{Asked, GroupRefused, Grouping, Key, Period, SpreadAsked, Summary};
use crate::read::Corrections;
use crate::view::{
    Controller, DECIMALS_MOST, Format, Of, SUFFIX, Shade, SourceKind, SourceView, WIDTH_MOST,
};
use crate::views::Name;

pub mod address;
pub mod entry;
pub mod keep;
pub mod link;
pub mod lost;
pub mod merge;

#[cfg(test)]
mod model;
#[cfg(test)]
pub(crate) mod tests;

/// The form's version: a build reads its own and every earlier one, and
/// says a later one as made by a newer Tycho.
pub const VERSION: u32 = 2;

/// The version a view of a file of `kind` is written at: the first that
/// reads it. 2 added a workbook, and its sheet.
pub fn version_of(kind: SourceKind) -> u32 {
    match kind {
        SourceKind::Xlsx => 2,
        SourceKind::Sample
        | SourceKind::Parquet
        | SourceKind::Csv
        | SourceKind::Jsonl
        | SourceKind::Url => 1,
    }
}

/// The most a view's written text holds, in UTF-8 bytes: a link's after it
/// is inflated and a kept view's alike. The one cap, in place of a count
/// of filters, values, or names.
pub const VIEW_MOST: usize = 64 * 1024;

/// The latest time a kept view, a tombstone, or an entry holds, in
/// milliseconds since the epoch: 2^53, the largest whole number the page
/// holds exactly, and far past any clock. A time from storage past it is
/// not Tycho's, and with it no later change could be later.
pub const AT_MOST: u64 = 1 << 53;

/// The most characters a kept view's id holds.
pub const ID_MOST: usize = 40;

/// A view, written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Written {
    pub v: u32,
    /// The view's name as the list drew it, its number part of the text;
    /// none for a view that takes its automatic name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// A kept view's id, which two tabs match their views by: letters,
    /// digits, `-`, and `_`, [`ID_MOST`] at most. Never in a link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// When a kept view last changed, in milliseconds since the epoch.
    /// Never in a link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
    /// The tab that made a kept view's last change, by its id: what breaks
    /// a tie between two tabs' changes of one time (`merge`). An id's
    /// characters, as `id`'s. Never in a link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// A kept view's name is the visitor's. Never in a link.
    #[serde(default, skip_serializing_if = "is_false")]
    pub renamed: bool,
    /// A kept view's name is made of the file's values. Never in a link,
    /// whose name is always read as one.
    #[serde(default, skip_serializing_if = "is_false")]
    pub of_values: bool,
    pub source: Source,
    /// The columns the view says something of, in no order, each by its
    /// name: one the file has twice takes its entries in the file's order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<Column>,
    /// The first columns drawn, by name: the shortest run after which the
    /// rest are as the file has them, and never shorter than the pin. None
    /// where nothing moved. **A name can't say which of two columns it
    /// means:** the run's names, the sort's, and a filter's take a name
    /// the file has twice in the file's order, as today's state does.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<String>,
    /// How many of `order`'s columns are pinned; none where the pin is as
    /// the view opened with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<usize>,
    #[serde(default, skip_serializing_if = "Filters::is_empty")]
    pub filters: Filters,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<SortView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<WrittenOf>,
    #[serde(default, skip_serializing_if = "Shade::is_size")]
    pub shade: Shade,
}

fn is_false(on: &bool) -> bool {
    !on
}

fn yes() -> bool {
    true
}

fn is_yes(on: &bool) -> bool {
    *on
}

/// Where the rows came from when the view was written: a hint for the
/// first screen, and how a CSV is read. Never an address, and never used
/// to open, match, or fetch anything.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub kind: SourceKind,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read: Option<Corrections>,
    /// The workbook's sheet the view is of, by the workbook's own name for
    /// it: every view of one names it, and no other file's does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
}

/// What a view says of one column.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<Format>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
}

/// What a view's rows are made of, written: [`Of`] with a pivot's spread
/// its column and its period alone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum WrittenOf {
    Grouping(WrittenGrouping),
    AllRows {
        grouping: WrittenGrouping,
        #[serde(default, skip_serializing_if = "Filters::is_empty")]
        filters: Filters,
    },
}

/// A grouping, written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WrittenGrouping {
    pub keys: Vec<Key>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub summaries: Vec<Summary>,
    #[serde(default, skip_serializing_if = "Filters::is_empty")]
    pub filters: Filters,
    /// Read, when missing, as true: what every build before the field
    /// wrote meant.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub share: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub across: Option<Spread>,
}

/// A pivot's spread, written: no value, and no count.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spread {
    pub column: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period: Option<Period>,
}

impl WrittenGrouping {
    fn of(grouping: &Grouping) -> Self {
        Self {
            keys: grouping.keys.clone(),
            summaries: grouping.summaries.clone(),
            filters: grouping.filters.clone(),
            share: grouping.share,
            across: grouping.across.as_ref().map(|across| Spread {
                column: across.column.clone(),
                period: across.period,
            }),
        }
    }
}

impl Written {
    /// `view` as a link holds it, named `name` (none: its automatic name).
    pub fn linked(view: &Controller, name: Option<&Name>) -> Self {
        Self::of(view, name.map(Name::text))
    }

    /// `view` as it's kept on the device: under `id`, last changed `at`,
    /// with what its name is.
    pub fn kept(view: &Controller, name: &Name, id: &str, at: u64) -> Self {
        Self {
            id: Some(id.to_owned()),
            at: Some(at),
            renamed: name.renamed(),
            of_values: name.of_values(),
            ..Self::of(view, Some(name.text()))
        }
    }

    fn of(view: &Controller, name: Option<String>) -> Self {
        let opened = view.as_opened();
        let file = view.columns();
        // What the view says of each column: a width or a format only
        // where it isn't the one the view opened with. (A column set back
        // to its kind's width where Tycho fitted one can't be said, and
        // no press does that: a missing width is "as it opened".)
        let mut said: Vec<Option<Column>> = file
            .iter()
            .enumerate()
            .map(|(index, info)| {
                let width = view
                    .width(index)
                    .filter(|width| opened.width(index) != Some(*width));
                let format = view
                    .format_of(index)
                    .filter(|format| opened.format_of(index) != Some(*format))
                    .cloned();
                let hidden = view.is_hidden(index);
                (width.is_some() || format.is_some() || hidden).then(|| Column {
                    name: info.name.clone(),
                    width,
                    format,
                    hidden,
                })
            })
            .collect();
        // A name the file has twice gives its entries to its columns in
        // the file's order, so one said of a later column needs an entry,
        // an empty one, for each of that name before it.
        for index in (0..file.len()).rev() {
            if said[index].is_none()
                && (index + 1..file.len())
                    .any(|later| said[later].is_some() && file[later].name == file[index].name)
            {
                said[index] = Some(Column {
                    name: file[index].name.clone(),
                    width: None,
                    format: None,
                    hidden: false,
                });
            }
        }
        let columns = said.into_iter().flatten().collect();
        // The shortest run of the drawn order's first columns after which
        // the rest are as the file has them, and never shorter than the
        // pin, which names what it pins.
        let drawn = view.order();
        let arranged = drawn != opened.order() || view.pinned() != opened.pinned();
        let (order, pinned) = if arranged {
            let mut run = drawn.len();
            while run > 0 && (run == drawn.len() || drawn[run - 1] < drawn[run]) {
                run -= 1;
            }
            let run = run.max(view.pinned()).min(drawn.len());
            (
                drawn[..run]
                    .iter()
                    .map(|&index| file[index].name.clone())
                    .collect(),
                Some(view.pinned()),
            )
        } else {
            (Vec::new(), None)
        };
        let source = view.source();
        Self {
            v: version_of(source.kind),
            name,
            id: None,
            at: None,
            by: None,
            renamed: false,
            of_values: false,
            source: Source {
                kind: source.kind,
                name: source.name.clone(),
                read: source.read.clone(),
                sheet: source.sheet.clone(),
            },
            columns,
            order,
            pinned,
            filters: view.filters().clone(),
            sort: view.sort().map(|(index, direction)| SortView {
                column: file[index].name.clone(),
                direction,
            }),
            of: view.of().map(|of| match of {
                Of::Grouping(grouping) => WrittenOf::Grouping(WrittenGrouping::of(grouping)),
                Of::AllRows { grouping, filters } => WrittenOf::AllRows {
                    grouping: WrittenGrouping::of(grouping),
                    filters: filters.clone(),
                },
            }),
            shade: view.shade(),
        }
    }

    /// The form as text: what a link deflates and a kept entry stores, and
    /// what its size is counted from, in UTF-8 bytes.
    pub fn text(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Whether its text is within a view's cap ([`VIEW_MOST`]): whoever
    /// writes one down (a link, a kept entry) asks first, since the reader
    /// refuses one past it.
    pub fn fits(&self) -> bool {
        self.text().len() <= VIEW_MOST
    }

    /// The view's name, where it has one of its own: a link's read as made
    /// of the file's values, text from outside the plain context leaves
    /// out.
    pub fn name(&self, from: From) -> Option<Name> {
        let text = self.name.as_deref()?;
        match from {
            From::Link => Name::written(text, false, true),
            From::Kept => Name::written(text, self.renamed, self.of_values),
        }
    }
}

/// Where a written view came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum From {
    /// An address: anyone can write one.
    Link,
    /// The device's storage, which an extension, the browser's tools, or
    /// an older build can have written.
    Kept,
}

/// Why a written view wasn't read: nothing of it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unread {
    /// Not a view as any build this old writes one.
    Unreadable(Why),
    /// A later version's.
    Newer,
    /// Past [`VIEW_MOST`].
    TooLarge,
}

/// What made a written view unreadable: for a test and a console, never
/// said to the visitor, who can do nothing with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// Not JSON, not an object, or a field no state has: serde's words.
    Form(String),
    /// No version, or one that isn't a number from 1.
    Version,
    /// A link holding what only a kept view has, or a kept view without
    /// its id or its time.
    Stamp,
    /// A source's name that is empty or holds `/`: no file's name does.
    SourceName,
    /// A workbook's view that names no sheet, or another file's that does.
    Sheet,
    /// A width that isn't a length, or is past the table's widest.
    Width,
    /// A suffix Tycho doesn't write, or decimals past their bound.
    Format,
    /// More pinned than `order` names.
    Pinned,
    /// Corrections naming a column twice, in one list or two, or one the
    /// file's kind doesn't take: a sheet's in a CSV, a CSV's in a sheet.
    Corrections,
    /// How it rides an address: not base64url, not deflate, no version's
    /// letter (`address`).
    Address,
}

/// A link that can't be read.
pub const UNREADABLE: &str = "This link can't be read. It may have been cut short.";
/// A link of a later version.
pub const NEWER: &str = "This link was made by a newer Tycho.";
/// A link whose view is past the cap.
pub const TOO_LARGE: &str = "This link holds more than a view can.";

impl Unread {
    /// What a link's first screen says of it.
    pub fn line(&self) -> &'static str {
        match self {
            Self::Unreadable(_) => UNREADABLE,
            Self::Newer => NEWER,
            Self::TooLarge => TOO_LARGE,
        }
    }
}

/// `text`, a written view from outside, read: its form, its version, its
/// cap, and every bound the types don't hold, with its names cleaned (the
/// hidden characters taken out and each cut, never refused). Nothing of it
/// is checked against a file yet ([`Written::over`]).
pub fn read(text: &str, from: From) -> Result<Written, Unread> {
    if text.len() > VIEW_MOST {
        return Err(Unread::TooLarge);
    }
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|why| Unread::Unreadable(Why::Form(why.to_string())))?;
    read_value(value, from)
}

/// Whether `id` is one a kept view or a tab has: letters, digits, `-`,
/// and `_`, [`ID_MOST`] at most.
pub fn is_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= ID_MOST
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// [`read`], of text already parsed and within the cap: a view inside a
/// kept file's entry (`entry`).
pub(crate) fn read_value(value: serde_json::Value, from: From) -> Result<Written, Unread> {
    let unreadable = |why| Unread::Unreadable(why);
    // The version first, so a later build's new field reads as its
    // version, not as a field no state has.
    let version = value
        .get("v")
        .and_then(serde_json::Value::as_u64)
        .filter(|version| *version >= 1)
        .ok_or_else(|| unreadable(Why::Version))?;
    if version > u64::from(VERSION) {
        return Err(Unread::Newer);
    }
    let mut written: Written =
        serde_json::from_value(value).map_err(|why| unreadable(Why::Form(why.to_string())))?;
    let stamped = written.id.is_some() || written.at.is_some() || written.by.is_some();
    match from {
        From::Link if stamped || written.renamed || written.of_values => {
            return Err(unreadable(Why::Stamp));
        }
        From::Kept => {
            let named =
                written.id.as_deref().is_some_and(is_id) && written.by.as_deref().is_none_or(is_id);
            if !named || written.at.is_none_or(|at| at > AT_MOST) {
                return Err(unreadable(Why::Stamp));
            }
        }
        From::Link => {}
    }
    if written.source.name.contains('/') {
        return Err(unreadable(Why::SourceName));
    }
    // A link's name is drawn before any file is chosen: cleaned and cut.
    // A kept view's is the file's own, which its entry is matched by, so
    // it stays as the device named it and is cleaned where it's drawn.
    let shown = crate::remote::shown_name(&written.source.name);
    if shown.is_empty() {
        return Err(unreadable(Why::SourceName));
    }
    if from == From::Link {
        written.source.name = shown;
    }
    // No build before a kind's first wrote one of it.
    if version < u64::from(version_of(written.source.kind)) {
        return Err(unreadable(Why::Version));
    }
    // A sheet's name is matched with the workbook's, so it stays as it was
    // written, and is cleaned where it's said.
    let workbook = written.source.kind == SourceKind::Xlsx;
    if workbook != written.source.sheet.is_some() || written.source.sheet.as_deref() == Some("") {
        return Err(unreadable(Why::Sheet));
    }
    // A column is corrected one way, once, as a `read` leaves it
    // (`Corrections::found`): what reads the file counts on it.
    if let Some(read) = &written.source.read {
        if !read.fits(workbook) {
            return Err(unreadable(Why::Corrections));
        }
        let names: Vec<&String> = read.columns().collect();
        if (1..names.len()).any(|at| names[..at].contains(&names[at])) {
            return Err(unreadable(Why::Corrections));
        }
    }
    // A name with no letter or digit left is none: the view takes its
    // automatic one.
    written.name = written
        .name
        .as_deref()
        .and_then(|name| Name::written(name, false, false))
        .map(|name| name.text());
    for column in &written.columns {
        if let Some(width) = column.width
            && !(width.is_finite() && width > 0.0 && width <= WIDTH_MOST)
        {
            return Err(unreadable(Why::Width));
        }
        if let Some(format) = &column.format {
            let suffix = format.suffix.as_deref();
            if suffix.is_some_and(|suffix| suffix != SUFFIX)
                || format.decimals.is_some_and(|d| d > DECIMALS_MOST)
            {
                return Err(unreadable(Why::Format));
            }
        }
    }
    if written
        .pinned
        .is_some_and(|pinned| pinned > written.order.len())
    {
        return Err(unreadable(Why::Pinned));
    }
    Ok(written)
}

/// What a view does with a column it needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    Filter,
    Sort,
    Key,
    Spread,
    Summary,
}

impl Use {
    fn words(self) -> &'static str {
        match self {
            Self::Filter => "filters by",
            Self::Sort => "sorts by",
            Self::Key => "groups by",
            Self::Spread => "spreads across",
            Self::Summary => "summarizes",
        }
    }
}

/// Why a written view doesn't open over a file: nothing of it was applied,
/// and the view stays as written for a file it fits.
#[derive(Debug, Clone, PartialEq)]
pub enum Misfit {
    /// The workbook has no such sheet, or none with cells to read: known
    /// before any column is ([`Written::over`] never says it).
    Sheet(String),
    /// Columns the view chooses or orders its rows by that the file
    /// doesn't have: every one, each with the first thing it's needed for.
    Missing(Vec<(String, Use)>),
    /// A column of the grouped table the view's own filter or sort names
    /// that its grouping no longer makes over this file: a summary's or a
    /// key's whose name changed, or a pivot's value that is gone.
    Gone { column: String, by: Use },
    /// A filter its column's type no longer takes.
    Filter { column: String, why: FilterRefused },
    /// A sort by a column whose type has none, a nested one's, and why
    /// (`crate::nested::Shape::no_order`).
    Sort { column: String, why: &'static str },
    /// A column the view names more times than the file has it.
    Repeated(String),
    /// Every column hidden.
    AllHidden,
    /// A grouping the plan would refuse, in its own sentence.
    Group(GroupRefused),
}

/// What follows a misfit's line where the file is a link's: it opened all
/// the same.
pub const OPEN_AS_ALL_ROWS: &str = "It's open as All rows.";

impl fmt::Display for Misfit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sheet(sheet) => write!(
                f,
                "This file doesn't have the sheet {}, or it has no cells.",
                said(sheet)
            ),
            Self::Missing(needed) => match needed.as_slice() {
                [(column, by)] => write!(
                    f,
                    "This file doesn't have the column {}, which the view {}.",
                    said(column),
                    by.words()
                ),
                needed => {
                    let names: Vec<String> =
                        needed.iter().map(|(column, _)| said(column)).collect();
                    write!(
                        f,
                        "This file doesn't have the columns {}, which the view needs.",
                        crate::command::list(names.iter().map(String::as_str), "and")
                    )
                }
            },
            Self::Gone { column, by } => write!(
                f,
                "The view {} {}, a column its grouping doesn't have over this file.",
                by.words(),
                said(column)
            ),
            Self::Filter { column, why } => match why {
                FilterRefused::Op { kind, .. } | FilterRefused::Value { kind, .. } => write!(
                    f,
                    "{} is {} in this file, so the view's filter on it can't apply.",
                    said(column),
                    kind.name()
                ),
                why => write!(
                    f,
                    "The view's filter on {} can't apply to this file: {why}.",
                    said(column)
                ),
            },
            Self::Sort { column, why } => {
                write!(f, "The view sorts by {}, which {why}.", said(column))
            }
            Self::Repeated(column) => write!(
                f,
                "The view names {} more times than this file has it.",
                said(column)
            ),
            Self::AllHidden => f.write_str("The view hides every column of this file."),
            Self::Group(why) => write!(f, "{why}"),
        }
    }
}

/// A written view checked against a file: what it opens as.
#[derive(Debug, Clone, PartialEq)]
pub struct Opening {
    /// What its rows are made of, checked: a pivot's values unread, as a
    /// typed `group … across` leaves them.
    pub of: Option<Of>,
    /// Its table's columns as far as they're known: the file's, or its
    /// grouping's (a pivot's keys and its count).
    pub columns: Vec<ColumnInfo>,
    /// The corrections' columns the file doesn't have, which change
    /// nothing: said once ([`stray_said`]).
    pub stray: Vec<String>,
    settings: Settings,
}

/// What a written view says of its own table, its filters made one.
#[derive(Debug, Clone, PartialEq)]
struct Settings {
    columns: Vec<Column>,
    order: Vec<String>,
    pinned: Option<usize>,
    filters: Vec<Filter>,
    sort: Option<SortView>,
    shade: Shade,
}

impl Settings {
    /// These with each name `columns` lacks changed to its quoted form
    /// where a spread column, from `from` on, has that: a pivot written
    /// before 2026-12-23 names a value with white space at an end without
    /// the quotes its header has now ([`crate::profile::listed`]).
    fn relabeled(&self, columns: &[ColumnInfo], from: usize) -> Self {
        let has = |among: &[ColumnInfo], name: &str| among.iter().any(|info| info.name == name);
        let relabel = |name: &mut String| {
            if has(columns, name) {
                return;
            }
            let quoted = crate::profile::listed(name).into_owned();
            if has(&columns[from..], &quoted) {
                *name = quoted;
            }
        };
        let mut settings = self.clone();
        for column in &mut settings.columns {
            relabel(&mut column.name);
        }
        settings.order.iter_mut().for_each(relabel);
        for filter in &mut settings.filters {
            relabel(&mut filter.column);
        }
        if let Some(sort) = &mut settings.sort {
            relabel(&mut sort.column);
        }
        settings
    }
}

/// `filter` with its values made one against `column`
/// ([`Filter::normalize`], as the plan gives every filter it makes), or
/// why its type doesn't take it.
fn made_one(mut filter: Filter, column: &ColumnInfo) -> Result<Filter, Misfit> {
    let refused = |why| Misfit::Filter {
        column: column.name.clone(),
        why,
    };
    let typed_as = match filter.period {
        Some(period) if !period.takes(column) => {
            return Err(refused(FilterRefused::Period(period.refusal(column))));
        }
        Some(period) => ColumnInfo::new(column.name.clone(), period.result_type()),
        None => column.clone(),
    };
    filter.normalize(&typed_as);
    filter.sql(column).map_err(refused)?;
    Ok(filter)
}

/// `filters`, each made one against its column among `columns`, which
/// hold every one.
fn all_made_one(filters: &Filters, columns: &[ColumnInfo]) -> Result<Filters, Misfit> {
    let mut made = Filters::new();
    for filter in filters {
        if let Some(column) = columns.iter().find(|info| info.name == filter.column) {
            made.push(made_one(filter.clone(), column)?);
        }
    }
    Ok(made)
}

impl Written {
    /// The view over `file`'s columns, or why it doesn't open
    /// (`docs/DECISIONS.md`, "Scope", 2026-12-19, "A kept file is matched
    /// by its name, then checked by its columns…"): every column it
    /// chooses or orders rows by that the file lacks is named before
    /// anything else is checked; then its grouping, as a typed one is
    /// ([`Grouping::asked`]), each filter against its column's type, and
    /// what it says of its own table. A CSV's corrections are read before
    /// this, by whoever opens the file (`source.read`).
    pub fn over(&self, file: &[ColumnInfo]) -> Result<Opening, Misfit> {
        let has = |name: &str| file.iter().any(|info| info.name == name);
        let grouping = self.of.as_ref().map(|of| match of {
            WrittenOf::Grouping(grouping) | WrittenOf::AllRows { grouping, .. } => grouping,
        });
        // A grouped view's own filters and sort name its grouping's
        // columns; every other view's, the file's.
        let grouped = matches!(self.of, Some(WrittenOf::Grouping(_)));
        let mut needed: Vec<(&str, Use)> = Vec::new();
        if !grouped {
            needed.extend(
                self.filters
                    .iter()
                    .map(|f| (f.column.as_str(), Use::Filter)),
            );
            needed.extend(self.sort.iter().map(|s| (s.column.as_str(), Use::Sort)));
        }
        if let Some(grouping) = grouping {
            needed.extend(grouping.keys.iter().map(|k| (k.column.as_str(), Use::Key)));
            needed.extend(
                grouping
                    .across
                    .iter()
                    .map(|a| (a.column.as_str(), Use::Spread)),
            );
            needed.extend(
                grouping
                    .summaries
                    .iter()
                    .filter_map(Summary::column)
                    .map(|column| (column, Use::Summary)),
            );
            needed.extend(
                grouping
                    .filters
                    .iter()
                    .map(|f| (f.column.as_str(), Use::Filter)),
            );
        }
        let mut missing: Vec<(String, Use)> = Vec::new();
        for (column, by) in needed {
            if !has(column) && !missing.iter().any(|(name, _)| name == column) {
                missing.push((column.to_owned(), by));
            }
        }
        if !missing.is_empty() {
            return Err(Misfit::Missing(missing));
        }
        let asked = |grouping: &WrittenGrouping| -> Result<Grouping, Misfit> {
            Grouping::asked(
                Asked {
                    keys: grouping.keys.clone(),
                    summaries: grouping.summaries.clone(),
                    across: grouping.across.as_ref().map(|across| SpreadAsked {
                        column: across.column.clone(),
                        period: across.period,
                        values: None,
                    }),
                    filters: all_made_one(&grouping.filters, file)?,
                    share: grouping.share,
                },
                file,
            )
            .map_err(Misfit::Group)
        };
        let (of, columns) = match &self.of {
            None => (None, file.to_vec()),
            Some(WrittenOf::Grouping(grouping)) => {
                let grouping = asked(grouping)?;
                let columns = grouping.columns(file).map_err(Misfit::Group)?;
                (Some(Of::Grouping(grouping)), columns)
            }
            Some(WrittenOf::AllRows { grouping, filters }) => {
                let grouping = asked(grouping)?;
                if grouping.across.is_some() {
                    return Err(Misfit::Group(GroupRefused::AllRows));
                }
                // Its own filters are the grouped view's it came from,
                // over the grouping's table.
                let table = grouping.columns(file).map_err(Misfit::Group)?;
                if let Some(gone) = filters
                    .iter()
                    .find(|filter| !table.iter().any(|info| info.name == filter.column))
                {
                    return Err(Misfit::Gone {
                        column: gone.column.clone(),
                        by: Use::Filter,
                    });
                }
                let filters = all_made_one(filters, &table)?;
                (Some(Of::AllRows { grouping, filters }), file.to_vec())
            }
        };
        let stray = self
            .source
            .read
            .iter()
            .flat_map(Corrections::columns)
            .filter(|name| !has(name))
            .cloned()
            .collect();
        let opening = Opening {
            of,
            columns,
            stray,
            settings: Settings {
                columns: self.columns.clone(),
                order: self.order.clone(),
                pinned: self.pinned,
                filters: self.filters.drawn().to_vec(),
                sort: self.sort.clone(),
                shade: self.shade,
            },
        };
        // Settled once here, over a view nobody sees, so every refusal
        // comes before anything is built.
        let mut tried = opening.made(SourceView {
            kind: self.source.kind,
            name: self.source.name.clone(),
            rows: 0,
            read: None,
            sheet: self.source.sheet.clone(),
        });
        opening.settle(&mut tried)?;
        Ok(opening)
    }
}

/// What is said once of a link's corrections that name no column of the
/// file; none where each names one.
pub fn stray_said(stray: &[String]) -> Option<String> {
    let names: Vec<String> = stray.iter().map(|name| said(name)).collect();
    match names.as_slice() {
        [] => None,
        [name] => Some(format!(
            "The view reads {name} its own way, and this file has no such column."
        )),
        names => Some(format!(
            "The view reads {} their own way, and this file has no such columns.",
            crate::command::list(names.iter().map(String::as_str), "and")
        )),
    }
}

impl Opening {
    /// Whether it's a pivot, whose spread columns' settings wait for its
    /// values' read.
    pub fn is_pivot(&self) -> bool {
        matches!(&self.of, Some(Of::Grouping(grouping)) if grouping.across.is_some())
    }

    /// The filters and the sort that wait for a pivot's values: those on a
    /// column it doesn't have before they're read. None for any other view.
    pub fn on_values(&self) -> (Filters, Option<SortView>) {
        let waits = |name: &str| !self.columns.iter().any(|info| info.name == name);
        let filters = self.settings.filters.iter();
        let sort = self.settings.sort.as_ref();
        (
            filters.filter(|on| waits(&on.column)).cloned().collect(),
            sort.filter(|by| waits(&by.column)).cloned(),
        )
    }

    /// The view as Tycho opens one made of the same thing, over `source`,
    /// the open file's own: before anything the written view says of it
    /// ([`Opening::settle`]). Whoever opens a pivot fits it to its table
    /// between the two (`Controller::fit_to_table`), so a width the visitor
    /// set stays theirs.
    pub fn made(&self, source: SourceView) -> Controller {
        match &self.of {
            None => Controller::of_file(source, &self.columns),
            Some(of) => Controller::made_of(source, &self.columns, of.clone()),
        }
    }

    /// Gives `view`, made by [`Opening::made`], what the written view says
    /// of its table: its columns' widths, formats, and hidden flags, its
    /// order and its pin, its filters, its sort, and its shade. A column
    /// named only for one of the first is passed over where `view` lacks
    /// it, and so is a format on a column that holds no numbers; a pin is
    /// cut to the columns it names that are there, never moved to another.
    /// A filter or the sort on a column that's gone refuses, `view` left
    /// as it was.
    ///
    /// **Called once, as the view opens.** A pivot's spread columns aren't
    /// read yet then, and what names one waits for
    /// [`Opening::settle_spread`].
    pub fn settle(&self, view: &mut Controller) -> Result<(), Misfit> {
        self.apply(view, None)
    }

    /// A pivot's values are read and `view` has its spread columns
    /// (`Controller::spread`): gives it what the written view says of
    /// those, each matched by its label, and nothing else. A width or a
    /// place on a label that's gone is passed over; a filter or the sort
    /// on one refuses, `view` left as it was. What [`Opening::settle`]
    /// gave the keys and the count, and whatever the visitor changed
    /// since, stays: the written order and pin are given again only where
    /// they name a spread column. Nothing for a view with none.
    pub fn settle_spread(&self, view: &mut Controller) -> Result<(), Misfit> {
        match view.spread_from() {
            Some(from) => self.apply(view, Some(from)),
            None => Ok(()),
        }
    }

    /// [`Opening::settle`] (`spread` none), or [`Opening::settle_spread`]
    /// over the columns from `spread` on.
    fn apply(&self, view: &mut Controller, spread: Option<usize>) -> Result<(), Misfit> {
        let mut settled = view.clone();
        let columns = settled.columns().to_vec();
        let settings = &match settled.spread_from() {
            Some(from) => self.settings.relabeled(&columns, from),
            None => self.settings.clone(),
        };
        // A pivot whose values aren't read has columns still to come.
        let waiting = settled.is_pivot() && settled.spread_from().is_none();
        // Whether this call settles column `at`, and whether `name` was
        // settled as the view opened.
        let mine = |at: usize| spread.is_none_or(|from| at >= from);
        let earlier = |name: &str| {
            spread.is_some_and(|from| columns[..from].iter().any(|info| info.name == name))
        };
        // Each name's columns in the file's order: a name the file has
        // twice gives its entries one each.
        let mut taken = vec![false; columns.len()];
        let take = |name: &str, taken: &mut Vec<bool>| -> Result<Option<usize>, Misfit> {
            let free = (0..columns.len()).find(|&at| !taken[at] && columns[at].name == name);
            match free {
                Some(at) => {
                    taken[at] = true;
                    Ok(Some(at))
                }
                None if columns.iter().any(|info| info.name == name) => {
                    Err(Misfit::Repeated(name.to_owned()))
                }
                None => Ok(None),
            }
        };
        let mut hidden = 0;
        let mut before = Vec::new();
        for column in &settings.columns {
            let Some(at) = take(&column.name, &mut taken)? else {
                continue;
            };
            hidden += usize::from(column.hidden);
            if !mine(at) {
                before.extend(column.hidden.then_some(at));
                continue;
            }
            let numbers = matches!(Kind::of(&columns[at]), Kind::Number);
            let format = column.format.clone().filter(|_| numbers);
            settled.set_column(at, column.width, format, column.hidden);
        }
        if spread.is_none() && !waiting && !columns.is_empty() && hidden == columns.len() {
            return Err(Misfit::AllHidden);
        }
        // A pivot's keys and its count, all written as hidden, opened with
        // the last of them shown, since a table shows one column at least:
        // hidden now, its spread beside it, unless the visitor has shown
        // another meanwhile.
        if let Some((&last, others)) = before.split_last()
            && Some(before.len()) == spread
            && others.iter().all(|&at| settled.is_hidden(at))
        {
            settled.set_column(last, None, None, true);
        }
        if !settings.order.is_empty() || settings.pinned.is_some() {
            let mut placed = vec![false; columns.len()];
            let mut first = Vec::with_capacity(settings.order.len());
            let mut pinned = 0;
            let pin = settings.pinned.unwrap_or(0);
            for (place, name) in settings.order.iter().enumerate() {
                if let Some(at) = take(name, &mut placed)? {
                    first.push(at);
                    pinned += usize::from(place < pin);
                }
            }
            if spread.is_none() || first.iter().any(|&at| mine(at)) {
                settled.set_order(&first, pinned);
            }
        }
        let find = |name: &str| columns.iter().find(|info| info.name == name);
        let gone = |column: &str, by| {
            if self
                .of
                .as_ref()
                .is_some_and(|of| matches!(of, Of::Grouping(_)))
            {
                Misfit::Gone {
                    column: column.to_owned(),
                    by,
                }
            } else {
                Misfit::Missing(vec![(column.to_owned(), by)])
            }
        };
        let mut filters = match spread {
            None => Filters::new(),
            Some(_) => settled.filters().clone(),
        };
        for filter in &settings.filters {
            if earlier(&filter.column) {
                continue;
            }
            match find(&filter.column) {
                Some(column) => {
                    filters.push(made_one(filter.clone(), column)?);
                }
                None if waiting => {}
                None => return Err(gone(&filter.column, Use::Filter)),
            }
        }
        settled.set_filters(filters);
        match &settings.sort {
            None if spread.is_none() => {
                settled.set_sort(None);
            }
            None => {}
            Some(sort) if earlier(&sort.column) => {}
            Some(sort) => match columns.iter().position(|info| info.name == sort.column) {
                Some(at) => {
                    if let Some(why) = settled.no_order(at) {
                        return Err(Misfit::Sort {
                            column: sort.column.clone(),
                            why,
                        });
                    }
                    settled.set_sort(Some((at, sort.direction)));
                }
                None if waiting => {}
                None => return Err(gone(&sort.column, Use::Sort)),
            },
        }
        if spread.is_none() {
            settled.set_shade(settings.shade);
        }
        *view = settled;
        Ok(())
    }
}
