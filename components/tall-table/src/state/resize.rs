//! `resize`: a column's width dragged at its header edge, and fitted to
//! what's drawn by a double-click there. The drag is the table's own,
//! followed by the move and release handlers the body's `canvas` registers
//! every frame, as the scrollbars' are; it holds the sideways scroll still
//! until the release (`docs/DECISIONS.md`, "Features").

use gpui_kit::component::ActiveTheme as _;
#[cfg(not(feature = "pin"))]
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{TallTableEvent, TallTableState, shown_text};
use crate::column::digits_width;
use crate::delegate::{CellValue, TallTableDelegate, TallTablePage as _};
use crate::pages::RowState;

/// The band's reach on each side of its 1 px hairline.
pub(super) const BAND_PADDING: f32 = 4.0;

/// The bands' hover group: each hairline lights up with its own band.
const BAND_GROUP: &str = "tall-table-band";

/// The random test's negative controls: ways to get a drag wrong that it
/// must catch.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Control {
    #[default]
    None,
    /// The button's release leaves the drag on.
    KeepOnRelease,
    /// A drag sets the pointer's width, whatever the column's least and
    /// most.
    Unclamped,
}

/// A band the last frame drew (tests only): its column's index, its
/// hairline's x in window pixels, and whether its region shows it there.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DrawnBand {
    pub(crate) column: usize,
    pub(crate) x: f32,
    pub(crate) shown: bool,
}

/// A column drag in progress.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Resizing {
    /// The column's index (with `reorder`, not its place: a move during
    /// the drag leaves it on its column).
    pub(super) column: usize,
    /// The pointer's x at the press, in window pixels.
    press_x: f32,
    /// The pointer's x at its last move, in window pixels.
    x: f32,
    /// The column's width at the press, as drawn.
    width: f32,
    /// Its set width at the press, as the host or a drag left it.
    was: Option<f32>,
    /// The widest a pinned column may go (`pin`): so wide that the run
    /// reaches half the cells' width, as they were at the press, or at the
    /// `set_columns` or the change of order since.
    #[cfg(feature = "pin")]
    pin_limit: f32,
}

impl<D: TallTableDelegate> TallTableState<D> {
    /// The width column `column` (an index in
    /// [`TallTableState::columns`], wherever it's drawn) is drawn at now, or
    /// `None` past the last.
    pub fn column_width(&self, column: usize) -> Option<Pixels> {
        #[cfg(feature = "reorder")]
        let laid_out = self
            .columns
            .iter()
            .find(|laid_out| laid_out.index == column);
        #[cfg(not(feature = "reorder"))]
        let laid_out = self.columns.get(column);
        laid_out.map(|column| px(column.width))
    }

    /// Each column's set width, as [`TallTableEvent::ColumnWidthsChanged`]
    /// reports them.
    pub(super) fn set_widths(&self) -> Vec<Option<Pixels>> {
        self.column_info
            .iter()
            .map(|column| column.set_width(self.sizes()))
            .collect()
    }

    /// A press on the band of the column of index `column` at `x` (window
    /// pixels): a single press starts a drag; a double-click's second press
    /// fits the column and starts none, so it can't move the fitted edge
    /// back. The column is found where the order in effect draws it, not
    /// where the frame that took the press did: a host's move may have
    /// come between, and so may a setter that left it no band (hidden, or
    /// `resizable(false)`), whose press does nothing more. A resize still
    /// on (its release unseen) ends first, as its release would end it, so
    /// its widths are reported.
    pub(super) fn press_band(
        &mut self,
        column: usize,
        x: Pixels,
        clicks: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.end_resize(cx);
        if clicks >= 2 {
            // Left on only by the `KeepOnRelease` control's release.
            self.resizing = None;
            self.fit_column(column, window, cx);
            return;
        }
        if !self.has_band(column) {
            return;
        }
        let Some(at) = self.place_of(column) else {
            return;
        };
        let (laid_out, info) = (&self.columns[at], &self.column_info[column]);
        self.resizing = Some(Resizing {
            column,
            press_x: f32::from(x),
            x: f32::from(x),
            width: laid_out.width,
            was: info.width,
            #[cfg(feature = "pin")]
            pin_limit: self.pin_limit(at),
        });
        // No tooltip until the release.
        self.hide_tooltip(cx);
        cx.notify();
    }

    /// The widest the column at place `at` may be dragged: a pinned one's
    /// drag stops where the run would pass half the view, so its release
    /// unpins nothing (`pin`).
    #[cfg(feature = "pin")]
    fn pin_limit(&self, at: usize) -> f32 {
        if !self.place().holds(at) {
            return f32::INFINITY;
        }
        // Summed here, not read from the place, whose edge stops at the
        // view's: new columns may take the run past it (`rebase_resize`).
        let run = self.pinned_in_effect().min(self.columns.len());
        let edge = self.columns[..run]
            .last()
            .map_or(0.0, |column| column.x + column.width);
        self.cells_width() / 2.0 - (edge - self.columns[at].width)
    }

    /// The pointer moved to `x` during a column drag: the width at the
    /// press plus the move since, clamped. Back at the press's x, the
    /// column's set width is what it was. A column drawn outside its min or
    /// max (a kind's width, never clamped) holds until the pointer brings
    /// it inside, so it never jumps to the bound it's past.
    pub(super) fn resize_to(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some(resizing) = self.resizing.as_mut() else {
            return;
        };
        resizing.x = f32::from(x);
        let resizing = *resizing;
        let sizes = self.sizes();
        let Some(info) = self.column_info.get_mut(resizing.column) else {
            return;
        };
        let start = resizing.width;
        let raw = start + f32::from(x) - resizing.press_x;
        let min_width = info.min_width.unwrap_or_else(|| sizes.least());
        let outside = (start < min_width && raw < min_width)
            || (start > info.max_width && raw > info.max_width);
        let set = if f32::from(x) == resizing.press_x || outside {
            resizing.was
        } else {
            let width = info.clamp_width(raw, sizes);
            #[cfg(test)]
            let width = if self.resize_control == Control::Unclamped {
                raw
            } else {
                width
            };
            // Never narrower than at the press for it, so a column pinned
            // past the half (the view narrowed) only holds.
            #[cfg(feature = "pin")]
            let width = width.min(resizing.pin_limit.max(start));
            Some(width)
        };
        if set == info.width {
            return;
        }
        info.width = set;
        // Laid out without `lay_out`'s generation bump: the release
        // reports the layout. The scroll holds (`content_width`).
        (self.columns, self.content_width) = self.glyphs.lay_out(
            &self.column_info,
            #[cfg(feature = "reorder")]
            &self.order,
            sizes,
        );
        cx.notify();
    }

    /// The drag held, ended: whether its column's width changed since the
    /// press; `None` with none held (or the `KeepOnRelease` control's
    /// release). A release's, and a hide's or a show's (`hide`), which
    /// lays out and reports once itself.
    pub(super) fn take_resized(&mut self) -> Option<bool> {
        #[cfg(test)]
        if self.resize_control == Control::KeepOnRelease {
            return None;
        }
        let resizing = self.resizing.take()?;
        Some(
            self.column_info
                .get(resizing.column)
                .is_some_and(|column| column.width != resizing.was),
        )
    }

    /// The held drag's column as `set_columns` finds it: its name, and the
    /// width the drag has set.
    pub(super) fn held_resize(&self) -> Option<(SharedString, Option<f32>)> {
        let column = self.column_info.get(self.resizing?.column)?;
        Some((column.name().clone(), column.width))
    }

    /// The drag held, over the columns `set_columns` just took: on where
    /// `held`'s column is still at its index under its name, with a band,
    /// else ended with no event. Its width stays the pointer's; the width
    /// the host gave is what a release at the press's x goes back to, and
    /// what a changed width is told from. Whether the drag had set a width,
    /// for [`Self::rebase_resize`], once the columns are laid out.
    pub(super) fn carry_resize(&mut self, held: Option<(SharedString, Option<f32>)>) -> bool {
        let (Some(mut resizing), Some((name, width))) = (self.resizing.take(), held) else {
            return false;
        };
        if !self.has_band(resizing.column) {
            return false;
        }
        let sizes = self.sizes();
        let info = &mut self.column_info[resizing.column];
        if *info.name() != name {
            return false;
        }
        let given = info.width;
        let moved = width != resizing.was;
        if moved {
            info.width = width.map(|width| info.clamp_width(width, sizes));
        }
        resizing.was = given;
        self.resizing = Some(resizing);
        moved
    }

    /// The drag carried over new columns, now laid out: one that had set no
    /// width (`moved` false) goes on from the width drawn now, where the
    /// pointer is, so its next move doesn't jump back to the old one's. A
    /// pinned column's limit is summed again over the new widths, and a
    /// width past it brought in (`pin`); the run stays the press's until
    /// the release, which computes it again.
    pub(super) fn rebase_resize(&mut self, moved: bool) {
        let Some(mut resizing) = self.resizing else {
            return;
        };
        let Some(at) = self.place_of(resizing.column) else {
            return;
        };
        if !moved {
            resizing.width = self.columns[at].width;
            resizing.press_x = resizing.x;
        }
        #[cfg(feature = "pin")]
        {
            resizing.pin_limit = self.pin_limit(at);
            let most = resizing.pin_limit.max(resizing.width);
            if moved && self.columns[at].width > most {
                self.column_info[resizing.column].width = Some(most);
                (self.columns, self.content_width) = self.glyphs.lay_out(
                    &self.column_info,
                    #[cfg(feature = "reorder")]
                    &self.order,
                    self.sizes(),
                );
            }
        }
        self.resizing = Some(resizing);
    }

    /// The columns' order changed under the drag held: its column may be in
    /// the run now, or out of it, so its limit is summed again and its width
    /// is the pointer's under it. `set_columns` resets the order, and a host
    /// that gives its own back (`set_order`) has the drag it held before.
    #[cfg(all(feature = "reorder", feature = "pin"))]
    pub(super) fn relimit_resize(&mut self, cx: &mut Context<Self>) {
        let Some(at) = self.resizing.and_then(|held| self.place_of(held.column)) else {
            return;
        };
        let limit = self.pin_limit(at);
        if let Some(resizing) = self.resizing.as_mut() {
            resizing.pin_limit = limit;
            let x = px(resizing.x);
            self.resize_to(x, cx);
        }
    }

    /// The button came up: if the column's width changed, the scroll is
    /// clamped to the new content, the layout probe reported once, and the
    /// widths emitted; otherwise nothing moved, and nothing is redone.
    pub(super) fn end_resize(&mut self, cx: &mut Context<Self>) {
        let Some(changed) = self.take_resized() else {
            return;
        };
        if changed {
            self.lay_out(cx);
            cx.emit(TallTableEvent::ColumnWidthsChanged(self.set_widths()));
        }
        // The run was held through the drag, and the view may have narrowed
        // meanwhile: computed again even when no width changed.
        #[cfg(feature = "pin")]
        self.repin(cx);
        cx.notify();
    }

    /// During a drag, the content counts as reaching at least the view's
    /// right edge: every clamp of the sideways scroll holds it, and the
    /// horizontal thumb stays where the view is, until the release.
    pub(super) fn held_content(&self, width: f32) -> f32 {
        if self.resizing.is_some() {
            width.max(self.scroll_x + self.cells_width())
        } else {
            width
        }
    }

    /// Fits column `column` (an index in [`TallTableState::columns`],
    /// wherever it's drawn) as a double-click on its header's right edge
    /// does: to its header's name (with `sort`'s arrow and
    /// `header-icon`'s badge, where they're drawn) and its visible, loaded
    /// rows, clamped to its least and most width. A numeric column fits
    /// its widest exact text at the digits' advance (so a float's rounding
    /// holds every digit), any other its widest shown text. Emits
    /// [`TallTableEvent::ColumnWidthsChanged`] if the width changed, and
    /// nothing if it didn't.
    ///
    /// A column the double-click can't reach is left as it is, and nothing
    /// else changes: an index past the last, a column `resizable(false)`,
    /// or one hidden (`hide`). Otherwise a resize still held ends first, as
    /// its release would, its widths reported. A fit isn't held to `pin`'s
    /// half of the cells' width, as a drag is: a pinned column fitted wider
    /// may leave the run, `pin`'s `TallTableEvent::Pinned` heard before the
    /// widths, as at a drag's release.
    pub fn fit_column(&mut self, column: usize, window: &Window, cx: &mut Context<Self>) {
        if !self.has_band(column) {
            return;
        }
        self.end_resize(cx);
        let Some(at) = self.place_of(column) else {
            return;
        };
        let (laid_out, info) = (&self.columns[at], &self.column_info[column]);
        // No glyph of the cells' font is narrower than 2 px, so a text cut
        // to this many characters still reaches past `max_width`.
        let max_chars = (info.max_width / 2.0).max(1.0) as usize;
        let (sizes, padding) = (self.sizes(), self.sizes().padding());
        // Cut before it's copied, then one line (`shape_line` asserts it),
        // `¶` for a break, as a cell shows it; a name too.
        let shaped = |value: CellValue<'_>| -> f32 {
            let value = match value {
                CellValue::Text(text) => {
                    CellValue::Text(text.chars().take(max_chars).collect::<String>().into())
                }
                value => value,
            };
            let text = shown_text(laid_out, value);
            (self.text_width(text.into(), window) + padding + 1.0).ceil()
        };
        let mut widest = shaped(CellValue::Text(laid_out.header().as_ref().into()));
        // A sortable header's arrow and its gap beside the name (`sort`).
        #[cfg(feature = "sort")]
        if info.sortable {
            widest += super::sort::room(self.glyphs.arrow_px, sizes);
        }
        // Its icon's badge and gap before the name (`header-icon`).
        #[cfg(feature = "header-icon")]
        {
            widest += self.icon_fit_room(column);
        }
        for row in self.scroll.visible() {
            let RowState::Loaded(page, index) = self.cache.row(row) else {
                continue;
            };
            let value = page.value(index, column).unwrap_or(CellValue::Null);
            // A date at its form, shaped (`format`).
            #[cfg(feature = "format")]
            if let Some(Some(date)) = laid_out.date.as_ref().and_then(|date| date.show(&value)) {
                widest = widest.max(shaped(CellValue::Text(date.text.into())));
                continue;
            }
            // A formatted text by its advances, plus the rule's pixel, even
            // where it falls back now: room for it is what the fit is for
            // (`format`).
            #[cfg(feature = "format")]
            if let Some(format) = &laid_out.format
                && let Some((_, text_px)) = format.measure(
                    &self.glyphs.advances,
                    &value,
                    super::page_decimals(laid_out, page, index, column),
                )
            {
                widest = widest.max((text_px + padding + 1.0).ceil());
                continue;
            }
            let width = if laid_out.kind.numeric() && value != CellValue::Null {
                // Rounded up to a whole pixel, so the budget it gives is
                // never a hair short of the count.
                let chars = value.to_string().chars().count() as f32;
                digits_width(chars, self.glyphs.number_px, padding).ceil()
            } else {
                shaped(value)
            };
            widest = widest.max(width);
        }
        let width = info.clamp_width(widest, sizes);
        // As drawn and reported: a host's width past the max is the max.
        if info.set_width(sizes) == Some(px(width)) {
            return;
        }
        self.column_info[column].width = Some(width);
        // A fit isn't clamped at the half: a pinned column fitted wider may
        // leave the run (`pin`).
        self.lay_out(cx);
        cx.emit(TallTableEvent::ColumnWidthsChanged(self.set_widths()));
        cx.notify();
    }

    /// Whether column `column` (an index) is drawn with a band when it's in
    /// view: it's there, `resizable`, and not hidden (`hide`).
    fn has_band(&self, column: usize) -> bool {
        self.column_info.get(column).is_some_and(|info| {
            #[cfg(feature = "hide")]
            if info.hidden {
                return false;
            }
            info.resizable
        })
    }

    /// The bands at each visible resizable column's right edge, over the
    /// header's cells: a 1 px hairline with [`BAND_PADDING`] on each side.
    /// With `pin`, each in its column's region, so a scrolled column's band
    /// under the run isn't drawn.
    pub(super) fn render_bands(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let (line, lit) = (theme.table_row_border, theme.border);
        let dragged = self.resizing.map(|resizing| resizing.column);
        let place = self.place();
        #[cfg(test)]
        let (window_left, cells_width) = (
            f32::from(self.body.origin.x) + self.gutter_width(),
            self.cells_width(),
        );
        #[cfg(test)]
        self.bands_drawn.borrow_mut().clear();
        let bands = self
            .visible_columns()
            .filter(|(at, column)| self.column_info[column.index(*at)].resizable)
            .map(|(at, column)| {
                // By its index, which a drag holds (`reorder`).
                let index = column.index(at);
                let edge = place.layer_left(at, column.x, self.scroll_x) + column.width;
                // The hairline's middle, from the cells' left edge.
                #[cfg(test)]
                {
                    let from = if place.holds(at) { 0.0 } else { place.edge() };
                    let x = from + edge - 0.5;
                    self.bands_drawn.borrow_mut().push(DrawnBand {
                        column: index,
                        x: window_left + x,
                        shown: (from..cells_width).contains(&x),
                    });
                }
                let band = div()
                    .id(("tall-table-band", index))
                    .group(BAND_GROUP)
                    .absolute()
                    .top_0()
                    .h_full()
                    .left(px(edge - 1.0 - BAND_PADDING))
                    .w(px(2.0 * BAND_PADDING + 1.0))
                    .occlude()
                    .cursor_col_resize()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            window.focus(&this.focus_handle, cx);
                            // A finger's, under the setting: its header's
                            // press, counted there, no resize (`clicks`).
                            #[cfg(feature = "clicks")]
                            if this.tap_is_headers(window) {
                                this.hide_tooltip(cx);
                                this.press(event, window, cx);
                                return;
                            }
                            // The table's count, which a right press
                            // doesn't add to (`clicks`).
                            #[cfg(feature = "clicks")]
                            let clicks = this.count_left(event.click_count);
                            #[cfg(not(feature = "clicks"))]
                            let clicks = event.click_count;
                            this.press_band(index, event.position.x, clicks, window, cx);
                        }),
                    )
                    .map(|band| super::header_click_stops(band, cx))
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .h_full()
                            .left(px(BAND_PADDING))
                            .w(px(1.))
                            .bg(if dragged == Some(index) { lit } else { line })
                            .group_hover(BAND_GROUP, move |line| line.bg(lit)),
                    );
                (place.holds(at), band)
            });
        #[cfg(not(feature = "pin"))]
        let bands = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(self.gutter_width()))
            .right(Scrollbar::width())
            .overflow_hidden()
            .children(bands.map(|(_, band)| band));
        #[cfg(feature = "pin")]
        // A pinned column's band is clipped to the cells only, not at the
        // run's edge: the last one's straddles it, and its right half must
        // draw and take the press. Over the scrolled region's.
        let bands = {
            let (pinned, scrolled): (Vec<_>, Vec<_>) = bands.partition(|(holds, _)| *holds);
            let [_, scrolled] = self.regions(
                place,
                std::iter::empty::<Div>(),
                scrolled.into_iter().map(|(_, band)| band),
            );
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(self.gutter_width()))
                .right(gpui_kit::component::scroll::Scrollbar::width())
                .overflow_hidden()
                .children(scrolled)
                .children(pinned.into_iter().map(|(_, band)| band))
        };
        bands
    }
}
