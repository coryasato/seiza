//! The workbench: what the canvas shows (the open file's rows, nothing
//! before one opens) and the state the page's frame shows around it
//! (`crate::frame`): the file, its facts, what's opening, and what failed.
//!
//! A file comes from a drop anywhere on the page or the file dialog, both
//! the page's (`crate::frame::open_file`). A Parquet file goes through one pipeline (register, read
//! the footer's metadata, page rows); a CSV through another (cut into
//! chunks, each copied into a table, the rows growing as they come;
//! `crate::csv`). A new file replaces the current one, whether it's still
//! opening or already showing rows: its queries are cancelled, its answers
//! ignored, and a CSV's tables dropped.
//!
//! The command bar's actions run here too (`crate::frame::command`):
//! parsed and checked by `crate::command`, run on the controller and then
//! the table, and each kept in the open file's log (`crate::log`), as each
//! drag in the table is.
//!
//! The table's presses that the page answers (a header's icon, a context
//! press, a double press, Enter on a cell with no popover, the popover's
//! button) go to the page as one event each (`crate::frame::Press`), its
//! selection's anchor is the frame's active cell (none for a range of
//! columns), a copy goes to the
//! clipboard through the bridge's writer, and a row's values are read for
//! the Row tab (`Workbench::row_values`).

#[cfg(target_family = "wasm")]
mod holding;
#[cfg(target_family = "wasm")]
mod tasks;
mod viewing;

use std::rc::Rc;

use gpui_kit::*;

use crate::command::Catalog;
use crate::dataset::{FileSummary, format_count};
#[cfg(target_family = "wasm")]
use crate::dataset::{format_bytes, sample};
use crate::frame::{ActiveCell, Answer, ColumnFacts, EngineView, FileView, FrameView, Line};
use crate::log::{Log, Origin};
use crate::table::RowTable;
use crate::view::{Controller, ViewState};
#[cfg(target_family = "wasm")]
use crate::view::{SourceKind, SourceView};
use seiza_duckdb::EngineStatus;
use seiza_tall_table::TallTable;
#[cfg(target_family = "wasm")]
use seiza_tall_table::TallTableEvent;

actions!(
    tycho,
    [
        /// Enter on a cell the table's popover doesn't open on: its row.
        OpenRow
    ]
);

/// The workbench's key context, on its root: the table's is inside it, so
/// a key the table goes on with (`cx.propagate()`) reaches its bindings.
const CONTEXT: &str = "Workbench";

/// The workbench's keys: Enter on a cell with no popover opens its row.
#[cfg(target_family = "wasm")]
pub fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("enter", OpenRow, Some(CONTEXT))]);
}

/// The `performance.mark`s and panel steps an open reports under.
#[cfg(target_family = "wasm")]
const FILE_MARKS: Marks = Marks {
    start: "tycho:file-open",
    shown: "tycho:file-shown",
    schema_step: "File → schema",
    first_rows_step: "File → first rows",
};

#[cfg(target_family = "wasm")]
#[derive(Clone, Copy)]
struct Marks {
    /// The click, drop, or dialog choice.
    start: &'static str,
    /// Right after the first frame showing the summary.
    shown: &'static str,
    /// The panel's steps, in [`OPEN_STEPS`]. The perf scripts read them by
    /// name; don't rename them.
    schema_step: &'static str,
    first_rows_step: &'static str,
}

/// How long a sort is held before it takes its turn in the queue: a sort
/// replaced within it (an arrow pressed twice, a column tried after
/// another) sends nothing (`docs/DECISIONS.md`, "Scope", 2026-11-30,
/// "Shared copies").
#[cfg(target_family = "wasm")]
const SORT_HOLD: std::time::Duration = std::time::Duration::from_millis(500);

/// The panel's waterfall section for the current open, timed from the
/// click, drop, or choice.
#[cfg(target_family = "wasm")]
const OPEN_STEPS: &str = "Open";

/// The panel's rows for the open file, refreshed while it's open.
#[cfg(target_family = "wasm")]
const READ_METRIC: &str = "Read";
#[cfg(target_family = "wasm")]
const ROWS_PER_S_METRIC: &str = "Rows/s (2 s)";
#[cfg(target_family = "wasm")]
const CACHE_HITS_METRIC: &str = "Cache hits (2 s)";
#[cfg(target_family = "wasm")]
const PAGES_METRIC: &str = "Pages";

#[cfg(target_family = "wasm")]
impl Marks {
    /// A new open: its steps start, and the last open's go.
    fn start(self, started_at: f64, cx: &mut App) {
        use seiza::LoadStep;
        seiza::perf::clear_load_section(cx, OPEN_STEPS);
        seiza::perf::set_load_step(
            cx,
            OPEN_STEPS,
            self.schema_step,
            LoadStep::running(started_at),
        );
        seiza::perf::set_load_step(
            cx,
            OPEN_STEPS,
            self.first_rows_step,
            LoadStep::running(started_at),
        );
    }

    /// The open failed before its schema showed.
    fn fail(self, started_at: f64, cx: &mut App) {
        use seiza::LoadStep;
        let now = seiza::marks::now();
        seiza::perf::set_load_step(
            cx,
            OPEN_STEPS,
            self.schema_step,
            LoadStep::failed(started_at, now),
        );
        seiza::perf::set_load_step(
            cx,
            OPEN_STEPS,
            self.first_rows_step,
            LoadStep::skipped(started_at),
        );
    }
}

/// The panel's profiles and null shares as last written, and what from
/// (`Workbench::panel`). Shared, so a frame's copy is a pointer's.
#[derive(Clone)]
struct PanelWritten {
    /// Whether a file is open and its shown view is of the file's own
    /// rows (a lead to duplicates only there), and the profiles' key.
    key: ((bool, bool), crate::profile::PanelKey),
    profiles: Rc<[crate::panel::PanelProfile]>,
    null_shares: Rc<std::collections::BTreeMap<String, String>>,
}

/// What the profiles were synced for (`Workbench::sync_profile`): the
/// shown table, its file, its rows, whether they're all in, the filters
/// applied, and how many columns it has.
#[cfg(target_family = "wasm")]
#[derive(Debug, Clone, PartialEq)]
struct ProfileSeen {
    table: u64,
    file: Option<String>,
    rows: u64,
    loading: bool,
    filters: Vec<crate::filter::Filter>,
    columns: usize,
}

#[cfg_attr(
    not(target_family = "wasm"),
    expect(dead_code, reason = "only the web build opens files")
)]
enum Load {
    Idle,
    /// Registering the file and reading its metadata; or, before the engine
    /// is locked down, held unregistered in [`Workbench::held`] until it is
    /// ([`Workbench::hold`]): nothing reaches the engine before the lock.
    Opening {
        name: SharedString,
        /// The sample, downloading or opening (its button spins, not the
        /// file button).
        sample: bool,
        /// The sample's download, before it's registered.
        downloading: bool,
        /// Dropping it stops the open at its next await. None for a CSV,
        /// whose task runs on to drop its tables (`csv`).
        #[cfg(target_family = "wasm")]
        _task: Option<Task<()>>,
        /// The metadata queries sent so far, to cancel if a new file comes.
        #[cfg(target_family = "wasm")]
        sent: std::rc::Rc<std::cell::RefCell<Vec<seiza_duckdb::RequestId>>>,
        #[cfg(target_family = "wasm")]
        csv: Option<crate::csv::Stop>,
    },
    Open {
        summary: Box<FileSummary>,
        /// The sample, not a file from this device.
        sample: bool,
        table: Entity<RowTable>,
        /// What the table shows of the file: the controller, which the
        /// table's events and a CSV's growth keep up to date.
        view: Box<Controller>,
        /// A CSV's load, which runs on after its first rows show.
        csv: Option<CsvLoad>,
        /// The file's views: the shown one's table and controller are
        /// `table` and `view`, the others parked in theirs
        /// (`viewing::Slot`).
        views: crate::views::Views<viewing::Slot>,
    },
    Failed {
        name: SharedString,
        message: SharedString,
        /// The engine stopped under it, rather than the file failing.
        engine_stopped: bool,
    },
}

impl Load {
    #[cfg_attr(
        not(target_family = "wasm"),
        expect(dead_code, reason = "only the web build opens files")
    )]
    /// Whether the sample (`true`) or a file from this device is opening.
    fn opening(&self, which_sample: bool) -> bool {
        matches!(self, Self::Opening { sample, .. } if *sample == which_sample)
    }
}

/// An open held until the engine is locked down ([`Workbench::held`]).
#[cfg(target_family = "wasm")]
enum Held {
    Parquet {
        name: SharedString,
        sql_name: String,
        source: seiza_duckdb::FileSource,
        started_at: f64,
    },
    Csv {
        name: SharedString,
        file: web_sys::File,
        open: u64,
        started_at: f64,
    },
}

#[cfg(target_family = "wasm")]
impl Held {
    fn name(&self) -> SharedString {
        match self {
            Self::Parquet { name, .. } | Self::Csv { name, .. } => name.clone(),
        }
    }

    /// Starts the open it held: the sample's still shows as the sample.
    fn open(self, workbench: &mut Workbench, window: &mut Window, cx: &mut Context<Workbench>) {
        let sample = workbench.load.opening(true);
        match self {
            Self::Parquet {
                name,
                sql_name,
                source,
                started_at,
            } => workbench.open(name, sql_name, source, started_at, window, cx),
            Self::Csv {
                name,
                file,
                open,
                started_at,
            } => workbench.open_csv(name, file, open, started_at, window, cx),
        }
        if let Load::Opening { sample: shown, .. } = &mut workbench.load {
            *shown = sample;
        }
    }
}

/// Whether the engine takes files: with Tycho's lockdown, `Ready` only once
/// it's on (`seiza_duckdb::start_locked`).
#[cfg(target_family = "wasm")]
fn engine_ready(cx: &App) -> bool {
    matches!(
        cx.try_global::<EngineStatus>(),
        Some(EngineStatus::Ready { .. })
    )
}

/// Where a CSV's load is.
#[cfg_attr(
    not(target_family = "wasm"),
    expect(dead_code, reason = "only the web build opens files")
)]
#[derive(Debug, Clone, PartialEq)]
enum IngestState {
    Loading,
    Done,
    /// A chunk failed; the rows before it stay.
    Stopped(SharedString),
}

/// A CSV's load, for the header strip and the overlay's load stats.
#[cfg_attr(
    not(target_family = "wasm"),
    expect(dead_code, reason = "only the web build opens files")
)]
struct CsvLoad {
    state: IngestState,
    bytes: u64,
    read: u64,
    chunks: u64,
    /// The slowest chunk: the longest the row count went without updating.
    slowest_ms: f64,
    /// ms from `timeOrigin`: when the file was dropped or picked, and when
    /// its last chunk was in.
    started_at: f64,
    finished_at: Option<f64>,
    /// Columns a later chunk turned into text, with the type they had and
    /// the rows before the chunk that did.
    widened: Vec<(String, String, u64)>,
    /// Which open it is: its tables are `tycho_csv.f<open>.*`.
    #[cfg(target_family = "wasm")]
    open: u64,
    #[cfg(target_family = "wasm")]
    stop: crate::csv::Stop,
}

impl CsvLoad {
    fn state_name(&self) -> &'static str {
        match self.state {
            IngestState::Loading => "loading",
            IngestState::Done => "done",
            IngestState::Stopped(_) => "stopped",
        }
    }

    /// Megabytes (10^6) per second, from the drop to `until`.
    fn throughput(&self, until: f64) -> f64 {
        self.read as f64 / 1e6 / ((until - self.started_at) / 1000.0).max(0.001)
    }

    /// The header strip's words for it.
    fn describe(&self, now: f64) -> String {
        match (&self.state, self.finished_at) {
            (IngestState::Done, Some(finished)) => format!(
                "loaded in {:.1} s · {:.1} MB/s",
                (finished - self.started_at) / 1000.0,
                self.throughput(finished)
            ),
            (IngestState::Stopped(_), _) => format!(
                "stopped at {:.0}%",
                self.read as f64 * 100.0 / self.bytes.max(1) as f64
            ),
            _ => format!(
                "loading {:.0}% · {:.1} MB/s",
                self.read as f64 * 100.0 / self.bytes.max(1) as f64,
                self.throughput(now)
            ),
        }
    }
}

/// How long after the `done`th registration of the open file (after
/// failed reads) the next may start: 5 s, doubling to a minute, so a file
/// whose reads keep failing isn't registered in a loop.
#[cfg(target_family = "wasm")]
fn reregister_window_ms(done: u32) -> f64 {
    (5_000.0 * 2f64.powi(done.saturating_sub(1).min(4) as i32)).min(60_000.0)
}

/// The overlay's CSV load stats.
#[cfg(target_family = "wasm")]
const CSV_LOAD_METRIC: &str = "CSV load";
#[cfg(target_family = "wasm")]
const CSV_CHUNKS_METRIC: &str = "CSV chunks";
/// Set right after each frame that shows a CSV's row count grow, and after
/// the one that shows its load done (with `?perf` or `?bench`).
#[cfg(target_family = "wasm")]
const CSV_ROWS_MARK: &str = "tycho:csv-rows";
#[cfg(target_family = "wasm")]
const CSV_DONE_MARK: &str = "tycho:csv-done";

/// A line about something that didn't replace what's shown: a file Tycho
/// can't open, extra files in one drop, a way back refused, or a copy that
/// didn't run.
#[derive(Clone)]
struct Notice {
    text: SharedString,
    error: bool,
    /// What it's about, so the next of its kind that works clears it.
    #[cfg_attr(
        not(target_family = "wasm"),
        expect(dead_code, reason = "only the web build sets one")
    )]
    about: About,
    /// Its number, a new one each time one is said: the page shows the
    /// same refusal again after it was dismissed
    /// (`crate::frame::NoticeView::id`).
    id: u32,
}

impl Notice {
    #[cfg_attr(
        not(target_family = "wasm"),
        expect(dead_code, reason = "only the web build sets one")
    )]
    fn new(text: SharedString, error: bool, about: About) -> Self {
        thread_local! {
            static SAID: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
        }
        let id = SAID.get() + 1;
        SAID.set(id);
        Self {
            text,
            error,
            about,
            id,
        }
    }

    /// As the page draws it over the table's foot: a refusal in the
    /// error's tone, the views' ceiling in the accent's, anything else
    /// plain; a refusal for DuckDB's memory with the way to what it holds.
    fn view(&self) -> crate::frame::NoticeView {
        // The budget's refusal, or a build's peak that doesn't fit.
        let full = self.text.contains(crate::peak::FREE_SOME);
        crate::frame::NoticeView {
            id: self.id,
            text: self.text.to_string(),
            tone: if self.text.as_ref() == crate::views::FULL {
                "accent"
            } else if self.error {
                "error"
            } else {
                "plain"
            },
            button: full.then_some("What it holds"),
        }
    }
}

/// What a step refused for DuckDB's memory says after its "Couldn't …:",
/// in place of the engine's own words (Review 12).
#[cfg(target_family = "wasm")]
const FULL_MEMORY: &str = "DuckDB's memory is full. Close a view to free some.";

/// `why`, a refusal from the engine's view, as Tycho says it: its budget's
/// refusal ("DuckDB holds 1689 MiB already, too full to build on") in
/// words that say what to do, the Engine tab holding the figures.
#[cfg(target_family = "wasm")]
fn refusal_words(why: &str) -> String {
    if why.contains("too full to build on") {
        FULL_MEMORY.trim_end_matches('.').to_owned()
    } else {
        why.trim_end_matches('.').to_owned()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    not(target_family = "wasm"),
    expect(dead_code, reason = "only the web build sets one")
)]
enum About {
    File,
    /// A way back refused: cleared by the next that works.
    Back,
    /// A copy refused: cleared by the next that starts.
    Copy,
    /// A menu's or the column list's command refused (a click's, which no
    /// bar is open to answer): cleared by the next click's command.
    Click,
    /// A filter or a sort that couldn't be made: cleared by the next that
    /// works.
    Rows,
}

/// The step a Stop of `undo`'s or the way back's build leaves: the rows on
/// screen stayed.
#[cfg(target_family = "wasm")]
const STOPPED_BACK: &str = "Stopped going back: the rows stayed as they were";

/// A filter's index being built (`Workbench::sync_rows`).
#[cfg(target_family = "wasm")]
struct Filtering {
    /// Cancels the index; none once it's built.
    handle: Option<seiza_duckdb::view::FilterHandle<seiza_duckdb::view::EngineRunner>>,
    /// The controller's filters it's for.
    filters: Vec<crate::filter::Filter>,
    /// The log's entries whose rows it counts, and how each asked.
    entries: Waiting,
    task: Option<Task<()>>,
    /// Its index is built, and its sort's copy over its rows builds off
    /// the table (the table's `Rows::ask_rows`): the rows and the sort on
    /// screen stay until it's in (`docs/DECISIONS.md`, "Scope",
    /// 2026-12-01).
    copying: bool,
    /// While copying, the count the toolbar shows: its index's rows
    /// (none for every row of the source), known before the rows are.
    shown: Option<u64>,
}

#[cfg(target_family = "wasm")]
impl Filtering {
    /// Its entries, once its index has answered. Its task runs on, from
    /// the update its answer came in, to its turn's end (the checkpoint
    /// after its build, `seiza_duckdb::view::Settle`): dropped, it would end
    /// the turn with none.
    fn answered(self) -> Waiting {
        if let Some(task) = self.task {
            task.detach();
        }
        self.entries
    }

    /// Its index built, its sort's copy asked over its rows: it waits on
    /// for the copy.
    fn copying(filters: Vec<crate::filter::Filter>, entries: Waiting, shown: Option<u64>) -> Self {
        Self {
            handle: None,
            filters,
            entries,
            task: None,
            copying: true,
            shown,
        }
    }
}

/// Whether `undo` or the way back alone asked the build these entries
/// wait for: one given back among them and none its own. Not a build with
/// only steps taken after (a filter's Stop left them the rest's index):
/// nothing went back there, so no step says it stopped going back.
#[cfg(target_family = "wasm")]
fn asked_back_alone(entries: &[(u32, Asked)]) -> bool {
    entries.iter().any(|&(_, asked)| asked == Asked::Restored)
        && !entries.iter().any(|&(_, asked)| asked == Asked::Own)
}

/// Log entries waiting for a filter's index, each with how it asked.
#[cfg(target_family = "wasm")]
type Waiting = Vec<(u32, Asked)>;

/// How a log entry came to wait for a filter's index: what becomes of it
/// if the index can't be built.
#[cfg(target_family = "wasm")]
#[derive(Clone, Copy, PartialEq, Eq)]
enum Asked {
    /// Its step changed the filters: it fails with the index.
    Own,
    /// A step after it (a pin, a drag): it keeps its step, with the rows
    /// in effect.
    Later,
    /// The way back or `undo` gave it back: counted if the index is built,
    /// left as it was if not.
    Restored,
}

#[cfg(target_family = "wasm")]
impl Filtering {
    /// Cancels the index, its task left to run to the end: once the
    /// `CREATE` answers, the job drops what it built (a cancel that lands
    /// after DuckDB finished still builds it), and the workbench, hearing
    /// the filters aren't pending, takes nothing.
    fn stop(self) {
        if let Some(handle) = self.handle {
            handle.cancel();
        }
        if let Some(task) = self.task {
            task.detach();
        }
    }
}

#[cfg_attr(
    not(target_family = "wasm"),
    expect(dead_code, reason = "only the web build opens files")
)]
pub struct Workbench {
    load: Load,
    notice: Option<Notice>,
    /// Counts opens; each file registers under its own SQL name (see
    /// [`Workbench::open_file`]), and a sniff whose count is stale is dropped.
    opens: u64,
    /// Reading a chosen file's first and last bytes (`files::sniff`). A newer
    /// choice replaces it.
    #[cfg(target_family = "wasm")]
    sniffing: Option<Task<()>>,
    /// An open chosen before the engine was locked down: nothing reaches
    /// the engine until it is (`engine::lockdown`), so it waits here, shown
    /// as opening, and starts when the engine is ready.
    #[cfg(target_family = "wasm")]
    held: Option<Held>,
    /// When the current open started (ms from `timeOrigin`), and, until the
    /// first render showing its summary, the marks to set then.
    #[cfg(target_family = "wasm")]
    opened_at: f64,
    #[cfg(target_family = "wasm")]
    mark_shown: Option<Marks>,
    /// A CSV's rows and load state as last rendered, to mark each frame
    /// that shows them change.
    #[cfg(target_family = "wasm")]
    shown_csv: Option<(u64, &'static str)>,
    /// What DuckDB has read of the open Parquet file (a CSV counts its own).
    #[cfg(target_family = "wasm")]
    read_counter: Option<seiza_duckdb::ReadCounter>,
    /// The open Parquet file's SQL name and source, to register it again
    /// after a failed read (`TallTableEvent::ReadFailed`), and when that last
    /// started (ms from `timeOrigin`). The next waits
    /// [`reregister_window_ms`], so a file that keeps failing can't loop.
    #[cfg(target_family = "wasm")]
    parquet_source: Option<(String, seiza_duckdb::FileSource)>,
    #[cfg(target_family = "wasm")]
    reregistered_at: Option<f64>,
    /// Registrations since the open: each one's SQL name is new.
    #[cfg(target_family = "wasm")]
    reregistrations: u32,
    /// A registration waiting for its window ([`reregister_window_ms`]).
    #[cfg(target_family = "wasm")]
    reregister_later: Option<Task<()>>,
    /// The filters the shown table's rows are chosen by (its source's
    /// index): the controller's, once a filter's index is built.
    rows_applied: Vec<crate::filter::Filter>,
    /// A filter's index being built, for the controller's filters then.
    #[cfg(target_family = "wasm")]
    filtering: Option<Filtering>,
    /// The filters of the last index stopped before it was built, and its
    /// entries: an index built again for the same filters (an action
    /// refused and given back) counts them after all.
    #[cfg(target_family = "wasm")]
    uncounted: Option<(Vec<crate::filter::Filter>, Waiting)>,

    /// The workbench's root, where focus goes back to when the focused
    /// input or table stops rendering (see [`Workbench::new`]).
    focus_handle: FocusHandle,
    /// What the page's frame was last sent (`crate::frame::publish`).
    shown_frame: Option<FrameView>,
    /// The frame's column list, built only when the view it was built
    /// from changes ([`Workbench::refresh_columns`]): the frame is compared
    /// every render, and a shared list compares by pointer first.
    columns: Rc<[ColumnFacts]>,
    /// The view `columns` was built from; none with no file open.
    columns_of: Option<Controller>,
    /// The view last published to `globalThis.__tychoView` (while
    /// measuring), and whether one has been.
    shown_view: Option<Option<ViewState>>,
    /// The open file's log: opened, each command, each drag.
    log: Log,
    /// The bar's last answer, and how many it has given (the page tells a
    /// new answer from the same words again by its count).
    answer: Option<Answer>,
    answers: u32,
    /// The command being run (`crate::frame::command`'s number), which
    /// its answer carries; 0 between commands.
    asking: u32,
    /// A catalog entry's question out: its log entry, the command it
    /// answers, and its query, canceled in DuckDB when dropped (Escape in
    /// the bar, the next command, the file closed).
    #[cfg(target_family = "wasm")]
    question: Option<Question>,
    /// The table that has been laid out at a width (its scrollbar's track
    /// reported with a height): until then its pinned run in effect reads
    /// 0, which says nothing of what it will draw.
    laid_out: Option<EntityId>,
    /// Views parked since the shown table last filled: each still holds
    /// its loaded pages, dropped once the shown view has its own
    /// (`Workbench::unload_parked`).
    #[cfg(target_family = "wasm")]
    unloading: Vec<WeakEntity<RowTable>>,
    /// What DuckDB holds, as last read (`workbench/holding.rs`).
    #[cfg(target_family = "wasm")]
    holding: holding::Holding,
    /// Where the file opening now came from, for its log entry.
    origin: Origin,
    /// Each column's width as drawn, by index, after the table's last
    /// change: a resize's entry says which way it went.
    drawn: Vec<f32>,
    /// What completion last read (`crate::frame::set_catalog`), and
    /// whether it has.
    shown_catalog: Option<Option<Catalog>>,
    /// The profiles' revision its column lines were written at.
    catalog_lines: u64,
    /// The table's active cell, by the column's index: its selection's
    /// anchor, which the Row tab follows; none for a range of columns,
    /// which picks no row.
    active: Option<ActiveCell>,
    /// Writes the table's copies to the clipboard (`copy`).
    clipboard: tall_table_bridge::clipboard::Clipboard,
    /// A cell whose row the page opens with focus at its field (`open`, the
    /// column's index and the row), sent after the next frame's publish so
    /// the page hears the selection it follows first: the popover's button
    /// and the cell menu's "Focus row in panel" select their cell, then open
    /// its row, and the Row tab drops an ask for a row it isn't on.
    open_after_frame: Option<(usize, u64)>,
    /// Find's bar: its term, its step, and its counts (`crate::find`).
    find: crate::find::Finding,
    /// The columns' profiles, read in stages (`crate::profile`).
    profiling: crate::profile::Profiling,
    /// The panel's profiles and null shares last written, and what they
    /// were written from: the table renders the workbench every frame of a
    /// scroll, and they're written again only when that changes.
    panel_written: std::cell::RefCell<Option<PanelWritten>>,
    /// The profiles last published to `globalThis.__tychoProfile` (while
    /// measuring), so they're published only when they change.
    #[cfg(target_family = "wasm")]
    shown_profile: Option<String>,
    /// What the profiles were last synced for, so a render of a scroll
    /// with nothing new does nothing (`sync_profile`).
    #[cfg(target_family = "wasm")]
    profile_seen: Option<ProfileSeen>,
    /// The slow tasks, one running across views (`crate::task`), and what
    /// each sends (`tasks::Works`).
    tasks: crate::task::Tasks,
    #[cfg(target_family = "wasm")]
    works: tasks::Works,
    /// The views and tasks last published to `globalThis.__tychoViews`.
    #[cfg(target_family = "wasm")]
    shown_views: Option<String>,
    /// The open file's number, which names its tables, and the groupings
    /// stored for it.
    #[cfg_attr(
        not(target_family = "wasm"),
        expect(dead_code, reason = "only the web build opens files")
    )]
    file_open: u64,
    #[cfg_attr(
        not(target_family = "wasm"),
        expect(dead_code, reason = "only the web build stores groupings")
    )]
    stored_count: u64,
    /// The sorted copies every view's table shares: a view sorted as
    /// another is reads its copy (`docs/DECISIONS.md`, "Scope",
    /// 2026-11-30, "Shared copies").
    #[cfg(target_family = "wasm")]
    copies: seiza_duckdb::view::Copies<seiza_duckdb::view::EngineRunner>,
    _engine_status: Subscription,
    /// The panel's visibility is part of the frame's state.
    _panel: Subscription,
    _focus_lost: Subscription,
}

/// A catalog entry's question out: its log entry, the command it answers,
/// the filters of the rows it was asked of, and its query, canceled in
/// DuckDB when dropped.
#[cfg(target_family = "wasm")]
struct Question {
    entry: u32,
    ask: u32,
    filters: Vec<crate::filter::Filter>,
    out: crate::profile::Out,
}

impl Workbench {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        #[cfg(target_family = "wasm")]
        crate::frame::connect(cx.entity().downgrade(), window.window_handle(), cx);
        #[cfg(target_family = "wasm")]
        {
            // Rows in this order, before any file adds its own.
            for metric in [
                READ_METRIC,
                ROWS_PER_S_METRIC,
                CACHE_HITS_METRIC,
                PAGES_METRIC,
            ] {
                seiza::perf::set_metric(cx, metric, "—");
            }
            // The open panel stays clear of the table's scrollbars (the
            // table's border, the bar, and a gap): a thumb at the bottom
            // after End or a fling stays grabbable.
            let clearance = px(1. + 8.) + gpui_kit::component::scroll::Scrollbar::width();
            seiza::perf::set_clearance(cx, clearance, clearance);
            let this = cx.entity().downgrade();
            seiza::perf::on_refresh(cx, move |cx| {
                if let Some(this) = this.upgrade() {
                    this.update(cx, |this, cx| this.refresh_panel(cx));
                }
            });
        }
        // When the focused element stops rendering (the table of a file that
        // another replaced, or of an open that failed), nothing has
        // focus, key dispatch starts at the window's root, and the
        // workbench's bindings stop firing. Put focus back on the nearest
        // focusable ancestor that's still there: the workbench.
        let focus_lost = cx.on_focus_lost(window, |this, window, cx| {
            let target = window
                .focus_lost_restore_target(cx)
                .unwrap_or_else(|| this.focus_handle.clone());
            window.focus(&target, cx);
            // This runs after the frame that lost focus was drawn; draw the
            // one that has it (and publishes it, for the checks).
            cx.notify();
        });
        Self {
            load: Load::Idle,
            notice: None,
            opens: 0,
            #[cfg(target_family = "wasm")]
            sniffing: None,
            #[cfg(target_family = "wasm")]
            held: None,
            #[cfg(target_family = "wasm")]
            opened_at: 0.0,
            #[cfg(target_family = "wasm")]
            mark_shown: None,
            #[cfg(target_family = "wasm")]
            shown_csv: None,
            #[cfg(target_family = "wasm")]
            read_counter: None,
            #[cfg(target_family = "wasm")]
            parquet_source: None,
            #[cfg(target_family = "wasm")]
            reregistered_at: None,
            #[cfg(target_family = "wasm")]
            reregistrations: 0,
            #[cfg(target_family = "wasm")]
            reregister_later: None,
            rows_applied: Vec::new(),
            #[cfg(target_family = "wasm")]
            filtering: None,
            #[cfg(target_family = "wasm")]
            uncounted: None,

            focus_handle: cx.focus_handle(),
            shown_frame: None,
            columns: Rc::from([]),
            columns_of: None,
            shown_view: None,
            log: Log::default(),
            answer: None,
            answers: 0,
            asking: 0,
            #[cfg(target_family = "wasm")]
            question: None,
            laid_out: None,
            #[cfg(target_family = "wasm")]
            unloading: Vec::new(),
            #[cfg(target_family = "wasm")]
            holding: holding::Holding::default(),
            origin: Origin::Pick,
            drawn: Vec::new(),
            shown_catalog: None,
            catalog_lines: 0,
            active: None,
            open_after_frame: None,
            find: Default::default(),
            profiling: Default::default(),
            panel_written: Default::default(),
            #[cfg(target_family = "wasm")]
            shown_profile: None,
            #[cfg(target_family = "wasm")]
            profile_seen: None,
            tasks: Default::default(),
            #[cfg(target_family = "wasm")]
            works: Default::default(),
            #[cfg(target_family = "wasm")]
            shown_views: None,
            file_open: 0,
            stored_count: 0,
            #[cfg(target_family = "wasm")]
            copies: Default::default(),
            // The outcome on a global while measuring, for the checks.
            clipboard: tall_table_bridge::clipboard::Clipboard::new(
                crate::targets::measuring().then_some("__tychoCopy"),
                // Called outside GPUI when the browser settles a write: it
                // comes back in through the page's calls' queue.
                #[cfg(target_family = "wasm")]
                Some(Box::new(|outcome| {
                    crate::frame::copy_outcome(outcome.clone())
                })),
                #[cfg(not(target_family = "wasm"))]
                None,
            ),
            _engine_status: cx.observe_global_in::<EngineStatus>(window, Self::engine_changed),
            _panel: cx.observe_global::<seiza::PerfOverlay>(|this, cx| {
                if this.shown_frame.as_ref().map(|shown| shown.panel)
                    != Some(seiza::perf::is_visible(cx))
                {
                    cx.notify();
                }
            }),
            _focus_lost: focus_lost,
        }
    }

    /// The engine's status changed. If its worker stopped, what's open or
    /// opening went with it (its registration and tables are gone): the
    /// frame says so, with Retry. A held file never reached the
    /// engine, so it stays held, and opens once Retry's engine is ready.
    fn engine_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(target_family = "wasm")]
        if engine_ready(cx)
            && let Some(held) = self.held.take()
        {
            held.open(self, window, cx);
        }
        #[cfg(target_family = "wasm")]
        if let Some(EngineStatus::Stopped(message)) = cx.try_global::<EngineStatus>().cloned()
            && self.held.is_none()
        {
            let name = match &self.load {
                Load::Open { summary, .. } => Some(SharedString::from(summary.name.clone())),
                Load::Opening { name, .. } => Some(name.clone()),
                Load::Idle | Load::Failed { .. } => None,
            };
            if let Some(name) = name {
                self.close_current(window, cx);
                self.load = Load::Failed {
                    name,
                    message: format!("the engine stopped ({message})").into(),
                    engine_stopped: true,
                };
            }
        }
        #[cfg(not(target_family = "wasm"))]
        let _ = window;
        cx.notify();
    }

    /// Downloads the sample whole, then opens it from memory as a dropped
    /// file opens. A file opened meanwhile replaces it (dropping the
    /// download's task with the state); a dropped file Tycho refuses leaves
    /// it running, as it leaves an open file.
    #[cfg(target_family = "wasm")]
    pub(crate) fn open_sample(&mut self, at: f64, window: &mut Window, cx: &mut Context<Self>) {
        if self.load.opening(true) {
            return;
        }
        self.close_current(window, cx);
        self.sniffing = None;
        self.notice = None;
        self.origin = Origin::Sample;
        self.opens += 1;
        let open = self.opens;
        let url = cx.global::<sample::Url>().0.clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            let file = crate::files::download(&url, sample::NAME).await;
            // Still this download's state: anything that replaced it dropped
            // this task.
            let _ = this.update_in(cx, |this, window, cx| {
                match file {
                    Ok(file) => {
                        this.open(
                            sample::NAME.into(),
                            crate::engine::path(&format!("sample-{open}.parquet")),
                            seiza_duckdb::FileSource::File(file),
                            at,
                            window,
                            cx,
                        );
                        if let Load::Opening { sample, .. } = &mut this.load {
                            *sample = true;
                        }
                    }
                    Err(message) => {
                        this.load = Load::Failed {
                            name: "the sample".into(),
                            message: message.into(),
                            engine_stopped: false,
                        };
                    }
                }
                cx.notify();
            });
        });
        self.load = Load::Opening {
            name: "the sample".into(),
            sample: true,
            downloading: true,
            _task: Some(task),
            sent: Default::default(),
            csv: None,
        };
        cx.notify();
    }

    /// A file was dropped or picked (`from`) at `at`. Its first and last
    /// bytes decide first: a file Tycho can't open gets a message and
    /// leaves the current file where it is.
    #[cfg(target_family = "wasm")]
    pub(crate) fn file_chosen(
        &mut self,
        file: web_sys::File,
        at: f64,
        more: u32,
        from: Origin,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::files::{Kind, sniff};

        let format_hint = "Tycho opens Parquet and CSV (.csv, .tsv) files.";

        self.opens += 1;
        let open = self.opens;
        self.sniffing = Some(cx.spawn_in(window, async move |this, cx| {
            let kind = sniff(&file).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.opens != open {
                    return;
                }
                this.sniffing = None;
                let name = SharedString::from(file.name());
                let refused = match &kind {
                    Ok(Kind::Parquet | Kind::Csv) => None,
                    Ok(Kind::EncryptedParquet) => Some(format!(
                        "{name} is an encrypted Parquet file. Tycho can't read those."
                    )),
                    Ok(Kind::CompressedCsv) => Some(format!(
                        "{name} is compressed. Unzip it, then open the CSV inside."
                    )),
                    Ok(Kind::Empty) => Some(format!("{name} is empty.")),
                    Ok(Kind::Other) => Some(format!(
                        "{name} isn't a Parquet or CSV file (no PAR1 marker at its ends, not named .csv or .tsv). {format_hint}"
                    )),
                    Err(error) => Some(format!("Couldn't read {name}: {error}")),
                };
                let refused = refused.or_else(|| {
                    crate::limits::too_large(&name, file.size() as u64, kind == Ok(Kind::Csv))
                });
                if let Some(text) = refused {
                    this.notice = Some(Notice::new(text.into(), true, About::File));
                    cx.notify();
                    return;
                }
                this.notice = (more > 0).then(|| Notice::new(format!(
                        "Opened {name}, the first of {} files. Tycho shows one file at a time.",
                        more + 1
                    )
                    .into(), false, About::File));
                this.origin = from;
                if kind == Ok(Kind::Csv) {
                    this.open_csv(name, file, open, at, window, cx);
                    return;
                }
                let sql_name = crate::engine::path(&format!("file-{open}.parquet"));
                this.open(
                    name,
                    sql_name,
                    seiza_duckdb::FileSource::File(file),
                    at,
                    window,
                    cx,
                );
            });
        }));
    }

    /// Holds `held` until the engine is ready, in place of what was open
    /// or opening: the file shows as opening, "waiting for the engine".
    #[cfg(target_family = "wasm")]
    /// A drop or a pick is never the sample, whatever it replaced: the
    /// sample's download marks its own hold as the sample once `open` returns
    /// (`open_sample`), as it marks a real open.
    fn hold(&mut self, held: Held, window: &mut Window, cx: &mut Context<Self>) {
        let name = held.name();
        self.close_current(window, cx);
        self.held = Some(held);
        self.load = Load::Opening {
            name,
            sample: false,
            downloading: false,
            _task: None,
            sent: Default::default(),
            csv: None,
        };
        cx.notify();
    }

    /// Stops whatever is loading or showing, so a new file can take over.
    #[cfg(target_family = "wasm")]
    fn close_current(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        self.held = None;
        match std::mem::replace(&mut self.load, Load::Idle) {
            Load::Opening { sent, csv, .. } => {
                // The task is dropped with the state; its sent queries go on
                // in DuckDB unless cancelled.
                for request in sent.borrow().iter() {
                    engine.cancel(*request);
                }
                if let Some(csv) = csv {
                    csv.stop(&engine);
                }
            }
            Load::Open {
                table, csv, views, ..
            } => {
                // The columns asked were this file's (an ask made while the
                // next opens is kept).
                self.profiling.forget();
                self.stop_tasks();
                table.update(cx, |table, cx| {
                    table.delegate().forget_asked();
                    table.delegate_mut().view_mut().close();
                    table.close(cx);
                });
                // Every other view's table too; each grouping's table goes
                // with the last view reading it.
                for view in views.into_list() {
                    if let Some(parked) = view.payload.parked {
                        if let Some(filtering) = parked.filtering {
                            filtering.stop();
                        }
                        let unshown = parked
                            .finished
                            .and_then(viewing::Finished::index)
                            .or_else(|| parked.landing.and_then(crate::table::Built::unlanded));
                        parked.table.update(cx, |table, cx| {
                            table.delegate().forget_asked();
                            let view = table.delegate_mut().view_mut();
                            if let Some(index) = unshown {
                                view.discard(index);
                            }
                            view.close();
                            table.close(cx);
                        });
                    }
                }
                match csv {
                    // Still loading: the load task drops the tables once its
                    // query answers.
                    Some(load) if load.state == IngestState::Loading => load.stop.stop(&engine),
                    // Done or stopped: the task has ended, so drop them here.
                    // A page read DuckDB already started on them answers
                    // first (the drop waits its turn behind it).
                    Some(load) => drop(engine.query(&crate::csv::drop_sql(load.open)).1),
                    None => {}
                }
            }
            Load::Idle | Load::Failed { .. } => {}
        }
        seiza::perf::set_metric(cx, CSV_LOAD_METRIC, "—");
        seiza::perf::set_metric(cx, CSV_CHUNKS_METRIC, "—");
        self.shown_csv = None;
        self.mark_shown = None;
        self.read_counter = None;
        self.parquet_source = None;
        self.reregistered_at = None;
        self.reregistrations = 0;
        self.reregister_later = None;
        self.rows_applied.clear();
        if let Some(filtering) = self.filtering.take() {
            filtering.stop();
        }
        self.uncounted = None;
        self.question = None;
        self.log.clear();
        self.answer = None;
        self.drawn.clear();
        self.active = None;
        self.find.set_term(None);
        self.clipboard.closed();
    }

    /// Registers `source` as `sql_name` and reads its summary, then shows its
    /// rows. `name` is what the header shows. The SQL name is ours, never the
    /// file's: `read_parquet` would expand a name like `data[1].parquet` as a
    /// glob. `started_at` is the click, drop, or choice.
    #[cfg(target_family = "wasm")]
    fn open(
        &mut self,
        name: SharedString,
        sql_name: String,
        source: seiza_duckdb::FileSource,
        started_at: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use std::cell::RefCell;
        use std::rc::Rc;

        use seiza_duckdb::Engine;

        if !engine_ready(cx) {
            let held = Held::Parquet {
                name,
                sql_name,
                source,
                started_at,
            };
            self.hold(held, window, cx);
            return;
        }
        self.close_current(window, cx);
        // Names its view's tables: a later open has another.
        let open = self.opens;
        self.file_open = open;
        self.stored_count = 0;
        let marks = FILE_MARKS;
        self.opened_at = started_at;
        seiza::marks::mark_at(marks.start, started_at);
        marks.start(started_at, cx);

        let engine = cx.global::<Engine>().clone();
        let sent = Rc::new(RefCell::new(Vec::new()));
        let task = {
            let (sent, name) = (sent.clone(), name.clone());
            let kept = source.clone();
            cx.spawn_in(window, async move |this, cx| {
                let result = crate::dataset::open(&engine, &sql_name, &name, source, |id| {
                    sent.borrow_mut().push(id)
                })
                .await;
                let _ = this.update_in(cx, |this, window, cx| {
                    let sample = this.load.opening(true);
                    this.load = match result {
                        Ok((summary, read_counter)) => {
                            let mut view = Controller::of_file(
                                SourceView {
                                    kind: if sample {
                                        SourceKind::Sample
                                    } else {
                                        SourceKind::Parquet
                                    },
                                    name: summary.name.clone(),
                                    rows: summary.rows,
                                },
                                &summary.columns,
                            );
                            // A file too large to sort draws no arrow.
                            if let Some(why) =
                                summary.bytes.and_then(crate::table::parquet_sort_refusal)
                            {
                                view = view.unsortable(why);
                            }
                            this.mark_shown = Some(marks);
                            this.read_counter = read_counter;
                            this.parquet_source = Some((sql_name.clone(), kept));
                            let table = cx.new(|cx| {
                                crate::table::new(
                                    crate::table::Source::Parquet(crate::table::Parquet {
                                        file: seiza_duckdb::tall_table::ParquetFile::new(sql_name),
                                        rows: summary.rows,
                                        bytes: summary.bytes,
                                    }),
                                    open,
                                    crate::views::ALL_ROWS,
                                    summary.rows,
                                    view.calls(),
                                    engine,
                                    cx,
                                )
                            });
                            this.watch_table(&table, Some(marks), started_at, cx);
                            let focus = table.read(cx).focus_handle().clone();
                            window.focus(&focus, cx);
                            Load::Open {
                                summary: Box::new(summary),
                                sample,
                                table,
                                view: Box::new(view),
                                csv: None,
                                views: crate::views::Views::new(viewing::Slot::default()),
                            }
                        }
                        Err(error) => {
                            // Queries still running (a failed DESCRIBE leaves
                            // the other two) would hold up the next open.
                            let engine = cx.global::<Engine>();
                            for request in sent.borrow().iter() {
                                engine.cancel(*request);
                            }
                            // The failure says it all; an "Opened …, the first
                            // of N files" line would bury it.
                            this.notice = None;
                            marks.fail(started_at, cx);
                            Load::Failed {
                                name,
                                engine_stopped: matches!(
                                    error,
                                    seiza_duckdb::EngineError::Stopped(_)
                                ),
                                message: error.to_string().into(),
                            }
                        }
                    };
                    this.start_log();
                    cx.notify();
                });
            })
        };
        self.load = Load::Opening {
            name,
            sample: false,
            downloading: false,
            _task: Some(task),
            sent,
            csv: None,
        };
        cx.notify();
    }

    /// Opens a CSV file: its first chunk becomes a table (schema and first
    /// rows), then the rest follows a chunk at a time while the table
    /// scrolls. One task does it all, detached, so a stop still drops the
    /// tables (see [`CsvStop`]).
    #[cfg(target_family = "wasm")]
    fn open_csv(
        &mut self,
        name: SharedString,
        file: web_sys::File,
        open: u64,
        started_at: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::csv::Ingest;
        use seiza_duckdb::{Engine, EngineError};

        if !engine_ready(cx) {
            let held = Held::Csv {
                name,
                file,
                open,
                started_at,
            };
            self.hold(held, window, cx);
            return;
        }
        self.close_current(window, cx);
        let marks = FILE_MARKS;
        self.opened_at = started_at;
        seiza::marks::mark_at(marks.start, started_at);
        marks.start(started_at, cx);
        seiza::perf::set_metric(cx, CSV_LOAD_METRIC, "…");

        let engine = cx.global::<Engine>().clone();
        let stop = crate::csv::Stop::default();
        {
            let (stop, name) = (stop.clone(), name.clone());
            cx.spawn_in(window, async move |this, cx| {
                let first = async {
                    let mut ingest =
                        Ingest::start(engine.clone(), file, open, stop.clone()).await?;
                    if stop.stopped() {
                        return Err(EngineError::Cancelled);
                    }
                    match ingest.next().await {
                        Some(Ok(chunk)) => Ok((ingest, chunk)),
                        Some(Err(error)) => Err(error),
                        None => Err(EngineError::Engine("it has no rows".into())),
                    }
                }
                .await;
                let keep = match first {
                    _ if stop.stopped() => false,
                    Err(error) => {
                        let _ = this.update(cx, |this, cx| {
                            this.notice = None;
                            marks.fail(started_at, cx);
                            seiza::perf::set_metric(cx, CSV_LOAD_METRIC, "failed");
                            this.load = Load::Failed {
                                name,
                                engine_stopped: matches!(error, EngineError::Stopped(_)),
                                message: error.to_string().into(),
                            };
                            cx.notify();
                        });
                        false
                    }
                    Ok((mut ingest, chunk)) => {
                        let shown = this.update_in(cx, |this, window, cx| {
                            this.csv_opened(
                                name,
                                &ingest,
                                chunk,
                                open,
                                stop.clone(),
                                started_at,
                                window,
                                cx,
                            )
                        });
                        let mut keep = shown.is_ok();
                        while keep {
                            let next = ingest.next().await;
                            if stop.stopped() {
                                keep = false;
                                break;
                            }
                            let last = !matches!(next, Some(Ok(_)));
                            keep = this
                                .update(cx, |this, cx| this.csv_progress(next, cx))
                                .is_ok();
                            if last {
                                break;
                            }
                        }
                        keep
                    }
                };
                if !keep {
                    // Whatever DuckDB was doing for this file has answered
                    // (the loop waits on it), so its tables can go.
                    let _ = engine.query(&crate::csv::drop_sql(open)).1.await;
                }
            })
            .detach();
        }
        self.load = Load::Opening {
            name,
            sample: false,
            downloading: false,
            _task: None,
            sent: Default::default(),
            csv: Some(stop),
        };
        cx.notify();
    }

    /// A CSV's first chunk is a table: show it.
    #[cfg(target_family = "wasm")]
    #[expect(
        clippy::too_many_arguments,
        reason = "the hand-off from the load task to the view"
    )]
    fn csv_opened(
        &mut self,
        name: SharedString,
        ingest: &crate::csv::Ingest,
        chunk: crate::csv::Chunk,
        open: u64,
        stop: crate::csv::Stop,
        started_at: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let marks = FILE_MARKS;
        let summary = FileSummary {
            name: name.to_string(),
            bytes: Some(ingest.size() as u64),
            rows: chunk.rows,
            row_groups: None,
            columns: ingest.columns().to_vec(),
            credit: None,
        };
        let view = Controller::of_file(
            SourceView {
                kind: SourceKind::Csv,
                name: summary.name.clone(),
                rows: summary.rows,
            },
            &summary.columns,
        );
        let mut chunks = crate::csv::Chunks::new(ingest.row_column());
        chunks.push(chunk.table, chunk.rows);
        chunks.set_memory(chunk.memory);
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        let table = cx.new(|cx| {
            crate::table::new(
                crate::table::Source::Csv(chunks),
                open,
                crate::views::ALL_ROWS,
                summary.rows,
                view.calls(),
                engine,
                cx,
            )
        });
        self.watch_table(&table, Some(marks), started_at, cx);
        let focus = table.read(cx).focus_handle().clone();
        window.focus(&focus, cx);
        self.file_open = open;
        self.stored_count = 0;
        let mut load = CsvLoad {
            state: IngestState::Loading,
            bytes: ingest.size() as u64,
            read: chunk.bytes_read as u64,
            chunks: 1,
            slowest_ms: chunk.ms,
            started_at,
            finished_at: None,
            widened: Vec::new(),
            open,
            stop,
        };
        if load.read >= load.bytes {
            load.state = IngestState::Done;
            load.finished_at = Some(seiza::marks::now());
            table.update(cx, |table, _| crate::table::finish(table));
        }
        self.mark_shown = Some(marks);
        self.load = Load::Open {
            summary: Box::new(summary),
            sample: false,
            table,
            view: Box::new(view),
            csv: Some(load),
            views: crate::views::Views::new(viewing::Slot::default()),
        };
        self.start_log();
        self.show_csv_stats(cx);
        cx.notify();
    }

    /// The load task's next step: another chunk, the end, or a failure.
    #[cfg(target_family = "wasm")]
    fn csv_progress(
        &mut self,
        next: Option<Result<crate::csv::Chunk, seiza_duckdb::EngineError>>,
        cx: &mut Context<Self>,
    ) {
        let Load::Open {
            summary,
            table,
            view,
            csv: Some(load),
            ..
        } = &mut self.load
        else {
            return;
        };
        match next {
            Some(Ok(chunk)) => {
                for column in &chunk.widened {
                    if let Some(info) = summary.columns.iter_mut().find(|info| info.name == *column)
                    {
                        load.widened.push((
                            column.clone(),
                            std::mem::replace(&mut info.data_type, "VARCHAR".into()),
                            summary.rows,
                        ));
                    }
                }
                if !chunk.widened.is_empty() {
                    // The table's columns change, which resets its order:
                    // the controller gives it the view back.
                    view.retype(&summary.columns);
                    let calls = view.calls();
                    table.update(cx, |table, cx| {
                        crate::table::widen(table, &chunk.widened, calls, cx)
                    });
                }
                summary.rows += chunk.rows;
                view.set_rows(summary.rows);
                self.log.set_rows(summary.rows);
                load.read = chunk.bytes_read as u64;
                load.chunks += 1;
                load.slowest_ms = load.slowest_ms.max(chunk.ms);
                table.update(cx, |table, cx| {
                    crate::table::grow(table, chunk.table, chunk.rows, chunk.memory, cx)
                });
            }
            None => {
                load.state = IngestState::Done;
                // A file of one chunk is done when it opens.
                load.finished_at.get_or_insert_with(seiza::marks::now);
                table.update(cx, |table, _| crate::table::finish(table));
            }
            Some(Err(error)) => {
                load.state = IngestState::Stopped(error.to_string().into());
                table.update(cx, |table, _| crate::table::finish(table));
            }
        }
        self.show_csv_stats(cx);
        cx.notify();
    }

    /// The overlay's CSV load stats: progress and throughput while loading,
    /// then the total time; chunks made and the slowest one.
    #[cfg(target_family = "wasm")]
    fn show_csv_stats(&self, cx: &mut App) {
        let Load::Open {
            csv: Some(load), ..
        } = &self.load
        else {
            return;
        };
        let now = seiza::marks::now();
        let progress = match (&load.state, load.finished_at) {
            (IngestState::Done, Some(finished)) => format!(
                "{} in {:.1} s · {:.1} MB/s",
                format_bytes(load.bytes),
                (finished - load.started_at) / 1000.0,
                load.throughput(finished)
            ),
            _ => load.describe(now),
        };
        seiza::perf::set_metric(cx, CSV_LOAD_METRIC, progress);
        seiza::perf::set_metric(
            cx,
            CSV_CHUNKS_METRIC,
            format!("{} · slowest {:.0} ms", load.chunks, load.slowest_ms),
        );
    }

    /// Marks each frame that shows a CSV's row count change, and the one
    /// that shows its load done: the CSV checks time the updates by them.
    #[cfg(target_family = "wasm")]
    fn mark_csv_shown(&mut self) {
        let shown = match &self.load {
            Load::Open {
                summary,
                csv: Some(load),
                ..
            } => Some((summary.rows, load.state_name())),
            _ => None,
        };
        if shown == self.shown_csv {
            return;
        }
        let before = std::mem::replace(&mut self.shown_csv, shown);
        let Some((rows, state)) = shown else {
            return;
        };
        if !crate::targets::measuring() {
            return;
        }
        if before.is_none_or(|(before, _)| before != rows) {
            drop(seiza::mark_after_current_task(CSV_ROWS_MARK));
        }
        if state == "done" && before.is_none_or(|(_, before)| before != "done") {
            drop(seiza::mark_after_current_task(CSV_DONE_MARK));
        }
    }

    /// On the first render showing the summary: marks it right after this
    /// frame is presented, and records start → shown.
    #[cfg(target_family = "wasm")]
    fn mark_summary_shown(&mut self, cx: &mut Context<Self>) {
        let Some(marks) = self.mark_shown.take() else {
            return;
        };
        // Queued now, inside the render; resolves after the present.
        let shown = seiza::mark_after_current_task(marks.shown);
        let started_at = self.opened_at;
        cx.spawn(async move |_, cx| {
            // No mark, no time: "—" rather than a guess.
            let step = match shown.await {
                Some(shown) => seiza::LoadStep::done(started_at, shown),
                None => seiza::LoadStep::skipped(started_at),
            };
            cx.update(|cx| seiza::perf::set_load_step(cx, OPEN_STEPS, marks.schema_step, step));
        })
        .detach();
    }

    /// Shows `table`'s first rows in the panel, as long as it's still the
    /// table shown.
    #[cfg(target_family = "wasm")]
    fn watch_table(
        &mut self,
        table: &Entity<RowTable>,
        marks: Option<Marks>,
        started_at: f64,
        cx: &mut Context<Self>,
    ) {
        // How each sort's copy came out: said in the frame's line. The
        // table is held weakly: the listener lives in its own delegate.
        let weak = cx.entity().downgrade();
        let shown = table.downgrade();
        let asker = weak.clone();
        let copies = self.copies.clone();
        let builder = weak.clone();
        let built_table = table.downgrade();
        table.update(cx, |table, _| {
            // A sort asked of the table builds its copy off it, the rows
            // kept; its sort is set once the copy is in.
            table.delegate_mut().on_built(move |built, cx| {
                let Some(table) = built_table.upgrade() else {
                    return;
                };
                let _ = builder.update(cx, |this, cx| this.sort_built(&table, built, cx));
            });
            let view = table.delegate_mut().view_mut();
            // A sort another view's copy holds already is read from it
            // (its source's SQL names the file's open, so views of two
            // files never meet).
            view.share_copies(copies);
            view.on_order(move |event, cx| {
                let Some(shown) = shown.upgrade() else {
                    return;
                };
                let _ = weak.update(cx, |this, cx| this.order_done(&shown, event, cx));
            });
            // Each copy builds when the queue gives its turn, one build at
            // a time across views (`crate::task`). Whether a view still
            // reads it is asked as it's queued, of every view: other views
            // may read it, whatever became of this one's.
            view.on_turn(move |asked, cx| {
                if asker
                    .update(cx, |this, cx| this.sort_asked(asked.clone(), cx))
                    .is_err()
                {
                    asked.turn.end();
                }
            });
        });
        cx.subscribe(table, move |this, table, event, cx| {
            let current = matches!(&this.load, Load::Open { table: shown, .. } if *shown == table);
            // Only the table on screen: a replaced one's late report would
            // overwrite the probes, and the shown one sends them only when
            // they change.
            if current {
                crate::table::publish(event);
                if let TallTableEvent::Scrollbar { track, .. } = event
                    && track.size.height > px(0.)
                {
                    this.laid_out = Some(table.entity_id());
                }
                // Page reads go first: a profile out waits while it scrolls.
                #[cfg(target_family = "wasm")]
                if let TallTableEvent::Scrollbar { track, thumb } = event {
                    this.profiling.scrollbar(
                        table.entity_id().as_u64(),
                        table.read(cx).rows(),
                        *track,
                        *thumb,
                        seiza::marks::now(),
                    );
                }
                if matches!(
                    event,
                    TallTableEvent::ColumnWidthsChanged(_)
                        | TallTableEvent::ColumnsMoved { .. }
                        | TallTableEvent::Pinned(_)
                        | TallTableEvent::ColumnsHidden(_)
                        | TallTableEvent::Sorted(_)
                ) {
                    this.table_changed(&table, event, cx);
                }
                match event {
                    TallTableEvent::FindStarted => {
                        this.find.started();
                        cx.notify();
                    }
                    TallTableEvent::Found(outcome) => {
                        this.find.found(outcome);
                        cx.notify();
                    }
                    _ => {}
                }
                // A sort taken, not a clear.
                if let TallTableEvent::Sorted(keys) = event
                    && !keys.is_empty()
                {
                    seiza::marks::mark("tycho:sorted");
                }
                if let TallTableEvent::SortRefused(_, refused) = event
                    && refused.message != crate::table::SORT_ASKED
                {
                    this.notice = Some(Notice::new(format!("Couldn't sort: {}.", refusal_words(&refused.message)).into(), true, About::Rows));
                    cx.notify();
                }
                this.table_pressed(&table, event, cx);
            }
            // The shown view has its rows: the views parked since give
            // up their pages, their reads behind its own.
            if current && matches!(event, TallTableEvent::Filled { .. }) {
                this.unload_parked(cx);
            }
            match event {
                // Delivered in the task that presents the frame (the table
                // emits it while rendering), so the mark lands right after it.
                TallTableEvent::Filled { first: true } => {
                    if current {
                        this.drawn = drawn_widths(&table, cx);
                    }
                    // A view's table opened later marks nothing of the file's.
                    let Some(marks) = marks else {
                        return;
                    };
                    let first_rows = seiza::mark_after_current_task(crate::table::FIRST_ROWS_MARK);
                    cx.spawn(async move |this, cx| {
                        let shown_ms = first_rows.await;
                        let _ = this.update(cx, |this, cx| {
                            let current = matches!(&this.load, Load::Open { table: shown, .. } if *shown == table);
                            if current {
                                seiza::perf::set_load_step(
                                    cx,
                                    OPEN_STEPS,
                                    marks.first_rows_step,
                                    match shown_ms {
                                        Some(shown) => seiza::LoadStep::done(started_at, shown),
                                        None => seiza::LoadStep::skipped(started_at),
                                    },
                                );
                            }
                        });
                    })
                    .detach();
                }
                TallTableEvent::ReadFailed if current => this.register_again(table, cx),
                _ => {}
            }
        })
        .detach();
    }

    /// What the shown table reports that the page answers: its selection
    /// (the active cell), its presses, and its copies.
    #[cfg(target_family = "wasm")]
    fn table_pressed(
        &mut self,
        table: &Entity<RowTable>,
        event: &TallTableEvent,
        cx: &mut Context<Self>,
    ) {
        use seiza_tall_table::{ClickKind, ClickTarget};

        use crate::frame::Rect;

        let index =
            |place: usize, cx: &App| table.read(cx).order().get(place).copied().unwrap_or(place);
        let pointer = |position: Point<Pixels>| Rect {
            x: position.x.into(),
            y: position.y.into(),
            width: 0.,
            height: 0.,
        };
        match event {
            TallTableEvent::Selected(selection) => {
                // A column's range picks no row (its anchor's row is the
                // first in view), so it leaves no active cell: the Row
                // tab says none is selected.
                let active = selection
                    .filter(|selection| {
                        !matches!(
                            selection,
                            seiza_tall_table::TallTableSelection::Columns { .. }
                        )
                    })
                    .map(|selection| {
                        let (row, place) = selection.anchor();
                        ActiveCell {
                            row,
                            column: index(place, cx),
                        }
                    });
                if active != self.active {
                    self.active = active;
                    cx.notify();
                }
            }
            TallTableEvent::Clicked(click) => match (click.kind, click.target) {
                // A header's press: at a phone, a finger's tap opens its
                // column's menu as a sheet (the page decides, by the
                // pointer and its width).
                (ClickKind::Press, ClickTarget::Column(place)) => {
                    let column = index(place, cx);
                    self.press("tap", column, None, Some(pointer(click.position)), cx);
                }
                (ClickKind::Context, ClickTarget::Column(place)) => {
                    let column = index(place, cx);
                    self.press("header", column, None, Some(pointer(click.position)), cx);
                }
                (ClickKind::Context, ClickTarget::Cell { row, column }) => {
                    let column = index(column, cx);
                    self.press("cell", column, Some(row), Some(pointer(click.position)), cx);
                }
                (ClickKind::Double, ClickTarget::Cell { row, column }) => {
                    let column = index(column, cx);
                    self.press("double", column, Some(row), None, cx);
                }
                _ => {}
            },
            TallTableEvent::HeaderIconPressed(press) => {
                let bounds = press.bounds;
                let at = Rect {
                    x: bounds.origin.x.into(),
                    y: bounds.origin.y.into(),
                    width: bounds.size.width.into(),
                    height: bounds.size.height.into(),
                };
                self.press("icon", press.column, None, Some(at), cx);
            }
            // The popover opened on a cell outside the selection (a cue's
            // press: Enter opens it on the active cell alone) selects that
            // cell, the range dropped; inside it, the selection stays, a
            // peek (`docs/DECISIONS.md`, "Scope", 2026-11-25).
            TallTableEvent::Popover(Some(cell)) => {
                Self::select_popover_cell(table, *cell, true, cx);
            }
            // Its button, pressed or by Enter: its cell selected first, even
            // inside a range, so the Row tab (which follows the selection)
            // shows the popover's row.
            TallTableEvent::PopoverButton(cell) => {
                Self::select_popover_cell(table, *cell, false, cx);
                self.open_after_frame = Some((cell.column, cell.row));
                cx.notify();
            }
            TallTableEvent::Copy(copy) => self.copied(table, copy, cx),
            _ => {}
        }
    }

    /// Selects the popover's cell `cell` alone, unless `outside_only` and
    /// it's inside the selection already. No scroll: the popover's cell is
    /// in view, and a selection on its own cell leaves the popover open.
    #[cfg(target_family = "wasm")]
    fn select_popover_cell(
        table: &Entity<RowTable>,
        cell: seiza_tall_table::PopoverCell,
        outside_only: bool,
        cx: &mut Context<Self>,
    ) {
        use seiza_tall_table::TallTableSelection;

        let Some(place) = table
            .read(cx)
            .order()
            .iter()
            .position(|&index| index == cell.column)
        else {
            return;
        };
        let current = table.read(cx).selection();
        if outside_only && current.is_some_and(|selection| selection.contains(cell.row, place)) {
            return;
        }
        let at = (cell.row, place);
        let alone = TallTableSelection::Cells {
            anchor: at,
            head: at,
        };
        if current != Some(alone) {
            table.update(cx, |table, cx| table.set_selection(Some(alone), cx));
        }
    }

    /// Sends the page a press on column `column` (its index), on a cell of
    /// `row` or its header.
    #[cfg(target_family = "wasm")]
    fn press(
        &self,
        kind: &'static str,
        column: usize,
        row: Option<u64>,
        at: Option<crate::frame::Rect>,
        cx: &App,
    ) {
        let Load::Open { view, .. } = &self.load else {
            return;
        };
        if column >= view.columns().len() {
            return;
        }
        let value = row.and_then(|row| self.cell_text(row, column, crate::row::PRESS_CHARS, cx));
        crate::frame::press(&crate::frame::Press {
            kind,
            column: crate::frame::ColumnFacts::of(view, column),
            row,
            value,
            at,
        });
    }

    /// Cell `row`, `column` (its index)'s exact text, cut at `most`
    /// characters, if the table holds its page: none for NULL too.
    #[cfg(target_family = "wasm")]
    fn cell_text(&self, row: u64, column: usize, most: usize, cx: &App) -> Option<String> {
        let Load::Open { table, .. } = &self.load else {
            return None;
        };
        let (page, at) = table.read(cx).delegate().loaded(row)?;
        let value = seiza_tall_table::TallTablePage::value(&*page, at, column);
        crate::row::text(value, most).0
    }

    /// Enter on a cell the table's popover doesn't open on (a number, a
    /// value that fits): the page opens its row.
    /// Only while the table has focus: its selection outlives it (focus
    /// lost goes to the workbench's root), and a key the table never saw
    /// isn't a key on its cell.
    fn open_row(&mut self, _: &OpenRow, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(target_family = "wasm")]
        if let (Some(active), Load::Open { table, .. }) = (self.active, &self.load)
            && table.read(cx).focus_handle().is_focused(window)
        {
            self.press("enter", active.column, Some(active.row), None, cx);
            return;
        }
        #[cfg(not(target_family = "wasm"))]
        let _ = window;
        cx.propagate();
    }

    /// A copy's event, to the clipboard's writer; a copy it can't write is
    /// cancelled. What became of it is said by [`Workbench::copy_outcome`].
    #[cfg(target_family = "wasm")]
    fn copied(
        &mut self,
        table: &Entity<RowTable>,
        copy: &seiza_tall_table::TallTableCopy,
        cx: &mut Context<Self>,
    ) {
        if self.clipboard.event(copy).is_some() {
            table.update(cx, |table, cx| table.cancel_copy(cx));
        }
    }

    /// What became of the last copy started, from the clipboard's writer
    /// (`crate::frame::copy_outcome`, on GPUI's next turn): a copy that
    /// didn't reach the clipboard is said in the frame's line (Cmd/Ctrl+C
    /// past its cells, a text past the clipboard's size, a page that didn't
    /// read, the browser's refusal, or no clipboard here), and a copy that
    /// starts clears the line a last one left.
    #[cfg(target_family = "wasm")]
    pub(crate) fn copy_outcome(
        &mut self,
        outcome: tall_table_bridge::clipboard::Outcome,
        cx: &mut Context<Self>,
    ) {
        use tall_table_bridge::clipboard::{Failure, Outcome};

        let Load::Open { table, .. } = &self.load else {
            return;
        };
        let text = match outcome {
            Outcome::Declined { rows, columns } => Some((
                format!(
                    "Nothing was copied: {} cells are more than a key copies at once ({}). Select fewer to copy them.",
                    format_count(rows.saturating_mul(columns as u64)),
                    format_count(table.read(cx).copy_options().key_max_cells),
                ),
                false,
            )),
            Outcome::Failed {
                reason: Failure::TooLarge { max_bytes, .. },
                ..
            } => Some((
                format!(
                    "Nothing was copied: the text is past {}, the most a copy holds. Select fewer rows to copy them.",
                    format_bytes(max_bytes as u64)
                ),
                false,
            )),
            Outcome::Failed {
                reason: Failure::Read(error),
                ..
            } => Some((
                format!("Nothing was copied: rows of it didn't read ({error})."),
                true,
            )),
            Outcome::Refused { .. } => Some((
                "Nothing was copied: the browser didn't let Tycho write to the clipboard.".into(),
                true,
            )),
            Outcome::Unavailable { .. } => Some((
                "Nothing was copied: this page can't write to the clipboard.".into(),
                true,
            )),
            Outcome::Copying { .. } => {
                if self
                    .notice
                    .as_ref()
                    .is_some_and(|notice| notice.about == About::Copy)
                {
                    self.notice = None;
                    cx.notify();
                }
                None
            }
            // Written, writing, a cancel (Escape, another copy), or the table
            // closed: nothing to say.
            _ => None,
        };
        if let Some((text, error)) = text {
            self.notice = Some(Notice::new(text.into(), error, About::Copy));
            cx.notify();
        }
    }

    /// Row `row`'s values, each cut at `most` characters, answered on
    /// `answer`: from the page the table holds, else read alone (Tycho's
    /// rule 3). None with no file open, past the rows, or when the read
    /// fails.
    #[cfg(target_family = "wasm")]
    pub(crate) fn row_values(
        &mut self,
        row: u64,
        most: usize,
        answer: futures::channel::oneshot::Sender<Option<crate::row::RowValues>>,
        cx: &mut Context<Self>,
    ) {
        let Load::Open { table, view, .. } = &self.load else {
            let _ = answer.send(None);
            return;
        };
        let rows = table.read(cx).delegate();
        if row >= table.read(cx).rows() {
            let _ = answer.send(None);
            return;
        }
        if let Some((page, at)) = rows.loaded(row) {
            let _ = answer.send(Some(crate::row::read(view, &*page, at, row, most)));
            return;
        }
        let read = rows.read(row..row + 1);
        let table = table.clone();
        cx.spawn(async move |this, cx| {
            let page = read.await;
            let values = this
                .update(cx, |this, _| match (&this.load, page) {
                    // Still the file it was asked of.
                    (
                        Load::Open {
                            table: shown, view, ..
                        },
                        Ok(page),
                    ) if *shown == table && page.num_rows() == 1 => {
                        Some(crate::row::read(view, &page, 0, row, most))
                    }
                    _ => None,
                })
                .ok()
                .flatten();
            let _ = answer.send(values);
        })
        .detach();
    }

    /// What the toolbar of the shown grouped view (`view`, its table
    /// `table`) says that only the workbench knows: the view it came from,
    /// while it's open, and the rows "Show all rows" opens under
    /// `duplicates`' own filter, every grouping's count of the rows of its
    /// groups over one row.
    fn grouped_tools(
        &self,
        grouped: &mut crate::frame::Grouped,
        view: &crate::view::Controller,
        table: &crate::table::RowTable,
    ) {
        let Some(crate::view::Of::Grouping(grouping)) = view.of() else {
            return;
        };
        let from = self.views().and_then(|views| {
            let from = views.shown().from.filter(|from| views.is_open(*from))?;
            Some(views.get(from)?.name.text())
        });
        grouped.from = crate::frame::Grouped::from_words(from.as_deref(), grouping.filters.len());
        // A table that failed stays unnamed too: it isn't being read.
        let failed = self
            .views()
            .is_some_and(|views| views.shown().payload.failed.is_some());
        grouped.reading = !failed
            && matches!(
                table.delegate().view().query(),
                crate::table::Source::Stored(stored) if stored.table.is_empty()
            );
        if let crate::table::Source::Stored(stored) = table.delegate().view().query()
            && let [filter] = view.filters()
            && view
                .columns()
                .get(grouping.keys.len())
                .map(|count| &count.name)
                == Some(&filter.column)
            && filter.op == crate::filter::Op::Gt
            && filter.period.is_none()
            && filter.value == crate::filter::Values::One(crate::filter::Value::Number(1.into()))
        {
            grouped.behind = Some(stored.repeated);
        }
    }

    /// Row `row` of a grouped view's table as its "Show rows" (the cell
    /// menu's): the `rows` command and its group's rows; none in a view of
    /// rows, or past its rows.
    #[cfg(target_family = "wasm")]
    pub(crate) fn group_rows(
        &mut self,
        row: u64,
        answer: futures::channel::oneshot::Sender<Option<crate::group::GroupRows>>,
        cx: &mut Context<Self>,
    ) {
        let keys = match &self.load {
            Load::Open { view, .. } => match view.of() {
                Some(crate::view::Of::Grouping(grouping)) => grouping.keys.len(),
                _ => {
                    let _ = answer.send(None);
                    return;
                }
            },
            _ => {
                let _ = answer.send(None);
                return;
            }
        };
        let (values, read) = futures::channel::oneshot::channel();
        self.row_values(row, usize::MAX, values, cx);
        cx.spawn(async move |_, _| {
            let rows = read
                .await
                .ok()
                .flatten()
                .and_then(|values| crate::group::GroupRows::of(&values, keys));
            let _ = answer.send(rows);
        })
        .detach();
    }

    /// A page read of the open Parquet file failed: registers the file
    /// again under a new SQL name, then has the table read from it. After a
    /// failed HTTP range read, DuckDB-Wasm reads those bytes wrong under
    /// that name for good ("TProtocolException: Invalid data"), network or
    /// not, even registered again under it; a new name starts clean,
    /// at the cost of parsing the footer again. If registering fails too
    /// (still offline), the rows keep their error, and it tries again when
    /// its window ([`reregister_window_ms`]) passes.
    #[cfg(target_family = "wasm")]
    fn register_again(&mut self, table: Entity<RowTable>, cx: &mut Context<Self>) {
        let now = seiza::marks::now();
        // Only for the table shown, while it has failed reads, and while
        // the engine runs: a timer or a failed registration can come back
        // after another file opened, or after a success fixed it.
        let shown = matches!(&self.load, Load::Open { table: shown, .. } if *shown == table);
        let engine_up = !cx
            .try_global::<EngineStatus>()
            .is_some_and(EngineStatus::is_down);
        if !shown || !engine_up || !table.read(cx).has_failed_reads() {
            return;
        }
        let Some((name, source)) = self.parquet_source.clone() else {
            return;
        };
        if let Some(at) = self.reregistered_at {
            let wait = reregister_window_ms(self.reregistrations) - (now - at);
            if wait > 0.0 {
                // Rows in view don't retry on their own: come back then.
                if self.reregister_later.is_none() {
                    self.reregister_later = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(wait as u64))
                            .await;
                        let _ = this.update(cx, |this, cx| {
                            this.reregister_later = None;
                            this.register_again(table, cx);
                        });
                    }));
                }
                return;
            }
        }
        self.reregistered_at = Some(now);
        self.reregistrations += 1;
        let name = format!(
            "{}-r{}.parquet",
            name.trim_end_matches(".parquet"),
            self.reregistrations
        );
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        cx.spawn(async move |this, cx| {
            let Ok(info) = engine.register_file(&name, source).await else {
                // Still offline, say: try again once the window passes.
                let _ = this.update(cx, |this, cx| this.register_again(table, cx));
                return;
            };
            let _ = this.update(cx, |this, cx| {
                let shown =
                    matches!(&this.load, Load::Open { table: shown, .. } if *shown == table);
                if !shown {
                    return;
                }
                if let (Some(before), Some(counter)) = (&this.read_counter, info.bytes_read) {
                    this.read_counter = Some(counter.continuing(before));
                }
                // The failures that scheduled it are being retried now.
                this.reregister_later = None;
                table.update(cx, |table, cx| {
                    crate::table::read_from(table, name.clone(), cx)
                });
                // Every other view of the file's rows reads it there too.
                let others: Vec<Entity<RowTable>> = match &this.load {
                    Load::Open { views, .. } => views
                        .list()
                        .iter()
                        .filter_map(|view| view.payload.parked.as_ref())
                        .map(|parked| parked.table.clone())
                        .collect(),
                    _ => Vec::new(),
                };
                for other in others {
                    let parquet = matches!(
                        other.read(cx).delegate().view().query(),
                        crate::table::Source::Parquet(_)
                    );
                    if parquet {
                        other.update(cx, |other, cx| {
                            crate::table::read_from(other, name.clone(), cx)
                        });
                    }
                }
            });
        })
        .detach();
    }

    /// The panel's rows for the open file: what DuckDB has read of it, and
    /// the table's scrolling and paging. Runs at the panel's refresh.
    #[cfg(target_family = "wasm")]
    fn refresh_panel(&mut self, cx: &mut Context<Self>) {
        let now = seiza::marks::now();
        let (read, size, table) = match &self.load {
            Load::Open {
                summary,
                table,
                csv,
                ..
            } => (
                match csv {
                    Some(load) => Some(load.read),
                    None => self
                        .read_counter
                        .as_ref()
                        .map(seiza_duckdb::ReadCounter::get),
                },
                summary.bytes,
                Some(table.clone()),
            ),
            _ => (None, None, None),
        };
        // Bytes transferred, not distinct bytes: DuckDB reads a range again
        // once its readahead buffer has moved on, so past the file's size
        // a share would be meaningless.
        let read = match (read, size) {
            (Some(read), Some(size)) if read > size => {
                format!(
                    "{} transferred · file {}",
                    format_bytes(read),
                    format_bytes(size)
                )
            }
            (Some(read), Some(size)) if size > 0 => format!(
                "{} of {} ({:.1}%)",
                format_bytes(read),
                format_bytes(size),
                read as f64 * 100.0 / size as f64
            ),
            (Some(read), _) => format_bytes(read),
            (None, _) => "—".into(),
        };
        seiza::perf::set_metric(cx, READ_METRIC, read);
        let Some(table) = table else {
            for metric in [ROWS_PER_S_METRIC, CACHE_HITS_METRIC, PAGES_METRIC] {
                seiza::perf::set_metric(cx, metric, "—");
            }
            return;
        };
        let stats = table.update(cx, |table, _| table.stats(now));
        let activity = stats.activity;
        seiza::perf::set_metric(
            cx,
            ROWS_PER_S_METRIC,
            format_count(activity.rows_per_s.round() as u64),
        );
        seiza::perf::set_metric(
            cx,
            CACHE_HITS_METRIC,
            if activity.frames == 0 {
                "—".to_string()
            } else {
                format!(
                    "{:.0}% of {} frames",
                    activity.filled_frames as f64 * 100.0 / activity.frames as f64,
                    activity.frames
                )
            },
        );
        seiza::perf::set_metric(
            cx,
            PAGES_METRIC,
            format!(
                "{} loaded · {} in flight · {} cancelled · {}",
                stats.loaded_pages,
                stats.in_flight,
                stats.draining,
                format_bytes(stats.cache_bytes as u64)
            ),
        );
    }

    /// Publishes what the workbench shows to `globalThis.__tychoWorkbench`,
    /// for the Playwright checks.
    fn publish(&self, window: &Window, cx: &App) {
        if !crate::targets::measuring() {
            return;
        }
        let focused = if let Load::Open { table, .. } = &self.load
            && table.read(cx).focus_handle().is_focused(window)
        {
            Some("table")
        } else if self.focus_handle.is_focused(window) {
            Some("workbench")
        } else {
            None
        };
        let (state, name, rows) = match &self.load {
            Load::Idle => ("idle", None, None),
            Load::Opening { name, .. } => ("opening", Some(name.as_ref()), None),
            Load::Open { summary, .. } => ("open", Some(summary.name.as_str()), Some(summary.rows)),
            Load::Failed { name, .. } => ("failed", Some(name.as_ref()), None),
        };
        let csv = match &self.load {
            Load::Open {
                csv: Some(load), ..
            } => Some(load),
            _ => None,
        };
        let message = match &self.load {
            Load::Failed { message, .. } => Some(message.as_ref()),
            _ => None,
        };
        let status = self.message(cx);
        crate::targets::publish_workbench(&crate::targets::WorkbenchProbe {
            state,
            name,
            rows,
            message,
            notice: self.notice.as_ref().map(|notice| notice.text.as_ref()),
            ingest: csv.map(CsvLoad::state_name),
            read_bytes: csv.map(|load| load.read),
            chunks: csv.map(|load| load.chunks),
            focused,
            engine: EngineView::of(&cx.try_global::<EngineStatus>().cloned().unwrap_or_default())
                .state,
            status: status.as_ref().map(|line| line.text.as_str()),
        });
    }

    /// The workbench's one line in the frame: what's loading, or what
    /// failed. The engine's own state is the status bar's
    /// ([`EngineView`]); this adds what it means for the file.
    fn message(&self, cx: &App) -> Option<Line> {
        let engine = cx.try_global::<EngineStatus>().cloned().unwrap_or_default();
        let line = |text: String, error: bool| Some(Line { text, error });
        match (&engine, &self.load, &self.notice) {
            (EngineStatus::Failed(message), _, _) => line(
                // WebKit's import error ends in a period of its own.
                format!(
                    "The engine didn't load: {}. Retry loads it again.",
                    message.trim_end_matches('.')
                ),
                true,
            ),
            (
                EngineStatus::Stopped(_),
                Load::Failed {
                    name,
                    engine_stopped: true,
                    ..
                },
                _,
            ) => line(
                format!(
                    "The engine stopped while {name} was open, and the file closed with it. \
                     Retry starts a new engine; then open the file again."
                ),
                true,
            ),
            (EngineStatus::Stopped(message), _, _) => line(
                format!("The engine stopped ({message}). Retry starts a new one."),
                true,
            ),
            // A file refused while the sample downloads says why.
            (
                _,
                Load::Opening {
                    downloading: true, ..
                },
                Some(notice),
            ) if notice.error => line(notice.text.to_string(), true),
            (
                _,
                Load::Opening {
                    downloading: true, ..
                },
                _,
            ) => line("Downloading the sample…".into(), false),
            (EngineStatus::Loading, Load::Opening { .. }, _) => {
                line("Waiting for the engine to load…".into(), false)
            }
            (_, Load::Opening { name, .. }, _) => line(format!("Reading {name}…"), false),
            (_, Load::Open { .. }, _) if self.counting_now() => line("Filtering…".into(), false),
            (_, Load::Open { table, view, .. }, _) if table.read(cx).delegate().sorting() => {
                let name = view
                    .sort()
                    .map(|(index, _)| view.columns()[index].name.clone())
                    .unwrap_or_default();
                line(format!("Sorting by {name}…"), false)
            }
            // With a file open a notice is the page's own, over the
            // table's foot (`Workbench::notice_view`).
            (_, Load::Open { .. }, _) => None,
            (_, _, Some(notice)) => line(notice.text.to_string(), notice.error),
            (_, Load::Failed { name, message, .. }, _) => {
                line(format!("Couldn't open {name}: {message}"), true)
            }
            (EngineStatus::Loading | EngineStatus::Ready { .. }, _, _) => None,
        }
    }

    /// The notice over the table's foot: what was refused, or said of a
    /// step, while a file is open (with none, it's the first screen's
    /// line, [`Workbench::message`]). Apart from the line of progress, and
    /// numbered, so the same refusal said again shows again
    /// (`docs/DECISIONS.md`, "Scope", 2026-11-29).
    fn notice_view(&self) -> Option<crate::frame::NoticeView> {
        match (&self.load, &self.notice) {
            (Load::Open { .. }, Some(notice)) => Some(notice.view()),
            _ => None,
        }
    }

    /// Whether a filter's index is being built.
    fn filtering_now(&self) -> bool {
        #[cfg(target_family = "wasm")]
        return self.filtering.is_some();
        #[cfg(not(target_family = "wasm"))]
        false
    }

    /// A filter's index is being built: its count isn't known yet (one
    /// built, waiting for its sort's copy of its rows, is counted).
    fn counting_now(&self) -> bool {
        #[cfg(target_family = "wasm")]
        return self
            .filtering
            .as_ref()
            .is_some_and(|filtering| !filtering.copying);
        #[cfg(not(target_family = "wasm"))]
        false
    }

    /// The count of rows a filter's index found, while its rows wait for
    /// their sort's copy: the chips are the new filters', so the count is
    /// too (`Some(None)`: every row of the source), not the rows on screen.
    fn copying_shown(&self) -> Option<Option<u64>> {
        #[cfg(target_family = "wasm")]
        return self
            .filtering
            .as_ref()
            .filter(|filtering| filtering.copying)
            .map(|filtering| filtering.shown);
        #[cfg(not(target_family = "wasm"))]
        None
    }

    /// What the page's frame shows ([`crate::frame`]).
    fn frame_view(&self, cx: &App) -> FrameView {
        let engine = cx.try_global::<EngineStatus>().cloned().unwrap_or_default();
        let file = match &self.load {
            Load::Open {
                summary,
                sample,
                csv,
                table,
                view,
                ..
            } => Some(FileView {
                name: summary.name.clone(),
                sample: *sample,
                // A grouped view's rows are its groups, never the file's.
                facts: crate::frame::facts(
                    summary,
                    (!matches!(view.of(), Some(crate::view::Of::Grouping(_)))
                        && (!self.rows_applied.is_empty()
                            || table.read(cx).delegate().view().filtered()))
                    .then(|| table.read(cx).rows()),
                ),
                rows: summary.rows,
                load: csv.as_ref().map(|load| {
                    #[cfg(target_family = "wasm")]
                    let now = seiza::marks::now();
                    #[cfg(not(target_family = "wasm"))]
                    let now = load.started_at;
                    load.describe(now)
                }),
                credit: summary.credit.clone(),
                notes: csv
                    .iter()
                    .flat_map(|load| {
                        let widened = load.widened.iter().map(|(column, was, rows)| Line {
                            text: format!(
                                "{column} is shown as text: a value after row {} isn't a {was}.",
                                format_count(*rows)
                            ),
                            error: false,
                        });
                        let stopped = match &load.state {
                            IngestState::Stopped(message) => Some(Line {
                                text: format!(
                                    "Stopped reading after row {}: {message}. The rows before it are shown.",
                                    format_count(summary.rows)
                                ),
                                error: true,
                            }),
                            _ => None,
                        };
                        widened.chain(stopped)
                    })
                    .collect(),
            }),
            _ => None,
        };
        let busy = match &self.load {
            Load::Opening { sample: true, .. } => Some("sample"),
            Load::Opening { .. } => Some("file"),
            _ => None,
        };
        let panel = self.panel();
        FrameView {
            engine: EngineView::of(&engine),
            file,
            busy,
            message: self.message(cx),
            notice: self.notice_view(),
            panel: seiza::perf::is_visible(cx),
            log: self.log.view(),
            answer: self.answer.clone(),
            active: self.active,
            columns: self.columns.clone(),
            find: self.find.facts(match &self.load {
                // A match in a column hidden since has no place: not
                // landed, so Escape goes back where find opened.
                Load::Open { table, view, .. } => table
                    .read(cx)
                    .current_match()
                    .is_some_and(|cell| !view.is_hidden(cell.column)),
                _ => false,
            }),
            tools: match &self.load {
                Load::Open { view, table, .. } => {
                    let shown = self.copying_shown().unwrap_or_else(|| {
                        (!self.rows_applied.is_empty()
                            || table.read(cx).delegate().view().filtered())
                        .then(|| table.read(cx).rows())
                    });
                    let mut tools = crate::frame::Tools::of(
                        view,
                        shown,
                        self.filtering_now().then_some(self.rows_applied.as_slice()),
                    );
                    // Its index built, only its sort's copy to come: the
                    // count is known, its chips still wait.
                    tools.counting = self.counting_now();
                    // An arrow's sort is the table's until it lands: the
                    // chip names the sort asked, not the controller's.
                    let (sort, waiting) = crate::table::sort_chip(table.read(cx), view.sort());
                    tools.sort = crate::frame::SortFacts::of(view, sort, waiting);
                    if let Some(grouped) = &mut tools.grouped {
                        self.grouped_tools(grouped, view, table.read(cx));
                    }
                    tools.failed = self
                        .views()
                        .is_some_and(|views| views.shown().payload.failed.is_some());
                    tools
                }
                _ => crate::frame::Tools::default(),
            },
            profiles: panel.profiles,
            null_shares: panel.null_shares,
            views: {
                #[cfg_attr(
                    not(target_family = "wasm"),
                    expect(unused_mut, reason = "only the web build opens files")
                )]
                let mut views = self.view_facts();
                #[cfg(target_family = "wasm")]
                self.view_lines(&mut views, cx);
                views
            },
            #[cfg(target_family = "wasm")]
            holds: self.holding.written.clone(),
            #[cfg(not(target_family = "wasm"))]
            holds: Default::default(),
            tasks: self.tasks.written(),
        }
    }

    /// The asked columns' profiles as the left panel draws them, and each
    /// column's null share: written again only when what they're drawn
    /// from changed (`Profiling::panel_key`), else the last ones.
    fn panel(&self) -> PanelWritten {
        #[cfg(target_family = "wasm")]
        let now = seiza::marks::now();
        #[cfg(not(target_family = "wasm"))]
        let now = 0.0;
        let open = matches!(self.load, Load::Open { .. });
        let own_rows = matches!(&self.load, Load::Open { view, .. } if view.of().is_none());
        let key = ((open, own_rows), self.profiling.panel_key(now));
        if let Some(written) = &*self.panel_written.borrow()
            && written.key == key
        {
            return written.clone();
        }
        let written = PanelWritten {
            key,
            profiles: self.panel_profiles(now),
            null_shares: if open {
                std::rc::Rc::new(crate::panel::null_shares(&self.profiling.null_counts()))
            } else {
                Default::default()
            },
        };
        *self.panel_written.borrow_mut() = Some(written.clone());
        written
    }

    /// The asked columns' profiles as the left panel draws them, of the
    /// open file's columns.
    fn panel_profiles(&self, now: f64) -> std::rc::Rc<[crate::panel::PanelProfile]> {
        let Load::Open { view, .. } = &self.load else {
            return std::rc::Rc::from([]);
        };
        let footer = self.profiling.footer_nulls();
        // `duplicates` reads a view of the file's own rows: in a grouped
        // view, or a view of a grouping's rows, it's refused, so no lead.
        let own_rows = view.of().is_none();
        self.profiling
            .facts(now)
            .iter()
            .filter_map(|facts| {
                let column = view
                    .columns()
                    .iter()
                    .find(|column| column.name == facts.column)?;
                let mut profile = crate::panel::PanelProfile::of(facts, column, &footer);
                if !own_rows {
                    profile.lead = None;
                }
                Some(profile)
            })
            .collect()
    }

    /// The Row tab's Previous row and Next row (`crate::frame`'s
    /// `select`): cell `row`, column `column` (its index) made the
    /// selection, a cell as an arrow key's move makes it (on the nearest
    /// shown column when that one is hidden), and scrolled into view the
    /// least distance. Focus stays where it is (the tab's button).
    #[cfg(target_family = "wasm")]
    pub(crate) fn select_cell(&mut self, row: u64, column: usize, cx: &mut Context<Self>) {
        use seiza_tall_table::TallTableSelection;

        let Load::Open { table, view, .. } = &self.load else {
            return;
        };
        let order = table.read(cx).order();
        let Some(place) = order.iter().position(|&index| index == column) else {
            return;
        };
        // The active cell can sit on a hidden column (a range keeps its
        // anchor through a hide, and select-all's is the first place): a
        // cell there alone isn't a selection, so the step lands on the
        // nearest shown column, right first, as the table's own keys do.
        let shown = |place: &usize| !view.is_hidden(order[*place]);
        let Some(place) = (place..order.len())
            .find(shown)
            .or_else(|| (0..place).rev().find(shown))
        else {
            return;
        };
        if row >= table.read(cx).rows() {
            return;
        }
        let cell = (row, place);
        table.update(cx, |table, cx| {
            table.select_in_view(
                Some(TallTableSelection::Cells {
                    anchor: cell,
                    head: cell,
                }),
                cx,
            )
        });
    }

    /// A cell's menu's "Focus row in panel" (`crate::frame`'s `open_row`):
    /// cell `row` of column `column` (its index) selected alone, then its
    /// row opened with focus at its field, once the page has the selection
    /// (`open_after_frame`). A hidden column's cell can't be selected and
    /// isn't opened.
    #[cfg(target_family = "wasm")]
    pub(crate) fn open_row_at(&mut self, row: u64, column: usize, cx: &mut Context<Self>) {
        use seiza_tall_table::TallTableSelection;

        let Load::Open { table, view, .. } = &self.load else {
            return;
        };
        if view.is_hidden(column) || row >= table.read(cx).rows() {
            return;
        }
        let Some(place) = table
            .read(cx)
            .order()
            .iter()
            .position(|&index| index == column)
        else {
            return;
        };
        let at = (row, place);
        table.update(cx, |table, cx| {
            table.set_selection(
                Some(TallTableSelection::Cells {
                    anchor: at,
                    head: at,
                }),
                cx,
            )
        });
        self.open_after_frame = Some((column, row));
        cx.notify();
    }

    /// A cell's menu's Copy (`crate::frame`'s `copy`): the table's
    /// selection, as Cmd/Ctrl+C copies it, its events going to the
    /// clipboard as a key's do (`copied`); the table given focus.
    #[cfg(target_family = "wasm")]
    pub(crate) fn copy_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Load::Open { table, .. } = &self.load else {
            return;
        };
        let table = table.clone();
        table.update(cx, |table, cx| {
            table.copy(cx);
        });
        let focus = table.read(cx).focus_handle().clone();
        window.focus(&focus, cx);
    }

    /// The column's menu's Fit (`crate::frame`'s `fit`): column `index`
    /// fitted to its values by the table, as a double-click on its header's
    /// edge fits it, and the table given focus. The width comes back as the
    /// table's own change (`table_changed`), an entry in the log.
    #[cfg(target_family = "wasm")]
    pub(crate) fn fit_column(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Load::Open { table, .. } = &self.load else {
            return;
        };
        let table = table.clone();
        table.update(cx, |table, cx| table.fit_column(index, window, cx));
        let focus = table.read(cx).focus_handle().clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    /// `?bench`'s pin hook (`crate::frame`'s `__tychoPin`): pins the shown
    /// table's first `columns`, as the column's menu will. It drives the
    /// table, never the view, which reads the count back from the table.
    /// Whether a table was shown.
    #[cfg(target_family = "wasm")]
    pub(crate) fn pin_for_bench(&mut self, columns: usize, cx: &mut Context<Self>) -> bool {
        let Load::Open { table, view, .. } = &mut self.load else {
            return false;
        };
        let pinned = table.update(cx, |table, cx| {
            table.set_pinned(columns, cx);
            table.pinned()
        });
        // `Pinned` comes only when the run in effect changes, and a count
        // too wide to pin changes none: the count is read from the table.
        if view.set_pinned(pinned) {
            self.publish_view();
        }
        true
    }

    /// The open file's view, for completion and for checking an action.
    fn catalog(&self) -> Option<Catalog> {
        let Load::Open { view, csv, .. } = &self.load else {
            return None;
        };
        Some(Catalog {
            view: (**view).clone(),
            loading: csv
                .as_ref()
                .is_some_and(|load| load.state == IngestState::Loading),
            lines: self.profiling.lines(view.columns()),
            spans: self.profiling.spans(),
            building: self.rows_wait(),
        })
    }

    /// Gives completion the open file's view when it changed: compared in
    /// place, since this runs every render.
    fn publish_catalog(&mut self) {
        let lines = self.profiling.revision();
        let same = match (&self.shown_catalog, &self.load) {
            (Some(Some(shown)), Load::Open { view, csv, .. }) => {
                self.catalog_lines == lines
                    && shown.building == self.rows_wait()
                    && shown.view == **view
                    && shown.loading
                        == csv
                            .as_ref()
                            .is_some_and(|load| load.state == IngestState::Loading)
            }
            (Some(None), Load::Open { .. }) | (None, _) | (Some(Some(_)), _) => false,
            (Some(None), _) => true,
        };
        if same {
            return;
        }
        let catalog = self.catalog();
        #[cfg(target_family = "wasm")]
        crate::frame::set_catalog(catalog.clone());
        self.shown_catalog = Some(catalog);
        self.catalog_lines = lines;
    }

    /// The log starts again with the file just opened.
    #[cfg(target_family = "wasm")]
    fn start_log(&mut self) {
        if let Load::Open { summary, view, .. } = &self.load {
            self.log
                .open(&summary.name, view, self.origin, crate::log::now());
        }
    }

    /// The shown table changed its widths, order, or pins: the view takes
    /// it, from the table as it is now, and a change the table made by
    /// itself (a drag; a command's own calls come back as none) is an
    /// entry in the log.
    #[cfg(target_family = "wasm")]
    fn table_changed(
        &mut self,
        table: &Entity<RowTable>,
        event: &TallTableEvent,
        cx: &mut Context<Self>,
    ) {
        let (order, pinned) = {
            let table = table.read(cx);
            (table.order().to_vec(), table.pinned())
        };
        let Load::Open { view, .. } = &mut self.load else {
            return;
        };
        let before = (**view).clone();
        if view.take(event, &order, pinned) {
            let had = self.log.current_id();
            self.log
                .table_changed(&before, view, &self.drawn, crate::log::now());
            // Its rows as the rows in view are: a filter's, or counting.
            if let Some(id) = self.log.current_id()
                && Some(id) != had
            {
                let reply = self.rows_reply(cx);
                self.log.settle(id, reply);
                self.count_current(Asked::Later);
            }
            self.publish_view();
            cx.notify();
        }
        self.drawn = drawn_widths(table, cx);
    }

    /// A command from the bar, typed or pasted (`crate::frame::command`):
    /// run all or none, answered in the bar, and kept in the log (but a
    /// sentence, `open`, and `undo`, which the bar answers alone). Only an
    /// action needs a file open: the rest are answered as completion's
    /// preview answers them.
    #[cfg(target_family = "wasm")]
    pub(crate) fn command(
        &mut self,
        text: &str,
        origin: Origin,
        ask: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The bar's next command cancels a question still out; a click
        // leaves it unless it changes the rows (`question_outlived`).
        if origin.from_the_bar() {
            self.cancel_question();
        }
        // Every answer the command gives is given before it returns.
        self.asking = ask;
        if origin == Origin::Click
            && self
                .notice
                .as_ref()
                .is_some_and(|notice| notice.about == About::Click)
        {
            self.notice = None;
        }
        self.run_command(text, origin, window, cx);
        // A click's command comes from a menu or the column list, where no
        // bar is open: a refusal is said in the frame's line instead.
        if origin == Origin::Click
            && let Some(answer) = &self.answer
            && answer.ask == ask
            && (answer.error || answer.kind == "refused")
        {
            self.notice = Some(Notice::new(
                answer.text.clone().into(),
                answer.error,
                About::Click,
            ));
            cx.notify();
        }
        self.asking = 0;
    }

    #[cfg(target_family = "wasm")]
    fn run_command(
        &mut self,
        text: &str,
        origin: Origin,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::command::{Parsed, Step, plan};
        use crate::log::Reply;

        let parsed = crate::command::parse(text);
        if parsed == Parsed::Empty {
            return;
        }
        let catalog = self.catalog();
        let open = catalog.is_some();
        let at = crate::log::now();
        let written = shorten(text.trim());
        match parsed {
            Parsed::Empty => {}
            Parsed::Sentence => self.say("sentence", plan::SENTENCE.into(), Vec::new(), false, cx),
            Parsed::Open => self.say("open", plan::OPEN.into(), Vec::new(), false, cx),
            Parsed::Later { verb, goal, step } => {
                let answer = plan::later(verb, goal, step);
                if !open {
                    self.say("later", answer, Vec::new(), false, cx);
                    return;
                }
                self.log.note(
                    Some(written.clone()),
                    written,
                    Reply::Answer(answer.clone()),
                    origin,
                    at,
                );
                self.say("later", answer, Vec::new(), false, cx);
            }
            Parsed::Error(why) if !open => self.say("refused", why, Vec::new(), true, cx),
            Parsed::Error(why) => {
                self.log.note(
                    Some(written.clone()),
                    written,
                    Reply::Error(why.clone()),
                    origin,
                    at,
                );
                self.say("refused", why, Vec::new(), true, cx);
            }
            Parsed::Action { steps, .. } => match catalog {
                None => self.say("nofile", plan::NO_FILE.into(), Vec::new(), false, cx),
                Some(_) if steps == [Step::Undo] => self.undo(window, cx),
                Some(catalog) => match plan::plan(&steps, &catalog) {
                    Err(refusal) => {
                        let lines = steps.iter().map(Step::written).collect::<Vec<_>>();
                        let words = steps.iter().map(Step::words).collect::<Vec<_>>();
                        self.refused(
                            shorten(&lines.join("\n")),
                            shorten(&words.join("\n")),
                            &refusal,
                            origin,
                            at,
                            cx,
                        );
                    }
                    Ok(plan) => self.run(plan, origin, at, window, cx),
                },
            },
        }
    }

    /// Runs a checked action: the controller first, then the table, whose
    /// events come back as no change; then the row brought into view and
    /// focus on the table.
    #[cfg(target_family = "wasm")]
    fn run(
        &mut self,
        mut plan: crate::command::Plan,
        origin: Origin,
        at: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A step that opens a view is the action's last: the steps before
        // it change the view it's taken in, then it opens its own.
        if let Some(opening) = plan.opens.take() {
            let Some(step) = plan.steps.pop() else {
                return;
            };
            if !plan.steps.is_empty() && !self.run_steps(plan, origin, at, false, window, cx) {
                return;
            }
            self.open_view(opening, step, origin, at, window, cx);
            return;
        }
        self.run_steps(plan, origin, at, true, window, cx);
    }

    /// Runs a checked action's steps on the shown view, said in the bar if
    /// `say`: whether it ran (none of it did if not).
    #[cfg(target_family = "wasm")]
    fn run_steps(
        &mut self,
        plan: crate::command::Plan,
        origin: Origin,
        at: f64,
        say: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use crate::log::Reply;

        if let Some(ask) = plan.ask.clone() {
            let step = &plan.steps[0];
            self.ask(ask, step.line.clone(), step.words.clone(), origin, at, cx);
            return true;
        }
        let Load::Open { table, view, .. } = &mut self.load else {
            return false;
        };
        let table = table.clone();
        let laid_out = self.laid_out == Some(table.entity_id());
        // Capped, as a typed line is: a pasted action can be any length.
        let lines = shorten(
            &plan
                .steps
                .iter()
                .map(|step| step.line.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        );
        let steps: Vec<String> = plan.steps.iter().map(|step| step.words.clone()).collect();
        let words = shorten(&steps.join("\n"));
        let reply = if plan.changed {
            let before = (**view).clone();
            let columns = !view.same_columns(&plan.view);
            let asked = if view.same_rows(&plan.view) {
                Asked::Later
            } else {
                Asked::Own
            };
            **view = plan.view.clone();
            let calls = view.calls();
            // After any pin Tycho makes, the table's count into the view.
            let (pinned, drawn) = table.update(cx, |table, cx| {
                calls.arrange(columns, table, cx);
                (table.pinned(), table.pinned_in_effect())
            });
            view.set_pinned(pinned);
            // A pin the table can't draw (the run would pass half its
            // width) leaves its column scrolling: the action is refused,
            // all or none, and the view given back. The table's events
            // from both come back as no change.
            // Before the table's first layout its run in effect reads 0
            // whatever fits, so it's judged only once the table has a width.
            if laid_out && let Some(refusal) = plan.undrawn_pin(view, drawn) {
                **view = before;
                let calls = view.calls();
                let pinned = table.update(cx, |table, cx| {
                    calls.arrange(columns, table, cx);
                    table.pinned()
                });
                view.set_pinned(pinned);
                self.refused(lines, words, &refusal, origin, at, cx);
                return false;
            }
            // The rows and the sort first: what they refuse at once gives
            // the whole action back, all or none, and is said in the bar.
            let rows_notice = self.notice.clone();
            if !self.sync_rows(cx) {
                let why = match self.notice.take() {
                    Some(notice) if notice.about == About::Rows => notice.text.to_string(),
                    other => {
                        self.notice = other;
                        "Couldn't filter or sort.".into()
                    }
                };
                self.notice = rows_notice;
                let Load::Open { view, .. } = &mut self.load else {
                    return false;
                };
                **view = before;
                let calls = view.calls();
                let pinned = table.update(cx, |table, cx| {
                    calls.arrange(columns, table, cx);
                    table.pinned()
                });
                view.set_pinned(pinned);
                self.sync_rows(cx);
                self.publish_view();
                let refusal = crate::command::Refusal {
                    step: None,
                    written: lines.clone(),
                    why,
                    error: true,
                };
                self.refused(lines, words, &refusal, origin, at, cx);
                return false;
            }
            let reply = self.rows_reply(cx);
            let Load::Open { view, .. } = &self.load else {
                return false;
            };
            self.log
                .step(Some(lines), words, reply.clone(), origin, at, view.view());
            self.count_current(asked);
            self.publish_view();
            reply
        } else {
            // A jump alone, or steps that undo each other (`pin x`, then
            // `unpin x`): no state to keep.
            let reply = Reply::Answer(match (plan.jump, &plan.find) {
                (Some(row), _) => format!("Row {} is in view", format_count(row + 1)),
                (None, Some(_)) => "Its matches are highlighted in the table.".into(),
                (None, None) => "The view is as it was.".into(),
            });
            self.log.note(Some(lines), words, reply.clone(), origin, at);
            reply
        };
        if let Some(row) = plan.jump {
            table.update(cx, |table, cx| table.jump_to(row, cx));
        }
        // Find's term highlights its matches, and opens find's bar on it
        // (the page opens it when `opens` changes).
        if let Some(term) = plan.find {
            self.find.set_term(Some(term.clone()));
            self.find.opens += 1;
            table.update(cx, |table, cx| table.set_find(Some(term.into()), cx));
        }
        let focus = table.read(cx).focus_handle().clone();
        window.focus(&focus, cx);
        if say {
            self.say("done", reply.text(), steps, false, cx);
        }
        true
    }

    /// An action refused, nothing of it run: a log entry, and the bar's
    /// answer.
    #[cfg(target_family = "wasm")]
    fn refused(
        &mut self,
        lines: String,
        words: String,
        refusal: &crate::command::Refusal,
        origin: Origin,
        at: f64,
        cx: &mut Context<Self>,
    ) {
        use crate::log::Reply;

        let answer = refusal.to_string();
        let reply = if refusal.error {
            Reply::Error(answer.clone())
        } else {
            Reply::Answer(answer.clone())
        };
        self.log.note(Some(lines), words, reply, origin, at);
        self.say("refused", answer, Vec::new(), refusal.error, cx);
    }

    /// Gives the shown table's source the controller's filters and the
    /// table its sort, after the controller changed (`docs/DECISIONS.md`,
    /// "Table and paging", 2026-11-26). Filters first: the index is built off the
    /// table, then the source takes it and the table `replace_rows` with
    /// its count in one update, which tells the source the sort again over
    /// it (one rebuild); the sort's own change goes in that same update.
    /// A sort alone is the table's `set_sort`. What can't be made gives
    /// the controller back what the table has, said in the frame's line:
    /// whether everything asked was given (a filter being built counts,
    /// its failure said when it comes).
    #[cfg(target_family = "wasm")]
    fn sync_rows(&mut self, cx: &mut Context<Self>) -> bool {
        // A view whose rows a task is still making is filtered once
        // they're in.
        if self.shown_building() {
            return true;
        }
        let Load::Open { table, view, .. } = &mut self.load else {
            return true;
        };
        let table = table.clone();
        let wanted = view.filters().to_vec();
        let target = self
            .filtering
            .as_ref()
            .map_or(&self.rows_applied, |filtering| &filtering.filters);
        // Every group's rows keep a condition of their own, filters or
        // none: a table not given its index yet (a duplicate of the view)
        // builds it, whatever the filters say.
        let all_rows = matches!(view.of(), Some(crate::view::Of::AllRows { .. }));
        let unbuilt =
            all_rows && self.filtering.is_none() && !table.read(cx).delegate().view().filtered();
        let mut applied = true;
        if wanted != *target || unbuilt {
            if let Some(mut filtering) = self.filtering.take() {
                // Its entries aren't counted, unless an index for the same
                // filters is built again (an action refused, given back).
                let entries = std::mem::take(&mut filtering.entries);
                for &(id, asked) in &entries {
                    // One given back keeps its count, but a view's opening,
                    // still counting, has none to keep.
                    let counting =
                        self.log.entries().iter().any(|entry| {
                            entry.id == id && entry.reply == crate::log::Reply::Counting
                        });
                    if asked != Asked::Restored || counting {
                        self.log
                            .settle(id, crate::log::Reply::Answer(NOT_COUNTED.into()));
                    }
                }
                self.uncounted = Some((filtering.filters.clone(), entries));
                // Its rows never shown: their index and copy go.
                if filtering.copying {
                    table.read(cx).delegate().forget_asked();
                }
                filtering.stop();
            }
            if wanted == self.rows_applied && !unbuilt {
                // Back to the rows in effect: nothing to build.
            } else if wanted.is_empty() && !all_rows {
                let (keys, sortable) = (view.sort_keys(), view.is_sortable());
                let rows = {
                    use seiza_duckdb::view::RowSource as _;
                    table.read(cx).delegate().view().query().rows()
                };
                // Every row again: with a sort, its copy of them is built
                // first, the rows on screen kept meanwhile. Refused, the
                // rows come at once and the sort is refused with them.
                if let Some(key) = keys.first().copied().filter(|_| crate::table::keeps_rows())
                    && table
                        .update(cx, |table, cx| {
                            table.delegate_mut().ask_rows(None, Some(key), cx)
                        })
                        .is_ok()
                {
                    self.filtering = Some(Filtering::copying(wanted, Vec::new(), None));
                    cx.notify();
                    return true;
                }
                let refused = table.update(cx, |table, cx| {
                    table.delegate().forget_asked();
                    table.delegate_mut().view_mut().set_filter(None);
                    table.replace_rows(rows, seiza_tall_table::ViewAt::Top, cx);
                    crate::table::sort_to(table, keys, sortable, cx)
                });
                self.rows_applied.clear();
                self.clear_rows_notice();
                let sorted = self.sort_refused(refused, cx);
                cx.notify();
                return sorted;
            } else {
                let condition = self.rows_condition(&wanted, cx);
                let job = condition.and_then(|where_sql| {
                    // Filters that compile to nothing keep every row:
                    // there are some, so that can't be.
                    let where_sql = where_sql.ok_or("no filter compiled")?;
                    table.read(cx).delegate().view().filter_job(where_sql)
                });
                let Load::Open { view, .. } = &mut self.load else {
                    return true;
                };
                match job {
                    Err(why) => {
                        // The rows stay as they are; the sort still goes on.
                        view.set_filters(self.rows_applied.clone());
                        self.rows_notice(format!("Couldn't filter: {}.", refusal_words(&why)));
                        applied = false;
                    }
                    Ok(job) => {
                        // Built when the queue gives its turn.
                        let turn = seiza_duckdb::view::Turn::new();
                        let job = job.after(turn.clone());
                        let handle = job.handle();
                        let filters = wanted.clone();
                        let rows = {
                            use seiza_duckdb::view::RowSource as _;
                            table.read(cx).delegate().view().query().rows()
                        };
                        let task = cx.spawn(async move |this, cx| {
                            // Taken as soon as it's built; its turn ends
                            // after its checkpoint.
                            let (result, settle) = job.answer().await;
                            let _ = this.update(cx, |this, cx| {
                                this.filtered(&table, filters, result, cx);
                            });
                            settle.finish().await;
                        });
                        let entries = match self.uncounted.take() {
                            Some((filters, entries)) if filters == wanted => {
                                for &(id, asked) in &entries {
                                    if asked != Asked::Restored {
                                        self.log.settle(id, crate::log::Reply::Counting);
                                    }
                                }
                                entries
                            }
                            _ => Vec::new(),
                        };
                        self.filtering = Some(Filtering {
                            handle: Some(handle),
                            filters: wanted,
                            entries,
                            task: Some(task),
                            copying: false,
                            shown: None,
                        });
                        if let Some(views) = self.views() {
                            let (id, name) = (views.current(), views.shown().name.text());
                            self.queue_turn(
                                crate::task::Kind::Filter,
                                id,
                                format!("Filtering {name}"),
                                format!("the filter of {name}"),
                                Some(rows),
                                crate::peak::Build::Index {
                                    rows,
                                    // Every group's rows read through their
                                    // grouping's condition, over the file's.
                                    condition: all_rows.then_some(crate::peak::Condition { rows }),
                                },
                                turn,
                                cx,
                            );
                        } else {
                            // No queue to wait for: built at once.
                            turn.give();
                        }
                        // Its sort goes with it, once it's built.
                        cx.notify();
                        return true;
                    }
                }
            }
        }
        // An index still building takes the sort once it's in; rows
        // waiting for their copy take it with them (`table::sort_to`).
        if self
            .filtering
            .as_ref()
            .is_none_or(|filtering| filtering.copying)
        {
            let Load::Open { view, .. } = &self.load else {
                return applied;
            };
            let (keys, sortable) = (view.sort_keys(), view.is_sortable());
            let refused = table.update(cx, |table, cx| {
                crate::table::sort_to(table, keys, sortable, cx)
            });
            applied &= self.sort_refused(refused, cx);
        }
        cx.notify();
        applied
    }

    /// The condition the shown view's rows are kept by under `filters`:
    /// theirs, and for every group's rows ("Show all rows") their
    /// grouping's, written by the one function that writes each. None
    /// keeps every row.
    #[cfg(target_family = "wasm")]
    fn rows_condition(
        &self,
        filters: &[crate::filter::Filter],
        cx: &App,
    ) -> Result<Option<String>, String> {
        let Load::Open { view, .. } = &self.load else {
            return Ok(None);
        };
        let own = crate::filter::where_sql(filters, view.columns()).map_err(|(_, why)| why)?;
        let Some(crate::view::Of::AllRows {
            grouping,
            filters: grouped,
        }) = view.of()
        else {
            return Ok(own);
        };
        let (source, _) = self.file_parts(cx).ok_or("the file is closed")?;
        let groups = grouping
            .all_rows_sql(tasks::scan_of(&source), view.columns(), grouped)
            .map_err(|why| why.to_string())?;
        Ok(Some(match own {
            Some(own) => format!("({own}) AND {groups}"),
            None => groups,
        }))
    }

    /// A filter's index came back: the source takes it and the table its
    /// count, the sort with it, in one update.
    #[cfg(target_family = "wasm")]
    fn filtered(
        &mut self,
        table: &Entity<RowTable>,
        filters: Vec<crate::filter::Filter>,
        result: Result<Option<seiza_duckdb::view::Filtered>, String>,
        cx: &mut Context<Self>,
    ) {
        let Load::Open {
            table: shown,
            views,
            ..
        } = &mut self.load
        else {
            return;
        };
        // A parked view's: given to its table when it's shown again.
        if shown != table {
            let parked = views.iter_mut().find_map(|view| {
                view.payload
                    .parked
                    .as_mut()
                    .filter(|parked| parked.table == *table)
            });
            if let Some(parked) = parked
                && parked
                    .filtering
                    .as_ref()
                    .is_some_and(|filtering| filtering.filters == filters)
                && let Some(filtering) = parked.filtering.take()
            {
                parked.finished = Some(viewing::Finished {
                    filters,
                    result,
                    entries: filtering.answered(),
                });
            }
            return;
        }
        let current = self
            .filtering
            .as_ref()
            .is_some_and(|filtering| filtering.filters == filters);
        if !current {
            return;
        }
        let entries = self
            .filtering
            .take()
            .map(Filtering::answered)
            .unwrap_or_default();
        self.apply_filtered(table, filters, result, entries, cx);
    }

    /// A filter's index for the shown table, built or not: the source
    /// takes it and the table its count, the sort with it, in one update;
    /// its entries counted, or failed.
    #[cfg(target_family = "wasm")]
    fn apply_filtered(
        &mut self,
        table: &Entity<RowTable>,
        filters: Vec<crate::filter::Filter>,
        result: Result<Option<seiza_duckdb::view::Filtered>, String>,
        entries: Waiting,
        cx: &mut Context<Self>,
    ) {
        let Load::Open { view, .. } = &mut self.load else {
            return;
        };
        match result {
            Ok(Some(filtered)) => {
                let rows = filtered.rows();
                let (mut keys, sortable) = (view.sort_keys(), view.is_sortable());
                // An arrow pressed while the index built goes with its rows
                // (its `Sorted` takes it into the controller as it lands).
                if let Some((Some(pressed), crate::table::Over::InView)) =
                    table.read(cx).delegate().asked()
                {
                    keys = vec![pressed];
                }
                // With a sort, its copy of the new rows is built first, the
                // rows and the sort on screen kept meanwhile
                // (`docs/DECISIONS.md`, "Scope", 2026-12-01); refused, the
                // rows come with the refusal.
                let asked = keys
                    .first()
                    .copied()
                    .filter(|_| crate::table::keeps_rows())
                    .map(|key| {
                        table.update(cx, |table, cx| {
                            table
                                .delegate_mut()
                                .ask_rows(Some(filtered.clone()), Some(key), cx)
                        })
                    });
                let refused = match asked {
                    Some(Ok(())) => {
                        self.filtering = Some(Filtering::copying(filters, entries, Some(rows)));
                        cx.notify();
                        return;
                    }
                    Some(Err(refused)) => {
                        table.update(cx, |table, cx| {
                            table.delegate().forget_asked();
                            table.delegate_mut().view_mut().set_filter(Some(filtered));
                            table.replace_rows(rows, seiza_tall_table::ViewAt::Top, cx);
                        });
                        Some(refused)
                    }
                    None => table.update(cx, |table, cx| {
                        table.delegate().forget_asked();
                        table.delegate_mut().view_mut().set_filter(Some(filtered));
                        table.replace_rows(rows, seiza_tall_table::ViewAt::Top, cx);
                        crate::table::sort_to(table, keys, sortable, cx)
                    }),
                };
                self.rows_in(rows, filters, entries, refused, cx);
            }
            Ok(None) => {}
            Err(why) => {
                // The rows stay as they are; the sort the step asked for
                // still goes on (it waited for the filter).
                view.set_filters(self.rows_applied.clone());
                let (keys, sortable) = (view.sort_keys(), view.is_sortable());
                let refused = table.update(cx, |table, cx| {
                    crate::table::sort_to(table, keys, sortable, cx)
                });
                self.sort_refused(refused, cx);
                let why = format!("Couldn't filter: {}.", refusal_words(&why));
                self.fail_entries(&entries, &why, cx);
                self.publish_view();
                self.rows_notice(why);
            }
        }
        cx.notify();
    }

    /// The shown table has its filters' `rows` (its index, or every row):
    /// they're the rows applied, and `entries` are counted, unless the
    /// sort the steps asked for was `refused` over them, when they fail
    /// as a filter that couldn't be built.
    #[cfg(target_family = "wasm")]
    fn rows_in(
        &mut self,
        rows: u64,
        filters: Vec<crate::filter::Filter>,
        entries: Waiting,
        refused: Option<seiza_tall_table::SortRefused>,
        cx: &mut Context<Self>,
    ) {
        self.rows_applied = filters;
        self.clear_rows_notice();
        if !self.sort_refused(refused, cx) {
            let why = self
                .notice
                .as_ref()
                .map_or_else(|| "Couldn't sort.".into(), |notice| notice.text.to_string());
            self.fail_entries(&entries, &why, cx);
            cx.notify();
            return;
        }
        let Load::Open { view, .. } = &self.load else {
            return;
        };
        // Every row again (no filter, no index: a sort's copy of them
        // landed) is said as a step at rest says it, with no "of". Read
        // from the filters and what the view is made of, as `sync_rows`
        // decides what to build, never from the table's index: every
        // group's rows are some of the file's with no filter.
        let chosen = !self.rows_applied.is_empty()
            || matches!(view.of(), Some(crate::view::Of::AllRows { .. }));
        let shown = chosen.then_some(rows);
        let reply = crate::log::Reply::shown(view, shown);
        for (id, _) in entries {
            self.log.settle(id, reply.clone());
        }
        // A filter that leaves no row is applied, and said. A view that
        // says why it has none (`duplicates` with nothing repeating) has
        // said it.
        let answered = self
            .views()
            .is_some_and(|views| views.shown().payload.answer.is_some());
        if rows == 0 && self.notice.is_none() && !answered {
            self.notice = Some(Notice::new(
                "No row matches the filters: undo, or clear one.".into(),
                false,
                About::Rows,
            ));
        }
        cx.notify();
    }

    /// A sort the table refused at once: the controller takes the table's
    /// sort back, and the frame's line says why. Whether none was refused.
    #[cfg(target_family = "wasm")]
    fn sort_refused(
        &mut self,
        refused: Option<seiza_tall_table::SortRefused>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(refused) = refused else {
            return true;
        };
        // Asked: the copy builds off the table, the controller keeps it.
        if refused.message == crate::table::SORT_ASKED {
            return true;
        }
        if let Load::Open { table, view, .. } = &mut self.load {
            let sort = table
                .read(cx)
                .sort()
                .first()
                .map(|key| (key.column, crate::filter::Direction::of(key.direction)));
            view.set_sort(sort);
        }
        self.publish_view();
        self.rows_notice(format!(
            "Couldn't sort: {}.",
            refusal_words(&refused.message)
        ));
        false
    }

    /// A sort asked of a view: held [`SORT_HOLD`], then it waits its turn
    /// in the queue, named for its column ("Sorting by name"). Replaced
    /// within the hold (an arrow pressed twice, a column tried after
    /// another), it never takes a turn, and sends nothing
    /// (`docs/DECISIONS.md`, "Scope", 2026-11-30, "Shared copies").
    #[cfg(target_family = "wasm")]
    fn sort_asked(&mut self, asked: seiza_duckdb::view::SortAsked, cx: &mut Context<Self>) {
        // The copy its view read before: its task goes to another view
        // reading it, or stops.
        self.sync_sort_tasks(None, cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SORT_HOLD).await;
            let queued = this.update(cx, |this, cx| this.queue_sort(asked.clone(), cx));
            if queued.is_err() {
                asked.turn.end();
            }
        })
        .detach();
    }

    /// A sort held [`SORT_HOLD`] takes its place in the queue, as the task
    /// of the first view in the list reading its copy, where the Engine
    /// tab says the copy (`holds::Shares`), so its ring and what it has
    /// taken so far are on that row; with none reading it, it never builds.
    #[cfg(target_family = "wasm")]
    fn queue_sort(&mut self, asked: seiza_duckdb::view::SortAsked, cx: &mut Context<Self>) {
        if asked.turn.is_ended() {
            return;
        }
        let readers = self.copy_readers(&asked.table, None, cx);
        let Some((id, name, build)) = readers.first().copied().and_then(|id| {
            let (table, controller) = self.view_parts(id)?;
            let name = controller.columns().get(asked.column)?.name.clone();
            // Its copy holds every column of the rows in view, read through
            // every group's rows' condition where its view has one, which
            // DuckDB evaluates over the file's rows.
            use seiza_duckdb::view::RowSource as _;
            let query = table.read(cx).delegate().view().query();
            let condition = matches!(controller.of(), Some(crate::view::Of::AllRows { .. }))
                .then(|| crate::peak::Condition { rows: query.rows() });
            let build = crate::peak::Build::Sort {
                rows: asked.rows,
                row_bytes: crate::peak::row_bytes(controller.columns(), query.bytes_per_row()),
                condition,
            };
            Some((id, name, build))
        }) else {
            // No view reads it: it never builds.
            asked.turn.end();
            return;
        };
        if let Some(task) = self.queue_turn(
            crate::task::Kind::Sort,
            id,
            format!("Sorting by {name}"),
            format!("the sort by {name}"),
            Some(asked.rows),
            build,
            asked.turn,
            cx,
        ) {
            self.tasks.name_table(task, asked.table);
        }
    }

    /// The views whose table reads the sort's copy `table`, in the list's
    /// order, but `leaving` (a view closing, whose table still holds it).
    #[cfg(target_family = "wasm")]
    pub(super) fn copy_readers(
        &self,
        table: &str,
        leaving: Option<crate::views::ViewId>,
        cx: &App,
    ) -> Vec<crate::views::ViewId> {
        let Some(views) = self.views() else {
            return Vec::new();
        };
        views
            .list()
            .iter()
            .filter(|view| Some(view.id) != leaving)
            .filter(|view| {
                self.view_parts(view.id).is_some_and(|(shown, _)| {
                    let rows = shown.read(cx).delegate();
                    rows.view().copy_table() == Some(table)
                        || rows.asked_table().as_deref() == Some(table)
                })
            })
            .map(|view| view.id)
            .collect()
    }

    /// Each sort's task is the first view's in the list reading its copy,
    /// where the Engine tab says it: one whose view no longer reads it
    /// (re-sorted, cleared, joined to another view's copy, or `leaving`,
    /// closing), or no longer comes first (a view before it now reads it,
    /// or the list moved), is handed to the one that does; with none, a
    /// running one is stopping until DuckDB answers its cancel (a waiting
    /// one's turn the engine has ended, which takes it out).
    #[cfg(target_family = "wasm")]
    pub(super) fn sync_sort_tasks(&mut self, leaving: Option<crate::views::ViewId>, cx: &App) {
        let moves: Vec<(crate::task::TaskId, Option<crate::views::ViewId>)> = self
            .tasks
            .list()
            .iter()
            .filter(|task| task.kind == crate::task::Kind::Sort && !task.stopping)
            .filter_map(|task| {
                let readers = self.copy_readers(task.table.as_deref()?, leaving, cx);
                let first = readers.first().copied();
                (first != Some(task.view)).then_some((task.id, first))
            })
            .collect();
        if moves.is_empty() {
            return;
        }
        for (id, to) in moves {
            match to {
                Some(view) => self.tasks.hand_over(id, view),
                None => self.tasks.stop(id),
            }
        }
        self.publish_views();
    }

    /// A sort's build stopped (its task's Stop, or its chip's ×): its
    /// view gets back what its rows show (`docs/DECISIONS.md`, "Scope",
    /// 2026-12-01, (c)). A sort asked off the table is given up, its copy
    /// stopped in DuckDB, the controller back to the table's sort and the
    /// step that asked it said stopped in the log; rows asked with a sort
    /// come without it; a copy the table reads (`?sort_rows=reset`) clears
    /// its sort, as before. A parked view's controller and log follow
    /// when it's shown (`Parked::sort_cleared`).
    #[cfg(target_family = "wasm")]
    pub(super) fn stop_sort(&mut self, view: crate::views::ViewId, cx: &mut Context<Self>) {
        use crate::table::Over;

        let Load::Open {
            table: shown,
            views,
            ..
        } = &mut self.load
        else {
            return;
        };
        let current = views.current() == view;
        let table = if current {
            shown.clone()
        } else if let Some(parked) = views
            .get_mut(view)
            .and_then(|slot| slot.payload.parked.as_mut())
        {
            // A refusal said first is still said when it's shown.
            parked
                .sort_cleared
                .get_or_insert(viewing::SortCleared::Stopped);
            parked.table.clone()
        } else {
            return;
        };
        match table.read(cx).delegate().asked() {
            Some((_, Over::InView)) => {
                table.read(cx).delegate().forget_asked();
                if current {
                    self.sort_given_back(&table, cx);
                }
            }
            // Its rows wait on with the sort before it; asked under that
            // sort (a filter changed under it), they come with none
            // (`land_shown`), the controller following.
            Some((asked, Over::Rows(filter))) => {
                let before = table.read(cx).sort().first().copied();
                let next = before.filter(|_| asked != before);
                if current {
                    self.sort_given_back(&table, cx);
                }
                let _ = table.update(cx, |table, cx| {
                    table.delegate_mut().ask_rows(filter, next, cx)
                });
            }
            None => {
                let _ = table.update(cx, |table, cx| table.set_sort(Vec::new(), cx));
            }
        }
        self.sync_sort_tasks(None, cx);
        cx.notify();
    }

    /// The shown view's sort asked was stopped: the step that asked it is
    /// said stopped in the log (those after it keep theirs over the sort
    /// on screen), and the controller takes the table's sort.
    #[cfg(target_family = "wasm")]
    pub(super) fn sort_given_back(&mut self, table: &Entity<RowTable>, cx: &mut Context<Self>) {
        self.sort_ended(table, None, cx);
    }

    /// [`Self::sort_given_back`], the step said stopped, or with `failed`
    /// a refusal in those words (its copy couldn't be built).
    #[cfg(target_family = "wasm")]
    pub(super) fn sort_ended(
        &mut self,
        table: &Entity<RowTable>,
        failed: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let Load::Open { view, .. } = &mut self.load else {
            return;
        };
        let before = table
            .read(cx)
            .sort()
            .first()
            .map(|key| (key.column, crate::filter::Direction::of(key.direction)));
        let asked = view.view().sort;
        view.set_sort(before);
        let before = view.view().sort;
        let was = self.log.current_id();
        if let Some(asked) = asked
            && Some(&asked) != before.as_ref()
        {
            match failed {
                Some(why) => self.log.sort_failed(&asked, before.as_ref(), why),
                None => self.log.sort_stopped(&asked, before.as_ref()),
            };
        }
        // The stopped step was current (an action's other steps with it):
        // the view goes back to the entry before it, as a failed filter's
        // action does.
        if self.log.current_id() != was
            && let Some(state) = self.log.current().and_then(|entry| entry.view.clone())
        {
            let _ = self.give_back(&state, cx);
        }
        self.publish_view();
    }

    /// A filter's build stopped (its index's Stop, or a waiting filter
    /// chip's ×): its view gets back the filters its rows show
    /// (`docs/DECISIONS.md`, "Scope", 2026-12-01, (c)), the index (or its
    /// sort's copy of the new rows) stopped in DuckDB, and the steps that
    /// asked for it said stopped in the log. Nothing is read again.
    #[cfg(target_family = "wasm")]
    pub(super) fn stop_filter(&mut self, view: crate::views::ViewId, cx: &mut Context<Self>) {
        // Its index's task, running, says it's stopping until DuckDB
        // answers the cancel (a waiting one leaves as its turn ends).
        let building: Vec<_> = self
            .tasks
            .list()
            .iter()
            .filter(|task| task.view == view && task.kind == crate::task::Kind::Filter)
            .map(|task| task.id)
            .collect();
        for id in building {
            self.tasks.stop(id);
        }
        let Load::Open {
            table: shown,
            views,
            ..
        } = &mut self.load
        else {
            return;
        };
        if views.current() != view {
            // A parked view's: its controller goes back to the filters its
            // rows show, the steps stopped.
            let Some(parked) = views
                .get_mut(view)
                .and_then(|slot| slot.payload.parked.as_mut())
            else {
                return;
            };
            let Some(filtering) = parked.filtering.take() else {
                return;
            };
            if filtering.copying {
                parked.table.read(cx).delegate().forget_asked();
            }
            // Its rows' copy in already (built or failed): they never
            // come, and their index goes, however they were asked.
            if let Some(index) = parked
                .landing
                .take()
                .and_then(crate::table::Built::unlanded)
            {
                parked.table.read(cx).delegate().view().discard(index);
            }
            // Asked by `undo` or the way back alone: the log's current
            // entry is what it asked, so a step says the rows on screen
            // stayed, as a shown view's Stop says it (below). Never left
            // for the view's showing to build again: that would undo the
            // Stop, and leave the steps after it counting for good.
            let restored = asked_back_alone(&filtering.entries);
            parked.view.set_filters(parked.rows_applied.clone());
            let ids = |wanted: Asked| -> Vec<u32> {
                filtering
                    .entries
                    .iter()
                    .filter(|&&(_, asked)| asked == wanted)
                    .map(|&(id, _)| id)
                    .collect()
            };
            let (own, later) = (ids(Asked::Own), ids(Asked::Later));
            // The steps after it keep theirs over the rows on screen.
            let state = parked.view.view();
            let filtered = !parked.rows_applied.is_empty()
                || parked.table.read(cx).delegate().view().filtered();
            let reply = crate::log::Reply::shown(
                &parked.view,
                filtered.then(|| parked.table.read(cx).rows()),
            );
            filtering.stop();
            if !own.is_empty() {
                self.log.stopped(&own);
            }
            for id in later {
                self.log
                    .rebase(id, &state.filters, state.sort.as_ref(), reply.clone());
            }
            if restored {
                // The step is its view's, which isn't the one shown.
                let shown = self.log.shown();
                self.log.show(view);
                self.log.step(
                    None,
                    STOPPED_BACK.into(),
                    reply,
                    Origin::Click,
                    crate::log::now(),
                    state,
                );
                self.log.show(shown);
            }
            self.sync_sort_tasks(None, cx);
            self.publish_views();
            cx.notify();
            return;
        }
        let table = shown.clone();
        let Some(filtering) = self.filtering.take() else {
            return;
        };
        if filtering.copying {
            table.read(cx).delegate().forget_asked();
        }
        let entries = filtering.entries.clone();
        filtering.stop();
        // The controller first: the steps after it are rebased onto it.
        if let Load::Open { view, .. } = &mut self.load {
            view.set_filters(self.rows_applied.clone());
        }
        let restored = asked_back_alone(&entries);
        self.end_entries(&entries, None, cx);
        // Asked by `undo` or the way back alone: the log's current entry is
        // what it asked, so a step says the rows on screen stayed.
        if restored {
            let reply = self.rows_reply(cx);
            if let Load::Open { view, .. } = &self.load {
                self.log.step(
                    None,
                    STOPPED_BACK.into(),
                    reply,
                    Origin::Click,
                    crate::log::now(),
                    view.view(),
                );
            }
        }
        // Whatever the log gave back, the rows on screen are the filters'.
        if let Load::Open { view, .. } = &mut self.load {
            view.set_filters(self.rows_applied.clone());
        }
        self.publish_view();
        self.sync_rows(cx);
        self.sync_sort_tasks(None, cx);
        cx.notify();
    }

    /// A chip's × while its step builds (`frame::stop_chip`): `sort` stops
    /// the shown view's sort (a filter's row has its own,
    /// `stop_one_filter`). One that's no longer waiting (its build in
    /// since the page drew it) does nothing: the page sends a chip's own
    /// command at rest.
    #[cfg(target_family = "wasm")]
    pub(crate) fn stop_chip(&mut self, chip: &str, cx: &mut Context<Self>) {
        let Some(view) = self.views().map(crate::views::Views::current) else {
            return;
        };
        let waits = match &self.load {
            Load::Open { table, .. } => crate::table::sort_waits(table.read(cx)),
            _ => false,
        };
        if chip == "sort" && waits {
            self.stop_sort(view, cx);
        }
    }

    /// A waiting filter's row's Stop, the filter named by its command
    /// (`frame::filter_command`): that filter alone stopped
    /// (`docs/DECISIONS.md`, "Scope", 2026-12-02). Its step is said
    /// stopped, the filters the others asked keep their steps, and their
    /// index is built again without it (`Log::filter_step`). The whole
    /// build stops, as its task's Stop does, where that is the same act
    /// or the step can't be taken alone: the rest are the rows on screen,
    /// the step did more than add filters (one cleared, a sort), a view
    /// opened by the filters (closed), or a build `undo` or the way back
    /// gave back.
    #[cfg(target_family = "wasm")]
    pub(crate) fn stop_one_filter(
        &mut self,
        line: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.views().map(crate::views::Views::current) else {
            return;
        };
        let (Load::Open { table, .. }, Some(filtering)) = (&self.load, &self.filtering) else {
            return;
        };
        // Its rows in since the page drew it: nothing is waiting.
        let Some(filter) = filtering
            .filters
            .iter()
            .find(|filter| crate::frame::filter_command(filter) == line)
            .filter(|filter| !self.rows_applied.contains(filter))
            .cloned()
        else {
            return;
        };
        let ids: Vec<u32> = filtering.entries.iter().map(|&(id, _)| id).collect();
        let restored = filtering
            .entries
            .iter()
            .any(|&(_, asked)| asked == Asked::Restored);
        // A step that only added filters, and a rest that isn't the rows
        // on screen (with nothing to build again, nothing would count the
        // steps waiting). A rest of no filter over rows that keep one is
        // every row again, its steps counted here (`count_every_row`).
        let step = self
            .log
            .filter_step(&filtering.filters, &filter)
            .filter(|step| step.only_adds && step.wanted != self.rows_applied);
        let Some(step) = step.filter(|_| !restored && !self.log.opening(&ids)) else {
            self.stop_filter_task(id, window, cx);
            return;
        };
        let table = table.clone();
        // The step is the current one: the view goes back to the entry it
        // was taken from. A state the controller refuses can't be gone
        // back to, so the step can't be taken alone: the whole build
        // stops, before the log is touched.
        if Some(step.id) == self.log.current_id()
            && let Some(crate::log::Undo::To(target)) = self.log.undo()
            && let Load::Open { view, .. } = &self.load
            && (**view).clone().restore(&target.view).is_err()
        {
            self.stop_filter_task(id, window, cx);
            return;
        }
        let was = self.log.current_id();
        self.log.stop_filter_step(&step);
        let Some(filtering) = self.filtering.take() else {
            return;
        };
        if filtering.copying {
            table.read(cx).delegate().forget_asked();
        }
        let mut entries: Waiting = filtering
            .entries
            .iter()
            .filter(|&&(entry, _)| entry != step.id)
            .copied()
            .collect();
        filtering.stop();
        let current = self
            .log
            .current()
            .and_then(|entry| entry.view.clone())
            .filter(|_| self.log.current_id() != was);
        // The step stopped was the current one: the entry it was taken
        // from is current again, its step (said not counted when the build
        // it waited for was replaced) waiting for the rest's index now.
        if current.is_some()
            && let Some(now) = self.log.current_id()
            && !entries.iter().any(|&(entry, _)| entry == now)
        {
            // One with its rows' count landed before and was given back
            // (`undo`, the way back) to where the stopped filter was typed:
            // the index asked again is still the going back's, so a Stop of
            // it says so and keeps the rows, never the step stopped.
            let landed = self.log.entries().iter().any(|entry| {
                entry.id == now && matches!(entry.reply, crate::log::Reply::Rows { .. })
            });
            let asked = if landed {
                Asked::Restored
            } else if self.log.changes_filters(now) {
                Asked::Own
            } else {
                Asked::Later
            };
            entries.push((now, asked));
        }
        // The filters asked: those of the entry gone back to where the
        // step stopped was the current one, else the rest's. They're the
        // same filters (a step that only added leaves the entry before
        // it the rest), but what's counted follows the ones `sync_rows`
        // is given.
        let asked = match &current {
            Some(state) => state.filters.clone(),
            None => step.wanted,
        };
        // Steps back from the current one over these same filters, said
        // not counted when the stopped filter replaced their build (a
        // filter, a `hide`, then the filter stopped): they wait for the
        // index again. Found in the log: that build's entries went with it
        // (`sync_rows` drops what it leaves for other filters).
        let not_counted = crate::log::Reply::Answer(NOT_COUNTED.into());
        for id in self.log.waited_for(&asked, &not_counted) {
            if !entries.iter().any(|&(entry, _)| entry == id) {
                let how = if self.log.changes_filters(id) {
                    Asked::Own
                } else {
                    Asked::Later
                };
                entries.push((id, how));
            }
        }
        // Their index, asked again: their entries go on counting
        // (`sync_rows` takes them back), its task replacing the one stopped.
        // No index is built for none, nor for the rows on screen: those
        // steps are counted below.
        let every_row = asked.is_empty() || asked == self.rows_applied;
        let mut kept = if every_row {
            entries
        } else {
            self.uncounted = Some((asked.clone(), entries));
            Vec::new()
        };
        // A refusal said before this Stop isn't its reason.
        let said_before = self.notice.as_ref().map(|notice| notice.id);
        let applied = match current {
            // The step stopped was the current one: the view goes back to
            // the entry before it.
            Some(state) => match self.give_back(&state, cx) {
                Ok(applied) => applied,
                // Checked above, so not expected: the controller, left as
                // it was with the stopped filter in it, takes the filters
                // its rows show, and the way back's refusal is said.
                Err(why) => {
                    if let Load::Open { view, .. } = &mut self.load {
                        view.set_filters(self.rows_applied.clone());
                    }
                    self.sync_rows(cx);
                    self.publish_view();
                    self.notice = Some(Notice::new(why.into(), true, About::Back));
                    false
                }
            },
            None => {
                if let Load::Open { view, .. } = &mut self.load {
                    view.set_filters(asked.clone());
                }
                let applied = self.sync_rows(cx);
                self.publish_view();
                applied
            }
        };
        if !applied {
            // What was asked couldn't be given (the way back, the filters'
            // index, or the sort over every row): the steps kept fail with
            // the reason said, those no index took back among them (this
            // Stop's own: with none asked, `uncounted` is another's).
            if !every_row
                && let Some((_, waiting)) = self.uncounted.take_if(|(filters, _)| *filters == asked)
            {
                kept.extend(waiting);
            }
            let why = self
                .notice
                .as_ref()
                .filter(|notice| {
                    notice.error
                        && matches!(notice.about, About::Rows | About::Back)
                        && Some(notice.id) != said_before
                })
                .map_or_else(|| "Couldn't sort.".into(), |notice| notice.text.to_string());
            self.fail_entries(&kept, &why, cx);
        } else if every_row {
            self.count_every_row(kept, &asked, cx);
        }
        self.sync_sort_tasks(None, cx);
        cx.notify();
    }

    /// The steps a filter's Stop kept waiting for every row (the rest no
    /// filter, over rows that keep one), once `sync_rows` has given them,
    /// counted as an index counts its own (`rows_in`): with what it built
    /// for none (a sort's copy of every row, or every group's rows'
    /// condition), as it lands; with nothing built, at once. Never through
    /// `uncounted`, whose steps left for no filter (a clear undone before
    /// its copy landed) aren't counted again. `asked` is what `sync_rows`
    /// was given: a build out for it takes the steps, whatever it is (none
    /// is out for filters that are the rows on screen, but if one were,
    /// its steps would be said counting with nothing to count them).
    #[cfg(target_family = "wasm")]
    fn count_every_row(
        &mut self,
        entries: Waiting,
        asked: &[crate::filter::Filter],
        cx: &mut Context<Self>,
    ) {
        if let Some(filtering) = &mut self.filtering
            && filtering.filters == asked
        {
            filtering.entries.extend(entries.iter().copied());
            // Counting again until it lands, as `sync_rows` says of the
            // steps an index takes back: one was said not counted when
            // the build it waited for was replaced.
            for (id, asked) in entries {
                if asked != Asked::Restored {
                    self.log.settle(id, crate::log::Reply::Counting);
                }
            }
            return;
        }
        let reply = self.rows_reply(cx);
        for (id, _) in entries {
            self.log.settle(id, reply.clone());
        }
    }

    /// A filter's build stopped (its task's Stop, a waiting chip's ×): a
    /// view whose rows its filters are (a group's "Show rows", opened by
    /// the step that asked them) closes, as a view whose rows a task makes
    /// does; any other gets back the filters its rows show.
    #[cfg(target_family = "wasm")]
    pub(super) fn stop_filter_task(
        &mut self,
        view: crate::views::ViewId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let filtering = match &self.load {
            Load::Open { views, .. } if views.current() == view => self.filtering.as_ref(),
            Load::Open { views, .. } => views
                .get(view)
                .and_then(|slot| slot.payload.parked.as_ref())
                .and_then(|parked| parked.filtering.as_ref()),
            _ => None,
        };
        let ids: Vec<u32> = filtering
            .map(|filtering| filtering.entries.iter().map(|&(id, _)| id).collect())
            .unwrap_or_default();
        if view != crate::views::ALL_ROWS && self.log.opening(&ids) {
            self.close_view(view, window, cx);
        } else {
            self.stop_filter(view, cx);
        }
    }

    /// An asked sort's copy came out (built off the table, its rows kept
    /// meanwhile): the shown table takes it at once; a parked view's table
    /// takes a sort of its own rows at once, its controller following when
    /// it's shown (`Rows::take_landed`), and rows asked with one when it's
    /// shown (`Parked::landing`).
    #[cfg(target_family = "wasm")]
    fn sort_built(
        &mut self,
        table: &Entity<RowTable>,
        built: crate::table::Built,
        cx: &mut Context<Self>,
    ) {
        use crate::table::Over;

        seiza::marks::mark("tycho:sort-built");
        let Load::Open {
            table: shown,
            views,
            ..
        } = &mut self.load
        else {
            return;
        };
        if shown != table {
            let parked = views.iter_mut().find_map(|view| {
                view.payload
                    .parked
                    .as_mut()
                    .filter(|parked| parked.table == *table)
            });
            match (parked, &built.over, &built.result) {
                // Its view closed: nothing lands.
                (None, ..) => table.read(cx).delegate().forget_asked(),
                (Some(_), Over::InView, Ok(())) => {
                    let _ = table.update(cx, |table, cx| crate::table::land(table, &built, cx));
                }
                // Its controller follows the table's sort when it's shown.
                (Some(parked), Over::InView, Err(message)) => {
                    parked.sort_cleared = Some(viewing::SortCleared::Refused(message.clone()));
                }
                (Some(parked), Over::Rows(_), _) => parked.landing = Some(built),
            }
            cx.notify();
            return;
        }
        self.land_shown(table, built, cx);
    }

    /// An asked sort's copy came out for the shown table, or a parked
    /// view's rows asked with one as it's shown: the table takes the sort
    /// (and the rows) in one update, its `Sorted` taking an arrow's into
    /// the controller and the log; a copy that failed keeps the rows on
    /// screen with the sort they have, said in the frame's line, and the
    /// step that asked for it a refusal in the log (`Log::sort_failed`).
    #[cfg(target_family = "wasm")]
    pub(super) fn land_shown(
        &mut self,
        table: &Entity<RowTable>,
        built: crate::table::Built,
        cx: &mut Context<Self>,
    ) {
        use crate::table::Over;

        let before = table.read(cx).sort().to_vec();
        let rows = match &built.over {
            Over::InView => None,
            Over::Rows(filter) => Some(filter.as_ref().map_or_else(
                || {
                    use seiza_duckdb::view::RowSource as _;
                    table.read(cx).delegate().view().query().rows()
                },
                seiza_duckdb::view::Filtered::rows,
            )),
        };
        // Rows asked with the sort land with their filters' entries.
        let filtering = match rows {
            Some(_) => {
                let Some(filtering) = self.filtering.take_if(|filtering| filtering.copying) else {
                    table.read(cx).delegate().forget_asked();
                    return;
                };
                Some(filtering)
            }
            None => None,
        };
        let failed = built.result.clone().err();
        let landed = match (&built.over, &failed) {
            // The rows on screen keep the sort they have.
            (Over::InView, Some(_)) => Ok(()),
            _ => table.update(cx, |table, cx| crate::table::land(table, &built, cx)),
        };
        // Shown, its `Sorted` carries a landing to the controller.
        table.read(cx).delegate().take_landed();
        let after = table.read(cx).sort().to_vec();
        if let (Over::InView, Some(message)) = (&built.over, &failed) {
            // The rows keep the sort they show; the step that asked for the
            // one that failed is a refusal, so `undo` never asks it again.
            let why = format!("Couldn't sort: {}.", refusal_words(message));
            self.sort_ended(table, Some(&why), cx);
        } else if let Load::Open { view, .. } = &mut self.load
            // No `Sorted` comes (the table's sort is as it was): the
            // controller takes it here, as the log has the step already.
            && after == before
            && view.sort_keys() != after
        {
            view.set_sort(
                after
                    .first()
                    .map(|key| (key.column, crate::filter::Direction::of(key.direction))),
            );
            self.publish_view();
        }
        if let (Some(rows), Some(filtering)) = (rows, filtering) {
            let filters = filtering.filters.clone();
            let entries = filtering.answered();
            self.rows_in(rows, filters, entries, landed.err(), cx);
        }
        if let Some(message) = failed {
            self.rows_notice(format!("Couldn't sort: {}.", refusal_words(&message)));
        }
        cx.notify();
    }

    /// How a sort's copy came out: a failure clears the sort (its pages
    /// would all fail), said in the frame's line; the table's `Sorted`
    /// takes it out of the view. A parked view's table is cleared at once,
    /// so what it holds is told right, and its controller follows when
    /// it's shown, the refusal said then (`Parked::sort_cleared`).
    #[cfg(target_family = "wasm")]
    fn order_done(
        &mut self,
        table: &Entity<RowTable>,
        event: &seiza_duckdb::view::OrderEvent,
        cx: &mut Context<Self>,
    ) {
        use seiza_duckdb::view::OrderEvent;

        let Load::Open {
            table: shown,
            views,
            ..
        } = &mut self.load
        else {
            return;
        };
        if shown != table {
            let id = views
                .list()
                .iter()
                .find(|view| {
                    view.payload
                        .parked
                        .as_ref()
                        .is_some_and(|parked| parked.table == *table)
                })
                .map(|view| view.id);
            if let OrderEvent::Failed { message } = event
                && let Some(parked) = id
                    .and_then(|id| views.get_mut(id))
                    .and_then(|view| view.payload.parked.as_mut())
            {
                parked.sort_cleared = Some(viewing::SortCleared::Refused(message.clone()));
                let _ = table.update(cx, |table, cx| table.set_sort(Vec::new(), cx));
                cx.notify();
            }
            return;
        }
        match event {
            OrderEvent::Ready { .. } => {
                // A filter that left no row is still said.
                if self
                    .notice
                    .as_ref()
                    .is_some_and(|notice| notice.about == About::Rows && notice.error)
                {
                    self.notice = None;
                }
            }
            OrderEvent::Failed { message } => {
                let _ = table.update(cx, |table, cx| table.set_sort(Vec::new(), cx));
                self.rows_notice(format!("Couldn't sort: {}.", refusal_words(message)));
            }
        }
        cx.notify();
    }

    /// The frame's line about the rows (a filter or a sort refused, a
    /// filter that left no row) goes, once one works.
    #[cfg(target_family = "wasm")]
    fn clear_rows_notice(&mut self) {
        if self
            .notice
            .as_ref()
            .is_some_and(|notice| notice.about == About::Rows)
        {
            self.notice = None;
        }
    }

    /// The rows in view, if a filter chooses them; none for every row.
    #[cfg(target_family = "wasm")]
    fn shown_rows(&self, cx: &App) -> Option<u64> {
        let Load::Open { table, .. } = &self.load else {
            return None;
        };
        (!self.rows_applied.is_empty() || table.read(cx).delegate().view().filtered())
            .then(|| table.read(cx).rows())
    }

    /// The reply to a step that left the view as it is: its rows, or
    /// counting them while a filter's index is built.
    #[cfg(target_family = "wasm")]
    fn rows_reply(&self, cx: &App) -> crate::log::Reply {
        let Load::Open { view, .. } = &self.load else {
            return crate::log::Reply::Counting;
        };
        if self.filtering.is_some() {
            crate::log::Reply::Counting
        } else {
            crate::log::Reply::shown(view, self.shown_rows(cx))
        }
    }

    /// The current log entry waits for the filter being built to count its
    /// rows, having asked as `asked`.
    #[cfg(target_family = "wasm")]
    fn count_current(&mut self, asked: Asked) {
        if let (Some(filtering), Some(id)) = (&mut self.filtering, self.log.current_id())
            && !filtering.entries.iter().any(|&(entry, _)| entry == id)
        {
            filtering.entries.push((id, asked));
        }
    }

    /// The entries waiting for a filter that couldn't be had, `why` said:
    /// each whose own step changed the filters is a refusal; each after it
    /// keeps its step over the rows and the sort in effect; one given back
    /// stays as it was. If the current entry was refused, the log goes
    /// back to the one it was taken from, and so do the controller and the
    /// table, so the log describes what's shown.
    #[cfg(target_family = "wasm")]
    fn fail_entries(&mut self, entries: &[(u32, Asked)], why: &str, cx: &mut Context<Self>) {
        self.end_entries(entries, Some(why), cx);
    }

    /// `fail_entries`, or with no `why` the entries stopped (a chip's ×, a
    /// task's Stop): said stopped, not refused.
    #[cfg(target_family = "wasm")]
    fn end_entries(&mut self, entries: &[(u32, Asked)], why: Option<&str>, cx: &mut Context<Self>) {
        let own: Vec<u32> = entries
            .iter()
            .filter(|&&(_, asked)| asked == Asked::Own)
            .map(|&(id, _)| id)
            .collect();
        let was = self.log.current_id();
        // With none its own, the `Later` ones still keep their steps over
        // what's in effect, never left counting.
        if !own.is_empty() {
            match why {
                Some(why) => self.log.failed(&own, why),
                None => self.log.stopped(&own),
            }
        }
        let reply = self.rows_reply(cx);
        if let Load::Open { view, .. } = &self.load {
            let state = view.view();
            for &(id, asked) in entries {
                if asked == Asked::Later {
                    self.log
                        .rebase(id, &state.filters, state.sort.as_ref(), reply.clone());
                }
            }
        }
        if self.log.current_id() != was
            && let Some(state) = self.log.current().and_then(|entry| entry.view.clone())
            && let Err(refused) = self.give_back(&state, cx)
            && !(why.is_some()
                && self
                    .notice
                    .as_ref()
                    .is_some_and(|notice| notice.error && notice.about == About::Rows))
        {
            // A state the controller refuses (not expected): said, never
            // dropped, unless the failure that ended the steps is up (the
            // rows' own refusal; a stale notice about anything else, a
            // copy's or a file's, never hides it).
            self.notice = Some(Notice::new(refused.into(), true, About::Back));
        }
    }

    #[cfg(target_family = "wasm")]
    fn rows_notice(&mut self, text: String) {
        self.notice = Some(Notice::new(text.into(), true, About::Rows));
    }

    /// `undo`: the state of the log's entry the current one was taken
    /// from, current once it's given back. It adds no entry.
    #[cfg(target_family = "wasm")]
    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::log::Undo;

        match self.log.undo() {
            Some(Undo::To(target)) => match self.restore(&target.view, window, cx) {
                Ok(true) => {
                    self.log.go(&target);
                    self.count_current(Asked::Restored);
                    let text = format!("Back to: {}", target.words);
                    self.say("undone", text, Vec::new(), false, cx);
                }
                Ok(false) => {}
                Err(text) => self.say("refused", text, Vec::new(), true, cx),
            },
            // The step that opened the view: it closes, back to the view
            // it came from.
            Some(Undo::Close { view, to, words }) => {
                self.close_view(view, window, cx);
                // The view it came from, or, closed since, the one closing
                // went back to.
                self.switch_view(to, window, cx);
                let name = self
                    .views()
                    .map(|views| views.shown().name.text())
                    .unwrap_or_default();
                let text = format!("Undid {}: back to {name}", lowercase_first(&words));
                self.say("undone", text, Vec::new(), false, cx);
            }
            None => self.say("nothing", "Nothing to undo.".into(), Vec::new(), false, cx),
        }
    }

    /// The way back on log entry `id` (`crate::frame::back_to`): its state,
    /// current again. It adds no entry; an entry with no state, or of a
    /// file since replaced, does nothing.
    #[cfg(target_family = "wasm")]
    pub(crate) fn back_to(&mut self, id: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.log.back_target(id) else {
            return;
        };
        // Another view's entry: that view first.
        if !self.switch_view(target.view_id, window, cx) {
            return;
        }
        match self.restore(&target.view, window, cx) {
            Ok(true) => {
                self.log.go(&target);
                self.count_current(Asked::Restored);
                // A refused way back's line goes with the next that works.
                if self
                    .notice
                    .as_ref()
                    .is_some_and(|notice| notice.about == About::Back)
                {
                    self.notice = None;
                }
            }
            Ok(false) => return,
            // Pressed in the log, not the bar, so it's said in the frame's
            // line (the status bar's; a phone's under the top bar), as a
            // file refused is.
            Err(text) => {
                self.notice = Some(Notice::new(text.into(), true, About::Back));
            }
        }
        cx.notify();
    }

    /// Gives the controller, then the table, a log entry's state, and the
    /// table focus: whether it could (none with no file open, or a filter
    /// or a sort the source refused, said in the frame's line, the entry
    /// not made current), or why not, for the caller to say.
    #[cfg(target_family = "wasm")]
    fn restore(
        &mut self,
        state: &ViewState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<bool, String> {
        let applied = self.give_back(state, cx)?;
        if let Load::Open { table, .. } = &self.load {
            let focus = table.read(cx).focus_handle().clone();
            window.focus(&focus, cx);
        }
        Ok(applied)
    }

    /// Gives the controller, then the table, `state`: whether it could, as
    /// [`Workbench::restore`] says, focus left where it is.
    #[cfg(target_family = "wasm")]
    fn give_back(&mut self, state: &ViewState, cx: &mut Context<Self>) -> Result<bool, String> {
        let Load::Open { table, view, .. } = &mut self.load else {
            return Ok(false);
        };
        let before = (**view).clone();
        if let Err(refused) = view.restore(state) {
            return Err(format!("Couldn't go back: {refused}."));
        }
        let table = table.clone();
        let columns = !view.same_columns(&before);
        let calls = view.calls();
        let pinned = table.update(cx, |table, cx| {
            calls.arrange(columns, table, cx);
            table.pinned()
        });
        view.set_pinned(pinned);
        let applied = self.sync_rows(cx);
        self.publish_view();
        Ok(applied)
    }

    /// The bar's answer.
    #[cfg(target_family = "wasm")]
    fn say(
        &mut self,
        kind: &'static str,
        text: String,
        steps: Vec<String>,
        error: bool,
        cx: &mut Context<Self>,
    ) {
        self.answers += 1;
        self.answer = Some(Answer {
            seq: self.answers,
            ask: self.asking,
            kind,
            text,
            steps,
            error,
            values: Vec::new(),
        });
        cx.notify();
    }

    /// Asks a catalog entry's question of the rows in view (the
    /// controller's filters, as the log's current entry has them), exact,
    /// in the engine's background: logged at once as asked, and answered in
    /// its entry and the bar when it comes (`docs/DECISIONS.md`, "Scope",
    /// 2026-11-27). It changes no view, so `undo` and the way back pass
    /// over it.
    #[cfg(target_family = "wasm")]
    fn ask(
        &mut self,
        ask: crate::command::plan::Ask,
        line: String,
        words: String,
        origin: Origin,
        at: f64,
        cx: &mut Context<Self>,
    ) {
        use crate::log::Reply;

        let Some(scan) = self.source_scan(cx) else {
            return;
        };
        let Load::Open { view, .. } = &self.load else {
            return;
        };
        let columns = view.columns().to_vec();
        let filters = view.filters().to_vec();
        let scan = match self.rows_condition(&filters, cx) {
            Ok(condition) => scan.filtered(condition),
            Err(why) => {
                let why = format!("The filters can't be read: {why}.");
                self.log
                    .note(Some(line), words, Reply::Error(why.clone()), origin, at);
                self.say("refused", why, Vec::new(), true, cx);
                return;
            }
        };
        let sql = ask.entry.sql(&scan, &columns[ask.column], ask.count);
        let asking = ask.entry.asking(&ask.shown);
        // One question at a time: another still out is canceled, and said.
        self.cancel_question();
        let entry = self.log.note(
            Some(line),
            words.clone(),
            Reply::Asking(asking.clone()),
            origin,
            at,
        );
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        let (request, result) = engine.query_background(&sql);
        let (question, shown) = (ask.entry, ask.shown);
        let task = cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let result = result.await.map_err(|error| error.to_string());
            let _ = this.update(cx, |this, cx| {
                let answer = result.and_then(|result| question.read(&shown, &result));
                this.answered(entry, answer, cx);
            });
        });
        self.question = Some(Question {
            entry,
            ask: self.asking,
            filters,
            out: crate::profile::Out {
                engine,
                id: request,
                task: Some(task),
            },
        });
        self.say("asking", asking, vec![words], false, cx);
    }

    /// A question's answer, or why it has none: in its log entry, and in
    /// the bar if the bar still shows its command.
    #[cfg(target_family = "wasm")]
    fn answered(
        &mut self,
        entry: u32,
        answer: Result<crate::catalog::Answer, String>,
        cx: &mut Context<Self>,
    ) {
        use crate::log::Reply;

        let Some(mut question) = self.question.take_if(|question| question.entry == entry) else {
            return;
        };
        // Answered: nothing to cancel, and this task is the one running.
        if let Some(task) = question.out.task.take() {
            task.detach();
        }
        let asked = question.entry;
        let asking = std::mem::replace(&mut self.asking, question.ask);
        match answer {
            Ok(answer) => {
                self.log.settle(asked, Reply::Found(answer.clone()));
                self.say("answer", answer.text, Vec::new(), false, cx);
                if let Some(said) = &mut self.answer {
                    said.values = answer.values;
                }
            }
            Err(why) => {
                let why = format!("Couldn't answer: {why}");
                self.log.settle(asked, Reply::Error(why.clone()));
                self.say("refused", why, Vec::new(), true, cx);
            }
        }
        self.asking = asking;
    }

    /// Cancels the question out, if one is: in DuckDB, and in its entry.
    #[cfg(target_family = "wasm")]
    pub(crate) fn cancel_question(&mut self) {
        if let Some(question) = self.question.take() {
            const CANCELED: &str = "Canceled before it answered.";
            self.log
                .settle(question.entry, crate::log::Reply::Answer(CANCELED.into()));
            // A bar still open on it (canceled by the view's filters
            // changing, not by its Escape) says so, under its command.
            if let Some(answer) = &self.answer
                && answer.ask == question.ask
                && answer.kind == "asking"
            {
                self.answers += 1;
                self.answer = Some(Answer {
                    seq: self.answers,
                    ask: question.ask,
                    kind: "answer",
                    text: CANCELED.into(),
                    steps: Vec::new(),
                    error: false,
                    values: Vec::new(),
                });
            }
        }
    }

    /// Cancels the question out if the rows it was asked of are no longer
    /// the view's: the filters changed without a command (the log's way
    /// back, a filter that couldn't be built given back). Its answer would
    /// speak of rows the view no longer has.
    #[cfg(target_family = "wasm")]
    fn question_outlived(&mut self) {
        let outlived = match (&self.question, &self.load) {
            (Some(question), Load::Open { view, .. }) => question.filters != view.filters(),
            (Some(_), _) => true,
            (None, _) => false,
        };
        if outlived {
            self.cancel_question();
        }
    }

    /// The shown table's source as the profile and the catalog read it,
    /// unfiltered: a Parquet file by its SQL name, a CSV's tables, a
    /// grouping's table.
    #[cfg(target_family = "wasm")]
    fn source_scan(&self, cx: &App) -> Option<crate::profile::Scan> {
        let Load::Open { table, .. } = &self.load else {
            return None;
        };
        Some(tasks::scan_of(table.read(cx).delegate().view().query()))
    }

    /// Publishes the open file's view to `globalThis.__tychoView` when it
    /// changed, while measuring: read-only, for the checks.
    fn publish_view(&mut self) {
        if !crate::targets::measuring() {
            return;
        }
        let view = match &self.load {
            Load::Open { view, .. } => Some(view.view()),
            _ => None,
        };
        if self.shown_view.as_ref() == Some(&view) {
            return;
        }
        #[cfg(target_family = "wasm")]
        crate::view::publish(view.as_ref());
        self.shown_view = Some(view);
    }

    /// Builds the frame's column list again when the open file's view
    /// changed: compared in place, since this runs every render.
    fn refresh_columns(&mut self) {
        match &self.load {
            Load::Open { view, .. } => {
                if self.columns_of.as_ref() != Some(&**view) {
                    self.columns = view
                        .order()
                        .iter()
                        .map(|&index| ColumnFacts::of(view, index))
                        .collect();
                    self.columns_of = Some((**view).clone());
                }
            }
            _ => {
                if self.columns_of.take().is_some() {
                    self.columns = Rc::from([]);
                }
            }
        }
    }

    /// Find's state, for its queries' answers (`crate::find`).
    #[cfg(target_family = "wasm")]
    pub(crate) fn finding(&mut self) -> &mut crate::find::Finding {
        &mut self.find
    }

    /// The profiles' state, for their queries' answers (`crate::profile`).
    #[cfg(target_family = "wasm")]
    pub(crate) fn profiling(&mut self) -> &mut crate::profile::Profiling {
        &mut self.profiling
    }

    /// The columns to profile, by name (the panel's open column, the filter
    /// editor's); none closes every profile, canceling what's out.
    pub fn ask_profiles(&mut self, columns: Vec<String>, cx: &mut Context<Self>) {
        self.profiling.ask(columns);
        cx.notify();
    }

    /// The profiles' queries sent, or canceled, for the rows in view: the
    /// shown table's source, the filters applied, and the file's columns.
    #[cfg(target_family = "wasm")]
    fn sync_profile(&mut self, cx: &mut Context<Self>) {
        use seiza_duckdb::view::RowSource;

        use crate::profile::Waiting;
        use crate::table::Source;

        // What a query out waits behind, if it's the workbench's own: read
        // every render, by `facts`.
        self.profiling.set_foreground(match &self.load {
            Load::Open { .. } if self.counting_now() => Some(Waiting::Filter),
            Load::Open { table, .. } if table.read(cx).delegate().sorting() => Some(Waiting::Sort),
            Load::Open { .. } if self.find.out() => Some(Waiting::Find),
            _ => None,
        });
        // The table renders the workbench every frame of a scroll: what the
        // profiles are read of is compared cheaply, and their SQL written
        // only when it, or the profiles themselves, changed.
        let seen = match &self.load {
            Load::Open { table, view, .. } => {
                let source = table.read(cx).delegate().view().query();
                Some(ProfileSeen {
                    table: table.entity_id().as_u64(),
                    file: match source {
                        Source::Parquet(parquet) => Some(parquet.file.name().to_string()),
                        Source::Stored(stored) => Some(stored.table.clone()),
                        Source::Csv(_) => None,
                    },
                    rows: source.rows(),
                    loading: source.busy().is_some(),
                    filters: self.rows_applied.clone(),
                    columns: view.columns().len(),
                })
            }
            _ => None,
        };
        if !self.profiling.take_changed() && self.profile_seen == seen {
            return;
        }
        self.profile_seen = seen;
        let Load::Open { table, view, .. } = &self.load else {
            self.profiling.sync(None, None, &[], false, cx);
            return;
        };
        let columns = view.columns().to_vec();
        let source = table.read(cx).delegate().view().query();
        let loading = source.busy().is_some();
        let parquet = match source {
            Source::Parquet(parquet) => Some(parquet.file.name().to_string()),
            Source::Csv(_) | Source::Stored(_) => None,
        };
        let Some(scan) = self.source_scan(cx) else {
            return;
        };
        // The filters applied, as the table's rows are: written by the one
        // function that writes them for the index. Filters the columns
        // can't write (a column retyped since) read nothing until they can
        // (`Profiling::key_of`).
        let condition = self.rows_condition(&self.rows_applied, cx);
        let Load::Open { table, .. } = &self.load else {
            return;
        };
        let key = self
            .profiling
            .key_of(table.entity_id().as_u64(), scan, condition);
        self.profiling
            .sync(Some(key), parquet.as_deref(), &columns, loading, cx);
    }

    /// Publishes the asked columns' profiles and the footer's null counts
    /// to `globalThis.__tychoProfile` when they changed, while measuring:
    /// read-only, for the checks.
    #[cfg(target_family = "wasm")]
    fn publish_profile(&mut self) {
        if !crate::targets::measuring() {
            return;
        }
        let facts = serde_json::json!({
            "profiles": self.profiling.facts(seiza::marks::now()),
            "footerNulls": self.profiling.footer_nulls(),
        })
        .to_string();
        if self.shown_profile.as_deref() == Some(facts.as_str()) {
            return;
        }
        crate::profile::publish(&facts);
        self.shown_profile = Some(facts);
    }

    /// Find's count and place sent again if what they count changed.
    #[cfg(target_family = "wasm")]
    fn sync_find(&mut self, cx: &mut Context<Self>) {
        let shown = match &self.load {
            // The shown columns in their drawn order, as the table's steps
            // search them; read only while there's a term.
            Load::Open { table, view, .. } if self.find.term.is_some() => {
                let columns = view
                    .order()
                    .iter()
                    .copied()
                    .filter(|&index| !view.is_hidden(index))
                    .collect();
                Some((table.clone(), columns))
            }
            _ => None,
        };
        let filters = if shown.is_some() {
            self.rows_applied.clone()
        } else {
            Vec::new()
        };
        self.find.sync(shown, &filters, cx);
    }

    /// Find's bar's text, as typed: the table's highlight, and the counts
    /// with it. Empty is no find.
    pub fn set_find(&mut self, term: String, cx: &mut Context<Self>) {
        let term = (!term.is_empty()).then_some(term);
        if let Load::Open { table, .. } = &self.load {
            let shared = term.clone().map(SharedString::from);
            table.update(cx, |table, cx| table.set_find(shared, cx));
        }
        self.find.set_term(term);
        cx.notify();
    }

    /// Find's Enter (`backward`: Shift+Enter) and its buttons: the next or
    /// the previous match, its cell selected; focus stays in the bar.
    pub fn find_step(&mut self, backward: bool, cx: &mut Context<Self>) {
        if let Load::Open { table, .. } = &self.load {
            table.update(cx, |table, cx| {
                if backward {
                    table.find_previous(cx)
                } else {
                    table.find_next(cx)
                }
            });
        }
    }

    /// Sends the frame's state to the page when it changed.
    fn publish_frame(&mut self, cx: &App) {
        self.refresh_columns();
        let view = self.frame_view(cx);
        if self.shown_frame.as_ref() != Some(&view) {
            #[cfg(target_family = "wasm")]
            crate::frame::publish(&view);
            self.shown_frame = Some(view);
        }
        // After the frame, so the page has the selection it follows.
        #[cfg(target_family = "wasm")]
        if let Some((column, row)) = self.open_after_frame.take() {
            self.press("open", column, Some(row), None, cx);
        }
    }
}

/// Each column's width as drawn, by index.
#[cfg(target_family = "wasm")]
fn drawn_widths(table: &Entity<RowTable>, cx: &App) -> Vec<f32> {
    let table = table.read(cx);
    (0..table.columns().len())
        .map(|index| table.column_width(index).map_or(0.0, f32::from))
        .collect()
}

#[cfg(target_family = "wasm")]
use crate::log::NOT_COUNTED;

/// `text` with its first letter lowercased: a step's words inside a
/// sentence.
#[cfg(target_family = "wasm")]
fn lowercase_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_lowercase(), chars.as_str()),
        None => String::new(),
    }
}

/// A line kept in the log as written, cut at 200 characters (a pasted
/// text can be long).
#[cfg(target_family = "wasm")]
fn shorten(text: &str) -> String {
    const MOST: usize = 200;
    match text.char_indices().nth(MOST) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

impl Render for Workbench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(target_family = "wasm")]
        {
            self.mark_summary_shown(cx);
            self.mark_csv_shown();
        }
        self.publish(window, cx);
        self.publish_view();
        #[cfg(target_family = "wasm")]
        {
            self.question_outlived();
            self.sync_find(cx);
            self.sync_profile(cx);
            self.publish_profile();
            // A view that took another's copy (a sort the same as theirs)
            // asked no turn: its old copy's task is moved or stopping here.
            if self
                .tasks
                .list()
                .iter()
                .any(|task| task.kind == crate::task::Kind::Sort && !task.stopping)
            {
                self.sync_sort_tasks(None, cx);
            }
            self.sync_holds(cx);
            self.write_holds(cx);
            self.publish_built(cx);
            self.publish_views();
        }
        // After the profiles' sync: the bar's column lines are of the rows
        // it has just read for.
        self.publish_catalog();
        self.publish_frame(cx);

        div()
            // Focusable only so lost focus has somewhere to go back to (see
            // `new`): a press here must not take focus from the table. Bubble
            // listeners run in reverse, so this runs before the root's own
            // focus-on-press, after the table's.
            .track_focus(&self.focus_handle)
            .key_context(CONTEXT)
            .on_action(cx.listener(Self::open_row))
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .size_full()
            .children(match &self.load {
                Load::Open { table, .. } => Some(TallTable::new(table)),
                _ => None,
            })
    }
}
