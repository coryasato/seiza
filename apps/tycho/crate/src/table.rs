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

use crate::view_rows::{
    EngineRunner, FilterHandle, Filtered, PreparedSort, RowSource, Runner, ViewRequest, ViewRows,
    ViewSettings,
};
use gpui_kit::component::Theme;
use gpui_kit::{App, Hsla};
use seiza_duckdb::arrow::QueryResult;
use seiza_duckdb::sql::ColumnInfo;
use seiza_duckdb::tall_table::{PageQuery, ParquetFile};
use seiza_tall_table::{
    CellValue, ColumnKind, HeaderIcon, PageError, PageLoad, TallTableDelegate, TallTableEvent,
    TallTablePage, TallTableState,
};

pub use seiza_tall_table::init;

use crate::consent::Ledger;
use crate::rows::JobId;

pub mod ask;

/// Where the table's rows come from.
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    /// A registered Parquet file, read where it lies.
    Parquet(Parquet),
    /// A CSV's or a JSON Lines file's chunk tables, growing while it loads
    /// (`crate::chunked`).
    Chunks(crate::chunked::Chunks),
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
    /// A pivot's cells of numbers, by column: each filled by its size,
    /// `ln(1 + |v|) / ln(1 + the largest |cell|)`, one hue, a negative
    /// value by how far it is from zero (`docs/DECISIONS.md`, "Scope",
    /// 2026-12-06). A zero has no fill: it's muted.
    pub shade: Vec<bool>,
    /// A text key's column, by index: an odd value is drawn in quotes, and
    /// copied and shown whole so too (`docs/DECISIONS.md`, "Scope",
    /// 2026-12-23). The app reads the value itself ([`Rows::loaded`]).
    pub listed: Vec<bool>,
    /// The largest cell from zero, read when the table was stored: a
    /// filter on the view since leaves the scale as it was.
    pub cell: f64,
}

/// A table's delegate that can be told how its pages read: whether a
/// pivot's cells are shaded (the view's switch), its pages answering no
/// fill while they aren't; and what its pages read in place of its nested
/// columns (`crate::nested::replace`).
pub trait Paged {
    /// Whether it changed.
    fn set_shade(&mut self, _on: bool) -> bool {
        false
    }

    /// Its pages from now on read their columns through `texts`
    /// (`ViewRows::set_texts`).
    fn set_texts(&mut self, _texts: Option<String>) {}

    /// What a sort of each of its columns orders by from now on, by index
    /// (`ViewRows::set_sorted`).
    fn set_sorted(&mut self, _sorted: Vec<crate::filter::Sorted>) {}

    /// Its columns' SQL names, by index, are `names` now: columns added
    /// after the file's own (a JSON Lines file's late keys,
    /// `crate::view::Controller::retype`), which a sort and a find name by
    /// their index (`ViewRows::set_columns`).
    fn set_names(&mut self, _names: Vec<String>) {}
}

impl<R: Runner> Paged for Rows<R> {
    fn set_shade(&mut self, on: bool) -> bool {
        self.shade.replace(on) != on
    }

    fn set_texts(&mut self, texts: Option<String>) {
        self.query.set_texts(texts);
    }

    fn set_sorted(&mut self, sorted: Vec<crate::filter::Sorted>) {
        self.query.set_sorted(sorted);
    }

    fn set_names(&mut self, names: Vec<String>) {
        self.query.set_columns(names);
    }
}

impl Paint {
    /// Cell `row`, `column` of `page`'s paint, a pivot's cells shaded if
    /// `shade`.
    pub fn cell(
        &self,
        page: &QueryResult,
        row: usize,
        column: usize,
        shade: bool,
    ) -> seiza_tall_table::CellPaint {
        let mut paint = seiza_tall_table::CellPaint::default();
        let value = page.value(row, column).and_then(number);
        if shade
            && self.shade.get(column) == Some(&true)
            && let Some(value) = value
            && value != 0.0
            && self.cell > 0.0
        {
            paint.fill = Some((value.abs().ln_1p() / self.cell.ln_1p()).clamp(0.0, 1.0) as f32);
        }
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
/// Why a view whose rows couldn't be made isn't sorted (its controller's
/// `unsortable`, said as "Couldn't sort: …").
pub const UNMADE: &str = "this view's rows couldn't be made";

impl Stored {
    fn page_sql(&self, rows: Range<u64>) -> String {
        if self.table.is_empty() {
            return crate::view_rows::NO_ROWS.into();
        }
        format!(
            "SELECT * FROM {} WHERE rowid >= {} AND rowid < {} ORDER BY rowid",
            self.table, rows.start, rows.end
        )
    }

    fn numbered_sql(&self, rows: Option<Range<u64>>) -> String {
        use crate::view_rows::ROW;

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

/// A registered Parquet file, with what its footer said. Its SQL name is
/// reached only through a [`crate::consent::Read`] ([`Parquet::name`]):
/// a reader that names the file went through the ledger, and the engine's
/// own reads, a page's and a build's, through its two doors
/// (`crate::consent`).
#[derive(Debug, Clone, PartialEq)]
pub struct Parquet {
    file: ParquetFile,
    pub rows: u64,
    pub bytes: Option<u64>,
    /// Read from another site by range: a dragged thumb rests longer
    /// before its pages are read ([`REMOTE_DRAG_SETTLE`]).
    pub remote: bool,
    /// A remote file's row groups and column chunks, from its footer: a
    /// filtered view's page past the line is held for the visitor's press
    /// ([`ask`]). None for any other file, or where the footer wasn't read.
    pub layout: Option<Rc<crate::fetch::Layout>>,
}

impl Parquet {
    pub fn new(
        name: impl Into<String>,
        rows: u64,
        bytes: Option<u64>,
        remote: bool,
        layout: Option<Rc<crate::fetch::Layout>>,
    ) -> Self {
        Self {
            file: ParquetFile::new(name),
            rows,
            bytes,
            remote,
            layout,
        }
    }

    /// Its SQL name, for a read the ledger granted.
    pub fn name(&self, _: &crate::consent::Read) -> &str {
        self.file.name()
    }

    /// Registered again under `name` (a failed read's, a recovery's).
    pub fn set_name(&mut self, name: String) {
        self.file.set_name(name);
    }

    /// Whether `other` is registered under the same name: no read.
    pub fn same_file(&self, other: &Parquet) -> bool {
        self.file.name() == other.file.name()
    }
}

/// How long a dragged thumb rests before a remote file's pages are read
/// (the table's own, 80 ms, for any other source): at 80 ms a drag's rests
/// of 150 ms each left a read behind over "Fast 4G" (`docs/DECISIONS.md`,
/// "Scope", 2026-12-10, "What a remote read holds…").
pub const REMOTE_DRAG_SETTLE: std::time::Duration = std::time::Duration::from_millis(250);

/// The largest Parquet file Tycho sorts: a sort copies the rows in view
/// into memory, reading the whole file whatever the filter keeps (the
/// asteroids' 108 MiB in 7.5–8 s, a 1.1 M-row filter of their 970 MiB in
/// 21 s; `docs/DECISIONS.md`, "Table and paging", 2026-11-26).
pub const SORT_LIMIT: u64 = 256 << 20;

/// Why a Parquet file of `bytes` isn't sorted: none up to [`SORT_LIMIT`].
pub fn parquet_sort_refusal(bytes: u64) -> Option<String> {
    use crate::remote::mb;
    (bytes > SORT_LIMIT).then(|| {
        format!(
            "Sorting reads the whole file into memory, and Tycho sorts Parquet files up to {}: this one is {}",
            mb(SORT_LIMIT),
            mb(bytes)
        )
    })
}

/// Why `step` waits while a file loads, one pattern that names it
/// (`docs/DECISIONS.md`, "Scope", 2026-12-22, "While a file loads…"): "Still
/// loading. You can export when it's done."
pub fn still_loading(step: &str) -> String {
    format!("Still loading. You can {step} when it's done.")
}

/// A filter's and a sort's step in it (why they wait: `docs/DECISIONS.md`,
/// "Table and paging", 2026-11-26).
pub const SORT_AND_FILTER: &str = "sort and filter";

/// "New view"'s and "Duplicate"'s step in it.
pub const ADD_A_VIEW: &str = "add a view";

/// The in-memory database the view's indexes and copies are written to,
/// attached by the lockdown.
pub const VIEW_DATABASE: &str = "tycho_view";

/// Attaches [`VIEW_DATABASE`]: compressed, as the CSV's tables are.
pub const VIEW_ATTACH_SQL: &str = "ATTACH IF NOT EXISTS ':memory:' AS tycho_view (COMPRESS)";

/// Lets go of a [`VIEW_DATABASE`] a checkpoint ended, every table in it gone
/// already, so an empty one can be attached under its name. Taken under the
/// lock, as the attach is.
pub const VIEW_DETACH_SQL: &str = "DETACH tycho_view";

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
            Self::Chunks(chunks) => per_row(chunks.memory(), chunks.rows()),
            Self::Stored(_) => 0,
        }
    }
}

impl PageQuery for Source {
    fn page_sql(&self, rows: Range<u64>) -> String {
        match self {
            Self::Parquet(parquet) => parquet.file.page_sql(rows),
            Self::Chunks(chunks) => chunks.page_sql(rows),
            Self::Stored(stored) => stored.page_sql(rows),
        }
    }
}

impl RowSource for Source {
    fn numbered_sql(&self, rows: Option<Range<u64>>) -> String {
        match self {
            Self::Parquet(parquet) => parquet.file.numbered_sql(rows),
            Self::Chunks(chunks) => chunks.numbered_sql(rows),
            Self::Stored(stored) => stored.numbered_sql(rows),
        }
    }

    fn rows(&self) -> u64 {
        match self {
            Self::Parquet(parquet) => parquet.rows,
            Self::Chunks(chunks) => chunks.rows(),
            Self::Stored(stored) => stored.rows,
        }
    }

    /// A Parquet file's rows stay its rows under a new name (`set_name`:
    /// a failed read's registration again, the recovery's of a file that
    /// didn't change), so a sort's copy of them is read on. A CSV read
    /// again or a table made again are other rows: their SQL, which names
    /// their new tables.
    fn rows_id(&self) -> String {
        match self {
            Self::Parquet(parquet) => format!("parquet {} rows", parquet.rows),
            Self::Chunks(chunks) => chunks.numbered_sql(None),
            Self::Stored(stored) => stored.numbered_sql(None),
        }
    }

    /// A remote file's filtered slice is read by its rows: one range
    /// between its first and last row fetches every row group between
    /// (`docs/DECISIONS.md`, "Scope", 2026-12-11, "A filtered view's page
    /// on a remote file…"). A local file keeps the range, read off no
    /// network.
    fn reads_by_rows(&self) -> bool {
        matches!(self, Self::Parquet(parquet) if parquet.remote)
    }

    fn listed_sql(&self, rows: &[u64]) -> String {
        match self {
            Self::Parquet(parquet) => parquet.file.listed_sql(rows),
            // Never asked (only a remote file reads by rows): the range.
            Self::Chunks(chunks) => match (rows.first(), rows.last()) {
                (Some(&first), Some(&last)) => chunks.numbered_sql(Some(first..last + 1)),
                _ => chunks.numbered_sql(Some(0..0)),
            },
            Self::Stored(stored) => match (rows.first(), rows.last()) {
                (Some(&first), Some(&last)) => stored.numbered_sql(Some(first..last + 1)),
                _ => stored.numbered_sql(Some(0..0)),
            },
        }
    }

    fn busy(&self) -> Option<String> {
        match self {
            Self::Chunks(chunks) if chunks.loading() => Some(still_loading(SORT_AND_FILTER)),
            Self::Stored(stored) if stored.table.is_empty() => Some(MAKING.into()),
            _ => None,
        }
    }

    /// A Parquet file's past [`SORT_LIMIT`], for its time. Any other's copy
    /// is judged at its turn, by its peak (`crate::peak`).
    fn refuse_sort(&self, _rows: u64) -> Option<String> {
        match self {
            Self::Parquet(parquet) => parquet_sort_refusal(parquet.bytes?),
            Self::Chunks(_) | Self::Stored(_) => None,
        }
    }
}

/// The view's settings for view `view` of open `open`: its database, its
/// tables' names its own (`f<open>_v<n>` for All rows, `f<open>_w<view>_v<n>`
/// for another view, as a CSV's tables are its schema `f<open>`).
pub fn view_settings(open: u64, view: crate::views::ViewId) -> ViewSettings {
    ViewSettings {
        database: VIEW_DATABASE.into(),
        prefix: if view == crate::views::ALL_ROWS {
            format!("f{open}_")
        } else {
            format!("f{open}_w{view}_")
        },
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
/// "Table and paging", 2026-11-24).
///
/// It is also where a view's rows' builds are kept until the table reads
/// them (`crate::rows`, whose machine decides everything about them): each
/// job's index or sort's copy by its [`JobId`], built off the table, the
/// rows on screen kept meanwhile (`docs/DECISIONS.md`, "Scope",
/// 2026-12-01), told as it comes in ([`Rows::on_built`]), and given to the
/// table in one update ([`land`]). Nothing is decided here: a job
/// forgotten twice does nothing the second time, and a header arrow's
/// press is told ([`Rows::on_arrow`]) and refused ([`SORT_ASKED`]), the
/// table's order left as it is until the machine lands it.
/// Generic over the runner for the native tests; the app's is the engine.
pub struct Rows<R: Runner = EngineRunner> {
    query: ViewRows<Source, R>,
    /// By each page's first row: the pages read for it, a reload's and a
    /// copy's beside the cached one, until each is dropped.
    loaded: Rc<RefCell<BTreeMap<u64, Vec<Weak<QueryResult>>>>>,
    /// What each job out for the view's rows made or waits on, until the
    /// table takes it or it's forgotten.
    held: Rc<RefCell<BTreeMap<JobId, Held<R>>>>,
    /// Told once a job's copy is built (or failed).
    on_built: Option<CopyBuilt>,
    /// Told a header arrow's press.
    on_arrow: Option<ArrowPressed>,
    /// The sort the table was last given ([`land`]): told it again (the
    /// table's `replace_rows`), the source takes it; any other is an
    /// arrow's press.
    reads: Vec<seiza_tall_table::Sort>,
    /// Whether a pivot's cells are shaded, shared with every page read.
    shade: Rc<Cell<bool>>,
    /// A remote file's filtered pages held for the press, and what was
    /// allowed ([`ask`]).
    asking: Rc<RefCell<ask::Asking<Asker>>>,
    /// Told after a page is held or lets go: the frame's ask changed.
    on_asking: Option<AskingChanged>,
    /// The one-row reads asked of the ledger ([`Rows::read`],
    /// [`Rows::read_beside`]): the last one's name.
    reading: u64,
    /// [`Rows::read`]'s last, which the next lets go while it's held.
    row_read: Option<Asker>,
    /// The Row tab's read out ([`Rows::read_beside`], [`Rows::read_whole`]):
    /// its request, and its name where the ledger is asked.
    tab_read: Option<(ViewRequest, Option<Asker>)>,
    /// How many times the table's rows were replaced ([`land`], [`lose`],
    /// [`replace`]): a row's number read before one and answered after it
    /// names another row.
    replaced: u64,
}

/// The workbench's ledger, which every table it makes asks
/// (`crate::consent`): set as the workbench is made.
pub struct Ledgers(pub Ledger);

impl gpui_kit::Global for Ledgers {}

/// A read the ledger is asked for: a page the table asked for, or one
/// row the row view did ([`Rows::read`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asker {
    Page(ViewRequest),
    Row(u64),
}

/// What a job holds.
enum Held<R: Runner> {
    /// Its index builds: this cancels it.
    Building(FilterHandle<R>),
    /// Its index, built.
    Index(Filtered),
    /// Its sort's copy, building or built.
    Copy(PreparedSort<R>),
    /// Its sort is the source's own order: no copy.
    Own,
}

/// The rows a job's copy is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyOf {
    /// Those the table draws.
    OnScreen,
    /// Rows that replace them: the index this job built.
    Index(JobId),
    /// Rows that replace them: every row of the source.
    EveryRow,
}

/// Where the rows the table takes come from ([`land`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taking {
    /// Those it draws already: only the sort changes.
    OnScreen,
    /// The index this job built.
    Index(JobId),
    /// Every row of the source.
    EveryRow,
}

/// Hears a page held for the press, or let go.
type AskingChanged = Rc<dyn Fn(&mut App)>;

/// Hears a job's copy come out: built, or why it couldn't be.
type CopyBuilt = Rc<dyn Fn(JobId, Result<(), String>, &mut App)>;

/// Hears a header arrow's press: the sort it asks (none: cleared).
type ArrowPressed = Rc<dyn Fn(Option<seiza_tall_table::Sort>, bool, &mut App)>;

/// The refusal that means "asked, building": the table keeps its order and
/// its rows, and takes the sort once the machine lands it.
pub const SORT_ASKED: &str = "asked: its copy builds off the table";

/// A page of rows the table holds, shared with [`Rows`]' weak references,
/// and what it paints, if its source is a grouping's.
pub struct Page(Rc<QueryResult>, Option<Rc<Paint>>, Rc<Cell<bool>>);

impl TallTablePage for Page {
    fn value(&self, row: usize, column: usize) -> Option<CellValue<'_>> {
        let value = TallTablePage::value(&*self.0, row, column)?;
        match (&self.1, value) {
            (Some(paint), CellValue::Text(text))
                if paint.listed.get(column) == Some(&true) && crate::profile::odd(&text) =>
            {
                let text = crate::profile::listed(&text).into_owned();
                Some(CellValue::Text(text.into()))
            }
            (_, value) => Some(value),
        }
    }

    /// The value itself, as the view's find reads it: the quotes an odd
    /// key is drawn in are no part of a match.
    fn searched(&self, row: usize, column: usize) -> Option<CellValue<'_>> {
        TallTablePage::value(&*self.0, row, column)
    }

    fn paint(&self, row: usize, column: usize) -> seiza_tall_table::CellPaint {
        match &self.1 {
            Some(paint) => paint.cell(&self.0, row, column, self.2.get()),
            None => seiza_tall_table::CellPaint::default(),
        }
    }

    fn heap_bytes(&self) -> usize {
        TallTablePage::heap_bytes(&*self.0)
    }
}

impl<R: Runner> Rows<R> {
    /// View `view`'s rows over `query`, each page of a remote file asked
    /// of `ledger` before it's read.
    pub fn new(query: ViewRows<Source, R>, ledger: Ledger, view: crate::views::ViewId) -> Self {
        let (remote, layout) = match query.query() {
            Source::Parquet(parquet) => (parquet.remote, parquet.layout.clone()),
            _ => (false, None),
        };
        let asking = ask::Asking::new(
            ledger,
            view,
            remote,
            layout,
            query.query().rows(),
            query.filter_sql(),
        );
        Self {
            query,
            loaded: Rc::default(),
            held: Rc::default(),
            on_built: None,
            on_arrow: None,
            reads: Vec::new(),
            shade: Rc::new(Cell::new(true)),
            asking: Rc::new(RefCell::new(asking)),
            on_asking: None,
            reading: 0,
            row_read: None,
            tab_read: None,
            replaced: 0,
        }
    }

    /// Hears a page held for the press, or let go: the frame's ask
    /// ([`Rows::asked`]) changed.
    pub fn on_asking(&mut self, listener: impl Fn(&mut App) + 'static) {
        self.on_asking = Some(Rc::new(listener));
    }

    /// The ask in the table's place while a page is held for the press.
    pub fn asked(&self) -> Option<ask::Asked> {
        self.asking.borrow().asked()
    }

    /// The row groups of the file a read of the view's places `rows`
    /// reads (`ask::Asking::groups_of`): none where the view's rows aren't
    /// the file's (a sort's copy, a stored table, a CSV).
    pub fn range_groups(&self, rows: Range<u64>) -> Option<crate::consent::Groups> {
        let reading = match self.reads_file()? {
            Reads::Index(index) => {
                return Some(
                    self.asking
                        .borrow()
                        .groups_of(ask::Reading::Index(&index), rows),
                );
            }
            Reads::File => ask::Reading::File,
        };
        Some(self.asking.borrow().groups_of(reading, rows))
    }

    /// The ledger changed (a press answered, a scope ended): the held
    /// pages it no longer holds decide again. Whether any did.
    pub fn resync(&self) -> bool {
        self.asking.borrow_mut().resync()
    }

    /// Hears each job's copy come out (never one forgotten first).
    pub fn on_built(&mut self, listener: impl Fn(JobId, Result<(), String>, &mut App) + 'static) {
        self.on_built = Some(Rc::new(listener));
    }

    /// Hears each header arrow's press, after the update it came in, and
    /// the table's own clear of a sort it refused (`false`: no press).
    pub fn on_arrow(
        &mut self,
        listener: impl Fn(Option<seiza_tall_table::Sort>, bool, &mut App) + 'static,
    ) {
        self.on_arrow = Some(Rc::new(listener));
    }

    /// `job`'s index builds: `handle` cancels it.
    pub fn building_index(&self, job: JobId, handle: FilterHandle<R>) {
        self.held.borrow_mut().insert(job, Held::Building(handle));
    }

    /// `job`'s index is built: held until the table takes it. Whether the
    /// job is still out; forgotten meanwhile, the index is dropped.
    pub fn index_built(&self, job: JobId, index: Filtered) -> bool {
        let mut held = self.held.borrow_mut();
        match held.get_mut(&job) {
            Some(slot @ Held::Building(_)) => {
                *slot = Held::Index(index);
                true
            }
            _ => {
                drop(held);
                self.query.discard(index);
                false
            }
        }
    }

    /// `job`'s index answered with none (failed, or canceled): whether the
    /// job was still out.
    pub fn index_failed(&self, job: JobId) -> bool {
        let mut held = self.held.borrow_mut();
        let out = matches!(held.get(&job), Some(Held::Building(_)));
        if out {
            held.remove(&job);
        }
        out
    }

    /// Builds the copy sorted by `key` of `of` as `job`, off the table:
    /// told through [`Rows::on_built`] once it's in (the source's own
    /// order has none, and is told at once), found built or building where
    /// another view reads the same. A refusal starts nothing.
    pub fn start_copy(
        &mut self,
        job: JobId,
        key: seiza_tall_table::Sort,
        of: CopyOf,
        cx: &mut App,
    ) -> Result<(), seiza_tall_table::SortRefused> {
        let prepared = if self.own_order(key) {
            None
        } else {
            Some(match of {
                CopyOf::OnScreen => self.query.prepare_sort(key, cx)?,
                CopyOf::EveryRow => self.query.prepare_sort_over(key, None, cx)?,
                CopyOf::Index(index) => {
                    let filter = match self.held.borrow().get(&index) {
                        Some(Held::Index(filter)) => filter.clone(),
                        _ => {
                            return Err(seiza_tall_table::SortRefused::new(
                                "its rows are no longer held",
                            ));
                        }
                    };
                    self.query.prepare_sort_over(key, Some(&filter), cx)?
                }
            })
        };
        let ready = prepared.as_ref().map(PreparedSort::ready);
        self.held
            .borrow_mut()
            .insert(job, prepared.map_or(Held::Own, Held::Copy));
        let (held, on_built) = (Rc::downgrade(&self.held), self.on_built.clone());
        cx.spawn(async move |cx| {
            let result = match ready {
                Some(ready) => ready.await,
                None => Ok(()),
            };
            let Some(held) = held.upgrade() else {
                return;
            };
            // Forgotten since: nothing to tell.
            if !held.borrow().contains_key(&job) {
                return;
            }
            // Failed: the copy goes now.
            if result.is_err() {
                let gone = held.borrow_mut().remove(&job);
                drop(gone);
            }
            if let Some(on_built) = on_built {
                cx.update(|cx| on_built(job, result, cx));
            }
        })
        .detach();
        Ok(())
    }

    /// `job` is over, or what it made isn't wanted: an index building is
    /// canceled, one built dropped, and its copy goes unless a view reads
    /// it. Nothing for a job not held (forgotten already, or taken by the
    /// table).
    pub fn forget(&self, job: JobId) {
        let gone = self.held.borrow_mut().remove(&job);
        match gone {
            Some(Held::Building(handle)) => handle.cancel(),
            Some(Held::Index(index)) => self.query.discard(index),
            Some(Held::Copy(_) | Held::Own) | None => {}
        }
    }

    /// The views' database ended, the engine up: each index building is
    /// canceled, one waiting for its turn never sent. A copy's ends by its
    /// [`crate::view_rows::Copies::empty`].
    pub fn cancel_builds(&self) {
        for held in self.held.borrow().values() {
            if let Held::Building(handle) = held {
                handle.cancel();
            }
        }
    }

    /// Every job forgotten: the view, or its file, is closing.
    pub fn forget_all(&self) {
        let jobs: Vec<JobId> = self.held.borrow().keys().copied().collect();
        for job in jobs {
            self.forget(job);
        }
    }

    /// The indexes held, built and not yet the table's, by table name.
    pub fn held_indexes(&self) -> Vec<String> {
        self.held
            .borrow()
            .values()
            .filter_map(|held| match held {
                Held::Index(index) => Some(index.table().to_owned()),
                _ => None,
            })
            .collect()
    }

    /// The copies held, built or not, by table name: a view holding one
    /// reads it as one sorted by it does.
    pub fn held_copies(&self, built: bool) -> Vec<String> {
        self.held
            .borrow()
            .values()
            .filter_map(|held| match held {
                Held::Copy(copy) if copy.is_built() == built => Some(copy.table().to_owned()),
                _ => None,
            })
            .collect()
    }

    /// Whether the view reads index `table`, or holds it for a sort's copy.
    pub fn reads_index(&self, table: &str) -> bool {
        self.query.built().index == Some(table)
            || self.held_indexes().iter().any(|held| held == table)
    }

    /// The table of the copy a job waits on, while it builds.
    pub fn building_copy(&self) -> Option<String> {
        self.held_copies(false).into_iter().next()
    }

    /// Whether a sort's copy builds for the view.
    pub fn sorting(&self) -> bool {
        self.query.sorting() || self.building_copy().is_some()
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

    /// The source, to change: builds waiting for their turn read it as it
    /// is once the guard goes (`ViewRows::query_mut`).
    pub fn query_mut(&mut self) -> crate::view_rows::QueryMut<'_, Source> {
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
    /// Asked of the ledger as a page is: held with the table's own pages
    /// past the line, read once a press allows it.
    pub fn read(&mut self, rows: Range<u64>, cx: &mut App) -> PageLoad<QueryResult> {
        let reads = self.reads_file();
        let read = self.query.read(rows.clone());
        let Some(reads) = reads else {
            return read;
        };
        // A request of its own, never one the table's pages use; one row is
        // read at a time, so the last one, if still held, lets go and is
        // never read.
        self.let_go_read(cx);
        let request = self.next_asker();
        self.row_read = Some(request);
        let told = self.told(cx);
        let admit = admit(
            self.asking.clone(),
            self.query.runner().clone(),
            request,
            reads,
            rows,
            told,
        );
        Box::pin(async move {
            let Some(_granted) = admit.await else {
                return Err(PageError::Cancelled);
            };
            read.await
        })
    }

    /// The next one-row read's name, a cancel of it heard from now.
    fn next_asker(&mut self) -> Asker {
        self.reading += 1;
        let request = Asker::Row(self.reading);
        self.asking.borrow_mut().enter(request);
        request
    }

    /// Read `request`, if still held for the press, lets go and is never
    /// read: the ask in the table's place no longer counts it.
    fn let_go(&mut self, request: Asker, cx: &mut App) {
        if self.asking.borrow_mut().cancel(request)
            && let Some(listener) = self.on_asking.clone()
        {
            cx.defer(move |cx| listener(cx));
        }
    }

    /// Row `row` for the Row tab, which the table doesn't hold: read as a
    /// page reads it, and in the same query `nested`'s values whole after
    /// the page's columns (`crate::nested::tree::beside_sql`, whose answer
    /// `tree::read` takes; `every` the table's columns, whose names its own
    /// keep clear of), so a remote file's row is asked and fetched
    /// once. Asked of the ledger as a page is: held with the table's own
    /// pages past the line. The tab's last read, held or sent, is canceled.
    pub fn read_beside(
        &mut self,
        row: u64,
        nested: Vec<ColumnInfo>,
        every: Vec<ColumnInfo>,
        cx: &mut App,
    ) -> PageLoad<QueryResult> {
        self.cancel_tab_read(cx);
        let reads = self.reads_file();
        let texts = self.query.texts().map(str::to_owned);
        let (request, read) = self.query.read_through(row..row + 1, move |row| {
            crate::nested::tree::beside_sql(&nested, &every, texts.as_deref(), row)
        });
        let Some(reads) = reads else {
            self.tab_read = Some((request, None));
            return read;
        };
        let asker = self.next_asker();
        self.tab_read = Some((request, Some(asker)));
        let told = self.told(cx);
        let admit = admit(
            self.asking.clone(),
            self.query.runner().clone(),
            asker,
            reads,
            row..row + 1,
            told,
        );
        Box::pin(async move {
            // One canceled reads anyway: the view answers it canceled
            // before it's sent.
            let _granted = admit.await;
            read.await
        })
    }

    /// `nested`'s values whole, of row `row`, which the table holds: one
    /// query (`crate::nested::tree::row_sql`), its answer `tree::read`'s.
    /// Read of a remote file only where a live grant holds the row's group,
    /// however little it fetches, with nothing asked: else the bytes it
    /// would fetch, for the Row tab to say. The tab's last read, held or
    /// sent, is canceled. None with no column that has a tree.
    pub fn read_whole(
        &mut self,
        row: u64,
        nested: Vec<ColumnInfo>,
        cx: &mut App,
    ) -> Option<Result<PageLoad<QueryResult>, u64>> {
        self.cancel_tab_read(cx);
        if !nested.iter().any(crate::nested::tree::reads) {
            return None;
        }
        let granted = match self.range_groups(row..row + 1) {
            Some(groups) => match self.asking.borrow().read_again(&groups) {
                Ok(granted) => Some(granted),
                Err(bytes) => return Some(Err(bytes)),
            },
            None => None,
        };
        let (request, read) = self.query.read_through(row..row + 1, move |row| {
            crate::nested::tree::row_sql(&nested, row).unwrap_or_default()
        });
        self.tab_read = Some((request, None));
        Some(Ok(Box::pin(async move {
            let answer = read.await;
            drop(granted);
            answer
        })))
    }

    /// The press on what [`Rows::read_whole`] said of row `row`, shown
    /// `shown` bytes: whether its row group is allowed now.
    pub fn allow_whole(&self, row: u64, shown: u64) -> bool {
        self.range_groups(row..row + 1)
            .is_none_or(|groups| self.asking.borrow().allow_again(&groups, shown))
    }

    /// The Row tab's read out isn't wanted: held for the press, it lets go
    /// unread; sent, its query is canceled in DuckDB.
    pub fn cancel_tab_read(&mut self, cx: &mut App) {
        let Some((request, asker)) = self.tab_read.take() else {
            return;
        };
        if let Some(asker) = asker {
            self.let_go(asker, cx);
        }
        self.query.cancel(request, cx);
    }

    /// The Row tab's row is no longer wanted (the tab closed, or no row is
    /// selected): its read ([`Rows::cancel_tab_read`]) goes, and a menu's or
    /// a copy's of one row ([`Rows::read`]) still held for the press lets
    /// go, never read.
    pub fn let_go_row(&mut self, cx: &mut App) {
        self.cancel_tab_read(cx);
        self.let_go_read(cx);
    }

    /// [`Rows::read`]'s last, if still held for the press, lets go and is
    /// never read.
    pub fn let_go_read(&mut self, cx: &mut App) {
        if let Some(last) = self.row_read.take() {
            self.let_go(last, cx);
        }
    }

    /// What a page of the view reads of the file now, where it's a remote
    /// file's: its filter's index, or the file's own rows. None where it
    /// reads a sort's copy (held in DuckDB's memory) or another source.
    /// The view's filter followed first: another ends its grants.
    fn reads_file(&self) -> Option<Reads> {
        let mut asking = self.asking.borrow_mut();
        asking.follow(self.query.filter_sql(), self.query.built().index);
        if !asking.asks() || self.query.copy_table().is_some() {
            return None;
        }
        Some(match self.query.built().index {
            Some(index) => Reads::Index(index.to_owned()),
            None => Reads::File,
        })
    }

    /// Tells the workbench a page was held, on the next turn: never inside
    /// the table's update.
    fn told(&self, cx: &mut App) -> Option<impl Fn() + 'static> {
        self.on_asking.clone().map(|listener| {
            let (executor, app) = (cx.foreground_executor().clone(), cx.to_async());
            move || {
                let (listener, app) = (listener.clone(), app.clone());
                executor
                    .spawn(async move {
                        app.update(|cx| listener(cx));
                    })
                    .detach();
            }
        })
    }

    /// How many times the table's rows were replaced: a row read across
    /// one is another row by then.
    pub fn replaced(&self) -> u64 {
        self.replaced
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

    /// The pages the table holds, in row order, each with the places of
    /// its rows taken, up to `most` rows: what a remote file's export
    /// estimate measures instead of a query (`export::Sample::of_rows`).
    /// Empty while it holds none. A page overlapping one taken (a reload's
    /// beside the cached one) is passed over.
    pub fn held(&self, most: usize) -> Vec<(Rc<QueryResult>, Range<usize>)> {
        let loaded = self.loaded.borrow();
        let mut held = Vec::new();
        let (mut taken, mut end) = (0, 0u64);
        for (&start, pages) in loaded.iter() {
            if taken >= most {
                break;
            }
            if start < end {
                continue;
            }
            let Some(page) = pages.iter().find_map(Weak::upgrade) else {
                continue;
            };
            let rows = page.num_rows().min(most - taken);
            if rows == 0 {
                continue;
            }
            taken += rows;
            end = start + page.num_rows() as u64;
            held.push((page, 0..rows));
        }
        held
    }

    /// Whether the table holds any page of rows: the gate a remote file's
    /// export estimate waits at ([`Rows::held`]).
    pub fn holds_rows(&self) -> bool {
        self.loaded
            .borrow()
            .values()
            .any(|pages| pages.iter().any(|page| page.strong_count() > 0))
    }

    /// Whether its rows are still being made (a grouping's table not
    /// stored yet): nothing reads them, an export's estimate included.
    pub fn making(&self) -> bool {
        matches!(self.query.query(), Source::Stored(stored) if stored.table.is_empty())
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
        let reads = self.reads_file();
        let places = rows.clone();
        let (request, page) = self.query.load_page(rows, cx);
        // Heard from now: the table may cancel it before it first runs.
        if reads.is_some() {
            self.asking.borrow_mut().enter(Asker::Page(request));
        }
        let loaded = self.loaded.clone();
        let shade = self.shade.clone();
        let admit = reads.map(|reads| {
            let told = self.told(cx);
            admit(
                self.asking.clone(),
                self.query.runner().clone(),
                Asker::Page(request),
                reads,
                places,
                told,
            )
        });
        (
            request,
            Box::pin(async move {
                // A page cancelled reads anyway: the engine's read answers
                // it cancelled before it's sent.
                let _granted = match admit {
                    Some(admit) => admit.await.flatten(),
                    None => None,
                };
                let page = Rc::new(page.await?);
                let mut loaded = loaded.borrow_mut();
                // Pages the table has dropped go, here and at every start.
                loaded.retain(|_, pages| {
                    pages.retain(|page| page.strong_count() > 0);
                    !pages.is_empty()
                });
                loaded.entry(start).or_default().push(Rc::downgrade(&page));
                Ok(Page(page, paint, shade))
            }),
        )
    }

    fn cancel(&mut self, request: Self::Request, cx: &mut App) {
        let let_go = self.asking.borrow_mut().cancel(Asker::Page(request));
        self.query.cancel(request, cx);
        if let_go && let Some(listener) = self.on_asking.clone() {
            cx.defer(move |cx| listener(cx));
        }
    }

    fn sort(
        &mut self,
        keys: &[seiza_tall_table::Sort],
        cx: &mut App,
    ) -> Result<(), seiza_tall_table::SortRefused> {
        // The sort the table was given ([`land`]), told again. Refused by
        // the source now (its table being made again), the table clears
        // its sort and tells the source none, which is taken: the view's
        // rows hear of it as a press that cleared it, and follow.
        if keys == self.reads.as_slice() {
            let held = self.hold_sort(keys, cx);
            if held.is_err() && !keys.is_empty() {
                self.reads.clear();
                if let Some(on_arrow) = self.on_arrow.clone() {
                    cx.defer(move |cx| on_arrow(None, false, cx));
                }
            }
            return held;
        }
        // (The table's other clear of its own, at `set_columns` where the
        // sorted column is gone or renamed, is refused here as a press
        // is: Tycho's columns keep their names and whether they sort.)
        // An arrow's press: an event for the view's rows, which land it
        // once its copy is in (a clear too: rows to come take it with
        // them). Told after this update, the table's own.
        if let Some(on_arrow) = self.on_arrow.clone() {
            let sort = keys.first().copied();
            cx.defer(move |cx| on_arrow(sort, true, cx));
        }
        Err(seiza_tall_table::SortRefused::new(SORT_ASKED))
    }

    fn find(
        &mut self,
        query: &seiza_tall_table::FindQuery,
        cx: &mut App,
    ) -> Option<(Self::Request, seiza_tall_table::FindLoad)> {
        // Find reads the file whole with nothing asked, refused past the
        // line by the workbench before it's sent (`find_refusal`, never
        // here): what reads it is the ledger's, held until it answers, at
        // the size the workbench's own find reads it at (none known, 0).
        // Granted nothing, it goes on, and the probe of ungranted queries
        // judges it.
        let granted = match (self.reads_file(), self.query.query()) {
            (Some(_), Source::Parquet(parquet)) => {
                self.asking.borrow().small(parquet.bytes.unwrap_or(0))
            }
            _ => None,
        };
        let (request, load) = self.query.find(query, cx)?;
        Some((
            request,
            Box::pin(async move {
                let found = load.await;
                drop(granted);
                found
            }),
        ))
    }
}

/// What a page reads of a remote file ([`Rows::reads_file`]).
enum Reads {
    Index(String),
    File,
}

/// Waits until page read `request` of the view's places `rows` may read
/// ([`ask::Asking::decide`]): a filter's rows' groups counted first if
/// they aren't, then asked of the ledger, and held for the press where it
/// asks, `told` as it's held. Whether it reads, with what the ledger
/// handed out for it (held until the read answers): none where it was
/// cancelled.
async fn admit<R: Runner>(
    asking: Rc<RefCell<ask::Asking<Asker>>>,
    runner: R,
    request: Asker,
    reads: Reads,
    rows: Range<u64>,
    told: Option<impl Fn()>,
) -> Option<Option<crate::consent::Read>> {
    let read = loop {
        let reading = match &reads {
            Reads::Index(index) => ask::Reading::Index(index),
            Reads::File => ask::Reading::File,
        };
        let decision = asking.borrow_mut().decide(request, reading, rows.clone());
        match decision {
            ask::Decision::Read(read) => break Some(read),
            ask::Decision::Cancelled => break None,
            ask::Decision::Count(sql) => {
                let Reads::Index(index) = &reads else {
                    break Some(None);
                };
                let (_, answer) = runner.query(&sql);
                let kept = match answer.await {
                    Ok(kept) => ask::Kept::read(&kept).map_err(|_| ask::Uncounted::Failed),
                    Err(error) => Err(ask::Uncounted::of(&error)),
                };
                asking.borrow_mut().counted(index, kept);
            }
            ask::Decision::Wait(slot) => slot.wait().await,
            // Released by a press (it decides again, and reads) or the
            // table's cancel (it reads, answered cancelled).
            ask::Decision::Held(slot) => {
                if let Some(told) = &told {
                    told();
                }
                slot.wait().await;
            }
        }
    };
    asking.borrow_mut().done(request);
    read
}

/// The engine is gone (`crate::rows::Effect::Forgotten`): everything the
/// table held of it is forgotten with no word to DuckDB (the view's index
/// and copy, each job's, built or building), and it draws no rows, in no
/// order, until the next [`land`]. Its columns stay as they were. Answers
/// with where it stood, for [`give_back`] once the same rows are in; none
/// where it drew none.
pub fn lose<R: Runner>(
    table: &mut TallTableState<Rows<R>>,
    cx: &mut gpui_kit::Context<TallTableState<Rows<R>>>,
) -> Option<Place> {
    let mut place = (table.rows() > 0).then(|| Place {
        rows: table.rows(),
        top: table.visible_rows().start,
        selection: table.selection(),
        left: None,
        columns: places(table),
    });
    table.delegate_mut().view_mut().forget();
    table.delegate().held.borrow_mut().clear();
    // No sort, told as the one it was given: never an arrow's press.
    table.delegate_mut().reads.clear();
    let _ = table.set_sort(Vec::new(), cx);
    replace(table, 0, None, cx);
    if let Some(place) = &mut place {
        place.left = table.selection();
    }
    place
}

/// Where a table stood as the engine went ([`lose`]): its top row and its
/// selection, named by row number, so they hold over the same rows in the
/// same order alone, which whoever keeps it checks.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    rows: u64,
    top: u64,
    selection: Option<seiza_tall_table::TallTableSelection>,
    /// What [`lose`] left selected (a range of whole columns stays): any
    /// other selection since is the visitor's, and is kept.
    left: Option<seiza_tall_table::TallTableSelection>,
    /// The columns as drawn, which a selection names by place.
    columns: Vec<(usize, bool)>,
}

/// Each place's column, and whether it's hidden.
fn places<R: Runner>(table: &TallTableState<Rows<R>>) -> Vec<(usize, bool)> {
    table
        .order()
        .iter()
        .map(|&index| (index, table.columns()[index].is_hidden()))
        .collect()
}

/// `table` has the rows back it had at `place`, in their order: its top row
/// and its selection are given back. Nothing where the rows aren't as many;
/// no selection where the visitor made one since, or moved the columns.
pub fn give_back<R: Runner>(
    table: &mut TallTableState<Rows<R>>,
    place: &Place,
    cx: &mut gpui_kit::Context<TallTableState<Rows<R>>>,
) {
    if table.rows() != place.rows {
        return;
    }
    let now = table.selection();
    let given = if now == place.left && places(table) == place.columns {
        place.selection
    } else {
        now
    };
    // Already there (at the top, as rows land), nothing is read again. Not
    // counted (`Rows::replaced`): each number is the same row's as before.
    if table.visible_rows().start != place.top {
        let (at, paging) = (seiza_tall_table::ViewAt::Row(place.top), table.paging());
        table.replace_rows_with(place.rows, at, paging, cx);
    }
    // After the replace, which clears a range of rows.
    table.set_selection(given, cx);
}

/// Replaces a table's rows outside [`land`] (a task's stored table or
/// index given to its view, the engine gone): `rows` of them, at the top,
/// at `paging` or the paging in effect. Every such replace goes through
/// here, so [`Rows::replaced`] counts it, but [`give_back`]'s, of the same
/// rows.
pub fn replace<R: Runner>(
    table: &mut TallTableState<Rows<R>>,
    rows: u64,
    paging: Option<seiza_tall_table::Paging>,
    cx: &mut gpui_kit::Context<TallTableState<Rows<R>>>,
) {
    table.delegate_mut().replaced += 1;
    let paging = paging.unwrap_or_else(|| table.paging());
    table.replace_rows_with(rows, seiza_tall_table::ViewAt::Top, paging, cx);
}

/// The paging `table`'s view takes now ([`paging_for`]), its source's and
/// its filter's: what every call that gives the table new rows under a
/// new filter gives with them (`replace_rows_with`).
pub fn view_paging<R: Runner>(table: &TallTableState<Rows<R>>) -> seiza_tall_table::Paging {
    let view = table.delegate().view();
    paging_for(view.query().reads_by_rows(), view.filtered())
}

/// The table takes its rows from `from`, in the order `keys`, in one
/// update (`crate::rows::Effect::TableTakes`): rows that replace its own
/// first (`replace_rows_with`, which tells the source the sort again, its
/// copy found built, at the paging the view's source and filter take:
/// [`paging_for`]), then the sort where it differs. `copy` is the job whose
/// copy the sort reads: the view holds it from here. What the table or
/// its source refused, if anything (its source being made again): the
/// rows still come, with the sort the table could keep.
pub fn land<R: Runner>(
    table: &mut TallTableState<Rows<R>>,
    from: Taking,
    keys: Vec<seiza_tall_table::Sort>,
    copy: Option<JobId>,
    cx: &mut gpui_kit::Context<TallTableState<Rows<R>>>,
) -> Result<(), seiza_tall_table::SortRefused> {
    let rows = match from {
        Taking::OnScreen => None,
        Taking::EveryRow => Some((None, table.delegate().view().query().rows())),
        Taking::Index(job) => {
            let taken = table.delegate().held.borrow_mut().remove(&job);
            match taken {
                Some(Held::Index(index)) => {
                    let rows = index.rows();
                    Some((Some(index), rows))
                }
                // Not held (not expected): nothing to give.
                other => {
                    if let Some(other) = other {
                        table.delegate().held.borrow_mut().insert(job, other);
                    }
                    return Err(seiza_tall_table::SortRefused::new(
                        "its rows are no longer held",
                    ));
                }
            }
        }
    };
    table.delegate_mut().reads.clone_from(&keys);
    // Counted where a row's number may now be another row's: a land of the
    // rows on screen in the sort they have leaves every number as it was,
    // and a press's name for them (`Workbench::rows_name`) still holds.
    if rows.is_some() || table.sort() != keys.as_slice() {
        table.delegate_mut().replaced += 1;
    }
    let landed = match rows {
        None if table.sort() == keys.as_slice() => Ok(()),
        None => table.set_sort(keys, cx),
        Some((index, rows)) => {
            table.delegate_mut().view_mut().set_filter(index);
            // The view reads the copy now: the table tells the source its
            // sort again only once this update ends.
            let held = table.delegate_mut().hold_sort(&keys, cx);
            let keys = if held.is_ok() { keys } else { Vec::new() };
            table.delegate_mut().reads.clone_from(&keys);
            // A remote file's filtered view pages apart from its unfiltered
            // one: the paging follows the filter as it lands.
            let paging = view_paging(table);
            table.replace_rows_with(rows, seiza_tall_table::ViewAt::Top, paging, cx);
            let set = if table.sort() == keys.as_slice() {
                Ok(())
            } else {
                table.set_sort(keys, cx)
            };
            held.and(set)
        }
    };
    if landed.is_err() {
        let kept = table.sort().to_vec();
        table.delegate_mut().reads = kept;
    }
    // Held until the table read it: the view holds the copy from here.
    if let Some(copy) = copy {
        let read = table.delegate().held.borrow_mut().remove(&copy);
        drop(read);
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

/// The rows a filtered view of a remote file reads a page, with no
/// prefetch: a page there fetches its rows' row groups, apart in the file
/// (`docs/DECISIONS.md`, "Scope", 2026-12-11, "A filtered view's page on a
/// remote file…").
pub const REMOTE_FILTERED_PAGE_ROWS: u64 = 256;

/// The table's paging for a view of a source `remote` (a file read from
/// another site) `filtered` or not: [`paging_with`] a check's switches,
/// read from [`CHECK_PAGING`] alone, never the page's address.
pub fn paging_for(remote: bool, filtered: bool) -> seiza_tall_table::Paging {
    paging_with(remote, filtered, check_paging)
}

/// The global a check's init script sets before the app starts to change
/// the table's paging (`perf/remote-cost.ts`, `perf/remote.ts`): an
/// object of whole numbers by key, `page`, `prefetch` (zero too),
/// `budget_mib`, and `drag_settle_ms`. Never read from the address: a link
/// could set a remote file's paging (`docs/DECISIONS.md`, "Scope",
/// 2026-12-12, "A check's paging switches are set by its init script…").
pub const CHECK_PAGING: &str = "__tychoPaging";

/// A check's paging switch `key` from [`CHECK_PAGING`]: a whole number of
/// zero or more; none where it isn't set, or isn't one.
fn check_paging(key: &str) -> Option<u64> {
    #[cfg(target_family = "wasm")]
    {
        use wasm_bindgen::JsValue;
        let set = js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str(CHECK_PAGING)).ok()?;
        if !set.is_object() {
            return None;
        }
        let value = js_sys::Reflect::get(&set, &JsValue::from_str(key))
            .ok()?
            .as_f64()?;
        // Whole, and within what a double holds exactly.
        (value >= 0.0 && value.fract() == 0.0 && value <= 9_007_199_254_740_991.0)
            .then_some(value as u64)
    }
    #[cfg(not(target_family = "wasm"))]
    {
        let _ = key;
        None
    }
}

/// The table's paging for a view of a source `remote` `filtered` or not:
/// the table's defaults; a remote file's filtered view
/// [`REMOTE_FILTERED_PAGE_ROWS`] rows a page with no prefetch, and a
/// remote file's dragged thumb resting [`REMOTE_DRAG_SETTLE`]; then a
/// check's `page`, `prefetch` (zero too), `budget_mib`, and
/// `drag_settle_ms` from `switch` over either.
pub fn paging_with(
    remote: bool,
    filtered: bool,
    switch: impl Fn(&str) -> Option<u64>,
) -> seiza_tall_table::Paging {
    let positive = |key: &str| switch(key).filter(|value| *value > 0);
    let mut paging = seiza_tall_table::Paging::default();
    if remote {
        paging.drag_settle = REMOTE_DRAG_SETTLE;
        if filtered {
            paging.page_rows = REMOTE_FILTERED_PAGE_ROWS;
            paging.prefetch = 0;
        }
    }
    if let Some(rows) = positive("page") {
        paging.page_rows = rows;
    }
    if let Some(pages) = switch("prefetch") {
        paging.prefetch = pages;
    }
    // Checked: `usize` is 32 bits on wasm32, and 4096 MiB would wrap to 0.
    if let Some(bytes) = positive("budget_mib")
        .and_then(|mib| usize::try_from(mib).ok())
        .and_then(|mib| mib.checked_mul(1 << 20))
    {
        paging.budget_bytes = bytes;
    }
    if let Some(ms) = positive("drag_settle_ms") {
        paging.drag_settle = std::time::Duration::from_millis(ms);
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
        shade,
        sql,
        texts,
        sorted,
        totals,
        ..
    } = view;
    let remote = matches!(&source, Source::Parquet(parquet) if parquet.remote);
    // The engine's view names a column by its table's own name (a
    // pivot's `c0`, never its label), and the pages take the view's shade
    // from the start: a duplicate of a pivot is made here too.
    let ledger = cx
        .try_global::<Ledgers>()
        .map(|ledgers| ledgers.0.clone())
        .unwrap_or_default();
    let mut delegate = Rows::new(
        ViewRows::new(engine, source, sql, view_settings(open, view_id)),
        ledger,
        view_id,
    );
    Paged::set_shade(&mut delegate, shade);
    Paged::set_texts(&mut delegate, texts);
    Paged::set_sorted(&mut delegate, sorted);
    let filtered = delegate.view().filtered();
    let mut table = RowTable::new(delegate, columns, rows, paging_for(remote, filtered), cx)
        .with_activity(seiza_tall_table::ActivityOptions::new(
            seiza::perf::WINDOW_MS,
            seiza::marks::now,
            seiza::perf::is_visible,
        ))
        // A grouped view's totals row is laid out from the table's layout
        // and its sideways scroll (`Workbench::footing`).
        .probe_frames(crate::targets::measuring() || totals)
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
    // The page's density, for every table it opens until a reload.
    let density = cx.try_global::<Density>().copied().unwrap_or_default();
    if density != Density::Comfortable {
        table.set_density(density.table(), cx);
    }
    table
}

/// The table's density: one setting for the page, every view and file,
/// until a reload (`docs/DECISIONS.md`, "Scope", 2026-12-08: "The
/// selection's summary: one range, …" and "Compact is 22 px rows and 12 px
/// text"). The page holds the visitor's choice and sends Comfortable while
/// it's a phone's width; each new table takes the one in effect
/// (`table::new`), and `Workbench::set_density` every table open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Density {
    /// The table's base: 30 px rows and 14 px text.
    #[default]
    Comfortable,
    /// 22 px rows and 12 px text.
    Compact,
}

impl gpui_kit::Global for Density {}

impl Density {
    /// The page's name for it: `comfortable` or `compact`.
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "comfortable" => Some(Self::Comfortable),
            "compact" => Some(Self::Compact),
            _ => None,
        }
    }

    /// As the table takes it.
    pub fn table(self) -> seiza_tall_table::Density {
        match self {
            Self::Comfortable => seiza_tall_table::Density::default(),
            Self::Compact => seiza_tall_table::Density::new(gpui_kit::px(22.), gpui_kit::px(12.)),
        }
    }

    /// A row's height in px, as the table takes it.
    pub fn row_px(self) -> f32 {
        f32::from(self.table().row_height)
    }

    /// The cells' text size in px: the base's 14 (`rems(0.875)` at the
    /// web's 16 px rem), or 12.
    pub fn text_px(self) -> f32 {
        match self {
            Self::Comfortable => 14.0,
            Self::Compact => 12.0,
        }
    }

    /// A cell's padding, both sides: 8 px a side, scaled by the text over
    /// the base's 14 px and rounded, as the table scales it (its
    /// crate-private `Sizes::pad`: a change there is made here too).
    pub fn cell_padding(self) -> f32 {
        match self {
            Self::Comfortable => 16.0,
            Self::Compact => 2.0 * (8.0_f32 * 12.0 / 14.0).round(),
        }
    }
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
/// `text`, `time`, `boolean`, or `nested` (text to the table itself, whose
/// cells are the value's text).
pub fn type_name(info: &ColumnInfo) -> &'static str {
    if crate::nested::nested(&info.data_type) {
        return "nested";
    }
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
        // Neutral, as the page's (`web/src/frame/icons.tsx`, `Badge`).
        "nested" => (
            icons::NESTED,
            |theme| tokens(theme).foreground_muted.into(),
            |theme| tokens(theme).surface_active.into(),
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
    pub const NESTED: &str = "tycho/nested.svg";
    pub const CHEVRON_DOWN: &str = "tycho/chevron-down.svg";
    pub const CHEVRON_UP: &str = "tycho/chevron-up.svg";
    pub const SORT_UP: &str = "tycho/sort-up.svg";
    pub const SORT_DOWN: &str = "tycho/sort-down.svg";
    pub const SORT_NONE: &str = "tycho/sort-none.svg";

    const ALL: [(&str, &[u8]); 10] = [
        (TEXT, include_bytes!("../assets/icons/text.svg")),
        (NUMBER, include_bytes!("../assets/icons/number.svg")),
        (TIME, include_bytes!("../assets/icons/time.svg")),
        (BOOLEAN, include_bytes!("../assets/icons/boolean.svg")),
        (NESTED, include_bytes!("../assets/icons/nested.svg")),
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

/// A chunk of a CSV or a JSON Lines file is in: its table, its rows, the
/// columns it widened and found late, DuckDB's memory after it
/// (`crate::chunked::Chunks::take`). A widened or a late column changes the
/// table's columns too: [`retyped`] gives it them after.
pub fn grow(
    table: &mut RowTable,
    chunk: &crate::chunked::Chunk,
    cx: &mut gpui_kit::Context<RowTable>,
) {
    let total = {
        let mut source = table.delegate_mut().query_mut();
        let Source::Chunks(chunks) = &mut *source else {
            return;
        };
        chunks.take(chunk);
        chunks.rows()
    };
    table.set_rows(total, cx);
}

/// A chunked file's load ended (all in, or stopped): it can be filtered
/// and sorted, and its late columns are read from now on, last, empty in
/// the rows before them (`docs/DECISIONS.md`, "Scope", 2026-12-20, "A key
/// that first appears after the first rows becomes a column…"). `memory` is
/// DuckDB's then, which a sort is judged by.
pub fn finish<R: Runner>(table: &mut TallTableState<Rows<R>>, memory: u64) {
    if let Source::Chunks(chunks) = &mut *table.delegate_mut().query_mut() {
        chunks.set_memory(memory);
        chunks.finish();
    }
}

/// The file's columns changed after its chunks were read (a CSV's column
/// widened to text, a JSON Lines file's to decimals or text, its late
/// columns shown at the load's end): `view` is the controller's calls for
/// them (`crate::view::Controller::retype`), its order, widths, and pins
/// kept. Pages already loaded keep their values; new reads cast the
/// earlier chunks' values, and read a late column as NULL in them.
pub fn retyped(
    table: &mut RowTable,
    view: crate::view::TableCalls,
    cx: &mut gpui_kit::Context<RowTable>,
) {
    view.apply(table, cx);
}

/// Reads a Parquet table's rows from `name` from now on (the same file,
/// registered again), and loads the pages whose reads failed again.
pub fn read_from<R: Runner>(
    table: &mut TallTableState<Rows<R>>,
    name: String,
    cx: &mut gpui_kit::Context<TallTableState<Rows<R>>>,
) {
    if let Source::Parquet(parquet) = &mut *table.delegate_mut().query_mut() {
        parquet.set_name(name);
    }
    table.delegate().view().named_again();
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
        // A grouped view's table reports them for its totals row too: the
        // checks' globals only while measuring.
        probe: measuring.then_some("__tychoTable"),
        layout: measuring.then_some("__tychoTableLayout"),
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

    use crate::view_rows::{Copies, QueryLoad, Runner, ViewRows, ViewSettings};
    use arrow::array::{ArrayRef, Int64Array};
    use arrow::ipc::writer::StreamWriter;
    use arrow::record_batch::RecordBatch;
    use futures::channel::oneshot;
    use gpui_kit::{AppContext as _, Entity, TestAppContext};
    use seiza_duckdb::EngineError;
    use seiza_duckdb::arrow::{QueryResult, decode};
    use seiza_tall_table::{
        ColumnKind, Paging, Sort, SortDirection, TallTableColumn, TallTableEvent, TallTableState,
    };

    use super::{CopyOf, Place, Rows, SORT_ASKED, Source, Stored, Taking, land};
    use crate::rows::JobId;

    type Answer = Result<QueryResult, EngineError>;

    /// A job's copy, as `on_built` told it.
    type Told = (JobId, Result<(), String>);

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

    #[test]
    fn a_keys_quotes_are_drawn_and_never_searched() {
        use seiza_tall_table::TallTablePage as _;

        let column = Arc::new(arrow::array::StringArray::from(vec!["NY ", "NY"])) as ArrayRef;
        let batch = RecordBatch::try_from_iter(vec![("city", column)]).unwrap();
        let mut out = Vec::new();
        let mut writer = StreamWriter::try_new(&mut out, &batch.schema()).unwrap();
        writer.write(&batch).unwrap();
        writer.finish().unwrap();
        drop(writer);
        let paint = super::Paint {
            listed: vec![true],
            ..Default::default()
        };
        let page = super::Page(
            Rc::new(decode(out).unwrap()),
            Some(Rc::new(paint)),
            Rc::default(),
        );
        let text = |value: Option<seiza_tall_table::CellValue<'_>>| value.unwrap().to_string();
        assert_eq!(text(page.value(0, 0)), "\"NY \"");
        assert_eq!(text(page.searched(0, 0)), "NY ");
        assert_eq!(text(page.value(1, 0)), "NY");
        assert_eq!(text(page.searched(1, 0)), "NY");
    }

    /// DuckDB as the view's builds meet it: a sort's copy held until the
    /// test releases it, an index built at once with `index_rows` rows,
    /// the memory read small, a file named `refused.parquet` refused its
    /// reads, anything else answered with nothing.
    #[derive(Clone, Default)]
    struct Fake {
        sent: Rc<RefCell<Vec<String>>>,
        held: Rc<RefCell<Vec<Held>>>,
        cancelled: Rc<RefCell<Vec<String>>>,
        index_rows: Rc<Cell<i64>>,
        /// The index's kept rows by row group, as `table::ask::kept_sql`
        /// asks them.
        kept: Rc<RefCell<Vec<(i64, i64)>>>,
        /// A row's nested values are held too, until released or canceled.
        hold_nested: Rc<Cell<bool>>,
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

        /// The tables dropped, by the `DROP`s sent.
        fn dropped(&self) -> usize {
            self.sent
                .borrow()
                .iter()
                .filter(|sql| sql.starts_with("DROP TABLE"))
                .count()
        }
    }

    impl Runner for Fake {
        type Id = usize;

        fn query(&self, sql: &str) -> (usize, QueryLoad) {
            let id = self.sent.borrow().len();
            self.sent.borrow_mut().push(sql.to_owned());
            if sql.starts_with("CREATE TABLE") && sql.contains(" AS SELECT * FROM")
                || self.hold_nested.get() && sql.contains("to_json(")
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
            if sql.contains("refused.parquet") {
                let error = EngineError::Engine("Error: Range request for http://x".into());
                return (id, seiza_duckdb::Answer::uncancelable(async { Err(error) }));
            }
            let answer = if sql.contains(" AS g, count(*) AS n FROM") {
                let kept = self.kept.borrow();
                let column = |values: Vec<i64>| Arc::new(Int64Array::from(values)) as ArrayRef;
                let batch = RecordBatch::try_from_iter(vec![
                    ("g", column(kept.iter().map(|(g, _)| *g).collect())),
                    ("n", column(kept.iter().map(|(_, n)| *n).collect())),
                ])
                .unwrap();
                let mut out = Vec::new();
                let mut writer = StreamWriter::try_new(&mut out, &batch.schema()).unwrap();
                writer.write(&batch).unwrap();
                writer.finish().unwrap();
                drop(writer);
                decode(out).unwrap()
            } else if sql.starts_with("CREATE TABLE") {
                ints("Count", vec![Some(self.index_rows.get())])
            } else {
                ints("x", vec![])
            };
            let fake = self.clone();
            (
                id,
                seiza_duckdb::Answer::new(async move { Ok(answer) }, move || fake.cancel(id)),
            )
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
        told: Rc<RefCell<Vec<Told>>>,
        /// What `on_arrow` told, in order.
        pressed: Rc<RefCell<Vec<Option<Sort>>>>,
        /// The sorts the table took (`Sorted`).
        sorted: Rc<RefCell<Vec<Vec<Sort>>>>,
        /// The ledger its pages ask: a remote file's open in it.
        ledger: crate::consent::Ledger,
    }

    /// A file read in is sorted however much it holds: its copy is judged at
    /// its turn, as any build is (`crate::peak`), by what its tables hold a
    /// row once its load has ended and they're settled.
    #[gpui_kit::test]
    fn a_sort_of_a_file_read_in_is_refused_only_at_its_turn(cx: &mut TestAppContext) {
        use crate::view_rows::RowSource as _;

        let mut chunks = crate::chunked::Chunks::new(crate::chunked::OwnNames::of(&[]));
        chunks.push("tycho_csv.f1.c0".into(), 100);
        // Its last tables not compressed yet, as they were last read.
        chunks.set_memory(crate::chunked::LOAD_LIMIT);
        let bench = bench_over(cx, Source::Chunks(chunks));
        bench.table.update(cx, |table, _| {
            super::finish(table, 600 << 20);
            let source = table.delegate().view().query();
            assert_eq!(source.refuse_sort(100), None);
            assert_eq!(source.bytes_per_row(), (600 << 20) / 100);
            assert!(matches!(source, Source::Chunks(chunks) if !chunks.loading()));
        });
    }

    /// A Parquet file is judged by its size before anything is asked.
    #[gpui_kit::test]
    fn a_sort_of_a_parquet_file_past_the_limit_is_refused(cx: &mut TestAppContext) {
        use crate::view_rows::RowSource as _;

        for (bytes, refused) in [(super::SORT_LIMIT, false), (super::SORT_LIMIT + 1, true)] {
            let file = super::Parquet::new("tycho/file-1.parquet", 100, Some(bytes), false, None);
            let bench = bench_over(cx, Source::Parquet(file));
            let said = bench.table.read_with(cx, |table, _| {
                table.delegate().view().query().refuse_sort(100)
            });
            assert_eq!(said, super::parquet_sort_refusal(bytes));
            assert_eq!(said.is_some(), refused);
        }
    }

    /// A table of 100 rows over a stored table whose count is column
    /// `count`, its view sharing copies as the workbench's do.
    fn bench(cx: &mut TestAppContext, count: usize) -> Bench {
        bench_over(
            cx,
            Source::Stored(Stored {
                table: "view.t".into(),
                rows: 100,
                paint: None,
                repeated: 0,
                count,
            }),
        )
    }

    /// A table of 100 rows over `source`, as [`bench`]'s.
    fn bench_over(cx: &mut TestAppContext, source: Source) -> Bench {
        cx.update(seiza_tall_table::init);
        let fake = Fake::default();
        let mut view = ViewRows::new(
            fake.clone(),
            source,
            vec!["name".into(), "mass".into(), "kind".into()],
            ViewSettings {
                database: "view".into(),
                prefix: String::new(),
            },
        );
        view.share_copies(Copies::default());
        let ledger = crate::consent::Ledger::default();
        if let Source::Parquet(parquet) = view.query()
            && parquet.remote
        {
            let mut consent = ledger.borrow_mut();
            consent.file(parquet.bytes);
            if let Some(layout) = parquet.layout.clone() {
                let _ = consent.footer(layout);
            }
        }
        let mut rows = Rows::new(view, ledger.clone(), 0);
        let told = Rc::new(RefCell::new(Vec::new()));
        let telling = told.clone();
        rows.on_built(move |job, result, _| telling.borrow_mut().push((job, result)));
        let pressed = Rc::new(RefCell::new(Vec::new()));
        let pressing = pressed.clone();
        rows.on_arrow(move |sort, _, _| pressing.borrow_mut().push(sort));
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
            pressed,
            sorted,
            ledger,
        }
    }

    impl Bench {
        /// The table's sort.
        fn sort(&self, cx: &mut TestAppContext) -> Vec<Sort> {
            self.table.read_with(cx, |table, _| table.sort().to_vec())
        }

        fn rows(&self, cx: &mut TestAppContext) -> u64 {
            self.table.read_with(cx, |table, _| table.rows())
        }

        fn top(&self, cx: &mut TestAppContext) -> u64 {
            self.table
                .read_with(cx, |table, _| table.visible_rows().start)
        }

        fn selection(
            &self,
            cx: &mut TestAppContext,
        ) -> Option<seiza_tall_table::TallTableSelection> {
            self.table.read_with(cx, |table, _| table.selection())
        }

        /// Starts `job`'s copy by `key` of `of`, left building.
        fn copy(&self, job: u64, key: Sort, of: CopyOf, cx: &mut TestAppContext) {
            self.table
                .update(cx, |table, cx| {
                    table.delegate_mut().start_copy(JobId(job), key, of, cx)
                })
                .unwrap();
            cx.run_until_parked();
        }

        /// The table takes `from` in the order `keys`, read through
        /// `copy`'s.
        fn land(
            &self,
            from: Taking,
            keys: &[Sort],
            copy: Option<u64>,
            cx: &mut TestAppContext,
        ) -> Result<(), seiza_tall_table::SortRefused> {
            let landed = self.table.update(cx, |table, cx| {
                land(table, from, keys.to_vec(), copy.map(JobId), cx)
            });
            cx.run_until_parked();
            landed
        }

        /// The table sorted by `key` over its own rows, as `job`: its copy
        /// built and landed.
        fn sorted_by(&self, job: u64, key: Sort, rows: i64, cx: &mut TestAppContext) {
            self.copy(job, key, CopyOf::OnScreen, cx);
            self.fake.release(rows);
            cx.run_until_parked();
            assert_eq!(self.told.borrow().last(), Some(&(JobId(job), Ok(()))));
            self.land(Taking::OnScreen, &[key], Some(job), cx).unwrap();
            assert_eq!(self.sort(cx), [key]);
        }

        /// `job`'s index of the view's rows over `where_sql`, of `rows`
        /// rows, built and held.
        fn index(&self, job: u64, where_sql: &str, rows: i64, cx: &mut TestAppContext) -> String {
            self.fake.index_rows.set(rows);
            let built = self.table.read_with(cx, |table, _| {
                let built = table
                    .delegate()
                    .view()
                    .filter_job(where_sql.into())
                    .unwrap();
                table.delegate().building_index(JobId(job), built.handle());
                built
            });
            let index = cx
                .foreground_executor()
                .block_on(built.run())
                .0
                .unwrap()
                .unwrap();
            let name = index.table().to_owned();
            assert!(self.table.read_with(cx, |table, _| {
                table.delegate().index_built(JobId(job), index)
            }));
            name
        }

        fn index_in_effect(&self, cx: &mut TestAppContext) -> Option<String> {
            self.table.read_with(cx, |table, _| {
                table.delegate().view().built().index.map(str::to_owned)
            })
        }
    }

    #[gpui_kit::test]
    fn an_arrows_press_is_told_and_refused_until_its_sort_lands(cx: &mut TestAppContext) {
        let bench = bench(cx, 9);
        let asked = bench
            .table
            .update(cx, |table, cx| table.set_sort(vec![BY_MASS()], cx));
        assert_eq!(asked.unwrap_err().message, SORT_ASKED);
        cx.run_until_parked();
        assert_eq!(*bench.pressed.borrow(), [Some(BY_MASS())]);
        // Nothing is built for a press: its job starts the copy.
        assert!(bench.fake.building().is_empty());
        assert_eq!(bench.sort(cx), []);
        bench.sorted_by(1, BY_MASS(), 100, cx);
        assert!(
            !bench
                .table
                .read_with(cx, |table, _| table.delegate().sorting())
        );
        // A clear is a press too: the order stays until it's landed.
        let cleared = bench
            .table
            .update(cx, |table, cx| table.set_sort(Vec::new(), cx));
        assert_eq!(cleared.unwrap_err().message, SORT_ASKED);
        cx.run_until_parked();
        assert_eq!(bench.pressed.borrow().last(), Some(&None));
        assert_eq!(bench.sort(cx), [BY_MASS()]);
        bench.land(Taking::OnScreen, &[], None, cx).unwrap();
        assert_eq!(bench.sort(cx), []);
    }

    /// A land counts a replace only where a row's number may now be
    /// another row's: the rows on screen landed again in the sort they
    /// have keep a press's name for them (`Workbench::rows_name`).
    #[gpui_kit::test]
    fn a_land_that_changes_nothing_counts_no_replace(cx: &mut TestAppContext) {
        let bench = bench(cx, 9);
        let replaced = |cx: &mut TestAppContext| {
            bench
                .table
                .read_with(cx, |table, _| table.delegate().replaced())
        };
        let before = replaced(cx);
        bench.sorted_by(1, BY_MASS(), 100, cx);
        let sorted = replaced(cx);
        assert_eq!(sorted, before + 1, "a sort that lands is counted");
        // Asked, then asked back before its copy landed: the same rows in
        // the same sort.
        bench
            .land(Taking::OnScreen, &[BY_MASS()], None, cx)
            .unwrap();
        assert_eq!(replaced(cx), sorted, "nothing changed, nothing counted");
        bench.land(Taking::OnScreen, &[], None, cx).unwrap();
        assert_eq!(replaced(cx), sorted + 1, "a clear is counted");
        bench.land(Taking::EveryRow, &[], None, cx).unwrap();
        assert_eq!(replaced(cx), sorted + 2, "rows given are counted");
    }

    #[gpui_kit::test]
    fn rows_to_come_under_a_sort_keep_the_rows_until_they_land(cx: &mut TestAppContext) {
        let bench = bench(cx, 9);
        bench.sorted_by(1, BY_MASS(), 100, cx);
        // The filter's index, held, and the sort's copy over its rows: the
        // rows on screen and their sort stay until both are in.
        let index = bench.index(2, "mass > 1", 40, cx);
        bench.copy(3, BY_MASS(), CopyOf::Index(JobId(2)), cx);
        assert_eq!(bench.sort(cx), [BY_MASS()]);
        assert_eq!(bench.rows(cx), 100);
        assert_eq!(
            bench
                .table
                .read_with(cx, |table, _| table.delegate().held_indexes()),
            std::slice::from_ref(&index)
        );
        assert!(
            bench
                .table
                .read_with(cx, |table, _| table.delegate().sorting())
        );
        bench.fake.release(40);
        cx.run_until_parked();
        assert_eq!(bench.told.borrow().last(), Some(&(JobId(3), Ok(()))));
        // Landed: the rows and the sort in one update, the sort never
        // cleared (`replace_rows` tells it again and finds its copy).
        bench
            .land(Taking::Index(JobId(2)), &[BY_MASS()], Some(3), cx)
            .unwrap();
        assert_eq!(bench.sort(cx), [BY_MASS()]);
        assert_eq!(bench.rows(cx), 40);
        assert!(!bench.sorted.borrow().iter().any(Vec::is_empty));
        assert_eq!(bench.index_in_effect(cx), Some(index));
        assert!(
            bench
                .table
                .read_with(cx, |table, _| table.delegate().held_indexes())
                .is_empty()
        );
        // Every row again, with no sort: no index, the copy let go.
        bench.land(Taking::EveryRow, &[], None, cx).unwrap();
        assert_eq!(bench.sort(cx), []);
        assert_eq!(bench.rows(cx), 100);
        assert_eq!(bench.index_in_effect(cx), None);
    }

    /// A check's paging switches are what its init script set, never the
    /// address (the native build has neither): `paging_for` reads none, and
    /// `paging_with` takes each switch over the remote file's paging, a
    /// prefetch of zero too, and no page or budget of zero.
    #[test]
    fn a_checks_paging_switches_are_its_own() {
        use super::{REMOTE_DRAG_SETTLE, REMOTE_FILTERED_PAGE_ROWS, paging_for, paging_with};
        let remote = paging_for(true, true);
        assert_eq!(
            (remote.page_rows, remote.prefetch),
            (REMOTE_FILTERED_PAGE_ROWS, 0)
        );
        assert_eq!(remote.drag_settle, REMOTE_DRAG_SETTLE);
        let set = |key: &str| match key {
            "page" => Some(64),
            "prefetch" => Some(0),
            "budget_mib" => Some(0),
            "drag_settle_ms" => Some(1000),
            _ => None,
        };
        let paging = paging_with(false, false, set);
        assert_eq!((paging.page_rows, paging.prefetch), (64, 0));
        assert_eq!(paging.budget_bytes, Paging::default().budget_bytes);
        assert_eq!(paging.drag_settle, std::time::Duration::from_millis(1000));
    }

    /// A remote file's filtered view pages 256 rows with no prefetch, and
    /// its paging comes back as the filter's cleared; a local file's pages
    /// as the table's defaults either way.
    #[gpui_kit::test]
    fn a_remote_files_paging_follows_its_filter(cx: &mut TestAppContext) {
        use super::{Parquet, REMOTE_FILTERED_PAGE_ROWS};
        use crate::view_rows::RowSource as _;

        for remote in [true, false] {
            let bench = bench_over(
                cx,
                Source::Parquet(Parquet::new(
                    "tycho/file-1.parquet",
                    100,
                    Some(1 << 30),
                    remote,
                    None,
                )),
            );
            let paging = |cx: &mut TestAppContext| {
                bench.table.read_with(cx, |table, _| {
                    let paging = table.paging();
                    (paging.page_rows, paging.prefetch)
                })
            };
            let unfiltered = (Paging::default().page_rows, Paging::default().prefetch);
            bench.index(1, "mass > 1", 40, cx);
            bench.land(Taking::Index(JobId(1)), &[], None, cx).unwrap();
            assert_eq!(bench.rows(cx), 40);
            let filtered = if remote {
                (REMOTE_FILTERED_PAGE_ROWS, 0)
            } else {
                unfiltered
            };
            assert_eq!(paging(cx), filtered, "remote: {remote}");
            assert_eq!(
                bench.table.read_with(cx, |table, _| table
                    .delegate()
                    .view()
                    .query()
                    .reads_by_rows()),
                remote
            );
            bench.land(Taking::EveryRow, &[], None, cx).unwrap();
            assert_eq!(paging(cx), unfiltered, "remote: {remote}");
        }
    }

    /// The row view's read of a remote file asks as a page does, one at a
    /// time: held with no footer read (the file's size), and let go, never
    /// read, once the next row is asked.
    #[gpui_kit::test]
    fn a_row_views_read_held_is_let_go_by_the_next(cx: &mut TestAppContext) {
        use super::Parquet;

        let bench = bench_over(
            cx,
            Source::Parquet(Parquet::new(
                "tycho/file-1.parquet",
                30_000,
                Some(300_000_100),
                true,
                None,
            )),
        );
        cx.run_until_parked();
        let named = |bench: &Bench| {
            bench
                .fake
                .sent
                .borrow()
                .iter()
                .filter(|sql| sql.contains("tycho/file-1.parquet"))
                .count()
        };
        let before = named(&bench);
        let row = |at: u64, cx: &mut TestAppContext| {
            let load = bench
                .table
                .update(cx, |table, cx| table.delegate_mut().read(at..at + 1, cx));
            let answer = Rc::new(RefCell::new(None));
            let setting = answer.clone();
            cx.foreground_executor()
                .spawn(async move {
                    let read = load.await;
                    *setting.borrow_mut() = Some(read.map(|_| ()));
                })
                .detach();
            cx.run_until_parked();
            answer
        };
        let first = row(10, cx);
        assert!(first.borrow().is_none(), "held for the press");
        let second = row(20_000, cx);
        assert_eq!(*first.borrow(), Some(Err(super::PageError::Cancelled)));
        assert!(second.borrow().is_none(), "held for the press");
        // Neither was read, and the ask holds the second alone.
        assert_eq!(named(&bench), before);
        let held = bench
            .ledger
            .borrow()
            .asking()
            .iter()
            .map(|ask| ask.pages().count())
            .sum::<usize>();
        let pages = bench.table.read_with(cx, |table, _| {
            table.delegate().asked().map(|asked| asked.screen)
        });
        assert_eq!(pages, Some(300_000_100));
        // The table's own first page is held too, with no footer read.
        assert_eq!(held, 2);
        // The row no longer wanted (the Row tab closed, or the next row is
        // one the table holds): let go, never read, the ask holding the
        // table's own page alone.
        bench
            .table
            .update(cx, |table, cx| table.delegate_mut().let_go_row(cx));
        cx.run_until_parked();
        assert_eq!(*second.borrow(), Some(Err(super::PageError::Cancelled)));
        assert_eq!(named(&bench), before);
        let held = bench
            .ledger
            .borrow()
            .asking()
            .iter()
            .map(|ask| ask.pages().count())
            .sum::<usize>();
        assert_eq!(held, 1);
    }

    /// The columns of a row's nested values, as the Row tab reads them.
    fn tags() -> Vec<seiza_duckdb::sql::ColumnInfo> {
        vec![seiza_duckdb::sql::ColumnInfo::new("tags", "VARCHAR[]")]
    }

    type Said = Rc<RefCell<Option<Result<(), super::PageError>>>>;

    /// `load` run, and what it answered so far.
    fn run(load: super::PageLoad<QueryResult>, cx: &mut TestAppContext) -> Said {
        let said = Said::default();
        let saying = said.clone();
        cx.foreground_executor()
            .spawn(async move {
                let read = load.await;
                *saying.borrow_mut() = Some(read.map(|_| ()));
            })
            .detach();
        cx.run_until_parked();
        said
    }

    /// The Row tab's read of a row's nested values: one at a time, the next
    /// row's canceling it in DuckDB, and never a menu's read of one row.
    #[gpui_kit::test]
    fn the_row_tabs_nested_read_is_canceled_by_the_next(cx: &mut TestAppContext) {
        let bench = bench(cx, 9);
        bench.fake.hold_nested.set(true);
        let whole = |row: u64, cx: &mut TestAppContext| {
            bench.table.update(cx, |table, cx| {
                table
                    .delegate_mut()
                    .read_whole(row, tags(), cx)
                    .expect("a tree")
                    .expect("a file from the device asks nothing")
            })
        };
        let load = whole(3, cx);
        let first = run(load, cx);
        assert!(first.borrow().is_none());
        let sql = bench.fake.building();
        assert!(sql[0].contains("rowid >= 3 AND rowid < 4"), "{sql:?}");
        assert!(!sql[0].contains("REPLACE"), "the values as they are");
        let load = whole(4, cx);
        let second = run(load, cx);
        assert_eq!(*bench.fake.cancelled.borrow(), [sql[0].clone()]);
        assert_eq!(*first.borrow(), Some(Err(super::PageError::Cancelled)));
        assert!(second.borrow().is_none());
        // A menu's read of a row leaves it be; the next row the table
        // doesn't hold cancels it, its own values in the one query.
        let load = bench
            .table
            .update(cx, |table, cx| table.delegate_mut().read(9..10, cx));
        let menu = run(load, cx);
        assert!(menu.borrow().is_some() && second.borrow().is_none());
        let load = bench.table.update(cx, |table, cx| {
            table.delegate_mut().read_beside(50, tags(), tags(), cx)
        });
        let beside = run(load, cx);
        assert_eq!(*second.borrow(), Some(Err(super::PageError::Cancelled)));
        assert!(beside.borrow().is_none());
        assert!(bench.fake.building()[0].contains("EXCLUDE (__tycho_j0)"));
        // The row left: nothing of it is held.
        bench
            .table
            .update(cx, |table, cx| table.delegate_mut().let_go_row(cx));
        cx.run_until_parked();
        assert_eq!(*beside.borrow(), Some(Err(super::PageError::Cancelled)));
        assert!(bench.fake.building().is_empty());
        // With no column that has a tree, nothing is read.
        let none = bench.table.update(cx, |table, cx| {
            table.delegate_mut().read_whole(3, Vec::new(), cx).is_none()
        });
        assert!(none);
    }

    /// A file registered again: the pages that failed are read from its new
    /// name, under which nothing was refused.
    #[gpui_kit::test]
    fn a_file_read_from_a_new_name_reads_what_failed_again(cx: &mut TestAppContext) {
        use super::Parquet;

        let file = Parquet::new("tycho/refused.parquet", 100, Some(1_000), false, None);
        let bench = bench_over(cx, Source::Parquet(file));
        cx.run_until_parked();
        let failed = |cx: &mut TestAppContext| {
            bench.table.read_with(cx, |table, _| {
                (table.has_failed_reads(), table.delegate().view().refused())
            })
        };
        assert_eq!(failed(cx), (true, true));
        bench.table.update(cx, |table, cx| {
            super::read_from(table, "tycho/refused-r1.parquet".into(), cx)
        });
        cx.run_until_parked();
        assert_eq!(failed(cx), (false, false));
        let sent = bench.fake.sent.borrow();
        assert!(sent.last().unwrap().contains("refused-r1.parquet"));
    }

    /// A remote file's row is read whole only under a live grant of its row
    /// group, however little it fetches; its press allows that group at the
    /// figure it was shown. A row the table never read waits on the table's
    /// own ask, its nested values in the same query.
    #[gpui_kit::test]
    fn a_remote_rows_nested_values_need_its_groups_grant(cx: &mut TestAppContext) {
        use super::Parquet;
        use crate::fetch::{ChunkRow, Layout};

        // 30 row groups of 10 MB, but the twentieth, of 50.
        let mut at = 4;
        let chunks: Vec<ChunkRow> = (0..30u64)
            .map(|group| {
                let bytes = if group == 20 { 50_000_000 } else { 10_000_000 };
                at += bytes;
                ChunkRow {
                    group,
                    rows: 1_000,
                    path: "name".into(),
                    at: at - bytes,
                    bytes,
                }
            })
            .collect();
        let layout = Rc::new(Layout::from_chunks(&chunks, &["name"], at + 100));
        let file = Parquet::new(
            "tycho/file-1.parquet",
            30_000,
            Some(at + 100),
            true,
            Some(layout),
        );
        let bench = bench_over(cx, Source::Parquet(file));
        cx.run_until_parked();
        let whole = |row: u64, cx: &mut TestAppContext| {
            bench.table.update(cx, |table, cx| {
                table.delegate_mut().read_whole(row, tags(), cx).unwrap()
            })
        };
        let nested = |bench: &Bench| {
            let sent = bench.fake.sent.borrow();
            sent.iter().filter(|sql| sql.contains("to_json(")).count()
        };
        // The first page read, so its group is allowed: nothing asked.
        let Ok(load) = whole(10, cx) else {
            panic!("its group is allowed");
        };
        assert!(run(load, cx).borrow().is_some());
        assert_eq!(nested(&bench), 1);
        // Another group's row, under the line: not read, and no ask drawn.
        let Err(bytes) = whole(5_500, cx) else {
            panic!("its group isn't allowed");
        };
        assert!(bytes <= crate::remote::ASK_ABOVE, "{bytes}");
        assert_eq!(nested(&bench), 1);
        assert!(bench.ledger.borrow().asking().is_empty());
        let allow = |bytes: u64, cx: &mut TestAppContext| {
            bench
                .table
                .read_with(cx, |table, _| table.delegate().allow_whole(5_500, bytes))
        };
        assert!(!allow(bytes + 1, cx));
        assert!(whole(5_500, cx).is_err());
        assert!(allow(bytes, cx));
        let Ok(load) = whole(5_500, cx) else {
            panic!("its press allowed it");
        };
        assert!(run(load, cx).borrow().is_some());
        assert_eq!(nested(&bench), 2);
        // A row in the large group, its page never read: held for the
        // table's ask, then read once, the page's text and its values.
        let load = bench.table.update(cx, |table, cx| {
            table.delegate_mut().read_beside(20_500, tags(), tags(), cx)
        });
        let beside = run(load, cx);
        assert!(beside.borrow().is_none(), "held for the press");
        assert_eq!(nested(&bench), 2);
        let asked = bench
            .table
            .read_with(cx, |table, _| table.delegate().asked())
            .expect("asked");
        let press = crate::consent::Press::Screen;
        let answered = bench
            .ledger
            .borrow_mut()
            .answer(asked.id, asked.screen, press);
        assert!(answered.is_some());
        bench
            .table
            .read_with(cx, |table, _| table.delegate().resync());
        cx.run_until_parked();
        assert_eq!(*beside.borrow(), Some(Ok(())));
        assert_eq!(nested(&bench), 3);
        // Allowed now, its nested values are read again unasked; a row left
        // while it's held for the press is never read.
        assert!(whole(20_600, cx).is_ok());
        bench
            .ledger
            .borrow_mut()
            .end(crate::consent::Scope::Filters(0));
        let load = bench.table.update(cx, |table, cx| {
            table.delegate_mut().read_beside(20_700, tags(), tags(), cx)
        });
        let left = run(load, cx);
        assert!(left.borrow().is_none());
        bench
            .table
            .update(cx, |table, cx| table.delegate_mut().let_go_row(cx));
        cx.run_until_parked();
        assert_eq!(*left.borrow(), Some(Err(super::PageError::Cancelled)));
        assert_eq!(nested(&bench), 3);
        assert!(bench.ledger.borrow().asking().is_empty());
    }

    /// A remote file's filtered page that would fetch past the line waits
    /// for the press, its rows' groups counted first, and a press reads it;
    /// one under the line, or a sorted view's, reads at once
    /// (`super::ask`).
    #[gpui_kit::test]
    fn a_remote_files_far_page_waits_for_the_press(cx: &mut TestAppContext) {
        use super::Parquet;
        use crate::fetch::{ChunkRow, Layout};
        use seiza_tall_table::{PageLoad, TallTableDelegate as _};

        // 30 row groups of 10 MB: two apart fetch past the line.
        let chunks: Vec<ChunkRow> = (0..30u64)
            .map(|group| ChunkRow {
                group,
                rows: 1_000,
                path: "name".into(),
                at: 4 + group * 10_000_000,
                bytes: 10_000_000,
            })
            .collect();
        let bench = bench_over(
            cx,
            Source::Parquet(Parquet::new(
                "tycho/file-1.parquet",
                30_000,
                Some(300_000_100),
                true,
                Some(Rc::new(Layout::from_chunks(
                    &chunks,
                    &["name"],
                    300_000_100,
                ))),
            )),
        );
        // 10 rows kept in every third group.
        *bench.fake.kept.borrow_mut() = (0..10).map(|n| (n * 3, 10)).collect();
        bench.index(1, "mass > 1", 100, cx);
        bench.land(Taking::Index(JobId(1)), &[], None, cx).unwrap();
        let read = |rows: std::ops::Range<u64>, cx: &mut TestAppContext| -> PageLoad<_> {
            bench
                .table
                .update(cx, |table, cx| table.delegate_mut().load_page(rows, cx).1)
        };
        let done = |load: PageLoad<_>, cx: &mut TestAppContext| {
            let done = Rc::new(Cell::new(false));
            let setting = done.clone();
            cx.foreground_executor()
                .spawn(async move {
                    let _ = load.await;
                    setting.set(true);
                })
                .detach();
            cx.run_until_parked();
            done
        };
        let slices = |bench: &Bench| {
            bench
                .fake
                .sent
                .borrow()
                .iter()
                .filter(|sql| sql.starts_with("SELECT __seiza_row FROM"))
                .count()
        };
        // The table's first page (its 100 rows, in ten groups apart):
        // held, its slice not read.
        let asked = bench
            .table
            .read_with(cx, |table, _| table.delegate().asked())
            .expect("asked");
        assert_eq!((asked.first_row, asked.again), (0, false));
        assert_eq!(slices(&bench), 0);
        // "Scroll freely": the ledger's ask answered, it reads, and so
        // does any page of the view.
        let answered =
            bench
                .ledger
                .borrow_mut()
                .answer(asked.id, asked.rest, crate::consent::Press::View);
        assert!(answered.is_some());
        assert!(
            bench
                .table
                .read_with(cx, |table, _| table.delegate().resync())
        );
        cx.run_until_parked();
        assert_eq!(slices(&bench), 1);
        assert!(done(read(10..30, cx), cx).get());
        assert_eq!(slices(&bench), 2);
        // The kept rows were counted once.
        let counted = |bench: &Bench| {
            bench
                .fake
                .sent
                .borrow()
                .iter()
                .filter(|sql| sql.contains(" AS g, count(*) AS n FROM"))
                .count()
        };
        assert_eq!(counted(&bench), 1);
        // Another filter, its 100 rows in one group: under the line, read
        // at once, nothing asked.
        *bench.fake.kept.borrow_mut() = vec![(4, 100)];
        bench.index(2, "mass > 2", 100, cx);
        bench.land(Taking::Index(JobId(2)), &[], None, cx).unwrap();
        assert_eq!(counted(&bench), 2);
        assert!(
            bench
                .table
                .read_with(cx, |table, _| table.delegate().asked().is_none())
        );
        assert_eq!(slices(&bench), 3);
        // Back to ten groups apart: the allowance went with the filter.
        *bench.fake.kept.borrow_mut() = (0..10).map(|n| (n * 3, 10)).collect();
        bench.index(3, "mass > 1", 100, cx);
        bench.land(Taking::Index(JobId(3)), &[], None, cx).unwrap();
        assert!(!done(read(10..30, cx), cx).get());
        let asked = bench
            .table
            .read_with(cx, |table, _| table.delegate().asked());
        assert_eq!(asked.map(|asked| asked.again), Some(false));
        assert_eq!(slices(&bench), 3);
    }

    #[gpui_kit::test]
    fn a_job_forgotten_is_canceled_and_never_told(cx: &mut TestAppContext) {
        let bench = bench(cx, 9);
        bench.copy(1, BY_MASS(), CopyOf::OnScreen, cx);
        assert_eq!(bench.fake.building().len(), 1);
        let forget = |job: u64, cx: &mut TestAppContext| {
            bench
                .table
                .read_with(cx, |table, _| table.delegate().forget(JobId(job)));
            cx.run_until_parked();
        };
        forget(1, cx);
        assert!(bench.fake.building().is_empty());
        assert_eq!(bench.fake.cancelled.borrow().len(), 1);
        assert!(bench.told.borrow().is_empty());
        // Twice does nothing more; nor does a job never held.
        forget(1, cx);
        forget(7, cx);
        assert_eq!(bench.fake.cancelled.borrow().len(), 1);
        // An index built and forgotten is dropped, once.
        bench.index(2, "mass > 1", 40, cx);
        let dropped = bench.fake.dropped();
        forget(2, cx);
        assert_eq!(bench.fake.dropped(), dropped + 1);
        forget(2, cx);
        assert_eq!(bench.fake.dropped(), dropped + 1);
        // One that answers after its job was forgotten is dropped too.
        bench.fake.index_rows.set(30);
        let built = bench.table.read_with(cx, |table, _| {
            table
                .delegate()
                .view()
                .filter_job("mass > 2".into())
                .unwrap()
        });
        let late = cx
            .foreground_executor()
            .block_on(built.run())
            .0
            .unwrap()
            .unwrap();
        let dropped = bench.fake.dropped();
        assert!(!bench.table.read_with(cx, |table, _| {
            table.delegate().index_built(JobId(3), late)
        }));
        assert_eq!(bench.fake.dropped(), dropped + 1);
    }

    /// The views' database ended: an index waiting for its turn is never
    /// sent, and one built and held stays the job's to forget.
    #[gpui_kit::test]
    fn an_index_still_building_as_the_database_ends_is_never_sent(cx: &mut TestAppContext) {
        let bench = bench(cx, 9);
        let held = bench.index(1, "mass > 1", 40, cx);
        let waiting = bench.table.read_with(cx, |table, _| {
            let rows = table.delegate();
            let job = rows.view().filter_job("mass > 2".into()).unwrap();
            rows.building_index(JobId(2), job.handle());
            rows.cancel_builds();
            job
        });
        let sent = bench.fake.sent.borrow().len();
        let answer = cx.foreground_executor().block_on(waiting.run()).0;
        assert!(matches!(answer, Ok(None)));
        assert_eq!(bench.fake.sent.borrow().len(), sent);
        assert_eq!(
            bench
                .table
                .read_with(cx, |table, _| table.delegate().held_indexes()),
            [held]
        );
    }

    /// The view an index's end is told to: the one that reads it, or holds
    /// it for a sort's copy, and no other.
    #[gpui_kit::test]
    fn a_view_reads_the_index_it_holds_and_the_one_it_shows(cx: &mut TestAppContext) {
        let bench = bench(cx, 9);
        let reads = |table_name: &str, cx: &mut TestAppContext| {
            bench
                .table
                .read_with(cx, |table, _| table.delegate().reads_index(table_name))
        };
        assert!(!reads("view.v0", cx));
        let shown = bench.index(1, "mass > 1", 40, cx);
        assert!(reads(&shown, cx));
        bench.land(Taking::Index(JobId(1)), &[], None, cx).unwrap();
        assert!(reads(&shown, cx));
        let held = bench.index(2, "mass > 2", 30, cx);
        assert_ne!(held, shown);
        assert!(reads(&held, cx) && reads(&shown, cx));
        assert!(!reads("view.other", cx));
    }

    #[gpui_kit::test]
    fn a_copy_that_fails_is_told_why_and_let_go(cx: &mut TestAppContext) {
        let bench = bench(cx, 9);
        bench.copy(1, BY_MASS(), CopyOf::OnScreen, cx);
        // Stored short of its rows: DuckDB out of memory.
        bench.fake.release(60);
        cx.run_until_parked();
        let told = bench.told.borrow().clone();
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].0, JobId(1));
        assert!(told[0].1.is_err());
        assert_eq!(
            bench
                .table
                .read_with(cx, |table, _| table.delegate().held_copies(false)),
            Vec::<String>::new()
        );
        assert_eq!(bench.sort(cx), []);
    }

    #[gpui_kit::test]
    fn a_groupings_own_order_builds_no_copy(cx: &mut TestAppContext) {
        // Its count is `mass`: by it, most first, is its stored order.
        let bench = bench(cx, 1);
        bench.index(1, "mass > 1", 40, cx);
        bench.copy(2, BY_MASS(), CopyOf::Index(JobId(1)), cx);
        assert!(bench.fake.building().is_empty());
        assert!(
            !bench
                .fake
                .sent
                .borrow()
                .iter()
                .any(|sql| sql.contains(" AS SELECT * FROM"))
        );
        // Told at once.
        assert_eq!(*bench.told.borrow(), [(JobId(2), Ok(()))]);
        bench
            .land(Taking::Index(JobId(1)), &[BY_MASS()], Some(2), cx)
            .unwrap();
        assert_eq!(bench.sort(cx), [BY_MASS()]);
        assert_eq!(bench.rows(cx), 40);
    }

    #[gpui_kit::test]
    fn rows_whose_sort_is_refused_as_they_land_come_without_it(cx: &mut TestAppContext) {
        let bench = bench(cx, 9);
        let index = bench.index(1, "mass > 1", 40, cx);
        bench.copy(2, BY_NAME(), CopyOf::Index(JobId(1)), cx);
        bench.fake.release(40);
        cx.run_until_parked();
        // Its stored table is being made again as they land: the sort is
        // refused, the rows and the view's filter still come together.
        bench.table.update(cx, |table, _| {
            if let Source::Stored(stored) = &mut *table.delegate_mut().query_mut() {
                stored.table.clear();
            }
        });
        let landed = bench.land(Taking::Index(JobId(1)), &[BY_NAME()], Some(2), cx);
        assert_eq!(landed.unwrap_err().message, super::MAKING);
        assert_eq!(bench.sort(cx), []);
        assert_eq!(bench.rows(cx), 40);
        assert_eq!(bench.index_in_effect(cx), Some(index));
    }

    #[gpui_kit::test]
    fn a_sort_the_source_refuses_when_told_again_is_cleared_and_told(cx: &mut TestAppContext) {
        let bench = bench(cx, 9);
        bench.sorted_by(1, BY_MASS(), 100, cx);
        // Its stored table is being made again, and its rows replaced
        // outside a land: the table tells the source its sort again, is
        // refused, and clears it, which the source takes.
        bench.table.update(cx, |table, cx| {
            if let Source::Stored(stored) = &mut *table.delegate_mut().query_mut() {
                stored.table.clear();
            }
            table.replace_rows(30, seiza_tall_table::ViewAt::Top, cx);
        });
        cx.run_until_parked();
        assert_eq!(bench.sort(cx), []);
        // The view's rows hear of it, as of a press that cleared it.
        assert_eq!(*bench.pressed.borrow(), [None]);
    }

    #[gpui_kit::test]
    fn a_copy_refused_as_its_asked_starts_nothing(cx: &mut TestAppContext) {
        let bench = bench(cx, 9);
        // Its stored table is being made: any sort is refused now.
        bench.table.update(cx, |table, _| {
            if let Source::Stored(stored) = &mut *table.delegate_mut().query_mut() {
                stored.table.clear();
            }
        });
        let refused = bench.table.update(cx, |table, cx| {
            table
                .delegate_mut()
                .start_copy(JobId(1), BY_NAME(), CopyOf::OnScreen, cx)
        });
        assert_eq!(refused.unwrap_err().message, super::MAKING);
        cx.run_until_parked();
        assert!(bench.fake.building().is_empty());
        assert!(bench.told.borrow().is_empty());
        // Nor over rows no job holds.
        let gone = bench.table.update(cx, |table, cx| {
            table
                .delegate_mut()
                .start_copy(JobId(2), BY_NAME(), CopyOf::Index(JobId(9)), cx)
        });
        assert!(gone.is_err());
    }

    /// The engine gone, a sorted table draws no rows in no order, and says
    /// so of itself: no press is told, and nothing is sent to DuckDB.
    #[gpui_kit::test]
    fn a_table_that_lost_its_engine_keeps_no_sort(cx: &mut TestAppContext) {
        let bench = bench(cx, 9);
        bench.sorted_by(1, BY_MASS(), 100, cx);
        let (pressed, sent) = (bench.pressed.borrow().len(), bench.fake.sent.borrow().len());
        bench.table.update(cx, crate::table::lose);
        cx.run_until_parked();
        assert_eq!(bench.sort(cx), []);
        assert_eq!(bench.rows(cx), 0);
        assert_eq!(bench.pressed.borrow().len(), pressed);
        assert_eq!(bench.fake.sent.borrow().len(), sent);
    }

    /// The table loses its rows scrolled to `top` with rows 40 to 42
    /// selected, and has `rows` rows back: with all 100, sorted as they were.
    fn lost_and_back(bench: &Bench, rows: u64, cx: &mut TestAppContext) -> Place {
        bench.sorted_by(1, BY_MASS(), 100, cx);
        let place = bench.table.update(cx, |table, cx| {
            let paging = table.paging();
            table.replace_rows_with(100, seiza_tall_table::ViewAt::Row(30), paging, cx);
            table.set_selection(Some(PICKED), cx);
            super::lose(table, cx)
        });
        cx.run_until_parked();
        assert_eq!(bench.rows(cx), 0);
        assert_eq!(bench.selection(cx), None);
        bench.table.update(cx, |table, cx| {
            super::replace(table, rows, None, cx);
        });
        if rows == 100 {
            bench.sorted_by(2, BY_MASS(), 100, cx);
        }
        place.expect("it drew rows")
    }

    const PICKED: seiza_tall_table::TallTableSelection =
        seiza_tall_table::TallTableSelection::Rows {
            anchor: (40, 0),
            head: (42, 0),
        };

    #[gpui_kit::test]
    fn a_table_given_its_rows_back_stands_where_it_stood(cx: &mut TestAppContext) {
        let bench = bench(cx, 9);
        let place = lost_and_back(&bench, 100, cx);
        assert_eq!(bench.top(cx), 0);
        bench
            .table
            .update(cx, |table, cx| super::give_back(table, &place, cx));
        cx.run_until_parked();
        assert_eq!(bench.top(cx), 30);
        assert_eq!(bench.selection(cx), Some(PICKED));
        assert_eq!(bench.sort(cx), [BY_MASS()], "its order kept");
    }

    #[gpui_kit::test]
    fn a_table_that_stood_at_the_top_is_given_its_selection(cx: &mut TestAppContext) {
        let bench = bench(cx, 9);
        let place = Place {
            top: 0,
            ..lost_and_back(&bench, 100, cx)
        };
        bench
            .table
            .update(cx, |table, cx| super::give_back(table, &place, cx));
        assert_eq!((bench.top(cx), bench.selection(cx)), (0, Some(PICKED)));
    }

    #[gpui_kit::test]
    fn a_table_with_other_rows_is_given_no_place(cx: &mut TestAppContext) {
        let bench = bench(cx, 9);
        let place = lost_and_back(&bench, 90, cx);
        bench
            .table
            .update(cx, |table, cx| super::give_back(table, &place, cx));
        cx.run_until_parked();
        assert_eq!((bench.top(cx), bench.selection(cx)), (0, None));
    }

    /// The visitor's own selection since is kept, and a range over columns
    /// that moved isn't given back; the top row is, either way.
    #[gpui_kit::test]
    fn a_selection_made_since_is_kept(cx: &mut TestAppContext) {
        let bench = bench(cx, 9);
        let place = lost_and_back(&bench, 100, cx);
        let since = seiza_tall_table::TallTableSelection::Rows {
            anchor: (5, 0),
            head: (5, 0),
        };
        bench.table.update(cx, |table, cx| {
            table.set_selection(Some(since), cx);
            super::give_back(table, &place, cx);
        });
        assert_eq!((bench.top(cx), bench.selection(cx)), (30, Some(since)));
        bench.table.update(cx, |table, cx| {
            table.set_selection(None, cx);
            table.set_order(vec![2, 0, 1], cx);
            super::give_back(table, &place, cx);
        });
        assert_eq!((bench.top(cx), bench.selection(cx)), (30, None));
    }

    /// Lost again before its rows were back, it names no new place: the
    /// first stands.
    #[gpui_kit::test]
    fn a_table_with_no_rows_has_no_place(cx: &mut TestAppContext) {
        let bench = bench(cx, 9);
        assert!(bench.table.update(cx, super::lose).is_some());
        assert_eq!(bench.table.update(cx, super::lose), None);
    }
}
