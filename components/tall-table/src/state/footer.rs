//! `footer`: a row of the host's values under the body, kept in view as
//! the rows scroll, a cell per column drawn as its column's cells (its
//! digits, `format`, and alignment; a text at the left, cut at its end, in
//! any column), at weight 500 on the theme's `table_foot`. The values are the host's, by column index, kept across
//! everything but [`TallTableState::set_footer`]: the table never reads
//! a total ("The dividing line", `PLAN.md`). The footer is a shorter
//! viewport and nothing else (`viewport()` subtracts it): no row index
//! changes and no page is read for it. A cut value's tooltip is a body
//! cell's (the one hover, its `footer` flag); with `clicks` a press there
//! is `ClickTarget::Footer`. Nothing selects, copies, opens a popover,
//! or finds there (`docs/DECISIONS.md`, "Features", 2026-11-27).

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::*;

use super::{TallTableState, cell_text, shown_text};
use crate::cells_text::{CellText, cells_text};
use crate::column::{CellKind, LaidOutColumn};
use crate::delegate::{CellValue, TallTableDelegate};
use crate::probe::CellProbe;

/// The host's values, with the feature.
#[derive(Debug, Default)]
pub(crate) struct FooterState {
    /// By column index; `None`, no footer.
    values: Option<Vec<CellValue<'static>>>,
    /// What the footer's text element drew last (tests only), apart from
    /// the body's `drawn_text`.
    #[cfg(test)]
    pub(crate) drawn: crate::cells_text::DrawnTexts,
    /// The random test's control: the viewport doesn't subtract the
    /// footer, so the last row ends under it (tests only).
    #[cfg(test)]
    pub(crate) control: Control,
}

/// The random test's negative control (tests only).
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Control {
    #[default]
    None,
    /// The viewport is the body's whole height less the scrollbar, as
    /// without the footer.
    Unsubtracted,
}

impl<D: TallTableDelegate> TallTableState<D> {
    /// The footer's values, by column index, as last set; none while
    /// there's no footer.
    pub fn footer(&self) -> Option<&[CellValue<'static>]> {
        self.footer_state.values.as_deref()
    }

    /// Sets the footer row's values, a value a column by its index (as
    /// [`TallTableState::set_columns`]' list), or takes the row away
    /// (`None`). A list shorter than the columns leaves the rest blank;
    /// one longer is cut where it's drawn. Each value is drawn as its
    /// column's cells are (a float through its column's digits and
    /// `format`, `Null` a muted `NULL`), but a text, in any column, at the
    /// left and cut at its end; the first column's label, if the host
    /// wants one, is a `Text` there.
    ///
    /// The values are kept until this is called again: across a sort,
    /// `replace_rows`, `set_rows`, `set_columns` (a value past the new
    /// columns isn't drawn), a move, a hide, and a resize. Setting or
    /// removing the row moves the viewport's bottom by a row: the rows fit
    /// what's left, the last one ending at the footer's top at the end of
    /// the scroll, and while following (`follow`) the bottom stays where
    /// it was. No event: the host set it. No page is read for it.
    pub fn set_footer(&mut self, values: Option<Vec<CellValue<'static>>>, cx: &mut Context<Self>) {
        let shown = self.footer_state.values.is_some();
        self.footer_state.values = values;
        if self.footer_state.values.is_some() != shown {
            // The layout probe's footer, and the rows refitted (the hover
            // goes with them, `fit_viewport`).
            self.layout_generation += 1;
            self.fit_viewport(cx);
        } else if let Some(hover) = self.hover.as_mut().filter(|hover| hover.footer) {
            // A hovered value may have changed: decided again.
            hover.decided = false;
        }
        cx.notify();
    }

    /// The footer's height: the row height in effect, none without values.
    #[inline(always)]
    pub(super) fn footer_height(&self) -> f32 {
        if self.footer_state.values.is_some() {
            f32::from(self.sizes().row())
        } else {
            0.0
        }
    }

    /// The viewport's height less the footer (the random test's control
    /// subtracts nothing).
    #[inline(always)]
    pub(super) fn footer_subtracted(&self) -> f32 {
        #[cfg(test)]
        if self.footer_state.control == Control::Unsubtracted {
            return 0.0;
        }
        self.footer_height()
    }

    /// Where the footer is under `position` (window pixels): `Some(place)`
    /// on a column's cell, `Some(None)` on its gutter cell or past the
    /// last column, `None` off the footer.
    pub(super) fn footer_place_at(&self, position: Point<Pixels>) -> Option<Option<usize>> {
        let height = self.footer_height();
        let top = f32::from(self.viewport().height);
        let y = f32::from(position.y - self.body.origin.y);
        let x = f32::from(position.x - self.body.origin.x);
        if height <= 0.0
            || !(top..top + height).contains(&y)
            || !(0.0..f32::from(self.body.size.width)).contains(&x)
        {
            return None;
        }
        let x = x - self.gutter_width();
        if !(0.0..self.cells_width()).contains(&x) {
            return Some(None);
        }
        let x = self.place().content_x(x, self.scroll_x);
        Some(
            self.columns
                .iter()
                .position(|column| (column.x..column.x + column.width).contains(&x)),
        )
    }

    /// The footer's value at `place`, if the host gave one there.
    fn footer_value(&self, place: usize) -> Option<&CellValue<'static>> {
        let column = self.columns.get(place)?;
        self.footer_state.values.as_ref()?.get(column.index(place))
    }

    /// What a footer value shows, and whether it's a format's text
    /// (`format`'s fitted number, which has no page of its own decimals, or
    /// a date at its form): never drawn from the value's start.
    fn footer_text(&self, column: &LaidOutColumn, value: &CellValue<'_>) -> (String, bool) {
        // A date at its form, cut at its end as any text (`format`).
        #[cfg(feature = "format")]
        if let Some(Some(date)) = column.date.as_ref().and_then(|date| date.show(value)) {
            return (date.text, true);
        }
        #[cfg(feature = "format")]
        if let Some(text) = column.format.as_ref().and_then(|format| {
            format.fit(
                &self.glyphs.advances,
                column.width - self.sizes().padding() - 1.0,
                value,
                None,
            )
        }) {
            return (text, true);
        }
        (shown_text(column, value.clone()), false)
    }

    /// The footer's font: the cells', at weight 500.
    fn footer_font(&self) -> Font {
        Font {
            weight: FontWeight::MEDIUM,
            ..self.glyphs.font.clone()
        }
    }

    /// A footer value's exact text, as a body cell's tooltip is: where its
    /// cell rounds, reflows, or cuts it (shaped in the footer's font).
    pub(super) fn footer_tooltip_text(
        &self,
        place: usize,
        window: &Window,
    ) -> Option<SharedString> {
        let value = self.footer_value(place)?;
        let column = self.columns.get(place)?;
        if *value == CellValue::Null {
            return None;
        }
        let exact = value.to_string();
        let (fitted, whole) = self.footer_text(column, value);
        #[cfg(not(feature = "format"))]
        let _ = whole;
        // A date at its form: its text, judged by its period (`format`).
        #[cfg(feature = "format")]
        let date = column
            .date
            .as_ref()
            .and_then(|date| date.show(value))
            .flatten();
        // A formatted text is fitted by the cells' regular measures and
        // drawn at weight 500, so it's shaped in the footer's font here as
        // its paint cuts it (`render_footer`).
        let shown = if whole {
            fitted
        } else {
            cell_text(column, value.clone())
        };
        let run = TextRun {
            len: shown.len(),
            font: self.footer_font(),
            color: black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let width = window
            .text_system()
            .shape_line(shown.clone().into(), self.glyphs.font_size, &[run], None)
            .width;
        let wide = f32::from(width) > column.width - self.sizes().padding();
        // A formatted text opens where it rounded or its paint cut it.
        #[cfg(feature = "format")]
        if let Some(date) = date {
            return (!date.start || wide).then(|| clipped(exact));
        }
        #[cfg(feature = "format")]
        if whole {
            let rounded = column
                .format
                .as_ref()
                .is_some_and(|format| format.rounded(&shown, value));
            return (rounded || wide).then(|| clipped(exact));
        }
        let cut = shown == exact && wide;
        (shown != exact || cut).then(|| clipped(exact))
    }

    /// The hovered footer cell, in window pixels, as the tooltip is placed
    /// beside it (with `pin`, a scrolled cell's part right of the run).
    /// None while there's no footer, so no tooltip is placed beside it.
    pub(super) fn footer_cell_bounds(&self, place: usize) -> Option<Bounds<Pixels>> {
        self.footer_state.values.as_ref()?;
        let column = self.columns.get(place)?;
        #[cfg(feature = "pin")]
        let (left, width) = {
            let pin = self.place();
            let left = pin.left(place, column.x, self.scroll_x);
            if pin.holds(place) {
                (left, column.width)
            } else {
                let visible = left.max(pin.edge);
                (visible, column.width - (visible - left))
            }
        };
        #[cfg(not(feature = "pin"))]
        let (left, width) = (column.x - self.scroll_x, column.width);
        let origin = point(
            self.body.origin.x + px(self.gutter_width() + left),
            self.body.origin.y + self.viewport().height,
        );
        Some(Bounds::new(origin, size(px(width), self.sizes().row())))
    }

    /// The footer row, over the horizontal scrollbar's strip, under the
    /// edge line (`pin`), its drawn values added to `probes`; none without
    /// values.
    pub(super) fn render_footer(
        &self,
        probes: Option<&mut Vec<CellProbe>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        #[cfg(test)]
        self.footer_state.drawn.borrow_mut().clear();
        self.footer_state.values.as_ref()?;
        let sizes = self.sizes();
        let row_h = sizes.row();
        let gutter = self.gutter_width();
        let place = self.place();
        let theme = cx.theme();
        let mut texts = Vec::new();
        #[cfg(feature = "pin")]
        let mut pinned_texts = Vec::new();
        let mut probes = probes;
        for (at, column) in self.visible_columns() {
            let Some(value) = self.footer_value(at) else {
                continue;
            };
            let (shown, whole) = self.footer_text(column, value);
            let is_number = !matches!(value, CellValue::Text(_));
            // A long text from its start alone, as a body cell's (its cut
            // proved by the regular weight's measures, which a heavier face
            // only passes sooner).
            let text = if whole {
                None
            } else {
                self.bounded_text(column, value, window, cx)
            }
            .unwrap_or_else(|| shown.clone());
            if let Some(probes) = probes.as_mut() {
                probes.push(CellProbe {
                    row: 0,
                    column: at,
                    exact: value.to_string(),
                    shown,
                    #[cfg(feature = "custom-cells")]
                    paint: Default::default(),
                    #[cfg(feature = "find")]
                    found: None,
                    #[cfg(feature = "find")]
                    current: false,
                    footer: true,
                });
            }
            let cell = CellText {
                #[cfg(feature = "popover")]
                cue: None,
                left: place.layer_left(at, column.x, self.scroll_x),
                top: 0.0,
                width: column.width,
                // A text (the host's label) as text, in any column: at the
                // left, cut at its end (`docs/DECISIONS.md`, "Features",
                // 2026-11-28).
                right: is_number && column.kind.numeric(),
                middle: is_number && matches!(column.kind, CellKind::Integer | CellKind::Decimal),
                text: text.into(),
                color: if matches!(value, CellValue::Null) {
                    theme.muted_foreground
                } else {
                    theme.table_foot_foreground
                },
                // Never whole: a formatted text is fitted by the cells'
                // regular measures and drawn at weight 500, so it's cut
                // where a medium face makes it wider than its cell (its
                // slack keeps a regular face's whole).
                #[cfg(feature = "format")]
                whole: false,
                #[cfg(feature = "find")]
                mark: crate::find::Mark::None,
                #[cfg(test)]
                row: 0,
                #[cfg(test)]
                column: column.index(at),
            };
            #[cfg(feature = "pin")]
            if place.holds(at) {
                pinned_texts.push(cell);
                continue;
            }
            texts.push(cell);
        }
        let pad = super::cell_pad(sizes);
        #[cfg(test)]
        let drawn = self.footer_state.drawn.clone();
        let text_canvas = |texts| {
            cells_text(
                texts,
                row_h,
                pad,
                #[cfg(feature = "find")]
                None,
                #[cfg(test)]
                drawn.clone(),
            )
        };
        let cells = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(gutter))
            .right(Scrollbar::width())
            .overflow_hidden();
        #[cfg(not(feature = "pin"))]
        let cells = cells.children(text_canvas(texts));
        #[cfg(feature = "pin")]
        let cells = cells.children(
            self.regions(place, text_canvas(pinned_texts), text_canvas(texts))
                .into_iter()
                .flatten(),
        );
        Some(
            div()
                .id("tall-table-footer")
                .debug_selector(|| "tall-table-footer".into())
                .absolute()
                .left_0()
                .right_0()
                // At the viewport's foot, where its hit test and the layout
                // probe put it (`footer_place_at`), also in a body too short
                // for it.
                .top(self.viewport().height)
                .h(row_h)
                .bg(theme.table_foot)
                .font_weight(FontWeight::MEDIUM)
                .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                    this.hover_at(event.position, cx);
                }))
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    if !*hovered && this.hover.as_ref().is_some_and(|hover| hover.footer) {
                        this.hide_tooltip(cx);
                    }
                }))
                // The gutter's cell, empty, its edge as the gutter's.
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left_0()
                        .w(px(gutter))
                        .border_r_1()
                        .border_color(theme.table_row_border),
                )
                .child(cells)
                // The top border, a step stronger than the rows' lines.
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(px(1.))
                        .bg(theme.border),
                ),
        )
    }
}

/// A tooltip's text, cut at the body's cap.
fn clipped(exact: String) -> SharedString {
    match exact.char_indices().nth(super::TOOLTIP_CHARS) {
        Some((end, _)) => format!("{}…", &exact[..end]).into(),
        None => exact.into(),
    }
}
