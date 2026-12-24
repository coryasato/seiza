//! Where a table's rows come from: the delegate reads pages of rows when the
//! table asks, and a page hands back the table's own values.

use std::borrow::Cow;
use std::fmt;
use std::future::Future;
use std::ops::Range;
use std::pin::Pin;

use gpui_kit::App;

/// A page read the table waits on: the page, or why not.
pub type PageLoad<P> = Pin<Box<dyn Future<Output = Result<P, PageError>>>>;

/// The table's rows. The table decides which rows to read and when (the
/// visible pages first, then prefetch, at most `Paging::max_in_flight` at
/// once); the delegate reads them.
pub trait TallTableDelegate: 'static {
    /// What a read answers with: the rows it read.
    type Page: TallTablePage;
    /// Names a read in flight, so the table can cancel it. Never reused
    /// for the table's life (a counter, say): two open reads under one id
    /// couldn't be told apart, by a cancel or by an answer.
    type Request: Copy + PartialEq + 'static;

    /// Starts reading `rows` (0-based, end-exclusive), in order.
    ///
    /// With `live`, a re-read's load is polled once as it's returned,
    /// inside the table's update: one ready with a page (a source with the
    /// rows in hand) lands in that turn, drawn on the next frame; any other
    /// is awaited on a task. So the load must not touch the table (or an
    /// entity being updated around it) before its first await: GPUI panics
    /// on an entity already being updated.
    fn load_page(
        &mut self,
        rows: Range<u64>,
        cx: &mut App,
    ) -> (Self::Request, PageLoad<Self::Page>);

    /// The table no longer wants `request`'s rows. Its load must still
    /// resolve (with [`PageError::Cancelled`], or with the page if it won
    /// the race): until it does, the table counts it as in flight, since a
    /// source may not be able to stop a read it has started.
    fn cancel(&mut self, request: Self::Request, cx: &mut App);

    /// Reads in `keys`' order from now on (none: the source's own), or
    /// refuses. A list, the first key the most significant, so that
    /// sorting by several columns needs no new call; the table sends at
    /// most one key today. Ascending or descending by a key's column's
    /// values, ties by the next key, then in the source's own order, and
    /// NULLs last, both ways: a total order, so pages read apart join up. A source that needs to prepare (an index,
    /// a sorted copy) starts here and holds its reads until it's ready.
    /// Reads out when this is called are cancelled after it returns `Ok`;
    /// their answers are dropped, whichever order they hold. Called inside
    /// the table's update, as `load_page` is: nothing it starts may touch
    /// the table (or an entity being updated around it) before its first
    /// await. By default every sort is refused and going back to none
    /// accepted; a source must always accept no keys, and refuses a list it
    /// can't sort by whole (a source that sorts by one column refuses two:
    /// it never drops a key).
    #[cfg(feature = "sort")]
    fn sort(&mut self, keys: &[crate::Sort], cx: &mut App) -> Result<(), crate::SortRefused> {
        let _ = cx;
        if keys.is_empty() {
            Ok(())
        } else {
            Err(crate::SortRefused::new("This source can't sort"))
        }
    }

    /// Starts a find (`find`): the first cell of `query`'s order whose
    /// exact text matches (`FindQuery::matches`, `FindQuery::cells`), or
    /// none. A read like `load_page`: its request from the same ids,
    /// cancelled through `cancel`, its load still resolving after a cancel
    /// (an answer then is dropped). `None` refuses, the default. Not
    /// counted in `Paging::max_in_flight`; one is out at a time. A long
    /// scan should run in windows, so a cancel stops it and page reads go
    /// between them. Called inside the table's update, as `load_page` is.
    /// An answer at or past the table's rows (a tail that grew during the
    /// scan, its `set_rows` still to come) is taken as none to the end.
    #[cfg(feature = "find")]
    fn find(
        &mut self,
        query: &crate::FindQuery,
        cx: &mut App,
    ) -> Option<(Self::Request, crate::FindLoad)> {
        let _ = (query, cx);
        None
    }
}

/// A loaded page of rows.
pub trait TallTablePage: 'static {
    /// The value at `row` (the page's own, from 0) and `column`, or `None`
    /// past its end.
    fn value(&self, row: usize, column: usize) -> Option<CellValue<'_>>;

    /// The paint at `row` and `column` (`custom-cells`): a fill, a bar, and
    /// a text color, each 0..=1 through the column's ramps and bar. Asked
    /// only of a loaded row's drawn cells, each frame: compute it from the
    /// value the page already holds. Nothing by default.
    #[cfg(feature = "custom-cells")]
    fn paint(&self, row: usize, column: usize) -> crate::CellPaint {
        let _ = (row, column);
        crate::CellPaint::default()
    }

    /// The decimals of the float at `row` and `column` (`format`), over its
    /// column's [`NumberFormat::decimals`](crate::NumberFormat::decimals);
    /// `None` keeps the column's. Asked only of a formatted float column's
    /// drawn loaded cells, each frame (and its tooltip's and `resize`'s
    /// fit's cells): answer from what the page already holds (an
    /// instrument's tick size). `None` by default.
    #[cfg(feature = "format")]
    fn decimals(&self, row: usize, column: usize) -> Option<u8> {
        let _ = (row, column);
        None
    }

    /// The value find matches at `row` and `column` (`find`), where `value`
    /// answers with another text than the source holds (one in quotes): a
    /// term is highlighted where the delegate's `find` finds it. Asked only
    /// while a term is set, of a loaded row's drawn cells, each frame.
    /// `value`'s by default.
    #[cfg(feature = "find")]
    fn searched(&self, row: usize, column: usize) -> Option<CellValue<'_>> {
        self.value(row, column)
    }

    /// The heap bytes it holds, counted against `Paging::budget_bytes`.
    fn heap_bytes(&self) -> usize;
}

/// A value as the table shows it. Non-exhaustive: a kind of value the
/// table writes itself may join it.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum CellValue<'a> {
    /// Shown as a muted `NULL`.
    Null,
    /// A float: rounded to the digits its column fits, exact in its tooltip.
    Float(f64),
    /// A single-precision float: as `Float`, its exact text f32's own
    /// shortest (not its value widened to f64).
    Float32(f32),
    /// Anything else, as the source writes it: one line (line breaks show as
    /// `¶`), cut to its column, exact in its tooltip.
    Text(Cow<'a, str>),
}

impl fmt::Display for CellValue<'_> {
    /// The value's exact text. A float's is its shortest round-trip text
    /// (Debug, with an exponent for very large or small values: Display
    /// writes 1e300 as 301 digits).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Null => f.write_str("NULL"),
            Self::Float(value) => write!(f, "{value:?}"),
            Self::Float32(value) => write!(f, "{value:?}"),
            Self::Text(text) => f.write_str(text),
        }
    }
}

/// Why a page didn't load.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum PageError {
    /// The table cancelled it ([`TallTableDelegate::cancel`]).
    Cancelled,
    /// It failed: `message` shows in its rows. `read_failure` says the source
    /// itself is broken (a file it can no longer read): the table emits
    /// [`TallTableEvent::ReadFailed`](crate::TallTableEvent::ReadFailed) so the host
    /// can repair it and call
    /// [`TallTableState::retry_failed`](crate::TallTableState::retry_failed).
    Failed {
        /// What went wrong, shown in the page's rows.
        message: String,
        /// Whether the source itself is broken, not only this read.
        read_failure: bool,
    },
}
