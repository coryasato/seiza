//! The controller and its view state: what the table shows of the open
//! file, as one value every driver produces (the research, "The
//! controller"; `docs/DECISIONS.md`, "Scope", 2026-11-17).
//!
//! [`ViewState`] is the serializable form: the source (its kind, name, and
//! rows; never a URL or the data), the columns in the order drawn, each
//! with its type, its width where it differs from its kind's, its format
//! where it has one, and whether it's hidden, and how many are pinned. A [`Controller`] holds
//! it by the table's column indices, so a move or a name the file repeats
//! stays exact: [`Controller::calls`] compiles it to calls on the table,
//! and [`Controller::take`] takes what the table owns and reports (widths,
//! order, pins, hidden flags) from its events. A state naming a column the file doesn't
//! have is refused whole ([`Controller::new`]), never applied in part
//! (`docs/DECISIONS.md`, "Scope", 2026-11-21, "A link to a view of a
//! dropped file").
//!
//! Two drivers write it: the table's events (a drag, a pin made in the
//! table) and the command bar's actions (`crate::command`), which change
//! the controller first and then give the table its calls
//! ([`TableCalls::arrange`]). `globalThis.__tychoView` publishes it
//! read-only (`docs/DECISIONS.md`, "Scope", 2026-11-23).
//!
//! It also chooses and orders the rows: its filters (`crate::filter`,
//! combined with `AND`) compile to the source's `WHERE`
//! ([`Controller::where_sql`]), and its sort, one column at most, to the
//! table's `set_sort` ([`Controller::sort_keys`]); the workbench gives the
//! table both (`docs/DECISIONS.md`, "Table and paging", 2026-11-26).

use std::fmt;

use gpui_kit::{Context, px};
use seiza_duckdb::sql::ColumnInfo;
use seiza_tall_table::{
    ColumnKind, NumberFormat, Sign, TallTableColumn, TallTableDelegate, TallTableEvent,
    TallTableState,
};
use serde::{Deserialize, Serialize};

use crate::filter::{Direction, Filter, Filters, SortView};
use crate::group::Grouping;

/// A view of a file, as it's written down: what a probe publishes, and what
/// a link or a kept view will hold.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewState {
    pub source: SourceView,
    /// Every column, in the order drawn.
    pub columns: Vec<ColumnView>,
    /// The first `pinned` columns drawn are pinned: the count asked for,
    /// which the table pins fewer of while they'd take more than half its
    /// width.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub pinned: usize,
    /// The rows kept: each filter's, combined with `AND`, in the order
    /// they draw.
    #[serde(default, skip_serializing_if = "Filters::is_empty")]
    pub filters: Filters,
    /// The order the rows are read in; none for the file's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<SortView>,
    /// What the rows are, if not the file's own: a grouping's groups, or
    /// every row of a grouping's groups (`crate::views`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<Of>,
    /// How a pivot's cells are shaded: left out while by size, `"none"`
    /// once switched off. The view's, never its grouping's: it changes no
    /// SQL (`docs/DECISIONS.md`, "Scope", 2026-12-06).
    #[serde(default, skip_serializing_if = "Shade::is_size")]
    pub shade: Shade,
}

/// A pivot's first key's width as its view opens (Pivot 1), in px.
pub const KEY_WIDTH: f32 = 150.0;
/// The same in a table narrower than [`NARROW_TABLE`] (Pivot at a phone):
/// under half the cells' width of a phone 320 px wide, so it stays pinned.
pub const KEY_WIDTH_NARROW: f32 = 124.0;
/// Each of a grouping's text and timestamp keys there where it has two or more: two and
/// the count end inside a phone 390 px wide, the gutter and the scrollbar
/// with them.
const KEYS_WIDTH_NARROW: f32 = 108.0;
/// The page's phone breakpoint (`web/src/frame/log.tsx`, `usePhone`: 40rem),
/// taken of the table's width for a pivot.
pub const NARROW_TABLE: f32 = 640.0;

/// Where a grouped view opens: what [`Controller::fit_to_table`] fits it to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    /// The table's width, in px.
    pub table: f32,
    /// Whether the page is a phone's. Not told by the table's width: beside
    /// the page's two side panels a desktop's table is as narrow.
    pub phone: bool,
}

impl Room {
    /// The window's: the canvas is the table alone, and the page says
    /// whether it's a phone's.
    pub fn of(window: &gpui_kit::Window) -> Self {
        Self {
            table: f32::from(window.viewport_size().width),
            phone: phone(),
        }
    }
}

/// Whether the page is a phone's width, by the query it asks itself
/// (`web/src/frame/core.ts`, `PHONE`). Never off the web.
fn phone() -> bool {
    #[cfg(target_family = "wasm")]
    return web_sys::window()
        .and_then(|window| window.match_media("(width < 40rem)").ok().flatten())
        .is_some_and(|query| query.matches());
    #[cfg(not(target_family = "wasm"))]
    false
}

/// A pivot's count's width as its view opens (Pivot 1), in px.
pub const COUNT_WIDTH: f32 = 104.0;

/// The most characters of a spread column's label its header opens wide
/// enough to show whole, and the width a longer one opens at, in px: the
/// estimate of a label of that many characters.
pub const SPREAD_LABEL_MOST: usize = 20;
pub const SPREAD_WIDTH_MOST: f32 = SPREAD_LABEL_MOST as f32 * NAME_CHAR + SPREAD_HEADER_CHROME;
/// The widest a column is drawn, in px: the table's own bound on a set
/// width (`TallTableColumn::max_width`'s 1200 px, which Tycho never
/// changes), so no width the table reported is past it. A written view's
/// reader refuses one that is (`crate::written`).
pub const WIDTH_MOST: f32 = 1200.0;
/// The most fixed decimals a written view's format may ask for: past a
/// double's 17 significant digits every further place is a zero.
pub const DECIMALS_MOST: u8 = 20;
/// The one suffix Tycho writes after a number (a share's).
pub const SUFFIX: &str = "%";

/// A character of a header's name, in px (the table's own estimate); one
/// of a wide script (CJK, Hangul, full-width forms) counts twice.
const NAME_CHAR: f32 = 7.5;
/// A spread header's padding, type badge, and sort arrow, in px.
const SPREAD_HEADER_CHROME: f32 = 66.0;

/// A spread column's header's estimated width: its label at
/// [`NAME_CHAR`] a character, a wide one twice, and its chrome.
fn spread_header(label: &str) -> f32 {
    let chars: f32 = label
        .chars()
        .map(|c| if is_wide(c) { 2.0 } else { 1.0 })
        .sum();
    (chars * NAME_CHAR + SPREAD_HEADER_CHROME).round()
}

/// A character drawn about twice a Latin one's width: East Asian wide and
/// full-width ranges.
fn is_wide(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x115F
        | 0x2E80..=0x303E
        | 0x3041..=0x33FF
        | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xA000..=0xA4CF
        | 0xAC00..=0xD7A3
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F
        | 0xFF00..=0xFF60
        | 0xFFE0..=0xFFE6
        | 0x20000..=0x3FFFD)
}

/// How a pivot's cells are shaded. A word, so a later setting is one more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shade {
    /// One hue, by each cell's size against the largest.
    #[default]
    Size,
    None,
}

impl Shade {
    pub(crate) fn is_size(&self) -> bool {
        *self == Self::Size
    }
}

impl ViewState {
    /// Whether `other` is written as this is, its filters in the same
    /// order: what a published copy is compared by (`==` alone holds for
    /// the same filters in any order).
    pub fn drawn_alike(&self, other: &Self) -> bool {
        self == other
            && self.filters.drawn_alike(&other.filters)
            && Of::drawn_alike(self.of.as_ref(), other.of.as_ref())
    }
}

/// What a view's rows are made of, beside the file's own: its columns are
/// a grouping's (its keys, `count`, its summaries), or the file's with
/// every row of a grouping's groups kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Of {
    /// A grouping's groups, one row a group.
    Grouping(Grouping),
    /// "Show all rows": every row of the groups `filters` keep of
    /// `grouping`'s table, the filters of the grouped view it came from.
    AllRows {
        grouping: Grouping,
        #[serde(default, skip_serializing_if = "Filters::is_empty")]
        filters: Filters,
    },
}

impl Of {
    /// Whether two views' `of`, equal already, are written alike: the
    /// filters each holds (its grouping's, and "Show all rows"' own) in
    /// the same order. Two groupings made of the same filters added the
    /// other way round are equal and read "from …" in their own order.
    fn drawn_alike(a: Option<&Self>, b: Option<&Self>) -> bool {
        let own = |of: &Self| match of {
            Self::Grouping(_) => None,
            Self::AllRows { filters, .. } => Some(filters.drawn().to_vec()),
        };
        match (a, b) {
            (Some(a), Some(b)) => {
                a.grouping().filters.drawn_alike(&b.grouping().filters) && own(a) == own(b)
            }
            (None, None) => true,
            _ => false,
        }
    }

    /// The grouping it's made of.
    pub fn grouping(&self) -> &Grouping {
        match self {
            Self::Grouping(grouping) | Self::AllRows { grouping, .. } => grouping,
        }
    }
}

/// Where the rows come from: never a URL or the data. A file from a URL is
/// its kind and its name alone, so a view's JSON pasted elsewhere names no
/// host (`docs/DECISIONS.md`, "Scope", 2026-12-10, "Where the rows come
/// from, said").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceView {
    pub kind: SourceKind,
    /// The file's name, as the visitor's device or the sample named it, or
    /// as an address's last segment gives it (`remote::Address::name`).
    pub name: String,
    pub rows: u64,
    /// A CSV's corrections to how it's read, the visitor's alone, never
    /// the sniffer's answer: a state with none, or written before there
    /// were any, reads the file as the sniffer finds it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read: Option<crate::read::Corrections>,
    /// A workbook's sheet, by its own name for it; none for any other file.
    /// Its header's row, where the visitor set it, is in `read`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    /// Tycho's own sample, a Parquet file.
    Sample,
    /// A Parquet file from the visitor's device.
    Parquet,
    /// A CSV file from the visitor's device.
    Csv,
    /// A JSON Lines file from the visitor's device.
    Jsonl,
    /// A sheet of an XLSX file from the visitor's device.
    Xlsx,
    /// A Parquet file on another host, read by range from its address.
    Url,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColumnView {
    pub name: String,
    /// DuckDB's type name (`BIGINT`, `VARCHAR`, `DECIMAL(18,3)`), cut
    /// ([`crate::nested::type_shown`]): written, never read back.
    #[serde(rename = "type")]
    pub data_type: String,
    /// CSS px; none while it's its kind's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    /// How its numbers are written; none for the automatic. A number
    /// column's only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<Format>,
    /// Hidden in the table: it keeps its place, drawn at no width.
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
}

/// A number column's format (the table's `NumberFormat`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Format {
    /// A float's fixed decimals; none for its exact text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decimals: Option<u8>,
    /// A `+` on a positive, as well as a `-` on a negative.
    #[serde(default, skip_serializing_if = "is_false")]
    pub always_sign: bool,
    /// A `,` every three whole digits.
    #[serde(default, skip_serializing_if = "is_false")]
    pub grouping: bool,
    /// Text after the number (`%`), which scales nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suffix: Option<String>,
}

fn is_zero(count: &usize) -> bool {
    *count == 0
}

fn is_false(on: &bool) -> bool {
    !on
}

impl Format {
    fn number_format(&self) -> NumberFormat {
        let mut format = NumberFormat::new()
            .grouping(self.grouping)
            .sign(if self.always_sign {
                Sign::Always
            } else {
                Sign::Negative
            });
        if let Some(decimals) = self.decimals {
            format = format.decimals(decimals);
        }
        if let Some(suffix) = &self.suffix {
            format = format.suffix(suffix.clone());
        }
        format
    }
}

/// How a grouped table's column looks: its format when the view is made
/// (the visitor's to change), and what its cells paint.
#[derive(Debug, Clone, Default, PartialEq)]
struct Look {
    format: Option<Format>,
    /// The count's bars, drawn from the cell's right end.
    bar: bool,
    muted: crate::table::Muted,
    /// A pivot's cell of numbers: filled by its size (`table::Paint`).
    shade: bool,
    /// A period key's column: its dates drawn as their period (`2025`,
    /// `2025 Q1`), the stored value still the period's start.
    date: Option<seiza_tall_table::DateFormat>,
    /// A text key's column: an odd value drawn in quotes
    /// (`table::Paint::listed`).
    listed: bool,
}

/// Whether `column`'s values are listed as text, an odd one in quotes: a
/// nested one's own quotes and brackets tell its values apart.
fn listed(column: &ColumnInfo) -> bool {
    crate::filter::Kind::of(column) == crate::filter::Kind::Text
}

/// The table's form for a key's period: none for a day (a date's own
/// text), a weekday, or an hour (numbers).
fn date_form(period: crate::group::Period) -> Option<seiza_tall_table::DateFormat> {
    use crate::group::Period;
    use seiza_tall_table::DateFormat;

    match period {
        Period::Year => Some(DateFormat::Year),
        Period::Quarter => Some(DateFormat::Quarter),
        Period::Month => Some(DateFormat::Month),
        Period::Week => Some(DateFormat::Week),
        Period::Day | Period::Weekday | Period::Hour => None,
    }
}

impl Look {
    /// `column` with what its cells paint.
    fn paint(&self, mut column: TallTableColumn) -> TallTableColumn {
        use crate::table::Muted;
        use seiza_tall_table::{Bar, Ramp};

        fn tokens(theme: &gpui_kit::component::Theme) -> &'static crate::theme::Tokens {
            crate::theme::tokens(theme.is_dark())
        }
        if self.bar {
            column = column.bar(Bar::new(|theme| tokens(theme).data_bar.into()).zero(1.0));
        }
        if let Some(form) = self.date {
            column = column.date(form);
        }
        // Kept while the shade is switched off: the pages then answer no
        // fill, and the switch gives the table no columns again.
        if self.shade {
            column = column.fill(Ramp::new(&[
                |theme| tokens(theme).shade_low.into(),
                |theme| tokens(theme).shade_high.into(),
            ]));
        }
        // One color: a ramp of two of it, and `text` 0 where it applies.
        match self.muted {
            Muted::Never => column,
            Muted::Always => column.text_ramp(Ramp::new(&[
                |theme| tokens(theme).foreground_muted.into(),
                |theme| tokens(theme).foreground_muted.into(),
            ])),
            Muted::AtZero => column.text_ramp(Ramp::new(&[
                |theme| tokens(theme).foreground_subtle.into(),
                |theme| tokens(theme).foreground_subtle.into(),
            ])),
        }
    }

    /// Grouping 1's and 3's: the count grouped, with its bars; the share
    /// a percent to one place, muted; a number summary's zero muted, a
    /// count or a sum grouped, a mean to one place; a key, or a summary of
    /// times, as its column draws.
    fn of(shown: crate::group::Shown<'_>, info: &ColumnInfo) -> Self {
        use crate::group::{Shown, Summary};
        use crate::table::Muted;

        let grouped = Some(Format {
            grouping: true,
            ..Format::default()
        });
        match shown {
            Shown::Key => Self::default(),
            Shown::Count => Self {
                format: grouped,
                bar: true,
                muted: Muted::Never,
                shade: false,
                ..Self::default()
            },
            Shown::Share => Self {
                format: Some(Format {
                    decimals: Some(1),
                    suffix: Some(SUFFIX.into()),
                    ..Format::default()
                }),
                bar: false,
                muted: Muted::Always,
                shade: false,
                ..Self::default()
            },
            // A pivot's cell draws as its value does.
            Shown::Summary(summary) | Shown::Cell(_, summary) if holds_numbers(info) => Self {
                format: match summary {
                    Summary::Count
                    | Summary::CountOf(_)
                    | Summary::Distinct(_)
                    | Summary::Sum(_) => grouped,
                    Summary::Avg(_) => Some(Format {
                        decimals: Some(1),
                        ..Format::default()
                    }),
                    _ => None,
                },
                bar: false,
                muted: Muted::AtZero,
                // A value that isn't a number is never shaded.
                shade: matches!(shown, Shown::Cell(..)),
                ..Self::default()
            },
            Shown::Summary(_) | Shown::Cell(..) => Self::default(),
        }
    }
}

/// Why a view wasn't applied: nothing of it was.
#[derive(Debug, Clone, PartialEq)]
pub enum Refused {
    /// Columns the view names that the file doesn't have.
    Missing(Vec<String>),
    /// A column the view names more times than the file has it.
    Repeated(String),
    /// More pinned than the file has columns.
    Pinned { pinned: usize, columns: usize },
    /// A width that isn't a positive length.
    Width { column: String },
    /// A format on a column that holds no numbers.
    Format { column: String, data_type: String },
    /// Every column hidden: the table would show none.
    AllHidden,
    /// A filter that can't apply to its column.
    Filter { column: String, why: String },
    /// A sort by a column that has none (`crate::nested::Shape::no_order`).
    Sort { column: String, why: &'static str },
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(names) => {
                let s = if names.len() == 1 { "" } else { "s" };
                write!(
                    f,
                    "the view needs the column{s} {}, which this file doesn't have",
                    names.join(", ")
                )
            }
            Self::Repeated(name) => {
                write!(f, "the view names {name} more times than the file has it")
            }
            Self::Pinned { pinned, columns } => {
                write!(
                    f,
                    "the view pins {pinned} columns, and the file has {columns}"
                )
            }
            Self::Width { column } => write!(f, "the view's width for {column} isn't a length"),
            Self::Format { column, data_type } => write!(
                f,
                "the view formats {column} as a number, and it's a {data_type}"
            ),
            Self::AllHidden => f.write_str("the view hides every column"),
            Self::Filter { column, why } => {
                write!(f, "the view's filter on {column} can't apply: {why}")
            }
            Self::Sort { column, why } => {
                write!(f, "the view sorts by {column}, which {why}")
            }
        }
    }
}

/// The calls that give a table the view: its columns (in the file's order,
/// each with its width, format, icon, and hidden flag), then the order
/// drawn, then the count pinned.
#[derive(Debug, Clone, PartialEq)]
pub struct TableCalls {
    pub columns: Vec<TallTableColumn>,
    /// `order[place]` is the index drawn there.
    pub order: Vec<usize>,
    pub pinned: usize,
    /// By the file's column: the flags `columns` carry, for a table whose
    /// columns aren't set again ([`TableCalls::arrange`]).
    pub hidden: Vec<bool>,
    /// Whether a pivot's cells are shaded: its pages' to answer
    /// (`crate::table::Paged`).
    pub shade: bool,
    /// Its table's SQL names, by the file's column
    /// ([`Controller::sql_columns`]): what a table made from these calls
    /// asks DuckDB for a column by, never a column's label.
    pub sql: Vec<String>,
    /// What its pages read in place of its nested columns: their text
    /// under their SQL names (`crate::nested::replace`), none where no
    /// column is nested.
    pub texts: Option<String>,
    /// What a sort of each of its columns orders by, by index
    /// (`crate::view_rows::ViewRows::set_sorted`).
    pub sorted: Vec<crate::filter::Sorted>,
    /// A grouped view's: the page draws its totals row under the table,
    /// laid out from the table's layout and scroll (its probes on).
    pub totals: bool,
}

impl TableCalls {
    /// Gives `table` the view: its pages' names and texts, then after
    /// `set_columns`, which resets the order and keeps the count as places,
    /// the order and the count again. The columns carry their hidden flags.
    pub fn apply<D: TallTableDelegate + crate::table::Paged>(
        self,
        table: &mut TallTableState<D>,
        cx: &mut Context<TallTableState<D>>,
    ) {
        table.delegate_mut().set_shade(self.shade);
        table.delegate_mut().set_texts(self.texts);
        table.delegate_mut().set_sorted(self.sorted);
        table.delegate_mut().set_names(self.sql);
        table.set_columns(self.columns, cx);
        table.set_order(self.order, cx);
        table.set_pinned(self.pinned, cx);
    }

    /// Gives `table` the view with the least it needs: its columns only
    /// when `columns` says their widths or formats changed
    /// ([`Controller::same_columns`]; `set_columns` resets the order and
    /// the table's other per-column state), then the hidden flags, the
    /// order, and the count. A flag the table has already changes nothing.
    pub fn arrange<D: TallTableDelegate + crate::table::Paged>(
        self,
        columns: bool,
        table: &mut TallTableState<D>,
        cx: &mut Context<TallTableState<D>>,
    ) {
        if table.delegate_mut().set_shade(self.shade) {
            cx.notify();
        }
        table.delegate_mut().set_texts(self.texts);
        table.delegate_mut().set_sorted(self.sorted);
        if columns {
            table.set_columns(self.columns, cx);
        }
        table.set_hidden(self.hidden, cx);
        table.set_order(self.order, cx);
        table.set_pinned(self.pinned, cx);
    }
}

/// Why `pin` or `unpin` left a column where it was: it's on that side of
/// the pinned run already. An answer, not an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinRefused {
    AlreadyPinned,
    NotPinned,
}

/// Why `hide` or `show` left a column as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HideRefused {
    /// Hidden already, or shown already: an answer, not an error.
    AlreadyHidden,
    NotHidden,
    /// It's the last column shown: the table would show none.
    LastShown,
}

/// The view of the open file, held by the table's column indices: the
/// file's columns are the table's, in the same order.
#[derive(Debug, Clone, PartialEq)]
pub struct Controller {
    source: SourceView,
    file: Vec<ColumnInfo>,
    /// `order[place]` is the file's column drawn there.
    order: Vec<usize>,
    /// By the file's column.
    widths: Vec<Option<f32>>,
    formats: Vec<Option<Format>>,
    /// By the file's column.
    hidden: Vec<bool>,
    pinned: usize,
    /// Each names its column; checked against the file's types.
    filters: Filters,
    /// The file's column, and which way.
    sort: Option<(usize, Direction)>,
    /// Why the table may not sort this file, if it may not: no header
    /// draws its arrow. Not the view's: a file's own
    /// (`crate::table::SORT_LIMIT`).
    unsortable: Option<String>,
    /// What its rows are made of, if not the file's own.
    of: Option<Of>,
    /// Its table's SQL names, by the file's column, where they aren't the
    /// names `file` holds: a pivot's spread columns are `c0`, `c1`, … in
    /// SQL and their labels everywhere else ([`Controller::labeled`]).
    sql: Option<Vec<String>>,
    shade: Shade,
    /// Whether [`Controller::fit_to_table`] fitted it, and for a narrow table
    /// (`Some(true)`): what tells the widths and the pin Tycho set as the
    /// view opened from the visitor's ([`Controller::as_opened`]). Never
    /// written down.
    fitted: Option<bool>,
}

impl Controller {
    /// The file's own view: its columns in its order, at their kinds'
    /// widths, the automatic formats, nothing pinned.
    pub fn of_file(source: SourceView, file: &[ColumnInfo]) -> Self {
        Self {
            source,
            file: file.to_vec(),
            order: (0..file.len()).collect(),
            widths: vec![None; file.len()],
            formats: vec![None; file.len()],
            hidden: vec![false; file.len()],
            pinned: 0,
            filters: Filters::new(),
            sort: None,
            unsortable: None,
            of: None,
            sql: None,
            shade: Shade::Size,
            fitted: None,
        }
    }

    /// The view with its columns named `labels`, in their order: what
    /// every reader of a name reads from here on (the header, a typed
    /// line, a chip, the view state), the names it had kept as its
    /// table's SQL names ([`Controller::sql_columns`],
    /// [`Controller::condition`]). A pivot's, whose spread columns are
    /// `c0`, `c1`, … in SQL (`crate::group::Grouping::labels`); nothing
    /// for labels that are the names already, or not one a column.
    pub fn labeled(mut self, labels: Vec<String>) -> Self {
        if labels.len() != self.file.len()
            || self
                .file
                .iter()
                .zip(&labels)
                .all(|(info, label)| info.name == *label)
        {
            return self;
        }
        let mut names = Vec::with_capacity(labels.len());
        for (info, label) in self.file.iter_mut().zip(labels) {
            names.push(std::mem::replace(&mut info.name, label));
        }
        self.sql = Some(names);
        // A pivot whose command carried its values has its spread columns
        // from its open.
        if let Some(first) = self.spread_from() {
            self.fit_labels(first);
        }
        self
    }

    /// Each spread column from `from` on whose cells are counts (a count,
    /// `count(col)`, `distinct`) opens as wide as its label, as Pivot 1
    /// draws them, never under [`COUNT_WIDTH`], which fits any count under
    /// a billion (`docs/DECISIONS.md`, "Scope", 2026-12-07); the table
    /// would open each at its kind's width, 185 px for a `BIGINT`. Any
    /// other value's (a sum, an average) keeps the width the table gives
    /// its type (a `DOUBLE`'s 120 px, a `BIGINT`'s by its digits), since its
    /// cells' text isn't known as the view opens and a narrower column
    /// would cut a number. A label longer than [`SPREAD_LABEL_MOST`]
    /// characters opens [`SPREAD_WIDTH_MOST`] px wide whatever its cells,
    /// its header cut with "…" (2026-12-06, (3)); its whole text is in the
    /// column list and its cells' menu. A width already set is kept.
    fn fit_labels(&mut self, from: usize) {
        use crate::group::{Shown, Summary};

        let Some(Of::Grouping(grouping)) = &self.of else {
            return;
        };
        let shown = grouping.shown();
        for (index, (info, width)) in self
            .file
            .iter()
            .zip(&mut self.widths)
            .enumerate()
            .skip(from)
        {
            if width.is_some() {
                continue;
            }
            let counts = matches!(
                shown.get(index),
                Some(Shown::Cell(
                    _,
                    Summary::Count | Summary::CountOf(_) | Summary::Distinct(_),
                ))
            );
            *width = if info.name.chars().count() > SPREAD_LABEL_MOST {
                Some(SPREAD_WIDTH_MOST)
            } else if counts {
                Some(spread_header(&info.name).clamp(COUNT_WIDTH, SPREAD_WIDTH_MOST))
            } else {
                None
            };
        }
    }

    /// Whether it's a pivot's view, its values read or not.
    pub fn is_pivot(&self) -> bool {
        matches!(&self.of, Some(Of::Grouping(grouping)) if grouping.across.is_some())
    }

    /// How many spread columns a pivot's view has (NULL's and "Other"
    /// among them): none for any other view, or a pivot whose values
    /// aren't read yet.
    pub fn spread_columns(&self) -> Option<usize> {
        self.spread_from().map(|first| self.file.len() - first)
    }

    /// Its table's columns under their SQL names: what DuckDB is asked
    /// for a column by (a sort's copy, find, the profile). The file's own
    /// for every view but a pivot's.
    pub fn sql_columns(&self) -> std::borrow::Cow<'_, [ColumnInfo]> {
        match &self.sql {
            None => std::borrow::Cow::Borrowed(&self.file),
            Some(names) => std::borrow::Cow::Owned(
                self.file
                    .iter()
                    .zip(names)
                    .map(|(info, name)| ColumnInfo::new(name.clone(), info.data_type.clone()))
                    .collect(),
            ),
        }
    }

    /// What a sort of column `index` orders by.
    pub(crate) fn sorted_as(&self, index: usize) -> crate::filter::Sorted {
        use crate::filter::Sorted;
        let column = &self.file[index];
        if crate::filter::floating(column) {
            Sorted::Floats
        } else if column.data_type == "INTERVAL" && matches!(self.of, Some(Of::Grouping(_))) {
            Sorted::Intervals
        } else {
            Sorted::Plain
        }
    }

    /// `filters` as its table's `WHERE` (`crate::filter::where_sql`), each
    /// written over its column's SQL name; or the first that can't apply,
    /// as its column and why.
    pub fn condition(&self, filters: &Filters) -> Result<Option<String>, (String, String)> {
        crate::filter::where_sql_as(filters, &self.file, self.sql.as_deref())
    }

    /// The column named `name`, as a command types it
    /// ([`Controller::typed`]); a name it hasn't, as the grammar quotes
    /// any.
    pub fn typed_named(&self, name: &str) -> String {
        match self.file.iter().position(|info| info.name == name) {
            Some(index) => self.typed(index),
            None => crate::command::quote(name),
        }
    }

    /// The place of a pivot's first spread column, by the file's column:
    /// none for any other view, or a pivot whose values aren't read yet.
    pub fn spread_from(&self) -> Option<usize> {
        let Some(Of::Grouping(grouping)) = &self.of else {
            return None;
        };
        let first = grouping.keys.len() + 1;
        (grouping.across.is_some() && self.file.len() > first).then_some(first)
    }

    /// Column `index`'s name as a command types it: quoted where the
    /// grammar needs it. A pivot's spread column by its label: NULL's the
    /// bare `null`, "Other"'s the bare `other`, and a label drawn in
    /// quotes (a text that reads as one of Tycho's headers, `"null"`
    /// among them) as it's drawn; but one whose text is a key's or the
    /// count's own name, which typed in quotes is that column
    /// (`crate::command::plan::column_of`), with its quotes quoted
    /// (`"""count"""`), so every column types back as itself.
    pub fn typed(&self, index: usize) -> String {
        use crate::group::{Cell, NULL_LABEL, OTHER_LABEL, Shown};

        let name = &self.file[index].name;
        let cell = match (&self.of, self.spread_from()) {
            (Some(Of::Grouping(grouping)), Some(first)) if index >= first => {
                grouping.shown().get(index).copied()
            }
            _ => None,
        };
        match cell {
            Some(Shown::Cell(Cell::Null, _)) => NULL_LABEL.to_lowercase(),
            Some(Shown::Cell(Cell::Other, _)) => OTHER_LABEL.to_lowercase(),
            Some(Shown::Cell(Cell::Value(_), _)) if name.starts_with('"') => {
                let first = self.spread_from().unwrap_or(self.file.len());
                let own = self.file[..first]
                    .iter()
                    .any(|info| crate::command::quoted(&info.name) == *name);
                if own {
                    crate::command::quoted(name)
                } else {
                    name.clone()
                }
            }
            _ => crate::command::quote(name),
        }
    }

    /// Column `index`'s name as the screen draws it: a grouping's summary
    /// with a space (`sum (mass_kg)`, [`crate::group::Summary::drawn`]),
    /// any other as it is. A name made its own by a number keeps it.
    pub fn drawn(&self, index: usize) -> String {
        use crate::group::Shown;

        let name = &self.file[index].name;
        let summary = match &self.of {
            Some(Of::Grouping(grouping)) if grouping.across.is_none() => {
                match grouping.shown().get(index) {
                    Some(Shown::Summary(summary)) => name.strip_prefix(summary.function()),
                    _ => None,
                }
            }
            _ => None,
        };
        match summary {
            Some(rest) if rest.starts_with('(') => {
                format!("{} {rest}", &name[..name.len() - rest.len()])
            }
            _ => name.clone(),
        }
    }

    /// Column `index`'s name in a reply's words (`crate::command::said`):
    /// in double quotes, cut, its hidden characters escaped. A pivot's
    /// spread column by its value, NULL's and "Other"'s bare, as Tycho's
    /// own words.
    pub fn said(&self, index: usize) -> String {
        use crate::filter::Value;
        use crate::group::{Cell, NULL_LABEL, OTHER_LABEL, Shown};

        let cell = match (&self.of, self.spread_from()) {
            (Some(Of::Grouping(grouping)), Some(first)) if index >= first => {
                grouping.shown().get(index).copied()
            }
            _ => None,
        };
        match cell {
            Some(Shown::Cell(Cell::Null, _)) => NULL_LABEL.into(),
            Some(Shown::Cell(Cell::Other, _)) => OTHER_LABEL.into(),
            Some(Shown::Cell(Cell::Value(Value::Text(text)), _)) => crate::command::said(text),
            Some(Shown::Cell(Cell::Value(value), _)) => crate::command::said(&value.to_string()),
            _ => crate::command::said(&self.file[index].name),
        }
    }

    /// A view made of `of` over `columns`: a grouping's, its columns its
    /// table's; every group's rows, the file's.
    pub fn made_of(source: SourceView, columns: &[ColumnInfo], of: Of) -> Self {
        let mut view = Self::of_file(source, columns);
        view.of = Some(of);
        if let Some(looks) = view.looks() {
            view.formats = looks.into_iter().map(|look| look.format).collect();
        }
        // A grouping opens sorted by its count, most first, as its boards
        // draw it (its chip and its arrow): the order it's stored in, so
        // the sort's copy changes no row's place.
        if let Some(Of::Grouping(grouping)) = &view.of
            && grouping.keys.len() < view.file.len()
        {
            view.sort = Some((grouping.keys.len(), Direction::Desc));
            // A pivot's keys are pinned, every one, its columns scrolling
            // past them (Pivot 1); the table pins fewer where they'd take
            // more than half its width.
            if grouping.across.is_some() {
                view.pinned = grouping.keys.len();
            }
        }
        view
    }

    /// A pivot's first key and its count take the widths its boards draw
    /// them at, for a table `room.table` px wide, and the count is
    /// pinned beside the keys where the table is wide
    /// (`docs/DECISIONS.md`, "Scope", 2026-12-07): the key
    /// [`KEY_WIDTH`], or [`KEY_WIDTH_NARROW`] under [`NARROW_TABLE`],
    /// the page's phone breakpoint, and the count [`COUNT_WIDTH`]. The
    /// table pins no column past half its cells' width, and a text key at
    /// its kind's width is wider than half a phone's, so without it the
    /// key scrolls away with the spread columns; at a phone only the keys
    /// are pinned, leaving the cells room. Set as the view opens, never
    /// after: a width or a pin the visitor changes is theirs. A grouping
    /// without a spread is fitted at a phone alone (`room.phone`), however
    /// narrow a desktop's panels leave its table: its text keys and its
    /// count to the same widths, so the count shows, nothing pinned. Nothing
    /// for a view of rows.
    pub fn fit_to_table(&mut self, room: Room) {
        let Some(Of::Grouping(grouping)) = &self.of else {
            return;
        };
        if grouping.across.is_none() {
            // A text key took half a phone's table, and the count beside it,
            // which is the answer, had its number past the edge.
            if room.phone {
                self.fitted = Some(true);
                let keys = grouping.keys.len().min(self.file.len());
                let width = if keys > 1 {
                    KEYS_WIDTH_NARROW
                } else {
                    KEY_WIDTH_NARROW
                };
                for at in 0..keys {
                    // A timestamp's own width is a text's; it gives way only
                    // beside another key.
                    let kind = crate::filter::Kind::of(&self.file[at]);
                    let timed = keys > 1
                        && matches!(
                            self.file[at].tall_table_column().kind(),
                            seiza_tall_table::ColumnKind::Timestamp
                        );
                    if kind.is_text() || timed {
                        self.widths[at] = Some(width);
                    }
                }
                if let Some(count) = self.widths.get_mut(keys) {
                    *count = Some(COUNT_WIDTH);
                }
            }
            return;
        }
        let keys = grouping.keys.len();
        let narrow = room.table < NARROW_TABLE;
        self.fitted = Some(narrow);
        if let Some(width) = self.widths.first_mut() {
            *width = Some(if narrow { KEY_WIDTH_NARROW } else { KEY_WIDTH });
        }
        if let Some(width) = self.widths.get_mut(keys) {
            *width = Some(COUNT_WIDTH);
            self.pinned = if narrow { keys } else { keys + 1 };
        }
    }

    /// A pivot's values are read: the view takes its spread columns after
    /// the keys and the count it opened with, `columns` its table's whole
    /// (`Grouping::columns`), `labels` their headers (`Grouping::labels`),
    /// and `grouping` the pivot with its values chosen. What the visitor
    /// arranged of the keys and the count meanwhile is kept. Nothing for
    /// columns that aren't the view's own and more: whether it took them.
    pub fn spread(
        &mut self,
        columns: &[ColumnInfo],
        labels: Vec<String>,
        grouping: Grouping,
    ) -> bool {
        let had = self.file.len();
        if columns.len() < had || labels.len() != columns.len() {
            return false;
        }
        self.of = Some(Of::Grouping(grouping));
        for (at, info) in columns.iter().enumerate().skip(had) {
            self.file
                .push(ColumnInfo::new(labels[at].clone(), info.data_type.clone()));
            self.order.push(at);
            self.widths.push(None);
            self.formats.push(None);
            self.hidden.push(false);
        }
        let named = self
            .file
            .iter()
            .zip(columns)
            .all(|(shown, info)| shown.name == info.name);
        self.sql = (!named).then(|| columns.iter().map(|info| info.name.clone()).collect());
        self.fit_labels(had);
        if let Some(looks) = self.looks() {
            for (at, look) in looks.into_iter().enumerate().skip(had) {
                self.formats[at] = look.format;
            }
        }
        true
    }

    /// Column `index`'s value `text` as its cells draw it, where that
    /// isn't the text itself: a period key's start date as its period
    /// (`2025-01-01` drawn `2025`), a text key's odd one in quotes
    /// ([`crate::profile::listed`]), a line break in it as the cell's `¶`.
    /// What the row view says beside the exact
    /// value.
    pub fn drawn_as(&self, index: usize, text: &str) -> Option<String> {
        let Some(Of::Grouping(grouping)) = &self.of else {
            return None;
        };
        let Some(period) = grouping.keys.get(index)?.period else {
            return (listed(self.file.get(index)?) && crate::profile::odd(text))
                .then(|| crate::profile::one_line(&crate::profile::listed(text)));
        };
        date_form(period)?;
        Some(period.label(text)).filter(|drawn| drawn != text)
    }

    /// How a pivot's cells are shaded.
    pub fn shade(&self) -> Shade {
        self.shade
    }

    /// Sets it: whether it changed.
    pub fn set_shade(&mut self, shade: Shade) -> bool {
        let changed = shade != self.shade;
        self.shade = shade;
        changed
    }

    /// How each column of a grouped view's table looks (Grouping 1 and
    /// 3), by the file's index; none for a view of rows.
    fn looks(&self) -> Option<Vec<Look>> {
        let Some(Of::Grouping(grouping)) = &self.of else {
            return None;
        };
        let mut looks: Vec<Look> = grouping
            .shown()
            .into_iter()
            .zip(&self.file)
            .map(|(shown, info)| Look::of(shown, info))
            .collect();
        for ((look, key), info) in looks.iter_mut().zip(&grouping.keys).zip(&self.file) {
            look.date = key.period.and_then(date_form);
            look.listed = key.period.is_none() && listed(info);
        }
        // A pivot's count is plain numbers: the shade is its one encoding
        // (Pivot 1; `docs/DECISIONS.md`, "Scope", 2026-12-07).
        if grouping.across.is_some() {
            for look in &mut looks {
                look.bar = false;
            }
        }
        Some(looks)
    }

    /// What a grouped view's pages paint, its largest count `most` and,
    /// a pivot's, its largest cell from zero `cell`: none for a view of
    /// rows.
    pub fn paint(&self, most: u64, cell: f64) -> Option<std::rc::Rc<crate::table::Paint>> {
        let looks = self.looks()?;
        Some(std::rc::Rc::new(crate::table::Paint {
            bar: looks.iter().position(|look| look.bar),
            most,
            muted: looks.iter().map(|look| look.muted).collect(),
            shade: looks.iter().map(|look| look.shade).collect(),
            listed: looks.iter().map(|look| look.listed).collect(),
            cell,
        }))
    }

    /// The view as Tycho opens one made of the same thing over the same
    /// columns, before the visitor arranges anything: the file's own
    /// ([`Controller::of_file`]), or a grouped view's with its formats,
    /// its sort, and a pivot's pin and fitted widths
    /// ([`Controller::made_of`], [`Controller::fit_to_table`] as this one was
    /// fitted, `fit_labels`). What a written view leaves out is what this
    /// has already (`crate::written`; `docs/DECISIONS.md`, "Scope",
    /// 2026-12-19, "A view is written in a short form of its own…").
    pub fn as_opened(&self) -> Self {
        let mut opened = match &self.of {
            None => Self::of_file(self.source.clone(), &self.file),
            Some(of) => Self::made_of(self.source.clone(), &self.file, of.clone()),
        };
        opened.sql.clone_from(&self.sql);
        opened.unsortable.clone_from(&self.unsortable);
        if let Some(narrow) = self.fitted {
            opened.fit_to_table(Room {
                table: if narrow { 0.0 } else { NARROW_TABLE },
                phone: narrow,
            });
        }
        if let Some(first) = opened.spread_from() {
            opened.fit_labels(first);
        }
        opened
    }

    /// A written view's settings for column `index`, each where it holds
    /// one (`crate::written`, whose reader has checked them): a width, a
    /// format, and whether it's hidden. The last column shown stays.
    pub(crate) fn set_column(
        &mut self,
        index: usize,
        width: Option<f32>,
        format: Option<Format>,
        hidden: bool,
    ) {
        if let Some(width) = width {
            self.widths[index] = Some(width);
        }
        if let Some(format) = format {
            self.formats[index] = Some(format);
        }
        if hidden && !self.hidden[index] && self.shown() > 1 {
            self.hidden[index] = true;
        }
    }

    /// The columns `first`, in that order, drawn first, the rest after as
    /// the file has them, and the first `pinned` pinned: a written view's
    /// `order` and its pin (`crate::written`). An index named twice or
    /// past the columns is passed over.
    pub(crate) fn set_order(&mut self, first: &[usize], pinned: usize) {
        let mut order: Vec<usize> = Vec::with_capacity(self.file.len());
        for &index in first {
            if index < self.file.len() && !order.contains(&index) {
                order.push(index);
            }
        }
        let named = order.len();
        order.extend((0..self.file.len()).filter(|index| !first.contains(index)));
        self.order = order;
        self.pinned = pinned.min(named);
    }

    /// What its rows are made of, if not the file's own.
    pub fn of(&self) -> Option<&Of> {
        self.of.as_ref()
    }

    /// `view` over `file`'s columns, or why not. Its columns are found by
    /// name, whatever the file's order; the file's columns it doesn't name
    /// are drawn after them, in the file's order. The file's types are
    /// taken over the view's (a CSV widened since, a file exported again),
    /// and its source is the view's. Every column the file doesn't have is
    /// named before anything else is checked.
    pub fn new(view: &ViewState, file: &[ColumnInfo]) -> Result<Self, Refused> {
        let mut used = vec![false; file.len()];
        let mut order = Vec::with_capacity(file.len());
        let mut missing: Vec<String> = Vec::new();
        let mut repeated = None;
        for column in &view.columns {
            match (0..file.len()).find(|&index| !used[index] && file[index].name == column.name) {
                Some(index) => {
                    used[index] = true;
                    order.push(index);
                }
                None if file.iter().any(|info| info.name == column.name) => {
                    repeated.get_or_insert_with(|| column.name.clone());
                }
                None if !missing.contains(&column.name) => missing.push(column.name.clone()),
                None => {}
            }
        }
        for name in view
            .filters
            .iter()
            .map(|filter| &filter.column)
            .chain(view.sort.as_ref().map(|sort| &sort.column))
        {
            if !file.iter().any(|info| &info.name == name) && !missing.contains(name) {
                missing.push(name.clone());
            }
        }
        if !missing.is_empty() {
            return Err(Refused::Missing(missing));
        }
        if let Some(name) = repeated {
            return Err(Refused::Repeated(name));
        }
        let mut widths = vec![None; file.len()];
        let mut formats = vec![None; file.len()];
        let mut hidden = vec![false; file.len()];
        for (column, &index) in view.columns.iter().zip(&order) {
            hidden[index] = column.hidden;
            if let Some(width) = column.width {
                if !(width.is_finite() && width > 0.0) {
                    return Err(Refused::Width {
                        column: column.name.clone(),
                    });
                }
                widths[index] = Some(width);
            }
            if let Some(format) = &column.format {
                if !holds_numbers(&file[index]) {
                    return Err(Refused::Format {
                        column: column.name.clone(),
                        data_type: crate::nested::type_shown(&file[index].data_type),
                    });
                }
                formats[index] = Some(format.clone());
            }
        }
        if view.pinned > file.len() {
            return Err(Refused::Pinned {
                pinned: view.pinned,
                columns: file.len(),
            });
        }
        // The file's columns the view doesn't name are shown, so only a view
        // naming them all can hide them all.
        if !file.is_empty() && used.iter().all(|used| *used) && hidden.iter().all(|h| *h) {
            return Err(Refused::AllHidden);
        }
        for filter in &view.filters {
            let column = file.iter().find(|info| info.name == filter.column);
            if let Some(Err(why)) = column.map(|column| filter.sql(column)) {
                return Err(Refused::Filter {
                    column: filter.column.clone(),
                    why: why.to_string(),
                });
            }
        }
        let sort = view.sort.as_ref().and_then(|sort| {
            let index = file.iter().position(|info| info.name == sort.column)?;
            Some((index, sort.direction))
        });
        if let Some((index, _)) = sort
            && let Some(why) = no_order(&file[index])
        {
            return Err(Refused::Sort {
                column: file[index].name.clone(),
                why,
            });
        }
        order.extend((0..file.len()).filter(|&index| !used[index]));
        Ok(Self {
            source: view.source.clone(),
            file: file.to_vec(),
            order,
            widths,
            formats,
            hidden,
            pinned: view.pinned,
            filters: view.filters.clone(),
            sort,
            unsortable: None,
            of: view.of.clone(),
            sql: None,
            shade: view.shade,
            fitted: None,
        })
    }

    /// The file's columns, in its own order: the table's indices.
    pub fn columns(&self) -> &[ColumnInfo] {
        &self.file
    }

    /// `order()[place]` is the file's column drawn there.
    pub fn order(&self) -> &[usize] {
        &self.order
    }

    /// The count of leading columns pinned, as asked for.
    pub fn pinned(&self) -> usize {
        self.pinned
    }

    /// Column `index`'s set width, none while it's its kind's.
    pub fn width(&self, index: usize) -> Option<f32> {
        self.widths.get(index).copied().flatten()
    }

    /// Whether column `index` is hidden.
    pub fn is_hidden(&self, index: usize) -> bool {
        self.hidden.get(index).copied().unwrap_or(false)
    }

    /// How many columns are shown.
    pub fn shown(&self) -> usize {
        self.hidden.iter().filter(|hidden| !**hidden).count()
    }

    /// Whether `other` gives the table the same columns: the file's, at the
    /// same widths and formats (the order, the pins, and the hidden flags
    /// aside: the table takes those without `set_columns`).
    pub fn same_columns(&self, other: &Self) -> bool {
        self.file == other.file && self.widths == other.widths && self.formats == other.formats
    }

    /// Where column `index` is drawn.
    pub fn place(&self, index: usize) -> usize {
        self.order
            .iter()
            .position(|&drawn| drawn == index)
            .unwrap_or(index)
    }

    /// Whether column `index` is in the pinned run.
    pub fn is_pinned(&self, index: usize) -> bool {
        self.place(index) < self.pinned
    }

    /// Pins column `index`: moves it to the end of the pinned run and pins
    /// one more (`docs/DECISIONS.md`, "Scope", 2026-11-24).
    pub fn pin(&mut self, index: usize) -> Result<(), PinRefused> {
        let place = self.place(index);
        if place < self.pinned {
            return Err(PinRefused::AlreadyPinned);
        }
        self.order.remove(place);
        self.order.insert(self.pinned, index);
        self.pinned += 1;
        Ok(())
    }

    /// Unpins column `index`: moves it to just past the pinned run and pins
    /// one fewer.
    pub fn unpin(&mut self, index: usize) -> Result<(), PinRefused> {
        let place = self.place(index);
        if place >= self.pinned {
            return Err(PinRefused::NotPinned);
        }
        self.order.remove(place);
        self.order.insert(self.pinned - 1, index);
        self.pinned -= 1;
        Ok(())
    }

    /// Hides column `index`. The last column shown stays.
    pub fn hide(&mut self, index: usize) -> Result<(), HideRefused> {
        if self.hidden[index] {
            return Err(HideRefused::AlreadyHidden);
        }
        if self.shown() == 1 {
            return Err(HideRefused::LastShown);
        }
        self.hidden[index] = true;
        Ok(())
    }

    /// Shows column `index` where it was.
    pub fn show(&mut self, index: usize) -> Result<(), HideRefused> {
        if !self.hidden[index] {
            return Err(HideRefused::NotHidden);
        }
        self.hidden[index] = false;
        Ok(())
    }

    /// Takes `view` (a log entry's) over this file, keeping the rows there
    /// are now: a CSV still loading has more than when it was written. The
    /// controller is left as it was if the view is refused.
    pub fn restore(&mut self, view: &ViewState) -> Result<(), Refused> {
        let mut restored = Self::new(view, &self.file)?;
        restored.source.rows = self.source.rows;
        // How the file is read is the file's, as its rows are: never
        // taken from a state, so a way back reads nothing.
        restored.source.read.clone_from(&self.source.read);
        restored.source.sheet.clone_from(&self.source.sheet);
        restored.unsortable.clone_from(&self.unsortable);
        // What a view is made of is its own: a state of it is the same.
        restored.of.clone_from(&self.of);
        restored.sql.clone_from(&self.sql);
        restored.fitted = self.fitted;
        *self = restored;
        Ok(())
    }

    /// The view as it's written down.
    pub fn view(&self) -> ViewState {
        ViewState {
            source: self.source.clone(),
            columns: self
                .order
                .iter()
                .map(|&index| ColumnView {
                    name: self.file[index].name.clone(),
                    data_type: crate::nested::type_shown(&self.file[index].data_type),
                    width: self.widths[index],
                    format: self.formats[index].clone(),
                    hidden: self.hidden[index],
                })
                .collect(),
            pinned: self.pinned,
            filters: self.filters.clone(),
            sort: self.sort.map(|(index, direction)| SortView {
                column: self.file[index].name.clone(),
                direction,
            }),
            of: self.of.clone(),
            shade: self.shade,
        }
    }

    /// The calls that give a table the view.
    pub fn calls(&self) -> TableCalls {
        let looks = self.looks();
        TableCalls {
            columns: self
                .file
                .iter()
                .enumerate()
                .map(|(index, info)| {
                    let mut column = info.tall_table_column();
                    if let Some(width) = self.widths[index] {
                        column = column.width(px(width));
                    }
                    if let Some(format) = &self.formats[index] {
                        column = column.format(format.number_format());
                    }
                    if let Some(look) = looks.as_ref().and_then(|looks| looks.get(index)) {
                        column = look.paint(column);
                    }
                    let drawn = self.drawn(index);
                    if drawn != info.name {
                        column = column.header_text(drawn);
                    }
                    column
                        .icon(crate::table::type_icon(info))
                        .hidden(self.hidden[index])
                        .sortable(self.sorts_by(index))
                })
                .collect(),
            order: self.order.clone(),
            pinned: self.pinned,
            hidden: self.hidden.clone(),
            shade: self.shade == Shade::Size,
            sql: self
                .sql_columns()
                .iter()
                .map(|info| info.name.clone())
                .collect(),
            texts: crate::nested::replace(&self.sql_columns()),
            sorted: (0..self.columns().len())
                .map(|index| self.sorted_as(index))
                .collect(),
            totals: matches!(self.of, Some(Of::Grouping(_))),
        }
    }

    /// Column `index`'s format, none for the automatic.
    pub fn format_of(&self, index: usize) -> Option<&Format> {
        self.formats.get(index)?.as_ref()
    }

    /// What the table reported, taken into the view: a width (`resize`),
    /// the order and the count after a move (`reorder`), the count after a
    /// pin (`pin`), or the hidden flags (`hide`). The order and the count are the table's as it is
    /// when the event is heard (`order`, `pinned`), not the event's: events
    /// are heard after the update that sent them, so a command's
    /// `set_order` then `set_pinned` would report a count already stale,
    /// and `Pinned` carries the run in effect, not the count. A command
    /// changes the controller before the table, so what it sends the table
    /// comes back as no change, and only the table's own changes (a drag)
    /// do. Whether the view changed.
    pub fn take(&mut self, event: &TallTableEvent, order: &[usize], pinned: usize) -> bool {
        match event {
            TallTableEvent::ColumnWidthsChanged(widths) if widths.len() == self.file.len() => {
                let widths: Vec<_> = widths.iter().map(|width| width.map(f32::from)).collect();
                let changed = widths != self.widths;
                self.widths = widths;
                changed
            }
            TallTableEvent::ColumnsMoved { .. } if order.len() == self.file.len() => {
                let changed = order != self.order || pinned != self.pinned;
                self.order = order.to_vec();
                self.pinned = pinned;
                changed
            }
            TallTableEvent::Pinned(_) => self.set_pinned(pinned),
            // The table's sort: an arrow's click, or a sort the source
            // refused cleared.
            TallTableEvent::Sorted(keys) => self.set_sort(
                keys.first()
                    .filter(|key| key.column < self.file.len())
                    .map(|key| (key.column, Direction::of(key.direction))),
            ),
            // Never every column: the controller keeps one shown, and the
            // next arrange gives the table its flags back.
            TallTableEvent::ColumnsHidden(hidden)
                if hidden.len() == self.file.len() && hidden.iter().any(|hidden| !hidden) =>
            {
                let changed = *hidden != self.hidden;
                self.hidden.clone_from(hidden);
                changed
            }
            _ => false,
        }
    }

    /// The table's pinned count is `pinned`: read from the table after
    /// anything sets it, since its `Pinned` event comes only when the run
    /// in effect changes, and a count too wide to pin changes none. Whether
    /// the view changed.
    pub fn set_pinned(&mut self, pinned: usize) -> bool {
        let changed = pinned != self.pinned;
        self.pinned = pinned;
        changed
    }

    /// The filters, in the order they were added.
    pub fn filters(&self) -> &Filters {
        &self.filters
    }

    /// Adds `filter`, or says why it can't apply to its column. The same
    /// filter again is an answer, not an error (`Ok(false)`).
    pub fn add_filter(&mut self, filter: Filter) -> Result<bool, Refused> {
        let Some(column) = self.file.iter().find(|info| info.name == filter.column) else {
            return Err(Refused::Missing(vec![filter.column]));
        };
        filter.sql(column).map_err(|why| Refused::Filter {
            column: filter.column.clone(),
            why: why.to_string(),
        })?;
        Ok(self.filters.push(filter))
    }

    /// Removes the filters `keep` says no to: how many went.
    pub fn remove_filters(&mut self, keep: impl FnMut(&Filter) -> bool) -> usize {
        let before = self.filters.len();
        self.filters.retain(keep);
        before - self.filters.len()
    }

    /// The source's `WHERE`: every filter, combined with `AND`; none with
    /// no filter. Every filter was checked against its column when it came
    /// in, so this fails only on a filter a change of type left behind:
    /// it's said, never built over every row.
    pub fn where_sql(&self) -> Result<Option<String>, Refused> {
        self.condition(&self.filters)
            .map_err(|(column, why)| Refused::Filter { column, why })
    }

    /// The sort: the file's column and which way.
    pub fn sort(&self) -> Option<(usize, Direction)> {
        self.sort
    }

    /// Sorts by column `index` (none: the file's order). Whether it
    /// changed.
    pub fn set_sort(&mut self, sort: Option<(usize, Direction)>) -> bool {
        let changed = sort != self.sort;
        self.sort = sort;
        changed
    }

    /// Whether the view may sort by column `index`: the file may be sorted,
    /// and the column's values have an order.
    pub fn sorts_by(&self, index: usize) -> bool {
        self.unsortable.is_none() && self.no_order(index).is_none()
    }

    /// Why column `index` has no sort, after its name, whatever the file's
    /// own refusal says: a nested one, a grouping's nested key among them.
    pub fn no_order(&self, index: usize) -> Option<&'static str> {
        self.file.get(index).and_then(no_order)
    }

    /// Why column `index` has no sort, its name first: "tags holds lists:
    /// there's no order to sort them by". What the bar, the page's menus and
    /// editors, and a change of the rows refuse it with.
    pub fn no_order_said(&self, index: usize) -> Option<String> {
        let why = self.no_order(index)?;
        Some(format!("{} {why}", self.said(index)))
    }

    /// Why the table may not sort this file, if it may not: the whole
    /// view's refusal, a column's own [`Controller::no_order`].
    pub fn sort_refusal(&self) -> Option<&str> {
        self.unsortable.as_deref()
    }

    /// The file can't be sorted, and `why`: no header draws an arrow.
    pub fn unsortable(mut self, why: String) -> Self {
        self.set_unsortable(why);
        self
    }

    /// The same, of a view already made (one whose rows couldn't be made):
    /// its table takes it once its columns are given again.
    pub fn set_unsortable(&mut self, why: String) {
        self.unsortable = Some(why);
    }

    /// Its rows are made again (a CSV read again, over a view whose rows
    /// couldn't be made): its headers draw their arrows once its columns
    /// are given again.
    pub fn set_sortable(&mut self) {
        self.unsortable = None;
    }

    /// The sort as the table's keys.
    pub fn sort_keys(&self) -> Vec<seiza_tall_table::Sort> {
        self.sort
            .map(|(index, direction)| seiza_tall_table::Sort::new(index, direction.table()))
            .into_iter()
            .collect()
    }

    /// The filters, as they were before a filter that couldn't be built:
    /// each was checked when it came in.
    pub fn set_filters(&mut self, filters: impl Into<Filters>) {
        self.filters = filters.into();
    }

    /// Whether `other` draws as this does, its filters in the same order:
    /// what a copy kept to compare is compared by (`==` alone holds for
    /// the same filters in any order).
    pub fn drawn_alike(&self, other: &Self) -> bool {
        self == other
            && self.filters.drawn_alike(&other.filters)
            && Of::drawn_alike(self.of.as_ref(), other.of.as_ref())
    }

    /// Whether `other` keeps the same rows: the same filters, in any
    /// order.
    pub fn same_rows(&self, other: &Self) -> bool {
        self.filters == other.filters
    }

    /// The rows its source holds: a file's, or a grouping's groups.
    pub fn rows(&self) -> u64 {
        self.source.rows
    }

    /// What the rows come from.
    pub fn source(&self) -> &SourceView {
        &self.source
    }

    /// The corrections its file is read with, as a `read` step leaves
    /// them: none stored where there are none.
    pub fn set_read(&mut self, corrections: crate::read::Corrections) {
        self.source.read = corrections.stored();
    }

    /// The source holds `rows` rows now (a CSV loading).
    pub fn set_rows(&mut self, rows: u64) {
        self.source.rows = rows;
    }

    /// The file's columns' types changed (a CSV's columns widened to text):
    /// a format a column can no longer hold is dropped. Its calls then give
    /// the table the new types with the rest of the view kept.
    /// Columns added or gone aren't a retype: the view starts again from
    /// the file's own. What it dropped, for whoever says it (a CSV read
    /// again; a load's widened column drops nothing a visitor set).
    pub fn retype(&mut self, file: &[ColumnInfo]) -> Retyped {
        let mut dropped = Retyped::default();
        if file.len() != self.file.len() {
            *self = Self::of_file(self.source.clone(), file);
            return dropped;
        }
        for (index, info) in file.iter().enumerate() {
            if !holds_numbers(info) && self.formats[index].take().is_some() {
                dropped.formats.push(info.name.clone());
            }
        }
        self.filters.retain(|filter| {
            let kept = file
                .iter()
                .find(|info| info.name == filter.column)
                .is_some_and(|info| filter.sql(info).is_ok());
            if !kept {
                dropped.filters.push(filter.clone());
            }
            kept
        });
        self.file = file.to_vec();
        dropped
    }
}

impl Controller {
    /// Columns found after the file's own, at its load's end (a JSON Lines
    /// file's late keys): `file` is the file's columns with them last. Each
    /// is drawn last, shown, at its kind's width, and the rest of the view
    /// kept, its types as [`Controller::retype`] reads them. Anything but
    /// columns added after the file's own, or a view whose table names its
    /// columns otherwise (a pivot's), is a retype.
    pub fn append(&mut self, file: &[ColumnInfo]) -> Retyped {
        let appended = file.len() > self.file.len()
            && self.sql.is_none()
            && self
                .file
                .iter()
                .zip(file)
                .all(|(was, now)| was.name == now.name);
        if appended {
            let added = self.file.len()..file.len();
            self.order.extend(added.clone());
            self.widths.extend(added.clone().map(|_| None));
            self.formats.extend(added.clone().map(|_| None));
            self.hidden.extend(added.map(|_| false));
            self.file.extend_from_slice(&file[self.file.len()..]);
        }
        self.retype(file)
    }
}

/// What a view dropped as its file's columns changed type
/// ([`Controller::retype`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Retyped {
    /// Filters that no longer write as SQL over their column.
    pub filters: Vec<Filter>,
    /// Columns whose number format their type can't hold, by name.
    pub formats: Vec<String>,
}

impl Retyped {
    pub fn is_empty(&self) -> bool {
        self.filters.is_empty() && self.formats.is_empty()
    }
}

/// Why `column` has no sort, after its name: a nested one's.
pub(crate) fn no_order(column: &ColumnInfo) -> Option<&'static str> {
    crate::nested::Shape::of(&column.data_type).map(crate::nested::Shape::no_order)
}

/// Whether `column`'s values are numbers a format writes.
fn holds_numbers(column: &ColumnInfo) -> bool {
    matches!(
        column.tall_table_column().kind(),
        ColumnKind::Integer { .. } | ColumnKind::Float | ColumnKind::Decimal
    )
}

/// Publishes `view` to `globalThis.__tychoView`, read-only, for the checks;
/// null with no file open. The caller checks `crate::targets::measuring`.
#[cfg(target_family = "wasm")]
pub fn publish(view: Option<&ViewState>) {
    use wasm_bindgen::JsValue;

    let value = view
        .and_then(|view| serde_json::to_string(view).ok())
        .and_then(|json| js_sys::JSON::parse(&json).ok())
        .map_or(JsValue::NULL, |value| {
            freeze(&value);
            value
        });
    let _ = js_sys::Reflect::set(&js_sys::global(), &JsValue::from_str("__tychoView"), &value);
}

/// Freezes `value` and every object and array in it: the probe is
/// read-only all the way down.
#[cfg(target_family = "wasm")]
pub(crate) fn freeze(value: &wasm_bindgen::JsValue) {
    use wasm_bindgen::JsCast as _;

    let Some(object) = value.dyn_ref::<js_sys::Object>() else {
        return;
    };
    for entry in js_sys::Object::values(object).iter() {
        freeze(&entry);
    }
    js_sys::Object::freeze(object);
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::ops::Range;
    use std::rc::Rc;

    use gpui_kit::{App, AppContext as _, Entity, TestAppContext, VisualTestContext, px, size};
    use seiza_duckdb::sql::ColumnInfo;
    use seiza_tall_table::{
        CellValue, PageLoad, Paging, TallTableDelegate, TallTableEvent, TallTablePage,
        TallTableState,
    };

    use super::{
        ColumnView, Controller, Format, Of, Refused, Room, SourceKind, SourceView, ViewState,
    };
    use crate::filter::{Filter, Filters};

    /// A phone's page, the table all of it.
    const PHONE: Room = Room {
        table: 390.0,
        phone: true,
    };
    /// A desktop's, its table over the breakpoint.
    const WIDE: Room = Room {
        table: 832.0,
        phone: false,
    };

    fn file() -> Vec<ColumnInfo> {
        vec![
            ColumnInfo::new("id", "BIGINT"),
            ColumnInfo::new("name", "VARCHAR"),
            ColumnInfo::new("mass", "DOUBLE"),
            ColumnInfo::new("launched", "DATE"),
        ]
    }

    fn source() -> SourceView {
        SourceView {
            kind: SourceKind::Csv,
            name: "launches.csv".into(),
            rows: 71_413,
            read: None,
            sheet: None,
        }
    }

    fn column(name: &str, data_type: &str) -> ColumnView {
        ColumnView {
            name: name.into(),
            data_type: data_type.into(),
            width: None,
            format: None,
            hidden: false,
        }
    }

    /// `mass` moved first and pinned, `name` widened, `id` grouped.
    fn arranged() -> ViewState {
        ViewState {
            source: source(),
            columns: vec![
                ColumnView {
                    format: Some(Format {
                        decimals: Some(2),
                        suffix: Some(" t".into()),
                        ..Format::default()
                    }),
                    ..column("mass", "DOUBLE")
                },
                ColumnView {
                    format: Some(Format {
                        grouping: true,
                        ..Format::default()
                    }),
                    ..column("id", "BIGINT")
                },
                ColumnView {
                    width: Some(240.0),
                    ..column("name", "VARCHAR")
                },
                column("launched", "DATE"),
            ],
            pinned: 1,
            filters: Filters::new(),
            sort: None,
            of: None,
            shade: super::Shade::Size,
        }
    }

    #[test]
    fn a_grouped_view_says_what_its_made_of() {
        use crate::group::{Grouping, Key, Summary};

        let grouping = Grouping::new(
            vec![Key::by("launched", crate::group::Period::Year)],
            vec![Summary::Sum("mass".into())],
            Vec::new(),
        );
        let columns = grouping.columns(&file()).unwrap();
        let mut view = Controller::made_of(source(), &columns, Of::Grouping(grouping.clone()));
        // Sorted by its count, most first; the count grouped, its share a
        // percent to one place.
        assert_eq!(view.sort(), Some((1, crate::filter::Direction::Desc)));
        let calls = view.calls();
        assert_eq!(
            calls.columns[1].number_format(),
            Some(&seiza_tall_table::NumberFormat::new().grouping(true))
        );
        let state = view.view();
        let json = serde_json::to_value(&state).unwrap();
        assert_eq!(json["of"]["grouping"]["keys"][0]["period"], "year");
        assert_eq!(json["columns"][0]["name"], "launched (year)");
        assert_eq!(serde_json::from_value::<ViewState>(json).unwrap(), state);
        // A state given back keeps what the view is made of.
        let mut sorted = state.clone();
        sorted.of = None;
        sorted.pinned = 1;
        view.restore(&sorted).unwrap();
        assert_eq!(view.of().map(Of::grouping), Some(&grouping));
        assert_eq!(view.pinned(), 1);
        let all = Of::AllRows {
            grouping: grouping.clone(),
            filters: Filters::new(),
        };
        assert_eq!(
            serde_json::to_value(&all).unwrap(),
            serde_json::json!({ "allRows": { "grouping": { "keys": [{ "column": "launched", "period": "year" }], "summaries": ["sum(mass)"] } } })
        );
        // Two groupings made of the same filters added the other way
        // round: equal views, each written (and published) its own way.
        use crate::filter::Op;
        let heavy = filter("mass", Op::Ge, serde_json::json!(90));
        let named = filter("name", Op::Contains, serde_json::json!("x"));
        let made = |filters: Vec<Filter>| {
            let grouping = Grouping::new(grouping.keys.clone(), Vec::new(), filters);
            let columns = grouping.columns(&file()).unwrap();
            Controller::made_of(source(), &columns, Of::Grouping(grouping))
        };
        let one_way = made(vec![heavy.clone(), named.clone()]);
        let another = made(vec![named.clone(), heavy.clone()]);
        assert!(one_way == another && one_way.view() == another.view());
        assert!(!one_way.drawn_alike(&another));
        assert!(!one_way.view().drawn_alike(&another.view()));
        assert!(one_way.drawn_alike(&one_way.clone()));
        // "Show all rows"' own filters too.
        let all = |filters: Vec<Filter>| {
            let of = Of::AllRows {
                grouping: grouping.clone(),
                filters: filters.into(),
            };
            Controller::made_of(source(), &file(), of)
        };
        let (one_way, another) = (
            all(vec![heavy.clone(), named.clone()]),
            all(vec![named, heavy]),
        );
        assert!(one_way == another && !one_way.drawn_alike(&another));
    }

    #[test]
    fn a_files_own_view_is_its_columns_in_order() {
        let view = Controller::of_file(source(), &file()).view();
        assert_eq!(
            serde_json::to_string(&view).unwrap(),
            r#"{"source":{"kind":"csv","name":"launches.csv","rows":71413},"columns":[{"name":"id","type":"BIGINT"},{"name":"name","type":"VARCHAR"},{"name":"mass","type":"DOUBLE"},{"name":"launched","type":"DATE"}]}"#
        );
    }

    #[test]
    fn a_view_round_trips() {
        let view = arranged();
        let json = serde_json::to_string(&view).unwrap();
        assert_eq!(serde_json::from_str::<ViewState>(&json).unwrap(), view);
        let controller = Controller::new(&view, &file()).unwrap();
        assert_eq!(controller.view(), view);
        assert_eq!(
            Controller::new(&controller.view(), &file()).unwrap(),
            controller
        );
        // Defaults are left out, and read back.
        assert!(!json.contains("alwaysSign") && !json.contains("always_sign"));
        assert!(
            serde_json::from_str::<ViewState>(
                r#"{"source":{"kind":"sample","name":"gcat.parquet","rows":1},"columns":[]}"#
            )
            .is_ok()
        );
        // A file from a URL is its kind and its name, and writes no more.
        let remote: ViewState = serde_json::from_str(
            r#"{"source":{"kind":"url","name":"support-replies.parquet","rows":1},"columns":[]}"#,
        )
        .unwrap();
        assert_eq!(remote.source.kind, SourceKind::Url);
        let written = serde_json::to_string(&remote).unwrap();
        assert!(written.contains(r#""kind":"url""#) && !written.contains("http"));
        // The address itself is refused there, as any field nothing reads.
        assert!(
            serde_json::from_str::<ViewState>(
                r#"{"source":{"kind":"url","name":"a","rows":1,"url":"https://x"},"columns":[]}"#
            )
            .is_err()
        );
        // A field nothing reads is refused, not dropped.
        assert!(
            serde_json::from_str::<ViewState>(
                r#"{"source":{"kind":"csv","name":"a","rows":1},"columns":[],"url":"https://x"}"#
            )
            .is_err()
        );
    }

    #[test]
    fn a_nested_columns_pages_read_its_text_under_its_sql_name() {
        let mut nested = file();
        nested.push(ColumnInfo::new("tags", "VARCHAR[]"));
        let calls = Controller::of_file(source(), &nested).calls();
        assert_eq!(
            calls.texts.as_deref(),
            Some("REPLACE (left(CAST(\"tags\" AS VARCHAR), 10001) AS \"tags\")")
        );
        // Text to the table, whatever its items' type.
        assert_eq!(calls.columns[4].kind(), seiza_tall_table::ColumnKind::Text);
        // A file with none reads its pages as they are.
        assert_eq!(Controller::of_file(source(), &file()).calls().texts, None);
    }

    #[test]
    fn a_nested_column_has_no_arrow_and_no_state_sorts_by_one() {
        for data_type in crate::nested::TYPES {
            let mut nested = file();
            nested.push(ColumnInfo::new("tags", *data_type));
            let view = Controller::of_file(source(), &nested);
            // Its own column alone: the others keep their arrows.
            let arrows: Vec<bool> = (0..5).map(|index| view.sorts_by(index)).collect();
            assert_eq!(arrows, [true, true, true, true, false], "{data_type}");
            let expected = |index: usize, on: bool| {
                nested[index]
                    .tall_table_column()
                    .icon(crate::table::type_icon(&nested[index]))
                    .sortable(on)
            };
            let calls = view.calls();
            assert_eq!(calls.columns[1], expected(1, true));
            assert_eq!(calls.columns[4], expected(4, false));
            // A state that sorts by one is refused, the view left as it was.
            let mut state = view.view();
            state.sort = Some(super::SortView {
                column: "tags".into(),
                direction: crate::filter::Direction::Asc,
            });
            let mut kept = view.clone();
            let why = kept.restore(&state).unwrap_err();
            assert!(
                why.to_string()
                    .starts_with("the view sorts by tags, which "),
                "{why}"
            );
            assert_eq!(kept, view);
        }
    }

    #[test]
    fn a_groupings_nested_key_has_no_sort_and_is_read_as_nested() {
        use crate::group::{Across, Grouping, Key};

        let mut nested = file();
        nested.push(ColumnInfo::new("tags", "VARCHAR[]"));
        let mut grouping = Grouping::new(vec![Key::column("tags")], Vec::new(), Vec::new());
        for across in [None, Some(Across::new("name", None))] {
            grouping.across = across;
            let columns = grouping.columns(&nested).unwrap();
            assert_eq!(columns[0].data_type, "VARCHAR[]");
            let view = Controller::made_of(source(), &columns, Of::Grouping(grouping.clone()));
            assert!(!view.sorts_by(0));
            assert!((1..columns.len()).all(|index| view.sorts_by(index)));
            // Its cells are the text, cut as any nested cell's.
            assert!(
                view.calls()
                    .texts
                    .unwrap()
                    .contains("CAST(\"tags\" AS VARCHAR)")
            );
        }
    }

    #[test]
    fn a_view_compiles_to_the_tables_calls() {
        let calls = Controller::new(&arranged(), &file()).unwrap().calls();
        // The file's order, which the pages read by.
        let names: Vec<_> = calls
            .columns
            .iter()
            .map(|column| column.name().to_string())
            .collect();
        assert_eq!(names, ["id", "name", "mass", "launched"]);
        assert_eq!(calls.order, [2, 0, 1, 3]);
        assert_eq!(calls.pinned, 1);
        let mut expected: Vec<_> = file()
            .iter()
            .map(|info| {
                info.tall_table_column()
                    .icon(crate::table::type_icon(info))
                    .sortable(true)
            })
            .collect();
        expected[0] = expected[0]
            .clone()
            .format(seiza_tall_table::NumberFormat::new().grouping(true));
        expected[1] = expected[1].clone().width(px(240.));
        expected[2] = expected[2].clone().format(
            seiza_tall_table::NumberFormat::new()
                .decimals(2)
                .suffix(" t"),
        );
        assert_eq!(calls.columns, expected);
    }

    #[test]
    fn a_view_finds_its_columns_by_name() {
        // Another file with the same columns in another order, and one more.
        let other = vec![
            ColumnInfo::new("launched", "DATE"),
            ColumnInfo::new("mass", "DOUBLE"),
            ColumnInfo::new("site", "VARCHAR"),
            ColumnInfo::new("name", "VARCHAR"),
            ColumnInfo::new("id", "BIGINT"),
        ];
        let controller = Controller::new(&arranged(), &other).unwrap();
        assert_eq!(controller.calls().order, [1, 4, 3, 0, 2]);
        let names: Vec<_> = controller
            .view()
            .columns
            .into_iter()
            .map(|column| column.name)
            .collect();
        assert_eq!(names, ["mass", "id", "name", "launched", "site"]);
    }

    #[test]
    fn a_view_is_refused_whole() {
        let refused =
            |view: &ViewState, file: &[ColumnInfo]| Controller::new(view, file).unwrap_err();
        let without = |gone: &[&str]| -> Vec<ColumnInfo> {
            file()
                .into_iter()
                .filter(|info| !gone.contains(&info.name.as_str()))
                .collect()
        };
        assert_eq!(
            refused(&arranged(), &without(&["mass", "launched"])),
            Refused::Missing(vec!["mass".into(), "launched".into()])
        );
        assert_eq!(
            refused(&arranged(), &without(&["mass"])).to_string(),
            "the view needs the column mass, which this file doesn't have"
        );
        // Every missing column is named, once, ahead of the other faults.
        let mut faults = arranged();
        faults.columns[2].width = Some(f32::NAN);
        faults.columns.push(column("gone", "DATE"));
        faults.columns.push(column("gone", "DATE"));
        faults.columns.push(column("id", "BIGINT"));
        assert_eq!(
            refused(&faults, &file()),
            Refused::Missing(vec!["gone".into()])
        );
        let mut twice = arranged();
        twice.columns.push(column("id", "BIGINT"));
        assert_eq!(refused(&twice, &file()), Refused::Repeated("id".into()));
        let mut pinned = arranged();
        pinned.pinned = 5;
        assert_eq!(
            refused(&pinned, &file()),
            Refused::Pinned {
                pinned: 5,
                columns: 4
            }
        );
        let mut hidden = arranged();
        for column in &mut hidden.columns {
            column.hidden = true;
        }
        assert_eq!(refused(&hidden, &file()), Refused::AllHidden);
        // A column the view doesn't name is shown.
        hidden.columns.pop();
        assert!(Controller::new(&hidden, &file()).is_ok());
        let mut width = arranged();
        width.columns[2].width = Some(f32::NAN);
        assert_eq!(
            refused(&width, &file()),
            Refused::Width {
                column: "name".into()
            }
        );
        // `mass` is text in this file: its format can't apply.
        let mut text = file();
        text[2] = ColumnInfo::new("mass", "VARCHAR");
        assert!(
            matches!(refused(&arranged(), &text), Refused::Format { column, .. } if column == "mass")
        );
    }

    fn filter(column: &str, op: crate::filter::Op, value: serde_json::Value) -> Filter {
        Filter {
            period: None,
            column: column.into(),
            op,
            value: serde_json::from_value(value).unwrap(),
        }
    }

    #[test]
    fn filters_and_a_sort_are_the_views() {
        use crate::filter::{Direction, Op, SortView};

        let mut controller = Controller::new(&arranged(), &file()).unwrap();
        assert!(
            controller
                .add_filter(filter("mass", Op::Ge, serde_json::json!(90)))
                .unwrap()
        );
        assert!(
            controller
                .add_filter(filter("name", Op::Contains, serde_json::json!("it's")))
                .unwrap()
        );
        // The same filter again is an answer.
        assert!(
            !controller
                .add_filter(filter("mass", Op::Ge, serde_json::json!(90)))
                .unwrap()
        );
        assert!(controller.set_sort(Some((3, Direction::Desc))));
        assert_eq!(
            controller.where_sql().unwrap().unwrap(),
            r#"("mass" >= 90 AND NOT isnan("mass")) AND (contains(lower("name"), lower('it''s')))"#
        );
        assert_eq!(
            controller.sort_keys(),
            [seiza_tall_table::Sort::new(
                3,
                seiza_tall_table::SortDirection::Descending
            )]
        );
        let view = controller.view();
        let json = serde_json::to_string(&view).unwrap();
        assert!(
            json.ends_with(r#""filters":[{"column":"mass","op":">=","value":90},{"column":"name","op":"contains","value":"it's"}],"sort":{"column":"launched","direction":"desc"}}"#),
            "{json}"
        );
        assert_eq!(serde_json::from_str::<ViewState>(&json).unwrap(), view);
        assert_eq!(Controller::new(&view, &file()).unwrap(), controller);
        // Back to a state without them: none.
        let mut back = controller.clone();
        back.restore(&arranged()).unwrap();
        assert!(back.filters().is_empty() && back.sort().is_none());
        assert!(!back.same_rows(&controller));
        // The same filters the other way round: the same rows and an
        // equal view, written (and so published) another way.
        let mut turned = view.clone();
        turned.filters = view.filters.drawn().iter().rev().cloned().collect();
        let other = Controller::new(&turned, &file()).unwrap();
        assert!(other.same_rows(&controller) && other == controller);
        assert_eq!(turned, view);
        assert!(!turned.drawn_alike(&view) && !other.drawn_alike(&controller));
        assert!(view.drawn_alike(&view.clone()) && controller.drawn_alike(&controller.clone()));
        assert_eq!(other.where_sql(), controller.where_sql());
        // A filter its column can't take, and a column the file doesn't
        // have, refuse the view whole.
        let mut wrong = view.clone();
        wrong.filters = vec![filter("mass", Op::Contains, serde_json::json!("x"))].into();
        assert!(matches!(
            Controller::new(&wrong, &file()),
            Err(Refused::Filter { column, .. }) if column == "mass"
        ));
        assert!(
            controller
                .add_filter(filter("name", Op::Gt, serde_json::json!("a")))
                .is_err()
        );
        let mut gone = view.clone();
        gone.sort = Some(SortView {
            column: "gone".into(),
            direction: Direction::Asc,
        });
        assert_eq!(
            Controller::new(&gone, &file()),
            Err(Refused::Missing(vec!["gone".into()]))
        );
        // A widened column drops the filters it can't take, and keeps its sort.
        let mut widened = file();
        widened[2] = ColumnInfo::new("mass", "VARCHAR");
        controller.retype(&widened);
        assert_eq!(controller.filters().len(), 1);
        assert_eq!(controller.sort(), Some((3, Direction::Desc)));
        // Removing.
        assert_eq!(controller.remove_filters(|_| false), 1);
        assert_eq!(controller.where_sql(), Ok(None));
        // A filter a change of type left behind is said, not dropped.
        controller.set_filters(vec![filter("mass", Op::Ge, serde_json::json!(1))]);
        assert!(matches!(
            controller.where_sql(),
            Err(Refused::Filter { column, .. }) if column == "mass"
        ));
    }

    #[test]
    fn a_widened_column_keeps_its_place_width_and_pin() {
        let mut view = arranged();
        view.columns[0].width = Some(90.0);
        let mut controller = Controller::new(&view, &file()).unwrap();
        let mut widened = file();
        widened[2] = ColumnInfo::new("mass", "VARCHAR");
        widened[0] = ColumnInfo::new("id", "VARCHAR");
        controller.retype(&widened);
        let after = controller.view();
        assert_eq!(after.pinned, 1);
        assert_eq!(
            after.columns[0],
            ColumnView {
                width: Some(90.0),
                ..column("mass", "VARCHAR")
            }
        );
        // Its format is dropped with the numbers.
        assert_eq!(after.columns[1], column("id", "VARCHAR"));
        assert_eq!(controller.calls().order, [2, 0, 1, 3]);
        // A column more isn't a retype: the file's own view (a CSV read
        // again with more columns).
        let mut more = widened.clone();
        more.push(ColumnInfo::new("site", "VARCHAR"));
        let mut added = controller.clone();
        added.retype(&more);
        assert_eq!(added, Controller::of_file(source(), &more));
        // Nor is a column gone.
        let fewer = widened[..3].to_vec();
        let mut gone = controller.clone();
        gone.retype(&fewer);
        assert_eq!(gone, Controller::of_file(source(), &fewer));
    }

    #[test]
    fn a_column_added_after_the_files_own_is_drawn_last_and_the_view_kept() {
        let mut view = arranged();
        view.columns[0].width = Some(90.0);
        let mut controller = Controller::new(&view, &file()).unwrap();
        controller.hide(3).unwrap();
        let before = controller.view();
        // A late key and a widened column, at the load's end.
        let mut more = file();
        more[2] = ColumnInfo::new("mass", "VARCHAR");
        more.push(ColumnInfo::new("site", "VARCHAR"));
        more.push(ColumnInfo::new("meta", "JSON"));
        let dropped = controller.append(&more);
        assert_eq!(dropped.formats, ["mass"]);
        let after = controller.view();
        assert_eq!(after.pinned, before.pinned);
        assert_eq!(after.sort, before.sort);
        assert_eq!(after.filters, before.filters);
        let calls = controller.calls();
        assert_eq!(calls.order, [2, 0, 1, 3, 4, 5]);
        assert_eq!(calls.hidden, [false, false, false, true, false, false]);
        assert_eq!(calls.sql.len(), 6);
        assert_eq!(after.columns[0].width, Some(90.0));
        assert_eq!(after.columns[4], column("site", "VARCHAR"));
        assert_eq!(after.columns[5], column("meta", "JSON"));
        // Its texts read the nested one.
        assert!(calls.texts.unwrap().contains("\"meta\""));
        // One added before the file's own is no append: the file's own view.
        let mut before = vec![ColumnInfo::new("site", "VARCHAR")];
        before.extend(file());
        let mut moved = Controller::new(&view, &file()).unwrap();
        moved.append(&before);
        assert_eq!(moved, Controller::of_file(source(), &before));
    }

    // --- The table's events, from a table in a window ---

    struct Memory;

    impl crate::table::Paged for Memory {}

    struct Rows;

    impl TallTablePage for Rows {
        fn value(&self, _: usize, _: usize) -> Option<CellValue<'_>> {
            Some(CellValue::Float(1.0))
        }

        fn heap_bytes(&self) -> usize {
            0
        }
    }

    impl TallTableDelegate for Memory {
        type Page = Rows;
        type Request = u64;

        fn load_page(&mut self, rows: Range<u64>, _: &mut App) -> (u64, PageLoad<Rows>) {
            (rows.start, Box::pin(std::future::ready(Ok(Rows))))
        }

        fn cancel(&mut self, _: u64, _: &mut App) {}

        fn sort(
            &mut self,
            _: &[seiza_tall_table::Sort],
            _: &mut App,
        ) -> Result<(), seiza_tall_table::SortRefused> {
            Ok(())
        }
    }

    type Table = TallTableState<Memory>;

    /// A table over the file's columns, the controller taking its events
    /// as the workbench does.
    struct Shell {
        table: Entity<Table>,
        controller: Rc<RefCell<Controller>>,
        /// The events that changed the view: the workbench logs each as a
        /// drag.
        changes: Rc<std::cell::Cell<usize>>,
        _subscription: gpui_kit::Subscription,
    }

    impl gpui_kit::Render for Shell {
        fn render(
            &mut self,
            _: &mut gpui_kit::Window,
            _: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            use gpui_kit::{ParentElement as _, Styled as _};
            gpui_kit::div()
                .size_full()
                .child(seiza_tall_table::TallTable::new(&self.table))
        }
    }

    fn open(cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext) {
        cx.update(|cx| {
            gpui_kit::component::init(cx);
            seiza_tall_table::init(cx);
        });
        let (shell, cx) = cx.add_window_view(|_, cx| {
            let controller = Controller::of_file(source(), &file());
            let calls = controller.calls();
            let table = cx
                .new(|cx| TallTableState::new(Memory, calls.columns, 1000, Paging::default(), cx));
            let controller = Rc::new(RefCell::new(controller));
            let taking = controller.clone();
            let changes = Rc::new(std::cell::Cell::new(0));
            let counting = changes.clone();
            let subscription = cx.subscribe(&table, move |_, table, event: &TallTableEvent, cx| {
                let table = table.read(cx);
                if taking
                    .borrow_mut()
                    .take(event, table.order(), table.pinned())
                {
                    counting.set(counting.get() + 1);
                }
            });
            Shell {
                table,
                controller,
                changes,
                _subscription: subscription,
            }
        });
        cx.simulate_resize(size(px(1440.), px(900.)));
        draw(cx);
        (shell, cx)
    }

    fn draw(cx: &mut VisualTestContext) {
        for _ in 0..2 {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
    }

    #[gpui_kit::test]
    fn the_tables_events_become_the_view(cx: &mut TestAppContext) {
        let (shell, cx) = open(cx);
        let (table, controller) = shell.read_with(cx, |shell, _| {
            (shell.table.clone(), shell.controller.clone())
        });
        // A drag's release reports the widths by index.
        table.update(cx, |_, cx| {
            cx.emit(TallTableEvent::ColumnWidthsChanged(vec![
                None,
                Some(px(240.)),
                None,
                None,
            ]));
        });
        // A move, then a pin, as a drag and the column's menu make them.
        table.update(cx, |table, cx| table.move_columns(2..3, 0, cx));
        table.update(cx, |table, cx| table.set_pinned(1, cx));
        draw(cx);
        let view = controller.borrow().view();
        let names: Vec<_> = view
            .columns
            .iter()
            .map(|column| column.name.as_str())
            .collect();
        assert_eq!(names, ["mass", "id", "name", "launched"]);
        assert_eq!(view.columns[2].width, Some(240.0));
        assert_eq!(view.pinned, 1);
        // A column moved out of the run unpins it, the count with it.
        table.update(cx, |table, cx| table.move_columns(0..1, 2, cx));
        draw(cx);
        assert_eq!(controller.borrow().view().pinned, 0);
    }

    #[gpui_kit::test]
    fn a_pin_too_wide_to_draw_is_read_from_the_table(cx: &mut TestAppContext) {
        let (shell, cx) = open(cx);
        let (table, controller) = shell.read_with(cx, |shell, _| {
            (shell.table.clone(), shell.controller.clone())
        });
        // The first column wider than half the cells: a pin of it draws none.
        let mut wide = file()
            .iter()
            .map(ColumnInfo::tall_table_column)
            .collect::<Vec<_>>();
        wide[0] = wide[0].clone().width(px(1000.));
        table.update(cx, |table, cx| table.set_columns(wide, cx));
        draw(cx);
        table.update(cx, |table, cx| table.set_pinned(1, cx));
        draw(cx);
        table.read_with(cx, |table, _| {
            assert_eq!((table.pinned(), table.pinned_in_effect()), (1, 0));
        });
        // The run in effect didn't change, so no `Pinned` came.
        assert_eq!(controller.borrow().view().pinned, 0);
        // What the workbench does after a pin it makes.
        let pinned = table.read_with(cx, |table, _| table.pinned());
        assert!(controller.borrow_mut().set_pinned(pinned));
        assert_eq!(controller.borrow().view().pinned, 1);
    }

    #[gpui_kit::test]
    fn the_view_survives_set_columns(cx: &mut TestAppContext) {
        let (shell, cx) = open(cx);
        let (table, controller) = shell.read_with(cx, |shell, _| {
            (shell.table.clone(), shell.controller.clone())
        });
        table.update(cx, |table, cx| {
            cx.emit(TallTableEvent::ColumnWidthsChanged(vec![
                None,
                None,
                Some(px(120.)),
                None,
            ]));
            table.move_columns(2..3, 0, cx);
            table.set_pinned(1, cx);
        });
        draw(cx);
        let before = controller.borrow().view();
        // A CSV's chunk widened `mass` to text: the table's columns change,
        // which resets its order, and the view gives it back.
        let mut widened = file();
        widened[2] = ColumnInfo::new("mass", "VARCHAR");
        let calls = {
            let mut controller = controller.borrow_mut();
            controller.retype(&widened);
            controller.calls()
        };
        table.update(cx, |table, cx| calls.apply(table, cx));
        draw(cx);
        let after = controller.borrow().view();
        assert_eq!(
            after.columns[0],
            ColumnView {
                width: Some(120.0),
                ..column("mass", "VARCHAR")
            }
        );
        assert_eq!(after.columns[1..], before.columns[1..]);
        assert_eq!(after.pinned, 1);
        table.read_with(cx, |table, _| {
            assert_eq!(table.order(), [2, 0, 1, 3]);
            assert_eq!(table.pinned(), 1);
            assert_eq!(table.column_width(2), Some(px(120.)));
        });
    }

    /// Runs `text` as the workbench does: planned on the controller, which
    /// takes it, then given to the table, the count read back.
    fn command(text: &str, shell: &Entity<Shell>, cx: &mut VisualTestContext) {
        use crate::command::{Catalog, Parsed, parse, plan};

        let (table, controller) = shell.read_with(cx, |shell, _| {
            (shell.table.clone(), shell.controller.clone())
        });
        let Parsed::Action { steps, .. } = parse(text) else {
            panic!("{text:?} isn't an action");
        };
        let catalog = Catalog {
            view: controller.borrow().clone(),
            loading: false,
            lines: Default::default(),
            spans: Default::default(),
            building: None,
            reading: None,
            export: Default::default(),
            numbered: Default::default(),
            name: "All rows".into(),
            grouped_from: Default::default(),
        };
        let plan = plan(&steps, &catalog).unwrap();
        let columns = !catalog.view.same_columns(&plan.view);
        *controller.borrow_mut() = plan.view;
        let calls = controller.borrow().calls();
        let pinned = table.update(cx, |table, cx| {
            calls.arrange(columns, table, cx);
            table.pinned()
        });
        controller.borrow_mut().set_pinned(pinned);
        draw(cx);
    }

    #[gpui_kit::test]
    fn pin_and_unpin_move_the_tables_columns(cx: &mut TestAppContext) {
        let (shell, cx) = open(cx);
        let (table, controller, changes) = shell.read_with(cx, |shell, _| {
            (
                shell.table.clone(),
                shell.controller.clone(),
                shell.changes.clone(),
            )
        });
        command("pin mass", &shell, cx);
        command("pin LAUNCHED", &shell, cx);
        table.read_with(cx, |table, _| {
            assert_eq!(table.order(), [2, 3, 0, 1]);
            assert_eq!((table.pinned(), table.pinned_in_effect()), (2, 2));
        });
        command("unpin mass", &shell, cx);
        table.read_with(cx, |table, _| {
            assert_eq!(table.order(), [3, 2, 0, 1]);
            assert_eq!(table.pinned(), 1);
        });
        let view = controller.borrow().view();
        let names: Vec<_> = view
            .columns
            .iter()
            .map(|column| column.name.as_str())
            .collect();
        assert_eq!(names, ["launched", "mass", "id", "name"]);
        assert_eq!(view.pinned, 1);
        // The table's events for the command's own calls came back as no
        // change: no drag in the log.
        assert_eq!(changes.get(), 0);
        // A drag still is one.
        table.update(cx, |table, cx| table.move_columns(3..4, 1, cx));
        draw(cx);
        assert_eq!(changes.get(), 1);
        assert_eq!(controller.borrow().order(), [3, 1, 2, 0]);
    }

    #[gpui_kit::test]
    fn hidden_flags_go_both_ways(cx: &mut TestAppContext) {
        let (shell, cx) = open(cx);
        let (table, controller, changes) = shell.read_with(cx, |shell, _| {
            (
                shell.table.clone(),
                shell.controller.clone(),
                shell.changes.clone(),
            )
        });
        // A command hides through the table, and its event comes back as
        // no change.
        command("hide mass, name", &shell, cx);
        table.read_with(cx, |table, _| {
            let hidden: Vec<_> = table.columns().iter().map(|c| c.is_hidden()).collect();
            assert_eq!(hidden, [false, true, true, false]);
        });
        assert_eq!(changes.get(), 0);
        let view = controller.borrow().view();
        assert!(view.columns[1].hidden && view.columns[2].hidden);
        assert!(
            serde_json::to_string(&view)
                .unwrap()
                .contains(r#""name":"mass","type":"DOUBLE","hidden":true"#)
        );
        // The table's own flags are taken from its event.
        table.update(cx, |table, cx| table.set_column_hidden(0, true, cx));
        draw(cx);
        assert!(controller.borrow().is_hidden(0));
        // The way back gives a hide back, without `set_columns`.
        let mut opened = controller.borrow().clone();
        opened
            .restore(&super::Controller::of_file(source(), &file()).view())
            .unwrap();
        let columns = !controller.borrow().same_columns(&opened);
        assert!(!columns);
        *controller.borrow_mut() = opened;
        let calls = controller.borrow().calls();
        table.update(cx, |table, cx| calls.arrange(columns, table, cx));
        draw(cx);
        table.read_with(cx, |table, _| {
            assert!(table.columns().iter().all(|column| !column.is_hidden()));
        });
        assert_eq!(controller.borrow().shown(), 4);
        // `show all` after: nothing hidden.
        command("hide id", &shell, cx);
        command("show all", &shell, cx);
        table.read_with(cx, |table, _| {
            assert!(table.columns().iter().all(|column| !column.is_hidden()));
        });
    }

    #[gpui_kit::test]
    fn the_tables_sort_becomes_the_view_and_goes_back(cx: &mut TestAppContext) {
        use crate::filter::Direction;
        use seiza_tall_table::{Sort, SortDirection};

        let (shell, cx) = open(cx);
        let (table, controller, changes) = shell.read_with(cx, |shell, _| {
            (
                shell.table.clone(),
                shell.controller.clone(),
                shell.changes.clone(),
            )
        });
        // The columns sortable, as the controller's calls make them.
        let calls = controller.borrow().calls();
        table.update(cx, |table, cx| calls.apply(table, cx));
        draw(cx);
        let opened = controller.borrow().view();
        // The table's own sort (an arrow's click) is taken, and is a change.
        table
            .update(cx, |table, cx| {
                table.set_sort(vec![Sort::new(2, SortDirection::Descending)], cx)
            })
            .unwrap();
        draw(cx);
        assert_eq!(controller.borrow().sort(), Some((2, Direction::Desc)));
        assert_eq!(changes.get(), 1);
        let sorted = controller.borrow().view();
        assert_eq!(sorted.sort.as_ref().unwrap().column, "mass");
        // A filter, then the way back to the opening and on to the sort,
        // as the workbench gives the table a log entry's state: the sort's
        // keys through `set_sort`, which comes back as no change.
        controller
            .borrow_mut()
            .add_filter(filter("mass", crate::filter::Op::Gt, serde_json::json!(1)))
            .unwrap();
        for state in [&opened, &sorted] {
            controller.borrow_mut().restore(state).unwrap();
            let keys = controller.borrow().sort_keys();
            table.update(cx, |table, cx| {
                if table.sort() != keys.as_slice() {
                    table.set_sort(keys, cx).unwrap();
                }
            });
            draw(cx);
            assert_eq!(controller.borrow().view(), *state);
            assert!(controller.borrow().filters().is_empty());
        }
        table.read_with(cx, |table, _| {
            assert_eq!(table.sort(), [Sort::new(2, SortDirection::Descending)]);
        });
        assert_eq!(changes.get(), 1);
    }

    #[gpui_kit::test]
    fn a_log_entrys_state_is_given_back(cx: &mut TestAppContext) {
        let (shell, cx) = open(cx);
        let (table, controller, changes) = shell.read_with(cx, |shell, _| {
            (
                shell.table.clone(),
                shell.controller.clone(),
                shell.changes.clone(),
            )
        });
        let opened = controller.borrow().view();
        // A width from a drag, then a pin.
        table.update(cx, |_, cx| {
            cx.emit(TallTableEvent::ColumnWidthsChanged(vec![
                None,
                Some(px(240.)),
                None,
                None,
            ]));
        });
        draw(cx);
        command("pin name", &shell, cx);
        assert_eq!(changes.get(), 1);
        // The way back to the opening: the widths too, so its columns.
        let before = controller.borrow().clone();
        controller.borrow_mut().restore(&opened).unwrap();
        let columns = !controller.borrow().same_columns(&before);
        assert!(columns);
        let calls = controller.borrow().calls();
        table.update(cx, |table, cx| calls.arrange(columns, table, cx));
        draw(cx);
        assert_eq!(controller.borrow().view(), opened);
        table.read_with(cx, |table, _| {
            assert_eq!(table.order(), [0, 1, 2, 3]);
            assert_eq!(table.pinned(), 0);
        });
        // Nothing of it was read as a drag.
        assert_eq!(changes.get(), 1);
    }

    /// A page of dates, one a row, as a source writes them.
    struct Dates(&'static [&'static str]);

    struct DatePage(&'static [&'static str]);

    impl crate::table::Paged for Dates {}

    impl TallTablePage for DatePage {
        fn value(&self, row: usize, _: usize) -> Option<CellValue<'_>> {
            self.0.get(row).map(|text| CellValue::Text((*text).into()))
        }

        fn heap_bytes(&self) -> usize {
            0
        }
    }

    impl TallTableDelegate for Dates {
        type Page = DatePage;
        type Request = u64;

        fn load_page(&mut self, rows: Range<u64>, _: &mut App) -> (u64, PageLoad<DatePage>) {
            (
                rows.start,
                Box::pin(std::future::ready(Ok(DatePage(self.0)))),
            )
        }

        fn cancel(&mut self, _: u64, _: &mut App) {}

        fn sort(
            &mut self,
            _: &[seiza_tall_table::Sort],
            _: &mut App,
        ) -> Result<(), seiza_tall_table::SortRefused> {
            Ok(())
        }
    }

    struct DateShell(Entity<TallTableState<Dates>>);

    impl gpui_kit::Render for DateShell {
        fn render(
            &mut self,
            _: &mut gpui_kit::Window,
            _: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            use gpui_kit::{ParentElement as _, Styled as _};
            gpui_kit::div()
                .size_full()
                .child(seiza_tall_table::TallTable::new(&self.0))
        }
    }

    /// A period's label is the table's own text for the same date: a
    /// grouped view's period key, drawn through the table's date form,
    /// and a pivot's period header, written by `Period::label`, read
    /// alike. Each period that has a form, over dates that test it: a
    /// year before 1000, a week whose ISO year differs from its date's,
    /// a 53rd week, and BC dates.
    #[gpui_kit::test]
    fn a_periods_label_is_the_tables_text_for_its_date(cx: &mut TestAppContext) {
        use crate::group::{Grouping, Key, Period};

        const DATES: &[&str] = &[
            "2025-01-01",
            "2025-04-01",
            "2025-03-10",
            "2024-12-30",
            "2020-12-28",
            "2021-01-04",
            "0999-01-01",
            "0999-12-30",
            "0044-01-01 (BC)",
            "0044-03-01 (BC)",
            "0044-03-14 (BC)",
            "0001-01-01",
            "0001-01-01 (BC)",
            "12025-01-01",
        ];
        cx.update(|cx| {
            gpui_kit::component::init(cx);
            seiza_tall_table::init(cx);
        });
        for period in [Period::Year, Period::Quarter, Period::Month, Period::Week] {
            // The grouped view's own column, as its controller makes it.
            let grouping = Grouping::new(vec![Key::by("launched", period)], Vec::new(), Vec::new());
            let columns = grouping.columns(&file()).unwrap();
            let controller = Controller::made_of(source(), &columns, Of::Grouping(grouping));
            let key = controller.calls().columns.remove(0);
            assert!(key.date_format().is_some(), "{period}: its key has a form");
            let drawn: Rc<RefCell<Vec<(u64, String)>>> = Rc::default();
            let seen = drawn.clone();
            let (_shell, cx) = cx.add_window_view(|_, cx| {
                let table = cx.new(|cx| {
                    TallTableState::new(
                        Dates(DATES),
                        vec![key],
                        DATES.len() as u64,
                        Paging::default(),
                        cx,
                    )
                    .probe_cells(true)
                });
                cx.subscribe(&table, move |_, _, event: &TallTableEvent, _| {
                    if let TallTableEvent::Cells(cells) = event {
                        *seen.borrow_mut() = cells
                            .iter()
                            .map(|cell| (cell.row, cell.shown.clone()))
                            .collect();
                    }
                })
                .detach();
                DateShell(table)
            });
            cx.simulate_resize(size(px(600.0), px(800.0)));
            draw(cx);
            let drawn = drawn.borrow();
            assert_eq!(drawn.len(), DATES.len(), "{period}: every date is drawn");
            for (row, shown) in drawn.iter() {
                let date = DATES[*row as usize];
                assert_eq!(*shown, period.label(date), "{period} of {date}");
                assert_eq!(
                    controller.drawn_as(0, date),
                    Some(shown.clone()).filter(|shown| shown != date),
                    "{period} of {date}: what the row view says it's drawn as"
                );
            }
        }
    }

    #[test]
    fn a_spread_column_opens_as_wide_as_its_label_and_a_long_one_cut() {
        use crate::group::{Across, Grouping, Key, ValuesRead};

        let long = "The Royal Observatory at Greenwich";
        let read = ValuesRead {
            values: vec![(long.into(), 9), ("Uraniborg".into(), 4)],
            nulls: 0,
            of: 2,
            groups: 7,
        };
        let pivot = || {
            let mut grouping = Grouping::new(vec![Key::column("launched")], Vec::new(), Vec::new());
            grouping.across = Some(Across::new("name", None));
            grouping
        };
        // Read after its open: the long label's column takes the width,
        // the short one's stays its kind's.
        let mut grouping = pivot();
        let columns = grouping.columns(&file()).unwrap();
        let mut view = Controller::made_of(source(), &columns, Of::Grouping(grouping.clone()));
        grouping.across.as_mut().unwrap().take(&read, &file()[1]);
        let columns = grouping.columns(&file()).unwrap();
        let labels = grouping.labels(&file()).unwrap();
        view.spread(&columns, labels.clone(), grouping.clone());
        assert_eq!(view.columns()[2].name, long);
        // "Uraniborg", 9 characters: 9 × 7.5 + 66.
        assert_eq!(
            (view.width(2), view.width(3)),
            (Some(super::SPREAD_WIDTH_MOST), Some(134.0))
        );
        // Its opening entry, written before the values were read, given
        // the spread columns as they opened: going back to it draws them
        // at their widths, not their kinds'.
        let opened = Controller::made_of(source(), &pivot().columns(&file()).unwrap(), {
            Of::Grouping(pivot())
        });
        let mut log = crate::log::Log::default();
        log.open("launches.parquet", &opened, crate::log::Origin::Typed, 1.0);
        let entry = log.entries()[0].clone();
        log.spread(entry.view_id, &view.view(), &view.view());
        let mut back = view.clone();
        back.restore(log.entries()[0].view.as_ref().unwrap())
            .unwrap();
        assert_eq!(
            (back.width(2), back.width(3)),
            (Some(super::SPREAD_WIDTH_MOST), Some(134.0))
        );
        // Carried by its command: the same from its open.
        let carried =
            Controller::made_of(source(), &columns, Of::Grouping(grouping)).labeled(labels);
        assert_eq!(
            (carried.width(2), carried.width(3)),
            (Some(super::SPREAD_WIDTH_MOST), Some(134.0))
        );
        // A 20-character label opens whole, no wider than a long one.
        assert_eq!(
            super::spread_header(&"x".repeat(20)),
            super::SPREAD_WIDTH_MOST
        );
        // A wide script's character counts twice: 8 of them, 16 × 7.5 + 66.
        assert_eq!(super::spread_header("酒泉卫星发射中心"), 186.0);
        // A sum's cells aren't known at its open: its short label's column
        // keeps its kind's width, so no number is cut; its long one is cut.
        let mut sum = Grouping::new(
            vec![Key::column("launched")],
            vec![crate::group::Summary::Sum("mass".into())],
            Vec::new(),
        );
        sum.across = Some(Across::new("name", None));
        let opened = sum.columns(&file()).unwrap();
        let mut summed = Controller::made_of(source(), &opened, Of::Grouping(sum.clone()));
        sum.across.as_mut().unwrap().take(&read, &file()[1]);
        let columns = sum.columns(&file()).unwrap();
        let labels = sum.labels(&file()).unwrap();
        summed.spread(&columns, labels, sum);
        let first = summed.spread_from().unwrap();
        assert_eq!(
            (summed.width(first), summed.width(first + 1)),
            (Some(super::SPREAD_WIDTH_MOST), None)
        );
    }

    #[test]
    fn a_pivot_takes_its_columns_and_keeps_what_was_arranged() {
        use crate::group::{Across, Grouping, Key, ValuesRead};

        let mut grouping = Grouping::new(vec![Key::column("name")], Vec::new(), Vec::new());
        grouping.across = Some(Across::new("launched", Some(crate::group::Period::Year)));
        // It opens with its key and its count, the key pinned.
        let columns = grouping.columns(&file()).unwrap();
        let mut view = Controller::made_of(source(), &columns, Of::Grouping(grouping.clone()));
        assert_eq!((view.columns().len(), view.pinned()), (2, 1));
        assert_eq!(view.spread_from(), None);
        // Its first key and its count open at its boards' widths, a
        // phone's key narrower so it fits the half the table pins within;
        // the count is pinned beside the key where the table is wide, and
        // only the key at a phone.
        assert_eq!(view.width(0), None);
        view.fit_to_table(PHONE);
        assert_eq!(
            (view.width(0), view.width(1), view.pinned()),
            (Some(super::KEY_WIDTH_NARROW), Some(super::COUNT_WIDTH), 1)
        );
        view.fit_to_table(WIDE);
        assert_eq!(
            (view.width(0), view.width(1), view.pinned()),
            (Some(super::KEY_WIDTH), Some(super::COUNT_WIDTH), 2)
        );
        assert_eq!(view.view().columns[0].width, Some(super::KEY_WIDTH));
        assert_eq!(view.view().pinned, 2);
        let plain = Grouping::new(vec![Key::column("name")], Vec::new(), Vec::new());
        let mut grouped = Controller::made_of(
            source(),
            &plain.columns(&file()).unwrap(),
            Of::Grouping(plain),
        );
        // A desktop's table between its two panels, as narrow as a phone's:
        // a grouping's widths are its own.
        let mut between = grouped.clone();
        between.fit_to_table(Room {
            table: 592.0,
            phone: false,
        });
        assert_eq!((between.width(0), between.width(1)), (None, None));
        // A grouping's text key and its count, at a phone alone, so the
        // count shows; it's as it opened, so a kept view writes no width.
        let mut narrow = grouped.clone();
        narrow.fit_to_table(PHONE);
        assert_eq!(
            (narrow.width(0), narrow.width(1), narrow.pinned()),
            (Some(super::KEY_WIDTH_NARROW), Some(super::COUNT_WIDTH), 0)
        );
        assert_eq!(narrow.as_opened().view(), narrow.view());
        // Two keys and the count fit a phone too.
        let pair = Grouping::new(
            vec![Key::column("name"), Key::column("id")],
            Vec::new(),
            Vec::new(),
        );
        let columns = pair.columns(&file()).unwrap();
        let mut two = Controller::made_of(source(), &columns, Of::Grouping(pair));
        two.fit_to_table(PHONE);
        assert_eq!(two.width(0), Some(super::KEYS_WIDTH_NARROW));
        assert_eq!(two.width(2), Some(super::COUNT_WIDTH));
        // So do a nested key and a timestamp, each as wide as a text by
        // itself; a timestamp alone keeps its width, which is its value.
        let typed = vec![
            ColumnInfo::new("tags", "VARCHAR[]"),
            ColumnInfo::new("at", "TIMESTAMP"),
        ];
        let opened = |keys: &[&str]| {
            let keys = keys.iter().map(|key| Key::column(*key)).collect();
            let grouping = Grouping::new(keys, Vec::new(), Vec::new());
            let columns = grouping.columns(&typed).unwrap();
            let mut view = Controller::made_of(source(), &columns, Of::Grouping(grouping));
            view.fit_to_table(PHONE);
            view
        };
        let both = opened(&["tags", "at"]);
        assert_eq!(
            (both.width(0), both.width(1), both.width(2)),
            (
                Some(super::KEYS_WIDTH_NARROW),
                Some(super::KEYS_WIDTH_NARROW),
                Some(super::COUNT_WIDTH)
            )
        );
        assert_eq!(opened(&["tags"]).width(0), Some(super::KEY_WIDTH_NARROW));
        assert_eq!(opened(&["at"]).width(0), None);
        // A text key's odd value is drawn in quotes, and only that.
        assert_eq!(grouped.drawn_as(0, "NY ").as_deref(), Some("\"NY \""));
        assert_eq!(grouped.drawn_as(0, "NY\n").as_deref(), Some("\"NY¶\""));
        assert_eq!(grouped.drawn_as(0, "NY"), None);
        assert_eq!(grouped.drawn_as(1, " "), None);
        assert_eq!(grouped.paint(1, 0.0).unwrap().listed[..2], [true, false]);
        grouped.fit_to_table(WIDE);
        assert_eq!(
            (grouped.width(0), grouped.width(1), grouped.pinned()),
            (None, None, 0)
        );
        view.hide(1).unwrap();
        // Its values read: a column each after them, labeled, formatted
        // as its value is, the table's own names kept beside the labels.
        grouping.across.as_mut().unwrap().take(
            &ValuesRead {
                values: vec![("2001-01-01".into(), 9), ("1999-01-01".into(), 4)],
                nulls: 1,
                of: 2,
                groups: 7,
            },
            &file()[3],
        );
        let columns = grouping.columns(&file()).unwrap();
        let labels = grouping.labels(&file()).unwrap();
        view.spread(&columns, labels, grouping.clone());
        // Each spread column of counts as wide as its label, never under
        // the count's 104 px: "1999", "2001", and "NULL" (4 × 7.5 + 66 is
        // 96) all at it.
        assert!((2..view.columns().len()).all(|at| view.width(at) == Some(super::COUNT_WIDTH)));
        assert_eq!(view.spread_columns(), Some(3));
        // Its count is plain numbers, a grouping's has its bar; and a step
        // in it is said in groups and its spread columns.
        assert_eq!(view.paint(9, 9.0).map(|paint| paint.bar), Some(None));
        assert_eq!(grouped.paint(9, 0.0).map(|paint| paint.bar), Some(Some(1)));
        view.set_rows(7);
        assert_eq!(crate::log::Reply::of(&view).text(), "7 groups · 3 columns");
        assert_eq!(
            crate::log::Reply::shown(&view, Some(1)).text(),
            "1 of 7 groups · 3 columns"
        );
        assert_eq!(grouped.spread_columns(), None);
        let names: Vec<&str> = view
            .columns()
            .iter()
            .map(|info| info.name.as_str())
            .collect();
        assert_eq!(names, ["name", "count", "1999", "2001", "NULL"]);
        let sql: Vec<String> = view
            .sql_columns()
            .iter()
            .map(|info| info.name.clone())
            .collect();
        assert_eq!(sql, ["name", "count", "c0", "c1", "c2"]);
        assert_eq!(view.spread_from(), Some(2));
        assert!(view.is_hidden(1), "what was arranged meanwhile is kept");
        assert_eq!(view.order(), [0, 1, 2, 3, 4]);
        let state = view.view();
        assert!(
            state.columns[2]
                .format
                .as_ref()
                .is_some_and(|format| format.grouping)
        );
        assert_eq!(view.of().unwrap().grouping().cells(), 7 * 3);
        // The shade is the view's, written only once it's off, and a
        // state of the view gives it back.
        assert!(view.calls().shade);
        assert!(serde_json::to_value(&state).unwrap().get("shade").is_none());
        assert!(view.set_shade(super::Shade::None));
        let off = view.view();
        assert_eq!(serde_json::to_value(&off).unwrap()["shade"], "none");
        assert!(!view.calls().shade);
        let mut back = view.clone();
        back.restore(&state).unwrap();
        assert_eq!(back.shade(), super::Shade::Size);
        assert_eq!(back.sql_columns()[2].name, "c0");
        // Its cells are filled by their size against the largest, a
        // zero left to its muted text, and nothing while the shade is off.
        let paint = view.paint(9, 99.0).unwrap();
        assert_eq!(paint.shade, [false, false, true, true, true]);
    }
}
