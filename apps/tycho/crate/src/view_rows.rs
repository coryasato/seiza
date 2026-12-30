//! A view's rows over the engine's table source: a source's rows chosen
//! by a filter and ordered by a sort, read a page at a time, and searched
//! in the order shown. [`ViewRows`] is the table's delegate; what it builds
//! lives in an in-memory database the host attaches, compressed, before
//! any lockdown ([`ViewSettings::database`]). It was the engine's `view`
//! module, built over the public API alone, and is Tycho's now: the
//! engine's adapter is the plain source (`seiza_duckdb::tall_table`), and
//! what an app builds over it is the app's (the engine's
//! `docs/DECISIONS.md`, "Table source", 2026-12-18).
//!
//! How each pages was chosen by its timings in DuckDB-Wasm
//! (`docs/DECISIONS.md`, "A view's rows", 2026-11-26):
//! - **A filter** is an index: one query writes the row numbers it keeps,
//!   in the source's order, and a page is its slice of them joined to the
//!   source's rows between the slice's first and last row number, written
//!   into the SQL so a Parquet file reads only those row groups.
//! - **A sort** is a sorted copy of the rows in view, paged by `rowid`. A
//!   sorted index joined to a Parquet file reads every row group a page; a
//!   copy reads the file once. The host refuses the sort a source is too
//!   large for ([`RowSource::refuse_sort`]).
//!
//! A host that runs one build at a time across views gives each its
//! [`Turn`]: a sort's copy waits for one when the host listens for them
//! ([`ViewRows::on_turn`]), a filter's index when its job is given one
//! ([`FilterJob::after`]).
//!
//! When the engine stops, the tables go with it: a host tells each view
//! and its [`Copies`] to forget theirs ([`ViewRows::forget`],
//! [`Copies::forget`]), and nothing of them is sent again, no `DROP` that
//! could land on a table of the same name in the next engine.
//!
//! A sort's copy is checked against the count of the rows in view, so one
//! that stores fewer fails, never shows fewer: the check costs no query.
//!
//! Nothing here asks whether a build fits DuckDB's memory: the host's turn
//! does, before it gives one (`crate::peak`).

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::{Rc, Weak};
use std::task::{Poll, Waker};

use gpui_kit::App;
use seiza_tall_table::{PageError, PageLoad, TallTableDelegate};

use seiza_duckdb::arrow::{QueryResult, Value};
use seiza_duckdb::sql::{column, keep_case, quote_identifier, same_name, string_literal};
use seiza_duckdb::tall_table::{PageQuery, ParquetFile};
use seiza_duckdb::{Answer, EngineError};

/// The row number's column in [`RowSource::numbered_sql`]'s relation, and
/// in every index and copy.
pub const ROW: &str = "__seiza_row";
/// A row's position in the view, where a query needs it.
const AT: &str = "__seiza_at";
/// Whether a filter keeps a row, in [`kept_sql`].
const KEEP: &str = "__seiza_keep";
/// The names the view's own SQL gives its columns beside the source's.
const RESERVED: [&str; 3] = [ROW, AT, KEEP];

/// Why a source with `columns` can't be filtered, sorted, or searched, if
/// one is named as a column of the view's own, as DuckDB matches names
/// ([`same_name`]): its SQL would name two.
fn reserved_column(columns: &[String]) -> Option<String> {
    let name = columns
        .iter()
        .find(|name| RESERVED.iter().any(|ours| same_name(name, ours)))?;
    Some(format!(
        "Its column {name} has a name the table keeps for itself"
    ))
}

/// `numbered`'s rows that `where_sql` keeps, every column of it: kept by
/// its [`keep_case`], never a `WHERE`. Every filtered query reads its rows
/// through this: the index, a sort's copy, and find's count and place.
fn kept_sql(numbered: &str, where_sql: &str) -> String {
    format!(
        "SELECT * EXCLUDE ({KEEP}) FROM (SELECT *, {} AS {KEEP} FROM ({numbered})) WHERE {KEEP}",
        keep_case(where_sql)
    )
}

/// A source whose rows can be read as one relation, numbered.
pub trait RowSource: PageQuery {
    /// Its rows numbered `rows` (0-based, end-exclusive, in its own order;
    /// all of them for `None`): the number as [`ROW`], then the table's
    /// columns in the table's order. A range must read only those rows'
    /// storage (a Parquet file's `file_row_number` filter).
    fn numbered_sql(&self, rows: Option<Range<u64>>) -> String;

    /// How many rows it has.
    fn rows(&self) -> u64;

    /// What its rows are, apart from the name they're read under: the
    /// same while a host only reads them under another (a file registered
    /// again), another once they're other rows (a table made again, a CSV
    /// read again). A sort's copy is read and built only while its
    /// reader's source has the rows it was asked over. By default its
    /// numbered SQL, which any change makes another; a host whose source
    /// is renamed says so.
    fn rows_id(&self) -> String {
        self.numbered_sql(None)
    }

    /// Why it can't be filtered or sorted now, if so (its rows still
    /// loading).
    fn busy(&self) -> Option<String> {
        None
    }

    /// Why a sort of `rows` of its rows can't be made, if so (a copy too
    /// large for the host's memory or its patience). Asked before
    /// [`RowSource::busy`]'s answer is.
    fn refuse_sort(&self, rows: u64) -> Option<String> {
        let _ = rows;
        None
    }

    /// Whether a filter's slice of its rows is read by their numbers
    /// ([`RowSource::listed_sql`]) rather than one range from the slice's
    /// first row to its last: a file read over a network, where the range
    /// fetches every row group between (`docs/DECISIONS.md`,
    /// "A view's rows", 2026-12-11). The host says so; the range by default.
    fn reads_by_rows(&self) -> bool {
        false
    }

    /// Its rows numbered `rows` (ascending, none twice), numbered as
    /// [`RowSource::numbered_sql`] numbers them, reading only their
    /// storage. By default the range from the first to the last.
    fn listed_sql(&self, rows: &[u64]) -> String {
        match (rows.first(), rows.last()) {
            (Some(&first), Some(&last)) => self.numbered_sql(Some(first..last + 1)),
            _ => self.numbered_sql(Some(0..0)),
        }
    }
}

/// A source's rows by their numbers, for a read sent later
/// ([`RowSource::listed_sql`]).
type Listed = Rc<dyn Fn(&[u64]) -> String>;

/// The most rows a slice is read by their numbers ([`RowSource::listed_sql`]):
/// past it, by the range between its bounds, as on any source. A page is
/// far under it (Tycho's filtered remote page, 256 rows); a selection's
/// range can be past it, and a list that long is SQL to parse, not a read.
pub const LISTED_MOST: u64 = 4096;

/// The most rows read by the view's own index where its filter's condition
/// reads the source again ([`Filtered::rereads`]), a range's or the whole
/// view's ([`ViewRows::kept_index`]): their numbers are hashed, about 33
/// bytes each, so past it the condition is written
/// (`docs/DECISIONS.md`, "Scope", 2026-12-29).
pub const SLICE_MOST: u64 = 4_000_000;

impl RowSource for ParquetFile {
    fn numbered_sql(&self, rows: Option<Range<u64>>) -> String {
        let mut sql = format!(
            "SELECT file_row_number AS {ROW}, * EXCLUDE (file_row_number) \
             FROM read_parquet({}, file_row_number = true)",
            string_literal(self.name())
        );
        if let Some(rows) = rows {
            sql.push_str(&format!(
                " WHERE file_row_number >= {} AND file_row_number < {}",
                rows.start, rows.end
            ));
        }
        sql
    }

    /// Unknown to the file's name alone: a host wraps it to say.
    fn rows(&self) -> u64 {
        0
    }

    /// A `file_row_number` list: DuckDB prunes the row groups that hold
    /// none of them (the engine's gotcha, "A `file_row_number` filter
    /// doesn't prune row groups").
    fn listed_sql(&self, rows: &[u64]) -> String {
        if rows.is_empty() {
            return self.numbered_sql(Some(0..0));
        }
        let list: Vec<String> = rows.iter().map(u64::to_string).collect();
        format!(
            "{} WHERE file_row_number IN ({})",
            self.numbered_sql(None),
            list.join(", ")
        )
    }
}

/// A query's answer, as [`Runner::query`] hands it back: dropped before
/// it answers, it cancels its query, unless kept ([`Answer`]).
pub type QueryLoad = Answer;

/// What runs the view's queries: the engine, or a test's stand-in.
pub trait Runner: Clone + 'static {
    /// Names a query sent, so it can be cancelled.
    type Id: Copy + 'static;

    /// Sends `sql` now.
    fn query(&self, sql: &str) -> (Self::Id, QueryLoad);

    /// Sends `sql` now, to run only while no other query is in flight
    /// ([`seiza_duckdb::Engine::query_background`]); a runner with one lane runs it
    /// as any other.
    fn query_background(&self, sql: &str) -> (Self::Id, QueryLoad) {
        self.query(sql)
    }

    /// Stops a query; its answer resolves as cancelled unless it's in.
    fn cancel(&self, id: Self::Id);
}

#[cfg(target_family = "wasm")]
impl Runner for seiza_duckdb::Engine {
    type Id = seiza_duckdb::RequestId;

    fn query(&self, sql: &str) -> (Self::Id, QueryLoad) {
        seiza_duckdb::Engine::query(self, sql)
    }

    fn query_background(&self, sql: &str) -> (Self::Id, QueryLoad) {
        seiza_duckdb::Engine::query_background(self, sql)
    }

    fn cancel(&self, id: Self::Id) {
        seiza_duckdb::Engine::cancel(self, id);
    }
}

/// Outside the browser there's no engine: every query fails.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoEngine;

impl Runner for NoEngine {
    type Id = ();

    fn query(&self, _: &str) -> (Self::Id, QueryLoad) {
        let error = EngineError::Engine("there's no engine outside the browser".into());
        ((), Answer::uncancelable(async move { Err(error) }))
    }

    fn cancel(&self, _: Self::Id) {}
}

/// The engine where there is one: a host names its view's runner by it.
#[cfg(target_family = "wasm")]
pub type EngineRunner = seiza_duckdb::Engine;
/// The engine where there is one: a host names its view's runner by it.
#[cfg(not(target_family = "wasm"))]
pub type EngineRunner = NoEngine;

/// What only the host knows.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewSettings {
    /// The in-memory database, attached `(COMPRESS)` before any lockdown,
    /// that indexes and copies are written to (each
    /// `<database>.<prefix>v<n>`).
    pub database: String,
    /// What this view's tables' names start with: its own, so two views
    /// over one database never name the same table (a file opened after
    /// another).
    pub prefix: String,
}

/// A filter's condition, written from its view's source as it is now
/// ([`ViewRows::filter_job_over`]'s `where_of`), or why it can't be.
type Condition = Rc<dyn Fn() -> Result<String, String>>;

/// A filter's index, built ([`ViewRows::filter_job`]) and not yet given to
/// the view ([`ViewRows::set_filter`]).
#[derive(Clone)]
pub struct Filtered {
    /// Its condition as it was built: what names the filter
    /// ([`ViewRows::filter_sql`]), never what a read writes.
    where_sql: String,
    /// Its condition written again from the view's source at each read,
    /// so one that names the source (a file registered again since)
    /// reads it under its name now ([`Filtered::where_now`]).
    condition: Condition,
    /// Whether its condition reads the source again
    /// ([`ViewRows::filter_job_over`]), a cost each read that writes it
    /// pays: a range reads the index instead ([`SLICE_MOST`]).
    rereads: bool,
    /// What the source's rows were as it was built ([`RowSource::rows_id`]):
    /// its row numbers are theirs, so it's read only while the source's
    /// are the same ([`ViewRows::holds_its_rows`]).
    rows_id: String,
    table: String,
    rows: u64,
}

impl std::fmt::Debug for Filtered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Filtered")
            .field("where_sql", &self.where_sql)
            .field("table", &self.table)
            .field("rows", &self.rows)
            .finish_non_exhaustive()
    }
}

/// The same filter: its condition as built, its table, its rows.
impl PartialEq for Filtered {
    fn eq(&self, other: &Self) -> bool {
        (&self.where_sql, &self.table, self.rows) == (&other.where_sql, &other.table, other.rows)
    }
}

impl Filtered {
    /// Its condition over the source as it is now, or why it can't be
    /// written.
    fn where_written(&self) -> Result<String, String> {
        (self.condition)()
    }

    /// Its condition over the source as it is now, for a read beside the
    /// source's rows (a range, an export, find's count). One that can't be
    /// written now reads as it was built: the old name reads the same
    /// file or fails in DuckDB's words, never other rows.
    fn where_now(&self) -> String {
        self.where_written()
            .unwrap_or_else(|_| self.where_sql.clone())
    }

    /// The rows it keeps.
    pub fn rows(&self) -> u64 {
        self.rows
    }

    /// Its table, by name: what a host counts as built before the view is
    /// given it (a view built while its host doesn't show it).
    pub fn table(&self) -> &str {
        &self.table
    }
}

/// A build's turn in a host's queue: given when the host says it may
/// start, refused when it may not (its build fails with the host's reason),
/// ended once it's built, failed, or given up (waiting or not). Every clone
/// is the same turn.
#[derive(Clone, Default)]
pub struct Turn(Rc<RefCell<TurnState>>);

#[derive(Default)]
struct TurnState {
    stage: Stage,
    wakers: Vec<Waker>,
    /// Why the host refused it ([`Turn::refuse`]).
    refused: Option<String>,
    /// Its build's checkpoint ended the database ([`Turn::ended_it`]).
    ended: Option<Ended>,
}

/// A build whose [`checkpoint`] ended the database its table is in, and
/// every other table there with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ended {
    /// The build's own table, by name.
    pub table: String,
    /// DuckDB's words.
    pub why: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Stage {
    #[default]
    Waiting,
    Given,
    Ended,
}

impl Turn {
    pub fn new() -> Self {
        Self::default()
    }

    /// The host's queue says it may start. A turn ended stays ended.
    pub fn give(&self) {
        self.set(Stage::Given);
    }

    /// It's over: built, failed, or given up. Ending a turn still waiting
    /// gives up its build, which then sends nothing.
    pub fn end(&self) {
        self.set(Stage::Ended);
    }

    /// The host's queue won't give it (its admission: what the build would
    /// need doesn't fit): it ends, and its build fails with `why` rather
    /// than giving up in silence. A turn given or ended already is kept.
    pub fn refuse(&self, why: impl Into<String>) {
        {
            let mut state = self.0.borrow_mut();
            if state.stage != Stage::Waiting {
                return;
            }
            state.refused = Some(why.into());
        }
        self.end();
    }

    /// Why the host refused it, if it did.
    pub fn refusal(&self) -> Option<String> {
        self.0.borrow().refused.clone()
    }

    /// Its build's checkpoint ended the database: kept for whoever waits
    /// for its end ([`Turn::ended_it`]), so said before it.
    fn says_ended(&self, ended: Ended) {
        self.0.borrow_mut().ended = Some(ended);
    }

    /// Whether its build's checkpoint ended the database, once it's over.
    pub fn ended_it(&self) -> Option<Ended> {
        self.0.borrow().ended.clone()
    }

    pub fn is_waiting(&self) -> bool {
        self.0.borrow().stage == Stage::Waiting
    }

    pub fn is_ended(&self) -> bool {
        self.0.borrow().stage == Stage::Ended
    }

    /// Whether two handles are the same turn.
    pub fn same(&self, other: &Turn) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }

    fn set(&self, stage: Stage) {
        let wakers = {
            let mut state = self.0.borrow_mut();
            if state.stage == Stage::Ended || state.stage == stage {
                return;
            }
            state.stage = stage;
            std::mem::take(&mut state.wakers)
        };
        for waker in wakers {
            waker.wake();
        }
    }

    /// Waits until it's past `stage`.
    async fn past(&self, stage: Stage) -> Stage {
        std::future::poll_fn(|cx| {
            let mut state = self.0.borrow_mut();
            let rank = |stage| match stage {
                Stage::Waiting => 0,
                Stage::Given => 1,
                Stage::Ended => 2,
            };
            if rank(state.stage) > rank(stage) {
                return Poll::Ready(state.stage);
            }
            if !state.wakers.iter().any(|waker| waker.will_wake(cx.waker())) {
                state.wakers.push(cx.waker().clone());
            }
            Poll::Pending
        })
        .await
    }

    /// Waits for the host's word: whether it may start (false: it ended
    /// while it waited).
    pub async fn given(&self) -> bool {
        self.past(Stage::Waiting).await == Stage::Given
    }

    /// Waits for it to end.
    pub async fn ended(&self) {
        self.past(Stage::Given).await;
    }
}

/// Ends its turn when dropped: a build's future dropped before it ends
/// (its task cancelled) still leaves the host's queue.
struct Ending(Turn);

impl Drop for Ending {
    fn drop(&mut self) {
        self.0.end();
    }
}

/// A sort asked of a view whose host gives turns ([`ViewRows::on_turn`]):
/// its copy builds once `turn` is given. Asked only of a copy no view has
/// yet: a view sorted as another already is reads that one's copy
/// ([`Copies`]), and nothing is asked.
#[derive(Clone)]
pub struct SortAsked {
    pub turn: Turn,
    /// The column it sorts by, by index.
    pub column: usize,
    /// The rows it copies.
    pub rows: u64,
    /// The copy's table, by name: every view reading it names it
    /// ([`ViewRows::copy_table`]), so a host can tell which still do.
    pub table: String,
    /// The rows it will copy, for a host that reads some of them first.
    pub uncopied: Uncopied,
    /// What those rows are, whatever they're sorted by, among one source's:
    /// its own ([`RowSource::rows_id`]) and the index of the filter that
    /// keeps them.
    pub of: String,
}

/// The rows a sort's copy will hold, read before it's built (a host
/// measuring what the build would need): `rows` of them, in their source's
/// order, as one relation, from the first view still reading the copy, its
/// source as it is then. None once none can be read so. A filter's are
/// read as a page's are, its index joined to its slice, never by its
/// condition, which can cost a read of the whole file.
#[derive(Clone)]
pub struct Uncopied(Rc<dyn Fn(Range<u64>) -> Relation>);

type Relation = std::pin::Pin<Box<dyn Future<Output = Option<String>>>>;

impl Uncopied {
    pub fn rows(&self, rows: Range<u64>) -> impl Future<Output = Option<String>> + 'static {
        (self.0)(rows)
    }
}

/// A sort's copy, built or being built, read by every view whose rows and
/// sort are the same ([`Copies`]): dropped in DuckDB with the last view
/// reading it, cancelled if it's still building, given up if it waits its
/// turn.
/// What a sort's copy holds but the source's rows ([`ViewRows::copy_of`]).
struct CopyOf {
    rows: u64,
    /// The filter it copies the rows of, if any: its condition written
    /// beside the source as it is then ([`Filtered::where_written`]).
    filter: Option<Filtered>,
    /// Its `ORDER BY`.
    order: String,
}

impl CopyOf {
    /// Its rows in its order, over the source's rows `numbered`, or why
    /// its filter's condition can't be written now.
    fn rows_sql(&self, numbered: &str) -> Result<String, String> {
        let source = match &self.filter {
            Some(filter) => kept_sql(numbered, &filter.where_written()?),
            None => numbered.to_owned(),
        };
        Ok(format!("SELECT * FROM ({source}) ORDER BY {}", self.order))
    }
}

struct SortCopy<R: Runner> {
    runner: R,
    table: String,
    /// The rows it copies.
    rows: u64,
    gate: Gate,
    /// Its turn in the host's queue.
    turn: Turn,
    /// The `CREATE` running, until it answers.
    building: Rc<Cell<Option<R::Id>>>,
    /// Cleared once no view reads it: its build sends nothing more, and
    /// its table is dropped as soon as it's built.
    wanted: Rc<Cell<bool>>,
    /// Set once the engine that held it is gone ([`SortCopy::forget`]):
    /// nothing of it is ever sent again.
    forgotten: Rc<Cell<bool>>,
    /// Each view that asked to read it, what it holds over that view's
    /// source as it is now: the first still reading that can write it
    /// writes its `CREATE` at its turn, and [`Copies`] finds it by any.
    readers: Readers,
}

/// What a copy fails with, and isn't found by, once its reader's source
/// holds other rows than it was asked over, and what a read of an index or
/// a copy built over other rows fails with ([`RowSource::rows_id`]).
const OTHER_ROWS: &str = "Its rows were made again";

/// What a copy forgotten before it was built fails with.
const FORGOTTEN: &str = "Its table went with the engine";

impl<R: Runner> SortCopy<R> {
    /// The engine that held it is gone: it sends nothing more (no `DROP`,
    /// no cancel, no `CHECKPOINT`), whoever still holds it; a build that
    /// hasn't answered fails ([`FORGOTTEN`]), and a turn still waiting ends.
    fn forget(&self) {
        self.forgotten.set(true);
        self.wanted.set(false);
        self.building.set(None);
        if self.turn.is_waiting() {
            self.turn.end();
        }
    }
}

impl<R: Runner> Drop for SortCopy<R> {
    fn drop(&mut self) {
        self.wanted.set(false);
        // Given up before its turn: it leaves the host's queue.
        if self.turn.is_waiting() {
            self.turn.end();
        }
        if self.forgotten.get() {
            return;
        }
        match self.building.take() {
            // Its build drops the copy once it answers.
            Some(id) => self.runner.cancel(id),
            None => drop_table(&self.runner, &self.table),
        }
    }
}

/// The sorted copies a host's views share: a view sorted as another is
/// already (the same source, the same filter, the same column and
/// direction) reads that view's copy, built or building, rather than
/// building its own (`docs/DECISIONS.md`, "A view's rows",
/// 2026-11-30). A host gives one to every view of a file ([`ViewRows::share_copies`]);
/// without it a view shares with none. Each copy is held by the views
/// reading it: this only finds them.
pub struct Copies<R: Runner>(Rc<RefCell<Vec<Weak<SortCopy<R>>>>>);

impl<R: Runner> Clone for Copies<R> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<R: Runner> Default for Copies<R> {
    fn default() -> Self {
        Self(Rc::default())
    }
}

impl<R: Runner> Copies<R> {
    /// The copy of `key`'s rows still read by a view and not failed: what
    /// it holds is written from each reader's source as it is now
    /// ([`SortCopy::readers`]), and it's found if any reader's answers
    /// `key`. So a copy asked before its source was registered again is
    /// found under the new name, and one whose first reader's rows were
    /// made again since is still found by the rows the others read.
    fn find(&self, key: &str) -> Option<Rc<SortCopy<R>>> {
        let copies: Vec<_> = self.0.borrow().iter().filter_map(Weak::upgrade).collect();
        copies
            .into_iter()
            .filter(|copy| !copy.gate.is_failed())
            .find(|copy| {
                copy.readers
                    .borrow()
                    .iter()
                    .filter_map(Weak::upgrade)
                    .any(|reader| reader.rows_sql().is_ok_and(|held| held == key))
            })
    }

    /// `copy` from now on; copies no view reads go.
    fn insert(&self, copy: &Rc<SortCopy<R>>) {
        let mut copies = self.0.borrow_mut();
        copies.retain(|held| held.strong_count() > 0);
        copies.push(Rc::downgrade(copy));
    }
}

impl<R: Runner> Copies<R> {
    /// The engine that held every copy is gone: each copy still read sends
    /// nothing more (no `DROP`, cancel, or `CHECKPOINT`), whoever holds it,
    /// and none is found again; a sort asked from now on builds its own.
    /// Each view forgets its own too ([`ViewRows::forget`]).
    pub fn forget(&self) {
        for copy in self.0.borrow_mut().drain(..) {
            if let Some(copy) = copy.upgrade() {
                copy.forget();
            }
        }
    }

    /// The database that held every copy ended, the engine up: a build out
    /// is canceled, since the database is let go of only once it answers;
    /// then all is forgotten as by [`Copies::forget`]. Before any view
    /// forgets its own, which would lose the build's id.
    pub fn empty(&self) {
        for copy in self.0.borrow().iter().filter_map(Weak::upgrade) {
            if let Some(id) = copy.building.take() {
                copy.runner.cancel(id);
            }
        }
        self.forget();
    }
}

/// A view's sort: the copy it reads, which other views may read too.
/// Without `sort` none is built, but `set_order` still reads one's fields,
/// so the struct isn't dead code (its methods are).
struct Ordered<R: Runner> {
    copy: Rc<SortCopy<R>>,
    /// What this view's source's rows were as it asked for the copy
    /// ([`RowSource::rows_id`]): the copy is read only while they're the
    /// same ([`ViewRows::holds_its_rows`]), whoever it was built for.
    rows_id: String,
    /// Cleared once another order replaces it in this view: nothing is
    /// told of how its copy came out.
    current: Rc<Cell<bool>>,
    /// This view's source, which the copy writes its rows from at its
    /// turn while this view reads it ([`SortCopy::readers`]).
    _reading: Reading,
}

/// What a copy holds, its rows in its order, written from a view's source
/// as it is now, or why it can't be (the source busy since, its filter's
/// condition unwritable): held by the reader ([`Ordered`],
/// [`PreparedSort`]), and weakly by the copy, so a copy waiting for its
/// turn writes from a view still reading it, never from one closed since
/// (whose source no host changes any more).
type Reading = Rc<dyn Reads>;

/// A view that reads a copy ([`Reading`]).
trait Reads {
    /// What the copy holds, its rows in its order.
    fn rows_sql(&self) -> Result<String, String>;

    /// Its rows before they're copied: where they're read from, and the
    /// source's rows by number ([`Uncopied`]).
    fn uncopied(&self) -> Result<(Kind, Numbered), String>;
}

/// A source's rows by number ([`RowSource::numbered_sql`]).
type Numbered = Rc<dyn Fn(Option<Range<u64>>) -> String>;

/// The one view's half of a copy: its source, live, what its rows were as
/// it asked, and what the copy holds of them.
struct CopyReader<Q> {
    live: Rc<RefCell<Q>>,
    asked: String,
    of: CopyOf,
}

impl<Q: RowSource> CopyReader<Q> {
    /// The source while it holds the rows asked and can be read.
    fn source(&self) -> Result<std::cell::Ref<'_, Q>, String> {
        let source = self.live.borrow();
        if source.rows_id() != self.asked {
            return Err(OTHER_ROWS.to_owned());
        }
        match source.busy() {
            Some(busy) => Err(busy),
            None => Ok(source),
        }
    }
}

impl<Q: RowSource + Clone> Reads for CopyReader<Q> {
    fn rows_sql(&self) -> Result<String, String> {
        self.of.rows_sql(&self.source()?.numbered_sql(None))
    }

    fn uncopied(&self) -> Result<(Kind, Numbered), String> {
        let source = self.source()?;
        let kind = match &self.of.filter {
            Some(filter) => Kind::Index(filter.table.clone()),
            None => Kind::Source,
        };
        Ok((kind, numbered_for(&*source)))
    }
}

/// Whether a view's source still holds the rows it asked a copy over, or
/// [`OTHER_ROWS`] ([`ViewRows::rows_held`]).
type Held = Rc<dyn Fn() -> Result<(), String>>;

/// The views a copy is read by, each held weakly ([`Reading`]).
type Readers = Rc<RefCell<Vec<Weak<dyn Reads>>>>;

/// What a view holds in DuckDB ([`ViewRows::built`]): its tables' names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Built<'a> {
    /// The filter's index.
    pub index: Option<&'a str>,
    /// The sort's copy, once built.
    pub copy: Option<&'a str>,
}

/// What a sort's preparation came to, for the host to show.
#[derive(Debug, Clone, PartialEq)]
pub enum OrderEvent {
    /// The copy is built: the rows are read in this order from now on.
    Ready { rows: u64 },
    /// It couldn't be built: every page of the order fails with this.
    Failed { message: String },
}

/// What the view's rows are read from, as one query or a page's two.
#[derive(Clone)]
enum Kind {
    /// The source in its own order.
    Source,
    /// A filter's index: a slice's bounds, then its rows.
    Index(String),
    /// A sort's copy, paged by `rowid`.
    Copy(String),
}

/// A request the table holds: cancelled before or after its query is sent.
#[derive(Default)]
struct Request<Id> {
    cancelled: Cell<bool>,
    sent: Cell<Option<Id>>,
}

/// Names a read or a find in flight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewRequest(u64);

/// A source's rows as the view shows them: filtered and sorted in DuckDB,
/// read a page at a time.
pub struct ViewRows<Q, R: Runner> {
    query: Q,
    /// The source as it is now, shared with every build still waiting for
    /// its turn: a filter's index and a sort's copy write their SQL from it
    /// as they're sent, so a source changed meanwhile (a file registered
    /// again under a new name) is the one they read. Kept equal to `query`
    /// by [`ViewRows::query_mut`].
    live: Rc<RefCell<Q>>,
    runner: R,
    settings: ViewSettings,
    /// The table's columns by index: what a sort and a find name.
    columns: Vec<String>,
    /// What a page reads in place of some columns: a `REPLACE` of the
    /// host's, written into every page's `SELECT *` ([`ViewRows::set_texts`]).
    texts: Option<String>,
    /// What a sort of each column orders by, by index
    /// ([`ViewRows::set_sorted`]).
    sorted: Vec<crate::filter::Sorted>,
    filter: Option<Filtered>,
    order: Option<Ordered<R>>,
    /// The copies it shares with the host's other views.
    copies: Copies<R>,
    tables: Rc<Cell<u32>>,
    next_request: u64,
    requests: Requests<R::Id>,
    /// A read was refused since the source's name was set
    /// ([`ViewRows::refused`]).
    refused: Rc<Cell<bool>>,
    listener: Option<Listener>,
    turns: Option<TurnListener>,
}

/// A view's source being changed ([`ViewRows::query_mut`]): as it's
/// dropped, the source the view's waiting builds read is the changed one.
pub struct QueryMut<'a, Q: Clone> {
    query: &'a mut Q,
    live: &'a Rc<RefCell<Q>>,
}

impl<Q: Clone> std::ops::Deref for QueryMut<'_, Q> {
    type Target = Q;

    fn deref(&self) -> &Q {
        self.query
    }
}

impl<Q: Clone> std::ops::DerefMut for QueryMut<'_, Q> {
    fn deref_mut(&mut self) -> &mut Q {
        self.query
    }
}

impl<Q: Clone> Drop for QueryMut<'_, Q> {
    fn drop(&mut self) {
        *self.live.borrow_mut() = self.query.clone();
    }
}

/// The reads and finds in flight, by their id.
type Requests<Id> = Rc<RefCell<Vec<(u64, Rc<Request<Id>>)>>>;

/// Hears how each sort's preparation ends.
type Listener = Rc<dyn Fn(&OrderEvent, &mut App)>;

/// Hears each sort that waits for its turn.
type TurnListener = Rc<dyn Fn(SortAsked, &mut App)>;

impl<Q: RowSource + Clone + 'static, R: Runner> ViewRows<Q, R> {
    /// `query`'s rows in its own order, through `runner`; `columns` names
    /// the table's columns by index.
    pub fn new(runner: R, query: Q, columns: Vec<String>, settings: ViewSettings) -> Self {
        Self {
            live: Rc::new(RefCell::new(query.clone())),
            query,
            runner,
            settings,
            columns,
            texts: None,
            sorted: Vec::new(),
            filter: None,
            order: None,
            copies: Copies::default(),
            tables: Rc::new(Cell::new(0)),
            next_request: 0,
            requests: Rc::default(),
            refused: Rc::default(),
            listener: None,
            turns: None,
        }
    }

    pub fn query(&self) -> &Q {
        &self.query
    }

    /// The runner it reads through: a host's own read of what the view
    /// holds (its index's rows by row group, say) goes the same way.
    pub fn runner(&self) -> &R {
        &self.runner
    }

    /// The `WHERE` of the filter in effect, as its job wrote it when it
    /// was built; none unfiltered. What names the filter (a host follows
    /// it by this), never what a read writes: it stays the same for a
    /// source registered again since, whose reads write the condition
    /// from the source as it is then. The same text for an index built
    /// again (a host's rebuild after a stop), unlike its table's name.
    pub fn filter_sql(&self) -> Option<&str> {
        self.filter.as_ref().map(|filter| filter.where_sql.as_str())
    }

    /// The table's columns are `columns` now, by index: a source whose
    /// columns are known only after the view is made (a table still being
    /// stored). For a view with no sort and no find out: both name a
    /// column by its index here.
    pub fn set_columns(&mut self, columns: Vec<String>) {
        self.columns = columns;
    }

    /// Every page from now on reads its columns through `texts`, a
    /// `REPLACE (<expression> AS <column>, …)` over a `SELECT *` (Tycho's
    /// nested values as their text, `crate::nested::replace`): the
    /// source's page, a sort's copy's, and a filter's slice of the source,
    /// and a row read outside the table ([`ViewRows::read`]). None reads
    /// the columns as they are, and the source's page as it writes it. A
    /// range of rows read as one relation ([`ViewRows::range_rows`],
    /// [`ViewRows::whole_sql`]) and every build read the columns as they
    /// are. Pages already read are kept.
    pub fn set_texts(&mut self, texts: Option<String>) {
        self.texts = texts;
    }

    /// What a sort of each column orders by, by index: NaN last both ways,
    /// a grouping's intervals by length (`docs/DECISIONS.md`, "Scope",
    /// 2026-12-23). Its values by default.
    pub fn set_sorted(&mut self, sorted: Vec<crate::filter::Sorted>) {
        self.sorted = sorted;
    }

    /// What a page reads in place of some columns ([`ViewRows::set_texts`]).
    pub fn texts(&self) -> Option<&str> {
        self.texts.as_deref()
    }

    /// Whether a read under the source's present name was refused: its
    /// host's failure, or a dropped file the browser can't read. What the
    /// next reads of that name say may be the refusal's, not the file's
    /// (`crate::register_again`).
    pub fn refused(&self) -> bool {
        self.refused.get()
    }

    /// The source has a new name: nothing was refused under it yet.
    pub fn named_again(&self) {
        self.refused.set(false);
    }

    /// For a source that changes (a CSV growing, a file registered again):
    /// the builds still waiting for their turn read it as it is once the
    /// guard goes.
    pub fn query_mut(&mut self) -> QueryMut<'_, Q> {
        QueryMut {
            query: &mut self.query,
            live: &self.live,
        }
    }

    /// Shares sorted copies with every other view given `copies`: a sort
    /// whose copy one of them reads already (its rows and its order the
    /// same) reads it too, and sends nothing.
    pub fn share_copies(&mut self, copies: Copies<R>) {
        self.copies = copies;
    }

    /// Hears how each sort's preparation ends.
    pub fn on_order(&mut self, listener: impl Fn(&OrderEvent, &mut App) + 'static) {
        self.listener = Some(Rc::new(listener));
    }

    /// Hears each sort asked from now on, with the turn its copy waits
    /// for: the host's queue gives it, and the copy builds then. Without
    /// a listener a copy builds at once. A sort that reads a copy another
    /// view has asked already isn't told.
    pub fn on_turn(&mut self, listener: impl Fn(SortAsked, &mut App) + 'static) {
        self.turns = Some(Rc::new(listener));
    }

    /// The filter in effect's rows; the source's with none.
    pub fn rows_in_view(&self) -> u64 {
        self.filter
            .as_ref()
            .map_or_else(|| self.query.rows(), |filter| filter.rows)
    }

    /// Whether a filter is in effect.
    pub fn filtered(&self) -> bool {
        self.filter.is_some()
    }

    /// Whether a sort's copy is still being built.
    pub fn sorting(&self) -> bool {
        self.order
            .as_ref()
            .is_some_and(|order| order.copy.gate.is_pending())
    }

    /// Its sort's copy's table, by name, built, building, or waiting its
    /// turn (failed too, until the sort is cleared): what a host compares
    /// to tell which views read one copy. [`ViewRows::built`] names it
    /// only once built.
    pub fn copy_table(&self) -> Option<&str> {
        self.order.as_ref().map(|order| order.copy.table.as_str())
    }

    /// What the view holds in DuckDB, for a host's account of it: its
    /// filter's index's table and its sort's copy's, each by name and only
    /// once built (a copy still building, or one that failed, holds
    /// nothing a host can count). A name is never used twice, so a host comparing them sees an
    /// index or a copy replaced.
    pub fn built(&self) -> Built<'_> {
        Built {
            index: self.filter.as_ref().map(|filter| filter.table.as_str()),
            copy: self
                .order
                .as_ref()
                .filter(|order| order.copy.gate.is_built())
                .map(|order| order.copy.table.as_str()),
        }
    }

    /// Builds the index of `where_sql`'s rows, or says why not: the job to
    /// run (its handle cancels it), whose answer goes to
    /// [`ViewRows::set_filter`] in the update that calls the table's
    /// `replace_rows` with its rows. The source's rows are written as it's
    /// sent, from the source as it is then.
    pub fn filter_job(&self, where_sql: String) -> Result<FilterJob<R>, String> {
        let mut job = self.filter_job_over(move |_| Ok(where_sql.clone()))?;
        job.rereads = false;
        Ok(job)
    }

    /// [`ViewRows::filter_job`] of a condition that names the source
    /// itself (a host's condition that reads the source again inside an
    /// `EXISTS`): `where_of` writes it from the source as it is when the
    /// job is sent, its refusal the job's failure.
    pub fn filter_job_over(
        &self,
        where_of: impl Fn(&Q) -> Result<String, String> + 'static,
    ) -> Result<FilterJob<R>, String> {
        if let Some(busy) = self.query.busy() {
            return Err(busy);
        }
        if let Some(reserved) = reserved_column(&self.columns) {
            return Err(reserved);
        }
        let where_of = Rc::new(where_of);
        let condition: Condition = {
            let (live, where_of) = (self.live.clone(), where_of.clone());
            Rc::new(move || where_of(&live.borrow()))
        };
        let live = self.live.clone();
        Ok(FilterJob {
            runner: self.runner.clone(),
            // Busy since it was asked (its rows being made again): it
            // fails with the source's reason, nothing sent.
            written: Rc::new(move || {
                let source = live.borrow();
                if let Some(busy) = source.busy() {
                    return Err(busy);
                }
                Ok((
                    source.numbered_sql(None),
                    where_of(&source)?,
                    source.rows_id(),
                ))
            }),
            condition,
            rereads: true,
            table: self.table_name(),
            database: self.settings.database.clone(),
            building: Rc::new(Cell::new(None)),
            cancelled: Rc::new(Cell::new(false)),
            background: false,
            turn: None,
            ending: None,
        })
    }

    /// The filter in effect from now on (none: every row). The index it
    /// replaces is dropped.
    pub fn set_filter(&mut self, filter: Option<Filtered>) {
        if let Some(old) = std::mem::replace(&mut self.filter, filter) {
            drop_table(&self.runner, &old.table);
        }
    }

    /// Drops an index built ([`ViewRows::filter_job`]) that the view will
    /// never be given: its view closed first.
    pub fn discard(&self, filtered: Filtered) {
        drop_table(&self.runner, &filtered.table);
    }

    /// Drops what the view built, its filter's index and its sort's copy
    /// unless another view reads it (one still building is dropped once
    /// it answers): the view or the file it shows is closing. Its reads go
    /// on, answering with the source's own rows.
    pub fn close(&mut self) {
        self.set_order(None);
        self.set_filter(None);
    }

    /// Forgets the view's filter's index and its sort's copy without a
    /// word to DuckDB: the engine that held them is gone. Its copy sends
    /// nothing more for any view reading it, and neither does any copy its
    /// [`Copies`] holds (shared, its own, or prepared off the table:
    /// [`Copies::forget`]); its
    /// reads from now on are the source's own rows, as after
    /// [`ViewRows::close`]. Its tables' names are never used again, so a
    /// view built again on the next engine names new ones.
    pub fn forget(&mut self) {
        if let Some(order) = &self.order {
            order.copy.forget();
        }
        // A copy it prepared off the table is held by its `PreparedSort`,
        // not its order: found through its `Copies`, its own if unshared.
        self.copies.forget();
        self.set_order(None);
        self.filter = None;
        self.named_again();
    }

    /// Reads the view's rows `rows` as a page does, outside the table (a
    /// row it doesn't hold): after the sort's copy is built, a filter's
    /// slice of the source.
    pub fn read(&self, rows: Range<u64>) -> PageLoad<QueryResult> {
        let request = Rc::new(Request {
            cancelled: Cell::new(false),
            sent: Cell::new(None),
        });
        self.read_with(rows, request, None)
    }

    /// Reads the view's rows `rows` outside the table through `write`, the
    /// query over them as one relation, in the view's order, each column as
    /// it is ([`ViewRows::set_texts`] left to `write`): a row's nested
    /// values read whole. Canceled as a page is ([`TallTableDelegate::cancel`]).
    pub fn read_through(
        &mut self,
        rows: Range<u64>,
        write: impl FnOnce(&str) -> String + 'static,
    ) -> (ViewRequest, PageLoad<QueryResult>) {
        let (id, request) = self.request();
        let read = self.read_with(rows, request, Some(Box::new(write)));
        (id, self.forgotten_after(id, read))
    }

    /// `read`, its request `id` forgotten once it answers.
    fn forgotten_after(
        &self,
        id: ViewRequest,
        read: PageLoad<QueryResult>,
    ) -> PageLoad<QueryResult> {
        let requests = self.requests.clone();
        Box::pin(async move {
            let result = read.await;
            requests.borrow_mut().retain(|(held, _)| *held != id.0);
            result
        })
    }

    /// The view's rows `rows` (0-based, in its order) as one relation, for
    /// a query over all of them at once (a host's summary of a selection),
    /// read as a page addresses them: the source's by number, a sort's
    /// copy by `rowid`, and a filter's after one query for its slice's
    /// bounds, or for its rows' numbers where the source reads by rows
    /// ([`RangeRows::Filtered`], [`RowSource::reads_by_rows`]). Its columns are the source's row
    /// number as [`ROW`], then the table's; its rows in no order.
    /// Refused while its sort's copy isn't built ([`Unreadable::Sorting`]:
    /// building, or failed until the sort is cleared; a host that gives the
    /// view only a built copy never meets either), and once what it reads
    /// was built over other rows ([`Unreadable::OtherRows`]).
    pub fn range_rows(&self, rows: Range<u64>) -> Result<RangeRows, Unreadable> {
        self.readable()?;
        Ok(match self.kind() {
            Kind::Source => RangeRows::Ready(self.query.numbered_sql(Some(rows))),
            Kind::Copy(table) => RangeRows::table(&table, rows),
            Kind::Index(table) => {
                let listed = listed_for(&self.query, &rows);
                // Never over a source that reads by rows: what its reads
                // fetch is figured from the condition's columns.
                let sliced = !self.query.reads_by_rows()
                    && rows.end.saturating_sub(rows.start) <= SLICE_MOST;
                let where_sql = match &self.filter {
                    Some(filter) if filter.rereads && sliced => slice_keeps_sql(&table, &rows),
                    Some(filter) => filter.where_now(),
                    None => String::new(),
                };
                RangeRows::Filtered(FilteredRange {
                    slice_sql: if listed.is_some() {
                        slice_rows_listed_sql(&table, &rows)
                    } else {
                        slice_bounds_sql(&table, &rows)
                    },
                    numbered: numbered_for(&self.query),
                    listed,
                    where_sql,
                })
            }
        })
    }

    /// The index that says which of the source's rows are in view, where a
    /// read of all of them takes it rather than the filter's condition: one
    /// that reads the source again, over at most [`SLICE_MOST`] rows, built
    /// over the rows the source holds now. Never of a source that reads by
    /// rows, as [`ViewRows::range_rows`] says.
    pub fn kept_index(&self) -> Option<&str> {
        self.filter
            .as_ref()
            .filter(|filter| {
                filter.rereads
                    && filter.rows <= SLICE_MOST
                    && !self.query.reads_by_rows()
                    && filter.rows_id == self.query.rows_id()
            })
            .map(|filter| filter.table.as_str())
    }

    /// Every row in view as one relation, in the view's order, for one
    /// query over all of them that keeps that order (a host's export, a
    /// `COPY` of it): what the view already built, read as a page reads
    /// it. The source in its own order; a filter's rows, the source's that
    /// its `CASE` keeps (the index keeps the source's order, so this is
    /// its rows, with no join); a sort's copy as stored. Its columns are
    /// the source's row number as [`ROW`], then the table's. Written with
    /// no `ORDER BY`, which would hold every row to sort them: DuckDB keeps
    /// a scan's order while `preserve_insertion_order` is on, its default.
    /// Refused as [`ViewRows::range_rows`] is.
    pub fn whole_sql(&self) -> Result<String, Unreadable> {
        self.readable()?;
        let numbered = || self.query.numbered_sql(None);
        Ok(match (self.kind(), &self.filter) {
            (Kind::Copy(table), _) => format!("SELECT * FROM {table}"),
            (Kind::Index(_), Some(filter)) => kept_sql(&numbered(), &filter.where_now()),
            _ => numbered(),
        })
    }

    /// A page's read of `rows`, or with `write` its query over them, their
    /// columns as they are.
    fn read_with(
        &self,
        rows: Range<u64>,
        request: Rc<Request<R::Id>>,
        write: Option<Write>,
    ) -> PageLoad<QueryResult> {
        if let Err(other) = self.holds_its_rows() {
            return Box::pin(async move { Err(other_rows(other)) });
        }
        let kind = self.kind();
        let gate = self.order.as_ref().map(|order| order.copy.gate.clone());
        let reader = Reader {
            runner: self.runner.clone(),
            request,
            refused: self.refused.clone(),
        };
        // Written now: the source may change before the read is sent.
        let texts = self
            .texts
            .as_deref()
            .filter(|_| write.is_none())
            .map_or(String::new(), |texts| format!(" {texts}"));
        let write = move |sql: String| match write {
            Some(write) => write(&sql),
            None => sql,
        };
        let sql = match &kind {
            Kind::Source => Some(with_texts(self.query.page_sql(rows.clone()), &texts)),
            Kind::Copy(table) => Some(copy_page_sql(table, rows.clone(), &texts)),
            Kind::Index(_) => None,
        };
        let numbered = numbered_for(&self.query);
        let listed = listed_for(&self.query, &rows);
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.wait().await.map_err(|message| PageError::Failed {
                    message,
                    read_failure: false,
                })?;
            }
            match sql {
                Some(sql) => reader.send(&write(sql)).await,
                None => {
                    let rows =
                        rows_relation(&reader, &kind, &*numbered, listed.as_ref(), rows).await?;
                    let sql = format!(
                        "SELECT * EXCLUDE ({AT}, {ROW}){texts} FROM ({rows}) ORDER BY {AT}"
                    );
                    reader.send(&write(sql)).await
                }
            }
        })
    }

    fn table_name(&self) -> String {
        let n = self.tables.get();
        self.tables.set(n + 1);
        format!("{}.{}v{n}", self.settings.database, self.settings.prefix)
    }

    fn kind(&self) -> Kind {
        match (&self.order, &self.filter) {
            (Some(order), _) => Kind::Copy(order.copy.table.clone()),
            (None, Some(filter)) => Kind::Index(filter.table.clone()),
            (None, None) => Kind::Source,
        }
    }

    /// Whether what the view reads its rows from (its sort's copy, else
    /// its filter's index, as [`ViewRows::kind`] picks) was built over the
    /// rows its source holds now: an index's row numbers and a copy's rows
    /// are those it was built over, so neither is read beside other rows
    /// (a table made again under the view). A source read under another
    /// name holds the same rows ([`RowSource::rows_id`]).
    fn holds_its_rows(&self) -> Result<(), Unreadable> {
        let built_over = match (&self.order, &self.filter) {
            (Some(order), _) => &order.rows_id,
            (None, Some(filter)) => &filter.rows_id,
            (None, None) => return Ok(()),
        };
        if *built_over == self.query.rows_id() {
            Ok(())
        } else {
            Err(Unreadable::OtherRows)
        }
    }

    /// Whether the view's rows can be read as one relation now: its sort's
    /// copy built, and built over the source's rows as they are.
    fn readable(&self) -> Result<(), Unreadable> {
        if self
            .order
            .as_ref()
            .is_some_and(|order| !order.copy.gate.is_built())
        {
            return Err(Unreadable::Sorting);
        }
        self.holds_its_rows()
    }

    fn request(&mut self) -> (ViewRequest, Rc<Request<R::Id>>) {
        let id = self.next_request;
        self.next_request += 1;
        let request = Rc::new(Request {
            cancelled: Cell::new(false),
            sent: Cell::new(None),
        });
        self.requests.borrow_mut().push((id, request.clone()));
        (ViewRequest(id), request)
    }

    /// The view's sort from now on. The copy it replaces goes with the
    /// last view reading it (`SortCopy`'s drop): cancelled, dropped, or
    /// given up.
    fn set_order(&mut self, order: Option<Ordered<R>>) {
        if let Some(old) = std::mem::replace(&mut self.order, order) {
            old.current.set(false);
        }
    }

    /// Whether this view's source still holds the rows `rows_id` names
    /// ([`RowSource::rows_id`]), read when it's asked: a copy built for
    /// the other views reading it isn't this view's once its rows were
    /// made again ([`OTHER_ROWS`]).
    fn rows_held(&self, rows_id: String) -> Held {
        let live = self.live.clone();
        Rc::new(move || {
            if live.borrow().rows_id() == rows_id {
                Ok(())
            } else {
                Err(OTHER_ROWS.to_owned())
            }
        })
    }

    /// Tells the view's listener how `gate`'s copy of `rows` rows comes
    /// out for this view, unless another order replaces it here first:
    /// failed, though it's built, once `held` says the view's rows were
    /// made again since it asked.
    fn tell_order(&self, gate: Gate, rows: u64, current: Rc<Cell<bool>>, held: Held, cx: &mut App) {
        let Some(listener) = self.listener.clone() else {
            return;
        };
        cx.spawn(async move |cx| {
            let built = gate.wait().await.and_then(|()| held());
            if !current.get() {
                return;
            }
            let event = match built {
                Ok(()) => OrderEvent::Ready { rows },
                Err(message) => OrderEvent::Failed { message },
            };
            cx.update(|cx| listener(&event, cx));
        })
        .detach();
    }

    /// The SQL counting the cells whose text contains `term` (as `find`'s
    /// match rule: `lower(CAST(… AS VARCHAR))` against `lower(term)`) in
    /// the view's rows and columns `columns` (by index): its answer's
    /// `matches`. `None` where nothing can be counted (no column asked, or
    /// one the view keeps a name of for itself, which find refuses too);
    /// refused once what the view reads was built over other rows
    /// ([`Unreadable::OtherRows`]).
    pub fn find_count_sql(
        &self,
        term: &str,
        columns: &[usize],
    ) -> Result<Option<String>, Unreadable> {
        self.holds_its_rows()?;
        // A count would fail as find does (`reserved_column`).
        if reserved_column(&self.columns).is_some() {
            return Ok(None);
        }
        let Some(sum) = match_sum(&self.columns, term, columns) else {
            return Ok(None);
        };
        Ok(Some(format!(
            "SELECT coalesce(sum({sum}), 0)::BIGINT AS matches FROM ({})",
            self.view_sql()
        )))
    }

    /// The SQL counting the matching cells up to `cell` (row `row`, its
    /// column `column`) in the order a find steps: every matching cell in
    /// the rows before it, then those of its row in `columns` up to its
    /// own. Its answer's `matches` is the cell's place among them, from 1.
    /// `None` and refused as [`ViewRows::find_count_sql`] is, and `None`
    /// where `column` isn't among `columns`.
    pub fn find_place_sql(
        &self,
        term: &str,
        columns: &[usize],
        row: u64,
        column: usize,
    ) -> Result<Option<String>, Unreadable> {
        self.holds_its_rows()?;
        let Some(place) = columns.iter().position(|&index| index == column) else {
            return Ok(None);
        };
        // A count would fail as find does (`reserved_column`).
        if reserved_column(&self.columns).is_some() {
            return Ok(None);
        }
        let (Some(before), Some(within)) = (
            match_sum(&self.columns, term, columns),
            match_sum(&self.columns, term, &columns[..=place]),
        ) else {
            return Ok(None);
        };
        let at = match self.kind() {
            Kind::Source | Kind::Copy(_) => format!("{row}"),
            // The filter keeps the source's order: the cell's row number.
            Kind::Index(table) => format!("(SELECT {ROW} FROM {table} WHERE rowid = {row})"),
        };
        Ok(Some(format!(
            "SELECT (coalesce(sum(CASE WHEN {AT} < {at} THEN {before} ELSE 0 END), 0) \
             + coalesce(sum(CASE WHEN {AT} = {at} THEN {within} ELSE 0 END), 0))::BIGINT AS matches \
             FROM ({}) WHERE {AT} <= {at}",
            self.view_sql()
        )))
    }

    /// Every row in view with its place in the order as [`AT`] (for a
    /// filter, its row number, which runs in the same order): a whole scan,
    /// for a count.
    fn view_sql(&self) -> String {
        match self.kind() {
            Kind::Source => format!(
                "SELECT {ROW} AS {AT}, * FROM ({})",
                self.query.numbered_sql(None)
            ),
            Kind::Copy(table) => format!("SELECT rowid AS {AT}, * FROM {table}"),
            Kind::Index(_) => {
                let numbered = self.query.numbered_sql(None);
                let rows = match (self.kept_index(), &self.filter) {
                    (Some(index), _) => kept_sql(&numbered, &index_keeps_sql(ROW, index)),
                    (None, Some(filter)) => kept_sql(&numbered, &filter.where_now()),
                    (None, None) => numbered,
                };
                format!("SELECT {ROW} AS {AT}, * FROM ({rows})")
            }
        }
    }
}

/// Why a view's rows can't be read as one relation now
/// ([`ViewRows::range_rows`], [`ViewRows::whole_sql`], find's count and
/// place).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unreadable {
    /// Its sort's copy isn't built: still building, or failed until the
    /// sort is cleared.
    Sorting,
    /// What it reads its rows from (its sort's copy, else its filter's
    /// index) was built over other rows than its source holds now
    /// ([`RowSource::rows_id`]): a host that makes a source's rows again
    /// under a view sets its filter and sort again over them.
    OtherRows,
}

impl std::fmt::Display for Unreadable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Sorting => "Its sort's copy isn't built",
            Self::OtherRows => OTHER_ROWS,
        })
    }
}

/// A range of a view's rows as one relation ([`ViewRows::range_rows`]).
#[derive(Clone)]
pub enum RangeRows {
    /// Its SQL, to read at once.
    Ready(String),
    /// A filter's: its slice's bounds read first, then its rows.
    Filtered(FilteredRange),
}

impl RangeRows {
    /// Rows `rows` of `table`, a table stored in its rows' order and read
    /// by `rowid` (a sort's copy, a host's own stored table).
    pub fn table(table: &str, rows: Range<u64>) -> Self {
        Self::Ready(format!(
            "SELECT * FROM {table} WHERE rowid >= {} AND rowid < {}",
            rows.start, rows.end
        ))
    }

    /// A filter's range of rows over `numbered` (the source's rows by
    /// number, [`RowSource::numbered_sql`]): `index`'s slice `rows`, its
    /// rows those `where_sql` keeps between the slice's bounds (never by
    /// their numbers: [`ViewRows::range_rows`] reads those).
    pub fn filtered(
        index: &str,
        where_sql: &str,
        numbered: Rc<dyn Fn(Option<Range<u64>>) -> String>,
        rows: Range<u64>,
    ) -> Self {
        Self::Filtered(FilteredRange {
            slice_sql: slice_bounds_sql(index, &rows),
            numbered,
            listed: None,
            where_sql: where_sql.to_owned(),
        })
    }
}

/// A filter's range of rows: its index's slice read first
/// ([`FilteredRange::slice_sql`]), for its first and last row number, then
/// the source's rows between them that the filter's `CASE` keeps; or,
/// where the source reads by rows ([`RowSource::reads_by_rows`]), for its
/// rows' numbers, then those rows alone ([`FilteredRange::rows_sql`]). The
/// index keeps the source's order, so they're the slice's rows; read this
/// way, never by the page read's join of the slice, whose hash holds the
/// whole range (1.5 GiB for every cell of a 1 GB file, against a few MiB:
/// `docs/DECISIONS.md`, "Scope", 2026-12-08). But where the filter's
/// condition reads the source again, a range of up to [`SLICE_MOST`] rows
/// is kept by the slice's own numbers in its place.
#[derive(Clone)]
pub struct FilteredRange {
    slice_sql: String,
    numbered: Rc<dyn Fn(Option<Range<u64>>) -> String>,
    listed: Option<Listed>,
    where_sql: String,
}

impl FilteredRange {
    /// The slice's first and last row number, as `lo` and `hi` (NULL for
    /// an empty slice); or its rows' numbers, one a row, where the source
    /// reads by rows.
    pub fn slice_sql(&self) -> &str {
        &self.slice_sql
    }

    /// The range's rows, given [`FilteredRange::slice_sql`]'s answer: an
    /// empty slice reads no row of the source.
    pub fn rows_sql(&self, slice: &QueryResult) -> String {
        match &self.listed {
            Some(listed) => listed(&slice_rows(slice)),
            None => self.rows_between(slice_range(slice)),
        }
    }

    /// The source's rows numbered `rows` that the filter keeps (its range's
    /// alone, where they're kept by the slice's numbers).
    pub fn rows_between(&self, rows: Range<u64>) -> String {
        kept_sql(&(self.numbered)(Some(rows)), &self.where_sql)
    }
}

/// The source's rows a slice's bounds name ([`slice_bounds_sql`]'s
/// answer), its last included; none for an empty slice.
fn slice_range(bounds: &QueryResult) -> Range<u64> {
    let read = |name| {
        column(bounds, name)
            .ok()
            .and_then(|at| match bounds.value(0, at) {
                Some(Value::Int(value)) => u64::try_from(value).ok(),
                Some(Value::UInt(value)) => Some(value),
                _ => None,
            })
    };
    match (read("lo"), read("hi")) {
        (Some(lo), Some(hi)) => lo..hi + 1,
        _ => 0..0,
    }
}

/// The row numbers [`slice_rows_listed_sql`] answered, in its order.
fn slice_rows(rows: &QueryResult) -> Vec<u64> {
    let Ok(at) = column(rows, ROW) else {
        return Vec::new();
    };
    (0..rows.num_rows())
        .filter_map(|row| match rows.value(row, at) {
            Some(Value::Int(value)) => u64::try_from(value).ok(),
            Some(Value::UInt(value)) => Some(value),
            _ => None,
        })
        .collect()
}

/// A sorted copy's page, its columns read through `texts` (empty, or a
/// `REPLACE` after a space: [`ViewRows::set_texts`]).
fn copy_page_sql(table: &str, rows: Range<u64>, texts: &str) -> String {
    format!(
        "SELECT * EXCLUDE ({ROW}){texts} FROM {table} WHERE rowid >= {} AND rowid < {} ORDER BY rowid",
        rows.start, rows.end
    )
}

/// A source with no rows to read yet answers this as its page: no column
/// to read through a `REPLACE` (a table not stored yet, a CSV with no
/// chunk in).
pub const NO_ROWS: &str = "SELECT NULL LIMIT 0";

/// The source's `page` read through `texts` (empty, or a `REPLACE` after
/// a space: [`ViewRows::set_texts`]): the page as written where there is
/// none, or where it reads no rows ([`NO_ROWS`]). DuckDB keeps the page's
/// order through the projection over it.
fn with_texts(page: String, texts: &str) -> String {
    if texts.is_empty() || page == NO_ROWS {
        page
    } else {
        format!("SELECT *{texts} FROM ({page})")
    }
}

/// An index's slice of `rows`: their first and last row numbers.
fn slice_bounds_sql(table: &str, rows: &Range<u64>) -> String {
    format!(
        "SELECT min({ROW}) AS lo, max({ROW}) AS hi FROM {table} WHERE rowid >= {} AND rowid < {}",
        rows.start, rows.end
    )
}

/// Whether a source's row, numbered in its column `row`, is in an index, as
/// a filter's condition ([`ViewRows::kept_index`]).
pub(crate) fn index_keeps_sql(row: &str, table: &str) -> String {
    format!("{row} IN (SELECT {ROW} FROM {table})")
}

/// Whether a source's row is in an index's slice of `rows`, as a filter's
/// condition: a row number is never NULL, so it's true or false.
pub(crate) fn slice_keeps_sql(table: &str, rows: &Range<u64>) -> String {
    format!(
        "{ROW} IN (SELECT {ROW} FROM {table} WHERE rowid >= {} AND rowid < {})",
        rows.start, rows.end
    )
}

/// An index's slice of `rows`: its row numbers, in order.
fn slice_rows_listed_sql(table: &str, rows: &Range<u64>) -> String {
    format!(
        "SELECT {ROW} FROM {table} WHERE rowid >= {} AND rowid < {} ORDER BY rowid",
        rows.start, rows.end
    )
}

/// An index's slice of `rows` joined to `numbered` (the source's rows
/// between the slice's bounds), each with its place as [`AT`].
fn slice_rows_sql(table: &str, rows: &Range<u64>, numbered: &str) -> String {
    format!(
        "SELECT i.{AT}, s.* FROM (SELECT {ROW}, rowid AS {AT} FROM {table} \
         WHERE rowid >= {} AND rowid < {}) i JOIN ({numbered}) s ON s.{ROW} = i.{ROW}",
        rows.start, rows.end
    )
}

/// The sum, a cell at a time, of the cells of `columns` (by index into
/// `names`) whose text contains `term`, ignoring case; `None` if a column
/// isn't there or none is asked.
fn match_sum(names: &[String], term: &str, columns: &[usize]) -> Option<String> {
    let flags = match_flags(names, term, columns)?;
    // Nested past a few columns: a chain of 126 ran out of stack in WebKit.
    Some(seiza_duckdb::sql::added(
        &flags
            .iter()
            .map(|flag| format!("({flag})::INT"))
            .collect::<Vec<_>>(),
    ))
}

/// Each of `columns`' match, in their order, as a boolean (never NULL).
fn match_flags(names: &[String], term: &str, columns: &[usize]) -> Option<Vec<String>> {
    if columns.is_empty() {
        return None;
    }
    let term = string_literal(term);
    columns
        .iter()
        .map(|&index| {
            let name = quote_identifier(names.get(index)?);
            Some(format!(
                "coalesce(contains(lower(CAST({name} AS VARCHAR)), lower({term})), false)"
            ))
        })
        .collect()
}

/// How many times [`checkpoint`] sends its `CHECKPOINT` while a write in
/// flight refuses it.
const CHECKPOINT_TRIES: usize = 3;

/// Checkpoints `database` once a build in it has answered, so its tables
/// are stored compressed and a dropped table's memory is given back before
/// the build's turn ends. Nothing else does it for certain: from DuckDB 2.0
/// on, a commit checkpoints only past 16 MiB of writes, and a table is
/// uncompressed (~6× the memory) until a checkpoint (the engine's
/// `CLAUDE.md`, "DuckDB-Wasm gotchas"). So every write that makes a table
/// is followed by one. With nothing to write it costs a few
/// milliseconds; with a build to compress, seconds, so it's sent in the
/// build's own lane (`background`: [`Runner::query_background`]). A refusal
/// for a write in flight (another view's `DROP`) is sent again behind it; a
/// build waits for its own drops first ([`drop_and_wait`]). Any other
/// answer is the last: the next build's checkpoint writes what this one
/// couldn't, but where this one ended the database, or found it ended:
/// every table in it is gone, and DuckDB's words for it are the answer.
pub async fn checkpoint<R: Runner>(runner: &R, database: &str, background: bool) -> Option<String> {
    let sql = format!("CHECKPOINT {database}");
    for _ in 0..CHECKPOINT_TRIES {
        let (_, answer) = if background {
            runner.query_background(&sql)
        } else {
            runner.query(&sql)
        };
        // Kept: a build's future dropped mid-checkpoint still leaves its
        // database compressed.
        match answer.keep().await {
            Err(EngineError::Engine(message)) if message.contains("other write transactions") => {}
            Err(EngineError::Engine(message)) if crate::chunked::ended_database(&message) => {
                return Some(message);
            }
            _ => return None,
        }
    }
    None
}

/// Drops `table` and waits for its answer: a build's own drop, before its
/// [`checkpoint`], which a drop still in flight would refuse. Kept, so a
/// build's future dropped while it waits still drops its table.
async fn drop_and_wait<R: Runner>(runner: &R, table: &str) {
    let (_, done) = runner.query(&format!("DROP TABLE IF EXISTS {table}"));
    let _ = done.keep().await;
}

/// Drops `table` once nothing waits on it, its answer unheard: kept, so
/// it runs (on the web, the promise runs whether or not its future is
/// awaited).
fn drop_table<R: Runner>(runner: &R, table: &str) {
    let (_, done) = runner.query(&format!("DROP TABLE IF EXISTS {table}"));
    drop(done.keep());
}

/// A filter's index being built ([`ViewRows::filter_job`]).
pub struct FilterJob<R: Runner> {
    runner: R,
    /// The source's rows numbered and the condition, written as the job
    /// is sent ([`ViewRows::filter_job_over`]).
    written: Written,
    /// The condition alone, for the index's reads after it's built.
    condition: Condition,
    /// Whether the condition reads the source again ([`Filtered::rereads`]).
    rereads: bool,
    table: String,
    /// The database it's written to, checkpointed once it answers.
    database: String,
    building: Rc<Cell<Option<R::Id>>>,
    cancelled: Rc<Cell<bool>>,
    /// Its `CREATE` sent in the background lane ([`FilterJob::in_background`]).
    background: bool,
    /// The host's turn it waits for ([`FilterJob::after`]).
    turn: Option<Turn>,
    /// Ends that turn when the job goes, run or not: a job dropped before
    /// its first poll still leaves the host's queue.
    ending: Option<Ending>,
}

/// A filter job's source rows, its condition, and what its rows are
/// ([`RowSource::rows_id`]), written when it's sent.
type Written = Rc<dyn Fn() -> Result<(String, String, String), String>>;

/// The SQL that writes index `table` of `numbered`'s rows `where_sql`
/// keeps: their row numbers, in the source's order.
fn index_sql(table: &str, numbered: &str, where_sql: &str) -> String {
    format!(
        "CREATE TABLE {table} AS SELECT {ROW} FROM ({}) ORDER BY {ROW}",
        kept_sql(numbered, where_sql)
    )
}

/// Cancels a [`FilterJob`] from outside it.
#[derive(Clone)]
pub struct FilterHandle<R: Runner> {
    runner: R,
    building: Rc<Cell<Option<R::Id>>>,
    cancelled: Rc<Cell<bool>>,
    turn: Option<Turn>,
}

impl<R: Runner> FilterHandle<R> {
    /// Stops the job: it answers `Ok(None)`, its index dropped. One still
    /// waiting for its turn sends nothing, and its turn ends.
    pub fn cancel(&self) {
        self.cancelled.set(true);
        if let Some(turn) = &self.turn
            && turn.is_waiting()
        {
            turn.end();
        }
        if let Some(id) = self.building.take() {
            self.runner.cancel(id);
        }
    }
}

impl<R: Runner> FilterJob<R> {
    /// The SQL that writes the index, from the source as it is now: the
    /// row numbers the filter keeps, in the source's order.
    pub fn create_sql(&self) -> Result<String, String> {
        let (numbered, where_sql, _) = (self.written)()?;
        Ok(index_sql(&self.table, &numbered, &where_sql))
    }

    /// Sends its `CREATE` in the background lane
    /// ([`Runner::query_background`]), so page reads go ahead of it: for a
    /// host's long task, never a view's own filter.
    pub fn in_background(mut self) -> Self {
        self.background = true;
        self
    }

    /// Waits for `turn` before it sends anything, and ends it once it's
    /// built, failed, or cancelled. Given before [`FilterJob::handle`],
    /// so the handle's cancel ends a turn still waiting.
    pub fn after(mut self, turn: Turn) -> Self {
        self.ending = Some(Ending(turn.clone()));
        self.turn = Some(turn);
        self
    }

    pub fn handle(&self) -> FilterHandle<R> {
        FilterHandle {
            runner: self.runner.clone(),
            building: self.building.clone(),
            cancelled: self.cancelled.clone(),
            turn: self.turn.clone(),
        }
    }

    /// Builds it: the index, or `None` if cancelled, or why not; then its
    /// [`Settle`], before it answers, with what that ended.
    pub async fn run(self) -> (Result<Option<Filtered>, String>, Option<Ended>) {
        let (built, settle) = self.answer().await;
        let ended = settle.finish().await;
        (built, ended)
    }

    /// Builds it, and answers as soon as its `CREATE` has: the index, or
    /// `None` if cancelled, or why not, and what's left of its turn, which
    /// the host finishes once it has taken the index ([`Settle::finish`]).
    pub async fn answer(mut self) -> (Result<Option<Filtered>, String>, Settle<R>) {
        let mut settle = Settle {
            runner: self.runner.clone(),
            database: self.database.clone(),
            table: self.table.clone(),
            background: self.background,
            sent: false,
            ending: self.ending.take(),
        };
        let sent = Cell::new(false);
        let (given, refused) = match self.turn.take() {
            None => (true, None),
            Some(turn) => (turn.given().await && !self.cancelled.get(), turn.refusal()),
        };
        let built = match (given, refused) {
            (true, _) => self.build_index(&sent).await,
            (false, Some(why)) if !self.cancelled.get() => Err(why),
            (false, _) => Ok(None),
        };
        settle.sent = sent.get();
        (built, settle)
    }

    async fn build_index(self, sent: &Cell<bool>) -> Result<Option<Filtered>, String> {
        if self.cancelled.get() {
            return Ok(None);
        }
        // Written now, at its turn: the source as it is when it's sent.
        let (numbered, where_sql, rows_id) = (self.written)()?;
        let create = index_sql(&self.table, &numbered, &where_sql);
        let (id, created) = if self.background {
            self.runner.query_background(&create)
        } else {
            self.runner.query(&create)
        };
        sent.set(true);
        self.building.set(Some(id));
        let created = created.await;
        self.building.set(None);
        if self.cancelled.get() {
            drop_and_wait(&self.runner, &self.table).await;
            return Ok(None);
        }
        let rows = created_count(&created.map_err(|error| error.to_string())?)?;
        Ok(Some(Filtered {
            where_sql,
            condition: self.condition,
            rereads: self.rereads,
            rows_id,
            table: self.table,
            rows,
        }))
    }
}

/// What's left of a filter job's turn once its index has answered
/// ([`FilterJob::answer`]): its database's [`checkpoint`] if its `CREATE`
/// was sent, then the turn's end. Dropped unfinished, its turn ends at once.
pub struct Settle<R: Runner> {
    runner: R,
    database: String,
    table: String,
    background: bool,
    sent: bool,
    ending: Option<Ending>,
}

impl<R: Runner> Settle<R> {
    /// Whether the checkpoint ended the database, which its turn, if it has
    /// one, says too.
    pub async fn finish(self) -> Option<Ended> {
        let why = if self.sent {
            checkpoint(&self.runner, &self.database, self.background).await
        } else {
            None
        };
        let table = self.table;
        let ended = why.map(|why| Ended { table, why });
        if let (Some(ended), Some(ending)) = (&ended, &self.ending) {
            ending.0.says_ended(ended.clone());
        }
        drop(self.ending);
        ended
    }
}

/// A `CREATE TABLE … AS`'s answer (or a count's): its `Count`.
fn created_count(result: &QueryResult) -> Result<u64, String> {
    seiza_duckdb::sql::count(result, column(result, "Count")?)
}

fn short(stored: u64, expected: u64) -> String {
    format!("DuckDB stored {stored} of the {expected} rows")
}

/// A preparation pages wait on: open once its table is built, or failed.
#[derive(Clone)]
struct Gate(Rc<RefCell<GateState>>);

enum GateState {
    Pending(Vec<Waker>),
    Open(Result<(), String>),
}

impl Gate {
    fn new() -> Self {
        Self(Rc::new(RefCell::new(GateState::Pending(Vec::new()))))
    }

    fn is_pending(&self) -> bool {
        matches!(*self.0.borrow(), GateState::Pending(_))
    }

    /// Opened with an error.
    fn is_failed(&self) -> bool {
        matches!(*self.0.borrow(), GateState::Open(Err(_)))
    }

    /// Opened, and not with an error.
    fn is_built(&self) -> bool {
        matches!(*self.0.borrow(), GateState::Open(Ok(())))
    }

    fn open(&self, result: Result<(), String>) {
        let before = std::mem::replace(&mut *self.0.borrow_mut(), GateState::Open(result));
        if let GateState::Pending(wakers) = before {
            for waker in wakers {
                waker.wake();
            }
        }
    }

    async fn wait(&self) -> Result<(), String> {
        std::future::poll_fn(|cx| match &mut *self.0.borrow_mut() {
            GateState::Open(result) => Poll::Ready(result.clone()),
            GateState::Pending(wakers) => {
                if !wakers.iter().any(|waker| waker.will_wake(cx.waker())) {
                    wakers.push(cx.waker().clone());
                }
                Poll::Pending
            }
        })
        .await
    }
}

/// Writes a read's query over its rows as one relation
/// ([`ViewRows::read_through`]).
type Write = Box<dyn FnOnce(&str) -> String>;

/// A read's queries, each sent unless the table cancelled it first.
struct Reader<R: Runner> {
    runner: R,
    request: Rc<Request<R::Id>>,
    /// The view's own ([`ViewRows::refused`]).
    refused: Rc<Cell<bool>>,
}

impl<R: Runner> Reader<R> {
    async fn send(&self, sql: &str) -> Result<QueryResult, PageError> {
        if self.request.cancelled.get() {
            return Err(PageError::Cancelled);
        }
        let (id, answer) = self.runner.query(sql);
        self.request.sent.set(Some(id));
        let answer = answer.await;
        self.request.sent.set(None);
        answer.map_err(|error| {
            if crate::sources::read_refused(&error) {
                self.refused.set(true);
            }
            page_error(error)
        })
    }
}

/// A read refused before it's sent: what the view reads was built over
/// other rows ([`ViewRows::holds_its_rows`]).
fn other_rows(why: Unreadable) -> PageError {
    PageError::Failed {
        message: why.to_string(),
        read_failure: false,
    }
}

fn page_error(error: EngineError) -> PageError {
    match error {
        EngineError::Cancelled => PageError::Cancelled,
        error => PageError::Failed {
            read_failure: error.is_read_failure() || crate::sources::read_refused(&error),
            message: error.to_string(),
        },
    }
}

/// The view's rows `rows` (0-based, in its order) as a relation, each
/// with its place in the view as [`AT`] and its row number as [`ROW`]: a
/// filter's after one query for its slice's bounds, written into the SQL
/// (a join alone to a Parquet file read every row group a page: 25 s at
/// 1 GB, against 0.5 s with the bounds), or, given `listed` (a source
/// that reads by rows), for its rows' numbers, written as a list.
async fn rows_relation<R: Runner>(
    reader: &Reader<R>,
    kind: &Kind,
    numbered: &dyn Fn(Option<Range<u64>>) -> String,
    listed: Option<&Listed>,
    rows: Range<u64>,
) -> Result<String, PageError> {
    Ok(match kind {
        Kind::Source => format!("SELECT {ROW} AS {AT}, * FROM ({})", numbered(Some(rows))),
        Kind::Copy(table) => format!(
            "SELECT rowid AS {AT}, * FROM {table} WHERE rowid >= {} AND rowid < {}",
            rows.start, rows.end
        ),
        Kind::Index(table) => match listed {
            Some(listed) => {
                let slice = reader.send(&slice_rows_listed_sql(table, &rows)).await?;
                slice_rows_sql(table, &rows, &listed(&slice_rows(&slice)))
            }
            None => {
                let bounds = reader.send(&slice_bounds_sql(table, &rows)).await?;
                // An empty slice reads no row of the source.
                slice_rows_sql(table, &rows, &numbered(Some(slice_range(&bounds))))
            }
        },
    })
}

/// The rows of a copy read by `readers`, before it's built.
fn uncopied<R: Runner>(runner: R, readers: Readers) -> Uncopied {
    Uncopied(Rc::new(move |rows| {
        let from = readers
            .borrow()
            .iter()
            .filter_map(Weak::upgrade)
            .find_map(|reader| reader.uncopied().ok());
        let reader = Reader {
            runner: runner.clone(),
            request: Rc::new(Request {
                cancelled: Cell::new(false),
                sent: Cell::new(None),
            }),
            refused: Rc::default(),
        };
        Box::pin(async move {
            let (kind, numbered) = from?;
            rows_relation(&reader, &kind, &*numbered, None, rows)
                .await
                .ok()
        })
    }))
}

impl<Q: RowSource + Clone, R: Runner> TallTableDelegate for ViewRows<Q, R> {
    type Page = QueryResult;
    type Request = ViewRequest;

    fn load_page(&mut self, rows: Range<u64>, _: &mut App) -> (ViewRequest, PageLoad<QueryResult>) {
        let (id, request) = self.request();
        let read = self.read_with(rows, request, None);
        (id, self.forgotten_after(id, read))
    }

    fn cancel(&mut self, request: ViewRequest, _: &mut App) {
        let held = self
            .requests
            .borrow()
            .iter()
            .find(|(id, _)| *id == request.0)
            .map(|(_, held)| held.clone());
        if let Some(held) = held {
            held.cancelled.set(true);
            if let Some(id) = held.sent.take() {
                self.runner.cancel(id);
            }
        }
    }

    fn sort(
        &mut self,
        keys: &[seiza_tall_table::Sort],
        cx: &mut App,
    ) -> Result<(), seiza_tall_table::SortRefused> {
        use seiza_tall_table::SortRefused;

        let [key] = keys else {
            if keys.is_empty() {
                self.set_order(None);
                return Ok(());
            }
            return Err(SortRefused::new("One column at a time"));
        };
        let filter = self.filter.clone();
        let rows_id = self.query.rows_id();
        let held = self.rows_held(rows_id.clone());
        let (copy, reading) = self.copy_for(*key, filter.as_ref(), cx)?;
        let current = Rc::new(Cell::new(true));
        let (gate, rows) = (copy.gate.clone(), copy.rows);
        self.set_order(Some(Ordered {
            copy,
            rows_id,
            current: current.clone(),
            _reading: reading,
        }));
        self.tell_order(gate, rows, current, held, cx);
        Ok(())
    }

    fn find(
        &mut self,
        query: &seiza_tall_table::FindQuery,
        _: &mut App,
    ) -> Option<(ViewRequest, seiza_tall_table::FindLoad)> {
        let flags = match_flags(&self.columns, query.term(), &query.columns)?;
        let (id, request) = self.request();
        let refused = reserved_column(&self.columns)
            .or_else(|| self.holds_its_rows().err().map(|other| other.to_string()));
        if let Some(message) = refused {
            let requests = self.requests.clone();
            return Some((
                id,
                Box::pin(async move {
                    requests.borrow_mut().retain(|(held, _)| *held != id.0);
                    Err(PageError::Failed {
                        message,
                        read_failure: false,
                    })
                }),
            ));
        }
        let reader = Reader {
            runner: self.runner.clone(),
            request,
            refused: self.refused.clone(),
        };
        let kind = self.kind();
        let gate = self.order.as_ref().map(|order| order.copy.gate.clone());
        let numbered = numbered_for(&self.query);
        let rows = self.rows_in_view();
        let query = query.clone();
        let requests = self.requests.clone();
        let load = async move {
            let result = async {
                if let Some(gate) = gate {
                    gate.wait().await.map_err(|message| PageError::Failed {
                        message,
                        read_failure: false,
                    })?;
                }
                find_in_windows(&reader, &kind, &*numbered, rows, &query, &flags).await
            }
            .await;
            requests.borrow_mut().retain(|(held, _)| *held != id.0);
            result
        };
        Some((id, Box::pin(load)))
    }
}

impl<Q: RowSource + Clone, R: Runner> ViewRows<Q, R> {
    /// What a copy by `key` holds, as views share it (its rows' SQL in
    /// their order, over the source as it is now); or why the view can't
    /// be sorted so.
    fn rows_sql_for(
        &self,
        key: seiza_tall_table::Sort,
        filter: Option<&Filtered>,
    ) -> Result<String, seiza_tall_table::SortRefused> {
        let of = self.copy_of(key, filter)?;
        of.rows_sql(&self.query.numbered_sql(None))
            .map_err(seiza_tall_table::SortRefused::new)
    }

    /// What a copy by `key` of the rows `filter` keeps holds, but the
    /// source's rows, which its build writes at its turn; or why the view
    /// can't be sorted so.
    fn copy_of(
        &self,
        key: seiza_tall_table::Sort,
        filter: Option<&Filtered>,
    ) -> Result<CopyOf, seiza_tall_table::SortRefused> {
        use seiza_tall_table::{SortDirection, SortRefused};

        let rows = filter.map_or_else(|| self.query.rows(), |filter| filter.rows);
        if let Some(refused) = self.query.refuse_sort(rows) {
            return Err(SortRefused::new(refused));
        }
        if let Some(busy) = self.query.busy() {
            return Err(SortRefused::new(busy));
        }
        // The filter's index of other rows than the source's now: its
        // rows aren't these. After `busy`, whose words say why while a
        // source's rows are being made.
        if filter.is_some_and(|filter| filter.rows_id != self.query.rows_id()) {
            return Err(SortRefused::new(OTHER_ROWS));
        }
        if let Some(reserved) = reserved_column(&self.columns) {
            return Err(SortRefused::new(reserved));
        }
        let Some(name) = self.columns.get(key.column) else {
            return Err(SortRefused::new("There's no such column"));
        };
        let order = crate::filter::order_sql(
            &quote_identifier(name),
            key.direction != SortDirection::Ascending,
            self.sorted.get(key.column).copied().unwrap_or_default(),
        );
        Ok(CopyOf {
            rows,
            filter: filter.cloned(),
            order: format!("{order}, {ROW}"),
        })
    }

    /// The copy `key` reads, found among the views' (built or building) or
    /// asked now: its build waits its turn as a sort's does
    /// ([`ViewRows::on_turn`]), and goes on while anything holds the copy.
    fn copy_for(
        &mut self,
        key: seiza_tall_table::Sort,
        filter: Option<&Filtered>,
        cx: &mut App,
    ) -> Result<(Rc<SortCopy<R>>, Reading), seiza_tall_table::SortRefused> {
        let of = self.copy_of(key, filter)?;
        let rows_sql = of
            .rows_sql(&self.query.numbered_sql(None))
            .map_err(seiza_tall_table::SortRefused::new)?;
        let rows = of.rows;
        // What the copy holds over this view's source as it is when it's
        // sent or looked for, held while this view reads the copy: under
        // the name its rows are read by then, never over other rows (a
        // table made again under the view), and failed with the source's
        // reason if it's busy since it was asked.
        let reading: Reading = Rc::new(CopyReader {
            live: self.live.clone(),
            asked: self.query.rows_id(),
            of,
        });
        // Another view's copy of the same rows in the same order, built or
        // building: read, nothing sent (`docs/DECISIONS.md`,
        // "A view's rows", 2026-11-30).
        if let Some(copy) = self.copies.find(&rows_sql) {
            copy.readers.borrow_mut().push(Rc::downgrade(&reading));
            return Ok((copy, reading));
        }
        let table = self.table_name();
        // Written at its turn, from the first view still reading it whose
        // source can write it then (its rows as asked, not busy): one
        // registered again meanwhile is read under its new name. With none,
        // it fails with the first reader's reason.
        let readers: Readers = Rc::new(RefCell::new(vec![Rc::downgrade(&reading)]));
        let create = {
            let (table, readers) = (table.clone(), readers.clone());
            move || -> Result<String, String> {
                let mut why = None;
                for reading in readers.borrow().iter().filter_map(Weak::upgrade) {
                    match reading.rows_sql() {
                        Ok(rows_sql) => return Ok(format!("CREATE TABLE {table} AS {rows_sql}")),
                        Err(refused) => {
                            why.get_or_insert(refused);
                        }
                    }
                }
                Err(why.unwrap_or_else(|| "No view reads it".to_owned()))
            }
        };
        let turn = Turn::new();
        let copy = Rc::new(SortCopy {
            runner: self.runner.clone(),
            table: table.clone(),
            rows,
            gate: Gate::new(),
            turn: turn.clone(),
            building: Rc::new(Cell::new(None)),
            wanted: Rc::new(Cell::new(true)),
            forgotten: Rc::new(Cell::new(false)),
            readers,
        });
        self.copies.insert(&copy);
        let held = copy.clone();
        let (gate, building, wanted, forgotten) = (
            copy.gate.clone(),
            copy.building.clone(),
            copy.wanted.clone(),
            copy.forgotten.clone(),
        );
        let (runner, database, turns) = (
            self.runner.clone(),
            self.settings.database.clone(),
            self.turns.clone(),
        );
        // The host's queue says when it builds, one build at a time
        // across views (`docs/DECISIONS.md`, "A view's rows", 2026-11-30);
        // with no queue, at once.
        let asked = SortAsked {
            turn: turn.clone(),
            column: key.column,
            rows,
            table: table.clone(),
            uncopied: uncopied(self.runner.clone(), copy.readers.clone()),
            of: format!(
                "{} {}",
                self.query.rows_id(),
                filter.map_or("", |filter| &filter.table)
            ),
        };
        if turns.is_none() {
            turn.give();
        }
        // It holds no view's copy: the views reading it do, and its build
        // goes on while one does (`wanted`).
        cx.spawn(async move |cx| {
            let ending = Ending(turn.clone());
            // Told after the update that asked it, so the host can queue it.
            if let Some(turns) = turns
                && !turn.is_ended()
            {
                cx.update(|cx| turns(asked, cx));
            }
            let given = turn.given().await;
            let sent = Cell::new(false);
            let built = async {
                if !given {
                    return Err(turn
                        .refusal()
                        .unwrap_or_else(|| "Stopped before its turn".to_owned()));
                }
                if !wanted.get() {
                    return Ok(());
                }
                // No view reads it any more, or its source is busy since
                // (its rows made again): nothing is sent, and nothing is
                // said built.
                let create = create()?;
                let (id, created) = runner.query(&create);
                sent.set(true);
                building.set(Some(id));
                let created = created.await;
                building.set(None);
                if forgotten.get() {
                    return Ok(());
                }
                if !wanted.get() {
                    drop_and_wait(&runner, &table).await;
                    return Ok(());
                }
                let stored = created_count(&created.map_err(|error| error.to_string())?)?;
                if stored != rows {
                    drop_and_wait(&runner, &table).await;
                    return Err(short(stored, rows));
                }
                Ok(())
            }
            .await;
            // Each view reading it is told (`tell_order`).
            if forgotten.get() {
                gate.open(Err(FORGOTTEN.into()));
            } else if wanted.get() {
                gate.open(built);
            } else {
                gate.open(Err("Sorted again".into()));
            }
            // Its rows are read meanwhile; its turn ends after, so the
            // next build meets it stored compressed, whatever it answered.
            if sent.get()
                && !forgotten.get()
                && let Some(why) = checkpoint(&runner, &database, false).await
            {
                turn.says_ended(Ended { table, why });
            }
            drop(ending);
        })
        .detach();
        Ok((held, reading))
    }

    /// Builds `key`'s copy off the table: asked as a sort's is (its turn,
    /// shared with a view reading it already), but the view's order stays
    /// as it is. Once [`PreparedSort::ready`] answers, the table's
    /// `set_sort` with `key` finds it built and reads it at once. Dropped,
    /// it's given up unless a view reads it.
    pub fn prepare_sort(
        &mut self,
        key: seiza_tall_table::Sort,
        cx: &mut App,
    ) -> Result<PreparedSort<R>, seiza_tall_table::SortRefused> {
        let filter = self.filter.clone();
        self.prepare_sort_over(key, filter.as_ref(), cx)
    }

    /// Builds `key`'s copy of the rows `filter` keeps (none: every row of
    /// the source), off the table and before the view is given them: a
    /// filter changed under a sort, whose rows stay as they are until both
    /// the index and the copy are built. Once [`PreparedSort::ready`]
    /// answers, [`ViewRows::set_filter`] with that filter and then the
    /// table's sort by `key` (its `replace_rows` asks it) read it at once.
    pub fn prepare_sort_over(
        &mut self,
        key: seiza_tall_table::Sort,
        filter: Option<&Filtered>,
        cx: &mut App,
    ) -> Result<PreparedSort<R>, seiza_tall_table::SortRefused> {
        let held = self.rows_held(self.query.rows_id());
        let (copy, reading) = self.copy_for(key, filter, cx)?;
        Ok(PreparedSort {
            key,
            copy,
            held,
            _reading: reading,
        })
    }

    /// Whether a sort by `keys` would read a built copy (none: always).
    pub fn sort_ready(&self, keys: &[seiza_tall_table::Sort]) -> bool {
        match keys {
            [] => true,
            [key] => self
                .rows_sql_for(*key, self.filter.as_ref())
                .ok()
                .and_then(|rows_sql| self.copies.find(&rows_sql))
                .is_some_and(|copy| copy.gate.is_built()),
            _ => false,
        }
    }
}

/// A sort's copy built off the table ([`ViewRows::prepare_sort`]).
pub struct PreparedSort<R: Runner> {
    key: seiza_tall_table::Sort,
    copy: Rc<SortCopy<R>>,
    /// Whether the asking view's source still holds the rows it was
    /// prepared over: a copy built for another view reading it isn't ready
    /// for this one once they were made again.
    held: Held,
    /// The asking view's source, which the copy may write its rows from
    /// ([`Reading`]).
    _reading: Reading,
}

impl<R: Runner> PreparedSort<R> {
    pub fn key(&self) -> seiza_tall_table::Sort {
        self.key
    }

    /// The copy's table, by name.
    pub fn table(&self) -> &str {
        &self.copy.table
    }

    /// Whether it's built (not still waiting, building, or failed) over
    /// the rows its view holds now.
    pub fn is_built(&self) -> bool {
        self.copy.gate.is_built() && (self.held)().is_ok()
    }

    /// Answers once it's built, or with why it couldn't be: failed, though
    /// built, if its view's rows were made again since it was asked.
    pub fn ready(&self) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let (gate, held) = (self.copy.gate.clone(), self.held.clone());
        async move { gate.wait().await.and_then(|()| held()) }
    }
}

/// The source as it is now, for a read sent later: its numbered SQL for
/// any range.
fn numbered_for<Q: RowSource + Clone>(query: &Q) -> Rc<dyn Fn(Option<Range<u64>>) -> String> {
    let query = query.clone();
    Rc::new(move |rows| query.numbered_sql(rows))
}

/// The source as it is now, for a slice `rows` read later by its rows'
/// numbers: where it reads by rows and the slice is at most
/// [`LISTED_MOST`] rows, else none (read by its bounds).
fn listed_for<Q: RowSource + Clone>(query: &Q, rows: &Range<u64>) -> Option<Listed> {
    if !query.reads_by_rows() || rows.end.saturating_sub(rows.start) > LISTED_MOST {
        return None;
    }
    let query = query.clone();
    Some(Rc::new(move |rows: &[u64]| query.listed_sql(rows)))
}

/// The first rows a find window reads: then twice as many, to this. A
/// window holds DuckDB's worker while it runs, a page read waiting its
/// turn: on the 1 GB asteroids file a 2 M-row window took ~4.1 s, a 1 M-row
/// one ~2.3 s (`docs/DECISIONS.md`, "A view's rows", 2026-11-26).
const FIRST_WINDOW: u64 = 16_384;
const LAST_WINDOW: u64 = 1 << 20;

/// `query`'s first matching cell over `rows` rows of the view, a window at
/// a time (each its own query, so a cancel stops the scan between them and
/// page reads go between), the windows growing from 16,384 rows to
/// 1,048,576.
async fn find_in_windows<R: Runner>(
    reader: &Reader<R>,
    kind: &Kind,
    numbered: &dyn Fn(Option<Range<u64>>) -> String,
    rows: u64,
    query: &seiza_tall_table::FindQuery,
    flags: &[String],
) -> Result<Option<seiza_tall_table::FoundCell>, PageError> {
    use seiza_tall_table::FoundCell;

    let width = query.columns.len() as u64;
    if rows == 0 || width == 0 {
        return Ok(None);
    }
    let place = |cell: FoundCell| -> Option<u64> {
        let at = query
            .columns
            .iter()
            .position(|&index| index == cell.column)? as u64;
        Some(cell.row * width + at)
    };
    let total = rows * width;
    // Both ends inclusive, as positions in the order.
    let (first, last) = if query.backward {
        let first = match query.after {
            Some(cell) => place(cell).and_then(|p| p.checked_sub(1)),
            None => Some(total - 1),
        };
        (first, Some(query.until.and_then(place).unwrap_or(0)))
    } else {
        let first = match query.after {
            Some(cell) => place(cell).map(|p| p + 1),
            None => Some(0),
        };
        (
            first,
            Some(query.until.and_then(place).unwrap_or(total - 1)),
        )
    };
    let (Some(first), Some(last)) = (first, last) else {
        return Ok(None);
    };
    let (low, high) = if query.backward {
        (last, first.min(total - 1))
    } else {
        (first, last.min(total - 1))
    };
    if low > high {
        return Ok(None);
    }
    let (low_row, high_row) = (low / width, high / width);
    let any = flags.join(" OR ");
    let selected: Vec<String> = flags
        .iter()
        .enumerate()
        .map(|(at, flag)| format!("{flag} AS m{at}"))
        .collect();
    let direction = if query.backward { "DESC" } else { "ASC" };
    let tail = format!(" WHERE {any} ORDER BY {AT} {direction} LIMIT 3");
    let mut window = FIRST_WINDOW;
    let mut next = if query.backward { high_row } else { low_row };
    loop {
        let range = if query.backward {
            next.saturating_sub(window - 1).max(low_row)..next + 1
        } else {
            next..(next + window).min(high_row + 1)
        };
        // A window is past the list's most: by its bounds, on any source.
        let relation = rows_relation(reader, kind, numbered, None, range.clone()).await?;
        let sql = format!(
            "SELECT {AT}, {} FROM ({relation}){tail}",
            selected.join(", ")
        );
        let found = reader.send(&sql).await?;
        let at_column = column(&found, AT).map_err(|message| PageError::Failed {
            message,
            read_failure: false,
        })?;
        for row in 0..found.num_rows() {
            let Some(at) = (match found.value(row, at_column) {
                Some(Value::Int(at)) => u64::try_from(at).ok(),
                Some(Value::UInt(at)) => Some(at),
                _ => None,
            }) else {
                continue;
            };
            let places: Box<dyn Iterator<Item = usize>> = if query.backward {
                Box::new((0..query.columns.len()).rev())
            } else {
                Box::new(0..query.columns.len())
            };
            for place in places {
                let flag = column(&found, &format!("m{place}"))
                    .ok()
                    .and_then(|index| found.value(row, index));
                let position = at * width + place as u64;
                if matches!(flag, Some(Value::Bool(true))) && (low..=high).contains(&position) {
                    return Ok(Some(FoundCell::new(at, query.columns[place])));
                }
            }
        }
        if query.backward {
            if range.start <= low_row {
                return Ok(None);
            }
            next = range.start - 1;
        } else {
            if range.end > high_row {
                return Ok(None);
            }
            next = range.end;
        }
        window = (window * 2).min(LAST_WINDOW);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;
    use std::ops::Range;
    use std::rc::Rc;
    use std::sync::Arc;

    use arrow::array::{ArrayRef, BooleanArray, Int64Array};
    use arrow::ipc::writer::StreamWriter;
    use arrow::record_batch::RecordBatch;
    use futures::channel::oneshot;
    use gpui_kit::{App, TestAppContext};
    use seiza_tall_table::{PageError, TallTableDelegate};

    use super::{
        Filtered, QueryLoad, ROW, RowSource, Runner, ViewRows, ViewSettings, reserved_column,
    };
    use seiza_duckdb::EngineError;
    use seiza_duckdb::arrow::{QueryResult, decode};
    use seiza_duckdb::tall_table::PageQuery;

    fn result(columns: Vec<(&str, ArrayRef)>) -> QueryResult {
        let batch = RecordBatch::try_from_iter(columns).unwrap();
        let mut out = Vec::new();
        let mut writer = StreamWriter::try_new(&mut out, &batch.schema()).unwrap();
        writer.write(&batch).unwrap();
        writer.finish().unwrap();
        drop(writer);
        decode(out).unwrap()
    }

    fn ints(name: &str, values: Vec<Option<i64>>) -> QueryResult {
        result(vec![(name, Arc::new(Int64Array::from(values)) as ArrayRef)])
    }

    /// A source of `rows` rows, its SQL named so a test can read it.
    #[derive(Clone)]
    struct Source {
        rows: u64,
        busy: bool,
        refuse: Option<&'static str>,
        /// Reads a filter's slice by its rows' numbers.
        by_rows: bool,
        /// How many times it was registered again: its relation's name.
        again: u32,
        /// How many times its rows were made again: what they are
        /// (`rows_id`), which a registration again doesn't change.
        made: u32,
    }

    impl PageQuery for Source {
        fn page_sql(&self, rows: Range<u64>) -> String {
            format!("PAGE {}..{}", rows.start, rows.end)
        }
    }

    impl RowSource for Source {
        fn numbered_sql(&self, rows: Option<Range<u64>>) -> String {
            match (rows, self.again) {
                (Some(rows), 0) => format!("NUMBERED {}..{}", rows.start, rows.end),
                (Some(rows), again) => {
                    format!("NUMBERED-r{again} {}..{}", rows.start, rows.end)
                }
                (None, 0) => "NUMBERED".into(),
                (None, again) => format!("NUMBERED-r{again}"),
            }
        }

        fn rows(&self) -> u64 {
            self.rows
        }

        fn rows_id(&self) -> String {
            format!("MADE {}", self.made)
        }

        fn busy(&self) -> Option<String> {
            self.busy.then(|| "still loading".into())
        }

        fn refuse_sort(&self, _: u64) -> Option<String> {
            self.refuse.map(Into::into)
        }

        fn reads_by_rows(&self) -> bool {
            self.by_rows
        }

        fn listed_sql(&self, rows: &[u64]) -> String {
            let rows: Vec<String> = rows.iter().map(u64::to_string).collect();
            format!("LISTED {}", rows.join(","))
        }
    }

    type Answer = Result<QueryResult, EngineError>;

    /// A query held back: its id, its SQL, and where its answer goes.
    type Held = (u32, String, oneshot::Sender<Answer>);

    /// Answers each query from a queue of answers by its SQL's start, or
    /// holds it until the test sends one; records what was sent and
    /// cancelled.
    #[derive(Clone, Default)]
    struct Fake {
        sent: Rc<RefCell<Vec<String>>>,
        cancelled: Rc<RefCell<Vec<u32>>>,
        next: Rc<Cell<u32>>,
        answers: Rc<RefCell<VecDeque<(&'static str, Answer)>>>,
        held: Rc<RefCell<Vec<Held>>>,
        /// SQL starting so is held, not answered.
        hold: Rc<RefCell<Vec<&'static str>>>,
        /// What was sent in the background lane.
        background: Rc<RefCell<Vec<String>>>,
    }

    impl Fake {
        fn answer(&self, start: &'static str, answer: Answer) {
            self.answers.borrow_mut().push_back((start, answer));
        }

        fn release(&self, start: &str, answer: Answer) {
            let mut held = self.held.borrow_mut();
            let at = held
                .iter()
                .position(|(_, sql, _)| sql.starts_with(start))
                .unwrap();
            let (_, _, sender) = held.remove(at);
            let _ = sender.send(answer);
        }

        fn sent(&self) -> Vec<String> {
            self.sent.borrow().clone()
        }
    }

    impl Runner for Fake {
        type Id = u32;

        fn query(&self, sql: &str) -> (u32, QueryLoad) {
            let id = self.next.get();
            self.next.set(id + 1);
            self.sent.borrow_mut().push(sql.to_owned());
            if self
                .hold
                .borrow()
                .iter()
                .any(|start| sql.starts_with(start))
            {
                let (sender, receiver) = oneshot::channel();
                self.held.borrow_mut().push((id, sql.to_owned(), sender));
                let fake = self.clone();
                return (
                    id,
                    seiza_duckdb::Answer::new(
                        async move { receiver.await.unwrap_or(Err(EngineError::Cancelled)) },
                        move || fake.cancel(id),
                    ),
                );
            }
            let mut answers = self.answers.borrow_mut();
            let answer = match answers.iter().position(|(start, _)| sql.starts_with(start)) {
                Some(at) => answers.remove(at).unwrap().1,
                // Drops and anything unasked answer with nothing.
                None => Ok(ints("x", vec![])),
            };
            let fake = self.clone();
            (
                id,
                seiza_duckdb::Answer::new(async move { answer }, move || fake.cancel(id)),
            )
        }

        fn query_background(&self, sql: &str) -> (u32, QueryLoad) {
            self.background.borrow_mut().push(sql.to_owned());
            self.query(sql)
        }

        fn cancel(&self, id: u32) {
            self.cancelled.borrow_mut().push(id);
            let mut held = self.held.borrow_mut();
            if let Some(at) = held.iter().position(|(held, ..)| *held == id) {
                let (_, _, sender) = held.remove(at);
                let _ = sender.send(Err(EngineError::Cancelled));
            }
        }
    }

    fn settings() -> ViewSettings {
        ViewSettings {
            database: "view".into(),
            prefix: String::new(),
        }
    }

    fn view(fake: &Fake) -> ViewRows<Source, Fake> {
        ViewRows::new(
            fake.clone(),
            Source {
                rows: 100,
                busy: false,
                refuse: None,
                by_rows: false,
                again: 0,
                made: 0,
            },
            vec!["name".into(), "mass".into()],
            settings(),
        )
    }

    fn count(rows: i64) -> Answer {
        Ok(ints("Count", vec![Some(rows)]))
    }

    fn block_on<T>(future: impl std::future::Future<Output = T>) -> T {
        futures::executor::block_on(future)
    }

    /// Builds a filter's index of `rows` rows over `where_sql`.
    fn filtered(fake: &Fake, view: &ViewRows<Source, Fake>, rows: i64) -> Filtered {
        fake.answer("CREATE TABLE", count(rows));
        block_on(view.filter_job("mass > 1".into()).unwrap().run())
            .0
            .unwrap()
            .unwrap()
    }

    /// `mass > 1`'s rows of the fake source, as every filtered query reads
    /// them.
    const KEPT: &str = "SELECT * EXCLUDE (__seiza_keep) FROM (SELECT *, CASE WHEN mass > 1 THEN true ELSE false END AS __seiza_keep FROM (NUMBERED)) WHERE __seiza_keep";

    #[test]
    fn find_matches_a_nested_column_by_its_text() {
        // By name alone, whatever the type: every column's text.
        assert_eq!(
            super::match_sum(&["id".into(), "tags".into()], "Refund", &[1]).as_deref(),
            Some(
                "(coalesce(contains(lower(CAST(\"tags\" AS VARCHAR)), lower('Refund')), false))::INT"
            )
        );
    }

    #[test]
    fn a_filter_is_an_index_of_row_numbers_in_the_sources_order() {
        let fake = Fake::default();
        let view = view(&fake);
        let filtered = filtered(&fake, &view, 40);
        assert_eq!(filtered.rows(), 40);
        assert_eq!(
            fake.sent()[0],
            format!("CREATE TABLE view.v0 AS SELECT {ROW} FROM ({KEPT}) ORDER BY {ROW}")
        );
        // A busy source can't be filtered.
        let busy = ViewRows::new(
            fake.clone(),
            Source {
                rows: 1,
                busy: true,
                refuse: None,
                by_rows: false,
                again: 0,
                made: 0,
            },
            vec![],
            settings(),
        );
        assert_eq!(
            busy.filter_job("TRUE".into()).err().as_deref(),
            Some("still loading")
        );
    }

    #[gpui_kit::test]
    fn a_column_named_as_the_views_own_is_refused_not_sent(cx: &mut TestAppContext) {
        use seiza_tall_table::{FindQuery, Sort, SortDirection};

        for name in ["__seiza_row", "__seiza_at", "__seiza_keep"] {
            let fake = Fake::default();
            let mut view = ViewRows::new(
                fake.clone(),
                Source {
                    rows: 100,
                    busy: false,
                    refuse: None,
                    by_rows: false,
                    again: 0,
                    made: 0,
                },
                vec!["name".into(), name.into()],
                settings(),
            );
            let refused = view.filter_job("mass > 1".into()).err().unwrap();
            assert!(refused.contains(name), "{refused}");
            let sort = cx.update(|cx| view.sort(&[Sort::new(0, SortDirection::Ascending)], cx));
            assert!(sort.is_err());
            let query = FindQuery::new("x", vec![0], None, None, false);
            let found = cx.update(|cx| view.find(&query, cx)).unwrap().1;
            assert!(matches!(block_on(found), Err(PageError::Failed { .. })));
            assert!(view.find_count_sql("x", &[0]).unwrap().is_none());
            assert!(view.find_place_sql("x", &[0], 1, 0).unwrap().is_none());
            assert!(fake.sent().is_empty(), "{name}: {:?}", fake.sent());
        }
    }

    #[test]
    fn an_index_of_no_rows_is_a_view_of_none_counted_once() {
        let fake = Fake::default();
        let view = view(&fake);
        fake.answer("CREATE TABLE", count(0));
        let none = block_on(view.filter_job("TRUE".into()).unwrap().run())
            .0
            .unwrap()
            .unwrap();
        assert_eq!(none.rows(), 0);
        let sent = fake.sent();
        assert_eq!(sent.len(), 2, "{sent:?}");
        assert!(sent[0].starts_with("CREATE TABLE view.v0"));
        assert_eq!(sent[1], "CHECKPOINT view");
    }

    #[test]
    fn an_index_never_given_to_the_view_is_dropped() {
        let fake = Fake::default();
        let view = view(&fake);
        let index = filtered(&fake, &view, 7);
        view.discard(index);
        assert_eq!(fake.sent().last().unwrap(), "DROP TABLE IF EXISTS view.v0");
    }

    #[test]
    fn a_cancelled_filter_drops_its_index() {
        let fake = Fake::default();
        fake.hold.borrow_mut().push("CREATE TABLE");
        let view = view(&fake);
        let job = view.filter_job("TRUE".into()).unwrap();
        let handle = job.handle();
        let mut run = Box::pin(job.run());
        // Runs to the CREATE, which waits.
        assert!(futures::FutureExt::now_or_never(&mut run).is_none());
        handle.cancel();
        assert_eq!(block_on(run).0, Ok(None));
        assert_eq!(fake.cancelled.borrow().len(), 1);
        assert!(
            fake.sent()
                .iter()
                .any(|sql| sql == "DROP TABLE IF EXISTS view.v0")
        );
    }

    #[gpui_kit::test]
    fn a_filters_page_reads_its_slice_between_its_bounds(cx: &mut TestAppContext) {
        let fake = Fake::default();
        let mut view = view(&fake);
        // No filter: the source's own page.
        fake.answer("PAGE", Ok(ints("name", vec![Some(1)])));
        let page = cx.update(|cx| view.load_page(0..10, cx).1);
        block_on(page).unwrap();
        assert_eq!(fake.sent().last().unwrap(), "PAGE 0..10");
        let filtered = filtered(&fake, &view, 40);
        view.set_filter(Some(filtered));
        assert_eq!(view.rows_in_view(), 40);
        fake.answer(
            "SELECT min(",
            Ok(result(vec![
                ("lo", Arc::new(Int64Array::from(vec![Some(17)])) as ArrayRef),
                ("hi", Arc::new(Int64Array::from(vec![Some(93)])) as ArrayRef),
            ])),
        );
        let page = cx.update(|cx| view.load_page(10..20, cx).1);
        block_on(page).unwrap();
        let sent = fake.sent();
        assert_eq!(
            sent[sent.len() - 2],
            format!(
                "SELECT min({ROW}) AS lo, max({ROW}) AS hi FROM view.v0 WHERE rowid >= 10 AND rowid < 20"
            )
        );
        assert_eq!(
            sent[sent.len() - 1],
            format!(
                "SELECT * EXCLUDE (__seiza_at, {ROW}) FROM (SELECT i.__seiza_at, s.* FROM (SELECT {ROW}, rowid AS __seiza_at \
                 FROM view.v0 WHERE rowid >= 10 AND rowid < 20) i JOIN (NUMBERED 17..94) s ON s.{ROW} = i.{ROW}) ORDER BY __seiza_at"
            )
        );
        // An empty slice reads no row of the source.
        fake.answer(
            "SELECT min(",
            Ok(result(vec![
                (
                    "lo",
                    Arc::new(Int64Array::from(vec![None::<i64>])) as ArrayRef,
                ),
                (
                    "hi",
                    Arc::new(Int64Array::from(vec![None::<i64>])) as ArrayRef,
                ),
            ])),
        );
        let page = cx.update(|cx| view.load_page(40..50, cx).1);
        block_on(page).unwrap();
        assert!(fake.sent().last().unwrap().contains("(NUMBERED 0..0)"));
        // Taking the filter off drops its index.
        view.set_filter(None);
        assert_eq!(fake.sent().last().unwrap(), "DROP TABLE IF EXISTS view.v0");
        assert_eq!(view.rows_in_view(), 100);
    }

    #[gpui_kit::test]
    fn a_range_of_rows_is_read_as_a_page_addresses_them(cx: &mut TestAppContext) {
        use super::RangeRows;
        use seiza_tall_table::{Sort, SortDirection};

        let ready = |range: Result<RangeRows, super::Unreadable>| match range {
            Ok(RangeRows::Ready(sql)) => sql,
            _ => panic!("not a relation to read at once"),
        };
        let fake = Fake::default();
        let mut view = view(&fake);
        // No filter: the source's rows by number.
        assert_eq!(ready(view.range_rows(10..20)), "NUMBERED 10..20");
        // The whole view: the source in its order.
        assert_eq!(view.whole_sql().as_deref(), Ok("NUMBERED"));
        // A filter's: its slice's bounds, then the rows its `CASE` keeps
        // between them, no join.
        let filtered = filtered(&fake, &view, 40);
        view.set_filter(Some(filtered));
        // The whole view: every row the `CASE` keeps, no join, no order.
        assert_eq!(view.whole_sql().as_deref(), Ok(KEPT));
        let Ok(RangeRows::Filtered(range)) = view.range_rows(10..20) else {
            panic!("a filter's range reads its bounds first");
        };
        assert_eq!(
            range.slice_sql(),
            format!(
                "SELECT min({ROW}) AS lo, max({ROW}) AS hi FROM view.v0 WHERE rowid >= 10 AND rowid < 20"
            )
        );
        let bounds = result(vec![
            ("lo", Arc::new(Int64Array::from(vec![Some(17)])) as ArrayRef),
            ("hi", Arc::new(Int64Array::from(vec![Some(93)])) as ArrayRef),
        ]);
        assert_eq!(
            range.rows_sql(&bounds),
            KEPT.replace("(NUMBERED)", "(NUMBERED 17..94)")
        );
        // An empty slice reads no row of the source.
        let empty = result(vec![
            (
                "lo",
                Arc::new(Int64Array::from(vec![None::<i64>])) as ArrayRef,
            ),
            (
                "hi",
                Arc::new(Int64Array::from(vec![None::<i64>])) as ArrayRef,
            ),
        ]);
        assert!(range.rows_sql(&empty).contains("(NUMBERED 0..0)"));
        // A sort's copy: nothing while it builds, then by `rowid`.
        fake.hold.borrow_mut().push("CREATE TABLE");
        cx.update(|cx| view.sort(&[Sort::new(1, SortDirection::Descending)], cx))
            .unwrap();
        cx.run_until_parked();
        assert!(matches!(
            view.range_rows(0..5),
            Err(super::Unreadable::Sorting)
        ));
        assert_eq!(view.whole_sql(), Err(super::Unreadable::Sorting));
        fake.release("CREATE TABLE", count(40));
        cx.run_until_parked();
        assert_eq!(
            ready(view.range_rows(0..5)),
            "SELECT * FROM view.v1 WHERE rowid >= 0 AND rowid < 5"
        );
        assert_eq!(view.whole_sql().as_deref(), Ok("SELECT * FROM view.v1"));
        // Each read gives the same SQL as the forms built apart.
        assert_eq!(
            ready(Ok(RangeRows::table("view.v1", 0..5))),
            ready(view.range_rows(0..5))
        );
        // A copy that failed: nothing, until the sort is cleared.
        cx.update(|cx| view.sort(&[Sort::new(0, SortDirection::Ascending)], cx))
            .unwrap();
        cx.run_until_parked();
        fake.release("CREATE TABLE", count(39));
        cx.run_until_parked();
        assert!(!view.sorting());
        assert!(matches!(
            view.range_rows(0..5),
            Err(super::Unreadable::Sorting)
        ));
    }

    /// A source that reads by rows: a filter's page asks its slice's row
    /// numbers and reads those rows alone, joined to the slice for their
    /// places; a range of rows the same, with no join; a slice past
    /// [`super::LISTED_MOST`] by its bounds, as on any source.
    #[gpui_kit::test]
    fn a_source_that_reads_by_rows_reads_a_slice_by_its_rows(cx: &mut TestAppContext) {
        use super::{LISTED_MOST, RangeRows};

        let fake = Fake::default();
        let mut view = ViewRows::new(
            fake.clone(),
            Source {
                rows: 100_000,
                busy: false,
                refuse: None,
                by_rows: true,
                again: 0,
                made: 0,
            },
            vec!["name".into(), "mass".into()],
            settings(),
        );
        // No filter: the source's own page, as any.
        fake.answer("PAGE", Ok(ints("name", vec![Some(1)])));
        let page = cx.update(|cx| view.load_page(0..10, cx).1);
        block_on(page).unwrap();
        assert_eq!(fake.sent().last().unwrap(), "PAGE 0..10");
        let filtered = filtered(&fake, &view, 40);
        view.set_filter(Some(filtered));
        let numbers = || ints(ROW, vec![Some(17), Some(40), Some(93)]);
        fake.answer("SELECT __seiza_row FROM", Ok(numbers()));
        let page = cx.update(|cx| view.load_page(10..20, cx).1);
        block_on(page).unwrap();
        let sent = fake.sent();
        assert_eq!(
            sent[sent.len() - 2],
            format!("SELECT {ROW} FROM view.v0 WHERE rowid >= 10 AND rowid < 20 ORDER BY rowid")
        );
        assert_eq!(
            sent[sent.len() - 1],
            format!(
                "SELECT * EXCLUDE (__seiza_at, {ROW}) FROM (SELECT i.__seiza_at, s.* FROM (SELECT {ROW}, rowid AS __seiza_at \
                 FROM view.v0 WHERE rowid >= 10 AND rowid < 20) i JOIN (LISTED 17,40,93) s ON s.{ROW} = i.{ROW}) ORDER BY __seiza_at"
            )
        );
        // An empty slice lists no row.
        fake.answer("SELECT __seiza_row FROM", Ok(ints(ROW, vec![])));
        let page = cx.update(|cx| view.load_page(40..50, cx).1);
        block_on(page).unwrap();
        assert!(fake.sent().last().unwrap().contains("(LISTED )"));
        // A range: its rows' numbers, then those rows, no join, no `CASE`.
        let Ok(RangeRows::Filtered(range)) = view.range_rows(10..20) else {
            panic!("a filter's range reads its slice first");
        };
        assert_eq!(
            range.slice_sql(),
            format!("SELECT {ROW} FROM view.v0 WHERE rowid >= 10 AND rowid < 20 ORDER BY rowid")
        );
        assert_eq!(range.rows_sql(&numbers()), "LISTED 17,40,93");
        // Past the list's most, by the slice's bounds, as on any source.
        let Ok(RangeRows::Filtered(range)) = view.range_rows(0..LISTED_MOST + 1) else {
            panic!("a filter's range reads its slice first");
        };
        assert!(range.slice_sql().starts_with("SELECT min("));
        fake.answer(
            "SELECT min(",
            Ok(result(vec![
                ("lo", Arc::new(Int64Array::from(vec![Some(0)])) as ArrayRef),
                ("hi", Arc::new(Int64Array::from(vec![Some(9)])) as ArrayRef),
            ])),
        );
        let page = cx.update(|cx| view.load_page(0..LISTED_MOST + 1, cx).1);
        block_on(page).unwrap();
        assert!(fake.sent().last().unwrap().contains("(NUMBERED 0..10)"));
    }

    #[test]
    fn a_parquet_files_rows_are_listed_by_file_row_number() {
        let file = super::ParquetFile::new("it's.parquet");
        assert_eq!(
            file.listed_sql(&[3, 70_000]),
            format!(
                "SELECT file_row_number AS {ROW}, * EXCLUDE (file_row_number) \
                 FROM read_parquet('it''s.parquet', file_row_number = true) WHERE file_row_number IN (3, 70000)"
            )
        );
        // None listed: no row.
        assert_eq!(file.listed_sql(&[]), file.numbered_sql(Some(0..0)));
        // Not read by rows unless a host says so.
        assert!(!file.reads_by_rows());
    }

    #[gpui_kit::test]
    fn a_page_cancelled_before_its_read_sends_nothing(cx: &mut TestAppContext) {
        let fake = Fake::default();
        fake.hold.borrow_mut().push("SELECT min(");
        let mut view = view(&fake);
        let filtered = filtered(&fake, &view, 40);
        view.set_filter(Some(filtered));
        let (id, page) = cx.update(|cx| view.load_page(0..10, cx));
        let mut page = Box::pin(page);
        assert!(futures::FutureExt::now_or_never(&mut page).is_none());
        cx.update(|cx| view.cancel(id, cx));
        assert_eq!(block_on(page).unwrap_err(), PageError::Cancelled);
        // Its bounds' query was cancelled, and its rows never asked.
        assert_eq!(fake.cancelled.borrow().len(), 1);
        assert!(!fake.sent().last().unwrap().contains("JOIN"));
    }

    #[gpui_kit::test]
    fn a_dropped_reads_query_is_canceled_and_a_kept_drop_isnt(cx: &mut TestAppContext) {
        let fake = Fake::default();
        fake.hold.borrow_mut().push("SELECT min(");
        let mut view = view(&fake);
        let filtered = filtered(&fake, &view, 40);
        view.set_filter(Some(filtered));
        // A page read given up by dropping it, never by `cancel`: its
        // bounds' query, sent and held, is canceled with it.
        let (_, page) = cx.update(|cx| view.load_page(0..10, cx));
        let mut page = Box::pin(page);
        assert!(futures::FutureExt::now_or_never(&mut page).is_none());
        let bounds = fake.held.borrow()[0].0;
        drop(page);
        assert_eq!(*fake.cancelled.borrow(), [bounds]);
        assert!(fake.held.borrow().is_empty());
        // The filter cleared: its index's drop is sent and dropped at once,
        // kept, so it runs.
        view.set_filter(None);
        assert_eq!(fake.sent().last().unwrap(), "DROP TABLE IF EXISTS view.v0");
        assert_eq!(*fake.cancelled.borrow(), [bounds]);
    }

    /// A nested column's text, as a host writes it (`crate::nested`).
    const TEXTS: &str = "REPLACE (left(CAST(\"tags\" AS VARCHAR), 10001) AS \"tags\")";

    #[gpui_kit::test]
    fn every_page_reads_its_columns_through_the_hosts_texts(cx: &mut TestAppContext) {
        use seiza_tall_table::{Sort, SortDirection};

        let fake = Fake::default();
        let mut view = view(&fake);
        view.set_texts(Some(TEXTS.into()));
        assert_eq!(view.texts(), Some(TEXTS));
        // The source's page, under a projection that keeps its order.
        fake.answer("SELECT *", Ok(ints("name", vec![Some(1)])));
        block_on(cx.update(|cx| view.load_page(0..10, cx).1)).unwrap();
        assert_eq!(
            fake.sent().last().unwrap(),
            &format!("SELECT * {TEXTS} FROM (PAGE 0..10)")
        );
        // A row read outside the table, the same.
        block_on(view.read(3..4)).unwrap();
        assert_eq!(
            fake.sent().last().unwrap(),
            &format!("SELECT * {TEXTS} FROM (PAGE 3..4)")
        );
        // A filter's slice of the source.
        let filtered = filtered(&fake, &view, 40);
        view.set_filter(Some(filtered));
        fake.answer(
            "SELECT min(",
            Ok(result(vec![
                ("lo", Arc::new(Int64Array::from(vec![Some(17)])) as ArrayRef),
                ("hi", Arc::new(Int64Array::from(vec![Some(93)])) as ArrayRef),
            ])),
        );
        block_on(cx.update(|cx| view.load_page(10..20, cx).1)).unwrap();
        assert_eq!(
            fake.sent().last().unwrap(),
            &format!(
                "SELECT * EXCLUDE (__seiza_at, {ROW}) {TEXTS} FROM (SELECT i.__seiza_at, s.* FROM (SELECT {ROW}, rowid AS __seiza_at \
                 FROM view.v0 WHERE rowid >= 10 AND rowid < 20) i JOIN (NUMBERED 17..94) s ON s.{ROW} = i.{ROW}) ORDER BY __seiza_at"
            )
        );
        // A sort's copy: built of the values themselves, its pages their text.
        fake.answer("CREATE TABLE", count(40));
        cx.update(|cx| view.sort(&[Sort::new(1, SortDirection::Descending)], cx))
            .unwrap();
        cx.run_until_parked();
        assert!(fake.sent().iter().any(|sql| {
            sql.starts_with("CREATE TABLE view.v1 AS SELECT * FROM (") && !sql.contains("REPLACE")
        }));
        block_on(cx.update(|cx| view.load_page(0..10, cx).1)).unwrap();
        assert_eq!(
            fake.sent().last().unwrap(),
            &format!(
                "SELECT * EXCLUDE ({ROW}) {TEXTS} FROM view.v1 WHERE rowid >= 0 AND rowid < 10 ORDER BY rowid"
            )
        );
        // What a range of rows is read as for a whole query: the values.
        assert_eq!(view.whole_sql().as_deref(), Ok("SELECT * FROM view.v1"));
        // None: the pages as the source writes them.
        view.set_order(None);
        view.set_filter(None);
        view.set_texts(None);
        block_on(cx.update(|cx| view.load_page(0..10, cx).1)).unwrap();
        assert_eq!(fake.sent().last().unwrap(), "PAGE 0..10");
    }

    #[test]
    fn a_source_with_no_rows_to_read_reads_no_texts() {
        assert_eq!(
            super::with_texts(super::NO_ROWS.into(), " REPLACE (x AS y)"),
            super::NO_ROWS
        );
        assert_eq!(super::with_texts("PAGE 0..10".into(), ""), "PAGE 0..10");
    }

    #[gpui_kit::test]
    fn a_sort_is_a_copy_its_pages_wait_for(cx: &mut TestAppContext) {
        use seiza_tall_table::{Sort, SortDirection};

        let fake = Fake::default();
        let mut view = view(&fake);
        let filtered = filtered(&fake, &view, 40);
        fake.hold.borrow_mut().push("CREATE TABLE");
        view.set_filter(Some(filtered));
        let heard = Rc::new(RefCell::new(Vec::new()));
        let hearing = heard.clone();
        view.on_order(move |event, _: &mut App| hearing.borrow_mut().push(event.clone()));
        cx.update(|cx| view.sort(&[Sort::new(1, SortDirection::Descending)], cx))
            .unwrap();
        cx.run_until_parked();
        assert!(view.sorting());
        let create = fake.held.borrow()[0].1.clone();
        assert_eq!(
            create,
            format!(
                "CREATE TABLE view.v1 AS SELECT * FROM ({KEPT}) ORDER BY \"mass\" DESC NULLS LAST, {ROW}"
            )
        );
        // A page waits for the copy.
        let page = cx.update(|cx| view.load_page(0..10, cx).1);
        let mut page = Box::pin(page);
        assert!(futures::FutureExt::now_or_never(&mut page).is_none());
        fake.release("CREATE TABLE", count(40));
        cx.run_until_parked();
        assert!(!view.sorting());
        assert_eq!(*heard.borrow(), [super::OrderEvent::Ready { rows: 40 }]);
        fake.answer("SELECT * EXCLUDE", Ok(ints("name", vec![Some(1)])));
        block_on(page).unwrap();
        assert_eq!(
            fake.sent().last().unwrap(),
            &format!(
                "SELECT * EXCLUDE ({ROW}) FROM view.v1 WHERE rowid >= 0 AND rowid < 10 ORDER BY rowid"
            )
        );
        // Another sort while one builds cancels it; its copy is dropped.
        cx.update(|cx| view.sort(&[Sort::new(0, SortDirection::Ascending)], cx))
            .unwrap();
        cx.run_until_parked();
        assert!(
            fake.sent()
                .contains(&"DROP TABLE IF EXISTS view.v1".to_owned())
        );
        cx.update(|cx| view.sort(&[Sort::new(1, SortDirection::Ascending)], cx))
            .unwrap();
        cx.run_until_parked();
        assert_eq!(fake.cancelled.borrow().len(), 1);
        assert!(
            fake.sent()
                .contains(&"DROP TABLE IF EXISTS view.v2".to_owned())
        );
        // A short copy fails its pages, and is said.
        fake.release("CREATE TABLE", count(39));
        cx.run_until_parked();
        assert!(
            matches!(heard.borrow().last(), Some(super::OrderEvent::Failed { message }) if message.contains("39 of the 40"))
        );
        let page = cx.update(|cx| view.load_page(0..10, cx).1);
        assert!(matches!(block_on(page), Err(PageError::Failed { .. })));
        // A failed copy holds nothing a host counts.
        assert_eq!(view.built().copy, None);
        // None goes back to the filter's index.
        cx.update(|cx| view.sort(&[], cx)).unwrap();
        assert!(!view.sorting());
        // Refused: two keys, a source that says so, a busy one.
        let two = [
            Sort::new(0, SortDirection::Ascending),
            Sort::new(1, SortDirection::Ascending),
        ];
        assert!(cx.update(|cx| view.sort(&two, cx)).is_err());
        let mut refusing = ViewRows::new(
            fake.clone(),
            Source {
                rows: 1,
                busy: false,
                refuse: Some("too large"),
                by_rows: false,
                again: 0,
                made: 0,
            },
            vec!["a".into()],
            settings(),
        );
        let refused = cx
            .update(|cx| refusing.sort(&[Sort::new(0, SortDirection::Ascending)], cx))
            .unwrap_err();
        assert_eq!(refused.message, "too large");
    }

    #[gpui_kit::test]
    fn a_sort_waits_for_its_hosts_turn(cx: &mut TestAppContext) {
        use seiza_tall_table::{Sort, SortDirection};

        let fake = Fake::default();
        fake.hold.borrow_mut().push("CREATE TABLE");
        let mut view = view(&fake);
        let asked = Rc::new(RefCell::new(Vec::<super::SortAsked>::new()));
        let asking = asked.clone();
        view.on_turn(move |sort, _: &mut App| asking.borrow_mut().push(sort));
        let heard = Rc::new(RefCell::new(Vec::new()));
        let hearing = heard.clone();
        view.on_order(move |event, _: &mut App| hearing.borrow_mut().push(event.clone()));
        let creates = |fake: &Fake| {
            fake.sent()
                .iter()
                .filter(|sql| sql.starts_with("CREATE TABLE"))
                .count()
        };
        cx.update(|cx| view.sort(&[Sort::new(1, SortDirection::Ascending)], cx))
            .unwrap();
        cx.run_until_parked();
        // Told, and waiting: no CREATE yet.
        assert_eq!(asked.borrow().len(), 1);
        let first = asked.borrow()[0].clone();
        assert_eq!((first.column, first.rows), (1, 100));
        assert!(first.turn.is_waiting() && view.sorting());
        assert_eq!(creates(&fake), 0);
        // Given: it builds; its turn ends once built.
        first.turn.give();
        cx.run_until_parked();
        assert_eq!(creates(&fake), 1);
        assert!(!first.turn.is_ended());
        fake.release("CREATE TABLE", count(100));
        cx.run_until_parked();
        assert!(first.turn.is_ended());
        assert_eq!(view.built().copy, Some("view.v0"));
        assert_eq!(*heard.borrow(), [super::OrderEvent::Ready { rows: 100 }]);
        // Replaced or cleared while it waits: its turn ends, nothing sent.
        cx.update(|cx| view.sort(&[Sort::new(0, SortDirection::Ascending)], cx))
            .unwrap();
        cx.update(|cx| view.sort(&[Sort::new(0, SortDirection::Descending)], cx))
            .unwrap();
        cx.run_until_parked();
        // The replaced one ended before it was told: only the second is.
        assert_eq!(asked.borrow().len(), 2);
        let second = asked.borrow()[1].clone();
        cx.update(|cx| view.sort(&[], cx)).unwrap();
        assert!(second.turn.is_ended());
        second.turn.give();
        cx.run_until_parked();
        assert_eq!(creates(&fake), 1);
        assert!(!view.sorting());
        // A turn the host ends while it's still asked fails the sort.
        cx.update(|cx| view.sort(&[Sort::new(1, SortDirection::Descending)], cx))
            .unwrap();
        cx.run_until_parked();
        asked.borrow().last().unwrap().turn.end();
        cx.run_until_parked();
        assert!(
            matches!(heard.borrow().last(), Some(super::OrderEvent::Failed { message }) if message.contains("Stopped"))
        );
        assert_eq!(creates(&fake), 1);
        // One the host refuses fails with its reason, sending nothing.
        cx.update(|cx| view.sort(&[Sort::new(0, SortDirection::Descending)], cx))
            .unwrap();
        cx.run_until_parked();
        let refused = asked.borrow().last().unwrap().turn.clone();
        refused.refuse("it needs more than is free");
        assert!(refused.is_ended());
        cx.run_until_parked();
        assert_eq!(
            heard.borrow().last(),
            Some(&super::OrderEvent::Failed {
                message: "it needs more than is free".into()
            })
        );
        assert_eq!(creates(&fake), 1);
        // A turn given is no longer refused.
        let given = super::Turn::new();
        given.give();
        given.refuse("too late");
        assert!(!given.is_ended() && given.refusal().is_none());
    }

    /// The rows a copy will hold, read while it waits: the source's by
    /// number, a filter's by its index's slice and never its condition,
    /// and under the source's name as it is then.
    #[gpui_kit::test]
    fn a_waiting_sorts_rows_are_read_before_they_are_copied(cx: &mut TestAppContext) {
        use seiza_tall_table::{Sort, SortDirection};

        let read = |sort: &super::SortAsked| block_on(sort.uncopied.rows(10..20));
        let fake = Fake::default();
        let mut view = view(&fake);
        let asked = Rc::new(RefCell::new(Vec::<super::SortAsked>::new()));
        let asking = asked.clone();
        view.on_turn(move |sort, _: &mut App| asking.borrow_mut().push(sort));
        let by_mass = [Sort::new(1, SortDirection::Ascending)];
        cx.update(|cx| view.sort(&by_mass, cx)).unwrap();
        cx.run_until_parked();
        let sort = asked.borrow()[0].clone();
        let rows = read(&sort).unwrap();
        assert!(rows.contains("(NUMBERED 10..20)"), "{rows}");
        // Registered again meanwhile: under its new name.
        view.query_mut().again = 1;
        let rows = read(&sort).unwrap();
        assert!(rows.contains("(NUMBERED-r1 10..20)"), "{rows}");
        // No view reads the copy any more: none.
        cx.update(|cx| view.sort(&[], cx)).unwrap();
        assert_eq!(read(&sort), None);
        // Sorted by another column, the same rows.
        cx.update(|cx| view.sort(&[Sort::new(0, SortDirection::Descending)], cx))
            .unwrap();
        cx.run_until_parked();
        assert_eq!(asked.borrow().last().unwrap().of, sort.of);
        cx.update(|cx| view.sort(&[], cx)).unwrap();
        let every = sort.of;
        // A filter's: its slice's bounds, then its rows between them, with
        // nothing of its condition.
        let filtered = filtered(&fake, &view, 40);
        view.set_filter(Some(filtered));
        cx.update(|cx| view.sort(&by_mass, cx)).unwrap();
        cx.run_until_parked();
        let sort = asked.borrow().last().unwrap().clone();
        let bounds = |at| Arc::new(Int64Array::from(vec![Some(at)])) as ArrayRef;
        fake.answer(
            "SELECT min(",
            Ok(result(vec![("lo", bounds(17)), ("hi", bounds(93))])),
        );
        let rows = read(&sort).unwrap();
        assert!(rows.contains("JOIN (NUMBERED-r1 17..94)"), "{rows}");
        assert!(!rows.contains("mass"), "{rows}");
        assert_ne!(sort.of, every, "a filter's rows are others");
    }

    /// A copy two views read, waiting for its turn: the view that asked
    /// for it closed, the other's source registered again. The copy is
    /// written from the view still reading it, under the new name.
    #[gpui_kit::test]
    fn a_shared_copy_writes_from_a_view_still_reading_it(cx: &mut TestAppContext) {
        use seiza_tall_table::{Sort, SortDirection};

        let fake = Fake::default();
        let copies = super::Copies::default();
        let asked = Rc::new(RefCell::new(Vec::<super::SortAsked>::new()));
        let mut views: Vec<ViewRows<Source, Fake>> = (0..2)
            .map(|n| {
                let mut view = view(&fake);
                view.settings.prefix = format!("w{n}_");
                view.share_copies(copies.clone());
                let asking = asked.clone();
                view.on_turn(move |sort, _: &mut App| asking.borrow_mut().push(sort));
                view
            })
            .collect();
        let by_mass = [Sort::new(1, SortDirection::Descending)];
        for view in &mut views {
            cx.update(|cx| view.sort(&by_mass, cx)).unwrap();
        }
        cx.run_until_parked();
        assert_eq!(asked.borrow().len(), 1, "one copy, asked once");
        let mut first = views.remove(0);
        first.close();
        drop(first);
        views[0].query_mut().again = 1;
        fake.answer("CREATE TABLE", count(100));
        asked.borrow()[0].turn.give();
        cx.run_until_parked();
        let create = fake
            .sent()
            .into_iter()
            .find(|sql| sql.starts_with("CREATE TABLE"))
            .unwrap();
        assert!(create.contains("(NUMBERED-r1)"), "{create}");
        assert!(views[0].sorting() || views[0].built().copy.is_some());
    }

    #[gpui_kit::test]
    fn views_sorted_the_same_read_one_copy(cx: &mut TestAppContext) {
        use seiza_tall_table::{Sort, SortDirection};

        let fake = Fake::default();
        fake.hold.borrow_mut().push("CREATE TABLE");
        let copies = super::Copies::default();
        let heard = Rc::new(RefCell::new(Vec::new()));
        let mut views: Vec<ViewRows<Source, Fake>> = (0..3)
            .map(|n| {
                let mut view = view(&fake);
                view.settings.prefix = format!("w{n}_");
                view.share_copies(copies.clone());
                let hearing = heard.clone();
                view.on_order(move |event, _: &mut App| {
                    hearing.borrow_mut().push((n, event.clone()));
                });
                view
            })
            .collect();
        let asked = Rc::new(RefCell::new(Vec::<super::SortAsked>::new()));
        for view in &mut views {
            let asking = asked.clone();
            view.on_turn(move |sort, _: &mut App| asking.borrow_mut().push(sort));
        }
        let creates = |fake: &Fake| {
            fake.sent()
                .iter()
                .filter(|sql| sql.starts_with("CREATE TABLE"))
                .count()
        };
        let drops = |fake: &Fake| {
            fake.sent()
                .iter()
                .filter(|sql| sql.starts_with("DROP TABLE"))
                .count()
        };
        let by_mass = [Sort::new(1, SortDirection::Descending)];
        cx.update(|cx| views[0].sort(&by_mass, cx)).unwrap();
        cx.run_until_parked();
        assert_eq!(asked.borrow().len(), 1);
        assert_eq!(asked.borrow()[0].table, "view.w0_v0");
        // The same rows sorted the same while it waits its turn: read, not
        // asked again.
        cx.update(|cx| views[1].sort(&by_mass, cx)).unwrap();
        cx.run_until_parked();
        assert_eq!(asked.borrow().len(), 1);
        assert_eq!(views[1].copy_table(), Some("view.w0_v0"));
        assert!(views[1].sorting());
        // The first view sorted otherwise: the copy waits on, for the
        // second; the other sort is asked of its own.
        cx.update(|cx| views[0].sort(&[Sort::new(0, SortDirection::Ascending)], cx))
            .unwrap();
        cx.run_until_parked();
        let shared = asked.borrow()[0].clone();
        assert!(shared.turn.is_waiting());
        assert_eq!(asked.borrow().len(), 2);
        asked.borrow()[1].turn.end();
        // Given its turn, it's built once, and its reader told.
        shared.turn.give();
        cx.run_until_parked();
        assert_eq!(creates(&fake), 1);
        // A third view joining while it builds.
        cx.update(|cx| views[2].sort(&by_mass, cx)).unwrap();
        // The second view leaving while it builds: not cancelled, the
        // third reads it.
        cx.update(|cx| views[1].sort(&[], cx)).unwrap();
        cx.run_until_parked();
        assert!(fake.cancelled.borrow().is_empty());
        fake.release("CREATE TABLE", count(100));
        cx.run_until_parked();
        assert!(shared.turn.is_ended());
        assert_eq!(views[2].built().copy, Some("view.w0_v0"));
        let ready: Vec<usize> = heard
            .borrow()
            .iter()
            .filter(|(_, event)| *event == super::OrderEvent::Ready { rows: 100 })
            .map(|(n, _)| *n)
            .collect();
        assert_eq!(ready, [2]);
        // Built, a duplicate's sort reads it at once: nothing sent.
        let sent = fake.sent().len();
        cx.update(|cx| views[1].sort(&by_mass, cx)).unwrap();
        cx.run_until_parked();
        assert_eq!(fake.sent().len(), sent);
        assert_eq!(views[1].built().copy, Some("view.w0_v0"));
        assert_eq!(
            heard.borrow().last(),
            Some(&(1, super::OrderEvent::Ready { rows: 100 }))
        );
        // Dropped with the last view reading it, not before.
        let before = drops(&fake);
        views[2].close();
        assert_eq!(drops(&fake), before);
        cx.update(|cx| views[1].sort(&[], cx)).unwrap();
        assert_eq!(drops(&fake), before + 1);
        assert_eq!(
            fake.sent().last().unwrap(),
            "DROP TABLE IF EXISTS view.w0_v0"
        );
        // Other rows (a filter) aren't the same copy.
        fake.hold.borrow_mut().clear();
        let filtered = filtered(&fake, &views[2], 40);
        fake.hold.borrow_mut().push("CREATE TABLE");
        views[2].set_filter(Some(filtered));
        cx.update(|cx| views[0].sort(&by_mass, cx)).unwrap();
        cx.update(|cx| views[2].sort(&by_mass, cx)).unwrap();
        cx.run_until_parked();
        assert_ne!(views[0].copy_table(), views[2].copy_table());
        // A copy that failed isn't read again: the next builds its own.
        let failing = asked.borrow().last().unwrap().clone();
        failing.turn.refuse("no room");
        cx.run_until_parked();
        cx.update(|cx| views[1].sort(&by_mass, cx)).unwrap();
        cx.run_until_parked();
        assert_ne!(views[1].copy_table(), Some(failing.table.as_str()));
    }

    #[gpui_kit::test]
    fn a_prepared_copy_is_shared_and_goes_with_its_last_holder(cx: &mut TestAppContext) {
        use seiza_tall_table::{Sort, SortDirection};

        let fake = Fake::default();
        fake.hold.borrow_mut().push("CREATE TABLE");
        let copies = super::Copies::default();
        let asked = Rc::new(RefCell::new(Vec::<super::SortAsked>::new()));
        let (mut first, mut second) = (view(&fake), view(&fake));
        for view in [&mut first, &mut second] {
            view.share_copies(copies.clone());
            let asking = asked.clone();
            view.on_turn(move |sort, _: &mut App| asking.borrow_mut().push(sort));
        }
        let by_mass = Sort::new(1, SortDirection::Descending);
        let one = cx.update(|cx| first.prepare_sort(by_mass, cx)).unwrap();
        cx.run_until_parked();
        // A second view asking the same order holds the same copy: no turn
        // of its own, nothing sent.
        let sent = fake.sent().len();
        let two = cx.update(|cx| second.prepare_sort(by_mass, cx)).unwrap();
        cx.run_until_parked();
        assert_eq!(two.table(), one.table());
        assert_eq!(asked.borrow().len(), 1);
        assert_eq!(fake.sent().len(), sent);
        asked.borrow()[0].turn.give();
        cx.run_until_parked();
        fake.release("CREATE TABLE", count(100));
        cx.run_until_parked();
        let table = one.table().to_owned();
        // Given up by one, it stays for the other; by both, it's dropped.
        drop(one);
        assert!(!fake.sent().iter().any(|sql| sql.starts_with("DROP")));
        assert!(second.sort_ready(&[by_mass]));
        drop(two);
        assert!(
            fake.sent()
                .iter()
                .any(|sql| sql.starts_with("DROP") && sql.contains(&table)),
            "{:?}",
            fake.sent()
        );
        assert!(!second.sort_ready(&[by_mass]));
    }

    /// A copy that stored fewer rows than are in view is no copy of them,
    /// whatever the cause: dropped, and said in figures alone.
    #[gpui_kit::test]
    fn a_short_copy_is_refused_and_dropped(cx: &mut TestAppContext) {
        use seiza_tall_table::{Sort, SortDirection};

        let fake = Fake::default();
        let mut view = view(&fake);
        view.share_copies(super::Copies::default());
        fake.answer("CREATE TABLE", count(93));
        let prepared = cx
            .update(|cx| view.prepare_sort(Sort::new(1, SortDirection::Ascending), cx))
            .unwrap();
        cx.run_until_parked();
        assert_eq!(
            cx.foreground_executor().block_on(prepared.ready()),
            Err("DuckDB stored 93 of the 100 rows".into())
        );
        assert!(
            fake.sent()
                .iter()
                .any(|sql| sql == "DROP TABLE IF EXISTS view.v0")
        );
    }

    #[gpui_kit::test]
    fn a_copy_prepared_over_a_filter_is_read_once_the_view_has_it(cx: &mut TestAppContext) {
        use seiza_tall_table::{Sort, SortDirection};

        let fake = Fake::default();
        let mut view = view(&fake);
        view.share_copies(super::Copies::default());
        let by_mass = Sort::new(1, SortDirection::Descending);
        let filter = filtered(&fake, &view, 40);
        // Built over the filter's rows before the view takes them: its own
        // rows (every row) aren't sorted so.
        fake.answer("CREATE TABLE", count(40));
        let prepared = cx
            .update(|cx| view.prepare_sort_over(by_mass, Some(&filter), cx))
            .unwrap();
        cx.run_until_parked();
        assert_eq!(cx.foreground_executor().block_on(prepared.ready()), Ok(()));
        let create = fake
            .sent()
            .into_iter()
            .rfind(|sql| sql.starts_with("CREATE"))
            .unwrap();
        assert!(create.contains(KEPT), "{create}");
        assert!(!view.sort_ready(&[by_mass]));
        // Given the filter, the view reads the copy at once.
        view.set_filter(Some(filter));
        assert!(view.sort_ready(&[by_mass]));
        let sent = fake.sent().len();
        cx.update(|cx| view.sort(&[by_mass], cx)).unwrap();
        assert_eq!(fake.sent().len(), sent);
        assert_eq!(view.built().copy, Some(prepared.table()));
    }

    #[gpui_kit::test]
    fn a_sort_prepared_off_the_table_is_read_at_once(cx: &mut TestAppContext) {
        use seiza_tall_table::{Sort, SortDirection};

        let fake = Fake::default();
        fake.hold.borrow_mut().push("CREATE TABLE");
        let mut view = view(&fake);
        view.share_copies(super::Copies::default());
        let asked = Rc::new(RefCell::new(Vec::<super::SortAsked>::new()));
        let asking = asked.clone();
        view.on_turn(move |sort, _: &mut App| asking.borrow_mut().push(sort));
        let by_mass = Sort::new(1, SortDirection::Descending);
        let prepared = cx.update(|cx| view.prepare_sort(by_mass, cx)).unwrap();
        cx.run_until_parked();
        // Asked as a sort is, the view's own order untouched.
        assert_eq!(asked.borrow().len(), 1);
        assert_eq!(view.copy_table(), None);
        assert!(!view.sort_ready(&[by_mass]));
        assert!(view.sort_ready(&[]));
        asked.borrow()[0].turn.give();
        cx.run_until_parked();
        fake.release("CREATE TABLE", count(100));
        cx.run_until_parked();
        let ready = prepared.ready();
        assert_eq!(cx.foreground_executor().block_on(ready), Ok(()));
        assert!(view.sort_ready(&[by_mass]));
        // The table's sort then reads it: nothing sent, and its pages not
        // held.
        let sent = fake.sent().len();
        cx.update(|cx| view.sort(&[by_mass], cx)).unwrap();
        assert_eq!(fake.sent().len(), sent);
        assert!(!view.sorting());
        assert_eq!(view.built().copy, Some(prepared.table()));
        // The view holds it now: given up by the host, it stays.
        let table = prepared.table().to_owned();
        drop(prepared);
        assert_eq!(fake.sent().len(), sent);
        assert_eq!(view.copy_table(), Some(table.as_str()));
        // One given up before it's read is dropped.
        let other = cx
            .update(|cx| view.prepare_sort(Sort::new(0, SortDirection::Ascending), cx))
            .unwrap();
        cx.run_until_parked();
        assert!(asked.borrow()[1].turn.is_waiting());
        drop(other);
        assert!(asked.borrow()[1].turn.is_ended());
    }

    #[gpui_kit::test]
    fn a_build_checkpoints_its_database_before_its_turn_ends(cx: &mut TestAppContext) {
        use seiza_tall_table::{Sort, SortDirection};

        const REFUSED: &str = "TransactionContext Error: Cannot CHECKPOINT: there are other write transactions active";
        let fake = Fake::default();
        fake.hold.borrow_mut().push("CREATE TABLE");
        fake.hold.borrow_mut().push("CHECKPOINT");
        let mut view = view(&fake);
        let asked = Rc::new(RefCell::new(Vec::<super::SortAsked>::new()));
        let asking = asked.clone();
        view.on_turn(move |sort, _: &mut App| asking.borrow_mut().push(sort));
        let heard = Rc::new(RefCell::new(Vec::new()));
        let hearing = heard.clone();
        view.on_order(move |event, _: &mut App| hearing.borrow_mut().push(event.clone()));
        let checkpoints = |fake: &Fake| {
            fake.sent()
                .iter()
                .filter(|sql| *sql == "CHECKPOINT view")
                .count()
        };
        // A sort's copy: its CREATE answers, its rows are ready, then the
        // checkpoint, refused once by a write in flight and sent again, in
        // the foreground as its CREATE was; the turn ends after.
        cx.update(|cx| view.sort(&[Sort::new(1, SortDirection::Ascending)], cx))
            .unwrap();
        cx.run_until_parked();
        let turn = asked.borrow()[0].turn.clone();
        turn.give();
        cx.run_until_parked();
        assert_eq!(checkpoints(&fake), 0, "not before the CREATE answers");
        fake.release("CREATE TABLE", count(100));
        cx.run_until_parked();
        assert_eq!(checkpoints(&fake), 1);
        assert_eq!(
            view.built().copy,
            Some("view.v0"),
            "its rows don't wait for it"
        );
        assert_eq!(*heard.borrow(), [super::OrderEvent::Ready { rows: 100 }]);
        assert!(!turn.is_ended(), "the turn waits for the checkpoint");
        assert!(fake.background.borrow().is_empty());
        fake.release("CHECKPOINT", Err(EngineError::Engine(REFUSED.into())));
        cx.run_until_parked();
        assert_eq!(checkpoints(&fake), 2, "sent again behind the write");
        assert!(!turn.is_ended());
        fake.release("CHECKPOINT", Ok(ints("x", vec![])));
        cx.run_until_parked();
        assert!(turn.is_ended());
        // Re-sorted while it builds: the canceled copy's drop, then the
        // checkpoint, then its turn ends. Any other failure isn't tried again.
        cx.update(|cx| view.sort(&[Sort::new(0, SortDirection::Ascending)], cx))
            .unwrap();
        cx.run_until_parked();
        let turn = asked.borrow()[1].turn.clone();
        turn.give();
        cx.run_until_parked();
        cx.update(|cx| view.sort(&[Sort::new(0, SortDirection::Descending)], cx))
            .unwrap();
        cx.run_until_parked();
        let sent = fake.sent();
        assert_eq!(
            sent[sent.len() - 2..],
            ["DROP TABLE IF EXISTS view.v1", "CHECKPOINT view"]
        );
        assert!(!turn.is_ended());
        fake.release("CHECKPOINT", Err(EngineError::Engine("other".into())));
        cx.run_until_parked();
        assert!(turn.is_ended());
        assert_eq!(checkpoints(&fake), 3);
        // Refused its turn: no CREATE, so no checkpoint.
        asked.borrow()[2].turn.refuse("it needs more than is free");
        cx.run_until_parked();
        assert!(asked.borrow()[2].turn.is_ended());
        assert_eq!(checkpoints(&fake), 3);
        // A filter's index, in the background lane: answered as soon as
        // its CREATE is, and its turn ends once the host finishes it, after
        // the checkpoint, in the same lane.
        fake.hold.borrow_mut().clear();
        let turn = super::Turn::new();
        let job = view
            .filter_job("mass > 1".into())
            .unwrap()
            .in_background()
            .after(turn.clone());
        fake.answer("CREATE TABLE", count(40));
        turn.give();
        let (built, settle) = block_on(job.answer());
        assert_eq!(built.unwrap().unwrap().rows(), 40);
        assert!(
            fake.sent()
                .last()
                .unwrap()
                .starts_with("CREATE TABLE view.v3")
        );
        assert!(!turn.is_ended());
        block_on(settle.finish());
        assert_eq!(fake.sent().last().unwrap(), "CHECKPOINT view");
        assert_eq!(
            fake.background.borrow().last().map(String::as_str),
            Some("CHECKPOINT view")
        );
        assert!(turn.is_ended());
        // Dropped unfinished, its turn ends with no checkpoint.
        let sent = fake.sent().len();
        let turn = super::Turn::new();
        let job = view
            .filter_job("mass > 1".into())
            .unwrap()
            .after(turn.clone());
        fake.answer("CREATE TABLE", count(40));
        turn.give();
        let (_, settle) = block_on(job.answer());
        drop(settle);
        assert!(turn.is_ended());
        assert_eq!(fake.sent().len(), sent + 1);
    }

    #[gpui_kit::test]
    fn a_checkpoint_that_ends_the_database_says_so_with_its_turn(cx: &mut TestAppContext) {
        use seiza_tall_table::{Sort, SortDirection};

        const RAN_OUT: &str = "IO Error: Checkpoint failed for database \"view\". The database \
             has been invalidated. Original error: could not allocate block of size 256.0 KiB";
        const SINCE: &str = "IO Error: Database \"view\" has been invalidated because \
             checkpointing failed. Restart to recover.";
        let fake = Fake::default();
        fake.hold.borrow_mut().push("CREATE TABLE");
        fake.hold.borrow_mut().push("CHECKPOINT");
        let mut view = view(&fake);
        let asked = Rc::new(RefCell::new(Vec::<super::SortAsked>::new()));
        let asking = asked.clone();
        view.on_turn(move |sort, _: &mut App| asking.borrow_mut().push(sort));
        // A sort's copy: its rows are in, then the database ends under them.
        cx.update(|cx| view.sort(&[Sort::new(1, SortDirection::Ascending)], cx))
            .unwrap();
        cx.run_until_parked();
        let turn = asked.borrow()[0].turn.clone();
        turn.give();
        cx.run_until_parked();
        fake.release("CREATE TABLE", count(100));
        cx.run_until_parked();
        assert_eq!(turn.ended_it(), None);
        fake.release("CHECKPOINT", Err(EngineError::Engine(RAN_OUT.into())));
        cx.run_until_parked();
        assert!(turn.is_ended());
        let ended = |table: &str, why: &str| {
            Some(super::Ended {
                table: table.into(),
                why: why.into(),
            })
        };
        assert_eq!(turn.ended_it(), ended("view.v0", RAN_OUT));
        // An index's, with a turn and without one; found ended already.
        fake.hold.borrow_mut().clear();
        fake.answer("CREATE TABLE", count(40));
        fake.answer("CHECKPOINT", Err(EngineError::Engine(SINCE.into())));
        let turn = super::Turn::new();
        let job = view
            .filter_job("mass > 1".into())
            .unwrap()
            .after(turn.clone());
        turn.give();
        let (built, settle) = block_on(job.answer());
        let table = built.unwrap().unwrap().table().to_owned();
        assert_eq!(turn.ended_it(), None);
        assert_eq!(block_on(settle.finish()), ended(&table, SINCE));
        assert_eq!(turn.ended_it(), ended(&table, SINCE));
        // Any other failure ends nothing.
        fake.answer("CREATE TABLE", count(40));
        fake.answer("CHECKPOINT", Err(EngineError::Engine("other".into())));
        let (built, ended) = block_on(view.filter_job("mass > 2".into()).unwrap().run());
        assert!(built.unwrap().is_some());
        assert_eq!(ended, None);
    }

    #[test]
    fn a_filter_job_waits_for_its_turn_and_ends_it() {
        let fake = Fake::default();
        let view = view(&fake);
        let turn = super::Turn::new();
        let job = view
            .filter_job("mass > 1".into())
            .unwrap()
            .after(turn.clone());
        let mut run = Box::pin(job.run());
        assert!(futures::FutureExt::now_or_never(&mut run).is_none());
        assert!(fake.sent().is_empty(), "nothing sent before its turn");
        fake.answer("CREATE TABLE", count(40));
        turn.give();
        let built = block_on(run).0.unwrap().unwrap();
        assert_eq!(built.rows(), 40);
        assert!(turn.is_ended());
        // Cancelled while it waits: its turn ends, nothing sent.
        let sent = fake.sent().len();
        let turn = super::Turn::new();
        let job = view
            .filter_job("mass > 2".into())
            .unwrap()
            .after(turn.clone());
        let handle = job.handle();
        handle.cancel();
        assert!(turn.is_ended());
        assert_eq!(block_on(job.run()), (Ok(None), None));
        assert_eq!(fake.sent().len(), sent);
        // Dropped before it ever ran: its turn ends all the same.
        let turn = super::Turn::new();
        let job = view
            .filter_job("mass > 3".into())
            .unwrap()
            .after(turn.clone());
        drop(job);
        assert!(turn.is_ended());
        // And dropped part-way, waiting for its turn.
        let turn = super::Turn::new();
        let job = view
            .filter_job("mass > 4".into())
            .unwrap()
            .after(turn.clone());
        let mut run = Box::pin(job.run());
        assert!(futures::FutureExt::now_or_never(&mut run).is_none());
        drop(run);
        assert!(turn.is_ended());
        // Refused by the host: its reason, nothing sent.
        let sent = fake.sent().len();
        let turn = super::Turn::new();
        let job = view
            .filter_job("mass > 5".into())
            .unwrap()
            .after(turn.clone());
        turn.refuse("it needs more than is free");
        assert_eq!(
            block_on(job.run()).0,
            Err("it needs more than is free".into())
        );
        assert_eq!(fake.sent().len(), sent);
    }

    /// A source registered again while a filter's job waits for its turn:
    /// the job reads it under its new name, its condition too where the
    /// condition names the source (`filter_job_over`).
    #[test]
    fn a_filter_job_writes_its_source_at_its_turn() {
        let fake = Fake::default();
        let mut view = view(&fake);
        let turn = super::Turn::new();
        let job = view
            .filter_job("mass > 1".into())
            .unwrap()
            .after(turn.clone());
        let over = super::Turn::new();
        let reading = view
            .filter_job_over(|source: &Source| {
                Ok(format!(
                    "EXISTS (SELECT 1 FROM ({}))",
                    source.numbered_sql(None)
                ))
            })
            .unwrap()
            .after(over.clone());
        view.query_mut().again = 1;
        for (job, turn) in [(job, turn), (reading, over)] {
            fake.answer("CREATE TABLE", count(40));
            turn.give();
            block_on(job.run()).0.unwrap().unwrap();
        }
        let creates: Vec<String> = fake
            .sent()
            .into_iter()
            .filter(|sql| sql.starts_with("CREATE TABLE"))
            .collect();
        assert_eq!(creates.len(), 2);
        for create in &creates {
            assert!(create.contains("(NUMBERED-r1)"), "{create}");
            assert!(!create.contains("(NUMBERED)"), "{create}");
        }
        assert!(creates[1].contains("EXISTS (SELECT 1 FROM (NUMBERED-r1))"));
    }

    /// A source registered again while a sort's copy waits for its turn:
    /// the copy is written from it as it's sent.
    #[gpui_kit::test]
    fn a_sorts_copy_writes_its_source_at_its_turn(cx: &mut TestAppContext) {
        use seiza_tall_table::{Sort, SortDirection};

        let fake = Fake::default();
        let mut view = view(&fake);
        let asked = Rc::new(RefCell::new(Vec::<super::SortAsked>::new()));
        let asking = asked.clone();
        view.on_turn(move |sort, _: &mut App| asking.borrow_mut().push(sort));
        cx.update(|cx| view.sort(&[Sort::new(1, SortDirection::Ascending)], cx))
            .unwrap();
        cx.run_until_parked();
        view.query_mut().again = 1;
        fake.answer("CREATE TABLE", count(100));
        asked.borrow()[0].turn.give();
        cx.run_until_parked();
        let create = fake
            .sent()
            .into_iter()
            .find(|sql| sql.starts_with("CREATE TABLE"))
            .unwrap();
        assert!(create.contains("(NUMBERED-r1)"), "{create}");
        assert!(!create.contains("(NUMBERED)"), "{create}");
    }

    /// A sort prepared off the table, its source registered again before
    /// its turn: the copy is built under the new name and found by it, so
    /// the view sorted by the same key reads it and asks no second copy.
    #[gpui_kit::test]
    fn a_prepared_copy_is_found_under_its_sources_new_name(cx: &mut TestAppContext) {
        use seiza_tall_table::{Sort, SortDirection};

        let fake = Fake::default();
        let mut view = view(&fake);
        let asked = Rc::new(RefCell::new(Vec::<super::SortAsked>::new()));
        let asking = asked.clone();
        view.on_turn(move |sort, _: &mut App| asking.borrow_mut().push(sort));
        let key = Sort::new(1, SortDirection::Descending);
        let prepared = cx.update(|cx| view.prepare_sort(key, cx)).unwrap();
        cx.run_until_parked();
        view.query_mut().again = 1;
        fake.answer("CREATE TABLE", count(100));
        asked.borrow()[0].turn.give();
        cx.run_until_parked();
        assert!(prepared.is_built());
        assert!(view.sort_ready(&[key]), "found under the new name");
        cx.update(|cx| view.sort(&[key], cx)).unwrap();
        cx.run_until_parked();
        assert_eq!(view.built().copy, Some(prepared.table()));
        let creates: Vec<String> = fake
            .sent()
            .into_iter()
            .filter(|sql| sql.starts_with("CREATE TABLE"))
            .collect();
        assert_eq!(creates.len(), 1, "{creates:?}");
        assert!(creates[0].contains("(NUMBERED-r1)"), "{}", creates[0]);
        assert_eq!(asked.borrow().len(), 1, "no second copy asked");
    }

    /// A sorted view whose rows are made again in place (a stored table
    /// made again by a correction, under a new name), then told the same
    /// sort again: its copy of the old rows isn't found, a new one is built
    /// over the new table; and a copy still waiting for its turn as the
    /// rows change fails, sending nothing.
    #[gpui_kit::test]
    fn a_copy_of_rows_made_again_is_never_read_for_the_new(cx: &mut TestAppContext) {
        use seiza_tall_table::{Sort, SortDirection};

        let fake = Fake::default();
        let mut view = view(&fake);
        let asked = Rc::new(RefCell::new(Vec::<super::SortAsked>::new()));
        let asking = asked.clone();
        view.on_turn(move |sort, _: &mut App| asking.borrow_mut().push(sort));
        let heard = Rc::new(RefCell::new(Vec::new()));
        let hearing = heard.clone();
        view.on_order(move |event, _: &mut App| hearing.borrow_mut().push(event.clone()));
        let key = [Sort::new(1, SortDirection::Descending)];
        cx.update(|cx| view.sort(&key, cx)).unwrap();
        cx.run_until_parked();
        fake.answer("CREATE TABLE", count(100));
        asked.borrow()[0].turn.give();
        cx.run_until_parked();
        let old = view.built().copy.unwrap().to_owned();
        {
            let mut source = view.query_mut();
            source.made = 1;
            source.again = 1;
        }
        assert!(!view.sort_ready(&key), "the old rows' copy isn't ready");
        cx.update(|cx| view.sort(&key, cx)).unwrap();
        cx.run_until_parked();
        assert_eq!(asked.borrow().len(), 2, "a new copy asked");
        assert_ne!(view.copy_table(), Some(old.as_str()));
        fake.answer("CREATE TABLE", count(100));
        asked.borrow()[1].turn.give();
        cx.run_until_parked();
        let creates: Vec<String> = fake
            .sent()
            .into_iter()
            .filter(|sql| sql.starts_with("CREATE TABLE"))
            .collect();
        assert_eq!(creates.len(), 2, "{creates:?}");
        assert!(creates[1].contains("(NUMBERED-r1)"), "{}", creates[1]);
        // A copy waiting for its turn as the rows are made again: it fails,
        // nothing sent.
        cx.update(|cx| view.sort(&[Sort::new(0, SortDirection::Ascending)], cx))
            .unwrap();
        cx.run_until_parked();
        view.query_mut().made = 2;
        asked.borrow()[2].turn.give();
        cx.run_until_parked();
        assert_eq!(
            heard.borrow().last(),
            Some(&super::OrderEvent::Failed {
                message: super::OTHER_ROWS.into()
            })
        );
        assert_eq!(
            fake.sent()
                .iter()
                .filter(|sql| sql.starts_with("CREATE TABLE"))
                .count(),
            2
        );
    }

    /// An index whose condition names the source, the source registered
    /// again after it's built: every read of the condition beside the
    /// source writes the new name, never the old. The filter's own text
    /// (`filter_sql`, what a host follows it by) stays as it was built.
    #[gpui_kit::test]
    fn an_index_reads_its_condition_over_its_sources_new_name(cx: &mut TestAppContext) {
        use super::kept_sql;
        use seiza_tall_table::{Sort, SortDirection};

        let fake = Fake::default();
        let mut view = view(&fake);
        fake.answer("CREATE TABLE", count(40));
        let built = block_on(
            view.filter_job_over(|source: &Source| {
                Ok(format!(
                    "EXISTS (SELECT 1 FROM ({}))",
                    source.numbered_sql(None)
                ))
            })
            .unwrap()
            .run(),
        )
        .0
        .unwrap()
        .unwrap();
        view.set_filter(Some(built));
        view.query_mut().again = 1;
        let new = "EXISTS (SELECT 1 FROM (NUMBERED-r1))";
        let fresh = |sql: &str| {
            assert!(sql.contains(new), "{sql}");
            assert!(!sql.contains("(NUMBERED)"), "{sql}");
        };
        // An export's.
        fresh(&view.whole_sql().unwrap());
        // The selection's summary's, of more rows than the index is read for.
        match view.range_rows(0..super::SLICE_MOST + 1).unwrap() {
            super::RangeRows::Filtered(range) => fresh(&range.rows_between(0..10)),
            super::RangeRows::Ready(sql) => panic!("not a filter's range: {sql}"),
        }
        // Find's count reads the index alone.
        assert_eq!(view.kept_index(), Some("view.v0"));
        let counted = view.find_count_sql("x", &[0]).unwrap().unwrap();
        let by_index = format!("{ROW} IN (SELECT {ROW} FROM view.v0)");
        assert!(counted.contains(&kept_sql("NUMBERED-r1", &by_index)));
        // Of more rows than it's read for, the condition.
        view.filter.as_mut().unwrap().rows = super::SLICE_MOST + 1;
        assert_eq!(view.kept_index(), None);
        fresh(&view.find_count_sql("x", &[0]).unwrap().unwrap());
        view.filter.as_mut().unwrap().rows = super::SLICE_MOST;
        assert!(view.kept_index().is_some());
        // Nor on a source that reads by rows, or over other rows.
        view.query_mut().by_rows = true;
        assert_eq!(view.kept_index(), None);
        view.query_mut().by_rows = false;
        view.query_mut().made = 1;
        assert_eq!(view.kept_index(), None);
        view.query_mut().made = 0;
        // A sort's copy of the filter's rows.
        fake.answer("CREATE TABLE", count(40));
        cx.update(|cx| view.sort(&[Sort::new(1, SortDirection::Ascending)], cx))
            .unwrap();
        cx.run_until_parked();
        let create = fake
            .sent()
            .into_iter()
            .filter(|sql| sql.starts_with("CREATE TABLE"))
            .nth(1)
            .unwrap();
        fresh(&create);
        assert_eq!(view.filter_sql(), Some("EXISTS (SELECT 1 FROM (NUMBERED))"));
    }

    /// A range of a view whose condition reads the source again
    /// (`filter_job_over`): its rows by the index's slice, the condition
    /// written nowhere, up to [`super::SLICE_MOST`] rows; past it, and on a
    /// source that reads by rows, the condition, as any other filter's.
    #[test]
    fn a_range_whose_condition_reads_the_source_again_is_read_by_the_index() {
        use super::{LISTED_MOST, RangeRows, SLICE_MOST, kept_sql};

        let again = "EXISTS (SELECT 1 FROM (NUMBERED))";
        let kept = |view: &ViewRows<Source, Fake>, rows: std::ops::Range<u64>| match view
            .range_rows(rows)
        {
            Ok(RangeRows::Filtered(range)) => {
                assert!(range.slice_sql().starts_with("SELECT min("));
                range.rows_between(17..94)
            }
            _ => panic!("a filter's range reads its bounds first"),
        };
        for by_rows in [false, true] {
            let fake = Fake::default();
            let mut view = view(&fake);
            view.query_mut().by_rows = by_rows;
            fake.answer("CREATE TABLE", count(40));
            let job = view.filter_job_over(move |_: &Source| Ok(again.into()));
            let built = block_on(job.unwrap().run()).0.unwrap().unwrap();
            let table = built.table().to_owned();
            view.set_filter(Some(built));
            let conditioned = kept_sql("NUMBERED 17..94", again);
            let sliced = |to: u64| {
                let slice = format!(
                    "{ROW} IN (SELECT {ROW} FROM {table} WHERE rowid >= 10 AND rowid < {to})"
                );
                kept_sql("NUMBERED 17..94", &slice)
            };
            let most = 10 + SLICE_MOST;
            for (to, by_index) in [(LISTED_MOST + 11, true), (most, true), (most + 1, false)] {
                let expected = if by_index && !by_rows {
                    sliced(to)
                } else {
                    conditioned.clone()
                };
                assert_eq!(kept(&view, 10..to), expected, "to {to}, by rows {by_rows}");
            }
        }
    }

    /// A filtered view whose source's rows are made again in place with
    /// its filter still set (a host's table made again under it): its
    /// index's row numbers are the old rows', so nothing reads it beside
    /// the new ones. A page, find, an export, a range, find's count and
    /// place, and a sort's copy of the filter's rows each refuse, sending
    /// nothing.
    #[gpui_kit::test]
    fn an_index_over_rows_made_again_is_never_read_beside_the_new(cx: &mut TestAppContext) {
        use seiza_tall_table::{FindQuery, Sort, SortDirection};

        let fake = Fake::default();
        let mut view = view(&fake);
        let built = filtered(&fake, &view, 40);
        view.set_filter(Some(built));
        view.query_mut().made = 1;
        let before = fake.sent().len();
        let page = cx.update(|cx| view.load_page(0..10, cx).1);
        assert!(
            matches!(block_on(page), Err(PageError::Failed { message, .. }) if message == super::OTHER_ROWS)
        );
        let query = FindQuery::new("x", vec![0], None, None, false);
        let found = cx.update(|cx| view.find(&query, cx)).unwrap().1;
        assert!(
            matches!(block_on(found), Err(PageError::Failed { message, .. }) if message == super::OTHER_ROWS)
        );
        assert_eq!(
            view.whole_sql(),
            Err(super::Unreadable::OtherRows),
            "an export's"
        );
        assert!(
            matches!(view.range_rows(0..10), Err(super::Unreadable::OtherRows)),
            "a range's"
        );
        assert_eq!(
            view.find_count_sql("x", &[0]),
            Err(super::Unreadable::OtherRows),
            "find's count"
        );
        assert_eq!(
            view.find_place_sql("x", &[0], 1, 0),
            Err(super::Unreadable::OtherRows),
            "find's place"
        );
        let sorted = cx.update(|cx| view.sort(&[Sort::new(1, SortDirection::Ascending)], cx));
        assert_eq!(
            sorted.err().map(|refused| refused.message),
            Some(super::OTHER_ROWS.to_owned())
        );
        assert_eq!(fake.sent().len(), before, "{:?}", &fake.sent()[before..]);
    }

    /// Two views reading one copy that waits for its turn, the first's
    /// rows made again meanwhile: the copy is still found through the
    /// second (a third view sorted the same reads it, asking nothing) and
    /// built from the second's source, one `CREATE` in all. The first
    /// never reads it, its rows other rows now: it hears its sort failed,
    /// never ready, and so does a sort prepared off the table over rows
    /// made again.
    #[gpui_kit::test]
    fn a_shared_copy_is_found_and_built_through_any_reader_over_its_rows(cx: &mut TestAppContext) {
        use seiza_tall_table::{Sort, SortDirection};

        let fake = Fake::default();
        let copies = super::Copies::default();
        let asked = Rc::new(RefCell::new(Vec::<super::SortAsked>::new()));
        let heard = Rc::new(RefCell::new(Vec::new()));
        let mut views: Vec<ViewRows<Source, Fake>> = (0..4)
            .map(|n| {
                let mut view = view(&fake);
                view.settings.prefix = format!("w{n}_");
                view.share_copies(copies.clone());
                let asking = asked.clone();
                view.on_turn(move |sort, _: &mut App| asking.borrow_mut().push(sort));
                let hearing = heard.clone();
                view.on_order(move |event, _: &mut App| {
                    hearing.borrow_mut().push((n, event.clone()));
                });
                view
            })
            .collect();
        let by_mass = [Sort::new(1, SortDirection::Descending)];
        for view in &mut views[..2] {
            cx.update(|cx| view.sort(&by_mass, cx)).unwrap();
        }
        let prepared = cx
            .update(|cx| views[3].prepare_sort(by_mass[0], cx))
            .unwrap();
        cx.run_until_parked();
        assert_eq!(asked.borrow().len(), 1, "one copy, asked once");
        views[0].query_mut().made = 1;
        views[3].query_mut().made = 1;
        cx.update(|cx| views[2].sort(&by_mass, cx)).unwrap();
        cx.run_until_parked();
        assert_eq!(asked.borrow().len(), 1, "found through the second reader");
        fake.answer("CREATE TABLE", count(100));
        asked.borrow()[0].turn.give();
        cx.run_until_parked();
        let creates: Vec<String> = fake
            .sent()
            .into_iter()
            .filter(|sql| sql.starts_with("CREATE TABLE"))
            .collect();
        assert_eq!(creates.len(), 1, "{creates:?}");
        let built = views[1].built().copy.map(str::to_owned);
        assert!(built.is_some(), "built for the second");
        assert_eq!(views[2].built().copy, built.as_deref());
        let page = cx.update(|cx| views[0].load_page(0..10, cx).1);
        assert!(
            matches!(block_on(page), Err(PageError::Failed { message, .. }) if message == super::OTHER_ROWS)
        );
        let mut heard = heard.borrow().clone();
        heard.sort_by_key(|(n, _)| *n);
        assert_eq!(
            heard,
            [
                (
                    0,
                    super::OrderEvent::Failed {
                        message: super::OTHER_ROWS.into()
                    }
                ),
                (1, super::OrderEvent::Ready { rows: 100 }),
                (2, super::OrderEvent::Ready { rows: 100 }),
            ]
        );
        assert!(!prepared.is_built(), "prepared over rows made again");
        assert_eq!(
            block_on(prepared.ready()),
            Err(super::OTHER_ROWS.to_owned())
        );
    }

    /// A filter's job and a sort's copy each waiting for their turn, the
    /// source turned busy meanwhile (its rows being made again): given
    /// their turn, each fails with the source's reason and sends no
    /// `CREATE`.
    #[gpui_kit::test]
    fn a_build_given_its_turn_over_a_busy_source_fails_with_its_reason(cx: &mut TestAppContext) {
        use seiza_tall_table::{Sort, SortDirection};

        let fake = Fake::default();
        let mut view = view(&fake);
        let asked = Rc::new(RefCell::new(Vec::<super::SortAsked>::new()));
        let asking = asked.clone();
        view.on_turn(move |sort, _: &mut App| asking.borrow_mut().push(sort));
        let heard = Rc::new(RefCell::new(Vec::new()));
        let hearing = heard.clone();
        view.on_order(move |event, _: &mut App| hearing.borrow_mut().push(event.clone()));
        let turn = super::Turn::new();
        let job = view
            .filter_job("mass > 1".into())
            .unwrap()
            .after(turn.clone());
        cx.update(|cx| view.sort(&[Sort::new(1, SortDirection::Ascending)], cx))
            .unwrap();
        cx.run_until_parked();
        view.query_mut().busy = true;
        turn.give();
        assert_eq!(block_on(job.run()).0, Err("still loading".into()));
        assert!(turn.is_ended());
        asked.borrow()[0].turn.give();
        cx.run_until_parked();
        assert_eq!(
            heard.borrow().last(),
            Some(&super::OrderEvent::Failed {
                message: "still loading".into()
            })
        );
        assert!(asked.borrow()[0].turn.is_ended());
        assert!(
            !fake
                .sent()
                .iter()
                .any(|sql| sql.starts_with("CREATE TABLE")),
            "{:?}",
            fake.sent()
        );
    }

    #[gpui_kit::test]
    fn a_views_tables_are_its_own_and_go_with_it(cx: &mut TestAppContext) {
        use seiza_tall_table::{Sort, SortDirection};

        let fake = Fake::default();
        let mut view = ViewRows::new(
            fake.clone(),
            Source {
                rows: 100,
                busy: false,
                refuse: None,
                by_rows: false,
                again: 0,
                made: 0,
            },
            vec!["name".into(), "mass".into()],
            ViewSettings {
                prefix: "f7_".into(),
                ..settings()
            },
        );
        let filtered = filtered(&fake, &view, 40);
        assert!(fake.sent()[0].starts_with("CREATE TABLE view.f7_v0 AS"));
        view.set_filter(Some(filtered));
        fake.hold.borrow_mut().push("CREATE TABLE");
        cx.update(|cx| view.sort(&[Sort::new(0, SortDirection::Ascending)], cx))
            .unwrap();
        cx.run_until_parked();
        // Closed while its copy builds: the filter's index goes at once, the
        // copy once its CREATE answers.
        view.close();
        assert!(
            fake.sent()
                .contains(&"DROP TABLE IF EXISTS view.f7_v0".to_owned())
        );
        assert_eq!(fake.cancelled.borrow().len(), 1);
        cx.run_until_parked();
        assert!(
            fake.sent()
                .contains(&"DROP TABLE IF EXISTS view.f7_v1".to_owned())
        );
        assert!(!view.sorting() && !view.filtered());
    }

    #[gpui_kit::test]
    fn find_scans_windows_in_the_views_order(cx: &mut TestAppContext) {
        use seiza_tall_table::{FindQuery, FoundCell};

        let fake = Fake::default();
        let mut view = view(&fake);
        let window = |rows: Vec<(i64, bool, bool)>| -> Answer {
            Ok(result(vec![
                (
                    "__seiza_at",
                    Arc::new(Int64Array::from(
                        rows.iter().map(|r| r.0).collect::<Vec<_>>(),
                    )) as ArrayRef,
                ),
                (
                    "m0",
                    Arc::new(BooleanArray::from(
                        rows.iter().map(|r| r.1).collect::<Vec<_>>(),
                    )) as ArrayRef,
                ),
                (
                    "m1",
                    Arc::new(BooleanArray::from(
                        rows.iter().map(|r| r.2).collect::<Vec<_>>(),
                    )) as ArrayRef,
                ),
            ]))
        };
        // Forward from row 3's first cell (column 1, place 0): row 3
        // matches only there, row 7 in both.
        fake.answer(
            "SELECT __seiza_at",
            window(vec![(3, true, false), (7, true, true)]),
        );
        let query = FindQuery::new("Ce", vec![1, 0], Some(FoundCell::new(3, 1)), None, false);
        let found = cx.update(|cx| view.find(&query, cx)).unwrap().1;
        assert_eq!(block_on(found).unwrap(), Some(FoundCell::new(7, 1)));
        let sql = fake.sent().last().unwrap().clone();
        assert!(
            sql.contains(
                r#"coalesce(contains(lower(CAST("mass" AS VARCHAR)), lower('Ce')), false) AS m0"#
            ),
            "{sql}"
        );
        assert!(
            sql.contains("(NUMBERED 3..100)") && sql.ends_with("ORDER BY __seiza_at ASC LIMIT 3"),
            "{sql}"
        );
        // Backward, none in the window: none to the start.
        fake.answer("SELECT __seiza_at", window(vec![]));
        let back = FindQuery::new("x", vec![0, 1], None, None, true);
        let found = cx.update(|cx| view.find(&back, cx)).unwrap().1;
        assert_eq!(block_on(found).unwrap(), None);
        assert!(fake.sent().last().unwrap().contains("(NUMBERED 0..100)"));
        // A term with a quote is a literal.
        fake.answer("SELECT __seiza_at", window(vec![]));
        let quoted = FindQuery::new("it's", vec![0], None, None, false);
        block_on(cx.update(|cx| view.find(&quoted, cx)).unwrap().1).unwrap();
        assert!(fake.sent().last().unwrap().contains("lower('it''s')"));
        // The count and the place's SQL.
        let count = view.find_count_sql("Ce", &[1, 0]).unwrap().unwrap();
        assert!(
            count.starts_with("SELECT coalesce(sum((coalesce(contains(lower(CAST(\"mass\""),
            "{count}"
        );
        let place = view.find_place_sql("Ce", &[1, 0], 7, 0).unwrap().unwrap();
        assert!(
            place.contains("WHEN __seiza_at < 7") && place.contains("WHERE __seiza_at <= 7"),
            "{place}"
        );
        assert!(view.find_place_sql("Ce", &[1], 7, 0).unwrap().is_none());
        // Filtered, both scan the rows the filter's `CASE` keeps.
        let filter = filtered(&fake, &view, 40);
        view.set_filter(Some(filter));
        let count = view.find_count_sql("Ce", &[1, 0]).unwrap().unwrap();
        assert!(
            count.ends_with(&format!(
                "FROM (SELECT {ROW} AS __seiza_at, * FROM ({KEPT}))"
            )),
            "{count}"
        );
        let place = view.find_place_sql("Ce", &[1, 0], 7, 0).unwrap().unwrap();
        assert!(
            place.contains(&format!(
                "FROM (SELECT {ROW} AS __seiza_at, * FROM ({KEPT}))"
            )) && place.contains("(SELECT __seiza_row FROM view.v0 WHERE rowid = 7)"),
            "{place}"
        );
    }

    #[gpui_kit::test]
    fn a_forgotten_view_and_its_copies_send_nothing_again(cx: &mut TestAppContext) {
        use seiza_tall_table::{Sort, SortDirection};

        let fake = Fake::default();
        let copies = super::Copies::default();
        let (mut first, mut second) = (view(&fake), view(&fake));
        second.settings.prefix = "w1_".into();
        for view in [&mut first, &mut second] {
            view.share_copies(copies.clone());
        }
        let by_mass = Sort::new(1, SortDirection::Descending);
        // The first view filtered and sorted, its copy built; the second
        // sorted the same over every row and its copy still building, and a
        // copy prepared off its table building too.
        let filtered = filtered(&fake, &first, 40);
        first.set_filter(Some(filtered));
        fake.answer("CREATE TABLE", count(40));
        cx.update(|cx| first.sort(&[by_mass], cx)).unwrap();
        cx.run_until_parked();
        assert_eq!(first.built().copy, Some("view.v1"));
        fake.hold.borrow_mut().push("CREATE TABLE");
        cx.update(|cx| second.sort(&[by_mass], cx)).unwrap();
        let prepared = cx
            .update(|cx| second.prepare_sort(Sort::new(0, SortDirection::Ascending), cx))
            .unwrap();
        cx.run_until_parked();
        assert_eq!(fake.held.borrow().len(), 2);
        // The engine is gone: the host forgets the copies and each view.
        let before = fake.sent().len();
        copies.forget();
        first.forget();
        second.forget();
        // The builds' calls fail as the engine stopped; the copy prepared
        // is dropped after.
        let stopped = || Err(EngineError::Stopped("gone".into()));
        fake.release("CREATE TABLE", stopped());
        fake.release("CREATE TABLE", stopped());
        cx.run_until_parked();
        assert_eq!(block_on(prepared.ready()), Err(super::FORGOTTEN.to_owned()));
        drop(prepared);
        cx.run_until_parked();
        assert_eq!(fake.sent()[before..], [] as [String; 0]);
        assert!(fake.cancelled.borrow().is_empty());
        // Nothing of the old engine is read or named again: the views read
        // the source's rows, and a sort asked again builds a copy of its
        // own under a name never used.
        assert!(!first.filtered() && first.copy_table().is_none());
        assert_eq!(
            first.built(),
            super::Built {
                index: None,
                copy: None
            }
        );
        fake.hold.borrow_mut().clear();
        fake.answer("CREATE TABLE", count(100));
        cx.update(|cx| second.sort(&[by_mass], cx)).unwrap();
        cx.run_until_parked();
        assert_eq!(second.built().copy, Some("view.w1_v2"));
        assert!(
            fake.sent()[before..]
                .iter()
                .all(|sql| !sql.starts_with("DROP") && !sql.contains("view.v1"))
        );
    }

    #[gpui_kit::test]
    fn a_copy_building_as_its_database_ends_is_canceled_and_nothing_else_sent(
        cx: &mut TestAppContext,
    ) {
        use seiza_tall_table::{Sort, SortDirection};

        let fake = Fake::default();
        let copies = super::Copies::default();
        let (mut built, mut building) = (view(&fake), view(&fake));
        building.settings.prefix = "w1_".into();
        for view in [&mut built, &mut building] {
            view.share_copies(copies.clone());
        }
        fake.answer("CREATE TABLE", count(100));
        cx.update(|cx| built.sort(&[Sort::new(1, SortDirection::Descending)], cx))
            .unwrap();
        cx.run_until_parked();
        fake.hold.borrow_mut().push("CREATE TABLE");
        cx.update(|cx| building.sort(&[Sort::new(0, SortDirection::Ascending)], cx))
            .unwrap();
        cx.run_until_parked();
        assert_eq!(fake.held.borrow().len(), 1);
        let before = fake.sent().len();
        copies.empty();
        built.forget();
        building.forget();
        // The one building alone, once.
        assert_eq!(fake.cancelled.borrow().len(), 1);
        cx.run_until_parked();
        // Neither table is named again: no `DROP`, and no `CHECKPOINT`.
        assert_eq!(fake.sent()[before..], [] as [String; 0]);
        assert_eq!(fake.cancelled.borrow().len(), 1);
    }

    #[gpui_kit::test]
    fn a_read_refused_is_kept_till_the_source_is_named_again(cx: &mut TestAppContext) {
        let fake = Fake::default();
        let mut view = view(&fake);
        let mut fails = |words: &str| {
            fake.answer("PAGE", Err(EngineError::Engine(words.into())));
            let page = cx.update(|cx| view.load_page(0..10, cx).1);
            let Err(PageError::Failed { read_failure, .. }) = block_on(page) else {
                panic!("the page is read: {words}");
            };
            (read_failure, view.refused())
        };
        const MISREAD: &str = "Invalid Error: don't know what type: ";
        assert_eq!(fails("Binder Error: no column"), (false, false));
        // The file's own bytes, as far as this name says.
        assert_eq!(fails(MISREAD), (true, false));
        assert_eq!(fails("Error: Range request for http://x"), (true, true));
        // Its size refused as DuckDB opened it.
        assert_eq!(
            fails("IO Error: No files found that match the pattern \"tycho/url-1-r2.parquet\""),
            (true, true)
        );
        // The refusal's, from then on.
        assert_eq!(fails(MISREAD), (true, true));
        view.named_again();
        assert!(!view.refused());
    }

    #[gpui_kit::test]
    fn a_copy_prepared_off_an_unshared_views_table_is_forgotten_with_it(cx: &mut TestAppContext) {
        use seiza_tall_table::{Sort, SortDirection};

        // No `share_copies`: the prepared copy is held by its `PreparedSort`
        // alone, and found only through the view's own `Copies`.
        let fake = Fake::default();
        let mut view = view(&fake);
        fake.answer("CREATE TABLE", count(100));
        let prepared = cx
            .update(|cx| view.prepare_sort(Sort::new(1, SortDirection::Descending), cx))
            .unwrap();
        cx.run_until_parked();
        assert!(prepared.is_built());
        let before = fake.sent().len();
        view.forget();
        drop(prepared);
        cx.run_until_parked();
        assert_eq!(fake.sent()[before..], [] as [String; 0]);
    }

    #[test]
    fn a_column_named_as_the_views_own_in_any_case_is_reserved() {
        let names = |list: &[&str]| list.iter().map(|name| name.to_string()).collect::<Vec<_>>();
        assert_eq!(reserved_column(&names(&["a", "rowid"])), None);
        for ours in ["__seiza_row", "__SEIZA_ROW", "__Seiza_At", "__SEIZA_KEEP"] {
            assert_eq!(
                reserved_column(&names(&["a", ours])),
                Some(format!(
                    "Its column {ours} has a name the table keeps for itself"
                )),
                "{ours}"
            );
        }
    }
}
