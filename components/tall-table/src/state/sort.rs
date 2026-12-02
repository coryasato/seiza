//! `sort`: the arrows at each sortable header's right, their clicks'
//! cycle, and what a sort does to the table. The order is the source's
//! (`TallTableDelegate::sort`); a sort changes what every row index means,
//! so whatever the table keeps by index goes: its pages, the view's place,
//! a `Rows` or `Cells` selection, the jump's highlight, a copy running
//! (`docs/DECISIONS.md`, "Features").

#[cfg(test)]
use std::sync::Arc;

use gpui_kit::component::ActiveTheme as _;
#[cfg(not(feature = "pin"))]
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{TallTableEvent, TallTableState, ViewAt};
use crate::column::{LaidOutColumn, Sizes};
use crate::delegate::TallTableDelegate;
use crate::sort::{self as order, Sort, SortColors, SortDirection, SortIcons, SortRefused};

/// The arrows drawn as glyphs of the header's face: ascending,
/// descending, and a sortable column that isn't the sort.
pub(super) const ARROWS: [char; 3] = ['↑', '↓', '↕'];

/// The least an arrow's box is: an icon's size, the text's (with
/// `density`, scaled with it).
const ICON_PX: f32 = 14.0;

/// The gap between a sortable header's name and its arrow's box.
const GAP: f32 = 4.0;

/// The target's reach past the box on its left; on its right it ends where
/// `resize`'s band begins.
const TARGET_PAD: f32 = 4.0;

/// `resize`'s band's reach left of a column's right edge: its hairline and
/// padding. The arrow's target ends there, with the feature or without.
const BAND_REACH: f32 = 5.0;

/// The arrow's box: the widest of the glyphs' advances, at least the icon
/// size, so neither a sort nor icons change a width.
fn box_width(arrow_px: f32, sizes: Sizes) -> f32 {
    arrow_px.max(sizes.scaled(ICON_PX)).ceil()
}

/// What a sortable header's name gives up for its arrow: the gap and the
/// box ([`crate::column::layout_columns`]'s `sort_room`).
pub(super) fn room(arrow_px: f32, sizes: Sizes) -> f32 {
    GAP + box_width(arrow_px, sizes)
}

/// The table's sort, with the feature.
#[derive(Default)]
pub(crate) struct SortState {
    /// The key in effect. One at most, until sorting by several columns
    /// is built: the public API's shape is a list already.
    pub(super) current: Option<Sort>,
    /// The host's icons, all three loaded; `None`: the glyphs.
    icons: Option<SortIcons>,
    /// The arrows' colors, the host's or the header's.
    colors: SortColors,
    /// The arrow a left press went down on: its release there sorts. By
    /// its column's index, as the sort is (with `reorder`, not its place).
    pub(super) pressed: Option<usize>,
    hovered: Option<usize>,
    /// The source is told the sort again once the update ends: a
    /// `replace_rows` in it, and no call has told it since.
    pub(super) tell: bool,
    /// `set_columns` cleared a sort whose column is gone (`follow`): its
    /// reset lets following go at the update's end, unless a later call
    /// decided following first (a `replace_rows`, a jump, `follow`).
    #[cfg(feature = "follow")]
    pub(super) lets_go: bool,
    /// A `replace_rows` came in the update.
    replaced: bool,
    /// The random test's control: a replace that doesn't tell the source
    /// the sort.
    #[cfg(test)]
    pub(crate) untold: bool,
    /// What the last frame drew of the arrows, for the tests.
    #[cfg(test)]
    pub(crate) drawn: Vec<DrawnArrow>,
    /// Each visible header cell's right padding as the last frame built it,
    /// for the tests.
    #[cfg(test)]
    pub(crate) header_padding: Vec<(usize, Option<DefiniteLength>)>,
    /// The asset source the icons are checked against, for the tests (the
    /// test app's loads nothing).
    #[cfg(test)]
    pub(crate) assets: Option<Arc<dyn AssetSource>>,
    #[cfg(test)]
    pub(crate) control: Control,
}

/// The sort fixture's cycle control (`fixtures/sort.json`): a way to get
/// the cycle wrong that the fixture must catch.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Control {
    #[default]
    None,
    /// Every kind descending first, as `DataTable`'s cycle.
    DescendingFirst,
}

/// An arrow as drawn (tests only).
#[cfg(test)]
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DrawnArrow {
    /// Its column's index (with `reorder`, not its place).
    pub(crate) column: usize,
    pub(crate) arrow: Arrow,
    pub(crate) color: Hsla,
    /// The target, in window pixels.
    pub(crate) target: Bounds<Pixels>,
}

/// What an arrow is drawn with (tests only).
#[cfg(test)]
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Arrow {
    Glyph(char),
    Icon(SharedString),
}

impl<D: TallTableDelegate> TallTableState<D> {
    /// The order the rows are read in: its keys, the first the most
    /// significant; none for the source's own order. At most one today.
    pub fn sort(&self) -> &[Sort] {
        self.sort_state.current.as_slice()
    }

    /// Sorts by `keys` (none: the source's own order), as a click on an
    /// arrow does; the same sort again re-reads every row (a host whose rows
    /// moved within the order). The source's refusal is returned, and
    /// nothing changes; so is the table's own, for a column past the end or
    /// not sortable (a host's mistake: a debug assertion), for more than one
    /// key (sorting by several columns isn't built; the list is the API's
    /// shape, so a host may ask and fall back to one), and on a closed
    /// table, whose source is never told anything again.
    pub fn set_sort(&mut self, keys: Vec<Sort>, cx: &mut Context<Self>) -> Result<(), SortRefused> {
        self.sort_by(&keys, cx)
    }

    /// `set_sort`, and a click's sort, by `keys`.
    fn sort_by(&mut self, keys: &[Sort], cx: &mut Context<Self>) -> Result<(), SortRefused> {
        if self.closed {
            return Err(SortRefused::new("The table is closed"));
        }
        if keys.len() > 1 {
            return Err(SortRefused::new(
                "Sorting by more than one column isn't built",
            ));
        }
        let sort = keys.first().copied();
        if let Some(sort) = sort
            && !self
                .column_info
                .get(sort.column)
                .is_some_and(|column| column.sortable)
        {
            let refused = SortRefused::new(match self.column_info.get(sort.column) {
                Some(column) => format!("Column {} isn't sortable", column.name()),
                None => format!("There's no column {}", sort.column),
            });
            // The tests reach it on purpose (the random test's refused sorts).
            #[cfg(not(test))]
            debug_assert!(false, "set_sort: {}", refused.message);
            return Err(refused);
        }
        self.delegate.sort(keys, cx)?;
        self.apply_sort(sort, cx);
        Ok(())
    }

    /// Draws the arrows from `icons` (`None`: the glyphs). Each path is
    /// loaded from the asset source once, here, never in a frame; if any
    /// doesn't load, the glyphs are drawn until a later call's do, and
    /// this answers `false`, with no assertion (a host may ask and call
    /// again); `true` otherwise, `None` included. So the paths come from a source that
    /// answers at the call, an embedded one (`icon_assets!`); gpui-kit's
    /// default source on the web downloads an icon after its first load,
    /// which fails, and says nothing when it's in.
    pub fn set_sort_icons(&mut self, icons: Option<SortIcons>, cx: &mut Context<Self>) -> bool {
        #[cfg(test)]
        let source = self
            .sort_state
            .assets
            .clone()
            .unwrap_or_else(|| cx.asset_source().clone());
        #[cfg(not(test))]
        let source = cx.asset_source().clone();
        let mut loaded = true;
        self.sort_state.icons = icons.filter(|icons| {
            let paths = [&icons.ascending, &icons.descending, &icons.unsorted];
            loaded = paths
                .into_iter()
                .all(|path| matches!(source.load(path), Ok(Some(_))));
            loaded
        });
        cx.notify();
        loaded
    }

    /// Draws the arrows in `colors` (glyphs and icons alike), each resolved
    /// every frame; [`SortColors::default`] is the header's text color, as
    /// without a call.
    pub fn set_sort_colors(&mut self, colors: SortColors, cx: &mut Context<Self>) {
        self.sort_state.colors = colors;
        cx.notify();
    }

    /// The arrows' colors in effect ([`Self::set_sort_colors`]).
    pub fn sort_colors(&self) -> SortColors {
        self.sort_state.colors
    }

    /// A click on column `column`'s arrow: the next sort in its cycle. A
    /// refusal emits [`TallTableEvent::SortRefused`], and the order is as
    /// it was.
    fn click_sort(&mut self, column: usize, cx: &mut Context<Self>) {
        let Some(info) = self.column_info.get(column) else {
            return;
        };
        #[cfg(test)]
        let kind = match self.sort_state.control {
            Control::DescendingFirst => crate::ColumnKind::Float,
            Control::None => info.kind(),
        };
        #[cfg(not(test))]
        let kind = info.kind();
        let keys = Vec::from_iter(order::next(self.sort_state.current, column, kind));
        if let Err(refused) = self.sort_by(&keys, cx)
            && !keys.is_empty()
        {
            cx.emit(TallTableEvent::SortRefused(keys, refused));
        }
    }

    /// The source accepted `sort`: the reset (`reset_rows`, the view at the
    /// top), `Sorted`, and the reads planned once the update ends, after
    /// subscribers hear it. The source has heard the sort in effect: a
    /// pending tell goes.
    fn apply_sort(&mut self, sort: Option<Sort>, cx: &mut Context<Self>) {
        self.sort_state.current = sort;
        self.sort_state.pressed = None;
        self.sort_state.tell = false;
        // The random test's `KeepFindOnSort` (`find`).
        #[cfg(all(test, feature = "find"))]
        let kept = self.keep_find_on_sort();
        // And `KeepPopoverOnSort` (`popover`).
        #[cfg(all(test, feature = "popover"))]
        let kept_popover = self.keep_popover_on_sort();
        self.reset_rows(ViewAt::Top, cx);
        #[cfg(all(test, feature = "find"))]
        if kept.is_some() {
            self.find_state.out = kept;
        }
        #[cfg(all(test, feature = "popover"))]
        self.put_back_popover(kept_popover);
        cx.emit(TallTableEvent::Sorted(Vec::from_iter(sort)));
        self.reset_load(cx);
    }

    /// `replace_rows` in this update: with a sort in effect, the new
    /// source is told it once the update ends; a later `set_columns`
    /// clearing the sort resets nothing more.
    pub(super) fn replaced(&mut self) {
        self.sort_state.replaced = true;
        #[cfg(test)]
        let untold = self.sort_state.untold;
        #[cfg(not(test))]
        let untold = false;
        if !self.closed && self.sort_state.current.is_some() && !untold {
            self.sort_state.tell = true;
        }
    }

    /// Whether the reads wait for the update's end: the source is told the
    /// sort first.
    pub(super) fn sort_holds_reads(&self) -> bool {
        self.sort_state.tell
    }

    /// The update ended (`reset_load`), before its reads are planned:
    /// following let go for `set_columns`' reset if nothing decided it
    /// since, then the sort told to the new source if a `replace_rows`
    /// came. A refusal clears the sort with the view where the replace put
    /// it, and returns `true`: its events are emitted, and the reads wait
    /// for the subscribers to hear them.
    pub(super) fn sort_after_update(&mut self, cx: &mut Context<Self>) -> bool {
        self.sort_state.replaced = false;
        #[cfg(feature = "follow")]
        if self.sort_state.lets_go {
            self.reset_following(false, cx);
        }
        if !std::mem::take(&mut self.sort_state.tell) || self.closed {
            return false;
        }
        let Some(sort) = self.sort_state.current else {
            return false;
        };
        let Err(refused) = self.delegate.sort(&[sort], cx) else {
            return false;
        };
        let cleared = self.delegate.sort(&[], cx);
        debug_assert!(cleared.is_ok(), "a source refused going back to none");
        self.sort_state.current = None;
        // The rows are read in the source's order now (`find`).
        #[cfg(feature = "find")]
        self.reset_find(cx);
        cx.emit(TallTableEvent::Sorted(Vec::new()));
        cx.emit(TallTableEvent::SortRefused(vec![sort], refused));
        cx.notify();
        true
    }

    /// The sorted column's name, before `set_columns` replaces them.
    pub(super) fn sorted_name(&self) -> Option<SharedString> {
        let sort = self.sort_state.current?;
        self.column_info
            .get(sort.column)
            .map(|column| column.name().clone())
    }

    /// A column was hidden (`hide`): an arrow pressed or hovered on a hidden
    /// column forgotten, so a release finds nothing to sort by.
    #[cfg(feature = "hide")]
    pub(super) fn forget_hidden_arrows(&mut self) {
        for state in [&mut self.sort_state.pressed, &mut self.sort_state.hovered] {
            if state.is_some_and(|index| {
                self.column_info
                    .get(index)
                    .is_none_or(|column| column.hidden)
            }) {
                *state = None;
            }
        }
    }

    /// The columns were replaced: the arrow pressed and hovered forgotten
    /// (their indices are other columns now), and the sort stays if the
    /// column at its index has the name it had (`name`) and is sortable,
    /// else it's cleared at once: the source told none (whatever it
    /// answers: a source must accept going back to none; one that refuses
    /// is debug-asserted), since its index no longer names its column, and
    /// `Sorted` with no keys. Its reset runs at once (the view at the top,
    /// so a later call in the update stands), but for following, let go at
    /// the update's end unless a later call decided it: so a
    /// `replace_rows(End)` after it keeps following as it was. After a
    /// `replace_rows` in the update, there's no reset: the replace's covers
    /// it. Either order of the two ends the same. A closed table's source
    /// isn't told.
    pub(super) fn keep_sort(&mut self, name: Option<SharedString>, cx: &mut Context<Self>) {
        self.sort_state.pressed = None;
        self.sort_state.hovered = None;
        let Some(sort) = self.sort_state.current else {
            return;
        };
        let kept = self
            .column_info
            .get(sort.column)
            .is_some_and(|column| column.sortable && Some(column.name()) == name.as_ref());
        if kept {
            return;
        }
        if self.closed {
            self.sort_state.current = None;
            return;
        }
        let cleared = self.delegate.sort(&[], cx);
        debug_assert!(cleared.is_ok(), "a source refused going back to none");
        self.sort_state.current = None;
        // The source has heard the sort in effect.
        self.sort_state.tell = false;
        if !self.sort_state.replaced {
            self.reset_kept_by_row(ViewAt::Top, cx);
            #[cfg(feature = "follow")]
            {
                self.tail_drawn = 0;
                self.sort_state.lets_go = true;
            }
        }
        cx.emit(TallTableEvent::Sorted(Vec::new()));
        self.reset_load(cx);
    }

    /// The room the column at place `at` (laid out as `column`) leaves its
    /// arrow, if it draws one: sortable, and wide enough for its padding,
    /// the gap, and the box. With `header-icon`, for its icon's room too: a
    /// header too narrow for the icon, the name, and the arrow loses the
    /// arrow first.
    pub(super) fn arrow_room(&self, at: usize, column: &LaidOutColumn) -> Option<f32> {
        let sizes = self.sizes();
        let room = room(self.glyphs.arrow_px, sizes);
        #[cfg(feature = "header-icon")]
        let taken = sizes.padding() + self.icon_room(at, column).unwrap_or(0.0);
        #[cfg(not(feature = "header-icon"))]
        let taken = sizes.padding();
        (self.column_info[column.index(at)].sortable && column.width >= taken + room)
            .then_some(room)
    }

    /// The arrow box of the column at place `at` (laid out as `column`), if
    /// it draws one: its left from the column's left edge, and its width.
    pub(super) fn arrow_box(&self, at: usize, column: &LaidOutColumn) -> Option<(f32, f32)> {
        self.arrow_room(at, column)?;
        let sizes = self.sizes();
        let box_px = box_width(self.glyphs.arrow_px, sizes);
        Some((column.width - sizes.padding() / 2.0 - box_px, box_px))
    }

    /// The arrows over the header's cells, each a target of its own: under
    /// `resize`'s bands, beside `select`'s header press.
    pub(super) fn render_arrows(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        // Each drawn arrow's column's index, its place, and its right edge
        // and box left in its column's region (with `pin`, the pinned
        // columns' or the scrolled ones'), the box as the layout probe
        // reports it (`arrow_box`).
        let place = self.place();
        let visible: Vec<(usize, usize, f32, f32)> = self
            .visible_columns()
            .filter_map(|(at, column)| {
                let (box_x, _) = self.arrow_box(at, column)?;
                let left = place.layer_left(at, column.x, self.scroll_x);
                // A scrolled column's arrow cut at the scrolled columns'
                // left edge (the cells', or with `pin` the run's) isn't
                // drawn: it couldn't be pressed there.
                if !place.holds(at) && left + box_x - TARGET_PAD < 0.0 {
                    return None;
                }
                Some((column.index(at), at, left + column.width, left + box_x))
            })
            .collect();
        #[cfg(test)]
        self.sort_state.drawn.clear();
        // An arrow no longer drawn (scrolled away) never hears the pointer
        // leave or come up: its hover and press are forgotten.
        for state in [&mut self.sort_state.hovered, &mut self.sort_state.pressed] {
            if state.is_some_and(|index| !visible.iter().any(|(drawn, ..)| *drawn == index)) {
                *state = None;
            }
        }
        if visible.is_empty() {
            return None;
        }
        let theme = cx.theme();
        let colors = self.sort_state.colors;
        let (sorted, hover, rest) = (
            (colors.sorted)(theme),
            (colors.hovered)(theme),
            (colors.rest)(theme),
        );
        let sizes = self.sizes();
        let box_px = box_width(self.glyphs.arrow_px, sizes);
        #[cfg(any(test, not(feature = "pin")))]
        let gutter = self.gutter_width();
        // Nothing drawn hovered while a column is carried (`reorder`); the
        // hover is still tracked, so it shows again at the release.
        #[cfg(feature = "reorder")]
        let hovered = self.sort_state.hovered.filter(|_| !self.is_moving());
        #[cfg(not(feature = "reorder"))]
        let hovered = self.sort_state.hovered;
        let mut arrows = Vec::with_capacity(visible.len());
        for (index, at, edge, box_left) in visible {
            let direction = self
                .sort_state
                .current
                .filter(|sort| sort.column == index)
                .map(|sort| sort.direction);
            let color = match direction {
                Some(_) => sorted,
                None if hovered == Some(index) => hover,
                None => rest,
            };
            let left = box_left - TARGET_PAD;
            let width = edge - BAND_REACH - left;
            let (glyph, icon) = match (&self.sort_state.icons, direction) {
                (Some(icons), Some(SortDirection::Ascending)) => (None, Some(&icons.ascending)),
                (Some(icons), Some(SortDirection::Descending)) => (None, Some(&icons.descending)),
                (Some(icons), None) => (None, Some(&icons.unsorted)),
                (None, Some(SortDirection::Ascending)) => (Some(ARROWS[0]), None),
                (None, Some(SortDirection::Descending)) => (Some(ARROWS[1]), None),
                (None, None) => (Some(ARROWS[2]), None),
            };
            #[cfg(test)]
            self.sort_state.drawn.push(DrawnArrow {
                column: index,
                arrow: match (glyph, icon) {
                    (Some(glyph), _) => Arrow::Glyph(glyph),
                    (None, icon) => Arrow::Icon(icon.cloned().unwrap_or_default()),
                },
                color,
                target: Bounds::new(
                    point(
                        self.body.origin.x
                            + px(gutter + left + if place.holds(at) { 0.0 } else { place.edge() }),
                        self.body.origin.y - sizes.row(),
                    ),
                    size(px(width), sizes.row()),
                ),
            });
            let mark = div()
                .absolute()
                .top_0()
                .h_full()
                .left(px(TARGET_PAD))
                .w(px(box_px))
                .flex()
                .items_center()
                .justify_center()
                .text_color(color);
            let mark = match (glyph, icon) {
                (Some(glyph), _) => mark.child(SharedString::from(glyph.to_string())),
                (None, Some(path)) => mark.child(
                    svg()
                        .path(path.clone())
                        .size(px(sizes.scaled(ICON_PX)))
                        .text_color(color),
                ),
                (None, None) => mark,
            };
            arrows.push((
                place.holds(at),
                div()
                    .id(("tall-table-sort", index))
                    .absolute()
                    .top_0()
                    .h_full()
                    .left(px(left))
                    .w(px(width))
                    .occlude()
                    .cursor_pointer()
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        let hovered = hovered.then_some(index);
                        if this.sort_state.hovered != hovered
                            && (hovered.is_some() || this.sort_state.hovered == Some(index))
                        {
                            this.sort_state.hovered = hovered;
                            // Drawn unhovered while a column is carried: its
                            // release redraws (`reorder`).
                            #[cfg(feature = "reorder")]
                            if this.is_moving() {
                                return;
                            }
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.hide_tooltip(cx);
                            window.focus(&this.focus_handle, cx);
                            // A finger's, under the setting: its header's
                            // press, nothing held (`clicks`).
                            #[cfg(feature = "clicks")]
                            if this.arrow_tap_is_headers(window) {
                                this.press(event, window, cx);
                                return;
                            }
                            #[cfg(not(feature = "clicks"))]
                            let _ = event;
                            this.sort_state.pressed = Some(index);
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseUpEvent, _, cx| {
                            if this.sort_state.pressed.take() == Some(index) {
                                this.click_sort(index, cx);
                            }
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseUpEvent, _, _| {
                            if this.sort_state.pressed == Some(index) {
                                this.sort_state.pressed = None;
                            }
                        }),
                    )
                    .map(|arrow| super::header_click_stops(arrow, cx))
                    .child(mark),
            ));
        }
        #[cfg(not(feature = "pin"))]
        let arrows = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(gutter))
            .right(Scrollbar::width())
            .overflow_hidden()
            .children(arrows.into_iter().map(|(_, arrow)| arrow));
        #[cfg(feature = "pin")]
        let arrows = {
            let (pinned, scrolled): (Vec<_>, Vec<_>) =
                arrows.into_iter().partition(|(holds, _)| *holds);
            self.split_layer(
                place,
                pinned.into_iter().map(|(_, arrow)| arrow),
                scrolled.into_iter().map(|(_, arrow)| arrow),
            )
        };
        Some(arrows)
    }
}
