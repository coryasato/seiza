//! The table Tycho shows: `seiza-tall-table` over DuckDB (`seiza-duckdb`'s
//! `tall-table` feature), reading a Parquet file where it lies or a CSV's chunk
//! tables. Also what Tycho does with the table's events: the first-rows and
//! viewport-filled marks, and the probes the Playwright checks read; the
//! icons it draws (each header's type badge, the popover's cue); and the
//! popover's foot.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::{Rc, Weak};

use gpui_kit::component::Theme;
use gpui_kit::{App, Hsla};
use seiza_duckdb::arrow::QueryResult;
use seiza_duckdb::sql::ColumnInfo;
use seiza_duckdb::tall_table::{PageQuery, ParquetFile};
use seiza_duckdb::view::{
    EngineRunner, Filtered, PreparedSort, RowSource, Runner, ViewRequest, ViewRows, ViewSettings,
};
use seiza_tall_table::{
    CellValue, ColumnKind, HeaderIcon, PageLoad, TallTableDelegate, TallTableEvent, TallTablePage,
    TallTableState,
};

pub use seiza_tall_table::init;

/// Where the table's rows come from.
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    /// A registered Parquet file, read where it lies.
    Parquet(Parquet),
    /// A CSV file's chunk tables, growing while it loads.
    Csv(crate::csv::Chunks),
    /// A table Tycho stored in [`VIEW_DATABASE`]: a grouping's groups,
    /// read by `rowid` in the order they were stored.
    Stored(Stored),
}

/// A table in [`VIEW_DATABASE`], and its rows; no table while it's being
/// made.
#[derive(Debug, Clone, PartialEq)]
pub struct Stored {
    /// Its qualified name; empty while it's being made.
    pub table: String,
    pub rows: u64,
    /// What its pages paint (a grouping's bars and muted values), once
    /// its largest count is known.
    pub paint: Option<Rc<Paint>>,
    /// The rows of its groups of more than one row: "Show all rows"'
    /// count under `duplicates`' filter, `count > 1`.
    pub repeated: u64,
    /// Its count's column, by index: the table is stored in its order,
    /// most first, so that sort is its own order, read with no copy.
    pub count: usize,
}

/// When a column's text is drawn muted (`custom-cells`' text ramp).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Muted {
    #[default]
    Never,
    /// Always, in the muted foreground: a grouping's share (Grouping 1).
    Always,
    /// A zero, in the subtle foreground, as NULL is: a summary's.
    AtZero,
}

/// What a grouped table's pages paint, by column index: the count's bars
/// over its whole range (the stored table's largest count, never a
/// page's), and the muted values.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Paint {
    pub bar: Option<usize>,
    /// The largest count: a full bar.
    pub most: u64,
    pub muted: Vec<Muted>,
}

impl Paint {
    /// Cell `row`, `column` of `page`'s paint.
    pub fn cell(
        &self,
        page: &QueryResult,
        row: usize,
        column: usize,
    ) -> seiza_tall_table::CellPaint {
        let mut paint = seiza_tall_table::CellPaint::default();
        let value = page.value(row, column).and_then(number);
        if self.bar == Some(column)
            && let Some(value) = value
            && self.most > 0
        {
            // Drawn from the cell's right end (the column's zero, at 1),
            // leftward by its share of the largest count, as the board's
            // bars hug the number.
            paint.bar = Some((1.0 - value / self.most as f64).clamp(0.0, 1.0) as f32);
        }
        paint.text = match self.muted.get(column) {
            Some(Muted::Always) => Some(0.0),
            Some(Muted::AtZero) if value == Some(0.0) => Some(0.0),
            _ => None,
        };
        paint
    }
}

/// A value as a number, if it's one.
fn number(value: seiza_duckdb::arrow::Value<'_>) -> Option<f64> {
    use seiza_duckdb::arrow::Value;
    match value {
        Value::Int(n) => Some(n as f64),
        Value::UInt(n) => Some(n as f64),
        Value::Float(n) => Some(n),
        Value::Float32(n) => Some(f64::from(n)),
        Value::Decimal { value, scale } => Some(value as f64 / 10f64.powi(i32::from(scale))),
        _ => None,
    }
}

/// Why a stored table being made isn't filtered or sorted yet.
pub const MAKING: &str = "The groups are still being read: filter and sort them once they're in";

impl Stored {
    fn page_sql(&self, rows: Range<u64>) -> String {
        if self.table.is_empty() {
            return "SELECT NULL LIMIT 0".into();
        }
        format!(
            "SELECT * FROM {} WHERE rowid >= {} AND rowid < {} ORDER BY rowid",
            self.table, rows.start, rows.end
        )
    }

    fn numbered_sql(&self, rows: Option<Range<u64>>) -> String {
        use seiza_duckdb::view::ROW;

        let mut sql = format!("SELECT rowid AS {ROW}, * FROM {}", self.table);
        if let Some(rows) = rows {
            sql.push_str(&format!(
                " WHERE rowid >= {} AND rowid < {}",
                rows.start, rows.end
            ));
        }
        sql
    }
}

/// A registered Parquet file, with what its footer said.
#[derive(Debug, Clone, PartialEq)]
pub struct Parquet {
    pub file: ParquetFile,
    pub rows: u64,
    pub bytes: Option<u64>,
}

/// The largest Parquet file Tycho sorts: a sort copies the rows in view
/// into memory, reading the whole file whatever the filter keeps (the
/// asteroids' 108 MiB in 7.5–8 s, a 1.1 M-row filter of their 970 MiB in
/// 21 s; `docs/DECISIONS.md`, "Table and paging", 2026-11-26).
pub const SORT_LIMIT: u64 = 256 << 20;

/// Why a Parquet file of `bytes` isn't sorted: none up to [`SORT_LIMIT`].
pub fn parquet_sort_refusal(bytes: u64) -> Option<String> {
    use crate::dataset::format_bytes;
    (bytes > SORT_LIMIT).then(|| {
        format!(
            "Sorting reads the whole file into memory, and Tycho sorts Parquet files up to {}: this one is {}",
            format_bytes(SORT_LIMIT),
            format_bytes(bytes)
        )
    })
}

/// Why a CSV still loading is neither filtered nor sorted (`docs/DECISIONS.md`,
/// "Table and paging", 2026-11-26).
pub const LOADING: &str = "The file is still loading: sort and filter it once its rows are all in";

/// The in-memory database the view's indexes and copies are written to,
/// attached by the lockdown.
pub const VIEW_DATABASE: &str = "tycho_view";

/// Attaches [`VIEW_DATABASE`]: compressed, as the CSV's tables are.
pub const VIEW_ATTACH_SQL: &str = "ATTACH IF NOT EXISTS ':memory:' AS tycho_view (COMPRESS)";

impl Source {
    /// Its own bytes a row, which stand for what a row's texts hold past
    /// their headers in a build's estimate (`crate::peak::row_bytes`): a
    /// Parquet file's (compressed: less than its texts, measured enough
    /// for the asteroids' with the estimate's margin), a CSV's tables', and
    /// none for a grouping's table, whose texts are its keys.
    pub fn bytes_per_row(&self) -> u64 {
        let per_row = |bytes: u64, rows: u64| bytes / rows.max(1);
        match self {
            // A file of unknown size: a text's header's worth.
            Self::Parquet(parquet) => parquet
                .bytes
                .map_or(16, |bytes| per_row(bytes, parquet.rows)),
            Self::Csv(chunks) => per_row(chunks.memory(), chunks.rows()),
            Self::Stored(_) => 0,
        }
    }
}

impl PageQuery for Source {
    fn page_sql(&self, rows: Range<u64>) -> String {
        match self {
            Self::Parquet(parquet) => parquet.file.page_sql(rows),
            Self::Csv(chunks) => chunks.page_sql(rows),
            Self::Stored(stored) => stored.page_sql(rows),
        }
    }
}

impl RowSource for Source {
    fn numbered_sql(&self, rows: Option<Range<u64>>) -> String {
        match self {
            Self::Parquet(parquet) => parquet.file.numbered_sql(rows),
            Self::Csv(chunks) => chunks.numbered_sql(rows),
            Self::Stored(stored) => stored.numbered_sql(rows),
        }
    }

    fn rows(&self) -> u64 {
        match self {
            Self::Parquet(parquet) => parquet.rows,
            Self::Csv(chunks) => chunks.rows(),
            Self::Stored(stored) => stored.rows,
        }
    }

    fn busy(&self) -> Option<String> {
        match self {
            Self::Csv(chunks) if chunks.loading() => Some(LOADING.into()),
            Self::Stored(stored) if stored.table.is_empty() => Some(MAKING.into()),
            _ => None,
        }
    }

    fn refuse_sort(&self, rows: u64) -> Option<String> {
        use crate::dataset::format_bytes;
        match self {
            Self::Parquet(parquet) => parquet_sort_refusal(parquet.bytes?),
            // The copy takes about the rows' share of what the file's
            // tables take.
            Self::Csv(chunks) => {
                let share = rows as f64 / chunks.rows().max(1) as f64;
                let copy = (chunks.memory() as f64 * share) as u64;
                (chunks.memory() + copy > crate::csv::MEMORY_BUDGET).then(|| {
                    format!(
                        "Sorting copies the rows in view, about {} more of DuckDB's memory than Tycho's limit of {}",
                        format_bytes(chunks.memory() + copy - crate::csv::MEMORY_BUDGET),
                        format_bytes(crate::csv::MEMORY_BUDGET)
                    )
                })
            }
            // A grouping's groups are few beside its rows: the engine's
            // memory budget still stops a copy too large.
            Self::Stored(_) => None,
        }
    }
}

/// The view's settings for view `view` of open `open`: its database, its
/// tables' names its own (`f<open>_v<n>` for All rows, `f<open>_w<view>_v<n>`
/// for another view, as a CSV's tables are its schema `f<open>`), and the
/// memory past which nothing more is built (a CSV's own budget).
pub fn view_settings(open: u64, view: crate::views::ViewId) -> ViewSettings {
    ViewSettings {
        database: VIEW_DATABASE.into(),
        prefix: if view == crate::views::ALL_ROWS {
            format!("f{open}_")
        } else {
            format!("f{open}_w{view}_")
        },
        memory_budget: crate::csv::MEMORY_BUDGET,
    }
}

/// The name of grouping `n` of open `open`, stored in [`VIEW_DATABASE`].
pub fn stored_name(open: u64, n: u64) -> String {
    format!("{VIEW_DATABASE}.f{open}_g{n}")
}

/// The table's source: the file's rows through DuckDB, each page the table
/// loads also kept here as a weak reference, so the page can read a row the
/// table holds (the Row tab, a cell's menu) without a query or a second
/// copy: a page the table drops is gone here too (`docs/DECISIONS.md`,
/// "Table and paging", 2026-11-24). A sort whose copy isn't built is asked
/// off the table, the rows kept meanwhile (`docs/DECISIONS.md`, "Scope",
/// 2026-12-01): over the view's own rows, or over rows that replace them
/// once the copy is in (a filter changed under a sort, [`Rows::ask_rows`]).
/// Generic over the runner for the native tests; the app's is the engine.
pub struct Rows<R: Runner = EngineRunner> {
    query: ViewRows<Source, R>,
    /// By each page's first row: the pages read for it, a reload's and a
    /// copy's beside the cached one, until each is dropped.
    loaded: Rc<RefCell<BTreeMap<u64, Vec<Weak<QueryResult>>>>>,
    /// The sort asked whose copy builds off the table, and the rows it's
    /// of: one at a time, the latest replacing the one before.
    asked: Rc<RefCell<Option<Asked<R>>>>,
    /// Numbers each ask, so one replaced is never told.
    asks: u64,
    /// Told once the asked sort's copy is built (or failed).
    on_built: Option<SortBuilt>,
    /// The table took a sort as its copy came in ([`land`]), and the
    /// controller asked none since: a parked view's controller takes it when
    /// it's shown ([`Rows::take_landed`]).
    landed: Rc<Cell<bool>>,
}

/// A sort asked off the table.
struct Asked<R: Runner> {
    /// Its copy; none for rows given no sort.
    prepared: Option<PreparedSort<R>>,
    sort: Option<seiza_tall_table::Sort>,
    over: Over,
    /// The view's index when it was asked over its own rows: the same
    /// sort over other rows is another ask.
    index: Option<String>,
    n: u64,
}

/// The rows an asked sort's copy is of.
#[derive(Debug, Clone, PartialEq)]
pub enum Over {
    /// The view's own, as the table shows them.
    InView,
    /// Rows that replace them once the copy is in: a filter's index, or
    /// every row of the source (none).
    Rows(Option<Filtered>),
}

/// An asked sort's copy came out ([`Rows::on_built`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Built {
    /// The sort asked; none for rows given none.
    pub sort: Option<seiza_tall_table::Sort>,
    pub over: Over,
    /// Whether its copy is built, or why it couldn't be.
    pub result: Result<(), String>,
}

impl Built {
    /// The index of rows asked with a sort whose copy failed, for a view
    /// closed before it was given them: nothing else drops it in DuckDB.
    /// (Built, the ask holds it still: `Rows::forget_asked` drops it.)
    pub fn unlanded(self) -> Option<Filtered> {
        match (self.over, self.result) {
            (Over::Rows(filter), Err(_)) => filter,
            _ => None,
        }
    }
}

/// Hears an asked sort's copy come out.
type SortBuilt = Rc<dyn Fn(Built, &mut App)>;

/// The refusal that means "asked, building": the table keeps its order and
/// its rows, and the workbench sets the sort once the copy is in.
pub const SORT_ASKED: &str = "asked: its copy builds off the table";

/// Whether a sort keeps the rows while its copy builds (`?sort_rows=reset`
/// is the old way, for the prototype's comparison).
pub fn keeps_rows() -> bool {
    #[cfg(target_family = "wasm")]
    {
        seiza::url::param("sort_rows").as_deref() != Some("reset")
    }
    #[cfg(not(target_family = "wasm"))]
    {
        true
    }
}

/// A page of rows the table holds, shared with [`Rows`]' weak references,
/// and what it paints, if its source is a grouping's.
pub struct Page(Rc<QueryResult>, Option<Rc<Paint>>);

impl TallTablePage for Page {
    fn value(&self, row: usize, column: usize) -> Option<CellValue<'_>> {
        TallTablePage::value(&*self.0, row, column)
    }

    fn paint(&self, row: usize, column: usize) -> seiza_tall_table::CellPaint {
        match &self.1 {
            Some(paint) => paint.cell(&self.0, row, column),
            None => seiza_tall_table::CellPaint::default(),
        }
    }

    fn heap_bytes(&self) -> usize {
        TallTablePage::heap_bytes(&*self.0)
    }
}

impl<R: Runner> Rows<R> {
    pub fn new(query: ViewRows<Source, R>) -> Self {
        Self {
            query,
            loaded: Rc::default(),
            asked: Rc::default(),
            asks: 0,
            on_built: None,
            landed: Rc::default(),
        }
    }

    /// Hears each asked sort's copy come out (never one replaced or given
    /// up first).
    pub fn on_built(&mut self, listener: impl Fn(Built, &mut App) + 'static) {
        self.on_built = Some(Rc::new(listener));
    }

    /// The asked sort's copy's table, while it builds off the table.
    pub fn asked_table(&self) -> Option<String> {
        self.asked
            .borrow()
            .as_ref()
            .and_then(|asked| asked.prepared.as_ref())
            .map(|prepared| prepared.table().to_owned())
    }

    /// Whether a sort's copy builds for the view: asked off the table and
    /// not in yet, or the one the table reads (`?sort_rows=reset`).
    pub fn sorting(&self) -> bool {
        self.query.sorting() || self.building_copy().is_some()
    }

    /// Rows asked with a sort, held until they land: their index, and their
    /// copy once it's built (`__tychoBuilt`'s `waiting`, while measuring;
    /// a copy still building is `building_copy`).
    pub fn waiting_tables(&self) -> Vec<String> {
        let asked = self.asked.borrow();
        let Some(asked) = asked.as_ref() else {
            return Vec::new();
        };
        let Over::Rows(filter) = &asked.over else {
            return Vec::new();
        };
        let copy = asked
            .prepared
            .as_ref()
            .filter(|prepared| prepared.is_built())
            .map(|prepared| prepared.table().to_owned());
        filter
            .iter()
            .map(|filter| filter.table().to_owned())
            .chain(copy)
            .collect()
    }

    /// The table of the copy asked off the table, while it builds.
    pub fn building_copy(&self) -> Option<String> {
        self.asked
            .borrow()
            .as_ref()
            .and_then(|asked| asked.prepared.as_ref())
            .filter(|prepared| !prepared.is_built())
            .map(|prepared| prepared.table().to_owned())
    }

    /// The sort asked and the rows it's of, while its copy builds.
    pub fn asked(&self) -> Option<(Option<seiza_tall_table::Sort>, Over)> {
        self.asked
            .borrow()
            .as_ref()
            .map(|asked| (asked.sort, asked.over.clone()))
    }

    /// Gives up the asked sort: its copy goes unless a view reads it, and
    /// rows asked with it, never given to the view, are dropped.
    pub fn forget_asked(&self) {
        let given_up = self.asked.borrow_mut().take();
        if let Some(given_up) = given_up {
            self.discard(given_up);
        }
    }

    /// An ask given up: its rows' index, if the view never took it.
    fn discard(&self, given_up: Asked<R>) {
        if let Over::Rows(Some(filter)) = given_up.over
            && self.query.built().index != Some(filter.table())
        {
            self.query.discard(filter);
        }
    }

    /// Whether a sort by `key` is the source's own order: a grouping's
    /// count, most first, the order its table is stored in, read with no
    /// copy (a grouping of millions of groups would hold it twice).
    fn own_order(&self, key: seiza_tall_table::Sort) -> bool {
        matches!(self.query.query(), Source::Stored(stored)
            if key.column == stored.count
                && key.direction == seiza_tall_table::SortDirection::Descending)
    }

    /// The view reads `keys`' order now: its copy (built), or the source's
    /// own order.
    fn hold_sort(
        &mut self,
        keys: &[seiza_tall_table::Sort],
        cx: &mut App,
    ) -> Result<(), seiza_tall_table::SortRefused> {
        match keys {
            [key] if self.own_order(*key) => self.query.sort(&[], cx),
            _ => self.query.sort(keys, cx),
        }
    }

    /// Whether the table took a sort as its copy came in that the
    /// controller hasn't asked for since ([`Rows::take_landed`]).
    pub fn landed(&self) -> bool {
        self.landed.get()
    }

    /// Whether the table took a sort as its copy came in ([`land`]) with
    /// no sort asked of it since; asked once.
    pub fn take_landed(&self) -> bool {
        self.landed.replace(false)
    }

    /// Rows that replace the view's (a filter's index; none: every row of
    /// the source), asked with `sort`: told through [`Rows::on_built`]
    /// once its copy over them is built (with no sort, at once), the view's
    /// rows and sort kept meanwhile. The latest ask replaces the one
    /// before; a refusal leaves it as it was.
    pub fn ask_rows(
        &mut self,
        filter: Option<Filtered>,
        sort: Option<seiza_tall_table::Sort>,
        cx: &mut App,
    ) -> Result<(), seiza_tall_table::SortRefused> {
        self.ask(sort, Over::Rows(filter), cx)
    }

    /// Asks `sort` over `over` off the table, unless the same is asked of
    /// the same rows already.
    fn ask(
        &mut self,
        sort: Option<seiza_tall_table::Sort>,
        over: Over,
        cx: &mut App,
    ) -> Result<(), seiza_tall_table::SortRefused> {
        self.landed.set(false);
        let index = match over {
            Over::InView => self.query.built().index.map(str::to_owned),
            Over::Rows(_) => None,
        };
        let same =
            self.asked.borrow().as_ref().is_some_and(|asked| {
                asked.sort == sort && asked.over == over && asked.index == index
            });
        if same {
            return Ok(());
        }
        let prepared = match (sort, &over) {
            // No copy: the source's own order (told at once).
            (None, _) => None,
            (Some(key), _) if self.own_order(key) => None,
            (Some(key), Over::InView) => Some(self.query.prepare_sort(key, cx)?),
            (Some(key), Over::Rows(filter)) => {
                Some(self.query.prepare_sort_over(key, filter.as_ref(), cx)?)
            }
        };
        let ready = prepared.as_ref().map(PreparedSort::ready);
        self.asks += 1;
        let n = self.asks;
        let replaced = self.asked.borrow_mut().replace(Asked {
            prepared,
            sort,
            over: over.clone(),
            index,
            n,
        });
        // The same rows asked with another sort keep their index.
        if let Some(replaced) = replaced {
            if replaced.over == over {
                drop(replaced);
            } else {
                self.discard(replaced);
            }
        }
        let (asked, on_built) = (Rc::downgrade(&self.asked), self.on_built.clone());
        cx.spawn(async move |cx| {
            let result = match ready {
                Some(ready) => ready.await,
                None => Ok(()),
            };
            let Some(asked) = asked.upgrade() else {
                return;
            };
            // Asked again since, or given up: nothing to tell.
            let current = asked.borrow().as_ref().is_some_and(|asked| asked.n == n);
            if !current {
                return;
            }
            // Failed, or no one to set the sort: the copy goes now.
            if result.is_err() || on_built.is_none() {
                let gone = asked.borrow_mut().take();
                drop(gone);
            }
            if let Some(on_built) = on_built {
                cx.update(|cx| on_built(Built { sort, over, result }, cx));
            }
        })
        .detach();
        Ok(())
    }

    pub fn query_mut(&mut self) -> &mut Source {
        self.query.query_mut()
    }

    /// The view over the source: its filter and sort.
    pub fn view(&self) -> &ViewRows<Source, R> {
        &self.query
    }

    pub fn view_mut(&mut self) -> &mut ViewRows<Source, R> {
        &mut self.query
    }

    /// Reads `rows` of the view as a page does: a row the table doesn't
    /// hold is read with it, one row and never more.
    pub fn read(&self, rows: Range<u64>) -> PageLoad<QueryResult> {
        self.query.read(rows)
    }

    /// The loaded page holding `row`, and the row's place in it, if the
    /// table holds one.
    pub fn loaded(&self, row: u64) -> Option<(Rc<QueryResult>, usize)> {
        let loaded = self.loaded.borrow();
        loaded.range(..=row).rev().find_map(|(&start, pages)| {
            pages.iter().find_map(|page| {
                let page = page.upgrade()?;
                let at = usize::try_from(row - start).ok()?;
                (at < page.num_rows()).then_some((page, at))
            })
        })
    }
}

impl<R: Runner> TallTableDelegate for Rows<R> {
    type Page = Page;
    type Request = ViewRequest;

    fn load_page(&mut self, rows: Range<u64>, cx: &mut App) -> (Self::Request, PageLoad<Page>) {
        let start = rows.start;
        let paint = match self.query.query() {
            Source::Stored(stored) => stored.paint.clone(),
            _ => None,
        };
        let (request, page) = self.query.load_page(rows, cx);
        let loaded = self.loaded.clone();
        (
            request,
            Box::pin(async move {
                let page = Rc::new(page.await?);
                let mut loaded = loaded.borrow_mut();
                // Pages the table has dropped go, here and at every start.
                loaded.retain(|_, pages| {
                    pages.retain(|page| page.strong_count() > 0);
                    !pages.is_empty()
                });
                loaded.entry(start).or_default().push(Rc::downgrade(&page));
                Ok(Page(page, paint))
            }),
        )
    }

    fn cancel(&mut self, request: Self::Request, cx: &mut App) {
        self.query.cancel(request, cx);
    }

    fn sort(
        &mut self,
        keys: &[seiza_tall_table::Sort],
        cx: &mut App,
    ) -> Result<(), seiza_tall_table::SortRefused> {
        use seiza_tall_table::SortRefused;

        // Rows waiting to replace the view's take the sort with them (an
        // arrow pressed while a filter's sort builds; a clear, or the
        // source's own order, lands them at once).
        if let Some((_, Over::Rows(filter))) = self.asked()
            && keys.len() <= 1
        {
            self.ask(keys.first().copied(), Over::Rows(filter), cx)?;
            return Err(SortRefused::new(SORT_ASKED));
        }
        // A grouping's count, most first, is its own order, taken while
        // its table is still being made.
        if let [key] = keys
            && self.own_order(*key)
        {
            self.forget_asked();
            return self.query.sort(&[], cx);
        }
        if let [key] = keys
            && keeps_rows()
            && !self.query.sort_ready(keys)
        {
            return match self.ask(Some(*key), Over::InView, cx) {
                Ok(()) => Err(SortRefused::new(SORT_ASKED)),
                // Another sort refused: the one asked before is given up
                // with it (the controller goes back to the table's).
                Err(refused) => {
                    self.forget_asked();
                    Err(refused)
                }
            };
        }
        let sorted = self.query.sort(keys, cx);
        // The view reads its copy now, or none: nothing is waited for.
        self.forget_asked();
        sorted
    }

    fn find(
        &mut self,
        query: &seiza_tall_table::FindQuery,
        cx: &mut App,
    ) -> Option<(Self::Request, seiza_tall_table::FindLoad)> {
        self.query.find(query, cx)
    }
}

/// Gives `table` the sort `keys` (the controller's), `sortable` whether
/// its columns can be: a sort whose copy isn't built is asked off the
/// table ([`SORT_ASKED`]), and the order on screen given back gives up the
/// one asked; rows waiting to replace the view's take the sort with them.
/// What the table or its source refused, if anything.
pub fn sort_to<R: Runner>(
    table: &mut TallTableState<Rows<R>>,
    keys: Vec<seiza_tall_table::Sort>,
    sortable: bool,
    cx: &mut gpui_kit::Context<TallTableState<Rows<R>>>,
) -> Option<seiza_tall_table::SortRefused> {
    // The controller's sort from now on: a landing it hasn't taken is
    // behind it.
    table.delegate().landed.set(false);
    if let Some((_, Over::Rows(filter))) = table.delegate().asked() {
        return table
            .delegate_mut()
            .ask_rows(filter, keys.first().copied(), cx)
            .err();
    }
    if table.sort() == keys.as_slice() {
        // Back to the order on screen (cleared, or sorted as it was): the
        // one asked is given up.
        table.delegate().forget_asked();
        return None;
    }
    // The table's own refusal of a column not sortable is a host's
    // mistake (a debug assertion): the source's reason instead.
    if !sortable && !keys.is_empty() {
        table.delegate().forget_asked();
        let source = table.delegate().view().query();
        let why = source
            .refuse_sort(source.rows())
            .unwrap_or_else(|| "this file can't be sorted".into());
        return Some(seiza_tall_table::SortRefused::new(why));
    }
    table.set_sort(keys, cx).err()
}

/// Whether the sort's chip waits: a sort asked whose copy still builds,
/// the rows on screen in the order before it (rows asked under the sort
/// they had wait on their filter's chip, not the sort's), or the copy the
/// table reads (`?sort_rows=reset`).
pub fn sort_waits<R: Runner>(table: &TallTableState<Rows<R>>) -> bool {
    match table.delegate().asked() {
        Some((Some(_), Over::InView)) => true,
        Some((Some(sort), Over::Rows(_))) => table.sort() != [sort],
        _ => table.delegate().view().sorting(),
    }
}

/// The sort the toolbar's chip names, and whether it waits: a sort asked
/// over the rows on screen while its copy builds, a header arrow's among
/// them, which the controller (`controller`, its sort) hears of only as it
/// lands; else the controller's.
pub fn sort_chip<R: Runner>(
    table: &TallTableState<Rows<R>>,
    controller: Option<(usize, crate::filter::Direction)>,
) -> (Option<(usize, crate::filter::Direction)>, bool) {
    if let Some((Some(key), Over::InView)) = table.delegate().asked() {
        return (
            Some((key.column, crate::filter::Direction::of(key.direction))),
            true,
        );
    }
    (controller, controller.is_some() && sort_waits(table))
}

/// An asked sort's copy came out (`built`, as [`Rows::on_built`] told it):
/// the table takes it in one update, and with rows asked, those rows
/// first (`replace_rows`, which asks the sort again and finds its copy
/// built). A copy that failed gives the rows asked no sort. What the table
/// refused, if anything (closed, or the column hidden since).
pub fn land<R: Runner>(
    table: &mut TallTableState<Rows<R>>,
    built: &Built,
    cx: &mut gpui_kit::Context<TallTableState<Rows<R>>>,
) -> Result<(), seiza_tall_table::SortRefused> {
    // Held until the table reads it: the view holds the copy from then.
    let asked = table.delegate().asked.borrow_mut().take();
    let keys = Vec::from_iter(built.sort.filter(|_| built.result.is_ok()));
    let landed = match &built.over {
        Over::InView if built.result.is_ok() && table.sort() != keys.as_slice() => {
            table.set_sort(keys, cx)
        }
        Over::InView => Ok(()),
        Over::Rows(filter) => {
            let rows = filter
                .as_ref()
                .map_or_else(|| table.delegate().view().query().rows(), Filtered::rows);
            table.delegate_mut().view_mut().set_filter(filter.clone());
            // The view reads the copy now: the table tells the source its
            // sort again only once this update ends, the ask gone by then.
            // Refused (its source being made again), the rows still come,
            // with no sort.
            let held = table.delegate_mut().hold_sort(&keys, cx);
            table.replace_rows(rows, seiza_tall_table::ViewAt::Top, cx);
            let keys = if held.is_ok() { keys } else { Vec::new() };
            let set = if table.sort() == keys.as_slice() {
                Ok(())
            } else {
                table.set_sort(keys, cx)
            };
            held.and(set)
        }
    };
    drop(asked);
    if landed.is_ok() {
        table.delegate().landed.set(true);
    }
    landed
}

pub type RowTable = TallTableState<Rows>;

/// Set right after each frame in which the viewport becomes fully loaded,
/// while [`crate::targets::measuring`].
const VIEWPORT_FILLED_MARK: &str = "tycho:viewport-filled";
/// Set right after the first such frame for a file.
#[cfg(target_family = "wasm")]
pub const FIRST_ROWS_MARK: &str = "tycho:first-rows";

/// The rows a page holds, as the table pages them ([`paging`]).
#[cfg(target_family = "wasm")]
pub fn page_rows() -> u64 {
    paging().page_rows
}

/// The table's paging: the defaults, with `?page=`, `?prefetch=`, and
/// `?budget_mib=` from the URL applied (the page-size sweep sets them).
#[cfg(target_family = "wasm")]
fn paging() -> seiza_tall_table::Paging {
    let number = |key: &str| {
        seiza::url::param(key)
            .and_then(|value| value.parse::<u64>().ok())
            .filter(|value| *value > 0)
    };
    let mut paging = seiza_tall_table::Paging::default();
    if let Some(rows) = number("page") {
        paging.page_rows = rows;
    }
    if let Some(pages) = number("prefetch") {
        paging.prefetch = pages;
    }
    // Checked: `usize` is 32 bits on wasm32, and 4096 MiB would wrap to 0.
    if let Some(bytes) = number("budget_mib")
        .and_then(|mib| usize::try_from(mib).ok())
        .and_then(|mib| mib.checked_mul(1 << 20))
    {
        paging.budget_bytes = bytes;
    }
    paging
}

/// A table over `rows` rows of `source`, view `view` of the file of open
/// `open` (its view's tables are named for both). It records its scrolling
/// while the observation panel is open, and reports its probes while
/// measuring.
#[cfg(target_family = "wasm")]
pub fn new(
    source: Source,
    open: u64,
    view_id: crate::views::ViewId,
    rows: u64,
    view: crate::view::TableCalls,
    engine: seiza_duckdb::Engine,
    cx: &mut gpui_kit::Context<RowTable>,
) -> RowTable {
    let crate::view::TableCalls {
        columns,
        order,
        pinned,
        ..
    } = view;
    let names = columns
        .iter()
        .map(|column| column.name().to_string())
        .collect();
    let mut table = RowTable::new(
        Rows::new(ViewRows::new(
            engine,
            source,
            names,
            view_settings(open, view_id),
        )),
        columns,
        rows,
        paging(),
        cx,
    )
    .with_activity(seiza_tall_table::ActivityOptions::new(
        seiza::perf::WINDOW_MS,
        seiza::marks::now,
        seiza::perf::is_visible,
    ))
    .probe_frames(crate::targets::measuring())
    .probe_cells(crate::targets::probing_cells());
    // A file's own view moves and pins nothing; a view given with the file
    // would (a link, once one opens a view).
    if order
        .iter()
        .enumerate()
        .any(|(place, &index)| place != index)
    {
        table.set_order(order, cx);
    }
    if pinned > 0 {
        table.set_pinned(pinned, cx);
    }
    settle(&mut table, cx);
    table
}

/// The table's settings for Tycho's menus and its popover (`docs/DECISIONS.md`,
/// "Scope", 2026-11-20 and 2026-11-21): a finger's tap on a header is one
/// press (its menu holds what the arrow and the band would do), Ctrl+press
/// is a right-click in a Mac browser, and the popover opens on cut text
/// alone, its cue a fade with a chevron, its foot "Focus row in panel".
pub fn settle(table: &mut RowTable, cx: &mut gpui_kit::Context<RowTable>) {
    use seiza_tall_table::{PopoverButton, PopoverCells, PopoverCue};

    table.set_header_tap_is_press(true);
    table.set_ctrl_press_is_context(mac_browser());
    table.set_popover_cells(PopoverCells::CutText, cx);
    table.set_popover_cue(
        Some(
            PopoverCue::icon(icons::CHEVRON_DOWN)
                .fade()
                .open_icon(icons::CHEVRON_UP),
        ),
        cx,
    );
    table.set_popover_button(Some(PopoverButton::custom(popover_foot).fill()), cx);
    // The header's arrow, as Headers A draws it (the design's up and down
    // arrows), and a sortable column's at rest the toolbar's Sort icon.
    let drawn = table.set_sort_icons(
        Some(seiza_tall_table::SortIcons::new(
            icons::SORT_UP,
            icons::SORT_DOWN,
            icons::SORT_NONE,
        )),
        cx,
    );
    debug_assert!(drawn, "the sort's icons are embedded");
    // The sorted column's arrow in the accent, as Headers A draws it; the
    // others the table's own (the header's text color, half at rest). Read
    // from the token file every frame, so a theme change follows.
    table.set_sort_colors(
        seiza_tall_table::SortColors::new(
            sorted_arrow,
            |theme| theme.table_head_foreground,
            |theme| theme.table_head_foreground.opacity(0.5),
        ),
        cx,
    );
}

/// The sorted column's arrow: the theme's accent (`--accent`).
fn sorted_arrow(theme: &Theme) -> Hsla {
    Hsla::from(crate::theme::tokens(theme.is_dark()).accent)
}

/// The popover's foot, as the Popover board draws it: one row, "Focus row
/// in panel" in the accent at its left and the key, "Enter", muted at its
/// right (`docs/DECISIONS.md`, "Scope", 2026-11-25: the board's "Open row"
/// renamed). The table's own label draws one text, which can't hold the key.
fn popover_foot(_: &mut gpui_kit::Window, cx: &mut App) -> gpui_kit::AnyElement {
    use gpui_kit::{IntoElement as _, ParentElement as _, Styled as _, div, px};

    let tokens = crate::theme::tokens(cx.global::<Theme>().is_dark());
    let color = |rgba: gpui_kit::Rgba| Hsla::from(rgba);
    div()
        .h(px(30.))
        .w_full()
        .px(px(10.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(20.))
        .border_t_1()
        .border_color(color(tokens.border))
        .bg(color(tokens.surface_raised))
        .cursor_pointer()
        .child(
            div()
                .text_size(px(12.))
                .text_color(color(tokens.accent))
                .child("Focus row in panel"),
        )
        .child(
            div()
                .text_size(px(11.))
                .text_color(color(tokens.foreground_subtle))
                .child("Enter"),
        )
        .into_any_element()
}

/// Whether the page runs in a Mac browser (`navigator.platform`), where
/// Ctrl+click is the reader's right-click.
fn mac_browser() -> bool {
    #[cfg(target_family = "wasm")]
    {
        use wasm_bindgen::JsValue;
        js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("navigator"))
            .and_then(|navigator| js_sys::Reflect::get(&navigator, &JsValue::from_str("platform")))
            .ok()
            .and_then(|platform| platform.as_string())
            .is_some_and(|platform| platform.starts_with("Mac"))
    }
    #[cfg(not(target_family = "wasm"))]
    false
}

/// A column's type, as its badge and the page's lists name it: `number`,
/// `text`, `time`, or `boolean`.
pub fn type_name(info: &ColumnInfo) -> &'static str {
    match info.tall_table_column().kind() {
        ColumnKind::Boolean => "boolean",
        ColumnKind::Date | ColumnKind::Timestamp => "time",
        ColumnKind::Integer { .. } | ColumnKind::Float | ColumnKind::Decimal => "number",
        _ => "text",
    }
}

/// A column's header icon: its type's badge, as the Headers A board draws
/// it (the glyph in the type's color on its tint), which is also its
/// menu's button.
pub fn type_icon(info: &ColumnInfo) -> HeaderIcon {
    type Stops = (&'static str, fn(&Theme) -> Hsla, fn(&Theme) -> Hsla);
    fn tokens(theme: &Theme) -> &'static crate::theme::Tokens {
        crate::theme::tokens(theme.is_dark())
    }
    let (path, color, fill): Stops = match type_name(info) {
        "number" => (
            icons::NUMBER,
            |theme| tokens(theme).type_number.into(),
            |theme| tokens(theme).type_number_tint.into(),
        ),
        "time" => (
            icons::TIME,
            |theme| tokens(theme).type_time.into(),
            |theme| tokens(theme).type_time_tint.into(),
        ),
        // No tint token: the page's 15% of its color (`web/src/frame/bar.tsx`).
        "boolean" => (
            icons::BOOLEAN,
            |theme| tokens(theme).type_boolean.into(),
            |theme| Hsla::from(tokens(theme).type_boolean).opacity(0.15),
        ),
        _ => (
            icons::TEXT,
            |theme| tokens(theme).type_text.into(),
            |theme| tokens(theme).type_text_tint.into(),
        ),
    };
    HeaderIcon::new(path, color).fill(fill)
}

/// The SVGs Tycho draws on the canvas, embedded in the wasm, so a path
/// loads at the call that sets it (the table's rule for its icons): the
/// design's glyphs on a 16 px grid, the text type's "Aa" outlined from IBM
/// Plex Sans SemiBold, since the wasm build has no font for an SVG's text.
pub mod icons {
    use std::borrow::Cow;

    use gpui_kit::SharedString;

    pub const TEXT: &str = "tycho/text.svg";
    pub const NUMBER: &str = "tycho/number.svg";
    pub const TIME: &str = "tycho/time.svg";
    pub const BOOLEAN: &str = "tycho/boolean.svg";
    pub const CHEVRON_DOWN: &str = "tycho/chevron-down.svg";
    pub const CHEVRON_UP: &str = "tycho/chevron-up.svg";
    pub const SORT_UP: &str = "tycho/sort-up.svg";
    pub const SORT_DOWN: &str = "tycho/sort-down.svg";
    pub const SORT_NONE: &str = "tycho/sort-none.svg";

    const ALL: [(&str, &[u8]); 9] = [
        (TEXT, include_bytes!("../assets/icons/text.svg")),
        (NUMBER, include_bytes!("../assets/icons/number.svg")),
        (TIME, include_bytes!("../assets/icons/time.svg")),
        (BOOLEAN, include_bytes!("../assets/icons/boolean.svg")),
        (
            CHEVRON_DOWN,
            include_bytes!("../assets/icons/chevron-down.svg"),
        ),
        (CHEVRON_UP, include_bytes!("../assets/icons/chevron-up.svg")),
        (SORT_UP, include_bytes!("../assets/icons/sort-up.svg")),
        (SORT_DOWN, include_bytes!("../assets/icons/sort-down.svg")),
        (SORT_NONE, include_bytes!("../assets/icons/sort-none.svg")),
    ];

    /// `seiza::Bootstrap`'s asset source.
    #[derive(Clone, Copy, Debug, Default)]
    pub struct Icons;

    impl gpui_kit::AssetSource for Icons {
        fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
            Ok(ALL
                .iter()
                .find(|(name, _)| *name == path)
                .map(|(_, bytes)| Cow::Borrowed(*bytes)))
        }

        fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
            Ok(ALL
                .iter()
                .filter(|(name, _)| name.starts_with(path))
                .map(|(name, _)| SharedString::from(*name))
                .collect())
        }
    }
}

/// A CSV chunk became `table`, holding `rows` more rows, DuckDB holding
/// `memory` bytes after it.
pub fn grow(
    table: &mut RowTable,
    chunk: String,
    rows: u64,
    memory: u64,
    cx: &mut gpui_kit::Context<RowTable>,
) {
    let Source::Csv(chunks) = table.delegate_mut().query_mut() else {
        return;
    };
    chunks.push(chunk, rows);
    chunks.set_memory(memory);
    let total = chunks.rows();
    table.set_rows(total, cx);
}

/// A CSV's load ended (all in, or stopped): it can be filtered and sorted.
pub fn finish(table: &mut RowTable) {
    if let Source::Csv(chunks) = table.delegate_mut().query_mut() {
        chunks.finish();
    }
}

/// A later CSV chunk had values `widened` columns' types couldn't hold, so
/// they're text from here on: `view` is the controller's calls for the
/// file's columns with them widened, its order, widths, and pins kept.
/// Pages already loaded keep their values; new reads cast the earlier
/// chunks' values to text too.
pub fn widen(
    table: &mut RowTable,
    widened: &[String],
    view: crate::view::TableCalls,
    cx: &mut gpui_kit::Context<RowTable>,
) {
    if let Source::Csv(chunks) = table.delegate_mut().query_mut() {
        for column in widened {
            chunks.widen(column);
        }
    }
    view.apply(table, cx);
}

/// Reads a Parquet table's rows from `name` from now on (the same file,
/// registered again), and loads the pages whose reads failed again.
pub fn read_from(table: &mut RowTable, name: String, cx: &mut gpui_kit::Context<RowTable>) {
    if let Source::Parquet(parquet) = table.delegate_mut().query_mut() {
        parquet.file.set_name(name);
    }
    table.retry_failed(cx);
}

/// Publishes what the shown table reports for the scripts, through
/// `tall-table-bridge`: its scrollbar's targets, its probes
/// (`globalThis.__tychoTable`, `__tychoTableLayout`, and `__tychoCells`,
/// which the table reports only while measuring), and (while measuring)
/// the `tycho:viewport-filled` mark and its features' globals: the
/// selection (`__tychoSelection`), the last press (`__tychoClick`), the
/// hidden flags (`__tychoHidden`), the popover's button
/// (`__tychoPopoverButton`), and a header icon's press
/// (`__tychoIconPress`). The table emits these while its frame
/// renders, so a mark set here lands right after the frame is presented.
/// The first-rows mark is the workbench's, which also shows it in the panel.
pub fn publish(event: &TallTableEvent) {
    let measuring = crate::targets::measuring();
    tall_table_bridge::Publish {
        // The mark is what the checks read, so it's set only while
        // measuring (marks are never cleared).
        filled_mark: measuring.then_some(VIEWPORT_FILLED_MARK),
        scrollbar: true,
        probe: Some("__tychoTable"),
        layout: Some("__tychoTableLayout"),
        cells: Some("__tychoCells"),
        // What the table reports of its own features, while measuring.
        selection: measuring.then_some("__tychoSelection"),
        click: measuring.then_some("__tychoClick"),
        hidden: measuring.then_some("__tychoHidden"),
        popover_button: measuring.then_some("__tychoPopoverButton"),
        icon_press: measuring.then_some("__tychoIconPress"),
        ..Default::default()
    }
    .event(event);
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::sync::Arc;

    use arrow::array::{ArrayRef, Int64Array};
    use arrow::ipc::writer::StreamWriter;
    use arrow::record_batch::RecordBatch;
    use futures::channel::oneshot;
    use gpui_kit::{AppContext as _, Entity, TestAppContext};
    use seiza_duckdb::EngineError;
    use seiza_duckdb::arrow::{QueryResult, decode};
    use seiza_duckdb::view::{Copies, Filtered, QueryLoad, Runner, ViewRows, ViewSettings};
    use seiza_tall_table::{
        ColumnKind, Paging, Sort, SortDirection, TallTableColumn, TallTableEvent, TallTableState,
    };

    use super::{Built, Over, Rows, SORT_ASKED, Source, Stored, land, sort_to};

    type Answer = Result<QueryResult, EngineError>;

    /// A copy's `CREATE` held back: its id, its SQL, where its answer goes.
    type Held = (usize, String, oneshot::Sender<Answer>);

    fn ints(name: &str, values: Vec<Option<i64>>) -> QueryResult {
        let column = Arc::new(Int64Array::from(values)) as ArrayRef;
        let batch = RecordBatch::try_from_iter(vec![(name, column)]).unwrap();
        let mut out = Vec::new();
        let mut writer = StreamWriter::try_new(&mut out, &batch.schema()).unwrap();
        writer.write(&batch).unwrap();
        writer.finish().unwrap();
        drop(writer);
        decode(out).unwrap()
    }

    /// DuckDB as the view's builds meet it: a sort's copy held until the
    /// test releases it, an index built at once with `index_rows` rows,
    /// the memory read small, anything else answered with nothing.
    #[derive(Clone, Default)]
    struct Fake {
        sent: Rc<RefCell<Vec<String>>>,
        held: Rc<RefCell<Vec<Held>>>,
        cancelled: Rc<RefCell<Vec<String>>>,
        index_rows: Rc<Cell<i64>>,
    }

    impl Fake {
        /// The copies still building, by their `CREATE`.
        fn building(&self) -> Vec<String> {
            self.held
                .borrow()
                .iter()
                .map(|(_, sql, _)| sql.clone())
                .collect()
        }

        /// Builds the oldest copy still building, of `rows` rows.
        fn release(&self, rows: i64) {
            let (_, _, answer) = self.held.borrow_mut().remove(0);
            let _ = answer.send(Ok(ints("Count", vec![Some(rows)])));
        }
    }

    impl Runner for Fake {
        type Id = usize;

        fn query(&self, sql: &str) -> (usize, QueryLoad) {
            let id = self.sent.borrow().len();
            self.sent.borrow_mut().push(sql.to_owned());
            if sql.starts_with("CREATE TABLE") && sql.contains(" AS SELECT * FROM") {
                let (sender, receiver) = oneshot::channel();
                self.held.borrow_mut().push((id, sql.to_owned(), sender));
                return (
                    id,
                    Box::pin(async move { receiver.await.unwrap_or(Err(EngineError::Cancelled)) }),
                );
            }
            let answer = if sql == seiza_duckdb::sql::MEMORY_SQL {
                ints("bytes", vec![Some(10)])
            } else if sql.starts_with("CREATE TABLE") {
                ints("Count", vec![Some(self.index_rows.get())])
            } else {
                ints("x", vec![])
            };
            (id, Box::pin(async move { Ok(answer) }))
        }

        fn cancel(&self, id: usize) {
            let mut held = self.held.borrow_mut();
            if let Some(at) = held.iter().position(|(held, ..)| *held == id) {
                let (_, sql, sender) = held.remove(at);
                self.cancelled.borrow_mut().push(sql);
                let _ = sender.send(Err(EngineError::Cancelled));
            }
        }
    }

    #[expect(
        non_snake_case,
        reason = "a constant's name, but `Sort::new` isn't const"
    )]
    fn BY_MASS() -> Sort {
        Sort::new(1, SortDirection::Descending)
    }

    #[expect(
        non_snake_case,
        reason = "a constant's name, but `Sort::new` isn't const"
    )]
    fn BY_NAME() -> Sort {
        Sort::new(0, SortDirection::Ascending)
    }

    struct Bench {
        fake: Fake,
        table: Entity<TallTableState<Rows<Fake>>>,
        /// What `on_built` told, in order.
        told: Rc<RefCell<Vec<Built>>>,
        /// The sorts the table took (`Sorted`).
        sorted: Rc<RefCell<Vec<Vec<Sort>>>>,
    }

    /// A table of 100 rows over a stored table whose count is column
    /// `count`, its view sharing copies as the workbench's do.
    fn bench(cx: &mut TestAppContext, count: usize) -> Bench {
        cx.update(seiza_tall_table::init);
        let fake = Fake::default();
        let mut view = ViewRows::new(
            fake.clone(),
            Source::Stored(Stored {
                table: "view.t".into(),
                rows: 100,
                paint: None,
                repeated: 0,
                count,
            }),
            vec!["name".into(), "mass".into(), "kind".into()],
            ViewSettings {
                database: "view".into(),
                prefix: String::new(),
                memory_budget: 1 << 40,
            },
        );
        view.share_copies(Copies::default());
        let mut rows = Rows::new(view);
        let told = Rc::new(RefCell::new(Vec::new()));
        let telling = told.clone();
        rows.on_built(move |built, _| telling.borrow_mut().push(built));
        let columns = vec![
            TallTableColumn::new("name", ColumnKind::Text).sortable(true),
            TallTableColumn::new("mass", ColumnKind::Float).sortable(true),
            TallTableColumn::new("kind", ColumnKind::Text).sortable(true),
        ];
        let table = cx.new(|cx| TallTableState::new(rows, columns, 100, Paging::default(), cx));
        let sorted = Rc::new(RefCell::new(Vec::new()));
        let sorting = sorted.clone();
        cx.update(|cx| {
            cx.subscribe(&table, move |_, event, _| {
                if let TallTableEvent::Sorted(keys) = event {
                    sorting.borrow_mut().push(keys.clone());
                }
            })
            .detach();
        });
        Bench {
            fake,
            table,
            told,
            sorted,
        }
    }

    impl Bench {
        /// The table's sort.
        fn sort(&self, cx: &mut TestAppContext) -> Vec<Sort> {
            self.table.read_with(cx, |table, _| table.sort().to_vec())
        }

        /// Lands what was told last, as the workbench does.
        fn land_told(&self, cx: &mut TestAppContext) {
            let built = self.told.borrow().last().cloned().unwrap();
            self.table
                .update(cx, |table, cx| land(table, &built, cx))
                .unwrap();
            cx.run_until_parked();
        }

        /// Sorts the table by `key` as an arrow's press does, its copy
        /// built and landed.
        fn sorted_by(&self, key: Sort, rows: i64, cx: &mut TestAppContext) {
            let asked = self
                .table
                .update(cx, |table, cx| table.set_sort(vec![key], cx));
            assert_eq!(asked.unwrap_err().message, SORT_ASKED);
            cx.run_until_parked();
            assert!(
                self.table
                    .read_with(cx, |table, _| super::sort_waits(table))
            );
            self.fake.release(rows);
            cx.run_until_parked();
            self.land_told(cx);
            assert_eq!(self.sort(cx), [key]);
            assert!(
                !self
                    .table
                    .read_with(cx, |table, _| super::sort_waits(table))
            );
        }

        /// An index of the view's rows over `where_sql`, of `rows` rows,
        /// not yet given to the view.
        fn filter(&self, where_sql: &str, rows: i64, cx: &mut TestAppContext) -> Filtered {
            self.fake.index_rows.set(rows);
            let job = self.table.read_with(cx, |table, _| {
                table
                    .delegate()
                    .view()
                    .filter_job(where_sql.into())
                    .unwrap()
            });
            cx.foreground_executor()
                .block_on(job.run())
                .unwrap()
                .unwrap()
        }
    }

    #[gpui_kit::test]
    fn the_sort_chip_names_an_arrows_sort_while_its_copy_builds(cx: &mut TestAppContext) {
        use crate::filter::Direction;
        let bench = bench(cx, 9);
        let chip = |controller, cx: &mut TestAppContext| {
            bench
                .table
                .read_with(cx, |table, _| super::sort_chip(table, controller))
        };
        // An arrow's press on an unsorted view: the controller has no sort
        // until it lands, and the chip names the one asked.
        let asked = bench
            .table
            .update(cx, |table, cx| table.set_sort(vec![BY_MASS()], cx));
        assert_eq!(asked.unwrap_err().message, SORT_ASKED);
        cx.run_until_parked();
        assert_eq!(chip(None, cx), (Some((1, Direction::Desc)), true));
        // Under another sort, the asked one still, not the controller's.
        assert_eq!(
            chip(Some((0, Direction::Asc)), cx),
            (Some((1, Direction::Desc)), true)
        );
        bench.fake.release(100);
        cx.run_until_parked();
        bench.land_told(cx);
        // Landed: the controller's, at rest.
        assert_eq!(
            chip(Some((1, Direction::Desc)), cx),
            (Some((1, Direction::Desc)), false)
        );
        assert_eq!(chip(None, cx), (None, false));
    }

    #[gpui_kit::test]
    fn a_filter_applied_under_a_sort_keeps_the_sort(cx: &mut TestAppContext) {
        let bench = bench(cx, 9);
        bench.sorted_by(BY_MASS(), 100, cx);
        // The filter's rows asked with the sort: the rows on screen and
        // their sort stay until the copy over the new rows is built. The
        // filter's chip waits, not the sort's.
        let filter = bench.filter("mass > 1", 40, cx);
        bench.table.update(cx, |table, cx| {
            table
                .delegate_mut()
                .ask_rows(Some(filter.clone()), Some(BY_MASS()), cx)
                .unwrap();
        });
        cx.run_until_parked();
        assert!(
            !bench
                .table
                .read_with(cx, |table, _| super::sort_waits(table))
        );
        assert_eq!(bench.sort(cx), [BY_MASS()]);
        assert_eq!(bench.table.read_with(cx, |table, _| table.rows()), 100);
        bench.fake.release(40);
        cx.run_until_parked();
        assert_eq!(
            bench.told.borrow().last(),
            Some(&Built {
                sort: Some(BY_MASS()),
                over: Over::Rows(Some(filter.clone())),
                result: Ok(()),
            })
        );
        // Landed: the rows and the sort in one update, the sort never
        // cleared (`replace_rows` asks it again and finds its copy).
        bench.land_told(cx);
        assert_eq!(bench.sort(cx), [BY_MASS()]);
        assert_eq!(bench.table.read_with(cx, |table, _| table.rows()), 40);
        assert!(!bench.sorted.borrow().iter().any(Vec::is_empty));
        assert!(bench.table.read_with(cx, |table, _| {
            table.delegate().view().built().index == Some(filter.table())
        }));
        // The way the prototype went, the rows replaced before their copy:
        // the source refuses the sort after the update, and the table
        // clears it.
        let other = bench.filter("mass > 2", 30, cx);
        bench.table.update(cx, |table, cx| {
            table.delegate_mut().view_mut().set_filter(Some(other));
            table.replace_rows(30, seiza_tall_table::ViewAt::Top, cx);
        });
        cx.run_until_parked();
        assert_eq!(bench.sort(cx), []);
    }

    #[gpui_kit::test]
    fn a_filter_changed_while_a_sort_builds_asks_the_new_rows_copy(cx: &mut TestAppContext) {
        let bench = bench(cx, 9);
        let asked = bench
            .table
            .update(cx, |table, cx| table.set_sort(vec![BY_MASS()], cx));
        assert_eq!(asked.unwrap_err().message, SORT_ASKED);
        cx.run_until_parked();
        let first = bench.fake.building();
        assert_eq!(first.len(), 1);
        // A filter changed meanwhile: the same sort over other rows is
        // another copy, and the first is given up.
        let filter = bench.filter("mass > 1", 40, cx);
        bench.table.update(cx, |table, cx| {
            table
                .delegate_mut()
                .ask_rows(Some(filter.clone()), Some(BY_MASS()), cx)
                .unwrap();
        });
        cx.run_until_parked();
        assert_eq!(*bench.fake.cancelled.borrow(), first);
        let building = bench.fake.building();
        assert_eq!(building.len(), 1);
        assert_ne!(building, first);
        bench.fake.release(40);
        cx.run_until_parked();
        // Told once, of the new rows; never of the copy given up.
        assert_eq!(bench.told.borrow().len(), 1);
        assert_eq!(
            bench.told.borrow()[0].over,
            Over::Rows(Some(filter.clone()))
        );
        bench.land_told(cx);
        assert_eq!(bench.sort(cx), [BY_MASS()]);
        assert_eq!(bench.table.read_with(cx, |table, _| table.rows()), 40);
        // An arrow pressed while rows wait takes them with it; a clear
        // lands them at once, with no sort.
        let more = bench.filter("mass > 2", 30, cx);
        bench.table.update(cx, |table, cx| {
            table
                .delegate_mut()
                .ask_rows(Some(more.clone()), Some(BY_MASS()), cx)
                .unwrap();
            let pressed = table.set_sort(vec![BY_NAME()], cx);
            assert_eq!(pressed.unwrap_err().message, SORT_ASKED);
            assert_eq!(
                table.delegate().asked(),
                Some((Some(BY_NAME()), Over::Rows(Some(more.clone()))))
            );
            let cleared = table.set_sort(Vec::new(), cx);
            assert_eq!(cleared.unwrap_err().message, SORT_ASKED);
        });
        cx.run_until_parked();
        assert_eq!(
            bench.told.borrow().last(),
            Some(&Built {
                sort: None,
                over: Over::Rows(Some(more)),
                result: Ok(()),
            })
        );
        bench.land_told(cx);
        assert_eq!(bench.sort(cx), []);
        assert_eq!(bench.table.read_with(cx, |table, _| table.rows()), 30);
    }

    /// Asks `key` of the table as the controller does, its copy left
    /// building.
    fn ask(bench: &Bench, key: Sort, cx: &mut TestAppContext) {
        let asked = bench
            .table
            .update(cx, |table, cx| sort_to(table, vec![key], true, cx));
        assert_eq!(asked.unwrap().message, SORT_ASKED);
        cx.run_until_parked();
        assert_eq!(bench.fake.building().len(), 1);
    }

    /// The sort asked was given up: its copy cancelled, nothing told, and
    /// nothing lands.
    fn given_up(bench: &Bench, told: usize, cx: &mut TestAppContext) {
        cx.run_until_parked();
        assert!(bench.fake.building().is_empty());
        assert_eq!(bench.fake.cancelled.borrow().len(), 1);
        assert_eq!(bench.told.borrow().len(), told);
        assert_eq!(
            bench
                .table
                .read_with(cx, |table, _| table.delegate().asked()),
            None
        );
    }

    #[gpui_kit::test]
    fn a_sort_cleared_while_its_copy_builds_never_lands(cx: &mut TestAppContext) {
        let bench = bench(cx, 9);
        ask(&bench, BY_MASS(), cx);
        // The table has no sort: the clear changes nothing in it.
        let cleared = bench
            .table
            .update(cx, |table, cx| sort_to(table, Vec::new(), true, cx));
        assert!(cleared.is_none());
        given_up(&bench, 0, cx);
        assert_eq!(bench.sort(cx), []);
    }

    #[gpui_kit::test]
    fn a_sort_back_to_the_one_on_screen_gives_up_the_one_asked(cx: &mut TestAppContext) {
        let bench = bench(cx, 9);
        bench.sorted_by(BY_NAME(), 100, cx);
        ask(&bench, BY_MASS(), cx);
        let back = bench
            .table
            .update(cx, |table, cx| sort_to(table, vec![BY_NAME()], true, cx));
        assert!(back.is_none());
        given_up(&bench, 1, cx);
        assert_eq!(bench.sort(cx), [BY_NAME()]);
    }

    #[gpui_kit::test]
    fn a_groupings_count_order_gives_up_the_sort_asked(cx: &mut TestAppContext) {
        // Its count is `mass`: by it, most first, is its stored order.
        let bench = bench(cx, 1);
        ask(&bench, BY_NAME(), cx);
        let counted = bench
            .table
            .update(cx, |table, cx| sort_to(table, vec![BY_MASS()], true, cx));
        assert!(counted.is_none());
        given_up(&bench, 0, cx);
        assert_eq!(bench.sort(cx), [BY_MASS()]);
    }

    #[gpui_kit::test]
    fn rows_asked_in_a_groupings_own_order_build_no_copy(cx: &mut TestAppContext) {
        // Its count is `mass`: by it, most first, is its stored order.
        let bench = bench(cx, 1);
        let filter = bench.filter("mass > 1", 40, cx);
        bench.table.update(cx, |table, cx| {
            table
                .delegate_mut()
                .ask_rows(Some(filter.clone()), Some(BY_MASS()), cx)
                .unwrap();
        });
        cx.run_until_parked();
        assert!(bench.fake.building().is_empty());
        assert!(
            !bench
                .fake
                .sent
                .borrow()
                .iter()
                .any(|sql| sql.contains(" AS SELECT * FROM"))
        );
        assert_eq!(bench.told.borrow().len(), 1);
        bench.land_told(cx);
        assert_eq!(bench.sort(cx), [BY_MASS()]);
        assert_eq!(bench.table.read_with(cx, |table, _| table.rows()), 40);
    }

    #[gpui_kit::test]
    fn the_count_arrow_while_rows_wait_lands_them_in_its_order(cx: &mut TestAppContext) {
        let bench = bench(cx, 1);
        let filter = bench.filter("mass > 1", 40, cx);
        bench.table.update(cx, |table, cx| {
            table
                .delegate_mut()
                .ask_rows(Some(filter.clone()), Some(BY_NAME()), cx)
                .unwrap();
        });
        cx.run_until_parked();
        assert_eq!(bench.fake.building().len(), 1);
        // The count's arrow: the rows go on waiting, in its order, which
        // needs no copy, so they're told at once.
        let pressed = bench
            .table
            .update(cx, |table, cx| table.set_sort(vec![BY_MASS()], cx));
        assert_eq!(pressed.unwrap_err().message, SORT_ASKED);
        cx.run_until_parked();
        assert!(bench.fake.building().is_empty());
        assert_eq!(
            bench.told.borrow().last(),
            Some(&Built {
                sort: Some(BY_MASS()),
                over: Over::Rows(Some(filter)),
                result: Ok(()),
            })
        );
        bench.land_told(cx);
        assert_eq!(bench.sort(cx), [BY_MASS()]);
        assert_eq!(bench.table.read_with(cx, |table, _| table.rows()), 40);
    }

    #[gpui_kit::test]
    fn rows_whose_sort_is_refused_as_they_land_come_without_it(cx: &mut TestAppContext) {
        let bench = bench(cx, 9);
        let filter = bench.filter("mass > 1", 40, cx);
        bench.table.update(cx, |table, cx| {
            table
                .delegate_mut()
                .ask_rows(Some(filter.clone()), Some(BY_NAME()), cx)
                .unwrap();
        });
        cx.run_until_parked();
        bench.fake.release(40);
        cx.run_until_parked();
        // Its stored table is being made again as they land: the sort is
        // refused, the rows and the view's filter still come together.
        bench.table.update(cx, |table, _| {
            if let Source::Stored(stored) = table.delegate_mut().query_mut() {
                stored.table.clear();
            }
        });
        let built = bench.told.borrow().last().cloned().unwrap();
        let landed = bench.table.update(cx, |table, cx| land(table, &built, cx));
        assert_eq!(landed.unwrap_err().message, super::MAKING);
        cx.run_until_parked();
        assert_eq!(bench.sort(cx), []);
        assert_eq!(bench.table.read_with(cx, |table, _| table.rows()), 40);
        assert!(bench.table.read_with(cx, |table, _| {
            table.delegate().view().built().index == Some(filter.table())
        }));
    }

    #[gpui_kit::test]
    fn another_sort_refused_gives_up_the_one_asked(cx: &mut TestAppContext) {
        let bench = bench(cx, 9);
        ask(&bench, BY_MASS(), cx);
        // Its stored table is being made again: any sort is refused now.
        bench.table.update(cx, |table, _| {
            if let Source::Stored(stored) = table.delegate_mut().query_mut() {
                stored.table.clear();
            }
        });
        let refused = bench
            .table
            .update(cx, |table, cx| sort_to(table, vec![BY_NAME()], true, cx));
        assert_eq!(refused.unwrap().message, super::MAKING);
        given_up(&bench, 0, cx);
        assert_eq!(bench.sort(cx), []);
    }

    #[gpui_kit::test]
    fn an_arrows_sort_landed_while_parked_is_taken_by_its_controller(cx: &mut TestAppContext) {
        use crate::filter::Direction;
        use crate::view::{Controller, SourceKind, SourceView};
        use seiza_duckdb::sql::ColumnInfo;

        let bench = bench(cx, 9);
        let mut controller = Controller::of_file(
            SourceView {
                kind: SourceKind::Parquet,
                name: "t.parquet".into(),
                rows: 100,
            },
            &[
                ColumnInfo::new("name", "VARCHAR"),
                ColumnInfo::new("mass", "DOUBLE"),
                ColumnInfo::new("kind", "VARCHAR"),
            ],
        );
        // An arrow's press: the controller knows nothing of it until the
        // table takes it. Parked, no one hears its `Sorted`.
        bench.sorted_by(BY_MASS(), 100, cx);
        assert_eq!(controller.sort(), None);
        // Shown again, the workbench asks whether one landed, and the
        // controller takes the table's sort.
        let (landed, sort) = bench.table.read_with(cx, |table, _| {
            (table.delegate().take_landed(), table.sort().to_vec())
        });
        assert!(landed);
        assert!(controller.take(&TallTableEvent::Sorted(sort), &[0, 1, 2], 0));
        assert_eq!(controller.sort(), Some((1, Direction::Desc)));
        // Asked once; and a sort the controller asks since is ahead of it.
        assert!(
            !bench
                .table
                .read_with(cx, |table, _| table.delegate().take_landed())
        );
        bench.sorted_by(BY_NAME(), 100, cx);
        bench.table.update(cx, |table, cx| {
            sort_to(table, vec![BY_NAME()], true, cx);
        });
        assert!(
            !bench
                .table
                .read_with(cx, |table, _| table.delegate().take_landed())
        );
    }
}
