//! A view's selection readout, at the status bar's right end, as one pure,
//! natively tested type: the workbench sends it events and carries out its
//! effects, as it does a view's rows' and its totals' (`docs/DECISIONS.md`,
//! "Scope", 2026-12-08: "How the selection's summary is read, and when" and
//! "What the readout says, and how a screen reader hears it").
//!
//! - **What's selected is a [`Shape`]:** the cells (`super::Selected`) and
//!   the kind of range, read from the view's table each time the selection,
//!   the columns shown in it, or the rows under it change. Its count is
//!   drawn from it at once, with no engine; one cell is named, and nothing
//!   is asked.
//! - **The figures are asked 150 ms after the shape last changed**
//!   ([`SETTLE`], [`Effect::Settle`], answered by [`Event::Settled`]), the
//!   latest replacing the one before and canceling its query
//!   ([`Effect::Cancel`]), so a drag sends one query when it pauses.
//! - **Read again** when the rows under the range change (a filter's index
//!   or a sort's copy landing, the rows back after a stop:
//!   [`Event::RowsChanged`]), even for the same shape.
//! - **A CSV still loading** counts its cells (a whole column's count growing
//!   as its rows arrive) and asks for its figures once the load ends
//!   ([`Event::Loading`]): no figure is ever over part of the file.
//! - **Kept with its view:** a parked view's readout is drawn again at once
//!   on its return ([`Event::Shown`]), read again only if its rows or its
//!   selection changed while parked, or its read was cut short by the park.
//! - **DuckDB down** drops the figures and keeps the count
//!   ([`Event::Down`]) until the view's rows are back.
//! - **On a remote file past the line** a read, of any range, waits for
//!   the visitor's press ([`Event::Asks`], then [`Event::Allow`];
//!   `docs/DECISIONS.md`, "Scope", 2026-12-10, "A step that would read more
//!   than 32 MB…"): the workbench, which knows the file, tells it, and the
//!   readout says the ask where the figures go. A new selection asks anew.

use serde::Serialize;

use seiza_duckdb::arrow::Value;
use seiza_duckdb::sql::ColumnInfo;
use seiza_tall_table::{CellValue, ColumnKind, TallTableSelection};

use super::{Figures, Selected, Sum, Summary};
use crate::dataset::format_count;
use crate::totals::{Total, written};
use crate::view::Format;

/// How long after the selection last changed its figures are asked.
pub const SETTLE: std::time::Duration = std::time::Duration::from_millis(150);

/// What a range's figures say while a CSV loads (Selection 2).
pub const WAITS_FOR_LOAD: &str = "the figures wait for the file to finish loading";
/// What they say when their read failed.
pub const NOT_READ: &str = "the figures couldn't be read";

/// The characters a float figure (an average, a double's sum) is fitted
/// to, at the automatic digits, as the table fits a float to its cell.
pub const FIGURE_CHARS: usize = 10;

/// 2^53: below it, a double holds every integer exactly.
const EXACT_IN_DOUBLE: f64 = 9_007_199_254_740_992.0;

/// What's selected: its cells and its kind of range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shape {
    pub selected: Selected,
    pub kind: Kind,
}

/// A selection's kind of range, for its words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// One cell: its row and its column (by index), named.
    Cell { row: u64, column: usize },
    /// A block of cells.
    Block,
    /// Whole rows, from the gutter.
    Rows,
    /// Whole columns, from a header; `every` for every place (Cmd+A).
    Columns { every: bool },
}

impl Shape {
    /// What `selection` covers in a view of `rows` rows, its columns
    /// drawn as `order` says and `shown` false for a hidden one (skipped,
    /// as a copy skips it). `None` with no row or no shown column in it.
    pub fn of(
        selection: &TallTableSelection,
        rows: u64,
        order: &[usize],
        shown: impl Fn(usize) -> bool,
    ) -> Option<Self> {
        let selected = Selected::of(selection, rows, order, shown)?;
        let kind = if selected.cells() == 1 {
            Kind::Cell {
                row: selected.rows.start,
                column: selected.columns[0],
            }
        } else {
            match selection {
                TallTableSelection::Cells { .. } => Kind::Block,
                TallTableSelection::Rows { .. } => Kind::Rows,
                TallTableSelection::Columns { .. } => Kind::Columns {
                    every: order
                        .len()
                        .checked_sub(1)
                        .is_some_and(|last| selection.columns(order.len()) == Some(0..=last)),
                },
                // A kind the table may add: counted as a block.
                _ => Kind::Block,
            }
        };
        Some(Self { selected, kind })
    }

    /// Whether `a` and `b` cover the same cells as the same kind of range,
    /// in any order: a column moved inside a range reads nothing
    /// (`docs/DECISIONS.md`, "Scope", 2026-12-08, "How the selection's
    /// summary is read, and when").
    fn same_cells(a: Option<&Self>, b: Option<&Self>) -> bool {
        let sorted = |shape: &Self| {
            let mut columns = shape.selected.columns.clone();
            columns.sort_unstable();
            columns
        };
        match (a, b) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                a.kind == b.kind && a.selected.rows == b.selected.rows && sorted(a) == sorted(b)
            }
            _ => false,
        }
    }
}

/// Where a view's figures are.
#[derive(Debug, Clone, PartialEq)]
enum State {
    /// None asked: nothing selected, one cell, or the engine down.
    Idle,
    /// Asked once the selection settles: `Settled` with this ask sends it.
    Settling(u32),
    /// Its query is out.
    Out(u32),
    Read(Box<Summary>),
    /// A CSV still loading: asked once it ends.
    Waits,
    /// Its read, of a remote file past the line, waits for the press.
    Asking(u32, crate::task::Asks),
    /// Its read failed.
    Failed,
}

/// A view's readout.
#[derive(Debug, Clone)]
pub struct Readout {
    shape: Option<Shape>,
    /// Each ask's number: an answer to an earlier one is dropped.
    ask: u32,
    state: State,
    /// A CSV is loading under the view.
    loading: bool,
    /// The engine is down: nothing is read until the view's rows are back.
    down: bool,
    /// The view isn't shown: nothing is read until it is.
    parked: bool,
    /// Its figures are to be read again once it's shown.
    stale: bool,
}

impl Default for Readout {
    fn default() -> Self {
        Self {
            shape: None,
            ask: 0,
            state: State::Idle,
            loading: false,
            down: false,
            parked: false,
            stale: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The view's table's selection, or the columns shown in it, or its
    /// rows' count (a CSV growing), as read now: read again if it changed.
    Selected(Option<Shape>),
    /// [`SETTLE`] has passed since ask `ask` was made.
    Settled(u32),
    Read {
        ask: u32,
        summary: Summary,
    },
    /// Its read failed (not a stop's: that's [`Event::Down`]).
    Failed(u32),
    /// Its range couldn't be addressed yet (a sort's copy not in): read
    /// again when the rows change.
    Unready(u32),
    /// The view's table took new rows (a filter's index, a sort's copy, the
    /// rows back after a stop), its selection as it is after: read again.
    RowsChanged(Option<Shape>),
    /// Ask `ask`'s read, out, would fetch past the line of a remote file:
    /// it waits for the press, `asks` said in the readout.
    Asks {
        ask: u32,
        asks: crate::task::Asks,
    },
    /// The visitor's press: the read asked for is sent.
    Allow,
    /// Whether a CSV is loading under the view: its end reads the figures.
    Loading(bool),
    /// The engine stopped: the figures go, the count stays.
    Down,
    Parked,
    /// Shown again, its table's selection as it is now.
    Shown(Option<Shape>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Send [`Event::Settled`] with `ask` after [`SETTLE`].
    Settle(u32),
    /// Read `selected`'s figures (`Selected::sql`, over its range's rows
    /// in the view), answered with `ask`; `allowed`, the visitor's press
    /// let it fetch past the line ([`Event::Allow`]).
    Read {
        ask: u32,
        selected: Selected,
        allowed: bool,
    },
    /// Cancel the query out for the view.
    Cancel,
}

impl Readout {
    pub fn shape(&self) -> Option<&Shape> {
        self.shape.as_ref()
    }

    /// The ask whose query is out, if one is.
    pub fn out(&self) -> Option<u32> {
        match self.state {
            State::Out(ask) => Some(ask),
            _ => None,
        }
    }

    /// What its read asks before it fetches, while it waits for the press:
    /// the ask the readout draws.
    pub fn asking(&self) -> Option<&crate::task::Asks> {
        match &self.state {
            State::Asking(_, asks) => Some(asks),
            _ => None,
        }
    }

    /// The summary read, if it's in.
    pub fn summary(&self) -> Option<&Summary> {
        match &self.state {
            State::Read(summary) => Some(summary),
            _ => None,
        }
    }

    pub fn event(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Selected(shape) => {
                if Shape::same_cells(shape.as_ref(), self.shape.as_ref()) {
                    self.shape = shape;
                    return Vec::new();
                }
                self.ask_for(shape)
            }
            Event::Settled(ask) => {
                if self.state != State::Settling(ask) || self.parked || self.down {
                    return Vec::new();
                }
                let Some(shape) = &self.shape else {
                    return Vec::new();
                };
                self.state = State::Out(ask);
                vec![Effect::Read {
                    ask,
                    selected: shape.selected.clone(),
                    allowed: false,
                }]
            }
            Event::Asks { ask, asks } => {
                if self.state == State::Out(ask) {
                    self.state = State::Asking(ask, asks);
                }
                Vec::new()
            }
            Event::Allow => {
                let State::Asking(ask, _) = self.state else {
                    return Vec::new();
                };
                let Some(shape) = &self.shape else {
                    return Vec::new();
                };
                if self.parked || self.down {
                    return Vec::new();
                }
                self.state = State::Out(ask);
                vec![Effect::Read {
                    ask,
                    selected: shape.selected.clone(),
                    allowed: true,
                }]
            }
            Event::Read { ask, summary } => {
                if self.state == State::Out(ask) {
                    self.state = State::Read(Box::new(summary));
                }
                Vec::new()
            }
            Event::Failed(ask) => {
                if self.state == State::Out(ask) {
                    self.state = State::Failed;
                }
                Vec::new()
            }
            Event::Unready(ask) => {
                if self.state == State::Out(ask) {
                    self.state = State::Idle;
                    self.stale = true;
                }
                Vec::new()
            }
            Event::RowsChanged(shape) => {
                self.down = false;
                self.ask_for(shape)
            }
            Event::Loading(loading) => {
                // A load starting makes a range's figures wait; its end
                // reads them.
                if std::mem::replace(&mut self.loading, loading) == loading || !self.reads() {
                    return Vec::new();
                }
                let shape = self.shape.clone();
                self.ask_for(shape)
            }
            Event::Down => {
                self.down = true;
                let cancel = self.drop_figures();
                // Read again once the rows are back, whatever happens
                // meanwhile.
                self.stale = self.reads();
                cancel
            }
            Event::Parked => {
                self.parked = true;
                if matches!(self.state, State::Settling(_) | State::Out(_)) {
                    self.stale = true;
                    return self.drop_figures();
                }
                Vec::new()
            }
            Event::Shown(shape) => {
                self.parked = false;
                if self.stale || !Shape::same_cells(shape.as_ref(), self.shape.as_ref()) {
                    return self.ask_for(shape);
                }
                self.shape = shape;
                Vec::new()
            }
        }
    }

    /// Whether the shape is a range whose figures are read.
    fn reads(&self) -> bool {
        self.shape
            .as_ref()
            .is_some_and(|shape| shape.selected.reads())
    }

    /// The figures go, and a query out is canceled.
    fn drop_figures(&mut self) -> Vec<Effect> {
        self.ask += 1;
        // A press asked for goes with them: the next read asks again.
        let out = matches!(self.state, State::Out(_));
        self.state = State::Idle;
        if out {
            vec![Effect::Cancel]
        } else {
            Vec::new()
        }
    }

    /// `shape` is what's selected from now on: its figures asked anew, once
    /// it settles, if they can be.
    fn ask_for(&mut self, shape: Option<Shape>) -> Vec<Effect> {
        self.shape = shape;
        let mut effects = self.drop_figures();
        if !self.reads() {
            self.stale = false;
            return effects;
        }
        if self.parked || self.down {
            self.stale = true;
            return effects;
        }
        self.stale = false;
        if self.loading {
            self.state = State::Waits;
            return effects;
        }
        self.state = State::Settling(self.ask);
        effects.push(Effect::Settle(self.ask));
        effects
    }

    /// The one cell selected, by its row and its column's index.
    pub fn one_cell(&self) -> Option<(u64, usize)> {
        match self.shape.as_ref()?.kind {
            Kind::Cell { row, column } => Some((row, column)),
            _ => None,
        }
    }

    /// The readout as the status bar draws it; none with nothing selected.
    /// `columns` are the view's, by index, and `format` each one's format.
    pub fn view<'a>(
        &self,
        columns: &[ColumnInfo],
        format: impl Fn(usize) -> Option<&'a Format>,
    ) -> Option<ReadoutView> {
        let shape = self.shape.as_ref()?;
        let name = |index: usize| {
            columns
                .get(index)
                .map_or_else(String::new, |column| column.name.clone())
        };
        let cells = shape.selected.cells();
        let counted = format!("{} {}", format_count(cells), plural(cells, "cell", "cells"));
        let mut steady = None;
        let head = match shape.kind {
            Kind::Cell { row, column } => {
                let head = format!("Selected: row {}, {}", format_count(row + 1), name(column));
                return Some(ReadoutView {
                    steady: head.clone(),
                    head,
                    ..ReadoutView::default()
                });
            }
            Kind::Block => counted,
            Kind::Rows => {
                let rows = shape.selected.rows.end - shape.selected.rows.start;
                format!(
                    "{} {} · {counted}",
                    format_count(rows),
                    plural(rows, "row", "rows")
                )
            }
            Kind::Columns { every } => {
                let named = match (every, shape.selected.columns.as_slice()) {
                    (true, _) => "Every cell".to_owned(),
                    (false, [one]) => name(*one),
                    (false, many) => format!("{} columns", format_count(many.len() as u64)),
                };
                // A whole column's count grows with each chunk while a CSV
                // loads: a screen reader is told the range once, not each
                // chunk's count.
                if self.loading {
                    steady = Some(named.clone());
                }
                format!("{named} · {counted}")
            }
        };
        let mut view = ReadoutView {
            steady: steady.unwrap_or_else(|| head.clone()),
            head,
            ..ReadoutView::default()
        };
        match &self.state {
            State::Idle => {}
            State::Settling(_) | State::Out(_) => view.reading = true,
            State::Waits => view.wait = Some(WAITS_FOR_LOAD),
            State::Asking(_, asks) => view.ask = Some(asks.clone()),
            State::Failed => view.wait = Some(NOT_READ),
            State::Read(summary) => {
                view.counts = counts(summary, &shape.selected, columns);
                view.figures = figures(summary, columns, &format);
            }
        }
        Some(view)
    }
}

fn plural(count: u64, one: &'static str, many: &'static str) -> &'static str {
    if count == 1 { one } else { many }
}

/// "16 numbers" where other kinds of column share the range, "1 null",
/// "45 infinite or NaN".
fn counts(summary: &Summary, selected: &Selected, columns: &[ColumnInfo]) -> Vec<String> {
    let mut counts = Vec::new();
    let other_kinds = selected.columns.iter().any(|&index| {
        columns.get(index).is_none_or(|column| {
            !matches!(
                super::Part::of(column),
                super::Part::Exact | super::Part::Wide | super::Part::Float
            )
        })
    });
    if matches!(summary.figures, Figures::Numbers(_)) && other_kinds {
        counts.push(format!(
            "{} {}",
            format_count(summary.numbers),
            plural(summary.numbers, "number", "numbers")
        ));
    }
    if summary.nulls > 0 {
        counts.push(format!(
            "{} {}",
            format_count(summary.nulls),
            plural(summary.nulls, "null", "nulls")
        ));
    }
    if summary.nonfinite > 0 {
        counts.push(format!(
            "{} infinite or NaN",
            format_count(summary.nonfinite)
        ));
    }
    counts
}

/// Sum, Avg, Min, and Max of a range's numbers, or Earliest and Latest of
/// its times: each written as its cells are, a sum its thousands grouped
/// whatever they show: it's read off the bar, never beside a cell.
fn figures<'a>(
    summary: &Summary,
    columns: &[ColumnInfo],
    format: &impl Fn(usize) -> Option<&'a Format>,
) -> Vec<FigureView> {
    let kind = |index: usize| {
        columns
            .get(index)
            .map_or(ColumnKind::Text, |column| column.tall_table_column().kind())
    };
    let extreme = |name: &'static str, extreme: &super::Extreme| {
        let kind = kind(extreme.column);
        let value = match (extreme.value, kind) {
            // A UHUGEINT's least and greatest are read as doubles
            // (`Part::Wide`): one that holds its integer exactly is
            // written as the column's cells are, any larger as a double.
            (Value::Float(float), ColumnKind::Integer { .. })
                if float.fract() == 0.0 && float.abs() < EXACT_IN_DOUBLE =>
            {
                CellValue::Text(format!("{float:.0}").into())
            }
            (value, _) => cell(value),
        };
        let kind = match value {
            CellValue::Float(_) | CellValue::Float32(_) => ColumnKind::Float,
            _ => kind,
        };
        FigureView::of(name, value, kind, format(extreme.column))
    };
    match &summary.figures {
        Figures::Count => Vec::new(),
        Figures::Times { earliest, latest } => {
            vec![extreme("Earliest", earliest), extreme("Latest", latest)]
        }
        Figures::Numbers(numbers) => {
            // A sum's and an average's format: their columns' where they
            // share one, else plain with its thousands grouped.
            let shared = numbers.columns.split_first().and_then(|(first, rest)| {
                let first = format(*first);
                rest.iter()
                    .all(|&index| format(index) == first)
                    .then_some(first)
            });
            let grouped = Format {
                grouping: true,
                ..Format::default()
            };
            let together = match shared {
                Some(format) => format,
                None => Some(&grouped),
            };
            let summed = Format {
                grouping: true,
                ..together.cloned().unwrap_or_default()
            };
            let sum_kind = match numbers.sum {
                Sum::Exact { .. } => ColumnKind::Decimal,
                Sum::Float(_) => ColumnKind::Float,
            };
            vec![
                FigureView::of("Sum", cell(numbers.sum.value()), sum_kind, Some(&summed)),
                FigureView::of(
                    "Avg",
                    CellValue::Float(numbers.avg),
                    ColumnKind::Float,
                    together,
                ),
                extreme("Min", &numbers.min),
                extreme("Max", &numbers.max),
            ]
        }
    }
}

/// A figure's value as a cell holds it: a float stays a number, anything
/// else its text (as the engine hands the table its cells).
fn cell(value: Value<'_>) -> CellValue<'static> {
    match value {
        Value::Null => CellValue::Null,
        Value::Float(value) => CellValue::Float(value),
        Value::Float32(value) => CellValue::Float32(value),
        value => CellValue::Text(value.to_string().into()),
    }
}

/// The readout as the page draws it (`web/src/frame/state.ts`,
/// `Readout`).
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadoutView {
    /// "Selected: row 6, name", "8 cells", "3 rows · 99 cells",
    /// "mass_kg · 29,118 cells", "3 columns · 87,354 cells", "Every cell
    /// · 960,894 cells".
    pub head: String,
    /// The head as a screen reader is told it again: the head, less its
    /// count where that grows with a CSV's chunks (a whole column's while
    /// the file loads), so a chunk alone isn't spoken.
    pub steady: String,
    /// One cell, as a screen reader is told it: its value, its column, and
    /// its row; none for a range, or while the table holds no page of it.
    /// The workbench's to fill.
    pub cell: Option<String>,
    /// What the figures leave out or cover: "16 numbers", "1 null", "45
    /// infinite or NaN"; empty until they're read.
    pub counts: Vec<String>,
    /// Sum, Avg, Min, and Max, or Earliest and Latest; empty until read,
    /// and for text.
    pub figures: Vec<FigureView>,
    /// The figures are being read: the ring, after about 0.4 s.
    pub reading: bool,
    /// Why there are no figures where a range has some to read.
    pub wait: Option<&'static str>,
    /// Its read of a remote file past the line waits for the press: the
    /// sentence and the button ("Read 116 MB"; `App.summary_fetch`).
    pub ask: Option<crate::task::Asks>,
}

/// One figure: its name and its value, written as its cells are.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FigureView {
    pub name: &'static str,
    pub text: String,
    /// A float's exact value, where `text` rounds it: its tooltip.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exact: Option<String>,
}

impl FigureView {
    fn of(
        name: &'static str,
        value: CellValue<'static>,
        kind: ColumnKind,
        format: Option<&Format>,
    ) -> Self {
        // A float with no fixed decimals is fitted to FIGURE_CHARS
        // characters by the table's rule, then dressed in its format
        // (grouped, signed, suffixed) at the decimals that fit.
        let mut fitted;
        // A FLOAT's (f32) too, widened, its exact text its own.
        let float = match value {
            CellValue::Float(float) => Some(float),
            CellValue::Float32(float) => Some(f64::from(float)),
            _ => None,
        };
        let format = match (float, format) {
            (Some(float), format)
                if float.is_finite() && format.is_none_or(|format| format.decimals.is_none()) =>
            {
                let exact = value.to_string();
                let text = crate::totals::fit_float(float, exact.clone(), FIGURE_CHARS);
                if text.contains('e') {
                    // Scientific: as the table writes it in a narrow cell,
                    // its exact text in the tooltip.
                    return Self {
                        name,
                        exact: (text != exact).then_some(exact),
                        text,
                    };
                } else {
                    fitted = format.cloned().unwrap_or_default();
                    fitted.decimals = Some(text.split_once('.').map_or(0, |(_, decimals)| {
                        u8::try_from(decimals.len()).unwrap_or(u8::MAX)
                    }));
                    Some(&fitted)
                }
            }
            (_, format) => format,
        };
        let written = written(&Total::Value(value), kind, format, None);
        Self {
            name,
            exact: written.exact.filter(|_| written.rounded),
            text: written.text,
        }
    }
}

#[cfg(test)]
mod tests;
