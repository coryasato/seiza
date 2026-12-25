//! `format`'s date forms: `cells.json`'s `dates` section run against the
//! table's own reading (`ColumnDate`) and its fallback (`shown_text`),
//! with its negative controls; and date columns drawn in a window of
//! GPUI's test app, over rows answered from memory, read back through the
//! cells' text element (`DrawnText`): each form drawn; a text drawn as
//! written, the layout probe's count, and `DatesAsWritten` once per form
//! set; the tooltip by the period's start; the width from the form's
//! example (with `density`, at a small and a large text), a zoned
//! timestamp uncut; with `resize`, a fit to the widest shown text; with
//! `footer`, a date total at its form; with `popover`, its text the exact
//! text; and a form a kind doesn't take ignored. The test app gives every
//! character 0.6 em (8.4 px at 14 px).

use std::ops::Range;
use std::time::Duration;

use gpui_kit::{
    App, AppContext as _, Modifiers, Pixels, Point, TestAppContext, VisualTestContext, point, px,
    size,
};
use serde_json::Value;

use super::super::{Paging, TallTableEvent, TallTableState, shown_text};
use super::CELLS;
use crate::cells_text::DrawnText;
use crate::column::{CellKind, ColumnKind, LaidOutColumn, TallTableColumn};
use crate::delegate::{CellValue, PageLoad, TallTableDelegate, TallTablePage};
use crate::format::{ColumnDate, DateControl};
use crate::{DateFormat, TallTableLayout};

// --- cells.json's dates ---

/// A case's form, as the fixture spells it.
fn form_of(name: &str) -> DateFormat {
    DateFormat::ALL
        .into_iter()
        .find(|form| form.label().eq_ignore_ascii_case(name))
        .unwrap_or_else(|| panic!("a form the fixture doesn't use: {name}"))
}

/// The fixture's cases that the table's reading doesn't give, under
/// `control`.
fn dates_mismatches(control: DateControl) -> Vec<String> {
    let fixture: Value = serde_json::from_str(CELLS).expect("cells.json");
    let mut mismatches = Vec::new();
    for case in fixture["dates"]["cases"].as_array().expect("cases") {
        let why = case["why"].as_str().expect("why");
        let form = form_of(case["form"].as_str().expect("form"));
        let kind = match case["kind"].as_str().expect("kind") {
            "date" => ColumnKind::Date,
            "timestamp" => ColumnKind::Timestamp,
            "text" => ColumnKind::Text,
            kind => panic!("a kind the fixture doesn't use: {kind}"),
        };
        let value = match case["text"].as_str() {
            Some(text) => CellValue::Text(text.into()),
            None => CellValue::Null,
        };
        // The base's text, for a form the kind doesn't take and a text
        // drawn as written.
        let base = LaidOutColumn {
            #[cfg(feature = "header-text")]
            header: gpui_kit::SharedString::default(),
            name: "d".into(),
            x: 0.0,
            width: 400.0,
            kind: CellKind::Text,
            budget: 46,
            format: None,
            date: None,
            #[cfg(feature = "reorder")]
            index: 0,
            #[cfg(feature = "hide")]
            hidden: false,
        };
        let date = ColumnDate::new(form, kind).map(|date| ColumnDate { control, ..date });
        let got = match date.and_then(|date| date.show(&value)) {
            Some(Some(shown)) => (shown.text, false, !shown.start),
            Some(None) => (shown_text(&base, value), true, false),
            None => (shown_text(&base, value), false, false),
        };
        let want = (
            case["shown"].as_str().expect("shown").to_string(),
            case["as_written"].as_bool().expect("as_written"),
            case["tooltip"].as_bool().expect("tooltip"),
        );
        if got != want {
            mismatches.push(format!("{why}: {got:?}; the fixture's {want:?}"));
        }
    }
    mismatches
}

#[test]
fn dates_fixture() {
    let mismatches = dates_mismatches(DateControl::None);
    assert!(mismatches.is_empty(), "{mismatches:#?}");
}

#[test]
fn dates_controls_fail() {
    for control in [
        DateControl::UncheckedDay,
        DateControl::QuarterFromDay,
        DateControl::WeekByCalendarYear,
        DateControl::TooltipOnStart,
        DateControl::YearRepadded,
        DateControl::ZoneDropped,
    ] {
        assert!(
            !dates_mismatches(control).is_empty(),
            "{control:?} passed the dates fixture"
        );
    }
}

/// A float in a date column draws as the base draws it, uncounted.
#[test]
fn a_float_in_a_date_column_is_the_bases() {
    let date = ColumnDate::new(DateFormat::Year, ColumnKind::Date).expect("taken");
    assert_eq!(date.show(&CellValue::Float(1.5)), None);
    assert_eq!(date.show(&CellValue::Null), None);
}

// --- in a window ---

/// The columns, by index.
const MONTH: usize = 0;
const MINUTE: usize = 1;
const SECOND: usize = 2;
const PLAIN: usize = 3;
const IGNORED: usize = 4;
const LABEL: usize = 5;
const EVERY: usize = 6;

/// A date at Month (a month's start on even rows, its 15th on odd, a day
/// past its month, a NULL, and a float on rows ending 7, 8, and 9), a
/// zoned timestamp at Minute and one at Second, a date with no form, a
/// date at Day (a form its kind doesn't take), a text at Year (ignored),
/// and a timestamp at `every`.
fn columns(every: DateFormat) -> Vec<TallTableColumn> {
    vec![
        TallTableColumn::new("day", ColumnKind::Date).date(DateFormat::Month),
        TallTableColumn::new("at", ColumnKind::Timestamp).date(DateFormat::Minute),
        TallTableColumn::new("to", ColumnKind::Timestamp).date(DateFormat::Second),
        TallTableColumn::new("plain", ColumnKind::Date),
        TallTableColumn::new("ignored", ColumnKind::Date).date(DateFormat::Day),
        TallTableColumn::new("label", ColumnKind::Text).date(DateFormat::Year),
        TallTableColumn::new("every", ColumnKind::Timestamp).date(every),
    ]
}

/// Whether row `row` of the Month column draws as written.
fn as_written(row: u64) -> bool {
    row % 10 == 7
}

fn value(row: u64, column: usize) -> CellValue<'static> {
    match column {
        MONTH => match row % 10 {
            7 => CellValue::Text("2025-02-30".into()),
            8 => CellValue::Null,
            9 => CellValue::Float(1.5),
            _ => {
                let month = row % 12 + 1;
                let day = if row.is_multiple_of(2) { 1 } else { 15 };
                CellValue::Text(format!("2025-{month:02}-{day:02}").into())
            }
        },
        MINUTE => CellValue::Text("2025-03-14 09:30:00 UTC".into()),
        SECOND => CellValue::Text("2025-03-14 09:30:15.5 UTC".into()),
        LABEL => CellValue::Text("2025-03-14 a label".into()),
        EVERY => CellValue::Text("2025-03-14 09:30:15".into()),
        _ => CellValue::Text("2025-03-14".into()),
    }
}

struct Rows(Range<u64>);

impl TallTablePage for Rows {
    fn value(&self, row: usize, column: usize) -> Option<CellValue<'_>> {
        Some(value(self.0.start + row as u64, column))
    }

    fn heap_bytes(&self) -> usize {
        1024
    }

    #[cfg(feature = "custom-cells")]
    fn paint(&self, _: usize, _: usize) -> crate::CellPaint {
        crate::CellPaint::default()
    }
}

struct Memory;

impl TallTableDelegate for Memory {
    type Page = Rows;
    type Request = u64;

    fn load_page(&mut self, rows: Range<u64>, _: &mut App) -> (u64, PageLoad<Rows>) {
        (rows.start, Box::pin(std::future::ready(Ok(Rows(rows)))))
    }

    fn cancel(&mut self, _: u64, _: &mut App) {}
}

type Table = TallTableState<Memory>;

/// The table, its events heard from its first frame.
struct Shell(
    gpui_kit::Entity<Table>,
    #[expect(dead_code)] gpui_kit::Subscription,
);

impl gpui_kit::Render for Shell {
    fn render(
        &mut self,
        _: &mut gpui_kit::Window,
        _: &mut gpui_kit::Context<Self>,
    ) -> impl gpui_kit::IntoElement {
        use gpui_kit::{ParentElement as _, Styled as _};
        gpui_kit::div()
            .size_full()
            .text_size(gpui_kit::rems(crate::state::TEXT_REMS))
            .child(self.0.clone())
    }
}

/// The table in a 1600×400 window, its events heard.
struct Sheet<'a> {
    cx: &'a mut VisualTestContext,
    table: gpui_kit::Entity<Table>,
    events: std::rc::Rc<std::cell::RefCell<Vec<TallTableEvent>>>,
}

impl<'a> Sheet<'a> {
    fn open(cx: &'a mut TestAppContext, columns: Vec<TallTableColumn>) -> Self {
        cx.update(|cx| {
            gpui_kit::component::init(cx);
            crate::init(cx);
        });
        let events: std::rc::Rc<std::cell::RefCell<Vec<TallTableEvent>>> = Default::default();
        let heard = events.clone();
        let (shell, cx) = cx.add_window_view(move |_, cx| {
            let table = cx.new(|cx| {
                TallTableState::new(Memory, columns, 10_000, Paging::default(), cx)
                    .probe_frames(true)
            });
            let subscription = cx.subscribe(&table, move |_, _, event: &TallTableEvent, _| {
                heard.borrow_mut().push(event.clone())
            });
            Shell(table, subscription)
        });
        let table = shell.read_with(cx, |shell, _| shell.0.clone());
        cx.simulate_resize(size(px(1600.), px(400.)));
        let mut sheet = Self { cx, table, events };
        sheet.draw();
        sheet
    }

    fn draw(&mut self) {
        for _ in 0..2 {
            self.cx.run_until_parked();
            self.cx.update(|window, cx| window.draw(cx).clear(cx));
        }
    }

    fn update<T>(
        &mut self,
        update: impl FnOnce(&mut Table, &mut gpui_kit::Context<Table>) -> T,
    ) -> T {
        let result = self.table.update(self.cx, update);
        self.draw();
        result
    }

    fn read<T>(&mut self, read: impl FnOnce(&Table) -> T) -> T {
        self.table.read_with(self.cx, |table, _| read(table))
    }

    fn drawn(&mut self) -> Vec<DrawnText> {
        self.read(|table| table.drawn_text.borrow().clone())
    }

    /// Row `row`'s drawn cell in column `column`.
    fn cell(&mut self, row: u64, column: usize) -> DrawnText {
        self.drawn()
            .into_iter()
            .find(|drawn| drawn.row == row && drawn.column == column)
            .unwrap_or_else(|| panic!("row {row}, column {column} drawn"))
    }

    fn text(&mut self, row: u64, column: usize) -> String {
        self.cell(row, column).text
    }

    /// The columns told `DatesAsWritten` since the last call.
    fn told(&mut self) -> Vec<usize> {
        let mut told = Vec::new();
        self.events.borrow_mut().retain(|event| match event {
            TallTableEvent::DatesAsWritten { column } => {
                told.push(*column);
                false
            }
            _ => true,
        });
        told
    }

    /// The last layout probe heard.
    fn layout(&mut self) -> TallTableLayout {
        self.events
            .borrow()
            .iter()
            .rev()
            .find_map(|event| match event {
                TallTableEvent::Layout(layout) => Some(layout.clone()),
                _ => None,
            })
            .expect("a layout heard")
    }

    /// A point on row `row` of the view, 20 px right of column `column`'s
    /// left.
    fn at(&mut self, column: usize, row: u64) -> Point<Pixels> {
        let (origin, gutter, row_h, left, top) = self.read(|table| {
            (
                table.body.origin,
                table.gutter_width(),
                table.sizes().row(),
                table.columns[column].x,
                table.scroll.visible().start,
            )
        });
        origin + point(px(gutter + left + 20.), row_h * ((row - top) as f32 + 0.5))
    }

    /// The tooltip a rested pointer at `at` shows.
    fn tooltip_at(&mut self, at: Point<Pixels>) -> Option<String> {
        // Away first, so the cell is a new one and its delay runs.
        let away = point(px(5.), px(395.));
        self.cx
            .simulate_mouse_move(away, None, Modifiers::default());
        self.draw();
        self.cx
            .executor()
            .advance_clock(Duration::from_millis(1000));
        self.cx.simulate_mouse_move(at, None, Modifiers::default());
        self.draw();
        self.cx.executor().advance_clock(Duration::from_millis(600));
        self.draw();
        self.read(|table| {
            table
                .hover
                .as_ref()
                .and_then(|hover| hover.tooltip.as_ref())
                .map(|(text, _)| text.to_string())
        })
    }

    /// Column `column`'s width as laid out.
    fn width(&mut self, column: usize) -> f32 {
        self.read(|table| table.columns[column].width)
    }

    /// The width a form's column takes in the test app at the text in
    /// effect: its widest text at 0.6 em a character, the padding, and
    /// a pixel, rounded up.
    fn form_width(&mut self, form: DateFormat) -> f32 {
        let (text, padding) =
            self.read(|table| (f32::from(table.glyphs.font_size), table.sizes().padding()));
        (form.widest().chars().count() as f32 * 0.6 * text + padding + 1.0).ceil()
    }
}

#[gpui_kit::test]
fn each_form_is_drawn(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(DateFormat::Year));
    for form in DateFormat::ALL {
        sheet.update(|table, cx| table.set_columns(columns(form), cx));
        assert_eq!(sheet.text(1, EVERY), form.example(), "{}", form.label());
    }
    // A date column's forms.
    for (form, shown) in [
        (DateFormat::Year, "2025"),
        (DateFormat::Quarter, "2025 Q1"),
        (DateFormat::Month, "2025-03"),
        (DateFormat::Week, "2025-W11"),
    ] {
        let mut columns = columns(DateFormat::Year);
        columns[PLAIN] = TallTableColumn::new("plain", ColumnKind::Date).date(form);
        sheet.update(|table, cx| table.set_columns(columns, cx));
        assert_eq!(sheet.text(1, PLAIN), shown, "{}", form.label());
    }
    sheet.update(|table, cx| table.set_columns(columns(DateFormat::Year), cx));
    assert_eq!(sheet.text(2, MONTH), "2025-03");
    assert_eq!(sheet.text(3, MONTH), "2025-04");
    // Zoned, kept after the time, uncut at the column's width.
    for (column, shown) in [
        (MINUTE, "2025-03-14 09:30 UTC"),
        (SECOND, "2025-03-14 09:30:15 UTC"),
    ] {
        assert_eq!(sheet.text(1, column), shown);
        assert_eq!(
            sheet.cell(1, column).cell.size.width,
            px(sheet.width(column))
        );
    }
    // Drawn as the base: a NULL, a float, a date with no form, a form its
    // kind doesn't take (Day on a date), and a text column's form.
    assert_eq!(sheet.text(8, MONTH), "NULL");
    assert_eq!(sheet.text(9, MONTH), "1.5");
    assert_eq!(sheet.text(1, PLAIN), "2025-03-14");
    assert_eq!(sheet.text(1, IGNORED), "2025-03-14");
    assert_eq!(sheet.text(1, LABEL), "2025-03-14 a label");
    let (plain, ignored) =
        sheet.read(|table| (table.columns[PLAIN].width, table.columns[IGNORED].width));
    assert_eq!(plain, ignored, "laid out as the base, its kind's width");
    assert!(sheet.read(|table| table.columns[IGNORED].date.is_none()));
    // The reader gives the form as set, taken or not.
    let info = sheet.read(|table| table.column_info.clone());
    assert_eq!(info[IGNORED].date_format(), Some(DateFormat::Day));
    assert_eq!(info[PLAIN].date_format(), None);
}

#[gpui_kit::test]
fn a_text_drawn_as_written_is_counted_and_told_once(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(DateFormat::Year));
    let visible = sheet.read(|table| table.scroll.visible());
    assert!(visible.end > 7, "row 7 in view");
    // Drawn as written, cut at its end in the form's width.
    assert_eq!(sheet.text(7, MONTH), "2025-0…");
    let count = |visible: Range<u64>| visible.filter(|row| as_written(*row)).count();
    let layout = sheet.layout();
    let probed: Vec<usize> = layout
        .columns
        .iter()
        .map(|column| column.as_written)
        .collect();
    let mut want = vec![0; 7];
    want[MONTH] = count(visible.clone());
    assert_eq!(probed, want, "the probe's count a column");
    assert_eq!(sheet.told(), [MONTH], "told once");
    // A scroll draws others as written: counted, never told again.
    sheet.update(|table, cx| table.jump_to(1000, cx));
    let visible = sheet.read(|table| table.scroll.visible());
    assert_eq!(sheet.layout().columns[MONTH].as_written, count(visible));
    assert_eq!(sheet.told(), Vec::<usize>::new(), "not again on a scroll");
    sheet.draw();
    assert_eq!(sheet.told(), Vec::<usize>::new());
    // The forms set again: told again at the next frame that draws one.
    sheet.update(|table, cx| table.set_columns(columns(DateFormat::Year), cx));
    assert_eq!(sheet.told(), [MONTH], "again after set_columns");
    // No form: none counted, none told.
    let mut plain = columns(DateFormat::Year);
    plain[MONTH] = TallTableColumn::new("day", ColumnKind::Date);
    sheet.update(|table, cx| table.set_columns(plain, cx));
    assert_eq!(sheet.told(), Vec::<usize>::new());
    assert_eq!(sheet.layout().columns[MONTH].as_written, 0);
}

#[gpui_kit::test]
fn the_tooltip_opens_off_a_periods_start(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(DateFormat::Year));
    for (row, column, tooltip, why) in [
        (0, MONTH, None, "2025-01-01: the month's start"),
        (1, MONTH, Some("2025-02-15"), "mid-month: the exact text"),
        (
            7,
            MONTH,
            Some("2025-02-30"),
            "drawn as written, and cut: the base's rule",
        ),
        (
            1,
            MINUTE,
            None,
            "09:30:00: the minute's start, the zone kept",
        ),
        (
            1,
            SECOND,
            Some("2025-03-14 09:30:15.5 UTC"),
            "a fraction dropped",
        ),
    ] {
        let at = sheet.at(column, row);
        assert_eq!(sheet.read(|table| table.cell_at(at)), Some((row, column)));
        assert_eq!(sheet.tooltip_at(at).as_deref(), tooltip, "row {row}: {why}");
    }
}

#[gpui_kit::test]
fn the_width_is_the_forms_example(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(DateFormat::Year));
    for (column, form) in [
        (MONTH, DateFormat::Month),
        (MINUTE, DateFormat::Minute),
        (SECOND, DateFormat::Second),
    ] {
        let want = sheet.form_width(form);
        assert_eq!(sheet.width(column), want, "{}", form.label());
    }
    // `2025-03`: 7 characters at 8.4, the padding, and a pixel.
    assert_eq!(sheet.width(MONTH), 76.0);
    // At Minute, room for ` +00:00` after the time.
    assert_eq!(sheet.form_width(DateFormat::Minute), 211.0);
}

#[cfg(feature = "density")]
#[gpui_kit::test]
fn the_width_follows_the_text_in_effect(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(DateFormat::Year));
    for text in [8.0, 24.0] {
        let density = crate::Density {
            row_height: px(text + 6.0),
            text_size: px(text).into(),
        };
        sheet.update(|table, cx| table.set_density(density, cx));
        for (column, form) in [(MONTH, DateFormat::Month), (MINUTE, DateFormat::Minute)] {
            let want = sheet.form_width(form);
            assert_eq!(sheet.width(column), want, "{} at {text} px", form.label());
        }
        let shown = sheet.cell(1, MINUTE);
        assert_eq!(shown.text, "2025-03-14 09:30 UTC", "uncut at {text} px");
    }
}

/// A set width replaces the form's.
#[cfg(any(feature = "resize", feature = "density"))]
#[gpui_kit::test]
fn a_set_width_is_kept(cx: &mut TestAppContext) {
    let mut columns = columns(DateFormat::Year);
    columns[MONTH] = columns[MONTH].clone().width(px(150.));
    let mut sheet = Sheet::open(cx, columns);
    assert_eq!(sheet.width(MONTH), 150.0);
}

#[cfg(feature = "resize")]
#[gpui_kit::test]
fn a_fit_takes_the_widest_shown_text(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(DateFormat::Year));
    let fit = |sheet: &mut Sheet, column: usize| {
        let table = sheet.table.clone();
        let width = sheet.cx.update(|window, cx| {
            table.update(cx, |table, cx| {
                table.fit_column(column, window, cx);
                table.columns[column].width
            })
        });
        sheet.draw();
        width
    };
    // A text shaped as the fit shapes it, the padding, and a pixel.
    let width = |sheet: &mut Sheet, text: &'static str| {
        let table = sheet.table.clone();
        sheet
            .cx
            .update(|window, cx| (table.read(cx).text_width(text.into(), window) + 17.0).ceil())
    };
    // `2025-03-14 09:30 UTC`, 20 characters, not its 23-character room.
    let want = width(&mut sheet, "2025-03-14 09:30 UTC");
    assert!(want < sheet.width(MINUTE));
    assert_eq!(fit(&mut sheet, MINUTE), want);
    assert_eq!(sheet.text(1, MINUTE), "2025-03-14 09:30 UTC");
    // A Month column holding `2025-02-30` as written: its 10 characters.
    let want = width(&mut sheet, "2025-02-30");
    assert_eq!(fit(&mut sheet, MONTH), want);
}

#[cfg(feature = "footer")]
#[gpui_kit::test]
fn a_footer_date_is_drawn_at_its_form(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(DateFormat::Year));
    let mut values = vec![CellValue::Null; 7];
    values[MONTH] = CellValue::Text("2025-03-14".into());
    values[MINUTE] = CellValue::Text("2025-03-14 09:30:00 UTC".into());
    // Longer than a long text's bound in its narrow Year column: drawn at
    // its form, never from its exact text's start.
    values[EVERY] = CellValue::Text("12025-03-14 09:30:15.123456789+05:30".into());
    sheet.update(|table, cx| table.set_footer(Some(values), cx));
    let drawn = sheet.read(|table| table.footer_state.drawn.borrow().clone());
    let text = |column: usize| {
        drawn
            .iter()
            .find(|drawn| drawn.column == column)
            .map(|drawn| drawn.text.clone())
    };
    assert_eq!(text(MONTH).as_deref(), Some("2025-03"));
    assert_eq!(text(MINUTE).as_deref(), Some("2025-03-14 09:30 UTC"));
    assert_eq!(text(EVERY).as_deref(), Some("12025"));
    // Its tooltip by the period's start, its exact text.
    let table = sheet.table.clone();
    let tooltips = sheet.cx.update(|window, cx| {
        let table = table.read(cx);
        // Never moved: each column at its index's place.
        [MONTH, MINUTE].map(|place| {
            table
                .footer_tooltip_text(place, window)
                .map(|text| text.to_string())
        })
    });
    assert_eq!(
        tooltips,
        [Some("2025-03-14".to_string()), None],
        "mid-month; the minute's start"
    );
}

#[cfg(feature = "popover")]
#[gpui_kit::test]
fn the_popover_is_the_exact_text(cx: &mut TestAppContext) {
    let mut sheet = Sheet::open(cx, columns(DateFormat::Year));
    assert_eq!(sheet.text(1, MONTH), "2025-02");
    let opened =
        sheet.update(|table, cx| table.open_popover(crate::PopoverCell::new(1, MONTH), cx));
    assert!(opened);
    let text = sheet.read(|table| {
        table
            .popover_state
            .open
            .as_ref()
            .expect("open")
            .text
            .text
            .to_string()
    });
    assert_eq!(text, "2025-02-15");
}
