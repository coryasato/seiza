//! The table's state entity: scroll position, page cache, hover and tooltip,
//! and the drawing of its header and body. [`TallTable`](crate::TallTable) wraps it
//! with its focus, keys, and border.

use gpui_kit::base::TooltipPositioner;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Size as KitSize};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::activity::{Activity, ActivityStats};
use crate::cells_text::{CellText, cells_text};
use crate::column::{CellKind, LaidOutColumn, Sizes, TallTableColumn, layout_columns};
use crate::delegate::{CellValue, PageError, TallTableDelegate, TallTablePage as _};
#[cfg(all(feature = "live", feature = "custom-cells"))]
use crate::flash::{self, Flashes};
use crate::format;
use crate::pages::{Direction, PageCache, RowState};
#[cfg(feature = "custom-cells")]
use crate::paint;
use crate::probe::{CellProbe, ColumnProbe, TallTableLayout, TallTableProbe};
use crate::scroll::{self, RowScroll};
#[cfg(feature = "follow")]
use follow::Reach;
pub use replace::ViewAt;

actions!(
    seiza_tall_table,
    [LineUp, LineDown, PageUp, PageDown, ScrollToTop, ScrollToEnd]
);

pub(crate) const CONTEXT: &str = "TallTable";

/// Binds the table's scrolling keys (and with `select`, its selection's).
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", LineUp, Some(CONTEXT)),
        KeyBinding::new("down", LineDown, Some(CONTEXT)),
        KeyBinding::new("pageup", PageUp, Some(CONTEXT)),
        KeyBinding::new("pagedown", PageDown, Some(CONTEXT)),
        KeyBinding::new("space", PageDown, Some(CONTEXT)),
        KeyBinding::new("shift-space", PageUp, Some(CONTEXT)),
        KeyBinding::new("home", ScrollToTop, Some(CONTEXT)),
        KeyBinding::new("end", ScrollToEnd, Some(CONTEXT)),
        KeyBinding::new("cmd-up", ScrollToTop, Some(CONTEXT)),
        KeyBinding::new("cmd-down", ScrollToEnd, Some(CONTEXT)),
    ]);
    // After the base's: at the same depth, the later binding wins.
    #[cfg(feature = "select")]
    select::init(cx);
    #[cfg(feature = "copy")]
    copy::init(cx);
    #[cfg(feature = "reorder")]
    reorder::init(cx);
    // Last: its Escape is seen before `reorder`'s and `select`'s.
    #[cfg(feature = "popover")]
    popover::init(cx);
}

/// How the table pages through its rows: given at
/// [`TallTableState::new`], and again with new rows at
/// [`TallTableState::replace_rows_with`]; [`TallTableState::paging`] reads
/// the last one given.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Paging {
    /// The rows a page holds: what one read asks the delegate for.
    pub page_rows: u64,
    /// Pages kept loaded on each side of the viewport (twice that ahead
    /// while scrolling).
    pub prefetch: u64,
    /// Loaded pages past this many bytes are evicted, least recently used
    /// first.
    pub budget_bytes: usize,
    /// Reads in flight at once, cancelled ones still answering included.
    pub max_in_flight: usize,
    /// How long the rows must rest before prefetch stops leaning ahead.
    pub scroll_settle: std::time::Duration,
    /// How long a dragged scrollbar thumb must rest before its rows load.
    pub drag_settle: std::time::Duration,
}

/// 1024-row pages, 2 pages of prefetch, 64 MiB, 3 reads in flight, a 250 ms
/// scroll settle and an 80 ms drag settle (`docs/DECISIONS.md`, "Table and
/// paging").
impl Default for Paging {
    fn default() -> Self {
        Self {
            page_rows: 1024,
            prefetch: 2,
            budget_bytes: 64 << 20,
            max_in_flight: 3,
            scroll_settle: std::time::Duration::from_millis(250),
            drag_settle: std::time::Duration::from_millis(80),
        }
    }
}

/// How the table records its scrolling for [`TallTableState::stats`]. Without
/// it, nothing is recorded.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct ActivityOptions {
    /// The span [`TallTableState::stats`] covers, in ms.
    pub window_ms: f64,
    /// The clock frames are timed by, in ms (the clock `stats` gets `now` from).
    pub clock: fn() -> f64,
    /// Whether to record this frame: the host's stats are on show. While
    /// it's false, nothing is kept.
    pub is_recording: fn(&App) -> bool,
}

impl ActivityOptions {
    /// Recording over the last `window_ms` on `clock`, while
    /// `is_recording` says so.
    pub fn new(window_ms: f64, clock: fn() -> f64, is_recording: fn(&App) -> bool) -> Self {
        Self {
            window_ms,
            clock,
            is_recording,
        }
    }
}

/// The table's text size (`text_sm`), in rems: drawn at it, and measured at
/// it ([`Glyphs::read`]), so the two can't drift apart.
pub(crate) const TEXT_REMS: f32 = 0.875;

/// The cells' font, and the widest advance of the characters a number is
/// written with, read from the font once (not per value).
#[derive(Debug, Clone, PartialEq)]
struct Glyphs {
    font: Font,
    font_size: Pixels,
    number_px: f32,
    /// The widest of the sort arrows' advances (`sort`).
    #[cfg(feature = "sort")]
    arrow_px: f32,
    /// Each character a format writes, its advance (`format`).
    #[cfg(feature = "format")]
    advances: format::Advances,
    /// Each format's suffix the columns had when read, shaped (`format`).
    #[cfg(feature = "format")]
    suffixes: Vec<(SharedString, f32)>,
    /// Each date form's widest text (`DateFormat::widest`), shaped if a
    /// column had it when read (`format`), by `DateFormat::index`.
    #[cfg(feature = "format")]
    dates: [Option<f32>; 7],
}

impl Glyphs {
    /// What the font is read for, before it is: IBM Plex Sans's widest
    /// number character at 14 px is about this.
    const ESTIMATE: f32 = 8.5;

    /// No font size, so the first render reads the font.
    fn estimate() -> Self {
        Self {
            font: font(".SystemUIFont"),
            font_size: px(0.),
            number_px: Self::ESTIMATE,
            #[cfg(feature = "sort")]
            arrow_px: 0.0,
            #[cfg(feature = "format")]
            advances: format::Advances::new([Self::ESTIMATE; 15]),
            #[cfg(feature = "format")]
            suffixes: Vec::new(),
            #[cfg(feature = "format")]
            dates: [None; 7],
        }
    }

    /// The cells' font (at `font_size`, in the theme's family) as `window`
    /// draws it; with `format`, each of `columns`' suffixes shaped.
    fn read(
        font_size: Pixels,
        #[cfg(feature = "format")] columns: &[TallTableColumn],
        window: &Window,
        cx: &App,
    ) -> Self {
        let font = font(cx.theme().font_family.clone());
        let text_system = window.text_system();
        let id = text_system.resolve_font(&font);
        let number_px = "0123456789.-+e"
            .chars()
            .filter_map(|ch| text_system.advance(id, font_size, ch).ok())
            .map(|advance| f32::from(advance.width))
            .fold(0.0, f32::max);
        #[cfg(feature = "format")]
        let advances = format::Advances::new(format::FORMAT_CHARS.map(|ch| {
            text_system
                .advance(id, font_size, ch)
                .map_or(number_px, |advance| f32::from(advance.width))
        }));
        // Each suffix shaped after a digit, less the digit, so its kerning
        // with the number's last digit is in its width: a fitted text is
        // drawn uncut.
        #[cfg(feature = "format")]
        let mut suffixes: Vec<(SharedString, f32)> = Vec::new();
        #[cfg(feature = "format")]
        for column in columns {
            let Some(format) = &column.format else {
                continue;
            };
            if !suffixes.iter().any(|(known, _)| *known == format.suffix) {
                let after = shaped_width(
                    format!("0{}", format.suffix).into(),
                    &font,
                    font_size,
                    window,
                );
                suffixes.push((format.suffix.clone(), after - advances.width("0")));
            }
        }
        // Each date form a column takes, its widest text shaped.
        #[cfg(feature = "format")]
        let mut dates = [None; 7];
        #[cfg(feature = "format")]
        for form in columns.iter().filter_map(TallTableColumn::taken_date) {
            if dates[form.index()].is_none() {
                dates[form.index()] =
                    Some(shaped_width(form.widest().into(), &font, font_size, window));
            }
        }
        Self {
            font,
            font_size,
            number_px: if number_px > 0.0 {
                number_px
            } else {
                Self::ESTIMATE
            },
            #[cfg(feature = "sort")]
            arrow_px: sort::ARROWS
                .into_iter()
                .filter_map(|ch| text_system.advance(id, font_size, ch).ok())
                .map(|advance| f32::from(advance.width))
                .fold(0.0, f32::max),
            #[cfg(feature = "format")]
            advances,
            #[cfg(feature = "format")]
            suffixes,
            #[cfg(feature = "format")]
            dates,
        }
    }

    /// Whether a suffix of `columns` wasn't shaped when these were read
    /// (`format`): `set_columns` then leaves the glyphs to be read again.
    #[cfg(feature = "format")]
    fn lacks_suffix(&self, columns: &[TallTableColumn]) -> bool {
        columns
            .iter()
            .filter_map(|column| Some(&column.format.as_ref()?.suffix))
            .any(|suffix| !self.suffixes.iter().any(|(known, _)| known == suffix))
    }

    /// Whether a date form of `columns` wasn't shaped when these were read
    /// (`format`): as [`Glyphs::lacks_suffix`].
    #[cfg(feature = "format")]
    fn lacks_date(&self, columns: &[TallTableColumn]) -> bool {
        columns
            .iter()
            .filter_map(TallTableColumn::taken_date)
            .any(|form| self.dates[form.index()].is_none())
    }

    /// Each date form's widest text as shaped when read; before then (or
    /// never read for it), at the widest number advance a character
    /// (`format`).
    #[cfg(feature = "format")]
    fn date_px(&self) -> [f32; 7] {
        crate::DateFormat::ALL.map(|form| {
            self.dates[form.index()]
                .unwrap_or(form.widest().chars().count() as f32 * self.number_px)
        })
    }

    /// `suffix` as shaped when read; before then (or never read for it),
    /// at the widest number advance a character.
    #[cfg(feature = "format")]
    fn suffix_px(&self, suffix: &SharedString) -> f32 {
        self.suffixes
            .iter()
            .find(|(known, _)| known == suffix)
            .map_or(
                suffix.chars().count() as f32 * self.number_px,
                |(_, width)| *width,
            )
    }

    /// `columns` laid out by these glyphs at `sizes` (with `sort`, a
    /// sortable header's arrow counted); with `reorder`, in `order`.
    #[inline(always)]
    fn lay_out(
        &self,
        columns: &[TallTableColumn],
        #[cfg(feature = "reorder")] order: &[usize],
        sizes: Sizes,
    ) -> (Vec<LaidOutColumn>, f32) {
        #[cfg_attr(not(feature = "format"), expect(unused_mut))]
        let mut laid_out = layout_columns(
            columns,
            self.number_px,
            #[cfg(feature = "sort")]
            sort::room(self.arrow_px, sizes),
            #[cfg(feature = "format")]
            &self.date_px(),
            sizes,
        );
        // A numeric column's format, its suffix measured (`format`).
        #[cfg(feature = "format")]
        for (column, laid) in columns.iter().zip(laid_out.0.iter_mut()) {
            laid.format = column
                .format
                .as_ref()
                .filter(|_| laid.kind.numeric())
                .map(|format| format::ColumnFormat {
                    format: format.clone(),
                    float: laid.kind == CellKind::Float,
                    suffix_px: self.suffix_px(&format.suffix),
                    #[cfg(test)]
                    control: format::Control::None,
                });
            // A date form its kind takes.
            laid.date = column
                .date
                .and_then(|form| format::ColumnDate::new(form, column.kind()));
        }
        // Each column put at its place (`reorder`).
        #[cfg(feature = "reorder")]
        let laid_out = crate::column::in_order(laid_out.0, order);
        laid_out
    }

    /// A formatted column's loaded cell as it shows (`format`): its
    /// formatted text, if it takes at most the content box less a pixel,
    /// else `None` (the automatic format, [`shown_text`]).
    #[cfg(feature = "format")]
    #[inline(always)]
    fn fit_format<P: crate::TallTablePage>(
        &self,
        column: &LaidOutColumn,
        sizes: Sizes,
        page: &P,
        index: usize,
        column_index: usize,
        value: &CellValue<'_>,
    ) -> Option<String> {
        let format = column.format.as_ref()?;
        let room = column.width - sizes.padding() - 1.0;
        format.fit(
            &self.advances,
            room,
            value,
            page_decimals(column, page, index, column_index),
        )
    }
}

/// A formatted float column's cell's own decimals, from its page
/// (`format`); `None` for any other column, and for the column's.
#[cfg(feature = "format")]
#[inline(always)]
fn page_decimals<P: crate::TallTablePage>(
    column: &LaidOutColumn,
    page: &P,
    index: usize,
    column_index: usize,
) -> Option<u8> {
    (column.kind == CellKind::Float)
        .then(|| page.decimals(index, column_index))
        .flatten()
}

/// `text`'s width in `font` at `font_size`, shaped as GPUI draws it, for
/// `Glyphs::read`, before the state's own (`text_width`) can (`format`).
/// One line: `shape_line` asserts there's no `\n`. Apart from
/// `text_width`, whose base code it would move by bytes.
#[cfg(feature = "format")]
fn shaped_width(text: SharedString, font: &Font, font_size: Pixels, window: &Window) -> f32 {
    let run = TextRun {
        len: text.len(),
        font: font.clone(),
        color: black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    f32::from(
        window
            .text_system()
            .shape_line(text, font_size, &[run], None)
            .width,
    )
}

/// What a header shows of its column's name: one line, a line break as a
/// cell's `¶` ([`cell_text`]); drawn as it is, the name ended at the break.
fn header_text(name: &SharedString) -> SharedString {
    if name.contains(['\n', '\r']) {
        name.replace("\r\n", "¶").replace(['\n', '\r'], "¶").into()
    } else {
        name.clone()
    }
}

/// What a loaded cell shows. It differs from the value's exact text (the
/// tooltip's) when a float is rounded, or when text has line breaks: a cell
/// is one line, so they show as `¶` (U+21B5 `↵` isn't in IBM Plex Sans).
fn cell_text(column: &LaidOutColumn, value: CellValue<'_>) -> String {
    match (column.kind, value) {
        (CellKind::Float, CellValue::Float(value)) => {
            format::fit_float(value, format!("{value:?}"), column.budget)
        }
        (CellKind::Float, CellValue::Float32(value)) => {
            format::fit_float(f64::from(value), format!("{value:?}"), column.budget)
        }
        (_, CellValue::Text(text)) if text.contains(['\n', '\r']) => {
            text.replace("\r\n", "¶").replace(['\n', '\r'], "¶")
        }
        (_, CellValue::Text(text)) => text.into_owned(),
        (_, value) => value.to_string(),
    }
}

/// What a loaded cell shows: a muted `NULL`, or [`cell_text`]. Inlined into
/// the render loop it was split out of (for the cell fixture), so the
/// table's code is the same size as before.
#[inline(always)]
fn shown_text(column: &LaidOutColumn, value: CellValue<'_>) -> String {
    match value {
        CellValue::Null => "NULL".to_string(),
        value => cell_text(column, value),
    }
}

/// The narrowest advance a long text's bound counts on, as a share of the
/// text size: 1.75 px at the default 14 px, under every glyph a cell's
/// text is usually written with. An estimate only: `bounded_text` checks
/// what it gives, and a text it's wrong about is drawn from its whole value.
const BOUND_ADVANCE_EMS: f32 = 0.125;

/// A shown tooltip's text is at most this many characters, so a long text
/// value doesn't build a wall.
const TOOLTIP_CHARS: usize = 2000;
/// A tooltip wraps its text at this width.
const TOOLTIP_MAX_WIDTH: f32 = 480.0;
/// gpui-base's tooltip layer (its `TOOLTIP_PRIORITY`, private), above popups.
const TOOLTIP_PRIORITY: usize = 200;
/// How long the pointer rests on a cell before its tooltip shows (gpui-base's
/// `SHOW_DELAY`).
const TOOLTIP_DELAY: std::time::Duration = std::time::Duration::from_millis(500);
/// How long after a tooltip goes the next one shows at once (gpui-base's
/// `GRACE_PERIOD`), so sweeping across cells doesn't wait at each.
const TOOLTIP_GRACE: std::time::Duration = std::time::Duration::from_millis(300);

/// The cell under the pointer, and its tooltip once the pointer has rested
/// there and the cell turned out rounded or cut.
struct Hover {
    row: u64,
    column: usize,
    /// The pointer rested long enough (or a tooltip had just shown).
    rested: bool,
    /// Rested, and the cell was looked at with its page loaded: decided.
    /// A page still loading is looked at again when it lands.
    decided: bool,
    tooltip: Option<(SharedString, AnyView)>,
    _rest: Option<Task<()>>,
    /// It's the footer's cell at `column`'s place, `row` 0 (`footer`).
    #[cfg(feature = "footer")]
    footer: bool,
}

impl Hover {
    /// It's the footer's cell (`footer`).
    #[cfg(feature = "footer")]
    #[inline(always)]
    fn is_footer(&self) -> bool {
        self.footer
    }

    /// It's never the footer's without `footer`: a stand-in, so each site
    /// that asks is written once.
    #[cfg(not(feature = "footer"))]
    #[inline(always)]
    fn is_footer(&self) -> bool {
        false
    }
}

const ROW_SIZE: KitSize = KitSize::Small;
const MIN_THUMB: f32 = 24.0;

/// A re-read's answer if it was ready when sent (`live`): a source that has
/// the rows in hand (the bare host's, a host's own buffer) lands its page in
/// the turn that asked, with no trip through the executor, whose web
/// dispatcher runs a spawned task from a `setTimeout(0)`. Pending, the read
/// is spawned as any other (`docs/DECISIONS.md`, "Features").
#[cfg(feature = "live")]
fn answered<P>(load: &mut crate::PageLoad<P>) -> Option<Result<P, PageError>> {
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    match load.as_mut().poll(&mut context) {
        std::task::Poll::Ready(result) => Some(result),
        std::task::Poll::Pending => None,
    }
}

/// The base's row height (with `density`, the default's).
pub(crate) fn row_height() -> Pixels {
    ROW_SIZE.table_row_height()
}

/// The cells' padding on each side: with `density`, scaled; the base's
/// `px_2` without. Every cell's, its text's (`cells_text`) among them.
#[inline(always)]
fn cell_pad(sizes: Sizes) -> AbsoluteLength {
    #[cfg(feature = "density")]
    return px(sizes.pad()).into();
    #[cfg(not(feature = "density"))]
    {
        let _ = sizes;
        rems(0.5).into()
    }
}

/// `cell` with the cells' padding on each side ([`cell_pad`]).
#[inline(always)]
fn padded(cell: Div, sizes: Sizes) -> Div {
    cell.px(cell_pad(sizes))
}

/// Where the columns are drawn without `pin`: every column scrolls. A
/// stand-in for `pin`'s run in effect ([`crate::pin::Pin`]), with its
/// methods, so each site is written once.
#[cfg(not(feature = "pin"))]
#[derive(Clone, Copy)]
struct Place;

#[cfg(not(feature = "pin"))]
impl Place {
    /// Column `index`'s left edge on screen.
    #[inline(always)]
    fn left(self, _: usize, x: f32, scroll_x: f32) -> f32 {
        x - scroll_x
    }

    /// The content x under screen x `x`.
    #[inline(always)]
    fn content_x(self, x: f32, scroll_x: f32) -> f32 {
        x + scroll_x
    }

    /// Whether column `index` is pinned: none is.
    #[cfg(any(
        feature = "resize",
        feature = "select",
        feature = "sort",
        feature = "header-icon"
    ))]
    #[inline(always)]
    fn holds(self, _: usize) -> bool {
        false
    }

    /// The pinned run's right edge: the cells' left.
    #[inline(always)]
    fn edge(self) -> f32 {
        0.0
    }

    /// Column `index`'s left edge in its region: the one layer's.
    #[inline(always)]
    fn layer_left(self, index: usize, x: f32, scroll_x: f32) -> f32 {
        self.left(index, x, scroll_x)
    }

    /// The sideways move that brings column `index` into view the least
    /// distance (`select`'s keys, `find`'s landing).
    #[cfg(any(feature = "select", feature = "find"))]
    fn into_view(self, _: usize, x: f32, width: f32, scroll_x: f32, cells_width: f32) -> f32 {
        scroll::into_view(x, x + width, scroll_x, scroll_x + cells_width)
    }

    /// The columns pinned: none.
    #[cfg(feature = "select")]
    #[inline(always)]
    fn pinned(self) -> usize {
        0
    }
}

/// Which scrollbar is being dragged, and where on the thumb it was grabbed.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Drag {
    Vertical { grab: f32 },
    Horizontal { grab: f32 },
}

/// What the table reports. The host decides what to show for it.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum TallTableEvent {
    /// A frame with every visible row loaded is being drawn, after one that
    /// wasn't; `first` for the table's first. Emitted while the frame
    /// renders, so it reaches subscribers in the task that presents the
    /// frame: a mark set right after that task lands right after it's on
    /// screen.
    Filled {
        /// Whether it's the table's first filled frame.
        first: bool,
    },
    /// A page read failed with [`PageError::Failed`]'s `read_failure`: the
    /// source is broken (a file it can no longer read). The host repairs
    /// it, then calls [`TallTableState::retry_failed`].
    ReadFailed,
    /// The vertical scrollbar's track and thumb, in window pixels, when they
    /// change: for scripts that drag it.
    Scrollbar {
        /// The track: the body's height, less the horizontal scrollbar's.
        track: Bounds<Pixels>,
        /// The thumb, within the track.
        thumb: Bounds<Pixels>,
    },
    /// What the frame shows, when it changes. Only while
    /// [`TallTableState::probe_frames`] is on.
    Probe(TallTableProbe),
    /// Where the cells are, when it changes. Only while
    /// [`TallTableState::probe_frames`] is on.
    Layout(TallTableLayout),
    /// Every drawn cell's exact and shown text, every frame. Only while
    /// [`TallTableState::probe_cells`] is on.
    Cells(Vec<CellProbe>),
    /// The group cells drawn, level by level, when they change
    /// (`group-headers`): a sideways scroll moves their cut and labels, so
    /// they come apart from the layout, which carries every column. Only
    /// while [`TallTableState::probe_frames`] is on.
    #[cfg(feature = "group-headers")]
    Groups(Vec<crate::GroupProbe>),
    /// A re-read page (`live`) is drawn for the first time, its rows
    /// visible. Emitted while the frame renders, as `Filled` is; none for a
    /// page re-read off screen, then or when scrolled to. Its read started
    /// after every invalidation up to `generation`
    /// ([`TallTableState::invalidate_rows`]).
    #[cfg(feature = "live")]
    Refreshed {
        /// The page's rows, as it was read: a last page that grew since
        /// is cut to the rows its read held.
        rows: std::ops::Range<u64>,
        /// The last invalidation its read started after.
        generation: u64,
    },
    /// Following started (`true`) or stopped (`follow`): for a host's "back
    /// to the tail" button.
    #[cfg(feature = "follow")]
    Following(bool),
    /// While following, the drawn tail grew (`follow`): every row below
    /// `rows` is drawn with its values. Emitted while the frame renders, as
    /// `Filled` is; a host that called `set_rows(n)` takes the first at or
    /// past `n`.
    #[cfg(feature = "follow")]
    TailDrawn {
        /// The drawn tail's end: one past the last row drawn.
        rows: u64,
    },
    /// A drag released or a fit changed a width (`resize`): each column's
    /// set width (by the host's [`TallTableColumn::width`], a drag, or a
    /// fit), `None` where it's still its kind's, in the order of
    /// [`TallTableState::columns`] (by index: with `reorder`, not the order
    /// drawn), for a host to keep (by column name, if its columns change)
    /// and give back through `width`. Not emitted while a drag moves, or
    /// when nothing changed.
    #[cfg(feature = "resize")]
    ColumnWidthsChanged(Vec<Option<Pixels>>),
    /// The selection changed (`select`): a press, a drag, a key,
    /// `set_selection`, `jump_to`, `set_rows` cutting it, `set_columns` clearing it, and with
    /// `reorder` a move changing its places or `set_order` clearing it. Not
    /// emitted when an input leaves it as it was.
    #[cfg(feature = "select")]
    Selected(Option<crate::selection::TallTableSelection>),
    /// A copy's progress (`copy`): declined, or started, its text in
    /// pieces, and its end ([`TallTableState::copy`]).
    #[cfg(feature = "copy")]
    Copy(crate::copy::TallTableCopy),
    /// The rows are read in this order from now on (`sort`), its keys as
    /// [`TallTableState::sort`] returns them (none: the source's own): a
    /// click or `set_sort` the source accepted, `set_columns` clearing a
    /// sort whose column is gone (whatever the source answers), or the sort
    /// told again after [`TallTableState::replace_rows`] refused. Every
    /// page is forgotten and read again. The same sort again emits it too
    /// (a host whose rows moved within the order), so it marks a re-read,
    /// not only a new order.
    #[cfg(feature = "sort")]
    Sorted(Vec<crate::sort::Sort>),
    /// A sort the source refused (`sort`), the keys asked for: a click's,
    /// the order as it was; or the sort told again after
    /// [`TallTableState::replace_rows`], cleared (after `Sorted` with no
    /// keys).
    #[cfg(feature = "sort")]
    SortRefused(Vec<crate::sort::Sort>, crate::sort::SortRefused),
    /// The columns pinned in effect changed (`pin`): by
    /// [`TallTableState::set_pinned`], `set_columns`, the view's width, or a
    /// width (`resize`). Fewer than the host's count while they'd take more
    /// than half the cells' width.
    #[cfg(feature = "pin")]
    Pinned(usize),
    /// The order changed (`reorder`): a drag's release,
    /// [`TallTableState::move_columns`], [`TallTableState::set_order`],
    /// or [`TallTableState::set_columns`] resetting another order to the
    /// list's own. `order[place]` is the index drawn
    /// there after; with `pin`, `pinned` is the host's count after
    /// (`TallTableState::pinned`), which a move across the run's edge
    /// changes.
    #[cfg(feature = "reorder")]
    #[non_exhaustive]
    ColumnsMoved {
        /// The order after: `order[place]` is the index drawn there.
        order: Vec<usize>,
        /// The host's pinned count after (`pin`).
        #[cfg(feature = "pin")]
        pinned: usize,
    },
    /// A press on the table (`clicks`), after what it did to the selection
    /// (`select`).
    #[cfg(feature = "clicks")]
    Clicked(crate::click::TallTableClick),
    /// A setter hid or showed a column (`hide`): every column's flag, by
    /// index (the order of [`TallTableState::columns`], not the order
    /// drawn), for a host to keep by name and give back through
    /// `TallTableColumn::hidden`. Once a call that changed a flag; none at
    /// `set_columns`, which takes the new columns' flags.
    #[cfg(feature = "hide")]
    ColumnsHidden(Vec<bool>),
    /// A step started (`find`): `TallTableState::find_next` or
    /// `find_previous` asked the source. The host's bar can show it
    /// pending until `Found`.
    #[cfg(feature = "find")]
    FindStarted,
    /// A step ended, or a find out was cancelled (`find`): once a
    /// `FindStarted`.
    #[cfg(feature = "find")]
    Found(crate::FindOutcome),
    /// The popover opened on a cell, moved to another, or closed (`None`)
    /// (`popover`): by Enter, a cue, Escape, a press outside it, a setter,
    /// or its cell leaving the view.
    #[cfg(feature = "popover")]
    Popover(Option<crate::PopoverCell>),
    /// The popover's button was pressed, or Enter on the open popover with
    /// a button set (`popover`): the host opens its view of the cell's row.
    /// The popover closes (`Popover(None)` follows).
    #[cfg(feature = "popover")]
    PopoverButton(crate::PopoverCell),
    /// A column's icon was pressed (`header-icon`): the left button
    /// released on the icon it went down on. The host opens its menu under
    /// the icon's bounds. Not a `Clicked`: `clicks` neither reports nor
    /// counts the press.
    #[cfg(feature = "header-icon")]
    HeaderIconPressed(crate::HeaderIconPress),
    /// A column with a date form drew a cell whose text doesn't read as a
    /// date, as written (`format`): once a column each time its forms are
    /// set (`set_columns`), at the first frame that draws one. `column` is
    /// its index. The layout probe counts them a frame
    /// (`ColumnProbe::as_written`).
    #[cfg(feature = "format")]
    DatesAsWritten {
        /// The column's index in `set_columns`' list.
        column: usize,
    },
}

/// The table's paging and scrolling, for a host's stats.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct TallTableStats {
    /// The pages the cache holds.
    pub loaded_pages: usize,
    /// Reads in flight, with `copy` the copy's too (never cached).
    pub in_flight: usize,
    /// Cancelled reads the delegate is still answering.
    pub draining: usize,
    /// The loaded pages' bytes, counted against `Paging::budget_bytes`.
    pub cache_bytes: usize,
    /// Over [`ActivityOptions::window_ms`]: rows/s and filled frames.
    pub activity: ActivityStats,
}

/// A table's retained state: its delegate, columns, scroll position, page
/// cache, and hover, and each feature's own. The host creates it once
/// (`cx.new`), keeps the entity, and renders it through
/// [`TallTable`](crate::TallTable); every setter here is called inside an
/// update of it, and what it reports comes back as [`TallTableEvent`]s
/// (`cx.subscribe`).
pub struct TallTableState<D: TallTableDelegate> {
    delegate: D,
    /// As the host gave them; [`TallTableState::set_columns`] replaces them.
    /// In index order: what a column's index names.
    column_info: Vec<TallTableColumn>,
    /// Laid out, in drawn order: what a place names.
    columns: Vec<LaidOutColumn>,
    /// The order the columns are drawn in: `order[place]` is the index
    /// drawn there (`reorder`).
    #[cfg(feature = "reorder")]
    order: Vec<usize>,
    content_width: f32,
    /// Read from the window's font at render; columns are laid out by it.
    glyphs: Glyphs,
    hover: Option<Hover>,
    /// Running for [`TOOLTIP_GRACE`] after a tooltip went.
    tooltip_grace: Option<Task<()>>,
    /// Bumped by [`TallTableState::lay_out`]. With the body's bounds and the
    /// gutter's width, what the layout probe last reported: it's rebuilt
    /// only when that changes, not every frame of a perf run.
    layout_generation: u64,
    published_layout: Option<(Bounds<Pixels>, u64, f32)>,
    published_probe: Option<TallTableProbe>,
    /// What the cells' text element drew last (tests only).
    #[cfg(test)]
    pub(crate) drawn_text: crate::cells_text::DrawnTexts,
    published_scrollbar: Option<(Bounds<Pixels>, Bounds<Pixels>)>,
    probe_frames: bool,
    probe_cells: bool,
    scroll: RowScroll,
    scroll_x: f32,
    direction: Direction,
    cache: PageCache<D::Page, D::Request>,
    paging: Paging,
    /// The body (rows and scrollbars), measured each frame.
    body: Bounds<Pixels>,
    drag: Option<Drag>,
    /// A column's edge being dragged (`resize`): not a [`Drag`], which
    /// holds page reads as a scroll's are.
    #[cfg(feature = "resize")]
    resizing: Option<resize::Resizing>,
    /// A header pressed to move its column or a selected range, and the
    /// drag that follows (`reorder`).
    #[cfg(feature = "reorder")]
    moving: Option<reorder::Moving>,
    /// What the last frame drew of a drag (`reorder`, tests only).
    #[cfg(all(test, feature = "reorder"))]
    pub(crate) move_drawn: std::cell::RefCell<reorder::Drawn>,
    /// While a scrollbar drag moves, page loads wait for the pointer to rest
    /// ([`Paging::drag_settle`]); this is that wait.
    drag_settle: Option<Task<()>>,
    /// No drag, or its pointer has rested since it last moved: an
    /// invalidation's reads can start now (`live`).
    #[cfg(feature = "live")]
    drag_resting: bool,
    /// An invalidation's or a growth's loads are waiting for the end of the
    /// update that made it (`live`): one plan for all of a batch's rows, so
    /// a source that answers at once reads a page once, not once a row.
    #[cfg(feature = "live")]
    load_deferred: bool,
    /// Resets `direction` to still once the rows stop moving
    /// ([`Paging::scroll_settle`]).
    scroll_settle: Option<Task<()>>,
    /// A reset's reads (`replace_rows`, a sort) are waiting for the end of
    /// the update that made it.
    reset_deferred: bool,
    pub(crate) focus_handle: FocusHandle,
    /// Whether the last frame had every visible row loaded.
    filled: bool,
    /// Until the first filled frame: it emits [`TallTableEvent::Filled`] with
    /// `first`.
    first_fill_pending: bool,
    /// The frames drawn while recording ([`ActivityOptions`]).
    activity: Activity,
    activity_options: Option<ActivityOptions>,
    /// Set by [`TallTableState::close`]: no more page loads.
    closed: bool,
    /// The row the last jump landed on, highlighted so it can be found when
    /// the end of the rows keeps it from reaching the top.
    marked: Option<u64>,
    /// The cells flashing for a change (`live` with `custom-cells`).
    #[cfg(all(feature = "live", feature = "custom-cells"))]
    pub(crate) flashes: Flashes,
    /// Following the end (`follow`): set and cleared by the reader's moves.
    #[cfg(feature = "follow")]
    following: bool,
    /// The end of the highest tail [`TallTableEvent::TailDrawn`] reported.
    #[cfg(feature = "follow")]
    tail_drawn: u64,
    /// What's selected, which kinds can be, and a drag selecting (`select`).
    #[cfg(feature = "select")]
    selection_state: select::SelectState,
    /// The copy running and the host's options (`copy`).
    #[cfg(feature = "copy")]
    copy_state: copy::CopyState<D::Page, D::Request>,
    /// The order the rows are read in, and the arrows' state (`sort`).
    #[cfg(feature = "sort")]
    pub(crate) sort_state: sort::SortState,
    /// The columns pinned at the left (`pin`).
    #[cfg(feature = "pin")]
    pub(crate) pin_state: pin::PinState,
    /// The host's row height and text size, and what's in effect (`density`).
    #[cfg(feature = "density")]
    pub(crate) density_state: density::DensityState,
    /// The left presses counted and the host's Ctrl+press (`clicks`).
    #[cfg(feature = "clicks")]
    clicks_state: click::ClicksState,
    /// The runs of the columns' groups, and the cells drawn (`group-headers`).
    #[cfg(feature = "group-headers")]
    pub(crate) group_state: groups::GroupState,
    /// The term, the current match, and the find out (`find`).
    #[cfg(feature = "find")]
    find_state: find::FindState<D>,
    /// The popover open, the button and cue, and the cues decided
    /// (`popover`).
    #[cfg(feature = "popover")]
    popover_state: popover::PopoverState<D>,
    /// The icon hovered and the one pressed (`header-icon`).
    #[cfg(feature = "header-icon")]
    pub(crate) icon_state: header_icon::IconState,
    /// The host's values under the body (`footer`).
    #[cfg(feature = "footer")]
    pub(crate) footer_state: footer::FooterState,
    /// The dates drawn as written, and which columns were told (`format`).
    #[cfg(feature = "format")]
    pub(crate) date_state: date::DateState,
    /// The paint fixture's negative controls.
    #[cfg(all(test, feature = "custom-cells"))]
    pub(crate) paint_control: paint::Control,
    /// The paging fixture's `follow` negative controls.
    #[cfg(all(test, feature = "follow"))]
    pub(crate) follow_control: follow::Control,
    /// `reorder.json`'s negative controls, and the random test's.
    #[cfg(all(test, feature = "reorder"))]
    pub(crate) reorder_control: crate::reorder::Control,
    /// The random test's `resize` negative controls.
    #[cfg(all(test, feature = "resize"))]
    pub(crate) resize_control: resize::Control,
    /// The random test's `hide` negative controls (with `reorder`).
    #[cfg(all(test, feature = "hide", feature = "reorder"))]
    pub(crate) hide_control: hide::Control,
    /// The random test's negative control: a shrink keeps the jump's mark.
    #[cfg(test)]
    pub(crate) keep_mark: bool,
    /// The long text's control: every cell drawn from its whole value
    /// (`bounded_text`), and the cells the last frame drew from their start.
    #[cfg(test)]
    pub(crate) unbounded_text: bool,
    #[cfg(test)]
    pub(crate) bounded: std::cell::Cell<usize>,
    /// The bound's narrowest advance (`BOUND_ADVANCE_EMS`), which a test
    /// widens until a text's start no longer proves its cut.
    #[cfg(test)]
    pub(crate) bound_advance_ems: f32,
    /// The bands the last frame drew (`resize`, tests only).
    #[cfg(all(test, feature = "resize"))]
    pub(crate) bands_drawn: std::cell::RefCell<Vec<resize::DrawnBand>>,
}

impl<D: TallTableDelegate> TallTableState<D> {
    /// A table over `rows` rows of `delegate`, read `paging`'s way. It starts
    /// loading its first pages now. Its first filled frame emits
    /// [`TallTableEvent::Filled`] with `first`.
    pub fn new(
        delegate: D,
        columns: Vec<TallTableColumn>,
        rows: u64,
        paging: Paging,
        cx: &mut Context<Self>,
    ) -> Self {
        let glyphs = Glyphs::estimate();
        // Each icon's path checked once (`header-icon`).
        #[cfg(feature = "header-icon")]
        let columns = {
            let mut columns = columns;
            header_icon::load_icons(&mut columns, cx.asset_source());
            columns
        };
        #[cfg(feature = "reorder")]
        let order: Vec<usize> = (0..columns.len()).collect();
        // The default's (`density`), set before the first frame.
        let (laid_out, content_width) = glyphs.lay_out(
            &columns,
            #[cfg(feature = "reorder")]
            &order,
            Sizes::base(),
        );
        let mut table = Self {
            delegate,
            column_info: columns,
            columns: laid_out,
            #[cfg(feature = "reorder")]
            order,
            content_width,
            glyphs,
            hover: None,
            tooltip_grace: None,
            layout_generation: 0,
            published_layout: None,
            published_probe: None,
            #[cfg(test)]
            drawn_text: Default::default(),
            published_scrollbar: None,
            probe_frames: false,
            probe_cells: false,
            scroll: RowScroll::new(rows),
            scroll_x: 0.0,
            direction: Direction::Still,
            cache: PageCache::new(
                rows,
                paging.page_rows,
                paging.budget_bytes,
                paging.max_in_flight,
            ),
            paging,
            body: Bounds::default(),
            drag: None,
            #[cfg(feature = "resize")]
            resizing: None,
            #[cfg(feature = "reorder")]
            moving: None,
            #[cfg(all(test, feature = "reorder"))]
            move_drawn: Default::default(),
            drag_settle: None,
            #[cfg(feature = "live")]
            drag_resting: true,
            #[cfg(feature = "live")]
            load_deferred: false,
            scroll_settle: None,
            reset_deferred: false,
            focus_handle: cx.focus_handle(),
            filled: false,
            first_fill_pending: true,
            activity: Activity::new(0.0),
            activity_options: None,
            closed: false,
            marked: None,
            #[cfg(all(feature = "live", feature = "custom-cells"))]
            flashes: Flashes::default(),
            #[cfg(feature = "follow")]
            following: false,
            #[cfg(feature = "follow")]
            tail_drawn: 0,
            #[cfg(feature = "select")]
            selection_state: select::SelectState::default(),
            #[cfg(feature = "copy")]
            copy_state: copy::CopyState::default(),
            #[cfg(feature = "sort")]
            sort_state: sort::SortState::default(),
            #[cfg(feature = "pin")]
            pin_state: pin::PinState::default(),
            #[cfg(feature = "density")]
            density_state: density::DensityState::default(),
            #[cfg(feature = "clicks")]
            clicks_state: click::ClicksState::default(),
            #[cfg(feature = "group-headers")]
            group_state: groups::GroupState::default(),
            #[cfg(feature = "find")]
            find_state: find::FindState::new(cx.weak_entity()),
            #[cfg(feature = "popover")]
            popover_state: popover::PopoverState::new(cx.weak_entity()),
            #[cfg(feature = "header-icon")]
            icon_state: header_icon::IconState::default(),
            #[cfg(feature = "footer")]
            footer_state: footer::FooterState::default(),
            #[cfg(feature = "format")]
            date_state: date::DateState::default(),
            #[cfg(all(test, feature = "custom-cells"))]
            paint_control: paint::Control::None,
            #[cfg(all(test, feature = "follow"))]
            follow_control: follow::Control::None,
            #[cfg(all(test, feature = "reorder"))]
            reorder_control: crate::reorder::Control::None,
            #[cfg(all(test, feature = "resize"))]
            resize_control: resize::Control::None,
            #[cfg(all(test, feature = "hide", feature = "reorder"))]
            hide_control: hide::Control::None,
            #[cfg(test)]
            keep_mark: false,
            #[cfg(test)]
            unbounded_text: false,
            #[cfg(test)]
            bounded: Default::default(),
            #[cfg(test)]
            bound_advance_ems: BOUND_ADVANCE_EMS,
            #[cfg(all(test, feature = "resize"))]
            bands_drawn: Default::default(),
        };
        #[cfg(all(feature = "live", feature = "custom-cells"))]
        table.track_flashes();
        #[cfg(feature = "group-headers")]
        table.regroup();
        table.load_pages(cx);
        table
    }

    /// Records scrolling for [`TallTableState::stats`].
    pub fn with_activity(mut self, options: ActivityOptions) -> Self {
        self.activity = Activity::new(options.window_ms);
        self.activity_options = Some(options);
        self
    }

    /// Reports [`TallTableEvent::Probe`] and [`TallTableEvent::Layout`]. Off by
    /// default: they cost a little every frame.
    pub fn probe_frames(mut self, probe: bool) -> Self {
        self.probe_frames = probe;
        self
    }

    /// Reports [`TallTableEvent::Cells`] every frame. Off by default: it slows
    /// every frame.
    pub fn probe_cells(mut self, probe: bool) -> Self {
        self.probe_cells = probe;
        self
    }

    /// The rows' source.
    pub fn delegate(&self) -> &D {
        &self.delegate
    }

    /// The rows' source, to change it. The table isn't told: a change to
    /// what its rows hold is followed, in the same update, by the call that
    /// says so ([`TallTableState::set_rows`] for the same rows grown or
    /// cut, [`TallTableState::replace_rows`] for other rows, and with
    /// `live` `TallTableState::invalidate_rows` for new values).
    pub fn delegate_mut(&mut self) -> &mut D {
        &mut self.delegate
    }

    /// The handle the table's keys follow: a press on the table focuses
    /// it, and a host focuses it to hand the keys over.
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus_handle
    }

    /// The rows the table shows: `new`'s, or the last `set_rows`'.
    pub fn rows(&self) -> u64 {
        self.scroll.rows()
    }

    /// The paging last given, [`TallTableState::new`]'s or the last
    /// [`TallTableState::replace_rows_with`]'s, as given (the table reads a
    /// page size or read limit of 0 as 1).
    pub fn paging(&self) -> Paging {
        self.paging
    }

    /// As the host gave them: a column's index is its place here (with
    /// `reorder`, `TallTableState::order` says where each is drawn).
    pub fn columns(&self) -> &[TallTableColumn] {
        &self.column_info
    }

    /// Scrolls `row` (0-based) to the top, or as near as the end of the rows
    /// allows, and highlights it.
    ///
    /// With `select`, it selects the row (rows on), else its cell (cells
    /// on: in the active cell's column, else the first visible), emitting
    /// `TallTableEvent::Selected`, and the selection is its highlight;
    /// with only columns on, it highlights as without the feature.
    pub fn jump_to(&mut self, row: u64, cx: &mut Context<Self>) {
        self.marked = Some(row);
        #[cfg(feature = "select")]
        self.jump_select(row, cx);
        // Decided before the move, so its reads are planned the way
        // following plans them.
        #[cfg(feature = "follow")]
        self.reader_moved(Reach::Land, row as f64, cx);
        self.move_top_to(row as f64, cx);
        // The highlight moved even if the rows didn't.
        cx.notify();
    }

    /// The delegate holds `rows` rows now, the same rows grown or cut (a
    /// source that grows while it loads, a log's tail): the scrollbar
    /// follows, and pages that were short or missing load. Rows that are
    /// others now (a filter, a query run again) are
    /// [`TallTableState::replace_rows`]': this keeps the pages loaded under
    /// their indices. A shrink forgets every page wholly past
    /// the new end, cancelling the reads out for them (each through
    /// [`TallTableDelegate::cancel`], in page order), so rows that come back
    /// are read anew. On a closed table ([`TallTableState::close`]) only the
    /// scrollbar follows: nothing is read or cancelled.
    ///
    /// What's kept by row at or past the new end goes with its row: the
    /// jump's highlight, the hover and its tooltip, and with `live` and
    /// `custom-cells` the flashes. With `select`, a `Rows` or `Cells` range
    /// is cut and a `Columns` range's rows move to the last row
    /// (`TallTableEvent::Selected`).
    ///
    /// With `live`, a short last page that grows stays drawn, placeholders
    /// past the rows it was read with, and is read again as an invalidated
    /// page is (never cancelled for growing); the reads start once the
    /// update that called this ends, one plan for every `set_rows` and
    /// `TallTableState::invalidate_rows` in it.
    ///
    /// With `follow`, while following, the view moves on only as the new
    /// rows' reads land (`TallTableState::follow`).
    pub fn set_rows(&mut self, rows: u64, cx: &mut Context<Self>) {
        let top = self.scroll.top();
        #[cfg(feature = "find")]
        let cut = rows < self.scroll.rows();
        #[cfg(all(feature = "live", feature = "custom-cells"))]
        let shrunk = rows < self.scroll.rows();
        self.scroll.set_rows(rows);
        // What's kept by row goes when its row does: the hover and the
        // jump's mark at or past the new end.
        if self.scroll.top() != top || self.hover.as_ref().is_some_and(|hover| hover.row >= rows) {
            self.forget_row_hover();
        }
        #[cfg(test)]
        let keep_mark = self.keep_mark;
        #[cfg(not(test))]
        let keep_mark = false;
        if !keep_mark && self.marked.is_some_and(|row| row >= rows) {
            self.marked = None;
        }
        #[cfg(all(feature = "live", feature = "custom-cells"))]
        if shrunk {
            self.flashes.cut(rows);
        }
        // The hovered row's page may be forgotten (a short last page that
        // grows is read anew): its tooltip is decided again, and goes
        // while the row has no page.
        self.undecide_tooltip(0..rows);
        #[cfg(feature = "select")]
        self.cut_selection(rows, cx);
        #[cfg(feature = "copy")]
        self.cut_copy(rows, cx);
        // A find out cancelled, a current match past the end forgotten
        // (`find`).
        #[cfg(feature = "find")]
        self.cut_find(rows, cut, cx);
        // Open on a row past the end, it closes (`popover`).
        #[cfg(feature = "popover")]
        self.cut_popover(rows, cx);
        // A closed table cancelled every read at `close`, and never frees
        // their places: its cache is left as it was.
        if !self.closed {
            for request in self.cache.set_rows(rows) {
                self.delegate.cancel(request, cx);
            }
        }
        // Shrunk below the drawn tail: rows past it can be drawn again.
        #[cfg(feature = "follow")]
        {
            self.tail_drawn = self.tail_drawn.min(rows);
            self.pin_to_tail(cx);
        }
        #[cfg(feature = "live")]
        self.load_after_update(cx);
        #[cfg(not(feature = "live"))]
        self.load_pages(cx);
        cx.notify();
    }

    /// `rows` changed in the source (`live`). Their pages that are wanted,
    /// loaded or loading, are read again (`load_page`), a loaded one drawn
    /// as it is until the new page lands; the others are dropped. The reads
    /// start once the update that called this ends, one plan for every
    /// invalidation in it (so `stats().in_flight` doesn't count them yet),
    /// and as a scroll's do: during a scrollbar drag, once the pointer
    /// rests. Returns
    /// this invalidation's generation, which grows with each call: the first
    /// [`TallTableEvent::Refreshed`] at or past it, over a row of `rows`,
    /// is the frame that shows the change.
    ///
    /// Rows whose page isn't loaded or loading change nothing: their first
    /// read reads them as they are, and emits no `Refreshed`.
    #[cfg(feature = "live")]
    pub fn invalidate_rows(&mut self, rows: std::ops::Range<u64>, cx: &mut Context<Self>) -> u64 {
        let generation = self.cache.invalidate(rows);
        self.load_after_update(cx);
        generation
    }

    /// Plans the reads once the update ends (`live`): one plan for every
    /// invalidation and growth in it. A drag still moving: its settle loads
    /// them with the rest.
    #[cfg(feature = "live")]
    fn load_after_update(&mut self, cx: &mut Context<Self>) {
        if (self.drag.is_none() || self.drag_resting)
            && !std::mem::replace(&mut self.load_deferred, true)
        {
            let this = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = this.update(cx, |this, cx| {
                    this.load_deferred = false;
                    // A drag that moved on since: its settle loads them.
                    if this.drag.is_none() || this.drag_resting {
                        this.load_pages(cx);
                    }
                });
            });
        }
    }

    /// The rows the viewport shows, partly or wholly.
    pub fn visible_rows(&self) -> std::ops::Range<u64> {
        self.scroll.visible()
    }

    /// Replaces the columns (a column's kind changed, say). Pages already
    /// loaded keep their values.
    ///
    /// With `resize`, the widths are what `columns` set
    /// (`TallTableColumn::width`): a host keeping widths passes them back.
    /// A column drag in progress carries on where its column is still at its
    /// index under its name, with a band: at the width under the pointer,
    /// over the width `columns` set, reported at its release as ever.
    /// Otherwise it ends, with no event.
    ///
    /// With `select`, the selection is cleared (a host keeping it calls
    /// `set_selection` after). With `copy`, a copy running is cancelled.
    ///
    /// With `sort`, the sort stays if the column at its index (in
    /// `columns`) has the name it had and is sortable; otherwise it's
    /// cleared as `set_sort` with no keys would (a host that moved the sorted
    /// column in its list calls `set_sort` with its new index), but for
    /// following (`follow`): let go once the update ends, unless a later
    /// call in it decided following (`replace_rows` with `ViewAt::End`
    /// keeps it), so `Following(false)` comes after `Sorted`.
    ///
    /// With `reorder`, the order is the list's own (each place its index):
    /// a host keeping an order calls `set_order` after.
    /// `TallTableEvent::ColumnsMoved` if another order was in effect, so
    /// a host's copy of the order never goes stale.
    pub fn set_columns(&mut self, columns: Vec<TallTableColumn>, cx: &mut Context<Self>) {
        #[cfg(feature = "copy")]
        self.cancel_copy(cx);
        // Its indices name other columns (`find`).
        #[cfg(feature = "find")]
        self.reset_find(cx);
        #[cfg(feature = "popover")]
        self.reset_popover(cx);
        #[cfg(feature = "sort")]
        let sorted = self.sorted_name();
        #[cfg(feature = "reorder")]
        let reordered = {
            let reordered = self
                .order
                .iter()
                .enumerate()
                .any(|(place, &index)| place != index);
            self.order = (0..columns.len()).collect();
            self.cancel_drag(cx);
            reordered
        };
        // Each icon's path checked once, and the pressed icon forgotten:
        // its index is another column now (`header-icon`).
        #[cfg(feature = "header-icon")]
        let columns = {
            let mut columns = columns;
            header_icon::load_icons(&mut columns, &self.icon_source(cx));
            self.forget_pressed_icon();
            columns
        };
        #[cfg(feature = "resize")]
        let held = self.held_resize();
        self.column_info = columns;
        // A suffix the glyphs didn't shape: read them again at the next
        // render, which lays the columns out by it (`format`).
        #[cfg(feature = "format")]
        if self.glyphs.lacks_suffix(&self.column_info) || self.glyphs.lacks_date(&self.column_info)
        {
            self.glyphs.font_size = px(0.);
        }
        // Each column's dates told again (`format`).
        #[cfg(feature = "format")]
        self.reset_as_written();
        #[cfg(feature = "resize")]
        let moved = self.carry_resize(held);
        #[cfg(feature = "select")]
        self.clear_selection_for_columns(cx);
        #[cfg(feature = "sort")]
        self.keep_sort(sorted, cx);
        // The count is kept, the run computed over the new columns (`pin`).
        self.lay_out(cx);
        #[cfg(feature = "resize")]
        self.rebase_resize(moved);
        // The order reset (`reorder`), after `lay_out`'s `Pinned`, as a
        // move's.
        #[cfg(feature = "reorder")]
        if reordered {
            #[cfg(test)]
            let reordered = self.reorder_control != crate::reorder::Control::SilentReset;
            if reordered {
                self.emit_moved(cx);
            }
        }
        #[cfg(all(feature = "live", feature = "custom-cells"))]
        {
            self.flashes.clear();
            self.track_flashes();
        }
        cx.notify();
    }

    /// The cache keeps each page's changed rows only while a column flashes.
    #[cfg(all(feature = "live", feature = "custom-cells"))]
    fn track_flashes(&mut self) {
        let flashing = self.column_info.iter().any(|column| column.flash.is_some());
        self.cache.track_changes(flashing);
    }

    /// `request`, `page`'s read, answered `new`: the cells of flashing
    /// columns, in the rows invalidated since the drawn page's read
    /// started, whose values differ from the page it replaces start to
    /// flash. Off the frame, before the cache swaps the pages. The cache
    /// keeps no rows while no column flashes, so it answers `None` then.
    #[cfg(all(feature = "live", feature = "custom-cells"))]
    fn note_flashes(&mut self, page: u64, request: D::Request, new: &D::Page, cx: &App) {
        let Some((old, rows)) = self.cache.changes(page, request) else {
            return;
        };
        let now = self.flashes.now(cx);
        let first = self.cache.rows_of(page).start;
        for (index, column) in self.column_info.iter().enumerate() {
            let Some((_, duration)) = &column.flash else {
                continue;
            };
            for row in rows.ranges().iter().flat_map(|rows| rows.clone()) {
                let at = (row - first) as usize;
                if let Some(change) = flash::change(old.value(at, index), new.value(at, index)) {
                    self.flashes.start(row, index, change, now, *duration);
                }
            }
        }
    }

    /// The columns laid out again, and with `pin` the run in effect over
    /// them, so no layout leaves a stale run.
    #[cfg_attr(not(feature = "pin"), expect(unused_variables))]
    fn lay_out(&mut self, cx: &mut Context<Self>) {
        (self.columns, self.content_width) = self.glyphs.lay_out(
            &self.column_info,
            #[cfg(feature = "reorder")]
            &self.order,
            self.sizes(),
        );
        self.scroll_x = self.scroll_x.clamp(0.0, self.max_scroll_x());
        self.hover = None;
        self.layout_generation += 1;
        #[cfg(feature = "group-headers")]
        self.regroup();
        // The cues' cells are shaped again (`popover`).
        #[cfg(feature = "popover")]
        self.relayout_popover();
        #[cfg(feature = "pin")]
        self.repin(cx);
    }

    /// Stops the table for good: cancels its page reads and starts no more.
    /// For a table being replaced: the entity can outlive this (the last
    /// frame still holds it), and a page answering meanwhile must not start
    /// new reads of rows nobody shows. Once closed, nothing it's called with
    /// reads or cancels anything again (a second `close`, `set_rows`).
    ///
    /// With `copy`, a copy running ends too, its reads cancelled, without
    /// an event (this can't emit): a host closing the table ends its write.
    pub fn close(&mut self, cx: &mut App) {
        // Once: a second close would cancel the reads again.
        if std::mem::replace(&mut self.closed, true) {
            return;
        }
        self.hover = None;
        #[cfg(all(test, feature = "copy"))]
        if self.copy_state.control == copy::Control::CloseKeepsReads {
            self.copy_state.running = None;
        }
        #[cfg(feature = "copy")]
        self.drop_copy(cx);
        #[cfg(feature = "find")]
        self.close_find(cx);
        #[cfg(feature = "popover")]
        self.close_popover_quietly(cx);
        for request in self.cache.requests() {
            self.delegate.cancel(request, cx);
        }
    }

    /// Loads the pages whose reads failed again, if they're still wanted:
    /// after the host repaired the source ([`TallTableEvent::ReadFailed`]).
    pub fn retry_failed(&mut self, cx: &mut Context<Self>) {
        if self.cache.forget_failed() {
            self.load_pages(cx);
            cx.notify();
        }
    }

    /// Forgets what the probes last reported, so the next frame reports
    /// [`TallTableEvent::Probe`], [`TallTableEvent::Layout`], and
    /// [`TallTableEvent::Scrollbar`] (and `group-headers`' `Groups`) again,
    /// changed or not: for a host that publishes several tables' probes to
    /// one place, as it shows one of them again.
    pub fn republish_probes(&mut self, cx: &mut Context<Self>) {
        self.published_layout = None;
        self.published_probe = None;
        self.published_scrollbar = None;
        #[cfg(feature = "group-headers")]
        {
            self.group_state.republish = true;
        }
        cx.notify();
    }

    /// Whether any page's read failed and hasn't been retried.
    pub fn has_failed_reads(&self) -> bool {
        self.cache.has_failed()
    }

    /// Paging and the last [`ActivityOptions::window_ms`]' scrolling, as of
    /// `now` (on [`ActivityOptions::clock`]).
    pub fn stats(&mut self, now: f64) -> TallTableStats {
        TallTableStats {
            loaded_pages: self.cache.loaded_pages(),
            in_flight: self.in_flight(),
            draining: self.cache.draining(),
            cache_bytes: self.cache.used_bytes(),
            activity: self.activity.stats(now),
        }
    }

    /// The reads in flight: the cache's, and with `copy` the copy's.
    fn in_flight(&self) -> usize {
        #[cfg(feature = "copy")]
        return self.cache.in_flight() + self.cache.copy_reads();
        #[cfg(not(feature = "copy"))]
        self.cache.in_flight()
    }

    fn gutter_width(&self) -> f32 {
        let digits = format_count(self.scroll.rows()).len() as f32;
        self.sizes().estimate(digits)
    }

    /// The lengths in effect: without `density`, the base's.
    #[cfg(not(feature = "density"))]
    #[inline(always)]
    fn sizes(&self) -> Sizes {
        Sizes
    }

    /// The part of the body rows are drawn in: the body minus the
    /// scrollbars (with `footer`, and the footer row over the horizontal
    /// one's strip).
    fn viewport(&self) -> Size<Pixels> {
        let bar = Scrollbar::width();
        let bar_y = bar + px(self.footer_subtracted());
        size(
            (self.body.size.width - bar).max(px(0.)),
            (self.body.size.height - bar_y).max(px(0.)),
        )
    }

    fn cells_width(&self) -> f32 {
        (f32::from(self.viewport().width) - self.gutter_width()).max(0.0)
    }

    /// The cells' width, laid out; with `resize`, held during a column
    /// drag ([`TallTableState::held_content`]).
    fn content_width(&self) -> f32 {
        #[cfg(feature = "resize")]
        let width = self.held_content(self.content_width);
        #[cfg(not(feature = "resize"))]
        let width = self.content_width;
        width
    }

    fn max_scroll_x(&self) -> f32 {
        (self.content_width() - self.cells_width()).max(0.0)
    }

    fn set_body(&mut self, body: Bounds<Pixels>, cx: &mut Context<Self>) {
        if body == self.body {
            return;
        }
        self.body = body;
        self.fit_viewport(cx);
    }

    /// The viewport's rows, from its height and the row height: the top
    /// row kept, or while following the bottom.
    fn fit_viewport(&mut self, cx: &mut Context<Self>) {
        let rows = f64::from(f32::from(self.viewport().height) / f32::from(self.sizes().row()));
        let before = (self.scroll.top(), self.scroll_x);
        #[cfg(feature = "follow")]
        let bottom = self.scroll.top() + self.scroll.viewport_rows();
        let resized = self.scroll.set_viewport_rows(rows);
        // Following: the bottom stays where it was, then the pin moves it
        // on to the loaded tail.
        #[cfg(feature = "follow")]
        if resized && self.is_following() && !matches!(self.drag, Some(Drag::Vertical { .. })) {
            self.scroll.set_top(bottom - rows);
            self.pin_to_tail(cx);
        }
        self.scroll_x = self.scroll_x.clamp(0.0, self.max_scroll_x());
        // The cells moved under a still pointer (a resize clamped the
        // scroll), or the window did.
        if (self.scroll.top(), self.scroll_x) != before || resized {
            self.hover = None;
        }
        if resized {
            self.rows_moved(cx);
        }
        // The view's width moved the half the pinned run must fit in.
        #[cfg(feature = "pin")]
        self.repin(cx);
        cx.notify();
    }

    /// Scrolls by `rows` (positive is down) and `x` pixels.
    fn scroll_by(&mut self, rows: f64, x: f32, cx: &mut Context<Self>) {
        // Decided before the move, so its reads are planned the way
        // following plans them. A move more sideways than vertical (a
        // trackpad's sideways swipe, a little vertical in it) leaves
        // following as it is.
        #[cfg(feature = "follow")]
        if rows != 0.0
            && f64::from(x.abs()) <= (rows * f64::from(f32::from(self.sizes().row()))).abs()
        {
            let reach = if rows > 0.0 { Reach::Down } else { Reach::Up };
            self.reader_moved(reach, self.scroll.top() + rows, cx);
        }
        // A column drag holds the sideways scroll until its release.
        #[cfg(feature = "resize")]
        let x = if self.resizing.is_some() { 0.0 } else { x };
        let moved = self.scroll.scroll_by(rows);
        let scroll_x = (self.scroll_x + x).clamp(0.0, self.max_scroll_x());
        let moved_x = scroll_x != self.scroll_x;
        self.scroll_x = scroll_x;
        if rows != 0.0 && moved {
            self.direction = if rows > 0.0 {
                Direction::Down
            } else {
                Direction::Up
            };
        }
        if moved {
            self.rows_moved(cx);
        }
        if moved || moved_x {
            // The cells moved under the pointer (with `footer`, its cells
            // only sideways: `forget_row_hover` keeps its hover).
            if moved_x {
                self.hover = None;
            } else {
                self.forget_row_hover();
            }
            cx.notify();
        }
    }

    /// The rows moved under a still pointer: a row's hover goes; with
    /// `footer`, the footer's stays, its cell where it was.
    #[inline(always)]
    pub(super) fn forget_row_hover(&mut self) {
        #[cfg(feature = "footer")]
        if self.hover.as_ref().is_some_and(|hover| hover.footer) {
            return;
        }
        self.hover = None;
    }

    /// Home, End, and the thumb dragged or pressed to `fraction`: a drag
    /// holds following until it's released.
    fn scroll_to_fraction(&mut self, fraction: f64, cx: &mut Context<Self>) {
        let top = fraction.clamp(0.0, 1.0) * self.scroll.max_top();
        #[cfg(feature = "follow")]
        self.reader_moved(
            if fraction <= 0.0 {
                Reach::Up
            } else {
                Reach::Land
            },
            top,
            cx,
        );
        self.move_top_to(top, cx);
    }

    /// Moves the top row to `top` (clamped), leaning prefetch the way it went.
    fn move_top_to(&mut self, top: f64, cx: &mut Context<Self>) {
        let before = self.scroll.top();
        if self.scroll.set_top(top) {
            self.forget_row_hover();
            self.direction = if self.scroll.top() > before {
                Direction::Down
            } else {
                Direction::Up
            };
            self.rows_moved(cx);
            cx.notify();
        }
    }

    /// The visible rows changed: fetch what they need.
    fn rows_moved(&mut self, cx: &mut Context<Self>) {
        // Prefetch reaches further ahead while scrolling; once the rows
        // rest, it goes back to even on both sides.
        if self.direction != Direction::Still {
            let settle = self.paging.scroll_settle;
            self.scroll_settle = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(settle).await;
                let _ = this.update(cx, |this, cx| {
                    this.direction = Direction::Still;
                    this.load_pages(cx);
                });
            }));
        }
        self.load_or_settle(cx);
    }

    fn load_or_settle(&mut self, cx: &mut Context<Self>) {
        if self.drag.is_some() {
            // A drag passes through positions it won't stop at. A source may
            // not be able to take a read back once it starts (DuckDB-Wasm's
            // can't), and on a slow network such a read holds up the page
            // the drag ends on. So load only once the pointer rests, or on
            // release.
            let settle = self.paging.drag_settle;
            #[cfg(feature = "live")]
            {
                self.drag_resting = false;
            }
            self.drag_settle = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(settle).await;
                let _ = this.update(cx, |this, cx| {
                    #[cfg(feature = "live")]
                    {
                        this.drag_resting = true;
                    }
                    this.load_pages(cx)
                });
            }));
        } else {
            self.load_pages(cx);
        }
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        #[cfg(feature = "follow")]
        let vertical = matches!(self.drag, Some(Drag::Vertical { .. }));
        self.drag = None;
        // The release decides: following if it let go at the end.
        #[cfg(feature = "follow")]
        let pinned = vertical && {
            self.reader_moved(Reach::Land, self.scroll.top(), cx);
            self.pin_to_tail(cx)
        };
        #[cfg(not(feature = "follow"))]
        let pinned = false;
        #[cfg(feature = "live")]
        {
            self.drag_resting = true;
        }
        // A copy's reads waited for the release (`copy`).
        #[cfg(feature = "copy")]
        let pinned = pinned || self.copy_state.running.is_some();
        if self.drag_settle.take().is_some() || pinned {
            self.load_pages(cx);
        }
        cx.notify();
    }

    fn wanted(&self) -> Vec<u64> {
        #[cfg_attr(not(feature = "follow"), expect(unused_mut))]
        let mut wanted =
            self.cache
                .wanted(self.scroll.visible(), self.direction, self.paging.prefetch);
        #[cfg(feature = "follow")]
        self.tail_first(&mut wanted, self.cache.visible_pages(self.scroll.visible()));
        wanted
    }

    /// Sends the reads the viewport needs and cancels the ones it doesn't.
    fn load_pages(&mut self, cx: &mut Context<Self>) {
        let wanted = self.wanted();
        self.load_wanted(&wanted, cx);
    }

    fn load_wanted(&mut self, wanted: &[u64], cx: &mut Context<Self>) {
        if self.closed {
            return;
        }
        // The source is told its sort first, or the view resets, once the
        // update ends (`sort`): that plans the reads.
        #[cfg(feature = "sort")]
        if self.sort_holds_reads() {
            return;
        }
        let visible = self.cache.visible_pages(self.scroll.visible());
        // The copy's next turn, if a page it waits on is in the cache now,
        // and the pages it would read (`copy`).
        #[cfg(feature = "copy")]
        {
            self.copy_wake(cx);
            let wants = self.copy_wants(wanted);
            self.cache.set_copy_wants(wants);
        }
        let plan = self.cache.plan(wanted, visible);
        for request in plan.cancel {
            self.delegate.cancel(request, cx);
        }
        // Re-reads answered with a page when sent (`live`): landed once
        // every read of the plan has started, then planned after once.
        #[cfg(feature = "live")]
        let mut ready = Vec::new();
        // With `copy`, the copy's granted reads go after the visible pages'
        // re-reads, before prefetch.
        #[cfg(not(feature = "copy"))]
        let fetch = plan.fetch;
        #[cfg(feature = "copy")]
        let (fetch, later) = {
            let mut fetch = plan.fetch;
            let later = fetch.split_off(plan.copy_at.min(fetch.len()));
            (fetch, later)
        };
        for page in fetch {
            #[cfg(feature = "live")]
            ready.extend(self.fetch_page(page, cx));
            #[cfg(not(feature = "live"))]
            self.fetch_page(page, cx);
        }
        #[cfg(feature = "copy")]
        {
            let granted = self.cache.take_copy_grant(plan.copy);
            self.start_copy_reads(&granted, cx);
            for page in later {
                #[cfg(feature = "live")]
                ready.extend(self.fetch_page(page, cx));
                #[cfg(not(feature = "live"))]
                self.fetch_page(page, cx);
            }
        }
        #[cfg(feature = "live")]
        if !ready.is_empty() {
            for (page, request, rows) in ready {
                #[cfg(feature = "custom-cells")]
                self.note_flashes(page, request, &rows, cx);
                let bytes = rows.heap_bytes();
                self.cache.loaded(page, request, rows, bytes, wanted);
                self.undecide_tooltip(self.cache.rows_of(page));
            }
            cx.notify();
            // Following: the pin moves on to the rows landed, and the new
            // view's pages are wanted instead.
            #[cfg(feature = "follow")]
            let pinned = self.pin_and_want(cx);
            #[cfg(feature = "follow")]
            let wanted = pinned.as_deref().unwrap_or(wanted);
            // Pages stale again (or still waiting for a slot) are read now,
            // unless a drag moved on.
            if self.drag.is_none() || self.drag_resting {
                self.load_wanted(wanted, cx);
            }
        }
    }

    /// Sends `page`'s read, a plan's fetch, answered on a task of its own.
    /// With `live`, a re-read answered with its page when sent is returned
    /// instead, to land once every read of the plan has started.
    #[inline(always)]
    fn fetch_page(
        &mut self,
        page: u64,
        cx: &mut Context<Self>,
    ) -> Option<(u64, D::Request, D::Page)> {
        #[cfg_attr(not(feature = "live"), expect(unused_mut))]
        let (request, mut result) = self.delegate.load_page(self.cache.rows_of(page), cx);
        #[cfg(feature = "live")]
        let reread = self.cache.is_loaded(page);
        self.cache.started(page, request);
        #[cfg(feature = "live")]
        if reread && let Some(answer) = answered(&mut result) {
            match answer {
                Ok(rows) => return Some((page, request, rows)),
                // A failure or a refusal lands from a task, as before: a
                // host retrying on `ReadFailed` mustn't loop in one turn.
                Err(error) => result = Box::pin(std::future::ready(Err(error))),
            }
        }
        cx.spawn(async move |this, cx| {
            let result = result.await;
            let _ = this.update(cx, |this, cx| this.page_done(page, request, result, cx));
        })
        .detach();
        None
    }

    fn page_done(
        &mut self,
        page: u64,
        request: D::Request,
        result: Result<D::Page, PageError>,
        cx: &mut Context<Self>,
    ) {
        if self.closed {
            return;
        }
        #[cfg_attr(not(feature = "follow"), expect(unused_mut))]
        let mut wanted = self.wanted();
        match result {
            Ok(rows) => {
                #[cfg(all(feature = "live", feature = "custom-cells"))]
                self.note_flashes(page, request, &rows, cx);
                let bytes = rows.heap_bytes();
                self.cache.loaded(page, request, rows, bytes, &wanted);
                self.undecide_tooltip(self.cache.rows_of(page));
            }
            Err(PageError::Cancelled) => self.cache.cancelled(page, request),
            Err(PageError::Failed {
                message,
                read_failure,
            }) => {
                self.cache.failed(page, request, message);
                if read_failure {
                    cx.emit(TallTableEvent::ReadFailed);
                }
            }
        }
        // Following: the pin moves on to the rows landed.
        #[cfg(feature = "follow")]
        if let Some(pinned) = self.pin_and_want(cx) {
            wanted = pinned;
        }
        // A drag still moving: its settle loads what's next. Without it, a
        // read landing (one is nearly always out under a feed) would start
        // reads of the pages the drag only passes.
        #[cfg(feature = "live")]
        if self.drag.is_some() && !self.drag_resting {
            // A copy waiting on this page goes on (`copy`): no plan wakes it.
            #[cfg(feature = "copy")]
            self.copy_wake(cx);
            cx.notify();
            return;
        }
        self.load_wanted(&wanted, cx);
        cx.notify();
    }

    fn on_scroll_wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let row_h = self.sizes().row();
        let delta = event.delta.pixel_delta(row_h);
        let (mut dx, mut dy) = (f32::from(delta.x), f32::from(delta.y));
        // A mouse wheel with Shift scrolls sideways.
        if event.modifiers.shift && dx == 0.0 {
            (dx, dy) = (dy, 0.0);
        }
        // GPUI's deltas move the content: negative y scrolls down.
        self.scroll_by(f64::from(-dy) / f64::from(f32::from(row_h)), -dx, cx);
    }

    fn page_rows(&self) -> f64 {
        (self.scroll.viewport_rows() - 1.0).max(1.0)
    }

    pub(crate) fn line_up(&mut self, _: &LineUp, _: &mut Window, cx: &mut Context<Self>) {
        self.scroll_by(-1.0, 0.0, cx);
    }

    pub(crate) fn line_down(&mut self, _: &LineDown, _: &mut Window, cx: &mut Context<Self>) {
        self.scroll_by(1.0, 0.0, cx);
    }

    pub(crate) fn page_up(&mut self, _: &PageUp, _: &mut Window, cx: &mut Context<Self>) {
        self.scroll_by(-self.page_rows(), 0.0, cx);
    }

    pub(crate) fn page_down(&mut self, _: &PageDown, _: &mut Window, cx: &mut Context<Self>) {
        self.scroll_by(self.page_rows(), 0.0, cx);
    }

    pub(crate) fn scroll_to_top(
        &mut self,
        _: &ScrollToTop,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scroll_to_fraction(0.0, cx);
    }

    pub(crate) fn scroll_to_end(
        &mut self,
        _: &ScrollToEnd,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scroll_to_fraction(1.0, cx);
    }

    /// The vertical thumb, in pixels from the body's top.
    fn vertical_thumb(&self) -> scroll::Thumb {
        scroll::thumb(
            f32::from(self.viewport().height),
            self.scroll.viewport_rows(),
            self.scroll.rows() as f64,
            self.scroll.fraction(),
            MIN_THUMB,
        )
    }

    /// The horizontal thumb, in pixels from the cells' left edge (with
    /// `pin`, from the run's edge, the track the view right of it over the
    /// content right of it: the same fraction of the same range).
    fn horizontal_thumb(&self) -> scroll::Thumb {
        let max = self.max_scroll_x();
        #[cfg(feature = "pin")]
        let (track, view, content) = {
            let (track, content) = self.place().track(self.cells_width(), self.content_width());
            (track, track, content)
        };
        #[cfg(not(feature = "pin"))]
        let (track, view, content) = (self.cells_width(), self.cells_width(), self.content_width());
        scroll::thumb(
            track,
            f64::from(view),
            f64::from(content),
            if max > 0.0 {
                f64::from(self.scroll_x / max)
            } else {
                0.0
            },
            MIN_THUMB,
        )
    }

    /// A press on a scrollbar track: on the thumb, grabs it where pressed;
    /// elsewhere, centers the thumb there first (a jump), then grabs it.
    fn press_track(&mut self, vertical: bool, position: Point<Pixels>, cx: &mut Context<Self>) {
        let (thumb, along) = if vertical {
            (
                self.vertical_thumb(),
                f32::from(position.y - self.body.origin.y),
            )
        } else {
            (
                self.horizontal_thumb(),
                f32::from(position.x - self.body.origin.x)
                    - self.gutter_width()
                    - self.place().edge(),
            )
        };
        let grab = if (thumb.offset..thumb.offset + thumb.length).contains(&along) {
            along - thumb.offset
        } else {
            thumb.length / 2.0
        };
        self.drag = Some(if vertical {
            Drag::Vertical { grab }
        } else {
            Drag::Horizontal { grab }
        });
        self.drag_to(position, cx);
    }

    fn drag_to(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        match self.drag {
            Some(Drag::Vertical { grab }) => {
                let thumb = self.vertical_thumb();
                let offset = f32::from(position.y - self.body.origin.y) - grab;
                let track = f32::from(self.viewport().height);
                self.scroll_to_fraction(scroll::fraction_at(track, thumb.length, offset), cx);
            }
            Some(Drag::Horizontal { grab }) => {
                let thumb = self.horizontal_thumb();
                let edge = self.place().edge();
                let offset =
                    f32::from(position.x - self.body.origin.x) - self.gutter_width() - edge - grab;
                // With `pin`, the track right of the run.
                #[cfg(feature = "pin")]
                let track = (self.cells_width() - edge).max(0.0);
                #[cfg(not(feature = "pin"))]
                let track = self.cells_width();
                let fraction = scroll::fraction_at(track, thumb.length, offset);
                let scroll_x = fraction as f32 * self.max_scroll_x();
                self.scroll_by(0.0, scroll_x - self.scroll_x, cx);
            }
            None => {}
        }
    }

    /// The place column `index` is drawn at (`find`, `popover`,
    /// `header-icon`, `resize`).
    #[cfg(any(
        feature = "find",
        feature = "popover",
        feature = "header-icon",
        feature = "resize"
    ))]
    pub(super) fn place_of(&self, index: usize) -> Option<usize> {
        (0..self.columns.len()).find(|&place| self.columns[place].index(place) == index)
    }

    /// The cell at `position` (window coordinates), if it's on one.
    fn cell_at(&self, position: Point<Pixels>) -> Option<(u64, usize)> {
        let x = f32::from(position.x - self.body.origin.x) - self.gutter_width();
        let y = f32::from(position.y - self.body.origin.y);
        if !(0.0..self.cells_width()).contains(&x)
            || !(0.0..f32::from(self.viewport().height)).contains(&y)
        {
            return None;
        }
        let row = (self.scroll.top() + f64::from(y / f32::from(self.sizes().row()))).floor() as u64;
        let x = self.place().content_x(x, self.scroll_x);
        let column = self
            .columns
            .iter()
            .position(|column| (column.x..column.x + column.width).contains(&x))?;
        (row < self.scroll.rows()).then_some((row, column))
    }

    /// Scrolls the column at `place` into view sideways the least distance
    /// (`select`'s keys, `find`'s landing), through the base's scroll path;
    /// a pinned column is in view (`pin`), a hidden one has nowhere to be
    /// brought (`hide`).
    #[cfg(any(feature = "select", feature = "find"))]
    fn column_into_view(&mut self, place: usize, cx: &mut Context<Self>) {
        let Some(column) = self.columns.get(place) else {
            return;
        };
        #[cfg(feature = "hide")]
        if !column.shown() {
            return;
        }
        let x = self.place().into_view(
            place,
            column.x,
            column.width,
            self.scroll_x,
            self.cells_width(),
        );
        if x != 0.0 {
            self.scroll_by(0.0, x, cx);
        }
    }

    /// The pointer moved over the cells. A new cell starts the tooltip's
    /// delay or, while a tooltip shows (or just went), is looked at at once.
    /// Nothing redraws until the pointer has rested.
    fn hover_at(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        // No tooltip during a column drag.
        #[cfg(feature = "resize")]
        if self.resizing.is_some() {
            return;
        }
        // Nor while a drag selects.
        #[cfg(feature = "select")]
        if self.is_selecting() {
            return;
        }
        // Nor while a drag moves columns.
        #[cfg(feature = "reorder")]
        if self.is_moving() {
            return;
        }
        let cell = self.cell_at(position);
        // Off the rows, the footer's cell (`footer`; none without it).
        let (cell, footer) = match cell {
            Some(cell) => (Some(cell), false),
            None => (
                self.footer_place_at(position)
                    .flatten()
                    .map(|place| (0, place)),
                true,
            ),
        };
        let same = cell.map(|cell| (cell, footer))
            == self
                .hover
                .as_ref()
                .map(|hover| ((hover.row, hover.column), hover.is_footer()));
        if same {
            return;
        }
        let showing = self
            .hover
            .as_ref()
            .is_some_and(|hover| hover.tooltip.is_some());
        let warm = showing || self.tooltip_grace.is_some();
        self.hide_tooltip(cx);
        let Some((row, column)) = cell else {
            return;
        };
        let mut hover = Hover {
            row,
            column,
            rested: warm,
            decided: false,
            tooltip: None,
            _rest: None,
            #[cfg(feature = "footer")]
            footer,
        };
        if warm {
            cx.notify();
        } else {
            hover._rest = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(TOOLTIP_DELAY).await;
                let _ = this.update(cx, |this, cx| {
                    if let Some(hover) = this
                        .hover
                        .as_mut()
                        .filter(|hover| (hover.row, hover.column) == (row, column))
                    {
                        hover.rested = true;
                        cx.notify();
                    }
                });
            }));
        }
        self.hover = Some(hover);
        // The cue follows the pointer at once (`popover`).
        #[cfg(feature = "popover")]
        if self.popover_state.cue.is_some() {
            cx.notify();
        }
    }

    /// The pointer left the cells or went to another: the tooltip goes, and
    /// the next one within [`TOOLTIP_GRACE`] shows at once.
    pub(crate) fn hide_tooltip(&mut self, cx: &mut Context<Self>) {
        // The hovered cell's cue goes with it (`popover`).
        #[cfg(feature = "popover")]
        if self.hover.is_some() && self.popover_state.cue.is_some() {
            cx.notify();
        }
        if self
            .hover
            .take()
            .is_some_and(|hover| hover.tooltip.is_some())
        {
            self.tooltip_grace = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(TOOLTIP_GRACE).await;
                let _ = this.update(cx, |this, _| this.tooltip_grace = None);
            }));
            cx.notify();
        }
    }

    /// A page landed over `rows`, or the rows changed: the hovered cell
    /// there may draw another value or none, so its tooltip is decided
    /// again at the next frame, from what that frame draws.
    fn undecide_tooltip(&mut self, rows: std::ops::Range<u64>) {
        // The open popover's text and the cues there too (`popover`).
        #[cfg(feature = "popover")]
        self.undecide_popover(&rows);
        // The footer's cell is no row's (`footer`).
        #[cfg(feature = "footer")]
        let rows = if self.hover.as_ref().is_some_and(|hover| hover.footer) {
            0..0
        } else {
            rows
        };
        if let Some(hover) = self
            .hover
            .as_mut()
            .filter(|hover| rows.contains(&hover.row))
        {
            hover.decided = false;
        }
    }

    /// Decides the hovered cell's tooltip, once the pointer has rested and
    /// its page is loaded (a page landing redraws, so it's decided then).
    /// Decided again (`undecide_tooltip`), it keeps its view while its text
    /// is the same, and goes while its row has no page to draw.
    fn decide_tooltip(&mut self, window: &mut Window, cx: &mut App) {
        let Some(hover) = self.hover.as_mut() else {
            return;
        };
        // None while a popover is open, and decided again once it closes
        // (`popover`).
        #[cfg(feature = "popover")]
        if self.popover_state.open.is_some() {
            hover.tooltip = None;
            hover.decided = false;
            return;
        }
        if !hover.rested || hover.decided {
            return;
        }
        // The footer's values have no page (`footer`).
        let on_row = !hover.is_footer();
        if on_row && !matches!(self.cache.row(hover.row), RowState::Loaded(..)) {
            hover.tooltip = None;
            return;
        }
        let Some(hover) = self.hover.as_ref() else {
            return;
        };
        let text = if hover.is_footer() {
            self.footer_tooltip_text(hover.column, window)
        } else {
            self.tooltip_text(hover.row, hover.column, window)
        };
        let shown = hover.tooltip.as_ref().map(|(text, _)| text);
        let tooltip = match text {
            Some(text) if shown == Some(&text) => hover.tooltip.clone(),
            Some(text) => Some((text.clone(), self.tooltip_view(text, window, cx))),
            None => None,
        };
        if let Some(hover) = self.hover.as_mut() {
            hover.decided = true;
            hover.tooltip = tooltip;
        }
    }

    /// A long text's cell, from the start of its value alone: what
    /// [`cell_text`] gives for as many of its characters as the cell could
    /// show at the narrowest advance, where the cut `cells_text` makes of
    /// them is the cut it would make of the whole value, so the cell draws
    /// the same glyphs without the whole value copied and shaped each frame
    /// (`docs/DECISIONS.md`, "Features", 2026-11-21). `None` for any other
    /// cell, drawn from [`shown_text`]: a value that isn't text, a text
    /// short enough, one cut in the middle (which reads its end too), and
    /// one whose start doesn't prove the cut (glyphs with no advance). The
    /// proof is in the glyphs' font and size, the paint's in every host
    /// that renders `TallTable` (as `drawn_text`'s is).
    fn bounded_text(
        &self,
        column: &LaidOutColumn,
        value: &CellValue<'_>,
        window: &Window,
        cx: &App,
    ) -> Option<String> {
        let CellValue::Text(text) = value else {
            return None;
        };
        #[cfg(test)]
        if self.unbounded_text {
            return None;
        }
        let font_size = f32::from(self.glyphs.font_size);
        // The paint's content box (its padding, at the window's rem) and a
        // margin of one em: the box here isn't snapped to device pixels as
        // the paint's is (under a pixel apart), and the whole value's last
        // glyph may be shaped a little narrower with a neighbor than at the
        // bound's end.
        let pad = f32::from(cell_pad(self.sizes()).to_pixels(window.rem_size()));
        let room = column.width - 2.0 * pad + font_size;
        #[cfg(test)]
        let advance = self.bound_advance_ems;
        #[cfg(not(test))]
        let advance = BOUND_ADVANCE_EMS;
        if font_size <= 0.0
            || room <= 0.0
            || matches!(column.kind, CellKind::Integer | CellKind::Decimal)
        {
            return None;
        }
        let chars = (room / (font_size * advance)) as usize + 1;
        // Bytes first: a text of at most `chars` bytes has no more
        // characters, and most cells stop here.
        if text.len() <= chars {
            return None;
        }
        let (end, _) = text.char_indices().nth(chars)?;
        let start = cell_text(column, CellValue::Text(text[..end].into()));
        // The paint cuts a text whose shaped line is wider than its box, at
        // the first character whose advances, summed from the start, pass
        // the box (`truncate_line`): both read the start alone once it's
        // wider than the box by each measure, and a box no wider than
        // `room` is passed sooner (the cue's, the view's edge).
        let cut_in_start = self.text_width(start.clone().into(), window) > room
            && cx
                .text_system()
                .line_wrapper(self.glyphs.font.clone(), self.glyphs.font_size)
                .truncation_range(
                    &start,
                    px(room),
                    crate::cells_text::ELLIPSIS,
                    TruncateFrom::End,
                )
                .is_some();
        #[cfg(test)]
        if cut_in_start {
            self.bounded.set(self.bounded.get() + 1);
        }
        cut_in_start.then_some(start)
    }

    /// The exact value of a cell that's rounded, shown on one line, or cut,
    /// as a tooltip's text. A cut is found by shaping this one cell's text,
    /// as GPUI does to decide it.
    fn tooltip_text(&self, row: u64, column: usize, window: &Window) -> Option<SharedString> {
        let RowState::Loaded(page, index) = self.cache.row(row) else {
            return None;
        };
        let laid_out = self.columns.get(column)?;
        // A page reads a column by its index (`reorder`).
        let column = laid_out.index(column);
        let value = page.value(index, column)?;
        if value == CellValue::Null {
            return None;
        }
        let exact = value.to_string();
        // A date at its form opens it where its value isn't its period's
        // start, or its paint cuts it (`format`): a period's start is only
        // dressed. One drawn as written is judged as the base's text is.
        #[cfg(feature = "format")]
        if let Some(Some(date)) = laid_out.date.as_ref().and_then(|date| date.show(&value)) {
            let cut =
                self.text_width(date.text.into(), window) > laid_out.width - self.sizes().padding();
            // A text that reads is short: no cap to cut it at.
            return (!date.start || cut).then(|| exact.into());
        }
        // A formatted text that fits opens it only where the format
        // rounded the value (`format`): one only dressed (`9.420`, `+0.37`)
        // opens none. A fallback is judged as the base's text is.
        #[cfg(feature = "format")]
        let rounded = match self
            .glyphs
            .fit_format(laid_out, self.sizes(), page, index, column, &value)
            .zip(laid_out.format.as_ref())
        {
            Some((text, format)) if !format.rounded(&text, &value) => return None,
            Some(_) => true,
            None => false,
        };
        let shown = cell_text(laid_out, value);
        // `shown` has no line breaks (`cell_text`).
        let cut = shown == exact
            && self.text_width(shown.clone().into(), window)
                > laid_out.width - self.sizes().padding();
        // A fitted text the format rounded opens it, whatever the
        // automatic format's text would have (`format`).
        #[cfg(feature = "format")]
        let cut = cut || rounded;
        if shown == exact && !cut {
            return None;
        }
        Some(match exact.char_indices().nth(TOOLTIP_CHARS) {
            Some((end, _)) => format!("{}…", &exact[..end]).into(),
            None => exact.into(),
        })
    }

    /// `text` as a tooltip.
    fn tooltip_view(&self, content: SharedString, window: &mut Window, cx: &mut App) -> AnyView {
        // Wrapped in a width-capped block: gpui-kit's tooltip lays its text
        // out in a flex row, so a `max_w` on the tooltip itself didn't wrap
        // it, and a long value drew as one more row across the table.
        Tooltip::element(move |_, _| {
            div()
                .max_w(px(TOOLTIP_MAX_WIDTH))
                .whitespace_normal()
                .py_0p5()
                .child(content.clone())
        })
        // Above gpui-kit's `shadow_md`: over dense rows, especially in the
        // dark theme, the popover surface alone blended into the cells.
        .shadow_lg()
        .build(window, cx)
    }

    /// `text`'s width in the cells' font, shaped as GPUI draws it. One
    /// line: `shape_line` asserts there's no `\n`.
    fn text_width(&self, text: SharedString, window: &Window) -> f32 {
        let run = TextRun {
            len: text.len(),
            font: self.glyphs.font.clone(),
            color: black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let width = window
            .text_system()
            .shape_line(text, self.glyphs.font_size, &[run], None)
            .width;
        f32::from(width)
    }

    /// The hovered cell's tooltip, beside the cell, above everything.
    fn render_tooltip(&self) -> Option<Deferred> {
        #[cfg(feature = "popover")]
        if self.popover_state.open.is_some() {
            return None;
        }
        let (_, view) = self.hover.as_ref()?.tooltip.as_ref()?;
        let cell = self.tooltip_cell()?;
        Some(
            deferred(TooltipPositioner::new(cell).child(view.clone()))
                .with_priority(TOOLTIP_PRIORITY),
        )
    }

    /// The hovered cell, in window pixels, as the tooltip is placed beside
    /// it: with `pin`, a scrolled cell's part right of the run.
    #[inline(always)]
    fn tooltip_cell(&self) -> Option<Bounds<Pixels>> {
        let hover = self.hover.as_ref()?;
        #[cfg(feature = "footer")]
        if hover.footer {
            return self.footer_cell_bounds(hover.column);
        }
        let column = self.columns.get(hover.column)?;
        if !self.scroll.visible().contains(&hover.row) {
            return None;
        }
        let row_h = self.sizes().row();
        #[cfg(feature = "pin")]
        let (left, width) = {
            let place = self.place();
            let left = place.left(hover.column, column.x, self.scroll_x);
            if place.holds(hover.column) {
                (left, column.width)
            } else {
                let visible = left.max(place.edge);
                (visible, column.width - (visible - left))
            }
        };
        #[cfg(not(feature = "pin"))]
        let (left, width) = (column.x - self.scroll_x, column.width);
        let origin = point(
            self.body.origin.x + px(self.gutter_width() + left),
            self.body.origin.y
                + px((self.scroll.offset_of(hover.row) * f64::from(f32::from(row_h))) as f32),
        );
        Some(Bounds::new(origin, size(px(width), row_h)))
    }

    /// A layer over the columns, from the gutter's edge to the vertical
    /// scrollbar, clipped: the header's names, and with `group-headers` its
    /// groups. With `pin`, `split_layer`'s two regions.
    #[cfg(not(feature = "pin"))]
    #[inline(always)]
    fn columns_layer(&self, children: impl IntoIterator<Item = impl IntoElement>) -> Div {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(self.gutter_width()))
            .right(Scrollbar::width())
            .overflow_hidden()
            .children(children)
    }

    /// Every column scrolls (without `pin`).
    #[cfg(not(feature = "pin"))]
    #[inline(always)]
    fn place(&self) -> Place {
        Place
    }

    /// The footer row's height: none without `footer`. A stand-in for
    /// `footer`'s, so each site that ends the rows at its top is written
    /// once.
    #[cfg(not(feature = "footer"))]
    #[inline(always)]
    fn footer_height(&self) -> f32 {
        0.0
    }

    /// The viewport's height less the footer: nothing without `footer`
    /// (its stand-in, as `footer_height`).
    #[cfg(not(feature = "footer"))]
    #[inline(always)]
    fn footer_subtracted(&self) -> f32 {
        0.0
    }

    /// Off the footer everywhere without `footer` (its stand-in).
    #[cfg(not(feature = "footer"))]
    #[inline(always)]
    fn footer_place_at(&self, _: Point<Pixels>) -> Option<Option<usize>> {
        None
    }

    /// No footer value's tooltip without `footer` (its stand-in).
    #[cfg(not(feature = "footer"))]
    #[inline(always)]
    fn footer_tooltip_text(&self, _: usize, _: &Window) -> Option<SharedString> {
        None
    }

    /// Visible columns: those overlapping the cells area at `scroll_x`
    /// (with `pin`, a pinned one, or a scrolled one right of the run).
    #[cfg(not(feature = "pin"))]
    fn visible_columns(&self) -> impl Iterator<Item = (usize, &LaidOutColumn)> {
        let (left, right) = (self.scroll_x, self.scroll_x + self.cells_width());
        self.columns.iter().enumerate().filter(move |(_, column)| {
            // Never one at no width (`hide`).
            #[cfg(feature = "hide")]
            if column.width <= 0.0 {
                return false;
            }
            column.x + column.width > left && column.x < right
        })
    }

    #[cfg(feature = "pin")]
    fn visible_columns(&self) -> impl Iterator<Item = (usize, &LaidOutColumn)> {
        let (place, scroll_x, cells_width) = (self.place(), self.scroll_x, self.cells_width());
        self.columns
            .iter()
            .enumerate()
            .filter(move |(index, column)| {
                place.visible(*index, column.x, column.width, scroll_x, cells_width)
            })
    }

    /// Emits [`TallTableEvent::Filled`] for the frames where the viewport becomes
    /// fully loaded.
    fn track_filled(&mut self, filled: bool, cx: &mut Context<Self>) {
        let became_filled = filled && !self.filled;
        self.filled = filled;
        if became_filled {
            let first = std::mem::take(&mut self.first_fill_pending);
            cx.emit(TallTableEvent::Filled { first });
        }
    }

    fn render_header(&mut self, cx: &App) -> Div {
        let theme = cx.theme();
        #[cfg(all(test, feature = "reorder"))]
        self.move_drawn.take();
        // The gap under the pointer now, which the line draws and the
        // release takes (`reorder`).
        #[cfg(feature = "reorder")]
        self.refresh_gap();
        let sizes = self.sizes();
        #[cfg(feature = "select")]
        let (_, selected) = self.selected_lines();
        #[cfg(all(test, feature = "select"))]
        {
            self.selection_state.drawn.header = self
                .visible_columns()
                .map(|(index, _)| index)
                .filter(|index| {
                    selected
                        .as_ref()
                        .is_some_and(|columns| columns.contains(index))
                })
                .collect();
        }
        #[cfg(all(test, feature = "sort"))]
        let header_padding = std::cell::RefCell::new(Vec::new());
        #[cfg(all(test, feature = "header-icon"))]
        let header_names = std::cell::RefCell::new(Vec::new());
        let place = self.place();
        let cells = self.visible_columns().map(|(index, column)| {
            let cell = div();
            // A selected column's header, in the selection's tint.
            #[cfg(feature = "select")]
            let cell = cell.when(
                selected
                    .as_ref()
                    .is_some_and(|columns| columns.contains(&index)),
                |cell| cell.bg(theme.table_active),
            );
            let cell = padded(
                cell.absolute()
                    .top_0()
                    .h_full()
                    .left(px(place.layer_left(index, column.x, self.scroll_x)))
                    .w(px(column.width)),
                sizes,
            );
            // A name starts after its icon's badge and gap (`header-icon`):
            // after the padding, which sets both sides.
            #[cfg(feature = "header-icon")]
            let cell = cell.when_some(self.icon_room(index, column), |cell, room| {
                cell.pl(px(sizes.padding() / 2.0 + room))
            });
            // A sortable name ends at its arrow's gap (`sort`): after
            // the padding, which sets both sides.
            #[cfg(feature = "sort")]
            #[cfg_attr(not(test), expect(unused_mut))]
            let mut cell = cell.when_some(self.arrow_room(index, column), |cell, room| {
                cell.pr(px(sizes.padding() / 2.0 + room))
            });
            // The padding the cell ends up with, for the tests.
            #[cfg(all(test, feature = "sort"))]
            header_padding
                .borrow_mut()
                .push((index, cell.style().padding.right));
            // Lifted by a drag: its text dimmed (`reorder`).
            #[cfg(feature = "reorder")]
            let cell = cell.when(self.lifted(index), |cell| {
                cell.text_color(theme.muted_foreground)
            });
            let cell = cell
                .line_height(sizes.row())
                .when(column.kind.numeric(), |cell| cell.text_right())
                .truncate()
                .child(header_text(column.header()));
            // Where the name starts and how it's aligned, for the tests.
            #[cfg(all(test, feature = "header-icon"))]
            let cell = {
                let mut cell = cell;
                let style = cell.style();
                header_names.borrow_mut().push((
                    column.index(index),
                    style.padding.left,
                    style.text.text_align,
                ));
                cell
            };
            #[cfg(feature = "pin")]
            let cell = (place.holds(index), cell);
            cell
        });
        // With `pin`, the pinned columns' region and the scrolled ones'.
        #[cfg(not(feature = "pin"))]
        let layer = self.columns_layer(cells);
        #[cfg(feature = "pin")]
        let layer = {
            let (pinned, scrolled): (Vec<_>, Vec<_>) = cells.partition(|(holds, _)| *holds);
            self.split_layer(
                place,
                pinned.into_iter().map(|(_, cell)| cell),
                scrolled.into_iter().map(|(_, cell)| cell),
            )
        };
        // The names in the bottom row, under the groups' (`group-headers`).
        #[cfg(feature = "group-headers")]
        let layer = self.in_names_row(layer);
        #[cfg(not(feature = "group-headers"))]
        let height = sizes.row();
        // A row a level, and the names' (`group-headers`).
        #[cfg(feature = "group-headers")]
        let height = sizes.row() * (self.group_rows() + 1) as f32;
        let header = div()
            .relative()
            .flex_shrink_0()
            .h(height)
            .bg(theme.tokens.table_head)
            .text_color(theme.table_head_foreground)
            .border_b_1()
            .border_color(theme.border)
            .child(layer);
        #[cfg(all(feature = "group-headers", feature = "select"))]
        let header = header.children(self.render_groups(selected.as_ref(), cx));
        #[cfg(all(feature = "group-headers", not(feature = "select")))]
        let header = header.children(self.render_groups(cx));
        #[cfg(all(test, feature = "sort"))]
        {
            self.sort_state.header_padding = header_padding.into_inner();
        }
        #[cfg(all(test, feature = "header-icon"))]
        {
            self.icon_state.header_names = header_names.into_inner();
        }
        header
    }

    fn render_body(&mut self, window: &Window, cx: &mut Context<Self>) -> Div {
        #[cfg(test)]
        self.bounded.set(0);
        let sizes = self.sizes();
        let row_h = sizes.row();
        let gutter = self.gutter_width();
        let visible = self.scroll.visible();
        let place = self.place();
        let columns: Vec<(usize, LaidOutColumn)> = self
            .visible_columns()
            .map(|(index, column)| (index, column.clone()))
            .collect();
        #[cfg(all(test, feature = "pin"))]
        {
            self.pin_state.drawn = columns
                .iter()
                .map(|(index, column)| (*index, place.left(*index, column.x, self.scroll_x)))
                .collect();
        }

        let (mut loaded, mut pending, mut failed) = (0u64, 0u64, 0u64);
        let mut row_backgrounds = Vec::new();
        let mut gutter_cells = Vec::new();
        let mut cells = Vec::new();
        // The loaded cells' text, drawn by one element a region.
        let mut texts = Vec::new();
        // The pinned columns' cells and text, and a failed row's message,
        // which spans both regions (`pin`).
        #[cfg(feature = "pin")]
        let (mut pinned_cells, mut pinned_texts, mut spanning) =
            (Vec::new(), Vec::new(), Vec::new());
        let mut last_cell = None;
        let probe_frames = self.probe_frames;
        let mut cell_probes = self.probe_cells.then(Vec::new);
        // The jump's mark, unless the jump selected (`select`).
        #[cfg(feature = "select")]
        let marked = self.drawn_mark();
        #[cfg(not(feature = "select"))]
        let marked = self.marked;
        // The selected rows, whose gutter cells are tinted (`select`).
        #[cfg(feature = "select")]
        let (selected_rows, _) = self.selected_lines();
        #[cfg(all(test, feature = "select"))]
        self.selection_state.drawn.gutter.clear();
        // The fills and bars, in the cells layer's coordinates, painted
        // under the cells' text in this order (`docs/DECISIONS.md`, "Features").
        #[cfg(feature = "custom-cells")]
        let mut quads: Vec<PaintQuad> = Vec::new();
        #[cfg(all(feature = "custom-cells", feature = "pin"))]
        let mut pinned_quads: Vec<PaintQuad> = Vec::new();
        // The flashes' clock, read once a frame while any is live, and
        // whether this frame draws one.
        #[cfg(all(feature = "live", feature = "custom-cells"))]
        let flash_now = (!self.flashes.is_empty()).then(|| {
            let now = self.flashes.now(cx);
            self.flashes.expire(now);
            now
        });
        #[cfg(all(feature = "live", feature = "custom-cells"))]
        let reduce_motion = cx.reduce_motion();
        #[cfg(all(feature = "live", feature = "custom-cells"))]
        let mut flash_drawn = false;
        // Each column's cells drawn as written, its form set (`format`).
        #[cfg(feature = "format")]
        let mut as_written = vec![0; self.column_info.len()];
        {
            let theme = cx.theme();
            #[cfg(feature = "custom-cells")]
            let paints: Vec<paint::ColumnPaint> = columns
                .iter()
                .map(|(place, column)| {
                    paint::ColumnPaint::resolve(&self.column_info[column.index(*place)], theme)
                })
                .collect();
            #[cfg(feature = "custom-cells")]
            let frame_paint = {
                #[cfg_attr(not(test), expect(unused_mut))]
                let mut frame = paint::FramePaint::resolve(theme);
                #[cfg(test)]
                {
                    frame.control = self.paint_control;
                }
                frame
            };
            for row in visible.clone() {
                let top = px((self.scroll.offset_of(row) * f64::from(f32::from(row_h))) as f32);
                row_backgrounds.push(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(top)
                        .h(row_h)
                        .border_b_1()
                        .border_color(theme.table_row_border)
                        .when(row % 2 == 1, |row| row.bg(theme.table_even))
                        .when(marked == Some(row), |row| row.bg(theme.table_active)),
                );
                let gutter_cell = div();
                // A selected row's number, in the selection's tint.
                #[cfg(feature = "select")]
                let gutter_cell = {
                    let selected = selected_rows
                        .as_ref()
                        .is_some_and(|rows| rows.contains(&row));
                    #[cfg(test)]
                    if selected {
                        self.selection_state.drawn.gutter.push(row);
                    }
                    gutter_cell.when(selected, |cell| cell.bg(theme.table_active))
                };
                gutter_cells.push(
                    padded(
                        gutter_cell
                            .absolute()
                            .left_0()
                            .w(px(gutter))
                            .top(top)
                            .h(row_h),
                        sizes,
                    )
                    .flex()
                    .items_center()
                    .justify_end()
                    .text_color(theme.muted_foreground)
                    .child(format_count(row + 1)),
                );
                // What the row draws around its cells' fills, for their
                // text's contrast.
                #[cfg(feature = "custom-cells")]
                let row_paint = frame_paint.row(row, marked == Some(row));
                match self.cache.row(row) {
                    RowState::Loaded(page, index) => {
                        loaded += 1;
                        if probe_frames && row + 1 == visible.end {
                            last_cell = page.value(index, 0).map(|value| value.to_string());
                        }
                        #[cfg_attr(not(feature = "custom-cells"), expect(unused_variables))]
                        for (position, (column_index, column)) in columns.iter().enumerate() {
                            // Its left edge in its region (with `pin`, the
                            // pinned columns' or the scrolled ones').
                            let left = place.layer_left(*column_index, column.x, self.scroll_x);
                            // The pinned columns' cells and paint go in
                            // their region (`pin`).
                            #[cfg(feature = "pin")]
                            let pinned = place.holds(*column_index);
                            #[cfg(all(feature = "custom-cells", feature = "pin"))]
                            let quads = if pinned {
                                &mut pinned_quads
                            } else {
                                &mut quads
                            };
                            // A page reads a column by its index (`reorder`).
                            let source = column.index(*column_index);
                            // The random test's control reads the value by
                            // its place.
                            #[cfg(all(test, feature = "reorder"))]
                            let read =
                                if self.reorder_control == crate::reorder::Control::ReadByPlace {
                                    *column_index
                                } else {
                                    source
                                };
                            #[cfg(not(all(test, feature = "reorder")))]
                            let read = source;
                            let value = page.value(index, read).unwrap_or(CellValue::Null);
                            let exact = cell_probes.is_some().then(|| value.to_string());
                            // The cue on the cell it's drawn on, painted with
                            // its text (`popover`).
                            #[cfg(feature = "popover")]
                            let cue = self.cue_in_cell(
                                row,
                                source,
                                theme.muted_foreground,
                                theme.foreground,
                            );
                            // A match of the term, or the current match
                            // (`find`).
                            #[cfg(feature = "find")]
                            let searched = self.searched(page, index, read);
                            #[cfg(feature = "find")]
                            let mark = self.find_mark(row, source, searched.as_deref());
                            #[cfg_attr(not(feature = "custom-cells"), expect(unused_mut))]
                            let mut color = if matches!(value, CellValue::Null) {
                                theme.muted_foreground
                            } else {
                                theme.foreground
                            };
                            #[cfg(feature = "custom-cells")]
                            let drawn = {
                                // A column with no ramp or bar draws no
                                // paint: its page isn't asked, except in a
                                // debug build, which asserts it answers none.
                                let mut drawn =
                                    if paints[position].is_empty() && !cfg!(debug_assertions) {
                                        paint::DrawnPaint::default()
                                    } else {
                                        paint::draw(
                                            page.paint(index, source),
                                            &paints[position],
                                            &frame_paint,
                                            row_paint,
                                            left,
                                            f32::from(top),
                                            column.width,
                                            f32::from(row_h),
                                            sizes,
                                        )
                                    };
                                if let Some((bounds, color)) = drawn.fill {
                                    quads.push(fill(bounds, color));
                                }
                                // A change's flash, over the fill.
                                #[cfg(feature = "live")]
                                if let (Some(now), Some(ramp)) =
                                    (flash_now, paints[position].flash.as_ref())
                                    && let Some((at, opacity)) =
                                        self.flashes.at(row, source, now, reduce_motion)
                                    && let Some(color) = paint::flash_color(ramp, at, opacity)
                                {
                                    drawn.flash = Some(color);
                                    flash_drawn = true;
                                    quads.push(fill(
                                        paint::cell_box(
                                            left,
                                            f32::from(top),
                                            column.width,
                                            f32::from(row_h),
                                        ),
                                        color,
                                    ));
                                }
                                #[cfg(feature = "live")]
                                let covered = drawn.fill.map(|(bounds, _)| bounds).or(drawn
                                    .flash
                                    .map(|_| {
                                        paint::cell_box(
                                            left,
                                            f32::from(top),
                                            column.width,
                                            f32::from(row_h),
                                        )
                                    }));
                                #[cfg(not(feature = "live"))]
                                let covered = drawn.fill.map(|(bounds, _)| bounds);
                                if let Some(bounds) = covered {
                                    // The jump's highlight, which the row
                                    // draws under the cells, over a fill or
                                    // a flash, edged: its tint alone
                                    // vanished on a blue ramp.
                                    if marked == Some(row) {
                                        quads.push(
                                            fill(bounds, theme.table_active)
                                                .border_widths(Edges {
                                                    top: px(1.),
                                                    bottom: px(1.),
                                                    ..Edges::default()
                                                })
                                                .border_color(theme.table_active_border),
                                        );
                                    }
                                }
                                if let Some((bounds, color)) = drawn.bar {
                                    quads.push(fill(bounds, color));
                                }
                                // A NULL keeps its muted color over a fill;
                                // a text ramp's color still sets it.
                                if matches!(value, CellValue::Null) {
                                    drawn.contrast = None;
                                }
                                if let Some(text) = drawn.text.or(drawn.contrast) {
                                    color = text.into();
                                }
                                drawn
                            };
                            // A formatted text that fits, drawn whole
                            // (`format`), or the automatic format: a long
                            // text from its start alone.
                            // A date at its form (`format`), cut at its end
                            // as any text; one that doesn't read, counted.
                            #[cfg(feature = "format")]
                            let date = column.date.as_ref().and_then(|date| date.show(&value));
                            #[cfg(feature = "format")]
                            if matches!(date, Some(None)) {
                                as_written[source] += 1;
                            }
                            #[cfg(feature = "format")]
                            let (text, whole, was_bounded) =
                                match date.flatten().map(|date| date.text).or_else(|| {
                                    self.glyphs
                                        .fit_format(column, sizes, page, index, source, &value)
                                }) {
                                    Some(text) => {
                                        let whole = column.date.is_none();
                                        (text, whole, false)
                                    }
                                    None => {
                                        let bounded = self.bounded_text(column, &value, window, cx);
                                        let was_bounded = bounded.is_some();
                                        (
                                            bounded.unwrap_or_else(|| shown_text(column, value)),
                                            false,
                                            was_bounded,
                                        )
                                    }
                                };
                            #[cfg(not(feature = "format"))]
                            let bounded = self.bounded_text(column, &value, window, cx);
                            #[cfg(not(feature = "format"))]
                            let was_bounded = bounded.is_some();
                            #[cfg(not(feature = "format"))]
                            let text = bounded.unwrap_or_else(|| shown_text(column, value));
                            if let (Some(probes), Some(exact)) = (cell_probes.as_mut(), exact) {
                                // The find on the drawn text, after the cut
                                // `cells_text` makes (`find`).
                                #[cfg(feature = "find")]
                                let found = (mark != crate::find::Mark::None).then(|| {
                                    let drawn = crate::cells_text::drawn_text(
                                        &text.clone().into(),
                                        column.width,
                                        matches!(
                                            column.kind,
                                            CellKind::Integer | CellKind::Decimal
                                        ),
                                        #[cfg(feature = "format")]
                                        whole,
                                        cell_pad(sizes),
                                        #[cfg(feature = "popover")]
                                        cue.as_ref(),
                                        &self.glyphs.font,
                                        self.glyphs.font_size,
                                        window,
                                        cx,
                                    );
                                    crate::find::highlight(
                                        mark == crate::find::Mark::Current,
                                        searched.as_deref(),
                                        &drawn,
                                        self.find_state.term.as_deref().unwrap_or_default(),
                                    )
                                });
                                probes.push(CellProbe {
                                    row,
                                    column: *column_index,
                                    // The whole shown text, as before a
                                    // long text was drawn from its start.
                                    shown: if was_bounded {
                                        cell_text(column, CellValue::Text(exact.as_str().into()))
                                    } else {
                                        text.clone()
                                    },
                                    exact,
                                    #[cfg(feature = "custom-cells")]
                                    paint: drawn.probe(left),
                                    #[cfg(feature = "find")]
                                    found: found.flatten().map(|found| match found {
                                        crate::find::Found::Ranges(ranges) => {
                                            crate::FoundProbe::Ranges(ranges)
                                        }
                                        crate::find::Found::Cell => crate::FoundProbe::Cell,
                                    }),
                                    #[cfg(feature = "find")]
                                    current: mark == crate::find::Mark::Current,
                                    #[cfg(feature = "footer")]
                                    footer: false,
                                });
                            }
                            let cell = CellText {
                                #[cfg(feature = "popover")]
                                cue,
                                left,
                                top: f32::from(top),
                                width: column.width,
                                right: column.kind.numeric(),
                                middle: matches!(
                                    column.kind,
                                    CellKind::Integer | CellKind::Decimal
                                ),
                                text: text.into(),
                                color,
                                #[cfg(feature = "format")]
                                whole,
                                #[cfg(feature = "find")]
                                mark,
                                #[cfg(test)]
                                row,
                                #[cfg(test)]
                                column: source,
                            };
                            #[cfg(feature = "pin")]
                            if pinned {
                                pinned_texts.push(cell);
                                continue;
                            }
                            texts.push(cell);
                        }
                    }
                    RowState::Pending => {
                        pending += 1;
                        #[cfg_attr(not(feature = "pin"), expect(unused_variables))]
                        for (column_index, column) in &columns {
                            #[cfg(feature = "pin")]
                            let cells = if place.holds(*column_index) {
                                &mut pinned_cells
                            } else {
                                &mut cells
                            };
                            cells.push(
                                self.cell(
                                    #[cfg(feature = "pin")]
                                    place.layer_left(*column_index, column.x, self.scroll_x),
                                    column,
                                    top,
                                    row_h,
                                )
                                .flex()
                                .items_center()
                                .when(column.kind.numeric(), |cell| cell.justify_end())
                                .child(
                                    div()
                                        .h(px(sizes.skeleton()))
                                        .w(relative(0.6))
                                        .rounded_sm()
                                        .bg(theme.skeleton),
                                ),
                            );
                        }
                    }
                    RowState::Failed(message) => {
                        failed += 1;
                        #[cfg(feature = "pin")]
                        let cells = &mut spanning;
                        cells.push(
                            padded(div().absolute().top(top).h(row_h).left_0().right_0(), sizes)
                                .flex()
                                .items_center()
                                .truncate()
                                .text_color(theme.danger)
                                .child(format!("Couldn't load these rows: {message}")),
                        );
                    }
                }
            }
        }

        // No rows to show, and complete as soon as it's open.
        let filled = if self.scroll.rows() == 0 {
            true
        } else {
            !visible.is_empty() && loaded == visible.end - visible.start
        };
        self.track_filled(filled, cx);
        #[cfg(feature = "format")]
        self.note_as_written(as_written, cx);
        #[cfg(feature = "follow")]
        if filled {
            self.note_tail_drawn(visible.end, cx);
        }
        #[cfg(all(feature = "live", feature = "custom-cells"))]
        self.after_flashes(flash_now, flash_drawn, reduce_motion, cx);
        #[cfg(feature = "live")]
        for (rows, generation) in self.cache.take_refreshed(visible.clone()) {
            cx.emit(TallTableEvent::Refreshed { rows, generation });
        }
        match self.activity_options {
            Some(options) if (options.is_recording)(cx) => {
                self.activity
                    .record((options.clock)(), self.scroll.top(), filled);
            }
            _ => self.activity.clear(),
        }
        if probe_frames {
            let probe = TallTableProbe {
                rows: self.scroll.rows(),
                top: self.scroll.top(),
                first: visible.start,
                end: visible.end,
                loaded,
                pending,
                failed,
                last_cell,
                marked: self.marked,
                scroll_x: self.scroll_x,
                #[cfg(feature = "select")]
                selection: self.selection_state.current,
                #[cfg(feature = "sort")]
                sort: self.sort().to_vec(),
                #[cfg(feature = "find")]
                find: self.find_probe(),
                #[cfg(feature = "popover")]
                popover: self.popover_probe().map(Box::new),
                #[cfg(feature = "popover")]
                cue: self.cue_probe().map(Box::new),
                tooltip: self
                    .hover
                    .as_ref()
                    .and_then(|hover| hover.tooltip.as_ref())
                    .map(|(text, _)| text.to_string()),
            };
            if self.published_probe.as_ref() != Some(&probe) {
                self.published_probe = Some(probe.clone());
                cx.emit(TallTableEvent::Probe(probe));
            }
            let key = (self.body, self.layout_generation, gutter);
            // The dates drawn as written changed (`format`).
            #[cfg(feature = "format")]
            if self.republish_as_written() {
                self.published_layout = None;
            }
            if self.published_layout != Some(key) {
                self.published_layout = Some(key);
                cx.emit(TallTableEvent::Layout(TallTableLayout {
                    left: f32::from(self.body.origin.x) + gutter,
                    top: f32::from(self.body.origin.y),
                    row_height: f32::from(row_h),
                    cells_width: self.cells_width(),
                    #[cfg(feature = "pin")]
                    pinned: self.pin_state.in_effect,
                    columns: self
                        .columns
                        .iter()
                        // The place is `sort`'s, `reorder`'s, and
                        // `header-icon`'s alone
                        // (clippy's `unused_enumerate_index` without them).
                        .zip(0..)
                        .map(|(column, _place)| ColumnProbe {
                            name: column.name.to_string(),
                            x: column.x,
                            width: column.width,
                            kind: column.kind.as_str(),
                            budget: column.budget,
                            #[cfg(feature = "sort")]
                            arrow: self.arrow_box(_place, column),
                            #[cfg(feature = "header-icon")]
                            icon: self.icon_box(_place, column),
                            #[cfg(feature = "reorder")]
                            index: column.index(_place),
                            #[cfg(feature = "hide")]
                            hidden: !column.shown(),
                            #[cfg(feature = "format")]
                            as_written: self
                                .date_state
                                .drawn
                                .get(column.index(_place))
                                .copied()
                                .unwrap_or(0),
                        })
                        .collect(),
                    #[cfg(feature = "format")]
                    advances: self.glyphs.advances.each().collect(),
                    #[cfg(feature = "group-headers")]
                    header_rows: self.group_rows() + 1,
                    #[cfg(feature = "footer")]
                    footer: self.footer().is_some().then(|| crate::FooterProbe {
                        top: f32::from(self.viewport().height),
                        height: f32::from(row_h),
                    }),
                }));
            }
            // The group cells, which follow the sideways scroll, on their
            // own (`group-headers`).
            #[cfg(feature = "group-headers")]
            if self.groups_moved() {
                cx.emit(TallTableEvent::Groups(self.group_probes()));
            }
        }
        // The footer row and its values' probes (`footer`).
        #[cfg(feature = "footer")]
        let footer = self.render_footer(cell_probes.as_mut(), window, cx);
        if let Some(probes) = cell_probes {
            cx.emit(TallTableEvent::Cells(probes));
        }

        let entity = cx.entity();
        let bar = Scrollbar::width();
        let vertical = self.vertical_thumb();
        let horizontal = self.horizontal_thumb();
        let wide = self.max_scroll_x() > 0.0;
        // The rows' layers end at the footer's top (`footer`).
        let rows_bottom = bar + px(self.footer_height());
        let theme = cx.theme();
        let cells_layer = div()
            .id("tall-table-cells")
            .absolute()
            .top_0()
            .bottom(rows_bottom)
            .left(px(gutter))
            .right(bar)
            .overflow_hidden()
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                this.hover_at(event.position, cx);
            }))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                // Not the footer's hover, which its own row ends (`footer`).
                let hovered =
                    *hovered || this.hover.as_ref().is_some_and(|hover| hover.is_footer());
                if !hovered {
                    this.hide_tooltip(cx);
                }
            }));
        // One element for every fill and bar, the layer's first child: under
        // the text, clipped with the cells.
        #[cfg(all(feature = "custom-cells", not(feature = "pin")))]
        let cells_layer = cells_layer.children(self.quads_canvas(quads, 0));
        // The selection's tint and the active cell's edge: over the fills
        // and bars, under the text.
        #[cfg(all(feature = "select", not(feature = "pin")))]
        let cells_layer = cells_layer.children(self.render_selection(cx).1);
        let pad = cell_pad(sizes);
        #[cfg(test)]
        let drawn_text = self.drawn_text.clone();
        #[cfg(test)]
        drawn_text.borrow_mut().clear();
        // The find's colors and term (`find`).
        #[cfg(feature = "find")]
        let find_paint = self.find_paint(cx);
        let text_canvas = |texts| {
            cells_text(
                texts,
                row_h,
                pad,
                #[cfg(feature = "find")]
                find_paint.clone(),
                #[cfg(test)]
                drawn_text.clone(),
            )
        };
        // A loading row's bars, then the loaded cells' text, last: over the
        // fills and the tint.
        #[cfg(not(feature = "pin"))]
        let cells_layer = cells_layer.children(cells).children(text_canvas(texts));
        // With `pin`, each region holds its columns' fills and bars, tint,
        // and cells, clipped at the run's edge; a failed row's message spans
        // both, and the edge's line is over them.
        #[cfg(feature = "pin")]
        let cells_layer = {
            #[cfg(feature = "select")]
            let (pinned_selection, selection) = self.render_selection(cx);
            #[cfg(not(feature = "select"))]
            let (pinned_selection, selection) = (None::<Div>, None::<Div>);
            #[cfg(feature = "custom-cells")]
            let (pinned_paint, paint, unclipped) = self.pinned_quads(place, pinned_quads, quads);
            #[cfg(not(feature = "custom-cells"))]
            let (pinned_paint, paint, unclipped) = (None::<Div>, None::<Div>, None::<Div>);
            let [pinned, scrolled] = self.regions(
                place,
                pinned_paint
                    .map(IntoElement::into_any_element)
                    .into_iter()
                    .chain(pinned_selection.map(IntoElement::into_any_element))
                    .chain(pinned_cells.into_iter().map(IntoElement::into_any_element))
                    .chain(text_canvas(pinned_texts).map(IntoElement::into_any_element)),
                paint
                    .map(IntoElement::into_any_element)
                    .into_iter()
                    .chain(selection.map(IntoElement::into_any_element))
                    .chain(cells.into_iter().map(IntoElement::into_any_element))
                    .chain(text_canvas(texts).map(IntoElement::into_any_element)),
            );
            cells_layer
                .children(unclipped)
                .children(pinned)
                .children(scrolled)
                .children(spanning)
        };

        let body = div()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .on_scroll(cx.listener(|this, event, _, cx| this.on_scroll_wheel(event, cx)))
            .child(
                // Measures the body, and follows a scrollbar drag anywhere in
                // the window until the button comes up.
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, cx| {
                        entity.update(cx, |this, cx| {
                            if bounds != this.body {
                                let entity = cx.entity();
                                cx.defer(move |cx| {
                                    entity.update(cx, |this, cx| this.set_body(bounds, cx));
                                });
                            }
                            this.report_scrollbar(bounds, cx);
                        });
                        // The resize cursor wherever a column drag goes.
                        #[cfg(feature = "resize")]
                        if entity.read(cx).resizing.is_some() {
                            window.set_window_cursor_style(CursorStyle::ResizeColumn);
                        }
                        // The closed hand wherever a column is carried.
                        #[cfg(feature = "reorder")]
                        if entity.read(cx).is_moving() {
                            window.set_window_cursor_style(CursorStyle::ClosedHand);
                        }
                        // Registered every frame, not only once a drag has
                        // started: a quick click on the track delivers the
                        // press and the release before the next paint, and a
                        // release missed that way left the drag on, so the
                        // next pointer move scrolled the table (WebKit).
                        let moving = entity.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                moving.update(cx, |this, cx| {
                                    // The release never came (a cancelled
                                    // pointer, say): the button isn't down,
                                    // and every drag that's on ends, not
                                    // only the first found.
                                    if event.pressed_button != Some(MouseButton::Left) {
                                        #[cfg(feature = "header-icon")]
                                        this.icon_release_unseen(cx);
                                        #[cfg(feature = "reorder")]
                                        if this.moving.is_some() {
                                            this.release_unseen(cx);
                                        }
                                        #[cfg(feature = "select")]
                                        this.end_select();
                                        #[cfg(feature = "resize")]
                                        this.end_resize(cx);
                                        if this.drag.is_some() {
                                            this.end_drag(cx);
                                        }
                                        return;
                                    }
                                    #[cfg(feature = "reorder")]
                                    if this.moving.is_some() {
                                        this.move_drag_to(event.position, cx);
                                        return;
                                    }
                                    #[cfg(feature = "select")]
                                    if this.is_selecting() {
                                        this.select_drag_to(event.position, cx);
                                        return;
                                    }
                                    #[cfg(feature = "resize")]
                                    if this.resizing.is_some() {
                                        this.resize_to(event.position.x, cx);
                                        return;
                                    }
                                    if this.drag.is_some() {
                                        this.drag_to(event.position, cx);
                                    }
                                });
                            }
                        });
                        let releasing = entity.clone();
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                releasing.update(cx, |this, cx| {
                                    // The left button's release only: another
                                    // button's leaves every drag on.
                                    if event.button != MouseButton::Left {
                                        return;
                                    }
                                    #[cfg(feature = "reorder")]
                                    this.end_move(cx);
                                    #[cfg(feature = "select")]
                                    this.end_select();
                                    #[cfg(feature = "resize")]
                                    this.end_resize(cx);
                                    if this.drag.is_some() {
                                        this.end_drag(cx);
                                    }
                                });
                            }
                        });
                        // A wheel anywhere in the window during a drag
                        // selecting scrolls the body (the table's wheel is
                        // the body's): a header drag reaches columns off
                        // screen, and the head follows the pointer.
                        #[cfg(feature = "select")]
                        {
                            let wheeling = entity.clone();
                            window.on_mouse_event(move |event: &ScrollEvent, phase, _, cx| {
                                if phase == DispatchPhase::Capture
                                    && wheeling.read(cx).is_selecting()
                                {
                                    cx.stop_propagation();
                                    wheeling.update(cx, |this, cx| this.select_wheel(event, cx));
                                }
                            });
                        }
                        // And during a drag moving columns: the gap follows
                        // the columns brought under the pointer.
                        #[cfg(feature = "reorder")]
                        {
                            let wheeling = entity.clone();
                            window.on_mouse_event(move |event: &ScrollEvent, phase, _, cx| {
                                if phase == DispatchPhase::Capture && wheeling.read(cx).is_moving()
                                {
                                    cx.stop_propagation();
                                    wheeling.update(cx, |this, cx| this.move_wheel(event, cx));
                                }
                            });
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .children(row_backgrounds)
            .child(cells_layer)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom(rows_bottom)
                    .left_0()
                    .w(px(gutter))
                    .overflow_hidden()
                    .border_r_1()
                    .border_color(theme.table_row_border)
                    .children(gutter_cells),
            )
            .child(
                div()
                    .id("tall-table-vscroll")
                    .absolute()
                    .top_0()
                    .bottom(rows_bottom)
                    .right_0()
                    .w(bar)
                    .bg(theme.scrollbar)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            // The table's own focus-on-press never sees this one.
                            window.focus(&this.focus_handle, cx);
                            this.press_track(true, event.position, cx);
                        }),
                    )
                    .map(click_stops)
                    .child(
                        div()
                            .absolute()
                            .left(px(3.))
                            .right(px(3.))
                            .top(px(vertical.offset))
                            .h(px(vertical.length))
                            .rounded_full()
                            .bg(if matches!(self.drag, Some(Drag::Vertical { .. })) {
                                theme.scrollbar_thumb_hover
                            } else {
                                theme.scrollbar_thumb
                            }),
                    ),
            )
            .when(wide, |body| {
                body.child(
                    div()
                        .id("tall-table-hscroll")
                        .absolute()
                        .bottom_0()
                        .left(px({
                            #[cfg(feature = "pin")]
                            let left = gutter + place.edge();
                            #[cfg(not(feature = "pin"))]
                            let left = gutter;
                            left
                        }))
                        .right(bar)
                        .h(bar)
                        .bg(theme.scrollbar)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, event: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                window.focus(&this.focus_handle, cx);
                                this.press_track(false, event.position, cx);
                            }),
                        )
                        .map(click_stops)
                        .child(
                            div()
                                .absolute()
                                .top(px(3.))
                                .bottom(px(3.))
                                .left(px(horizontal.offset))
                                .w(px(horizontal.length))
                                .rounded_full()
                                .bg(if matches!(self.drag, Some(Drag::Horizontal { .. })) {
                                    theme.scrollbar_thumb_hover
                                } else {
                                    theme.scrollbar_thumb
                                }),
                        ),
                )
            });
        // Over the horizontal scrollbar's strip, under the edge (`footer`).
        #[cfg(feature = "footer")]
        let body = body.children(footer);
        // The run's edge, over the cells (`pin`).
        #[cfg(feature = "pin")]
        let body = body.children(self.edge_line(place, true, cx));
        // A drag's gap, over the cells and the edge (`reorder`).
        #[cfg(feature = "reorder")]
        let body = body.children(self.render_gap_line(false, cx));
        body
    }

    /// After a frame's flashes: a fading one on screen asks for the next
    /// frame (in render, which has the window); under reduced motion none
    /// is asked for, and a timer redraws when the next held flash ends.
    #[cfg(all(feature = "live", feature = "custom-cells"))]
    fn after_flashes(
        &mut self,
        now: Option<std::time::Duration>,
        drawn: bool,
        reduce_motion: bool,
        cx: &mut Context<Self>,
    ) {
        self.flashes.animating = drawn && !reduce_motion;
        let end = now
            .filter(|_| reduce_motion)
            .and_then(|now| Some((now, self.flashes.next_end()?)));
        let Some((now, end)) = end else {
            self.flashes.timer = None;
            return;
        };
        if self
            .flashes
            .timer
            .as_ref()
            .is_some_and(|(at, _)| *at == end)
        {
            return;
        }
        let wait = end.saturating_sub(now);
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        });
        self.flashes.timer = Some((end, task));
    }

    /// One element painting `quads` (`custom-cells`' fills and bars) in its
    /// region's coordinates, under the text; none for none. With `pin`'s
    /// tests, it records each quad as the window clipped it, those from
    /// `scrolled_from` on as the scrolled region's.
    #[cfg(feature = "custom-cells")]
    fn quads_canvas(&self, quads: Vec<PaintQuad>, scrolled_from: usize) -> Option<Canvas<()>> {
        #[cfg(all(test, feature = "pin"))]
        let painted = self.pin_state.painted.clone();
        #[cfg(not(all(test, feature = "pin")))]
        let _ = scrolled_from;
        (!quads.is_empty()).then(|| {
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    #[cfg_attr(not(all(test, feature = "pin")), expect(unused_variables))]
                    for (at, mut quad) in quads.into_iter().enumerate() {
                        quad.bounds.origin += bounds.origin;
                        #[cfg(all(test, feature = "pin"))]
                        painted.borrow_mut().push((
                            at >= scrolled_from,
                            quad.bounds.intersect(&window.content_mask().bounds),
                        ));
                        window.paint_quad(quad);
                    }
                },
            )
            .absolute()
            .size_full()
        })
    }

    /// A cell; with `pin`, at `left` in its region (`Pin::layer_left`).
    fn cell(
        &self,
        #[cfg(feature = "pin")] left: f32,
        column: &LaidOutColumn,
        top: Pixels,
        height: Pixels,
    ) -> Div {
        #[cfg(not(feature = "pin"))]
        let left = column.x - self.scroll_x;
        padded(
            div()
                .absolute()
                .top(top)
                .h(height)
                .left(px(left))
                .w(px(column.width)),
            self.sizes(),
        )
    }

    /// Reports the vertical scrollbar's track and thumb when they move
    /// ([`TallTableEvent::Scrollbar`]).
    fn report_scrollbar(&mut self, body: Bounds<Pixels>, cx: &mut Context<Self>) {
        let bar = Scrollbar::width();
        // The track ends at the footer's top (`footer`).
        let bar_y = bar + px(self.footer_subtracted());
        let track = Bounds::new(
            point(body.origin.x + body.size.width - bar, body.origin.y),
            size(bar, (body.size.height - bar_y).max(px(0.))),
        );
        let thumb = self.vertical_thumb();
        let thumb = Bounds::new(
            point(track.origin.x, track.origin.y + px(thumb.offset)),
            size(bar, px(thumb.length)),
        );
        if self.published_scrollbar != Some((track, thumb)) {
            self.published_scrollbar = Some((track, thumb));
            cx.emit(TallTableEvent::Scrollbar { track, thumb });
        }
    }
}

/// A scrollbar, a band, or an arrow: with `clicks`, it stops a right press
/// and a long press; without, as it is.
#[inline(always)]
fn click_stops<E: InteractiveElement + ParentElement>(element: E) -> E {
    #[cfg(feature = "clicks")]
    return click::stops_context(element);
    #[cfg(not(feature = "clicks"))]
    element
}

/// [`click_stops`] for a header's band or arrow, whose long press is its
/// header's under `clicks`' `header_tap_is_press`.
#[cfg(any(feature = "sort", feature = "resize"))]
fn header_click_stops<E: InteractiveElement + ParentElement, D: TallTableDelegate>(
    element: E,
    cx: &mut Context<TallTableState<D>>,
) -> E {
    #[cfg(feature = "clicks")]
    return click::stops_header_context(element, cx.entity());
    #[cfg(not(feature = "clicks"))]
    {
        let _ = cx;
        element
    }
}

/// `1567523` → `1,567,523`: the row numbers' format.
pub(crate) fn format_count(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    format::push_grouped(&mut out, &digits, 3);
    out
}

impl<D: TallTableDelegate> EventEmitter<TallTableEvent> for TallTableState<D> {}

impl<D: TallTableDelegate> Focusable for TallTableState<D> {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl<D: TallTableDelegate> Render for TallTableState<D> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The lengths in effect at the window's rem size (`density`).
        #[cfg(feature = "density")]
        self.density_at(window.rem_size(), cx);
        // Before anything is drawn, so the first frame is laid out by the
        // font itself. Read only when the font or the rem size changes.
        let font_size = self.sizes().text(window.rem_size());
        if self.glyphs.font_size != font_size || self.glyphs.font.family != cx.theme().font_family {
            let glyphs = Glyphs::read(
                font_size,
                #[cfg(feature = "format")]
                &self.column_info,
                window,
                cx,
            );
            if glyphs != self.glyphs {
                self.glyphs = glyphs;
                self.lay_out(cx);
            }
        }
        // Its cell still in view, its text and the cues decided
        // (`popover`): before the tooltip, which none shows while it's open.
        #[cfg(feature = "popover")]
        self.prepare_popover(window, cx);
        self.decide_tooltip(window, cx);
        #[cfg(feature = "select")]
        {
            self.selection_state.focused = self.focus_handle.is_focused(window);
        }
        let header = self.render_header(cx);
        // The icons over the names, under the arrows and the bands; in the
        // names' row (`group-headers`).
        #[cfg(all(feature = "header-icon", not(feature = "group-headers")))]
        let header = header.children(self.render_icons(cx));
        #[cfg(all(feature = "header-icon", feature = "group-headers"))]
        let header = {
            let icons = self.render_icons(cx);
            header.children(icons.map(|icons| self.in_names_row(icons)))
        };
        // Under the bands, which stay the edge's.
        #[cfg(all(feature = "sort", not(feature = "group-headers")))]
        let header = header.children(self.render_arrows(cx));
        #[cfg(feature = "resize")]
        let bands = self.render_bands(cx);
        #[cfg(all(feature = "resize", not(feature = "group-headers")))]
        let header = header.child(bands);
        // The arrows and bands in the names' row (`group-headers`).
        #[cfg(all(feature = "sort", feature = "group-headers"))]
        let header = {
            let arrows = self.render_arrows(cx);
            header.children(arrows.map(|arrows| self.in_names_row(arrows)))
        };
        #[cfg(all(feature = "resize", feature = "group-headers"))]
        let header = header.child(self.in_names_row(bands));
        // Over the bands: the last pinned column's hairline is under it.
        #[cfg(feature = "pin")]
        let header = header.children(self.edge_line(self.place(), false, cx));
        // A drag's gap and the block lifted over it, over everything
        // (`reorder`).
        #[cfg(feature = "reorder")]
        let header = header
            .children(self.render_gap_line(true, cx))
            .children(self.render_preview(cx));
        let body = self.render_body(window, cx);
        // The cues over their cells (`popover`): the body's last children.
        #[cfg(feature = "popover")]
        let body = body.children(self.render_cues(window, cx));
        #[cfg(all(feature = "live", feature = "custom-cells"))]
        if self.flashes.animating {
            window.request_animation_frame();
        }
        #[cfg(feature = "popover")]
        let popover = self.render_popover(window, cx);
        let tooltip = self.render_tooltip();
        let root = div();
        // A press on a cell, the gutter, a header, or the corner selects
        // (the bands and scrollbars stop theirs first).
        #[cfg(all(feature = "select", not(feature = "reorder"), not(feature = "clicks")))]
        let root = root.on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event: &MouseDownEvent, _, cx| this.press_select(event, cx)),
        );
        // A press on a header may drag its column (`reorder`): one inside
        // the selected range is the drag's alone (`select`).
        #[cfg(all(feature = "reorder", not(feature = "clicks")))]
        let root = root.on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event: &MouseDownEvent, _, cx| {
                if !this.press_move(event, cx) {
                    #[cfg(feature = "select")]
                    this.press_select(event, cx);
                }
            }),
        );
        // Every button's press, counted and reported, the two above's
        // among them (`clicks`); its first child takes the long presses.
        #[cfg(feature = "clicks")]
        let root =
            root.on_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, window, cx| {
                this.press(event, window, cx)
            }))
            .child(self.clicks_canvas(cx));
        // The cells' and the header's text (`density`); the tooltip sets
        // its own.
        #[cfg(feature = "density")]
        let root = root.text_size(font_size);
        let root = root.size_full().flex().flex_col().child(header).child(body);
        // Under the tooltip, which none shows while it's open (`popover`).
        #[cfg(feature = "popover")]
        let root = root.children(popover);
        root.children(tooltip)
    }
}

/// The fixtures (`fixtures/`) run against the table itself: a child module,
/// so it drives the state's own scroll, drag, and paging paths.
#[cfg(test)]
mod fixtures;

/// The cells' text element, read back through what it drew.
#[cfg(test)]
mod cells_text_tests;

/// The random test of the paging under every feature built: a child
/// module, so it reads the cache's books and drives the state's own paths.
#[cfg(test)]
mod random;

/// `replace_rows`, and the reset it shares with `sort`.
mod replace;

/// `follow`: the flag, the pin, and the tail drawn.
#[cfg(feature = "follow")]
mod follow;

/// `resize`: the bands, the column drag, and the fit.
#[cfg(feature = "resize")]
mod resize;

/// The presses' hit tests (`select`, `reorder`, `clicks`).
#[cfg(any(feature = "select", feature = "reorder", feature = "clicks"))]
mod hit;

/// `clicks`: the presses counted and reported.
#[cfg(feature = "clicks")]
mod click;

/// `select`: the presses, the drag, the keys, and the drawing.
#[cfg(feature = "select")]
pub(crate) mod select;

/// `copy`: the keys, the reads beside the cache, the turns, and the events.
#[cfg(feature = "copy")]
pub(crate) mod copy;

/// `sort`: the arrows, their cycle, and what a sort does.
#[cfg(feature = "sort")]
pub(crate) mod sort;

/// `pin`: the count, the run in effect, the regions, and the edge.
#[cfg(feature = "pin")]
pub(crate) mod pin;

/// `density`: the host's row height and text size, and the lengths in
/// effect.
#[cfg(feature = "density")]
pub(crate) mod density;

/// `reorder`: the order, a move, and what follows it.
#[cfg(feature = "reorder")]
pub(crate) mod reorder;

/// `group-headers`: the runs, and the header's group rows.
#[cfg(feature = "group-headers")]
pub(crate) mod groups;

/// `hide`: the setters, and what a hide or a show cancels.
#[cfg(feature = "hide")]
pub(crate) mod hide;

/// `find`: the term, the step and its cancels, the landing, and the marks.
#[cfg(feature = "find")]
pub(crate) mod find;

/// `popover`: the open popover, its keys and closers, the cue, the
/// placing and the drawing.
#[cfg(feature = "popover")]
pub(crate) mod popover;

/// `header-icon`: the icons, their hover and press, and the setter.
#[cfg(feature = "header-icon")]
pub(crate) mod header_icon;

/// The host's row under the body (`footer`).
#[cfg(feature = "footer")]
pub(crate) mod footer;

/// The dates drawn as written, counted and told (`format`).
#[cfg(feature = "format")]
pub(crate) mod date;

#[cfg(test)]
mod tests {
    // Not `super::*`: it brings gpui-kit's `test` attribute, which shadows `#[test]`.
    use super::{CellKind, CellValue, LaidOutColumn, cell_text, format_count};

    #[test]
    fn counts() {
        assert_eq!(format_count(0), "0");
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(1_000), "1,000");
        assert_eq!(format_count(1_567_523), "1,567,523");
    }

    #[test]
    fn cells_are_one_line() {
        let column = LaidOutColumn {
            #[cfg(feature = "header-text")]
            header: gpui_kit::SharedString::default(),
            name: "note".into(),
            x: 0.0,
            width: 200.0,
            kind: CellKind::Text,
            budget: 21,
            #[cfg(feature = "format")]
            format: None,
            #[cfg(feature = "format")]
            date: None,
            #[cfg(feature = "reorder")]
            index: 0,
            #[cfg(feature = "hide")]
            hidden: false,
        };
        let text = |value: &str| cell_text(&column, CellValue::Text(value.into()));
        assert_eq!(text("a\r\nb\nc\rd"), "a¶b¶c¶d");
        // Its header's the same, on one line.
        assert_eq!(super::header_text(&"sum(a\r\nb\nc)".into()), "sum(a¶b¶c)");
        assert_eq!(super::header_text(&"mass".into()), "mass");
        assert_eq!(text("plain"), "plain");
    }
}
