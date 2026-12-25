//! A table's columns: what the host says about each, and how the table lays
//! them out.

#[cfg(any(feature = "resize", feature = "density"))]
use gpui_kit::Pixels;
use gpui_kit::SharedString;
#[cfg(any(feature = "resize", feature = "density"))]
use gpui_kit::px;
#[cfg(not(feature = "density"))]
use gpui_kit::{Pixels as Px, rems};

#[cfg(feature = "density")]
pub(crate) use crate::density::Sizes;

#[cfg(feature = "custom-cells")]
use crate::paint::{Bar, Ramp};

/// A column: its name (the header) and the kind of value it holds, which
/// sets its width and how its values are aligned, rounded, and cut.
#[derive(Debug, Clone, PartialEq)]
pub struct TallTableColumn {
    name: SharedString,
    kind: ColumnKind,
    /// What turns a page's paint into pixels (`custom-cells`).
    #[cfg(feature = "custom-cells")]
    pub(crate) fill: Option<Ramp>,
    #[cfg(feature = "custom-cells")]
    pub(crate) bar: Option<Bar>,
    #[cfg(feature = "custom-cells")]
    pub(crate) text_ramp: Option<Ramp>,
    /// A changed cell's flash and how long it fades (`live` with
    /// `custom-cells`).
    #[cfg(all(feature = "live", feature = "custom-cells"))]
    pub(crate) flash: Option<(Ramp, std::time::Duration)>,
    /// Its set width (`resize`: the host's, a drag's, or a fit's; with
    /// `density`, the host's); `None` for its kind's.
    #[cfg(any(feature = "resize", feature = "density"))]
    pub(crate) width: Option<f32>,
    /// `None` for the table's least (`Sizes::least`).
    #[cfg(feature = "resize")]
    pub(crate) min_width: Option<f32>,
    #[cfg(feature = "resize")]
    pub(crate) max_width: f32,
    #[cfg(feature = "resize")]
    pub(crate) resizable: bool,
    /// Whether its header has an arrow to sort by it (`sort`).
    #[cfg(feature = "sort")]
    pub(crate) sortable: bool,
    /// How its numbers are written (`format`); `None` for the automatic.
    #[cfg(feature = "format")]
    pub(crate) format: Option<crate::NumberFormat>,
    /// The period its dates are shown as (`format`); `None` for their text.
    #[cfg(feature = "format")]
    pub(crate) date: Option<crate::DateFormat>,
    /// Whether a drag of its header can move it (`reorder`).
    #[cfg(feature = "reorder")]
    pub(crate) movable: bool,
    /// The groups it sits under, outermost first (`group-headers`).
    #[cfg(feature = "group-headers")]
    pub(crate) group: Vec<SharedString>,
    /// Laid out at no width, drawn and hit nowhere (`hide`).
    #[cfg(feature = "hide")]
    pub(crate) hidden: bool,
    /// The icon at its header's start (`header-icon`).
    #[cfg(feature = "header-icon")]
    pub(crate) icon: Option<crate::HeaderIcon>,
    /// What its header draws where that isn't its name (`header-text`).
    #[cfg(feature = "header-text")]
    pub(crate) header_text: Option<SharedString>,
}

/// A set width's least and most, unless a column sets its own (`resize`):
/// at 40 a float still shows two characters (`docs/DECISIONS.md`,
/// "Features"). With `density`, the least is scaled with the text
/// (`Sizes::least`).
#[cfg(any(feature = "resize", feature = "density"))]
pub(crate) const MIN_WIDTH: f32 = 40.0;
#[cfg(any(feature = "resize", feature = "density"))]
pub(crate) const MAX_WIDTH: f32 = 1200.0;

impl TallTableColumn {
    /// A column named `name` holding `kind`, at its kind's width, with
    /// every feature's setting at its default.
    pub fn new(name: impl Into<SharedString>, kind: ColumnKind) -> Self {
        Self {
            name: name.into(),
            kind,
            #[cfg(feature = "custom-cells")]
            fill: None,
            #[cfg(feature = "custom-cells")]
            bar: None,
            #[cfg(feature = "custom-cells")]
            text_ramp: None,
            #[cfg(all(feature = "live", feature = "custom-cells"))]
            flash: None,
            #[cfg(any(feature = "resize", feature = "density"))]
            width: None,
            #[cfg(feature = "resize")]
            min_width: None,
            #[cfg(feature = "resize")]
            max_width: MAX_WIDTH,
            #[cfg(feature = "resize")]
            resizable: true,
            #[cfg(feature = "sort")]
            sortable: false,
            #[cfg(feature = "format")]
            format: None,
            #[cfg(feature = "format")]
            date: None,
            #[cfg(feature = "reorder")]
            movable: true,
            #[cfg(feature = "group-headers")]
            group: Vec::new(),
            #[cfg(feature = "hide")]
            hidden: false,
            #[cfg(feature = "header-icon")]
            icon: None,
            #[cfg(feature = "header-text")]
            header_text: None,
        }
    }

    /// Draws its header as `text` (`header-text`), its name still what the
    /// host knows it by: a copy's header line, a sort, and a find read the
    /// name. Its width is estimated, and fitted, for `text`.
    #[cfg(feature = "header-text")]
    pub fn header_text(self, text: impl Into<SharedString>) -> Self {
        Self {
            header_text: Some(text.into()),
            ..self
        }
    }

    /// What its header draws: its text if it was given one, else its name.
    pub(crate) fn header(&self) -> &SharedString {
        #[cfg(feature = "header-text")]
        if let Some(text) = &self.header_text {
            return text;
        }
        &self.name
    }

    /// The icon at its header's start (`header-icon`): none unless set.
    /// One whose path doesn't load from the asset source draws nothing and
    /// takes no room, and nothing here says so: the columns' paths are
    /// loaded once, when the table takes them. `TallTableState::set_column_icon`
    /// changes it later, and answers whether its path loaded.
    #[cfg(feature = "header-icon")]
    pub fn icon(self, icon: crate::HeaderIcon) -> Self {
        Self {
            icon: Some(icon),
            ..self
        }
    }

    /// Its icon, as set (`header-icon`), whether or not its path loaded.
    #[cfg(feature = "header-icon")]
    pub fn header_icon(&self) -> Option<&crate::HeaderIcon> {
        self.icon.as_ref()
    }

    /// Its date form, if its kind takes it (`format`).
    #[cfg(feature = "format")]
    pub(crate) fn taken_date(&self) -> Option<crate::DateFormat> {
        self.date
            .filter(|form| crate::DateFormat::for_kind(self.kind).contains(form))
    }

    /// Whether its header has an icon to draw (`header-icon`): one set,
    /// its path loaded.
    #[cfg(feature = "header-icon")]
    pub(crate) fn has_icon(&self) -> bool {
        self.icon.as_ref().is_some_and(|icon| icon.loaded)
    }

    /// Hidden (`hide`): laid out at no width, drawn and hit nowhere, its
    /// place, width, sort, and group kept. Off by default. A host keeps
    /// the flags by name (from `TallTableEvent::ColumnsHidden`) and gives
    /// them back here when its columns change.
    #[cfg(feature = "hide")]
    pub fn hidden(self, hidden: bool) -> Self {
        Self { hidden, ..self }
    }

    /// Whether it's hidden (`hide`).
    #[cfg(feature = "hide")]
    pub fn is_hidden(&self) -> bool {
        self.hidden
    }

    /// The groups this column sits under, outermost first (`group-headers`).
    /// Neighbors in drawn order whose paths agree through a level share
    /// that level's cell; with none set, the column is in no group.
    #[cfg(feature = "group-headers")]
    pub fn group<S: Into<SharedString>>(self, path: impl IntoIterator<Item = S>) -> Self {
        Self {
            group: path.into_iter().map(Into::into).collect(),
            ..self
        }
    }

    /// The groups it sits under, as set (`group-headers`).
    #[cfg(feature = "group-headers")]
    pub fn group_path(&self) -> &[SharedString] {
        &self.group
    }

    /// Whether a drag of its header can move it (`reorder`): on unless
    /// set. Other columns still move around it, and the host's
    /// `move_columns` and `set_order` move it.
    #[cfg(feature = "reorder")]
    pub fn movable(self, movable: bool) -> Self {
        Self { movable, ..self }
    }

    /// How its numbers are written (`format`): a float's value, and an
    /// integer's or decimal's text (its sign, grouping, and suffix). A
    /// text too wide for its cell shows the automatic format; a column of
    /// any other kind ignores it.
    #[cfg(feature = "format")]
    pub fn format(self, format: crate::NumberFormat) -> Self {
        Self {
            format: Some(format),
            ..self
        }
    }

    /// The period its dates are shown as (`format`), read from the source's
    /// ISO text (`2025-03-14`, `2025-03-14 09:30:15 UTC`): a form its kind
    /// takes ([`DateFormat::for_kind`](crate::DateFormat::for_kind)), else
    /// ignored. A text that doesn't read is drawn as written, and
    /// `TallTableEvent::DatesAsWritten` says so once.
    #[cfg(feature = "format")]
    pub fn date(self, form: crate::DateFormat) -> Self {
        Self {
            date: Some(form),
            ..self
        }
    }

    /// Whether its header has an arrow to sort by it (`sort`): off unless
    /// set, since the source must be able to sort it.
    #[cfg(feature = "sort")]
    pub fn sortable(self, sortable: bool) -> Self {
        Self { sortable, ..self }
    }

    /// Its width, in place of its kind's (`resize`: a width the host kept
    /// from [`TallTableEvent::ColumnWidthsChanged`](crate::TallTableEvent)),
    /// clamped to its `min_width` and
    /// `max_width`. The header's width is no longer a
    /// minimum: a name wider than it is cut. With `density` and without
    /// `resize`, clamped to 40 px (scaled with the text) and 1200 px, and
    /// never scaled itself.
    #[cfg(any(feature = "resize", feature = "density"))]
    pub fn width(self, width: Pixels) -> Self {
        Self {
            width: Some(f32::from(width)),
            ..self
        }
    }

    /// The narrowest a set width, a drag, or a fit leaves it (`resize`):
    /// 40 px unless set (with `density`, scaled with the text; a width set
    /// here isn't).
    #[cfg(feature = "resize")]
    pub fn min_width(self, width: Pixels) -> Self {
        Self {
            min_width: Some(f32::from(width)),
            ..self
        }
    }

    /// The widest a set width, a drag, or a fit leaves it (`resize`):
    /// 1200 px unless set.
    #[cfg(feature = "resize")]
    pub fn max_width(self, width: Pixels) -> Self {
        Self {
            max_width: f32::from(width),
            ..self
        }
    }

    /// Whether its header edge has a band to drag (`resize`): on unless set.
    #[cfg(feature = "resize")]
    pub fn resizable(self, resizable: bool) -> Self {
        Self { resizable, ..self }
    }

    /// `width` within its min and max (a max under the min gives the max):
    /// unless set (`resize`), `sizes`' least and 1200 px.
    #[cfg(any(feature = "resize", feature = "density"))]
    pub(crate) fn clamp_width(&self, width: f32, sizes: Sizes) -> f32 {
        #[cfg(feature = "resize")]
        let (least, most) = (
            self.min_width.unwrap_or_else(|| sizes.least()),
            self.max_width,
        );
        #[cfg(not(feature = "resize"))]
        let (least, most) = (sizes.least(), MAX_WIDTH);
        width.max(least).min(most)
    }

    /// Its set width as drawn: clamped, `None` for its kind's.
    #[cfg(any(feature = "resize", feature = "density"))]
    pub(crate) fn set_width(&self, sizes: Sizes) -> Option<Pixels> {
        self.width.map(|width| px(self.clamp_width(width, sizes)))
    }

    /// A page's [`CellPaint::fill`](crate::CellPaint::fill) goes through
    /// `ramp`: the whole cell.
    #[cfg(feature = "custom-cells")]
    pub fn fill(self, ramp: Ramp) -> Self {
        Self {
            fill: Some(ramp),
            ..self
        }
    }

    /// A page's [`CellPaint::bar`](crate::CellPaint::bar) draws as `bar`.
    #[cfg(feature = "custom-cells")]
    pub fn bar(self, bar: Bar) -> Self {
        Self {
            bar: Some(bar),
            ..self
        }
    }

    /// A page's [`CellPaint::text`](crate::CellPaint::text) goes through
    /// `ramp`: the value's color.
    #[cfg(feature = "custom-cells")]
    pub fn text_ramp(self, ramp: Ramp) -> Self {
        Self {
            text_ramp: Some(ramp),
            ..self
        }
    }

    /// When a re-read changes a cell's value (`live`): a float's rise at
    /// the ramp's 1, its fall at 0, any other change at 0.5, drawn over the
    /// cell's fill and faded by opacity to nothing over `duration`. Under
    /// `App::reduce_motion`, held at its color for `duration`, no fade.
    #[cfg(all(feature = "live", feature = "custom-cells"))]
    pub fn flash(self, ramp: Ramp, duration: std::time::Duration) -> Self {
        Self {
            flash: Some((ramp, duration)),
            ..self
        }
    }

    /// How its numbers are written (`format`), as set: `None` for the
    /// automatic format.
    #[cfg(feature = "format")]
    pub fn number_format(&self) -> Option<&crate::NumberFormat> {
        self.format.as_ref()
    }

    /// The period its dates are shown as (`format`), as set: `None` for
    /// their text. A form its kind doesn't take is kept here and ignored.
    #[cfg(feature = "format")]
    pub fn date_format(&self) -> Option<crate::DateFormat> {
        self.date
    }

    /// Its name: the header's text.
    pub fn name(&self) -> &SharedString {
        &self.name
    }

    /// The kind of value it holds.
    pub fn kind(&self) -> ColumnKind {
        self.kind
    }
}

/// What a column holds.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum ColumnKind {
    /// `true`/`false`, left-aligned.
    Boolean,
    /// A date, left-aligned.
    Date,
    /// A date and time, left-aligned.
    Timestamp,
    /// An integer whose widest value is `max_chars` characters (sign
    /// included): right-aligned and never rounded (an ID isn't a quantity).
    /// The column fits that value at the font's widest digit; anything wider
    /// (a 128-bit integer past 20) is cut in the middle, keeping both ends:
    /// its magnitude and its last digits.
    Integer {
        /// The widest value's characters, its sign included.
        max_chars: u8,
    },
    /// A float, right-aligned and rounded to the digits that fit.
    Float,
    /// A decimal, right-aligned, exact, and cut in the middle like an
    /// integer: an end cut would lose its magnitude.
    Decimal,
    /// Anything else, left-aligned and cut at the end.
    Text,
}

/// How a column's values are aligned, and what happens to one too wide for
/// it. Cells are cut by GPUI (`text_overflow`), never by clipping: a
/// right-aligned value clipped by its cell loses its front.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum CellKind {
    /// Left-aligned, cut at the end.
    Text,
    /// Right-aligned, cut in the middle.
    Integer,
    /// Right-aligned, rounded to the digits that fit ([`crate::format::fit_float`]).
    Float,
    /// Right-aligned, cut in the middle.
    Decimal,
}

impl CellKind {
    pub(crate) fn numeric(self) -> bool {
        self != Self::Text
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Integer => "integer",
            Self::Float => "float",
            Self::Decimal => "decimal",
        }
    }
}

/// A column as drawn: its left edge in the scrolled content, and its width.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LaidOutColumn {
    pub(crate) name: SharedString,
    /// What its header draws ([`TallTableColumn::header`]; `header-text`).
    #[cfg(feature = "header-text")]
    pub(crate) header: SharedString,
    pub(crate) x: f32,
    pub(crate) width: f32,
    pub(crate) kind: CellKind,
    /// How many characters a float may take ([`crate::format::fit_float`]).
    pub(crate) budget: usize,
    /// Its format, its suffix measured (`format`; a numeric column's only).
    #[cfg(feature = "format")]
    pub(crate) format: Option<crate::format::ColumnFormat>,
    /// Its date form, one its kind takes (`format`).
    #[cfg(feature = "format")]
    pub(crate) date: Option<crate::format::ColumnDate>,
    /// Its index in `set_columns`' list, which a page reads it by
    /// (`reorder`): set by [`in_order`].
    #[cfg(feature = "reorder")]
    pub(crate) index: usize,
    /// Hidden (`hide`): its width is 0, its `x` the right edge of the
    /// column before it.
    #[cfg(feature = "hide")]
    pub(crate) hidden: bool,
}

impl LaidOutColumn {
    /// What its header draws.
    pub(crate) fn header(&self) -> &SharedString {
        #[cfg(feature = "header-text")]
        return &self.header;
        #[cfg(not(feature = "header-text"))]
        &self.name
    }
}

/// `columns`, laid out in index order, put in `order` (`order[place]` the
/// index drawn there), each its index set and its left edge summed again
/// from 0; also returns their total width (`reorder`). `order` is a
/// permutation of the columns' indices.
#[cfg(feature = "reorder")]
pub(crate) fn in_order(columns: Vec<LaidOutColumn>, order: &[usize]) -> (Vec<LaidOutColumn>, f32) {
    let mut slots: Vec<Option<LaidOutColumn>> = columns.into_iter().map(Some).collect();
    let mut x = 0.0;
    let columns = order
        .iter()
        .map(|&index| {
            let mut column = slots[index].take().expect("an order is a permutation");
            column.index = index;
            column.x = x;
            x += column.width;
            column
        })
        .collect();
    (columns, x)
}

/// A cell's horizontal padding (`px_2` on each side).
#[cfg(not(feature = "density"))]
pub(crate) const CELL_PADDING: f32 = 16.0;

/// The base's lengths, for its 30 px rows and 14 px text: a stand-in for
/// `density`'s lengths in effect ([`crate::density::Sizes`]), with its
/// methods, so each site is written once.
#[cfg(not(feature = "density"))]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Sizes;

#[cfg(not(feature = "density"))]
impl Sizes {
    /// The base's.
    #[inline(always)]
    pub(crate) fn base() -> Self {
        Self
    }

    /// The rows' and the header's height.
    #[inline(always)]
    pub(crate) fn row(self) -> Px {
        crate::state::row_height()
    }

    /// The cells' text size at `rem_size`.
    #[inline(always)]
    pub(crate) fn text(self, rem_size: Px) -> Px {
        rems(crate::state::TEXT_REMS).to_pixels(rem_size)
    }

    /// A horizontal length the base fixes for 14 px text: itself.
    #[inline(always)]
    pub(crate) fn scaled(self, length: f32) -> f32 {
        length
    }

    /// The cells' padding, both sides.
    #[inline(always)]
    pub(crate) fn padding(self) -> f32 {
        CELL_PADDING
    }

    /// A header name's or the gutter's estimated width.
    #[inline(always)]
    pub(crate) fn estimate(self, chars: f32) -> f32 {
        chars * 7.5 + 24.0
    }

    /// A set width's least, unless a column sets its own (`resize`).
    #[cfg(feature = "resize")]
    #[inline(always)]
    pub(crate) fn least(self) -> f32 {
        MIN_WIDTH
    }

    /// A loading cell's bar's height.
    #[inline(always)]
    pub(crate) fn skeleton(self) -> f32 {
        8.0
    }

    /// A set width as laid out: itself (`resize`).
    #[cfg(feature = "resize")]
    #[inline(always)]
    pub(crate) fn set(self, width: f32) -> f32 {
        width
    }

    /// How far a bar sits from its row's top and bottom (`custom-cells`).
    #[cfg(feature = "custom-cells")]
    #[inline(always)]
    pub(crate) fn inset(self) -> f32 {
        crate::paint::BAR_INSET
    }
}

/// The width that holds `chars` characters at `number_px` each, with
/// `padding` (both sides): a float's budget at it is `chars`.
pub(crate) fn digits_width(chars: f32, number_px: f32, padding: f32) -> f32 {
    chars * number_px + padding + 1.0
}

/// Width and cell kind. An integer column fits its widest value at
/// `number_px` a character. The name's width is estimated at the UI font's
/// average advance; a longer name is cut. With `sort`, a sortable column's
/// name has `sort_room` more beside it, for its arrow; with `header-icon`,
/// a column with an icon has the badge and its gap more. With `resize` (or
/// `density`), a set width replaces all that, clamped. With `density`, the
/// kinds' widths, the padding, and the name's estimate follow `sizes`.
fn column_layout(
    column: &TallTableColumn,
    number_px: f32,
    #[cfg(feature = "sort")] sort_room: f32,
    #[cfg(feature = "format")] date_px: &[f32; 7],
    sizes: Sizes,
) -> (f32, CellKind) {
    let digits = |chars: f32| digits_width(chars, number_px, sizes.padding());
    let (width, kind) = match column.kind {
        ColumnKind::Boolean => (sizes.scaled(72.0), CellKind::Text),
        ColumnKind::Date => (sizes.scaled(104.0), CellKind::Text),
        ColumnKind::Integer { max_chars } => (digits(f32::from(max_chars)), CellKind::Integer),
        ColumnKind::Float => (sizes.scaled(120.0), CellKind::Float),
        ColumnKind::Decimal => (sizes.scaled(120.0), CellKind::Decimal),
        ColumnKind::Timestamp => (sizes.scaled(184.0), CellKind::Text),
        ColumnKind::Text => (sizes.scaled(200.0), CellKind::Text),
    };
    // A date form's widest text, shaped, the padding, and a pixel
    // (`format`).
    #[cfg(feature = "format")]
    let width = match column.taken_date() {
        Some(form) => (date_px[form.index()] + sizes.padding() + 1.0).ceil(),
        None => width,
    };
    #[cfg(any(feature = "resize", feature = "density"))]
    if let Some(set) = column.set_width(sizes) {
        return (sizes.set(f32::from(set)), kind);
    }
    let name = sizes.estimate(column.header().chars().count() as f32);
    #[cfg(feature = "sort")]
    let name = if column.sortable {
        name + sort_room
    } else {
        name
    };
    #[cfg(feature = "header-icon")]
    let name = if column.has_icon() {
        name + crate::header_icon::room(sizes)
    } else {
        name
    };
    (width.max(name), kind)
}

/// Lays `columns` out side by side; also returns their total width. With
/// `sort`, `sort_room` is a sortable header's arrow and its gap.
pub(crate) fn layout_columns(
    columns: &[TallTableColumn],
    number_px: f32,
    #[cfg(feature = "sort")] sort_room: f32,
    #[cfg(feature = "format")] date_px: &[f32; 7],
    sizes: Sizes,
) -> (Vec<LaidOutColumn>, f32) {
    let mut x = 0.0;
    let columns = columns
        .iter()
        .map(|column| {
            let (width, kind) = column_layout(
                column,
                number_px,
                #[cfg(feature = "sort")]
                sort_room,
                #[cfg(feature = "format")]
                date_px,
                sizes,
            );
            // At no width, its budget its width's (`hide`).
            #[cfg(feature = "hide")]
            let hidden = column.hidden;
            #[cfg(feature = "hide")]
            let width = if hidden { 0.0 } else { width };
            // A pixel short of the room, for rounding in the shaped width.
            let budget = ((width - sizes.padding() - 1.0) / number_px)
                .floor()
                .max(1.0) as usize;
            let laid_out = LaidOutColumn {
                name: column.name.clone(),
                #[cfg(feature = "header-text")]
                header: column.header().clone(),
                x,
                width,
                kind,
                budget,
                #[cfg(feature = "format")]
                format: None,
                #[cfg(feature = "format")]
                date: None,
                // Set by `in_order`, which every layout with the feature
                // goes through.
                #[cfg(feature = "reorder")]
                index: 0,
                #[cfg(feature = "hide")]
                hidden,
            };
            x += width;
            laid_out
        })
        .collect();
    (columns, x)
}

// At the file's end: an `impl` block above others renumbers theirs in
// their mangled names, which reorders the base's wasm (`docs/LESSONS.md`).
impl LaidOutColumn {
    /// Its index in `set_columns`' list, which a page, its paint, and its
    /// decimals read it by, given `place`, where it's drawn: the same
    /// without `reorder`.
    #[inline(always)]
    pub(crate) fn index(&self, place: usize) -> usize {
        #[cfg(feature = "reorder")]
        {
            let _ = place;
            self.index
        }
        #[cfg(not(feature = "reorder"))]
        place
    }

    /// Whether it's shown (`hide`): not hidden. What the keys, a copy,
    /// and a clamped hit go by; what's drawn goes by its width, which is 0
    /// when it's hidden.
    #[cfg(feature = "hide")]
    #[inline(always)]
    pub(crate) fn shown(&self) -> bool {
        !self.hidden
    }
}

#[cfg(test)]
mod tests {
    use super::{ColumnKind, Sizes, TallTableColumn, layout_columns};

    /// A kind's width is at least its name's estimated width, as without
    /// `resize`: a long name widens a float column past its 120 px.
    #[test]
    fn a_name_widens_its_kind() {
        let width = |name: &str| {
            let column = TallTableColumn::new(name, ColumnKind::Float);
            layout_columns(
                &[column],
                8.4,
                #[cfg(feature = "sort")]
                30.0,
                #[cfg(feature = "format")]
                &[0.0; 7],
                Sizes::base(),
            )
            .0[0]
                .width
        };
        assert_eq!(width("f"), 120.0);
        assert_eq!(width("a long column name"), 159.0);
    }

    /// A header given a text is estimated for it and draws it, its name
    /// left as it was.
    #[cfg(feature = "header-text")]
    #[test]
    fn a_header_text_is_laid_out_in_its_names_place() {
        let laid = |column: TallTableColumn| {
            layout_columns(
                &[column],
                8.4,
                #[cfg(feature = "sort")]
                30.0,
                #[cfg(feature = "format")]
                &[0.0; 7],
                Sizes::base(),
            )
            .0
            .remove(0)
        };
        let plain = laid(TallTableColumn::new(
            "a long column name",
            ColumnKind::Float,
        ));
        assert_eq!(plain.header(), "a long column name");
        let given =
            laid(TallTableColumn::new("f", ColumnKind::Float).header_text("a long column name"));
        assert_eq!(given.name, "f");
        assert_eq!(given.header(), "a long column name");
        assert_eq!(given.width, plain.width);
    }

    /// A column with an icon counts its badge and gap in its name's
    /// estimate; one whose path didn't load is laid out as with none.
    #[cfg(feature = "header-icon")]
    #[test]
    fn a_name_counts_its_icon() {
        let width = |column: TallTableColumn| {
            layout_columns(
                &[column],
                8.4,
                #[cfg(feature = "sort")]
                18.0,
                #[cfg(feature = "format")]
                &[0.0; 7],
                Sizes::base(),
            )
            .0[0]
                .width
        };
        let name = "a long column name";
        let icon = crate::HeaderIcon::new("text.svg", |theme| theme.foreground);
        let unloaded = TallTableColumn::new(name, ColumnKind::Float).icon(icon.clone());
        assert_eq!(width(unloaded), 159.0);
        let mut loaded = TallTableColumn::new(name, ColumnKind::Float).icon(icon);
        loaded.icon.as_mut().expect("an icon").loaded = true;
        assert_eq!(width(loaded.clone()), 183.0);
        // A kind's width past the name's leaves it as it was.
        let mut short = TallTableColumn::new("f", ColumnKind::Float);
        short.icon = loaded.icon;
        assert_eq!(width(short), 120.0);
    }

    /// A sortable column's name estimate counts its arrow's room; one that
    /// isn't sortable is laid out as without the feature.
    #[cfg(feature = "sort")]
    #[test]
    fn a_sortable_name_counts_its_arrow() {
        let width = |column: TallTableColumn| {
            layout_columns(
                &[column],
                8.4,
                18.0,
                #[cfg(feature = "format")]
                &[0.0; 7],
                Sizes::base(),
            )
            .0[0]
                .width
        };
        let name = "a long column name";
        assert_eq!(width(TallTableColumn::new(name, ColumnKind::Float)), 159.0);
        let sortable = TallTableColumn::new(name, ColumnKind::Float).sortable(true);
        assert_eq!(width(sortable), 177.0);
        // A kind's width past the name's leaves it as it was.
        let short = TallTableColumn::new("f", ColumnKind::Float).sortable(true);
        assert_eq!(width(short), 120.0);
    }
}
