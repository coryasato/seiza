//! `footer`: no fixture (no DOM contender level), so only the window's
//! checks, over rows answered from memory, through the element in a host
//! view: the values drawn at their columns' places, widths, alignments,
//! and digits, a cut text, `Null`, the label, a blank past a short list,
//! the gutter empty; kept in view at the top, the middle, and the end of
//! the scroll, the last row ending at its top and reachable by the keys,
//! `jump_to`, and the scrollbar, whose track ends there; set and removed
//! (the rows refitted, no page read for it); kept across `replace_rows`,
//! `set_rows`, and `set_columns` (cut to the new columns); the tooltip of
//! a cut value and none of a whole one; the probes. With each other
//! feature: `follow`'s tail and bottom, `sort`, `reorder`'s move by index,
//! `hide`, `resize`'s drag, `pin`'s run and its edge, `group-headers`,
//! `density`'s sizes, `format`; with `clicks` its target, with `select`
//! nothing selected and a drag clamped above it, with `copy` none of it
//! written, and a press there moving or resizing nothing.

use std::borrow::Cow;
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::{
    App, AppContext as _, Context, Entity, Hsla, IntoElement, Modifiers, MouseButton,
    MouseDownEvent, ParentElement as _, Pixels, Point, Render, Styled as _, TestAppContext,
    VisualTestContext, Window, div, point, px, size,
};

use super::super::{TallTableEvent, TallTableState, ViewAt, shown_text};
use crate::cells_text::DrawnText;
use crate::column::{ColumnKind, TallTableColumn};
use crate::delegate::{CellValue, PageLoad, TallTableDelegate, TallTablePage};
use crate::probe::CellProbe;
use crate::tall_table::TallTable;

/// The rows the tables open with.
const ROWS: u64 = 10_000;

/// Each cell its row and column, a text a column of numbers.
struct Rows(Range<u64>);

impl TallTablePage for Rows {
    fn value(&self, row: usize, column: usize) -> Option<CellValue<'_>> {
        let row = self.0.start + row as u64;
        Some(CellValue::Text(Cow::Owned(format!("r{row}c{column}"))))
    }

    fn heap_bytes(&self) -> usize {
        1024
    }
}

/// Every read answered at once, counted.
struct Memory {
    reads: Rc<RefCell<u64>>,
}

impl TallTableDelegate for Memory {
    type Page = Rows;
    type Request = u64;

    fn load_page(&mut self, rows: Range<u64>, _: &mut App) -> (u64, PageLoad<Rows>) {
        let mut reads = self.reads.borrow_mut();
        *reads += 1;
        (*reads, Box::pin(std::future::ready(Ok(Rows(rows)))))
    }

    fn cancel(&mut self, _: u64, _: &mut App) {}

    #[cfg(feature = "sort")]
    fn sort(&mut self, _: &[crate::Sort], _: &mut App) -> Result<(), crate::SortRefused> {
        Ok(())
    }
}

/// The host: the table alone.
struct Shell {
    table: Entity<TallTableState<Memory>>,
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(TallTable::new(&self.table))
    }
}

/// The columns: a label's text, a float, an integer, a text, a float, a
/// text: each a kind's width.
fn columns() -> Vec<TallTableColumn> {
    [
        ("label", ColumnKind::Text),
        ("float", ColumnKind::Float),
        ("count", ColumnKind::Integer { max_chars: 6 }),
        ("note", ColumnKind::Text),
        ("empty", ColumnKind::Float),
        ("past", ColumnKind::Text),
    ]
    .into_iter()
    .map(|(name, kind)| {
        let column = TallTableColumn::new(name, kind);
        #[cfg(feature = "sort")]
        let column = column.sortable(true);
        column
    })
    .collect()
}

/// The host's values: the label, a float its column rounds, an integer, a
/// text too long for its column, `Null`; none for the last column.
fn values() -> Vec<CellValue<'static>> {
    vec![
        CellValue::Text("All 122 groups".into()),
        CellValue::Float(1_234.567_890_123),
        CellValue::Text("42".into()),
        CellValue::Text("a total far too long to fit in its column at all".into()),
        CellValue::Null,
    ]
}

struct Sheet<'a> {
    cx: &'a mut VisualTestContext,
    table: Entity<TallTableState<Memory>>,
    reads: Rc<RefCell<u64>>,
    events: Rc<RefCell<Vec<TallTableEvent>>>,
    _subscription: gpui_kit::Subscription,
}

impl<'a> Sheet<'a> {
    fn open(cx: &'a mut TestAppContext, columns: Vec<TallTableColumn>, rows: u64) -> Self {
        cx.update(|cx| {
            gpui_kit::component::init(cx);
            crate::init(cx);
        });
        let reads: Rc<RefCell<u64>> = Rc::default();
        let memory = Memory {
            reads: reads.clone(),
        };
        // Opened at no rows, given its rows once sized: only its first
        // pages are read.
        let (shell, cx) = cx.add_window_view(move |_, cx| {
            let table = cx.new(|cx| {
                TallTableState::new(memory, columns, 0, Default::default(), cx)
                    .probe_frames(true)
                    .probe_cells(true)
            });
            Shell { table }
        });
        cx.simulate_resize(size(px(1440.), px(900.)));
        let table = shell.read_with(cx, |shell, _| shell.table.clone());
        let events: Rc<RefCell<Vec<TallTableEvent>>> = Rc::default();
        let subscription = cx.update(|_, cx| {
            let events = events.clone();
            cx.subscribe(&table, move |_, event: &TallTableEvent, _| {
                events.borrow_mut().push(event.clone())
            })
        });
        let mut sheet = Self {
            cx,
            table,
            reads,
            events,
            _subscription: subscription,
        };
        sheet.draw();
        sheet.update(|table, cx| table.set_rows(rows, cx));
        sheet
    }

    fn draw(&mut self) {
        for _ in 0..2 {
            self.cx.run_until_parked();
            self.cx.update(|window, cx| window.draw(cx).clear(cx));
        }
    }

    fn read<T>(&mut self, read: impl FnOnce(&TallTableState<Memory>) -> T) -> T {
        self.table.read_with(self.cx, |table, _| read(table))
    }

    fn update<T>(
        &mut self,
        update: impl FnOnce(&mut TallTableState<Memory>, &mut Context<TallTableState<Memory>>) -> T,
    ) -> T {
        let result = self.table.update(self.cx, update);
        self.draw();
        result
    }

    fn reads(&mut self) -> u64 {
        *self.reads.borrow()
    }

    fn take_events(&mut self) -> Vec<TallTableEvent> {
        std::mem::take(&mut *self.events.borrow_mut())
    }

    /// The footer's text the last frame drew, by column index.
    fn footer_drawn(&mut self) -> Vec<DrawnText> {
        self.read(|table| table.footer_state.drawn.borrow().clone())
    }

    /// The body's text the last frame drew.
    fn body_drawn(&mut self) -> Vec<DrawnText> {
        self.read(|table| table.drawn_text.borrow().clone())
    }

    /// The last frame's cell probes: the body's, then the footer's.
    fn cells(&mut self) -> Vec<CellProbe> {
        self.take_events()
            .into_iter()
            .rev()
            .find_map(|event| match event {
                TallTableEvent::Cells(cells) => Some(cells),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// The viewport's height, the footer's top in the body.
    fn footer_top(&mut self) -> f32 {
        self.read(|table| f32::from(table.viewport().height))
    }

    /// The bottom of the last visible row, in the body.
    fn last_bottom(&mut self) -> f32 {
        self.read(|table| {
            let row_h = f64::from(f32::from(table.sizes().row()));
            let last = table.scroll.visible().end - 1;
            ((table.scroll.offset_of(last) + 1.0) * row_h) as f32
        })
    }

    /// The middle of the footer's cell at `place`.
    fn footer_cell(&mut self, place: usize) -> Point<Pixels> {
        self.read(|table| {
            let column = &table.columns[place];
            let x = table.gutter_width()
                + table.place().left(place, column.x, table.scroll_x)
                + column.width / 2.0;
            let y = f32::from(table.viewport().height) + f32::from(table.sizes().row()) / 2.0;
            table.body.origin + point(px(x), px(y))
        })
    }

    /// The middle of a visible body cell at `place`, `rows` down the view.
    fn body_cell(&mut self, rows: f32, place: usize) -> Point<Pixels> {
        self.read(|table| {
            let column = &table.columns[place];
            let x = table.gutter_width()
                + table.place().left(place, column.x, table.scroll_x)
                + column.width / 2.0;
            table.body.origin + point(px(x), table.sizes().row() * rows)
        })
    }

    fn press(&mut self, at: Point<Pixels>, button: MouseButton, click_count: usize) {
        self.cx.simulate_event(MouseDownEvent {
            position: at,
            modifiers: Modifiers::default(),
            button,
            click_count,
            first_mouse: false,
        });
        self.draw();
    }

    fn release(&mut self, at: Point<Pixels>, button: MouseButton) {
        self.cx.simulate_mouse_up(at, button, Modifiers::default());
        self.draw();
    }

    /// The pointer moved to `at` and rested past the tooltip's delay.
    fn rest(&mut self, at: Point<Pixels>) {
        self.cx.simulate_mouse_move(at, None, Modifiers::default());
        self.draw();
        self.cx.executor().advance_clock(Duration::from_millis(600));
        self.draw();
    }

    fn tooltip(&mut self) -> Option<String> {
        self.read(|table| {
            let hover = table.hover.as_ref()?;
            hover.tooltip.as_ref().map(|(text, _)| text.to_string())
        })
    }
}

/// The drawn footer text of column `index`.
fn at(drawn: &[DrawnText], index: usize) -> Option<&DrawnText> {
    drawn.iter().find(|cell| cell.column == index)
}

fn muted(cx: &mut VisualTestContext) -> Hsla {
    cx.update(|_, cx| gpui_kit::component::ActiveTheme::theme(cx).muted_foreground)
}

fn foot_foreground(cx: &mut VisualTestContext) -> Hsla {
    cx.update(|_, cx| gpui_kit::component::ActiveTheme::theme(cx).table_foot_foreground)
}

// --- the base ---

/// Each value at its column's place and width, in its alignment and its
/// column's digits; the label, a cut text, `Null` muted, nothing past a
/// short list, the gutter empty; its probes marked as the footer's.
#[gpui_kit::test]
fn the_footer_draws_each_value_as_its_columns_cells(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(), ROWS);
    assert!(sheet.footer_drawn().is_empty(), "no footer before it's set");
    sheet.update(|table, cx| table.set_footer(Some(values()), cx));
    let drawn = sheet.footer_drawn();
    let body = sheet.body_drawn();
    let (laid_out, row_h, top, body_y) = sheet.read(|table| {
        (
            table.columns.clone(),
            f32::from(table.sizes().row()),
            f32::from(table.viewport().height),
            f32::from(table.body.origin.y),
        )
    });
    // Every value given is drawn, at its column's box; the last column
    // has none.
    assert_eq!(
        drawn.iter().map(|cell| cell.column).collect::<Vec<_>>(),
        [0, 1, 2, 3, 4]
    );
    for cell in &drawn {
        let column = &laid_out[cell.column];
        let in_body = body
            .iter()
            .find(|body| body.column == cell.column)
            .expect("a body cell in the column");
        assert_eq!(
            (cell.cell.origin.x, cell.cell.size.width),
            (in_body.cell.origin.x, in_body.cell.size.width),
            "column {}'s box is its body cells'",
            column.name
        );
        assert_eq!(
            f32::from(cell.cell.origin.y),
            body_y + top,
            "at the footer's top"
        );
        assert_eq!(f32::from(cell.cell.size.height), row_h);
        // Its text as its column shows the value.
        let shown = shown_text(column, values()[cell.column].clone());
        if cell.column == 3 {
            assert!(
                cell.text.ends_with('…') && shown.starts_with(cell.text.trim_end_matches('…')),
                "a long text cut: {}",
                cell.text
            );
        } else {
            assert_eq!(cell.text, shown);
        }
    }
    assert_eq!(at(&drawn, 0).unwrap().text, "All 122 groups");
    assert_ne!(
        at(&drawn, 1).unwrap().text,
        "1234.567890123",
        "the float rounded to its column's digits"
    );
    // Numbers at the right, text at the left.
    let float = at(&drawn, 1).unwrap();
    let label = at(&drawn, 0).unwrap();
    // The test font's advance is 8.4 px a character.
    let end = float.x + 8.4 * float.text.chars().count() as f32;
    let right = f32::from(float.cell.origin.x + float.cell.size.width);
    assert!(end > right - 16.0 && end <= right, "{end} in {right}");
    assert!(label.x < f32::from(label.cell.origin.x) + 16.0);
    // `Null` muted, the rest the foot's foreground.
    let (muted, foreground) = (muted(sheet.cx), foot_foreground(sheet.cx));
    assert_eq!(at(&drawn, 4).unwrap().text, "NULL");
    assert_eq!(at(&drawn, 4).unwrap().color, muted);
    assert!(
        drawn
            .iter()
            .filter(|cell| cell.column != 4)
            .all(|cell| cell.color == foreground)
    );
    // Nothing in the gutter: the leftmost text is the first column's.
    let gutter = sheet.read(|table| f32::from(table.body.origin.x) + table.gutter_width());
    assert!(
        drawn
            .iter()
            .all(|cell| f32::from(cell.cell.origin.x) >= gutter)
    );
    // Its probes, after the body's, marked as the footer's.
    sheet.update(|table, cx| table.jump_to(10, cx));
    let probes = sheet.cells();
    let footer: Vec<_> = probes.iter().filter(|probe| probe.footer).collect();
    assert_eq!(footer.len(), 5);
    assert_eq!(footer[0].exact, "All 122 groups");
    assert_eq!(footer[1].exact, "1234.567890123");
    assert!(
        probes
            .iter()
            .filter(|probe| !probe.footer)
            .all(|probe| probe.row >= 10)
    );
}

/// The footer stays at the bottom as the rows scroll: the rows fit what's
/// above it, and at the scroll's end the last row ends at its top, reached
/// by `jump_to`, the End key's path, and the scrollbar; the vertical track
/// ends at its top. Its layout probe says where it is.
#[gpui_kit::test]
fn the_footer_is_kept_in_view_and_the_last_row_ends_at_its_top(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(), ROWS);
    let (before_rows, before_height) =
        sheet.read(|table| (table.scroll.viewport_rows(), table.viewport().height));
    sheet.update(|table, cx| table.set_footer(Some(values()), cx));
    let (rows, height, row_h, body_h) = sheet.read(|table| {
        (
            table.scroll.viewport_rows(),
            table.viewport().height,
            table.sizes().row(),
            table.body.size.height,
        )
    });
    assert_eq!(height, before_height - row_h);
    assert_eq!(height, body_h - Scrollbar::width() - row_h);
    assert!((before_rows - rows - 1.0).abs() < 1e-9, "a row fewer");
    let footer_top = sheet.footer_top();
    // The top, the middle, the end.
    for (name, go) in [("top", 0u64), ("middle", ROWS / 2), ("end", ROWS - 1)] {
        sheet.update(|table, cx| table.jump_to(go, cx));
        assert_eq!(sheet.footer_drawn().len(), 5, "drawn at the {name}");
        let tops: Vec<f32> = sheet
            .footer_drawn()
            .iter()
            .map(|cell| f32::from(cell.cell.origin.y))
            .collect();
        let body_y = sheet.read(|table| f32::from(table.body.origin.y));
        assert!(tops.iter().all(|top| *top == body_y + footer_top));
        // No body text drawn under it.
        assert!(
            sheet
                .body_drawn()
                .iter()
                .all(|cell| f32::from(cell.visible.origin.y) < body_y + footer_top),
            "body text under the footer at the {name}"
        );
    }
    // The end, three ways: the last row's bottom at the footer's top.
    let at_end = |sheet: &mut Sheet| {
        let (end, top, max) = sheet.read(|table| {
            (
                table.scroll.visible().end,
                table.scroll.top(),
                table.scroll.max_top(),
            )
        });
        assert_eq!(end, ROWS);
        assert!((top - max).abs() < 1e-9);
        let (bottom, footer_top) = (sheet.last_bottom(), sheet.footer_top());
        assert!(
            (bottom - footer_top).abs() < 0.01,
            "{bottom} vs {footer_top}"
        );
    };
    at_end(&mut sheet);
    // The End key, through the element's bindings.
    sheet.update(|table, cx| table.jump_to(0, cx));
    let focus = sheet.read(|table| table.focus_handle.clone());
    sheet.cx.update(|window, cx| window.focus(&focus, cx));
    sheet.cx.simulate_keystrokes("end");
    sheet.draw();
    at_end(&mut sheet);
    sheet.update(|table, cx| table.jump_to(0, cx));
    // The scrollbar: pressed at its track's foot, dragged past it.
    let (track_bottom, x) = sheet.read(|table| {
        (
            table.body.origin.y + table.viewport().height,
            table.body.origin.x + table.body.size.width - Scrollbar::width() / 2.0,
        )
    });
    sheet.press(point(x, track_bottom - px(2.)), MouseButton::Left, 1);
    sheet.cx.simulate_mouse_move(
        point(x, track_bottom + px(200.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    sheet.draw();
    sheet.release(point(x, track_bottom + px(200.)), MouseButton::Left);
    at_end(&mut sheet);
    // The track ends at its top, and the thumb within it.
    let (thumb, height) = sheet.read(|table| (table.vertical_thumb(), table.viewport().height));
    assert!(thumb.offset + thumb.length <= f32::from(height) + 0.01);
    let track = sheet
        .take_events()
        .into_iter()
        .rev()
        .find_map(|event| match event {
            TallTableEvent::Scrollbar { track, .. } => Some(track),
            _ => None,
        });
    let track =
        track.or_else(|| sheet.read(|table| table.published_scrollbar.map(|(track, _)| track)));
    assert_eq!(track.unwrap().size.height, height);
    // The layout probe's box.
    let layout = sheet.read(|table| table.published_layout.is_some());
    assert!(layout);
}

/// The control: a viewport that doesn't subtract the footer leaves the
/// last row under it at the scroll's end.
#[gpui_kit::test]
fn the_control_ends_the_last_row_under_the_footer(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(), ROWS);
    sheet.update(|table, cx| {
        table.footer_state.control = super::super::footer::Control::Unsubtracted;
        table.set_footer(Some(values()), cx);
        table.jump_to(ROWS - 1, cx);
    });
    let (bottom, row_h) = (
        sheet.last_bottom(),
        sheet.read(|table| f32::from(table.sizes().row())),
    );
    let footer_top = sheet.read(|table| {
        f32::from(table.body.size.height - Scrollbar::width()) - f32::from(table.sizes().row())
    });
    assert!(
        (bottom - (footer_top + row_h)).abs() < 0.01,
        "the control's last row ends under the footer: {bottom} vs {footer_top}"
    );
}

/// The layout probe reports the footer's box, and none once it's gone.
#[gpui_kit::test]
fn the_layout_probe_reports_the_footer(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(), ROWS);
    let layout = |sheet: &mut Sheet| {
        sheet
            .take_events()
            .into_iter()
            .rev()
            .find_map(|event| match event {
                TallTableEvent::Layout(layout) => Some(layout.footer),
                _ => None,
            })
    };
    sheet.take_events();
    sheet.update(|table, cx| table.set_footer(Some(values()), cx));
    let (top, row_h) = (
        sheet.footer_top(),
        sheet.read(|table| f32::from(table.sizes().row())),
    );
    assert_eq!(
        layout(&mut sheet),
        Some(Some(crate::FooterProbe { top, height: row_h }))
    );
    sheet.update(|table, cx| table.set_footer(None, cx));
    assert_eq!(layout(&mut sheet), Some(None));
}

/// Set and removed: the rows refitted a row shorter and back, no page
/// read for it at the top (its pages are loaded), the hover gone, new
/// values drawn without a refit.
#[gpui_kit::test]
fn setting_and_removing_the_footer_refits_the_rows(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(), ROWS);
    let rows = sheet.read(|table| table.scroll.viewport_rows());
    let reads = sheet.reads();
    sheet.update(|table, cx| table.set_footer(Some(values()), cx));
    assert_eq!(sheet.reads(), reads, "no read for the footer");
    assert!((sheet.read(|table| table.scroll.viewport_rows()) - (rows - 1.0)).abs() < 1e-9);
    // New values: no refit, drawn.
    let mut changed = values();
    changed[0] = CellValue::Text("All 7 groups".into());
    sheet.update(|table, cx| table.set_footer(Some(changed.clone()), cx));
    assert!((sheet.read(|table| table.scroll.viewport_rows()) - (rows - 1.0)).abs() < 1e-9);
    assert_eq!(at(&sheet.footer_drawn(), 0).unwrap().text, "All 7 groups");
    assert_eq!(
        sheet.read(|table| table.footer().map(<[_]>::to_vec)),
        Some(changed)
    );
    // Removed: the rows back, nothing drawn, nothing read.
    let footer = sheet.footer_cell(3);
    sheet.rest(footer);
    assert!(sheet.read(|table| table.hover.is_some()));
    sheet.update(|table, cx| table.set_footer(None, cx));
    assert_eq!(sheet.reads(), reads);
    assert!((sheet.read(|table| table.scroll.viewport_rows()) - rows).abs() < 1e-9);
    assert!(sheet.footer_drawn().is_empty());
    assert!(sheet.read(|table| table.hover.is_none()), "the hover gone");
    assert!(sheet.read(|table| table.footer().is_none()));
}

/// Kept across `replace_rows`, `set_rows` (to none), and `set_columns`,
/// which cuts a value past the new columns at draw.
#[gpui_kit::test]
fn the_footer_is_kept_across_the_rows_and_the_columns(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(), ROWS);
    sheet.update(|table, cx| table.set_footer(Some(values()), cx));
    sheet.update(|table, cx| table.replace_rows(500, ViewAt::Top, cx));
    assert_eq!(sheet.footer_drawn().len(), 5);
    sheet.update(|table, cx| table.set_rows(0, cx));
    assert_eq!(sheet.footer_drawn().len(), 5, "drawn over no rows");
    sheet.update(|table, cx| table.set_rows(40, cx));
    sheet.update(|table, cx| table.set_columns(columns()[..2].to_vec(), cx));
    assert_eq!(
        sheet
            .footer_drawn()
            .iter()
            .map(|cell| cell.column)
            .collect::<Vec<_>>(),
        [0, 1],
        "cut to the new columns"
    );
    assert_eq!(sheet.read(|table| table.footer().map(<[_]>::len)), Some(5));
}

/// A cut value's tooltip is its exact text, after the delay; a whole one
/// shows none; the label none.
#[gpui_kit::test]
fn a_cut_footer_value_has_its_tooltip(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(), ROWS);
    sheet.update(|table, cx| table.set_footer(Some(values()), cx));
    let cut = sheet.footer_cell(3);
    sheet.rest(cut);
    assert_eq!(
        sheet.tooltip().as_deref(),
        Some("a total far too long to fit in its column at all")
    );
    assert!(sheet.read(|table| table.render_tooltip().is_some()));
    // The tooltip beside the footer's cell.
    let bounds = sheet.read(|table| table.tooltip_cell()).unwrap();
    let top = sheet.read(|table| table.body.origin.y + table.viewport().height);
    assert_eq!(bounds.origin.y, top);
    // A rounded float opens its exact value.
    let float = sheet.footer_cell(1);
    sheet.rest(float);
    assert_eq!(sheet.tooltip().as_deref(), Some("1234.567890123"));
    for whole in [0, 2, 4] {
        let at = sheet.footer_cell(whole);
        sheet.rest(at);
        assert_eq!(sheet.tooltip(), None, "none on column {whole}");
    }
    // From the footer to a body cell: the body's hover.
    let body = sheet.body_cell(1.5, 0);
    sheet.rest(body);
    assert!(sheet.read(|table| table.hover.as_ref().is_some_and(|hover| !hover.footer)));
}

/// The row is painted where its hit test and the layout probe put it, at
/// the viewport's foot, also in a body too short for the scrollbar and a
/// row, where the viewport is none.
#[gpui_kit::test]
fn the_footer_is_painted_where_it_is_hit(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(), ROWS);
    sheet.update(|table, cx| table.set_footer(Some(values()), cx));
    for height in [900.0, 64.0] {
        sheet.cx.simulate_resize(size(px(1440.), px(height)));
        sheet.draw();
        let painted = sheet
            .cx
            .debug_bounds("tall-table-footer")
            .expect("a painted footer");
        let (top, row_h, viewport) = sheet.read(|table| {
            (
                table.body.origin.y + table.viewport().height,
                table.sizes().row(),
                table.viewport().height,
            )
        });
        assert_eq!(painted.origin.y, top, "at {height} px");
        assert_eq!(painted.size.height, row_h);
        if height < 100.0 {
            assert_eq!(viewport, px(0.), "the case: no room for a row");
        }
        // Its middle is the footer's to the hit test.
        let middle = point(painted.origin.x + px(400.), painted.origin.y + row_h / 2.0);
        assert!(sheet.read(|table| table.footer_place_at(middle).is_some()));
    }
}

/// A footer value's tooltip goes with the footer, also in a body with no
/// room for a row, where taking the footer away refits no rows (the code
/// review's case, 2026-11-28), and no cell of it is placed.
#[gpui_kit::test]
fn the_footer_tooltip_goes_with_the_footer(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(), ROWS);
    sheet.update(|table, cx| table.set_footer(Some(values()), cx));
    sheet.cx.simulate_resize(size(px(1440.), px(64.)));
    sheet.draw();
    assert_eq!(sheet.footer_top(), 0.0, "the case: no room for a row");
    let cut = sheet.footer_cell(3);
    sheet.rest(cut);
    assert!(sheet.tooltip().is_some());
    sheet.update(|table, cx| table.set_footer(None, cx));
    assert_eq!(sheet.tooltip(), None);
    assert!(sheet.read(|table| table.render_tooltip().is_none()));
    assert!(sheet.read(|table| table.footer_cell_bounds(3).is_none()));
}

/// A text value (the host's label) is drawn as text in any column: at its
/// left and cut at its end, in a number's column too.
#[gpui_kit::test]
fn a_footer_text_is_drawn_as_text_in_a_numbers_column(cx: &mut TestAppContext) {
    let mut columns = columns();
    columns[0] = TallTableColumn::new("id", ColumnKind::Integer { max_chars: 6 });
    let mut sheet = Sheet::open(cx, columns, ROWS);
    sheet.update(|table, cx| table.set_footer(Some(values()), cx));
    let drawn = sheet.footer_drawn();
    let label = at(&drawn, 0).unwrap();
    assert!(
        label.text.starts_with("All") && label.text.ends_with('…'),
        "cut at its end: {:?}",
        label.text
    );
    assert!(
        label.x < f32::from(label.cell.origin.x) + 16.0,
        "at its left"
    );
    let cell = sheet.footer_cell(0);
    sheet.rest(cell);
    assert_eq!(sheet.tooltip().as_deref(), Some("All 122 groups"));
}

/// A footer value's tooltip stays while the rows scroll under a still
/// pointer (its cell didn't move), and across `set_rows` and
/// `replace_rows`; a sideways scroll, which moves its cell, ends it.
#[gpui_kit::test]
fn the_footer_tooltip_stays_while_the_rows_move(cx: &mut TestAppContext) {
    // Wider than the view, so a sideways scroll moves.
    let mut columns = columns();
    for index in 0..30 {
        columns.push(TallTableColumn::new(format!("x{index}"), ColumnKind::Text));
    }
    let mut sheet = Sheet::open(cx, columns, ROWS);
    sheet.update(|table, cx| table.set_footer(Some(values()), cx));
    let cut = sheet.footer_cell(3);
    sheet.rest(cut);
    let exact = Some("a total far too long to fit in its column at all".to_string());
    assert_eq!(sheet.tooltip(), exact);
    sheet.update(|table, cx| table.scroll_by(40.0, 0.0, cx));
    assert_eq!(sheet.tooltip(), exact, "kept by a scroll of the rows");
    sheet.update(|table, cx| table.jump_to(ROWS - 1, cx));
    sheet.update(|table, cx| table.set_rows(20, cx));
    sheet.update(|table, cx| table.replace_rows(500, ViewAt::Top, cx));
    assert_eq!(
        sheet.tooltip(),
        exact,
        "kept by a jump, set_rows, and a replace"
    );
    assert!(sheet.read(|table| table.render_tooltip().is_some()));
    sheet.update(|table, cx| table.scroll_by(0.0, 30.0, cx));
    assert!(sheet.read(|table| table.scroll_x) > 0.0);
    assert!(
        sheet.read(|table| table.hover.is_none()),
        "a sideways scroll ends it"
    );
}

/// A long footer text is drawn from its start alone, as a body cell's:
/// cut, its probe's `shown` the whole text, its tooltip the exact value.
#[gpui_kit::test]
fn a_long_footer_text_is_drawn_from_its_start(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(), ROWS);
    let long = "total ".repeat(1000);
    let mut values = values();
    values[3] = CellValue::Text(long.clone().into());
    sheet.update(|table, cx| table.set_footer(Some(values), cx));
    sheet.update(|table, cx| table.jump_to(5, cx));
    assert!(sheet.read(|table| table.bounded.get()) >= 1, "bounded");
    let drawn = sheet.footer_drawn();
    let cell = at(&drawn, 3).unwrap();
    assert!(
        cell.text.ends_with('…') && cell.text.len() < 100,
        "{}",
        cell.text
    );
    let probes = sheet.cells();
    let probe = probes
        .iter()
        .find(|probe| probe.footer && probe.column == 3)
        .unwrap();
    assert_eq!(probe.shown, long);
    let at = sheet.footer_cell(3);
    sheet.rest(at);
    // The exact value, at the tooltip's cap.
    let capped: String = long.chars().take(super::super::TOOLTIP_CHARS).collect();
    assert_eq!(sheet.tooltip(), Some(format!("{capped}…")));
}

// --- with the other features ---

/// Following, the footer set and removed keeps the bottom: the tail stays
/// in sight above it.
#[cfg(feature = "follow")]
#[gpui_kit::test]
fn following_keeps_the_tail_above_the_footer(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(), ROWS);
    sheet.update(|table, cx| table.follow(cx));
    assert!(sheet.read(|table| table.is_following()));
    for values in [Some(values()), None, Some(values())] {
        sheet.update(|table, cx| table.set_footer(values, cx));
        let end = sheet.read(|table| table.scroll.visible().end);
        assert_eq!(end, ROWS);
        assert!((sheet.last_bottom() - sheet.footer_top()).abs() < 0.01);
        assert!(sheet.read(|table| table.is_following()));
    }
    sheet.update(|table, cx| table.set_rows(ROWS + 50, cx));
    assert_eq!(sheet.read(|table| table.scroll.visible().end), ROWS + 50);
    assert!((sheet.last_bottom() - sheet.footer_top()).abs() < 0.01);
}

/// Kept across a sort.
#[cfg(feature = "sort")]
#[gpui_kit::test]
fn the_footer_is_kept_across_a_sort(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(), ROWS);
    sheet.update(|table, cx| table.set_footer(Some(values()), cx));
    sheet.update(|table, cx| {
        table
            .set_sort(
                vec![crate::Sort {
                    column: 1,
                    direction: crate::SortDirection::Descending,
                }],
                cx,
            )
            .unwrap()
    });
    assert_eq!(sheet.footer_drawn().len(), 5);
}

/// A move takes each value with its column (by index).
#[cfg(feature = "reorder")]
#[gpui_kit::test]
fn a_moved_column_takes_its_footer_value(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(), ROWS);
    sheet.update(|table, cx| table.set_footer(Some(values()), cx));
    let before = at(&sheet.footer_drawn(), 0).unwrap().cell.origin.x;
    sheet.update(|table, cx| table.move_columns(0..1, 3, cx));
    let drawn = sheet.footer_drawn();
    let label = at(&drawn, 0).unwrap();
    assert_eq!(label.text, "All 122 groups");
    assert!(label.cell.origin.x > before);
    let body = sheet.body_drawn();
    let in_body = body.iter().find(|cell| cell.column == 0).unwrap();
    assert_eq!(label.cell.origin.x, in_body.cell.origin.x);
}

/// A hidden column's value isn't drawn; shown again, it is.
#[cfg(feature = "hide")]
#[gpui_kit::test]
fn a_hidden_columns_footer_value_is_not_drawn(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(), ROWS);
    sheet.update(|table, cx| table.set_footer(Some(values()), cx));
    sheet.update(|table, cx| table.set_column_hidden(1, true, cx));
    assert!(at(&sheet.footer_drawn(), 1).is_none());
    assert_eq!(sheet.footer_drawn().len(), 4);
    sheet.update(|table, cx| table.set_column_hidden(1, false, cx));
    assert!(at(&sheet.footer_drawn(), 1).is_some());
}

/// `resize`'s drag widens a column's footer cell with its body cells, and
/// a press on the footer starts no resize.
#[cfg(feature = "resize")]
#[gpui_kit::test]
fn a_resized_column_widens_its_footer_cell(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(), ROWS);
    sheet.update(|table, cx| table.set_footer(Some(values()), cx));
    let width = at(&sheet.footer_drawn(), 3).unwrap().cell.size.width;
    // The band at column 3's right edge, in the header.
    let edge = sheet.read(|table| {
        let column = &table.columns[3];
        point(
            px(table.gutter_width() + column.x + column.width - table.scroll_x - 0.5),
            table.sizes().row() / 2.0,
        )
    });
    sheet.press(edge, MouseButton::Left, 1);
    sheet.cx.simulate_mouse_move(
        edge + point(px(60.), px(0.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    sheet.draw();
    sheet.release(edge + point(px(60.), px(0.)), MouseButton::Left);
    let drawn = sheet.footer_drawn();
    let cell = at(&drawn, 3).unwrap();
    assert!(cell.cell.size.width > width);
    let body = sheet.body_drawn();
    let in_body = body.iter().find(|body| body.column == 3).unwrap();
    assert_eq!(cell.cell.size.width, in_body.cell.size.width);
    // A press and a drag on the footer: no resize.
    let footer = sheet.footer_cell(3);
    sheet.press(footer, MouseButton::Left, 1);
    assert!(sheet.read(|table| table.resizing.is_none()));
    sheet.release(footer, MouseButton::Left);
}

/// `pin`'s run: a pinned value stays at the left under a sideways scroll,
/// in the pinned region; a scrolled one moves; the edge line drawn.
#[cfg(feature = "pin")]
#[gpui_kit::test]
fn a_pinned_columns_footer_value_stays(cx: &mut TestAppContext) {
    let mut columns = columns();
    for index in 0..30 {
        columns.push(TallTableColumn::new(format!("x{index}"), ColumnKind::Text));
    }
    let mut sheet = Sheet::open(cx, columns, ROWS);
    sheet.update(|table, cx| table.set_footer(Some(values()), cx));
    sheet.update(|table, cx| table.set_pinned(1, cx));
    let before = sheet.footer_drawn();
    sheet.update(|table, cx| table.scroll_by(0.0, 100.0, cx));
    let after = sheet.footer_drawn();
    assert_eq!(at(&before, 0).unwrap().x, at(&after, 0).unwrap().x);
    assert_eq!(
        at(&before, 1).unwrap().cell.origin.x - px(100.),
        at(&after, 1).unwrap().cell.origin.x
    );
    // The scrolled cell clipped at the run's edge.
    let edge =
        sheet.read(|table| table.body.origin.x + px(table.gutter_width() + table.place().edge));
    assert!(at(&after, 1).unwrap().visible.origin.x >= edge);
    assert!(sheet.read(|table| table.pin_state.line.get().is_some()));
}

/// Under group rows the footer is where it is without them.
#[cfg(feature = "group-headers")]
#[gpui_kit::test]
fn group_rows_leave_the_footer_at_the_bottom(cx: &mut TestAppContext) {
    let columns: Vec<_> = columns()
        .into_iter()
        .map(|column| column.group(["g"]))
        .collect();
    let mut sheet = Sheet::open(cx, columns, ROWS);
    sheet.update(|table, cx| table.set_footer(Some(values()), cx));
    let (bottom, body_bottom) = sheet.read(|table| {
        (
            table.body.origin.y + table.viewport().height + table.sizes().row(),
            table.body.origin.y + table.body.size.height - Scrollbar::width(),
        )
    });
    assert_eq!(bottom, body_bottom);
    assert_eq!(sheet.footer_drawn().len(), 5);
}

/// `density`'s row height is the footer's, and the rows refit under it.
#[cfg(feature = "density")]
#[gpui_kit::test]
fn the_footer_takes_the_densitys_row(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(), ROWS);
    sheet.update(|table, cx| table.set_footer(Some(values()), cx));
    sheet.update(|table, cx| table.set_density(crate::Density::new(px(40.), px(16.)), cx));
    let (row_h, height, body_h) = sheet.read(|table| {
        (
            table.sizes().row(),
            table.viewport().height,
            table.body.size.height,
        )
    });
    assert_eq!(row_h, px(40.));
    assert_eq!(height, body_h - Scrollbar::width() - row_h);
    assert_eq!(
        at(&sheet.footer_drawn(), 0).unwrap().cell.size.height,
        row_h
    );
}

/// A formatted column's value is drawn in its format.
#[cfg(feature = "format")]
#[gpui_kit::test]
fn a_formatted_columns_footer_value(cx: &mut TestAppContext) {
    let mut columns = columns();
    columns[1] = TallTableColumn::new("float", ColumnKind::Float)
        .format(crate::NumberFormat::new().decimals(2).grouping(true));
    let mut sheet = Sheet::open(cx, columns, ROWS);
    sheet.update(|table, cx| table.set_footer(Some(values()), cx));
    assert_eq!(at(&sheet.footer_drawn(), 1).unwrap().text, "1,234.57");
    // Fitted by the cells' regular measures, drawn at weight 500: never
    // drawn whole, so a medium face wider than its cell is cut (the test
    // font's every weight is one advance, so its fit, uncut, is all a
    // window shows).
    assert!(
        !at(&sheet.footer_drawn(), 1).unwrap().whole,
        "a formatted footer value may be cut"
    );
    let float = sheet.footer_cell(1);
    sheet.rest(float);
    assert_eq!(sheet.tooltip().as_deref(), Some("1234.567890123"));
}

/// With `clicks`: a press, a double press, and a context press on a
/// footer cell are `Footer(place)`; its gutter cell `Blank`.
#[cfg(feature = "clicks")]
#[gpui_kit::test]
fn a_press_on_the_footer_is_reported(cx: &mut TestAppContext) {
    use crate::click::{ClickKind, ClickTarget};
    let mut sheet = Sheet::open(cx, columns(), ROWS);
    sheet.update(|table, cx| table.set_footer(Some(values()), cx));
    sheet.take_events();
    let cell = sheet.footer_cell(2);
    sheet.press(cell, MouseButton::Left, 1);
    sheet.release(cell, MouseButton::Left);
    sheet.press(cell, MouseButton::Left, 2);
    sheet.release(cell, MouseButton::Left);
    sheet.press(cell, MouseButton::Right, 1);
    sheet.release(cell, MouseButton::Right);
    let gutter = sheet.read(|table| {
        point(
            table.body.origin.x + px(table.gutter_width() / 2.0),
            table.body.origin.y + table.viewport().height + table.sizes().row() / 2.0,
        )
    });
    sheet.press(gutter, MouseButton::Left, 1);
    sheet.release(gutter, MouseButton::Left);
    let clicks: Vec<_> = sheet
        .take_events()
        .into_iter()
        .filter_map(|event| match event {
            TallTableEvent::Clicked(click) => Some((click.kind, click.target)),
            _ => None,
        })
        .collect();
    assert_eq!(
        clicks,
        [
            (ClickKind::Press, ClickTarget::Footer(2)),
            (ClickKind::Double, ClickTarget::Footer(2)),
            (ClickKind::Context, ClickTarget::Footer(2)),
            (ClickKind::Press, ClickTarget::Blank),
        ]
    );
}

/// With `select`: a press on the footer selects nothing and starts no
/// drag; a drag-select from a cell onto it clamps at the last visible row;
/// no tint is drawn on it.
#[cfg(feature = "select")]
#[gpui_kit::test]
fn the_footer_selects_nothing(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(), ROWS);
    sheet.update(|table, cx| table.set_footer(Some(values()), cx));
    let cell = sheet.footer_cell(1);
    sheet.press(cell, MouseButton::Left, 1);
    assert!(sheet.read(|table| table.selection().is_none() && !table.is_selecting()));
    sheet.release(cell, MouseButton::Left);
    // A drag from a body cell onto the footer.
    let start = sheet.body_cell(1.5, 1);
    sheet.press(start, MouseButton::Left, 1);
    sheet
        .cx
        .simulate_mouse_move(cell, MouseButton::Left, Modifiers::default());
    sheet.draw();
    sheet.release(cell, MouseButton::Left);
    let (head, last) = sheet.read(|table| {
        let row_h = f32::from(table.sizes().row());
        let y = f32::from(table.viewport().height) - 0.5;
        let last = (table.scroll.top() + f64::from(y / row_h)).floor() as u64;
        (table.selection().map(|selection| selection.head()), last)
    });
    assert_eq!(head.map(|head| head.0), Some(last), "clamped above it");
}

/// With `copy`: a copy of every row writes none of the footer's values.
#[cfg(feature = "copy")]
#[gpui_kit::test]
fn a_copy_writes_no_footer_value(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(), 5);
    sheet.update(|table, cx| table.set_footer(Some(values()), cx));
    sheet.update(|table, cx| {
        table.set_selection(
            Some(crate::TallTableSelection::new(
                crate::selection::Kind::Rows,
                (0, 0),
                (4, 0),
            )),
            cx,
        )
    });
    sheet.take_events();
    sheet.update(|table, cx| table.copy(cx));
    let text: String = sheet
        .take_events()
        .into_iter()
        .filter_map(|event| match event {
            TallTableEvent::Copy(copy) => Some(format!("{copy:?}")),
            _ => None,
        })
        .collect();
    assert!(text.contains("r0c0"), "the copy ran: {text}");
    assert!(!text.contains("All 122 groups"));
}

/// With `reorder`: a press and a drag on the footer move nothing.
#[cfg(feature = "reorder")]
#[gpui_kit::test]
fn a_drag_on_the_footer_moves_nothing(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(), ROWS);
    sheet.update(|table, cx| table.set_footer(Some(values()), cx));
    let from = sheet.footer_cell(0);
    let to = sheet.footer_cell(3);
    sheet.press(from, MouseButton::Left, 1);
    assert!(sheet.read(|table| table.moving.is_none()));
    sheet
        .cx
        .simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    sheet.draw();
    sheet.release(to, MouseButton::Left);
    assert_eq!(
        sheet.read(|table| table.order().to_vec()),
        [0, 1, 2, 3, 4, 5]
    );
}

/// With `popover`: a cue on a row the footer half covers isn't placed: no
/// press target reaching under the footer (where it would take the
/// footer's press), no mark painted, none on the probe.
#[cfg(feature = "popover")]
#[gpui_kit::test]
fn no_cue_target_reaches_under_the_footer(cx: &mut TestAppContext) {
    no_cue_target_reaches_past_the_body(cx, true);
}

/// With `popover` and no footer set: the same at the body's own bottom,
/// over the horizontal scrollbar's strip, as a build without `footer` does.
#[cfg(feature = "popover")]
#[gpui_kit::test]
fn no_cue_target_reaches_past_the_body_without_a_footer(cx: &mut TestAppContext) {
    no_cue_target_reaches_past_the_body(cx, false);
}

#[cfg(feature = "popover")]
fn no_cue_target_reaches_past_the_body(cx: &mut TestAppContext, footer: bool) {
    let mut sheet = Sheet::open(cx, columns(), ROWS);
    sheet.update(|table, cx| {
        if footer {
            table.set_footer(Some(values()), cx);
        }
        table.set_popover_cue(Some(crate::PopoverCue::expand()), cx);
        // A button: every hovered cell cues.
        table.set_popover_button(Some(crate::PopoverButton::label("Show row")), cx);
    });
    // The last visible row half under the footer.
    let (row_h, top) = sheet.read(|table| (f32::from(table.sizes().row()), table.scroll.top()));
    let part = (sheet.read(|table| table.scroll.viewport_rows()) + top).fract();
    sheet.update(|table, cx| table.scroll_by(0.5 - part, 0.0, cx));
    let (last_top, foot) = sheet.read(|table| {
        let last = table.scroll.visible().end - 1;
        (
            (table.scroll.offset_of(last) * f64::from(row_h)) as f32,
            f32::from(table.viewport().height),
        )
    });
    assert!(
        (foot - last_top - row_h / 2.0).abs() < 0.5,
        "half a row past the body"
    );
    // Its long text hovered, in the part shown: a cue placed there.
    let at = sheet.read(|table| {
        let column = &table.columns[3];
        table.body.origin
            + point(
                px(table.gutter_width() + column.x + column.width / 2.0),
                px(last_top + row_h / 4.0),
            )
    });
    sheet.rest(at);
    // The case: the hovered cell's cue, placed as any, would reach past
    // the body.
    let (hovered, reaches) = sheet.read(|table| {
        let hover = table.hover.as_ref().map(|hover| (hover.row, hover.column));
        let reaches = hover
            .and_then(|(row, place)| table.popover_cell_bounds(row, place))
            .is_some_and(|bounds| {
                bounds.origin.y + px(crate::popover::CUE_INSET + table.cue_side())
                    > table.body.origin.y + table.viewport().height
            });
        (hover, reaches)
    });
    assert!(
        hovered.is_some_and(|(_, place)| place == 3) && reaches,
        "the case: {hovered:?} cued past the body"
    );
    // None placed: no target, no mark painted, none on the probe.
    let (placed, probe) =
        sheet.read(|table| (table.popover_state.cues.borrow().clone(), table.cue_probe()));
    assert!(placed.is_empty(), "placed: {placed:?}");
    assert!(probe.is_none());
    assert!(sheet.body_drawn().iter().all(|cell| cell.mark.is_none()));
    let table = sheet.table.clone();
    let drawn = sheet
        .cx
        .update(|window, cx| table.update(cx, |table, cx| table.render_cues(window, cx).len()));
    assert_eq!(drawn, 0, "no target past the body");
    // A row wholly in view still cues.
    let above = sheet.body_cell(1.5, 3);
    sheet.rest(above);
    assert_eq!(
        sheet.read(|table| table.popover_state.cues.borrow().len()),
        1
    );
}
