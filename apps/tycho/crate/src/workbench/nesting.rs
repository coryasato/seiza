//! The Row tab's row: its values, and its nested values read whole beside
//! them (`crate::nested::whole` holds where that read stands, natively
//! tested; `docs/DECISIONS.md`, "Scope", 2026-12-21, "The Row tab reads a
//! nested value whole and draws it as a tree"). Here its one read is made,
//! and dropped with its row, its view, its rows, or its file.
//!
//! - A row the table holds answers its values at once, and its nested ones
//!   are read alone (`Rows::read_whole`); any other is read once, both
//!   together (`Rows::read_beside`).
//! - A remote file's row is read whole only under a live grant of its row
//!   group; else it says its figure, and [`Workbench::read_nested`] is its
//!   press.
//! - A read is known by its number ([`Nesting::reads`]): an answer to any
//!   but the last changes nothing.

use futures::channel::oneshot::{self, Sender};
use gpui_kit::*;
use seiza_duckdb::sql::ColumnInfo;
use seiza_tall_table::PageError;

use super::{Load, Workbench};
use crate::nested::tree::{self, Level, Step};
use crate::nested::whole::{self, Copied, LongText, NestedValues, State, TreeColumn, Whole};
use crate::row::{MOST_CHARS, RowValues};
use crate::table::{RowTable, Source};

/// The Row tab's row and the reads made for it.
#[derive(Default)]
pub(super) struct Nesting {
    shown: Option<Shown>,
    /// The last read's number.
    reads: u64,
}

struct Shown {
    /// The table its read was made of, which cancels it.
    table: Entity<RowTable>,
    whole: Whole,
}

impl Nesting {
    /// The next read's number: an answer to any before it is dropped.
    fn next(&mut self) -> u64 {
        self.reads += 1;
        self.reads
    }

    /// The row, if `read` is still its last read.
    fn of(&mut self, read: u64) -> Option<&mut Whole> {
        if self.reads != read {
            return None;
        }
        self.shown.as_mut().map(|shown| &mut shown.whole)
    }

    fn whole(&mut self, rows: &str, row: u64) -> Option<&mut Whole> {
        let shown = self.shown.as_mut()?;
        shown.whole.is(rows, row).then_some(&mut shown.whole)
    }
}

fn infos(columns: &[TreeColumn]) -> Vec<ColumnInfo> {
    columns.iter().map(|(_, column)| column.clone()).collect()
}

/// `answer` to a read of `columns`' values, as where it stands now.
fn read_of(columns: &[TreeColumn], answer: &seiza_duckdb::arrow::QueryResult) -> State {
    match tree::read(&infos(columns), answer) {
        Some(held) => State::Read(
            held.into_iter()
                .map(|(at, held)| (columns[at].0, held))
                .collect(),
        ),
        None => State::Failed("DuckDB answered with no value of it".into()),
    }
}

impl Workbench {
    /// The shown view's columns that have trees, each as its table names
    /// it. A grouping's stored table holds a nested key as text, so there
    /// only a `JSON` one has: its text is JSON still.
    fn tree_columns(&self, cx: &App) -> Vec<TreeColumn> {
        let Load::Open { table, view, .. } = &self.load else {
            return Vec::new();
        };
        let stored = matches!(table.read(cx).delegate().view().query(), Source::Stored(_));
        view.sql_columns()
            .iter()
            .enumerate()
            .filter(|(_, column)| tree::reads(column) && (!stored || column.data_type == "JSON"))
            .map(|(index, column)| (index, column.clone()))
            .collect()
    }

    /// Row `row`'s values for the Row tab, each cut at [`MOST_CHARS`], on
    /// `answer`, and its nested values' read begun: the same row asked
    /// again (a column hidden) keeps the one it has. None with no file
    /// open, past the rows, or when the read fails. A row whose rows were
    /// replaced before its read answered is the row at that number now, as
    /// the table draws it.
    pub(crate) fn show_row(
        &mut self,
        row: u64,
        answer: Sender<Option<RowValues>>,
        cx: &mut Context<Self>,
    ) {
        let rows = self.rows_name(cx);
        let Load::Open { table, view, .. } = &self.load else {
            let _ = answer.send(None);
            return;
        };
        let (Some(rows), true) = (rows, row < table.read(cx).rows()) else {
            self.leave_row(cx);
            let _ = answer.send(None);
            return;
        };
        let columns = self.tree_columns(cx);
        let table = table.clone();
        let held = table.read(cx).delegate().loaded(row);
        if let Some((page, at)) = held {
            let mut values = RowValues {
                rows: rows.clone(),
                ..crate::row::read(view, &*page, at, row, MOST_CHARS)
            };
            whole::mark(&columns, &mut values);
            let kept = self
                .nesting
                .shown
                .as_mut()
                .filter(|shown| shown.whole.stands(&rows, row, &columns));
            if let Some(kept) = kept {
                kept.whole.fields(&values);
            } else {
                self.leave_row(cx);
                let mut whole = Whole::new(rows, row, columns);
                whole.fields(&values);
                self.nesting.shown = Some(Shown { table, whole });
                self.read_values(cx);
            }
            let _ = answer.send(Some(values));
            return;
        }
        // The same row, its own values in and its page let go since: they
        // alone are read again.
        let stands =
            self.nesting.shown.as_ref().is_some_and(|shown| {
                shown.whole.drawn() && shown.whole.stands(&rows, row, &columns)
            });
        if stands {
            let (values, valued) = oneshot::channel();
            self.row_values(row, MOST_CHARS, values, cx);
            cx.spawn(async move |this, cx| {
                let mut values = valued.await.ok().flatten();
                let _ = this.update(cx, |this, _| {
                    if let Some(values) = &mut values {
                        whole::mark(&columns, values);
                        if let Some(whole) = this.nesting.whole(&rows, row) {
                            whole.fields(values);
                        }
                    }
                });
                let _ = answer.send(values);
            })
            .detach();
            return;
        }
        let every = view.sql_columns().to_vec();
        self.leave_row(cx);
        let read = self.nesting.next();
        self.nesting.shown = Some(Shown {
            table: table.clone(),
            whole: Whole::new(rows, row, columns.clone()),
        });
        let page = table.update(cx, |table, cx| {
            let nested = infos(&columns);
            table.delegate_mut().read_beside(row, nested, every, cx)
        });
        cx.spawn(async move |this, cx| {
            let page = page.await;
            let _ = this.update(cx, |this, cx| {
                this.row_beside(read, row, columns, page, answer, cx);
            });
        })
        .detach();
    }

    /// Row `row`'s read, its values and its nested ones together, answered
    /// `page`.
    fn row_beside(
        &mut self,
        read: u64,
        row: u64,
        columns: Vec<TreeColumn>,
        page: Result<seiza_duckdb::arrow::QueryResult, PageError>,
        answer: Sender<Option<RowValues>>,
        cx: &mut Context<Self>,
    ) {
        // Another row's by now.
        let Some(whole) = self.nesting.of(read) else {
            let _ = answer.send(None);
            return;
        };
        let rows = whole.rows().to_owned();
        // Another table now (a view switched): its row isn't this one's.
        let same_table = match (&self.load, &self.nesting.shown) {
            (Load::Open { table, .. }, Some(shown)) => shown.table == *table,
            _ => false,
        };
        if !same_table {
            self.leave_row(cx);
            let _ = answer.send(None);
            return;
        }
        // Rows replaced meanwhile put another row at its number, and a
        // column widened has another type: read again.
        if !self.rows_are(&rows, cx) || self.tree_columns(cx) != columns {
            self.show_row(row, answer, cx);
            return;
        }
        // Asked first: a stop is the recovery's too, and so the row's.
        let down = matches!(page, Err(PageError::Failed { .. })) && self.engine_went_down(cx);
        let why = match page {
            Ok(page) if page.num_rows() == 1 => {
                let Load::Open { view, .. } = &self.load else {
                    return;
                };
                let mut values = RowValues {
                    rows,
                    ..crate::row::read(view, &page, 0, row, MOST_CHARS)
                };
                whole::mark(&columns, &mut values);
                if let Some(whole) = self.nesting.of(read) {
                    whole.fields(&values);
                    whole.settle(read_of(&columns, &page));
                }
                let _ = answer.send(Some(values));
                return;
            }
            Err(PageError::Failed {
                message,
                read_failure: false,
            }) if !down && !columns.is_empty() => Some(message),
            // The file's own failure is the row's.
            _ => None,
        };
        let Some(why) = why else {
            self.leave_row(cx);
            let _ = answer.send(None);
            return;
        };
        // Its nested values may be what failed: its own are read without
        // them, and say so.
        let (values, valued) = oneshot::channel();
        self.row_values(row, MOST_CHARS, values, cx);
        cx.spawn(async move |this, cx| {
            let values = valued.await.ok().flatten();
            let _ = this.update(cx, |this, cx| {
                let values = values.map(|mut values| {
                    whole::mark(&columns, &mut values);
                    values
                });
                match (this.nesting.of(read), &values) {
                    (Some(whole), Some(values)) => {
                        whole.fields(values);
                        whole.settle(State::Failed(why));
                    }
                    (Some(_), None) => this.leave_row(cx),
                    (None, _) => {}
                }
                let _ = answer.send(values);
            });
        })
        .detach();
    }

    /// The shown row's nested values read, or what reading them fetches:
    /// its one read, any before it canceled.
    fn read_values(&mut self, cx: &mut Context<Self>) {
        let read = self.nesting.next();
        let Some(shown) = &mut self.nesting.shown else {
            return;
        };
        let (row, columns) = (shown.whole.row(), shown.whole.read_columns());
        let answer = shown.table.update(cx, |table, cx| {
            table.delegate_mut().read_whole(row, infos(&columns), cx)
        });
        let answer = match answer {
            // No value of it has a tree.
            None => return shown.whole.settle(State::Read(Default::default())),
            Some(Err(bytes)) => return shown.whole.settle(State::NotAllowed(bytes)),
            Some(Ok(answer)) => answer,
        };
        shown.whole.reading();
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| {
                if this.nesting.of(read).is_none() {
                    return;
                }
                let state = match answer {
                    Ok(answer) => read_of(&columns, &answer),
                    // Asked first: a stop is the recovery's too.
                    Err(_) if this.engine_went_down(cx) => State::Failed("DuckDB stopped".into()),
                    Err(PageError::Failed { message, .. }) => State::Failed(message),
                    Err(_) => return this.leave_row(cx),
                };
                if let Some(whole) = this.nesting.of(read) {
                    whole.settle(state);
                }
            });
        })
        .detach();
    }

    /// The Row tab's row left (another shown, the tab closed): its read, held
    /// or sent, is canceled, and whoever waits for it is answered nothing.
    fn leave_row(&mut self, cx: &mut Context<Self>) {
        self.nesting.next();
        if let Some(shown) = self.nesting.shown.take() {
            shown
                .table
                .update(cx, |table, cx| table.delegate_mut().cancel_tab_read(cx));
        }
    }

    /// The Row tab wants no row now: its reads let go, a menu's or a copy's
    /// still held for the press with them.
    pub(crate) fn let_go_row(&mut self, cx: &mut Context<Self>) {
        self.leave_row(cx);
        if let Load::Open { table, .. } = &self.load {
            table.update(cx, |table, cx| table.delegate_mut().let_go_row(cx));
        }
    }

    /// The row's values are of rows no longer shown (another view, a sort, a
    /// filter, the file closed): let go, nothing of them kept. One whose own
    /// read is still out finds that out as it answers, and is read again.
    pub(super) fn sync_nesting(&mut self, cx: &mut Context<Self>) {
        let gone = self
            .nesting
            .shown
            .as_ref()
            .is_some_and(|shown| shown.whole.drawn() && !self.rows_are(shown.whole.rows(), cx));
        if gone {
            self.leave_row(cx);
        }
    }

    /// The Row tab's nested values of row `row` of the rows named `rows`, on
    /// `answer`: now, or once their read is in. None where the tab's row is
    /// another by then.
    pub(crate) fn nested_values(
        &mut self,
        rows: &str,
        row: u64,
        answer: Sender<Option<NestedValues>>,
    ) {
        match self.nesting.whole(rows, row) {
            Some(whole) => whole.values(answer),
            None => drop(answer.send(None)),
        }
    }

    /// The row's one press: "Read about 22 MB", which allows `bytes`, the
    /// figure it was shown, or "Try again" (none). Then its values, as
    /// [`Workbench::nested_values`]: with another figure where it changed
    /// under the press. Pressed twice, it waits for the read out.
    pub(crate) fn read_nested(
        &mut self,
        rows: &str,
        row: u64,
        bytes: Option<u64>,
        answer: Sender<Option<NestedValues>>,
        cx: &mut Context<Self>,
    ) {
        let (asked, failed) = match self.nesting.whole(rows, row).map(|whole| whole.state()) {
            Some(State::NotAllowed(_)) => (bytes, false),
            Some(State::Failed(_)) => (None, bytes.is_none()),
            _ => (None, false),
        };
        if let Some(bytes) = asked {
            let table = self.nesting.shown.as_ref().map(|shown| &shown.table);
            if table.is_some_and(|table| table.read(cx).delegate().allow_whole(row, bytes)) {
                self.consent_changed(cx);
            }
        }
        if asked.is_some() || failed {
            self.read_values(cx);
        }
        self.nested_values(rows, row, answer);
    }

    /// More of a level of the Row tab's tree of column `column`
    /// ([`Whole::level`]).
    pub(crate) fn nested_level(
        &mut self,
        rows: &str,
        row: u64,
        column: usize,
        path: &[Step],
        have: usize,
    ) -> Option<Level> {
        self.nesting.whole(rows, row)?.level(column, path, have)
    }

    /// A long text in the Row tab's tree of column `column`
    /// ([`Whole::text`]).
    pub(crate) fn nested_text(
        &mut self,
        rows: &str,
        row: u64,
        column: usize,
        path: &[Step],
    ) -> Option<LongText> {
        self.nesting.whole(rows, row)?.text(column, path)
    }

    /// The Row tab's copies, on `answer`: column `column`'s whole value, a
    /// nested one as its field shows it (its tree as JSON, waited for while
    /// it reads; else its text: `crate::nested::whole`), or with none the
    /// row (`crate::row::copy_text`). None on other rows than `rows`, and for
    /// a nested value of a row the tab has left ([`whole::copy_unheld`]).
    pub(crate) fn copy_row(
        &mut self,
        rows: &str,
        row: u64,
        column: Option<usize>,
        mut answer: Sender<Option<String>>,
        cx: &mut Context<Self>,
    ) {
        if !self.rows_are(rows, cx) {
            let _ = answer.send(None);
            return;
        }
        if let Some(column) = column
            && let Some(whole) = self.nesting.whole(rows, row)
        {
            answer = match whole.copy(column, answer) {
                Copied::Answered => return,
                Copied::NotHere(answer) => answer,
            };
        }
        let (values, valued) = oneshot::channel();
        let columns = self.tree_columns(cx);
        self.row_values(row, usize::MAX, values, cx);
        cx.spawn(async move |_, _| {
            let values = valued.await.ok().flatten();
            let _ = answer.send(values.and_then(|mut values| match column {
                Some(column) => whole::copy_unheld(&columns, &mut values, column),
                None => crate::row::copy_text(&values, None),
            }));
        })
        .detach();
    }
}
