//! The host's rows, answered from memory: each value a function of its row
//! and column, so every run draws the same cells and no engine's bytes or
//! work mix into what's measured. A page is materialized when its read
//! resolves (outside the frames, as an engine's decoded page arrives), and
//! answers the table as the DuckDB source's Arrow pages do: floats as
//! floats, strings borrowed, and integers, booleans, and dates as text made
//! on each read.
//!
//! With `live`, each row has a version, bumped by the host's feed
//! ([`MemoryRows::bump`]); a float's value mixes it in, so a page read
//! after a bump answers new floats (the other columns, and which floats are
//! NULL, stay put).
//!
//! With `follow`, `copy`, or `sort`, the source counts its reads
//! ([`Reads`]): with the first two it publishes the counts as they change,
//! for the tail feed's reads a second and drained reads and a copy's reads;
//! with `sort`, a script reads the reads a sort drains through a hook. With `copy` or `sort`, it also answers a value's exact text for a
//! script ([`MemoryRows::exact`]), and with `sort` the source's own row at a
//! row of the order ([`MemoryRows::source_row`]).

use std::borrow::Cow;
use std::cell::Cell;
use std::cell::RefCell;
#[cfg(any(feature = "live", feature = "sort"))]
use std::collections::HashMap;
use std::collections::HashSet;
use std::fmt::Write as _;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{App, SharedString};
use seiza_tall_table::{
    CellValue, ColumnKind, PageError, PageLoad, TallTableColumn, TallTableDelegate, TallTablePage,
};
#[cfg(feature = "sort")]
use seiza_tall_table::{Sort, SortDirection, SortRefused};

/// The rows of both shapes: the observatory's data file's (its
/// `data/MANIFEST.json`), so the paging differs between them only by the
/// columns.
pub const ROWS: u64 = 1_567_523;

/// The wide shape's columns.
pub const WIDE_COLUMNS: usize = 500;

/// Which columns the rows have (the table's `PLAN.md`, "Measuring a
/// feature").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// The observatory's 11 columns' kinds.
    Narrow,
    /// [`WIDE_COLUMNS`] float columns.
    Wide,
}

/// The narrow shape: the observatory's columns (`asteroids.parquet`), as
/// the DuckDB source maps their types (`ColumnInfo::tall_table_column`).
const NARROW: [(&str, ColumnKind); 11] = [
    ("spkid", ColumnKind::Integer { max_chars: 20 }),
    ("full_name", ColumnKind::Text),
    ("class", ColumnKind::Text),
    ("neo", ColumnKind::Boolean),
    ("pha", ColumnKind::Boolean),
    ("H", ColumnKind::Float),
    ("diameter", ColumnKind::Float),
    ("albedo", ColumnKind::Float),
    ("a", ColumnKind::Float),
    ("e", ColumnKind::Float),
    ("first_obs", ColumnKind::Date),
];

/// The orbit classes `class` takes.
const CLASSES: [&str; 9] = [
    "MBA", "APO", "AMO", "ATE", "IMB", "OMB", "TJN", "CEN", "TNO",
];

impl Shape {
    /// `narrow` or `wide`.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "narrow" => Some(Self::Narrow),
            "wide" => Some(Self::Wide),
            _ => None,
        }
    }

    pub fn rows(self) -> u64 {
        ROWS
    }

    /// The columns pinned without `?pin=` (`pin`): the narrow shape's key
    /// columns (`spkid`, `full_name`), the wide shape's first.
    #[cfg(feature = "pin")]
    pub fn pinned(self) -> usize {
        match self {
            Self::Narrow => 2,
            Self::Wide => 1,
        }
    }

    /// The groups without `?groups=` (`group-headers`): `(outer, inner)`.
    #[cfg(feature = "group-headers")]
    pub fn groups(self) -> (usize, usize) {
        match self {
            Self::Narrow => (6, 3),
            Self::Wide => (50, 10),
        }
    }

    /// How many columns it has.
    pub fn column_count(self) -> usize {
        match self {
            Self::Narrow => NARROW.len(),
            Self::Wide => WIDE_COLUMNS,
        }
    }

    /// A float column's range, `min..max`, as a source would read it (its
    /// minimum and maximum); `None` for the others.
    pub fn range(self, column: usize) -> Option<(f64, f64)> {
        match self {
            Self::Narrow => match column {
                5 => Some((10.0, 22.0)),
                6 => Some((0.0, 100.0)),
                7 => Some((0.0, 0.5)),
                8 => Some((1.5, 5.0)),
                9 => Some((0.0, 0.4)),
                _ => None,
            },
            Self::Wide => (column < WIDE_COLUMNS).then(|| {
                let scale = wide_scale(column);
                (-scale, scale)
            }),
        }
    }

    /// A float column's range as its paint maps it (`custom-cells`): the
    /// whole column's, the same for every page.
    #[cfg(feature = "custom-cells")]
    pub fn domain(self, column: usize) -> Option<seiza_tall_table::Domain> {
        self.range(column)
            .map(|(min, max)| seiza_tall_table::Domain::new(min, max))
    }

    /// Its columns; with `sort`, every one sortable (the source sorts
    /// each from memory).
    pub fn columns(self) -> Vec<TallTableColumn> {
        let column = |name: SharedString, kind| {
            let column = TallTableColumn::new(name, kind);
            #[cfg(feature = "sort")]
            let column = column.sortable(true);
            column
        };
        match self {
            Self::Narrow => NARROW
                .iter()
                .map(|(name, kind)| column((*name).into(), *kind))
                .collect(),
            Self::Wide => (1..=WIDE_COLUMNS)
                .map(|index| column(format!("c{index:03}").into(), ColumnKind::Float))
                .collect(),
        }
    }
}

/// `columns` in groups (`group-headers`): runs of `outer` columns, `g1`,
/// `g2`, …, each cut into runs of `inner`, `g1.1`, `g1.2`, …; `inner` of 0
/// or at least `outer` gives one level, an `outer` of 0 none.
#[cfg(feature = "group-headers")]
pub fn with_groups(
    columns: Vec<TallTableColumn>,
    outer: usize,
    inner: usize,
) -> Vec<TallTableColumn> {
    if outer == 0 {
        return columns;
    }
    columns
        .into_iter()
        .enumerate()
        .map(|(index, column)| {
            let (group, within) = (index / outer + 1, index % outer);
            let outer_label = format!("g{group}");
            if inner == 0 || inner >= outer {
                column.group([outer_label])
            } else {
                column.group([outer_label, format!("g{group}.{}", within / inner + 1)])
            }
        })
        .collect()
}

/// splitmix64 of the cell's place: the same value every run.
fn hash(row: u64, column: usize) -> u64 {
    let mut z = row
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add((column as u64).wrapping_mul(0xD1B5_4A32_D192_ED03))
        .wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// `hash` as a float in `0..1`.
fn unit(row: u64, column: usize) -> f64 {
    (hash(row, column) >> 11) as f64 / (1u64 << 53) as f64
}

/// A wide column's values lie in `-scale..scale`: magnitudes from 0.01 to
/// 10⁴, signed, so the columns round to different digits.
fn wide_scale(column: usize) -> f64 {
    10f64.powi(column as i32 % 7 - 2)
}

/// A column of a page, as a source decodes it.
enum Values {
    /// NaN is NULL.
    Float(Vec<f64>),
    Integer(Vec<i64>),
    Boolean(Vec<bool>),
    /// Days since 1970-01-01.
    Date(Vec<i32>),
    Text(Vec<String>),
}

/// A page of rows, materialized from [`hash`].
pub struct MemoryPage {
    columns: Vec<Values>,
    /// Each column's range, for its paint.
    #[cfg(feature = "custom-cells")]
    paint: Option<(Cells, Shape)>,
    /// Each row's source row is a multiple of 4 (`format`): it answers 3
    /// decimals, as an instrument's tick size belongs to its row, sorted
    /// or not.
    #[cfg(feature = "format")]
    threes: Vec<bool>,
    /// The long text (`popover`, `?popover-long=<chars>`): every row's
    /// value in the column at [`LONG_AT`], one text shared by every page,
    /// so a page costs no more for it.
    #[cfg(feature = "popover")]
    long: Option<Rc<str>>,
}

/// `columns` formatted (`format`): every float column at 2 decimals, a `+`
/// on a rise, grouped, the narrow shape's integer `spkid` grouped, and its
/// one date, `first_obs`, at Month. The page answers 3 decimals on every
/// fourth row (`MemoryPage::decimals`).
#[cfg(feature = "format")]
pub fn with_format(columns: Vec<TallTableColumn>) -> Vec<TallTableColumn> {
    use seiza_tall_table::{DateFormat, NumberFormat, Sign};
    columns
        .into_iter()
        .map(|column| match column.kind() {
            ColumnKind::Float => column.format(
                NumberFormat::new()
                    .decimals(2)
                    .sign(Sign::Always)
                    .grouping(true),
            ),
            ColumnKind::Integer { .. } if column.name().as_ref() == "spkid" => {
                column.format(NumberFormat::new().grouping(true))
            }
            ColumnKind::Date => column.date(DateFormat::Month),
            _ => column,
        })
        .collect()
}

/// How the float columns are painted (`?cells=`, `custom-cells`): each
/// value mapped through its column's range at run time, so the table's
/// paint is used, not only compiled.
#[cfg(feature = "custom-cells")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cells {
    /// No paint: the control.
    Text,
    /// A fill through a two-stop ramp, the background to `chart_1`.
    Heat,
    /// A bar from the column's zero, in another color below it.
    Bars,
    /// The value's color through a three-stop ramp: down, none, up.
    Color,
}

#[cfg(feature = "custom-cells")]
impl Cells {
    /// `text`, `heat`, `bars`, or `color`.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "text" => Some(Self::Text),
            "heat" => Some(Self::Heat),
            "bars" => Some(Self::Bars),
            "color" => Some(Self::Color),
            _ => None,
        }
    }

    /// `shape`'s columns, each float column with this style's ramp or bar.
    pub fn columns(self, shape: Shape) -> Vec<TallTableColumn> {
        use seiza_tall_table::{Bar, Ramp};
        shape
            .columns()
            .into_iter()
            .enumerate()
            .map(|(index, column)| match (self, shape.domain(index)) {
                (Self::Heat, Some(_)) => column.fill(Ramp::new(&[
                    |theme| theme.background,
                    |theme| theme.chart_1,
                ])),
                (Self::Bars, Some(domain)) => column.bar(
                    Bar::new(|theme| theme.chart_1)
                        .zero(domain.unit(0.0))
                        .below(|theme| theme.chart_bearish),
                ),
                (Self::Color, Some(_)) => column.text_ramp(Ramp::new(&[
                    |theme| theme.chart_bearish,
                    |theme| theme.foreground,
                    |theme| theme.chart_bullish,
                ])),
                _ => column,
            })
            .collect()
    }
}

/// How long the host's flash fades (`?flash`).
#[cfg(all(feature = "live", feature = "custom-cells"))]
pub const FLASH: Duration = Duration::from_secs(1);

/// `?flash` (`live` with `custom-cells`): `columns` of `shape`, each float
/// column flashing a change through a three-stop ramp: a fall, any other
/// change, a rise.
#[cfg(all(feature = "live", feature = "custom-cells"))]
pub fn with_flash(columns: Vec<TallTableColumn>, shape: Shape) -> Vec<TallTableColumn> {
    use seiza_tall_table::Ramp;
    columns
        .into_iter()
        .enumerate()
        .map(|(index, column)| match shape.range(index) {
            Some(_) => column.flash(
                Ramp::new(&[
                    |theme| theme.chart_bearish,
                    |theme| theme.warning,
                    |theme| theme.chart_bullish,
                ]),
                FLASH,
            ),
            None => column,
        })
        .collect()
}

/// The rows' versions (`live`): rows not in it are at 0.
#[cfg(feature = "live")]
pub type Versions = HashMap<u64, u32>;

/// What a float of `row` is hashed from: the row, with its version mixed in
/// (`live`).
#[cfg(feature = "live")]
fn versioned(row: u64, versions: &Versions) -> u64 {
    versions
        .get(&row)
        .map_or(row, |version| row ^ (u64::from(*version) << 32))
}

impl MemoryPage {
    pub fn new(
        shape: Shape,
        rows: Range<u64>,
        #[cfg(feature = "live")] versions: &Versions,
        #[cfg(feature = "sort")] order: Option<&[u32]>,
    ) -> Self {
        #[cfg(all(feature = "format", feature = "sort"))]
        let threes = rows
            .clone()
            .map(|position| at_position(order, position).is_multiple_of(4))
            .collect();
        #[cfg(all(feature = "format", not(feature = "sort")))]
        let threes = rows.clone().map(|row| row.is_multiple_of(4)).collect();
        #[cfg_attr(not(feature = "format"), expect(unused_mut))]
        let mut page = Self::read(
            shape,
            rows,
            #[cfg(feature = "live")]
            versions,
            #[cfg(feature = "sort")]
            order,
        );
        #[cfg(feature = "format")]
        {
            page.threes = threes;
        }
        page
    }

    /// `shape`'s every `stride`-th row (`stride` > 1), from row `rows.start
    /// × stride` (positions of the order, with `sort`): a page of a
    /// replaced source (`replace_rows`, the scripts' `__tallTableReplace`).
    pub fn strided(
        shape: Shape,
        rows: Range<u64>,
        stride: u64,
        #[cfg(feature = "live")] versions: &Versions,
        #[cfg(feature = "sort")] order: Option<&[u32]>,
    ) -> Self {
        let rows = rows.map(move |row| row * stride);
        #[cfg(feature = "sort")]
        let rows = rows.map(move |position| at_position(order, position));
        #[cfg(not(feature = "live"))]
        let key = |row: u64| row;
        #[cfg(feature = "live")]
        let key = |row: u64| versioned(row, versions);
        #[cfg_attr(not(feature = "format"), expect(unused_mut))]
        let mut page = Self::of(shape, rows.clone(), key);
        #[cfg(feature = "format")]
        {
            page.threes = rows.map(|row| row.is_multiple_of(4)).collect();
        }
        page
    }

    /// `shape`'s rows `rows` (positions of the order, with `sort`).
    #[inline(always)]
    fn read(
        shape: Shape,
        rows: Range<u64>,
        #[cfg(feature = "live")] versions: &Versions,
        #[cfg(feature = "sort")] order: Option<&[u32]>,
    ) -> Self {
        // Sorted: the rows at the order's positions `rows`.
        #[cfg(feature = "sort")]
        if let Some(order) = order {
            #[cfg(not(feature = "live"))]
            let key = |row: u64| row;
            #[cfg(feature = "live")]
            let key = |row: u64| versioned(row, versions);
            let rows = rows.map(|position| at_position(Some(order), position));
            return Self::of(shape, rows, key);
        }
        #[cfg(not(feature = "live"))]
        let key = |row: u64| row;
        // Each row's key once a page, not once a cell.
        #[cfg(feature = "live")]
        let keys: Vec<u64> = rows.clone().map(|row| versioned(row, versions)).collect();
        #[cfg(feature = "live")]
        let start = rows.start;
        #[cfg(feature = "live")]
        let key = |row: u64| keys[(row - start) as usize];
        Self::of(shape, rows, key)
    }

    /// `shape`'s columns over `rows`, each row's floats hashed from
    /// `key(row)`.
    #[inline(always)]
    fn of(
        shape: Shape,
        rows: impl Iterator<Item = u64> + Clone,
        key: impl Fn(u64) -> u64 + Copy,
    ) -> Self {
        Self {
            columns: (0..shape.column_count())
                .map(|column| shape_column(shape, column, rows.clone(), key))
                .collect(),
            #[cfg(feature = "custom-cells")]
            paint: None,
            #[cfg(feature = "format")]
            threes: Vec::new(),
            #[cfg(feature = "popover")]
            long: None,
        }
    }
}

/// `shape`'s `column` over `rows` (in order, or with `sort` in a column's
/// order), each row's floats hashed from `key(row)`.
fn shape_column(
    shape: Shape,
    column: usize,
    rows: impl Iterator<Item = u64> + Clone,
    key: impl Fn(u64) -> u64,
) -> Values {
    match shape {
        Shape::Narrow => narrow_column(column, rows, key),
        Shape::Wide => {
            let scale = wide_scale(column);
            Values::Float(
                rows.map(|row| (unit(key(row), column) - 0.5) * 2.0 * scale)
                    .collect(),
            )
        }
    }
}

/// The narrow shape's `column` over `rows`, in the ranges the asteroids'
/// columns hold (`diameter` and `albedo` mostly NULL, as there). A float is
/// hashed from `key(row)`.
fn narrow_column(
    column: usize,
    rows: impl Iterator<Item = u64> + Clone,
    key: impl Fn(u64) -> u64,
) -> Values {
    let floats = |value: fn(u64, f64) -> f64| {
        Values::Float(
            rows.clone()
                .map(|row| value(row, unit(key(row), column)))
                .collect(),
        )
    };
    // `diameter` and `albedo` are NULL in the same rows, most of them.
    let measured = |row: u64| hash(row, 6) % 100 < 15;
    match column {
        0 => Values::Integer(rows.map(|row| 20_000_001 + row as i64).collect()),
        1 => Values::Text(
            rows.map(|row| {
                let h = hash(row, column);
                let mut name = String::with_capacity(28);
                let letter = |shift: u32| char::from(b'A' + ((h >> shift) % 26) as u8);
                let _ = write!(
                    name,
                    "{:>7} S{:05} ({} {}{}{})",
                    row + 1,
                    h % 100_000,
                    1801 + (h >> 20) % 225,
                    letter(30),
                    letter(35),
                    (h >> 40) % 100,
                );
                name
            })
            .collect(),
        ),
        2 => Values::Text(
            rows.map(|row| {
                CLASSES[(hash(row, column) % CLASSES.len() as u64) as usize].to_string()
            })
            .collect(),
        ),
        3 => Values::Boolean(
            rows.map(|row| hash(row, column).is_multiple_of(20))
                .collect(),
        ),
        4 => Values::Boolean(
            rows.map(|row| hash(row, column).is_multiple_of(200))
                .collect(),
        ),
        5 => floats(|_, u| 10.0 + u * 12.0),
        6 => Values::Float(
            rows.map(|row| {
                if measured(row) {
                    unit(key(row), column).powi(3) * 100.0
                } else {
                    f64::NAN
                }
            })
            .collect(),
        ),
        7 => Values::Float(
            rows.map(|row| {
                if measured(row) {
                    unit(key(row), column) * 0.5
                } else {
                    f64::NAN
                }
            })
            .collect(),
        ),
        8 => floats(|_, u| 1.5 + u * 3.5),
        9 => floats(|_, u| u * 0.4),
        // 1900-01-01 (-25567) on.
        _ => Values::Date(
            rows.map(|row| -25_567 + (hash(row, column) % 45_000) as i32)
                .collect(),
        ),
    }
}

/// `days` since 1970-01-01 as `YYYY-MM-DD` (Howard Hinnant's
/// `civil_from_days`), as DuckDB writes a `DATE`.
fn date_text(days: i32) -> String {
    let z = i64::from(days) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

impl TallTablePage for MemoryPage {
    fn value(&self, row: usize, column: usize) -> Option<CellValue<'_>> {
        // The long text's column, the third (`popover`): the shape's from
        // it on one place on.
        #[cfg(feature = "popover")]
        let column = match (&self.long, column.cmp(&LONG_AT)) {
            (Some(long), std::cmp::Ordering::Equal) => {
                return Some(CellValue::Text(Cow::Borrowed(long)));
            }
            (Some(_), std::cmp::Ordering::Greater) => column - 1,
            _ => column,
        };
        Some(match self.columns.get(column)? {
            Values::Float(values) => {
                let value = *values.get(row)?;
                if value.is_nan() {
                    CellValue::Null
                } else {
                    CellValue::Float(value)
                }
            }
            Values::Integer(values) => CellValue::Text(Cow::Owned(values.get(row)?.to_string())),
            Values::Boolean(values) => CellValue::Text(Cow::Owned(values.get(row)?.to_string())),
            Values::Date(values) => CellValue::Text(Cow::Owned(date_text(*values.get(row)?))),
            Values::Text(values) => CellValue::Text(Cow::Borrowed(values.get(row)?)),
        })
    }

    /// 3 decimals on every fourth row of the source, so the hook is used
    /// (`format`); the column's 2 elsewhere.
    #[cfg(feature = "format")]
    fn decimals(&self, row: usize, _: usize) -> Option<u8> {
        self.threes.get(row).copied().unwrap_or(false).then_some(3)
    }

    /// Each float value through its column's range, as the style says.
    #[cfg(feature = "custom-cells")]
    fn paint(&self, row: usize, column: usize) -> seiza_tall_table::CellPaint {
        let mut paint = seiza_tall_table::CellPaint::default();
        let Some((cells, shape)) = self.paint else {
            return paint;
        };
        // The long text's column (`popover`), as `value` reads it: under
        // `heat` its cells filled by their row, five steps across the
        // ramp, so a script reads a text over a fill (the popover's faded
        // cue); the shape's columns from it on one place on.
        #[cfg(feature = "popover")]
        let column = match (&self.long, column.cmp(&LONG_AT)) {
            (Some(_), std::cmp::Ordering::Equal) => {
                if cells == Cells::Heat {
                    paint.fill = Some((row % LONG_FILLS) as f32 / (LONG_FILLS - 1) as f32);
                }
                return paint;
            }
            (Some(_), std::cmp::Ordering::Greater) => column - 1,
            _ => column,
        };
        let (Some(domain), Some(Values::Float(values))) =
            (shape.domain(column), self.columns.get(column))
        else {
            return paint;
        };
        let Some(value) = values.get(row).filter(|value| !value.is_nan()) else {
            return paint;
        };
        let at = Some(domain.unit(*value));
        match cells {
            Cells::Text => {}
            Cells::Heat => paint.fill = at,
            Cells::Bars => paint.bar = at,
            Cells::Color => paint.text = at,
        }
        paint
    }

    fn heap_bytes(&self) -> usize {
        self.columns
            .iter()
            .map(|values| match values {
                Values::Float(values) => values.capacity() * size_of::<f64>(),
                Values::Integer(values) => values.capacity() * size_of::<i64>(),
                Values::Boolean(values) => values.capacity(),
                Values::Date(values) => values.capacity() * size_of::<i32>(),
                Values::Text(values) => {
                    values.capacity() * size_of::<String>()
                        + values.iter().map(String::capacity).sum::<usize>()
                }
            })
            .sum::<usize>()
            + self.decimals_bytes()
    }
}

impl MemoryPage {
    /// The bytes the rows' decimals take (`format`).
    #[inline(always)]
    fn decimals_bytes(&self) -> usize {
        #[cfg(feature = "format")]
        return self.threes.capacity();
        #[cfg(not(feature = "format"))]
        0
    }
}

/// The table's delegate: each read resolves with its page as soon as it's
/// polled (a first read on GPUI's next turn, from its task; with `live`, a
/// re-read in the turn that asked), or after `delay`. A read cancelled before then resolves with
/// [`PageError::Cancelled`] and makes no page, so the pages the table drops
/// in a fling cost nothing.
pub struct MemoryRows {
    shape: Shape,
    delay: Option<Duration>,
    #[cfg(feature = "custom-cells")]
    cells: Cells,
    next_request: u32,
    /// The reads not yet resolved or cancelled.
    pending: Rc<RefCell<HashSet<u32>>>,
    /// Each row's version (`live`), read when a page is materialized.
    #[cfg(feature = "live")]
    versions: Rc<RefCell<Versions>>,
    /// The reads it was sent and those cancelled before they resolved
    /// (`follow`, `copy`, `sort`).
    #[cfg(any(feature = "follow", feature = "copy", feature = "sort"))]
    reads: Rc<Reads>,
    /// The last sorted column's orders (`sort`), by whether each is
    /// descending: computed at the column's first sort in that direction,
    /// kept until another column is sorted. Each is 4 bytes a row (6.3 MB
    /// of the shape's rows), in a heap that never shrinks: every column's
    /// kept, a sort across the wide shape would pass wasm32's 4 GiB.
    #[cfg(feature = "sort")]
    orders: HashMap<(usize, bool), Rc<[u32]>>,
    /// The order reads answer in now (`sort`; `None`: the rows' own). A read
    /// keeps the order it was sent in.
    #[cfg(feature = "sort")]
    sorted: Rc<RefCell<Option<Rc<[u32]>>>>,
    /// Reads answer every `stride`-th row of the rows (of the order, with
    /// `sort`): 1, all of them, until a script replaces the rows
    /// ([`MemoryRows::set_stride`]).
    stride: Rc<Cell<u64>>,
    /// The rows of every read sent since a script gave the table new
    /// paging (`__tallTableReplace` with a page size), none kept before:
    /// what the smoke check reads of the new size
    /// ([`MemoryRows::record_reads`]).
    recorded: Rc<RefCell<Option<Vec<Range<u64>>>>>,
    /// The rows the table holds (`find`): what a find searches, kept by
    /// the host as it changes them ([`MemoryRows::hold`]).
    #[cfg(feature = "find")]
    held: Rc<Cell<u64>>,
    /// The finds not yet answered or cancelled (`find`): apart from the
    /// reads, so a cancelled find isn't counted as a drained read.
    #[cfg(feature = "find")]
    finding: Rc<RefCell<HashSet<u32>>>,
    /// The long text every page answers in the column at [`LONG_AT`]
    /// (`popover`, [`MemoryRows::with_long`]).
    #[cfg(feature = "popover")]
    long: Option<Rc<str>>,
}

/// Where the long text's column goes (`popover`): third, after the
/// narrow shape's `full_name`, so it's in view at open; the shape's
/// columns from there on move one place on.
#[cfg(feature = "popover")]
pub const LONG_AT: usize = 2;

/// The steps of the ramp the long text's cells are filled through, a row
/// each in turn (`popover` with `custom-cells`, `?cells=heat`).
#[cfg(all(feature = "popover", feature = "custom-cells"))]
const LONG_FILLS: usize = 5;

/// The cells a find tests in a window (`find`), before it yields to the
/// frames and the page reads and checks for a cancel: 16,384, about 7 ms of
/// the wide shape's floats in Chromium (~0.41 µs a cell of script time,
/// measured 2026-11-19 in `perf/results/`), so a scan holds no frame back
/// long (32 rows of the wide shape, 1,489 of the narrow).
#[cfg(feature = "find")]
pub const FIND_WINDOW: usize = 1 << 14;

/// The least wait between two windows (`find`): GPUI's web timer answers a
/// zero-length wait without yielding, so a scan with none ran whole in one
/// task, frames and cancels held until it ended.
#[cfg(feature = "find")]
const FIND_YIELD: Duration = Duration::from_millis(1);

/// What a [`MemoryRows`] was asked (`follow`, `copy`, `sort`): with
/// `follow` or `copy`, each count published on its global as it changes
/// (wasm), for the scripts; with `sort` alone, read through a hook
/// ([`MemoryRows::drained_reads`]), so a perf run's reads cost the page no
/// call into JS the base's don't.
#[cfg(any(feature = "follow", feature = "copy", feature = "sort"))]
#[derive(Debug, Default)]
pub struct Reads {
    sent: Cell<u64>,
    drained: Cell<u64>,
}

/// The reads sent so far, and those cancelled in flight ([`Reads`]).
#[cfg(any(feature = "follow", feature = "copy", feature = "sort"))]
pub const READS_SENT_GLOBAL: &str = "__tallTableReadsSent";
#[cfg(any(feature = "follow", feature = "copy", feature = "sort"))]
pub const READS_DRAINED_GLOBAL: &str = "__tallTableReadsDrained";

#[cfg(any(feature = "follow", feature = "copy", feature = "sort"))]
impl Reads {
    fn count(counter: &Cell<u64>, global: &str) {
        counter.set(counter.get() + 1);
        #[cfg(all(any(feature = "follow", feature = "copy"), target_family = "wasm"))]
        tall_table_bridge::js::set_global(global, &(counter.get() as f64).into());
        #[cfg(not(all(any(feature = "follow", feature = "copy"), target_family = "wasm")))]
        let _ = global;
    }

    /// Reads sent so far.
    pub fn sent(&self) -> u64 {
        self.sent.get()
    }

    /// Reads cancelled while still in flight: the table counts them as
    /// draining until they resolve.
    pub fn drained(&self) -> u64 {
        self.drained.get()
    }
}

impl MemoryRows {
    pub fn new(shape: Shape, delay: Option<Duration>) -> Self {
        Self {
            shape,
            delay,
            #[cfg(feature = "custom-cells")]
            cells: Cells::Text,
            next_request: 0,
            pending: Rc::default(),
            #[cfg(feature = "live")]
            versions: Rc::default(),
            #[cfg(any(feature = "follow", feature = "copy", feature = "sort"))]
            reads: Rc::default(),
            #[cfg(feature = "sort")]
            orders: HashMap::new(),
            #[cfg(feature = "sort")]
            sorted: Rc::default(),
            stride: Rc::new(Cell::new(1)),
            recorded: Rc::default(),
            #[cfg(feature = "find")]
            held: Rc::new(Cell::new(shape.rows())),
            #[cfg(feature = "find")]
            finding: Rc::default(),
            #[cfg(feature = "popover")]
            long: None,
        }
    }

    /// Every row's value in a column at [`LONG_AT`] a text of `chars`
    /// characters (`popover`): words of a few letters, a line break every
    /// 40 words, so the popover wraps it as prose and lines.
    #[cfg(feature = "popover")]
    pub fn with_long(self, chars: usize) -> Self {
        let mut text = String::with_capacity(chars + 16);
        let mut word = 0u64;
        while text.len() < chars {
            word += 1;
            let letters = 2 + (hash(word, 0) % 8) as usize;
            text.extend((0..letters).map(|at| char::from(b'a' + (hash(word, at + 1) % 26) as u8)));
            text.push(if word.is_multiple_of(40) { '\n' } else { ' ' });
        }
        text.truncate(chars);
        Self {
            long: Some(text.into()),
            ..self
        }
    }

    /// The table holds `rows` rows now (`find`): a find searches them.
    #[cfg(feature = "find")]
    pub fn hold(&self, rows: u64) {
        self.held.set(rows);
    }

    /// Answers every `stride`-th row (at least 1) from now on: a new source
    /// of `rows.div_ceil(stride)` rows of `rows`, which the host swaps in
    /// with `replace_rows` in the same update. Reads out keep the stride
    /// they were sent with; the table drops them.
    pub fn set_stride(&mut self, stride: u64) {
        self.stride.set(stride.max(1));
    }

    /// Keeps the rows of every read sent from now on, those kept before
    /// dropped: a script gave the table new paging. Never called in a perf
    /// run, so its reads keep nothing.
    pub fn record_reads(&self) {
        *self.recorded.borrow_mut() = Some(Vec::new());
    }

    /// The rows of the reads sent since [`MemoryRows::record_reads`], each
    /// its start and end, in order, read when it's called (a script's hook).
    pub fn recorded_reads(&self) -> impl Fn() -> Vec<u64> + 'static {
        let recorded = self.recorded.clone();
        move || {
            recorded
                .borrow()
                .iter()
                .flatten()
                .flat_map(|rows| [rows.start, rows.end])
                .collect()
        }
    }

    /// The stride in effect ([`MemoryRows::set_stride`]).
    pub fn stride(&self) -> u64 {
        self.stride.get()
    }

    /// Its read counts (`follow`, `copy`, `sort`).
    #[cfg(any(feature = "follow", feature = "copy", feature = "sort"))]
    pub fn reads(&self) -> &Reads {
        &self.reads
    }

    /// Reads each value's exact text (`copy`, `sort`, `reorder`), as a read
    /// now would answer it: `None` for NULL. What a script compares a
    /// copy's paste, or a sort's or a move's drawn cells, with.
    #[cfg(any(
        feature = "copy",
        feature = "sort",
        feature = "reorder",
        feature = "find"
    ))]
    pub fn exact(&self) -> impl Fn(u64, usize) -> Option<String> + 'static {
        let shape = self.shape;
        #[cfg(feature = "live")]
        let versions = self.versions.clone();
        #[cfg(feature = "sort")]
        let sorted = self.sorted.clone();
        let stride = self.stride.clone();
        move |row, column| {
            let row = row * stride.get();
            // The row at that position of the order now (`sort`).
            #[cfg(feature = "sort")]
            let row = at_position(sorted.borrow().as_deref(), row);
            #[cfg(not(feature = "live"))]
            let key = row;
            #[cfg(feature = "live")]
            let key = versioned(row, &versions.borrow());
            // The asked column alone: a page of one row and one column.
            let page = MemoryPage {
                columns: vec![shape_column(shape, column, row..row + 1, |_| key)],
                #[cfg(feature = "custom-cells")]
                paint: None,
                #[cfg(feature = "format")]
                threes: Vec::new(),
                #[cfg(feature = "popover")]
                long: None,
            };
            match page.value(0, 0)? {
                CellValue::Null => None,
                value => Some(value.to_string()),
            }
        }
    }

    /// The reads cancelled in flight so far, as they change (`sort`): what a
    /// script counts a sort's drained reads by.
    #[cfg(feature = "sort")]
    pub fn drained_reads(&self) -> impl Fn() -> u64 + 'static {
        let reads = self.reads.clone();
        move || reads.drained()
    }

    /// The source's own row at each row of the order read now (`sort`):
    /// what a script reads a sort's ties by.
    #[cfg(feature = "sort")]
    pub fn source_row(&self) -> impl Fn(u64) -> u64 + 'static {
        let (sorted, stride) = (self.sorted.clone(), self.stride.clone());
        move |row| at_position(sorted.borrow().as_deref(), row * stride.get())
    }

    /// The table's row `row` changed (`live`): a page read from now on
    /// answers its new floats. With `sort`, `row` is a position in the order
    /// read now, so the row bumped is the one there.
    #[cfg(feature = "live")]
    pub fn bump(&mut self, row: u64) {
        let row = row * self.stride.get();
        #[cfg(feature = "sort")]
        let row = at_position(self.sorted.borrow().as_deref(), row);
        *self.versions.borrow_mut().entry(row).or_default() += 1;
    }

    /// Its pages paint their float columns `cells`' way.
    #[cfg(feature = "custom-cells")]
    pub fn with_cells(self, cells: Cells) -> Self {
        Self { cells, ..self }
    }
}

impl TallTableDelegate for MemoryRows {
    type Page = MemoryPage;
    type Request = u32;

    fn load_page(&mut self, rows: Range<u64>, cx: &mut App) -> (u32, PageLoad<MemoryPage>) {
        let request = self.next_request;
        self.next_request = self.next_request.wrapping_add(1);
        self.pending.borrow_mut().insert(request);
        if let Some(recorded) = self.recorded.borrow_mut().as_mut() {
            recorded.push(rows.clone());
        }
        #[cfg(any(feature = "follow", feature = "copy", feature = "sort"))]
        Reads::count(&self.reads.sent, READS_SENT_GLOBAL);
        let pending = self.pending.clone();
        let shape = self.shape;
        #[cfg(feature = "custom-cells")]
        let cells = self.cells;
        let timer = self
            .delay
            .map(|delay| cx.background_executor().timer(delay));
        #[cfg(feature = "live")]
        let versions = self.versions.clone();
        #[cfg(feature = "sort")]
        let order = self.sorted.borrow().clone();
        let stride = self.stride.get();
        #[cfg(feature = "popover")]
        let long = self.long.clone();
        let load = async move {
            if let Some(timer) = timer {
                timer.await;
            }
            if !pending.borrow_mut().remove(&request) {
                return Err(PageError::Cancelled);
            }
            #[cfg_attr(
                not(any(feature = "custom-cells", feature = "popover")),
                expect(unused_mut)
            )]
            // Unstrided, the page every perf run measures, built as it
            // always was: `strided` only once a script replaced the rows.
            let mut page = if stride == 1 {
                MemoryPage::new(
                    shape,
                    rows,
                    #[cfg(feature = "live")]
                    &versions.borrow(),
                    #[cfg(feature = "sort")]
                    order.as_deref(),
                )
            } else {
                MemoryPage::strided(
                    shape,
                    rows,
                    stride,
                    #[cfg(feature = "live")]
                    &versions.borrow(),
                    #[cfg(feature = "sort")]
                    order.as_deref(),
                )
            };
            #[cfg(feature = "custom-cells")]
            if cells != Cells::Text {
                page.paint = Some((cells, shape));
            }
            #[cfg(feature = "popover")]
            {
                page.long = long;
            }
            Ok(page)
        };
        (request, Box::pin(load))
    }

    /// Finds over the rows the table holds, as a read now would answer
    /// them ([`MemoryRows::exact`]), [`FIND_WINDOW`] cells at a time: each
    /// window after `delay` (`?delay`), or at least [`FIND_YIELD`], so
    /// frames, page reads, and a cancel go between them.
    #[cfg(feature = "find")]
    fn find(
        &mut self,
        query: &seiza_tall_table::FindQuery,
        cx: &mut App,
    ) -> Option<(u32, seiza_tall_table::FindLoad)> {
        let request = self.next_request;
        self.next_request = self.next_request.wrapping_add(1);
        self.finding.borrow_mut().insert(request);
        let (pending, exact, executor) = (
            self.finding.clone(),
            self.exact(),
            cx.background_executor().clone(),
        );
        let (query, rows, delay) = (query.clone(), self.held.get(), self.delay);
        let load = async move {
            let mut cells = query.cells(rows);
            loop {
                executor
                    .timer(delay.unwrap_or_default().max(FIND_YIELD))
                    .await;
                if !pending.borrow().contains(&request) {
                    return Err(PageError::Cancelled);
                }
                for _ in 0..FIND_WINDOW {
                    let Some(cell) = cells.next() else {
                        pending.borrow_mut().remove(&request);
                        return Ok(None);
                    };
                    if exact(cell.row, cell.column).is_some_and(|text| query.matches(&text)) {
                        pending.borrow_mut().remove(&request);
                        return Ok(Some(cell));
                    }
                }
            }
        };
        Some((request, Box::pin(load)))
    }

    /// The read makes no page when it resolves; one already resolved won
    /// the race.
    fn cancel(&mut self, request: u32, _: &mut App) {
        // A find's (`find`): its scan stops at its next window.
        #[cfg(feature = "find")]
        if self.finding.borrow_mut().remove(&request) {
            return;
        }
        #[cfg_attr(
            not(any(feature = "follow", feature = "copy", feature = "sort")),
            expect(unused_variables)
        )]
        let in_flight = self.pending.borrow_mut().remove(&request);
        #[cfg(any(feature = "follow", feature = "copy", feature = "sort"))]
        if in_flight {
            Reads::count(&self.reads.drained, READS_DRAINED_GLOBAL);
        }
    }

    /// Reads in `sort`'s order from now on: the column's order computed at
    /// its first sort in that direction (the rows' values as they are then),
    /// on the main thread, inside the table's update: the click that asks
    /// waits for it (a script measuring a sort's frames sorts the column
    /// once first). Kept while the column is the last sorted. The order is
    /// the shape's rows' ([`Shape::rows`]): with `follow`, rows appended past
    /// them read in their own order after it, and a table opened with fewer
    /// reads the order's first positions, rows it may not hold yet. Reads
    /// out keep the order they were sent in; the table drops them.
    #[cfg(feature = "sort")]
    fn sort(&mut self, keys: &[Sort], _: &mut App) -> Result<(), SortRefused> {
        // One column's order: a second key would be dropped, not sorted by.
        if keys.len() > 1 {
            return Err(SortRefused::new("These rows sort by one column"));
        }
        let sort = keys.first().copied();
        let order = match sort {
            None => None,
            Some(sort) => {
                if sort.column >= self.shape.column_count() {
                    return Err(SortRefused::new(format!("No column {}", sort.column)));
                }
                let descending = sort.direction == SortDirection::Descending;
                let (shape, rows) = (self.shape, self.shape.rows());
                #[cfg(feature = "live")]
                let versions = self.versions.borrow();
                #[cfg(feature = "live")]
                let key = |row: u64| versioned(row, &versions);
                #[cfg(not(feature = "live"))]
                let key = |row: u64| row;
                self.orders.retain(|(column, _), _| *column == sort.column);
                let order = self
                    .orders
                    .entry((sort.column, descending))
                    .or_insert_with(|| column_order(shape, sort.column, descending, rows, key));
                Some(order.clone())
            }
        };
        *self.sorted.borrow_mut() = order;
        Ok(())
    }
}

/// The row at `position` of `order` (`sort`): itself without one, or past
/// its end (rows appended since it was computed).
#[cfg(feature = "sort")]
fn at_position(order: Option<&[u32]>, position: u64) -> u64 {
    order
        .and_then(|order| order.get(position as usize))
        .map_or(position, |row| u64::from(*row))
}

/// How the source orders a column (`sort`): the table's contract
/// (`TallTableDelegate::sort`) is [`Rules::SOURCE`]; the others are
/// `fixtures/sort.json`'s controls.
#[cfg(feature = "sort")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rules {
    /// NULLs last both ways (else first).
    pub nulls_last: bool,
    /// Descending keeps ties in the rows' order (else it reverses the
    /// ascending order, ties and all).
    pub stable_descending: bool,
}

#[cfg(feature = "sort")]
impl Rules {
    pub const SOURCE: Self = Self {
        nulls_last: true,
        stable_descending: true,
    };
}

/// `rows` rows' positions in order: by `compare` (ascending, or reversed
/// if `descending`), ties in the rows' own order, NULLs (`is_null`) last,
/// as `rules` says. A stable sort, so ties keep their order both ways.
#[cfg(feature = "sort")]
pub fn order(
    rows: u32,
    descending: bool,
    is_null: impl Fn(u32) -> bool,
    compare: impl Fn(u32, u32) -> std::cmp::Ordering,
    rules: Rules,
) -> Vec<u32> {
    use std::cmp::Ordering;
    let reverse = descending && rules.stable_descending;
    let mut order: Vec<u32> = (0..rows).collect();
    order.sort_by(|&a, &b| {
        let nulls = match (is_null(a), is_null(b)) {
            (true, true) => Some(Ordering::Equal),
            (true, false) => Some(Ordering::Greater),
            (false, true) => Some(Ordering::Less),
            (false, false) => None,
        };
        match nulls {
            Some(nulls) if rules.nulls_last => nulls,
            Some(nulls) => nulls.reverse(),
            None if reverse => compare(a, b).reverse(),
            None => compare(a, b),
        }
    });
    if descending && !rules.stable_descending {
        let values = order.iter().filter(|&&row| !is_null(row)).count();
        let start = if rules.nulls_last {
            0
        } else {
            order.len() - values
        };
        order[start..start + values].reverse();
    }
    order
}

/// How many rows [`column_order`] reads a column for at once.
#[cfg(feature = "sort")]
const ORDER_CHUNK: u64 = 4096;

/// `shape`'s `column` over its first `rows` rows in order (`descending`
/// or not), as the source answers it ([`Rules::SOURCE`]): each value
/// compared as its type (a float's NULL is NaN; a boolean false first; a
/// date by its day; text by its bytes, its first 8 in a key and the rest
/// read again only for a tie there), each row's floats hashed from
/// `key(row)`.
#[cfg(feature = "sort")]
fn column_order(
    shape: Shape,
    column: usize,
    descending: bool,
    rows: u64,
    key: impl Fn(u64) -> u64 + Copy,
) -> Rc<[u32]> {
    let count = rows as usize;
    let mut keys = Vec::with_capacity(count);
    let mut nulls = Vec::new();
    let mut long = Vec::new();
    let mut start = 0;
    while start < rows {
        let end = (start + ORDER_CHUNK).min(rows);
        match shape_column(shape, column, start..end, key) {
            Values::Float(values) => {
                nulls.extend(values.iter().map(|value| value.is_nan()));
                keys.extend(values.iter().map(|value| {
                    let bits = value.to_bits();
                    if bits >> 63 == 1 {
                        !bits
                    } else {
                        bits | 1 << 63
                    }
                }));
            }
            Values::Integer(values) => {
                keys.extend(values.iter().map(|value| (*value as u64) ^ (1 << 63)));
            }
            Values::Boolean(values) => keys.extend(values.iter().map(|value| u64::from(*value))),
            Values::Date(values) => {
                keys.extend(
                    values
                        .iter()
                        .map(|day| (i64::from(*day) as u64) ^ (1 << 63)),
                );
            }
            Values::Text(values) => {
                long.extend(values.iter().map(|text| text.len() > 8));
                keys.extend(values.iter().map(|text| {
                    let mut prefix = [0u8; 8];
                    let bytes = &text.as_bytes()[..text.len().min(8)];
                    prefix[..bytes.len()].copy_from_slice(bytes);
                    u64::from_be_bytes(prefix)
                }));
            }
        }
        start = end;
    }
    let text = |row: u32| match shape_column(shape, column, row as u64..row as u64 + 1, key) {
        Values::Text(mut values) => values.pop().unwrap_or_default(),
        _ => String::new(),
    };
    let order = order(
        rows as u32,
        descending,
        |row| nulls.get(row as usize).copied().unwrap_or(false),
        |a, b| {
            let (a, b) = (a as usize, b as usize);
            keys[a].cmp(&keys[b]).then_with(|| {
                if long.get(a).copied().unwrap_or(false) || long.get(b).copied().unwrap_or(false) {
                    text(a as u32).cmp(&text(b as u32))
                } else {
                    std::cmp::Ordering::Equal
                }
            })
        },
        Rules::SOURCE,
    );
    order.into()
}

/// The bare host's footer row (`footer`, `?footer`): the first column's a
/// label, each float column a total of its own (its index's, rounded by
/// its digits), each text column after the first a text too long for its
/// cell, which the table cuts; every other kind `Null`.
#[cfg(feature = "footer")]
pub fn footer_values(columns: &[TallTableColumn]) -> Vec<CellValue<'static>> {
    columns
        .iter()
        .enumerate()
        .map(|(index, column)| match column.kind() {
            _ if index == 0 => CellValue::Text("All rows".into()),
            ColumnKind::Float => CellValue::Float((index as f64 + 1.0) * 12_345.678_9 / 7.0),
            ColumnKind::Text => {
                CellValue::Text("the total of every row, longer than its column".into())
            }
            _ => CellValue::Null,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{MemoryPage, MemoryRows, ROWS, Shape, WIDE_COLUMNS, date_text};

    /// A page at every row's first version.
    fn fresh_page(shape: Shape, rows: std::ops::Range<u64>) -> MemoryPage {
        MemoryPage::new(
            shape,
            rows,
            #[cfg(feature = "live")]
            &Default::default(),
            #[cfg(feature = "sort")]
            None,
        )
    }
    use gpui_kit::TestAppContext;
    use seiza_tall_table::{CellValue, PageError, TallTableDelegate, TallTablePage};

    /// The footer's values (`footer`): a value a column, the label first,
    /// each float column a number, each later text one longer than its
    /// cell, the rest `NULL`.
    #[cfg(feature = "footer")]
    #[test]
    fn the_footer_has_a_value_a_column() {
        use seiza_tall_table::ColumnKind;
        for shape in [Shape::Narrow, Shape::Wide] {
            let columns = shape.columns();
            let values = super::footer_values(&columns);
            assert_eq!(values.len(), columns.len());
            assert_eq!(values[0], CellValue::Text("All rows".into()));
            for (column, value) in columns.iter().zip(&values).skip(1) {
                match column.kind() {
                    ColumnKind::Float => assert!(matches!(value, CellValue::Float(_))),
                    ColumnKind::Text => {
                        assert!(matches!(value, CellValue::Text(text) if text.len() > 40))
                    }
                    _ => assert_eq!(*value, CellValue::Null),
                }
            }
        }
    }

    #[cfg(feature = "copy")]
    #[test]
    fn exact_answers_as_a_page_does() {
        for shape in [Shape::Narrow, Shape::Wide] {
            let exact = MemoryRows::new(shape, None).exact();
            let page = fresh_page(shape, 2000..2010);
            for row in 0..10 {
                for column in [0, 1, 3, 7, 10] {
                    let want = page.value(row, column).and_then(|value| match value {
                        CellValue::Null => None,
                        value => Some(value.to_string()),
                    });
                    assert_eq!(
                        exact(2000 + row as u64, column),
                        want,
                        "{shape:?} {row} {column}"
                    );
                }
            }
        }
    }

    /// Every float column formatted (2 decimals, a `+`, grouped), the
    /// narrow shape's `spkid` grouped, its `first_obs` at Month, and every
    /// other column not; every
    /// fourth row of the source answers 3 decimals, from wherever its page
    /// starts.
    #[cfg(feature = "format")]
    #[test]
    fn the_format_and_the_pages_decimals() {
        use seiza_tall_table::{ColumnKind, NumberFormat, Sign};
        let float = NumberFormat::new()
            .decimals(2)
            .sign(Sign::Always)
            .grouping(true);
        let grouped = NumberFormat::new().grouping(true);
        for shape in [Shape::Narrow, Shape::Wide] {
            let mut floats = 0;
            for column in super::with_format(shape.columns()) {
                let want = match column.kind() {
                    ColumnKind::Float => {
                        floats += 1;
                        Some(&float)
                    }
                    _ if column.name().as_ref() == "spkid" => Some(&grouped),
                    _ => None,
                };
                assert_eq!(column.number_format(), want, "{shape:?} {}", column.name());
            }
            assert!(floats > 0);
            let page = fresh_page(shape, 1022..1030);
            let decimals: Vec<_> = (0..8).map(|row| page.decimals(row, 0)).collect();
            assert_eq!(
                decimals,
                [None, None, Some(3), None, None, None, Some(3), None],
                "{shape:?}: rows 1024 and 1028"
            );
        }
        let narrow = super::with_format(Shape::Narrow.columns());
        assert!(
            narrow
                .iter()
                .any(|column| column.name().as_ref() == "spkid" && column.number_format().is_some())
        );
        // The narrow shape's one date at Month; the wide shape has none.
        let dated = |columns: Vec<seiza_tall_table::TallTableColumn>| -> Vec<_> {
            columns
                .iter()
                .filter_map(|column| Some((column.name().to_string(), column.date_format()?)))
                .collect()
        };
        assert_eq!(
            dated(narrow),
            [("first_obs".to_string(), seiza_tall_table::DateFormat::Month)]
        );
        assert!(dated(super::with_format(Shape::Wide.columns())).is_empty());
    }

    /// Sorted, a row keeps its decimals: they follow its source row, not
    /// its place in the order.
    #[cfg(all(feature = "format", feature = "sort"))]
    #[test]
    fn the_decimals_follow_the_source_row() {
        let order = [1, 4, 0, 8, 3];
        let page = MemoryPage::new(
            Shape::Narrow,
            0..5,
            #[cfg(feature = "live")]
            &Default::default(),
            Some(&order),
        );
        let decimals: Vec<_> = (0..5).map(|row| page.decimals(row, 0)).collect();
        assert_eq!(decimals, [None, Some(3), Some(3), Some(3), None]);
    }

    #[test]
    fn shapes() {
        assert_eq!(Shape::Narrow.columns().len(), 11);
        assert_eq!(Shape::Wide.columns().len(), WIDE_COLUMNS);
        assert_eq!(Shape::Wide.columns()[499].name().as_ref(), "c500");
        assert_eq!(Shape::from_name("wide"), Some(Shape::Wide));
        assert_eq!(Shape::from_name("tall"), None);
        assert_eq!(Shape::Narrow.rows(), ROWS);
    }

    #[test]
    fn values_are_a_function_of_row_and_column() {
        for shape in [Shape::Narrow, Shape::Wide] {
            let page = fresh_page(shape, 1024..2048);
            let again = fresh_page(shape, 1000..2048);
            for column in 0..shape.columns().len() {
                assert_eq!(page.value(5, column), again.value(29, column));
            }
            assert_eq!(page.value(1024, 0), None, "past the page's end");
        }
    }

    #[test]
    fn narrow_values() {
        let page = fresh_page(Shape::Narrow, 0..1024);
        assert_eq!(page.value(0, 0), Some(CellValue::Text("20000001".into())));
        assert!(
            matches!(page.value(0, 3), Some(CellValue::Text(text)) if text == "true" || text == "false")
        );
        let nulls = (0..1024)
            .filter(|row| page.value(*row, 6) == Some(CellValue::Null))
            .count();
        assert!(
            (800..940).contains(&nulls),
            "{nulls} NULL diameters of 1024"
        );
        for row in 0..1024 {
            assert_eq!(
                page.value(row, 6) == Some(CellValue::Null),
                page.value(row, 7) == Some(CellValue::Null)
            );
        }
        assert!(page.heap_bytes() > 1024 * 8 * 6);
    }

    #[test]
    fn dates() {
        assert_eq!(date_text(0), "1970-01-01");
        assert_eq!(date_text(-25_567), "1900-01-01");
        assert_eq!(date_text(19_723), "2024-01-01");
        assert_eq!(date_text(19_782), "2024-02-29");
    }

    #[cfg(feature = "custom-cells")]
    #[test]
    fn paint_maps_each_float_through_its_range() {
        use super::Cells;
        for shape in [Shape::Narrow, Shape::Wide] {
            for cells in [Cells::Heat, Cells::Bars, Cells::Color] {
                let mut page = fresh_page(shape, 0..1024);
                page.paint = Some((cells, shape));
                let columns = cells.columns(shape);
                let mut painted = 0;
                for column in 0..columns.len() {
                    for row in 0..1024 {
                        let paint = page.paint(row, column);
                        let at = match cells {
                            Cells::Heat => paint.fill,
                            Cells::Bars => paint.bar,
                            _ => paint.text,
                        };
                        if let Some(at) = at {
                            assert!((0.0..=1.0).contains(&at), "{shape:?} {column}: {at}");
                            assert!(shape.range(column).is_some(), "only float columns paint");
                            painted += 1;
                        } else if shape.range(column).is_some() {
                            assert_eq!(page.value(row, column), Some(CellValue::Null));
                        }
                    }
                }
                assert!(
                    painted > 1024,
                    "{shape:?} {cells:?} painted {painted} cells"
                );
            }
        }
        // `text` paints nothing: the control.
        let page = fresh_page(Shape::Wide, 0..1024);
        assert_eq!(page.paint(0, 0), Default::default());
        assert_eq!(Cells::from_name("heat"), Some(Cells::Heat));
        assert_eq!(Cells::from_name("blue"), None);
    }

    /// With a long text's column (`popover`), `heat` fills its cells by
    /// their row and paints each float one place on, as `value` reads it;
    /// no other style paints the long text.
    #[cfg(all(feature = "custom-cells", feature = "popover"))]
    #[test]
    fn heat_fills_the_long_text_and_paints_the_floats_a_place_on() {
        use super::{Cells, LONG_AT, LONG_FILLS};
        let shape = Shape::Wide;
        let plain = {
            let mut page = fresh_page(shape, 0..64);
            page.paint = Some((Cells::Heat, shape));
            page
        };
        let mut long = fresh_page(shape, 0..64);
        long.paint = Some((Cells::Heat, shape));
        long.long = Some("a long text".into());
        let fills: Vec<_> = (0..2 * LONG_FILLS)
            .map(|row| long.paint(row, LONG_AT).fill)
            .collect();
        let steps: Vec<_> = (0..2 * LONG_FILLS)
            .map(|row| Some((row % LONG_FILLS) as f32 / (LONG_FILLS - 1) as f32))
            .collect();
        assert_eq!(fills, steps);
        for row in 0..64 {
            for column in 0..8 {
                let moved = if column < LONG_AT { column } else { column + 1 };
                assert_eq!(long.paint(row, moved), plain.paint(row, column));
            }
        }
        for cells in [Cells::Text, Cells::Bars, Cells::Color] {
            long.paint = Some((cells, shape));
            assert_eq!(long.paint(0, LONG_AT), Default::default(), "{cells:?}");
        }
    }

    /// `fixtures/sort.json`'s orders that `rules` doesn't give: each case's
    /// values compared as the source compares them (numbers as numbers,
    /// text by its bytes, false before true).
    #[cfg(feature = "sort")]
    fn order_mismatches(rules: super::Rules) -> Vec<String> {
        use serde_json::Value;
        let fixture: Value =
            serde_json::from_str(include_str!("../../../fixtures/sort.json")).expect("sort.json");
        let mut mismatches = Vec::new();
        for case in fixture["orders"].as_array().expect("orders") {
            let values = case["values"].as_array().expect("values");
            let compare = |a: u32, b: u32| {
                let (a, b) = (&values[a as usize], &values[b as usize]);
                match (a, b) {
                    (Value::Number(a), Value::Number(b)) => {
                        a.as_f64().unwrap().total_cmp(&b.as_f64().unwrap())
                    }
                    (Value::String(a), Value::String(b)) => a.as_bytes().cmp(b.as_bytes()),
                    (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
                    _ => panic!("a case mixes kinds: {a} and {b}"),
                }
            };
            for (name, descending) in [("ascending", false), ("descending", true)] {
                let order = super::order(
                    values.len() as u32,
                    descending,
                    |row| values[row as usize].is_null(),
                    compare,
                    rules,
                );
                let expected: Vec<u32> = case[name]
                    .as_array()
                    .expect("an order")
                    .iter()
                    .map(|row| row.as_u64().expect("a row") as u32)
                    .collect();
                if order != expected {
                    mismatches.push(format!(
                        "{}: {name} {order:?}, not {expected:?}",
                        case["why"]
                    ));
                }
            }
        }
        mismatches
    }

    #[cfg(feature = "sort")]
    #[test]
    fn sort_fixture_orders() {
        let mismatches = order_mismatches(super::Rules::SOURCE);
        assert!(mismatches.is_empty(), "{mismatches:#?}");
    }

    #[cfg(feature = "sort")]
    #[test]
    fn sort_order_controls_fail() {
        use super::Rules;
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/sort.json")).expect("sort.json");
        for control in fixture["order_controls"]
            .as_array()
            .expect("order_controls")
        {
            let rules = match control.as_str() {
                Some("nulls-first") => Rules {
                    nulls_last: false,
                    ..Rules::SOURCE
                },
                Some("ties-reversed") => Rules {
                    stable_descending: false,
                    ..Rules::SOURCE
                },
                other => panic!("unknown order control {other:?}"),
            };
            assert!(
                !order_mismatches(rules).is_empty(),
                "{control} passed the sort fixture's orders"
            );
        }
    }

    /// Each kind of the narrow shape's columns, its first rows in order: a
    /// value never before the one above it, ties by row, NULLs last.
    #[cfg(feature = "sort")]
    #[test]
    fn a_columns_order_is_its_values_order() {
        use std::cmp::Ordering;
        let rows = 20_000;
        let page = fresh_page(Shape::Narrow, 0..rows);
        for column in 0..11 {
            for descending in [false, true] {
                let order = super::column_order(Shape::Narrow, column, descending, rows, |row| row);
                assert_eq!(order.len(), rows as usize);
                let value = |row: u32| page.value(row as usize, column).expect("a value");
                for pair in order.windows(2) {
                    let (a, b) = (value(pair[0]), value(pair[1]));
                    let compared = match (&a, &b) {
                        (CellValue::Null, CellValue::Null) => Ordering::Equal,
                        (_, CellValue::Null) => Ordering::Less,
                        (CellValue::Null, _) => Ordering::Greater,
                        (CellValue::Float(a), CellValue::Float(b)) => a.total_cmp(b),
                        // Integers as numbers; the rest's text orders as they do.
                        (CellValue::Text(a), CellValue::Text(b)) if column == 0 => {
                            a.parse::<i64>().unwrap().cmp(&b.parse::<i64>().unwrap())
                        }
                        (CellValue::Text(a), CellValue::Text(b)) => a.as_bytes().cmp(b.as_bytes()),
                        _ => panic!("column {column}: {a:?}, {b:?}"),
                    };
                    let compared = match (&a, &b, descending) {
                        (CellValue::Null, _, _) | (_, CellValue::Null, _) | (_, _, false) => {
                            compared
                        }
                        (_, _, true) => compared.reverse(),
                    };
                    assert_ne!(compared, Ordering::Greater, "column {column}, {pair:?}");
                    if compared == Ordering::Equal {
                        assert!(pair[0] < pair[1], "column {column}: a tie out of row order");
                    }
                }
            }
        }
    }

    /// A sorted read answers the rows at its positions of the order; a read
    /// sent before the sort, the order it was sent in.
    #[cfg(feature = "sort")]
    #[gpui_kit::test]
    fn a_sorted_read_answers_in_the_order(cx: &mut TestAppContext) {
        use seiza_tall_table::{Sort, SortDirection};
        let mut rows = MemoryRows::new(Shape::Narrow, None);
        let (_, before) = cx.update(|cx| rows.load_page(0..1024, cx));
        let sort = Sort::new(5, SortDirection::Ascending);
        cx.update(|cx| rows.sort(&[sort], cx)).expect("sorted");
        let (_, sorted) = cx.update(|cx| rows.load_page(0..1024, cx));
        let (before, sorted) = (
            futures::executor::block_on(before).expect("a page"),
            futures::executor::block_on(sorted).expect("a page"),
        );
        let float = |page: &MemoryPage, row| match page.value(row, 5) {
            Some(CellValue::Float(value)) => value,
            other => panic!("{other:?}"),
        };
        // `H` runs 10 to 22: the top of the ascending order is near 10.
        assert!(float(&sorted, 0) < 10.001, "{}", float(&sorted, 0));
        for row in 1..1024 {
            assert!(float(&sorted, row - 1) <= float(&sorted, row));
        }
        assert_eq!(before.value(0, 0), Some(CellValue::Text("20000001".into())));
        // Back to the rows' own order.
        cx.update(|cx| rows.sort(&[], cx)).expect("unsorted");
        let (_, own) = cx.update(|cx| rows.load_page(0..1024, cx));
        let own = futures::executor::block_on(own).expect("a page");
        assert_eq!(own.value(0, 0), before.value(0, 0));
        // A column past the end is refused.
        let past = Sort::new(11, SortDirection::Ascending);
        assert!(cx.update(|cx| rows.sort(&[past], cx)).is_err());
        // Two keys are refused, never sorted by the first alone.
        let two = [sort, Sort::new(4, SortDirection::Ascending)];
        assert!(cx.update(|cx| rows.sort(&two, cx)).is_err());
    }

    /// Under a sort, a bump names a position in the order: the row read
    /// there changes, and the row at that index in the rows' own order
    /// doesn't.
    #[cfg(all(feature = "sort", feature = "live"))]
    #[gpui_kit::test]
    fn a_bump_under_a_sort_changes_the_row_at_its_position(cx: &mut TestAppContext) {
        use seiza_tall_table::{Sort, SortDirection};
        let mut rows = MemoryRows::new(Shape::Narrow, None);
        let read = |rows: &mut MemoryRows, cx: &mut TestAppContext| {
            let (_, load) = cx.update(|cx| rows.load_page(0..1024, cx));
            futures::executor::block_on(load).expect("a page")
        };
        let sort = Sort::new(5, SortDirection::Descending);
        cx.update(|cx| rows.sort(&[sort], cx)).expect("sorted");
        let before = read(&mut rows, cx);
        rows.bump(0);
        let after = read(&mut rows, cx);
        assert_ne!(before.value(0, 5), after.value(0, 5), "position 0's float");
        // Row 0 of the rows' own order is elsewhere in the order: unchanged.
        cx.update(|cx| rows.sort(&[], cx)).expect("unsorted");
        let own = read(&mut rows, cx);
        assert_eq!(own.value(0, 5), fresh_page(Shape::Narrow, 0..1).value(0, 5));
    }

    #[gpui_kit::test]
    fn a_cancelled_read_makes_no_page(cx: &mut TestAppContext) {
        let mut rows = MemoryRows::new(Shape::Wide, None);
        let (kept, kept_load) = cx.update(|cx| rows.load_page(0..1024, cx));
        let (dropped, dropped_load) = cx.update(|cx| rows.load_page(1024..2048, cx));
        assert_ne!(kept, dropped);
        cx.update(|cx| rows.cancel(dropped, cx));
        let page = futures::executor::block_on(kept_load).expect("the kept read loads");
        assert!(page.value(0, 0).is_some());
        assert_eq!(
            futures::executor::block_on(dropped_load).err(),
            Some(PageError::Cancelled)
        );
        // A cancel after the read resolved changes nothing.
        cx.update(|cx| rows.cancel(kept, cx));
        // Two reads sent, one cancelled in flight (`follow`).
        #[cfg(feature = "follow")]
        assert_eq!((rows.reads().sent(), rows.reads().drained()), (2, 1));
    }

    #[cfg(feature = "live")]
    #[gpui_kit::test]
    fn a_bumped_row_reads_new_floats(cx: &mut TestAppContext) {
        let read = |rows: &mut MemoryRows, cx: &mut TestAppContext| {
            let (_, load) = cx.update(|cx| rows.load_page(0..1024, cx));
            futures::executor::block_on(load).expect("a page")
        };
        let mut rows = MemoryRows::new(Shape::Narrow, None);
        let before = read(&mut rows, cx);
        // A NULL row and a measured one, so both cases are seen.
        let (null_row, measured_row) = (
            (0..1024).find(|row| before.value(*row, 6) == Some(CellValue::Null)),
            (0..1024).find(|row| before.value(*row, 6) != Some(CellValue::Null)),
        );
        let changed_rows = [null_row.expect("a NULL"), measured_row.expect("a value")];
        for row in changed_rows {
            rows.bump(row as u64);
        }
        let after = read(&mut rows, cx);
        for row in changed_rows {
            for column in 0..11 {
                let float = Shape::Narrow.range(column).is_some();
                let null = before.value(row, column) == Some(CellValue::Null);
                // A float changes, unless NULL; nothing else does.
                let changed = before.value(row, column) != after.value(row, column);
                assert_eq!(changed, float && !null, "row {row}, column {column}");
                assert_eq!(null, after.value(row, column) == Some(CellValue::Null));
            }
        }
        let unchanged = (0..1024).find(|row| !changed_rows.contains(row)).unwrap();
        for column in 0..11 {
            assert_eq!(
                before.value(unchanged, column),
                after.value(unchanged, column)
            );
        }
        // The same versions, the same values: every run reads the same.
        let mut again = MemoryRows::new(Shape::Narrow, None);
        for row in changed_rows {
            again.bump(row as u64);
        }
        let page = read(&mut again, cx);
        assert_eq!(
            page.value(changed_rows[1], 5),
            after.value(changed_rows[1], 5)
        );
    }

    /// The source's find (`find`): the same cell a whole scan finds, in
    /// windows, forward and backward; none for a term with no match; a
    /// cancel between windows answers `Cancelled`.
    #[cfg(feature = "find")]
    #[gpui_kit::test]
    fn finds_in_windows(cx: &mut gpui_kit::TestAppContext) {
        use std::cell::RefCell;
        use std::rc::Rc;

        use gpui_kit::AppContext as _;
        use seiza_tall_table::{FindQuery, FoundCell, PageError, TallTableDelegate as _};

        // Each window after 10 ms: a cancel lands between two.
        let window = std::time::Duration::from_millis(10);
        let rows = cx.new(|_| MemoryRows::new(Shape::Narrow, Some(window)));
        type Answer = Result<Option<FoundCell>, PageError>;
        let ask = |query: FindQuery, cancel: bool, cx: &mut gpui_kit::TestAppContext| {
            let answer: Rc<RefCell<Option<Answer>>> = Rc::default();
            let (request, load) = rows
                .update(cx, |rows, cx| rows.find(&query, cx))
                .expect("a find");
            let landed = answer.clone();
            cx.foreground_executor()
                .spawn(async move { *landed.borrow_mut() = Some(load.await) })
                .detach();
            if cancel {
                // The first window searched, the second not yet.
                cx.executor().advance_clock(window);
                cx.run_until_parked();
                assert!(answer.borrow().is_none());
                rows.update(cx, |rows, cx| rows.cancel(request, cx));
            }
            while answer.borrow().is_none() {
                cx.executor()
                    .advance_clock(std::time::Duration::from_millis(1));
                cx.run_until_parked();
            }
            answer.take().expect("an answer")
        };
        // The same rows' texts, from a source of their own.
        let source = MemoryRows::new(Shape::Narrow, None);
        let exact = source.exact();
        // A text far enough down that the scan takes several windows.
        let (row, column) = (40_000, 1);
        let term = exact(row, column).expect("a name");
        let whole = |query: &FindQuery| {
            query
                .cells(ROWS)
                .find(|cell| exact(cell.row, cell.column).is_some_and(|text| query.matches(&text)))
        };
        let forward = FindQuery::new(term.to_uppercase(), vec![0, 1, 2], None, None, false);
        let found = ask(forward.clone(), false, cx).expect("found");
        assert_eq!(found, whole(&forward));
        assert!(found.is_some_and(|cell| cell.row <= row));
        let backward = FindQuery::new(
            term.clone(),
            vec![2, 1, 0],
            Some(FoundCell::new(ROWS - 1, 0)),
            None,
            true,
        );
        assert_eq!(
            ask(backward.clone(), false, cx).expect("found"),
            whole(&backward)
        );
        let none = FindQuery::new("no such name", vec![1], None, None, false);
        assert_eq!(ask(none, false, cx), Ok(None));
        assert_eq!(ask(forward, true, cx), Err(PageError::Cancelled));
    }
}
