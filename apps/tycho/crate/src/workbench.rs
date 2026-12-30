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
//! the Row tab (`Workbench::show_row`).

#[cfg(target_family = "wasm")]
mod contexting;
#[cfg(target_family = "wasm")]
mod exporting;
#[cfg(target_family = "wasm")]
mod holding;
#[cfg(target_family = "wasm")]
mod keeping;
#[cfg(target_family = "wasm")]
mod linking;
#[cfg(target_family = "wasm")]
mod nesting;
#[cfg(target_family = "wasm")]
mod recovering;
#[cfg(target_family = "wasm")]
mod remoting;
#[cfg(target_family = "wasm")]
mod rowing;
#[cfg(target_family = "wasm")]
mod summing;
#[cfg(target_family = "wasm")]
mod tasks;
#[cfg(target_family = "wasm")]
mod totaling;
mod viewing;

use std::rc::Rc;

use gpui_kit::*;

use crate::command::Catalog;
use crate::dataset::FileSummary;
#[cfg(target_family = "wasm")]
use crate::dataset::format_count;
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

/// A menu's item refused because the rows its press counted have changed
/// (a sort or a filter landed, another view shown): nothing done.
#[cfg(target_family = "wasm")]
const ROWS_MOVED: &str =
    "The rows changed since the menu opened, so nothing was done. Open it again.";

/// How long a sort is held before it takes its turn in the queue: a sort
/// replaced within it (an arrow pressed twice, a column tried after
/// another) sends nothing (`docs/DECISIONS.md`, "Scope", 2026-11-30,
/// "Shared copies").
#[cfg(target_family = "wasm")]
const SORT_HOLD: std::time::Duration = std::time::Duration::from_millis(500);

/// How often an open's deadline is looked at while its clock is stopped
/// (the footer's ask waiting on the visitor).
#[cfg(target_family = "wasm")]
const DEADLINE_POLL_MS: u64 = 250;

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

/// A copy of a nested column, as its pieces pass (`Workbench::copied`).
#[cfg(target_family = "wasm")]
struct CopyCut {
    id: seiza_tall_table::CopyId,
    /// Each column the copy writes, in its order: whether it's nested.
    nested: Vec<bool>,
    /// A piece held a value the page cut.
    cut: bool,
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
    filters: crate::filter::Filters,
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
        csv: Option<crate::chunked::Stop>,
        /// A URL's open sent to the engine: its way to give the open up,
        /// and the SQL name it registers under, dropped if it's replaced
        /// (the registration may land after it's given up).
        #[cfg(target_family = "wasm")]
        url: Option<(crate::sources::GiveUp, String)>,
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
        /// `message` is the whole line, not what follows "Couldn't open
        /// {name}: " (the sample with no network, `files::Unfetched`).
        whole: bool,
        /// A file from a URL refused: the first screen's alert, its
        /// heading and its line wide and at a phone (URL 12 and 15).
        refused: Option<crate::frame::RefusedView>,
    },
}

/// The file from a URL being opened or open: its address, kept from the
/// visitor's ask until another file replaces it, and what its open read of
/// its host, compared when a later read fails.
#[cfg(target_family = "wasm")]
#[derive(Debug, Clone)]
struct RemoteFile {
    address: crate::remote::Address,
    /// Its size and `Last-Modified` at the open, once registered.
    facts: Option<(u64, Option<String>)>,
    /// Its row groups and column chunks, once open
    /// (`crate::dataset::Opened`): what every figure said of it reckons
    /// from (`crate::fetch`).
    footer: Option<crate::fetch::Layout>,
}

/// How an address reached [`Workbench::open_address`].
#[cfg(target_family = "wasm")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Through {
    /// Typed or pasted in a box: asked about over a file it would replace.
    Typed,
    /// "Open the file" pressed in that ask: the command whose answer was
    /// the ask's title (0 for none), where what became of it is said.
    Pressed(u32),
    /// A link's, the page's own `#`.
    Link,
}

/// An address's probe over a file still shown ([`Workbench::probe_over`]):
/// its task, and what gives it up (the notice's ×, any other open, the
/// file closed), its registration dropped.
#[cfg(target_family = "wasm")]
struct Probing {
    _task: Task<()>,
    give_up: Option<crate::sources::GiveUp>,
    sql_name: String,
    /// Its line, drawn in the notice's place while it's out, over
    /// whatever the notice holds (an ask waiting on a press stays under
    /// it, and is drawn again if the address reads nothing or is given
    /// up; the last address's refusal is cleared as this one starts): no
    /// other notice takes its × away.
    notice: Notice,
}

#[cfg(target_family = "wasm")]
impl Probing {
    /// Given up: its registration answers `Cancelled` and leaves no name,
    /// whenever it lands; one that landed already is dropped.
    fn give_up(self, engine: &seiza_duckdb::Engine) {
        if let Some(give_up) = &self.give_up {
            give_up.now();
        }
        drop(engine.drop_file(&self.sql_name));
    }
}

/// `source` for an open of its own: a URL's with a way to give it up (a
/// kept one has none: [`lasting`]), so Cancel, a replace, or a stop always
/// reaches its registration.
#[cfg(target_family = "wasm")]
fn giving_up(source: crate::sources::FileSource) -> crate::sources::FileSource {
    use crate::sources::{FileSource, GiveUp, Remote};
    match source {
        FileSource::Remote(Remote {
            url,
            wait_ms,
            give_up: None,
        }) => FileSource::Remote(Remote {
            url,
            wait_ms,
            give_up: GiveUp::new(),
        }),
        other => other,
    }
}

/// `source` as it is kept to be registered again: a URL's without its
/// way to give up, which belonged to the open that's over.
#[cfg(target_family = "wasm")]
fn lasting(source: &crate::sources::FileSource) -> crate::sources::FileSource {
    use crate::sources::{FileSource, Remote};
    match source {
        FileSource::Remote(remote) => FileSource::Remote(Remote {
            url: remote.url.clone(),
            wait_ms: remote.wait_ms,
            give_up: None,
        }),
        other => other.clone(),
    }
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
        source: crate::sources::FileSource,
        open: crate::opens::Open,
        started_at: f64,
    },
    /// A CSV or a JSON Lines file.
    Chunked {
        name: SharedString,
        file: web_sys::File,
        open: crate::opens::Open,
        started_at: f64,
        /// What it's read as, a CSV with the corrections it's read with
        /// (a file opened anew by one).
        read: Chunked,
    },
}

#[cfg(target_family = "wasm")]
impl Held {
    /// Whether it opens a kept handle (`Open::is_again`).
    fn is_again(&self) -> bool {
        match self {
            Self::Parquet { open, .. } | Self::Chunked { open, .. } => open.is_again(),
        }
    }

    fn name(&self) -> SharedString {
        match self {
            Self::Parquet { name, .. } | Self::Chunked { name, .. } => name.clone(),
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
                open,
                started_at,
            } => workbench.open(name, sql_name, source, open, started_at, window, cx),
            Self::Chunked {
                name,
                file,
                open,
                started_at,
                read,
            } => workbench.open_chunked(name, file, open, started_at, read, window, cx),
        }
        if let Load::Opening { sample: shown, .. } = &mut workbench.load {
            *shown = sample;
        }
        // The open kept its handle anew: the sample's is the sample still.
        if sample {
            workbench.kept_is_sample();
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
    /// A CSV's columns a chunk turned into text, with the type they had
    /// and the rows before the chunk that did (a JSON Lines file's are its
    /// reading's).
    widened: Vec<crate::read::Widened>,
    /// How the file is read: the facts in the menu under its name.
    reading: LoadReading,
    /// A compressed file's: how much it unzipped to, and what the copied
    /// SQL needs of it.
    unzipped: Option<crate::chunked::Unzipped>,
    /// A correction's read of it is under way: the rows it had are
    /// dropped, and the read's own task holds the new ones.
    rereading: bool,
    /// Its last read was stopped by the visitor, the rows before it kept.
    halted: bool,
    /// How the file itself ended, where its last read met that
    /// (`crate::chunked::Ingest::met_end`).
    met: Option<crate::chunked::Ended>,
    /// The end the notice and the log last said, so a read again that
    /// meets the same one doesn't say it twice.
    said: Option<EndMet>,
    /// Why its last read ended before the file did, by itself; none where
    /// it didn't, or the visitor stopped it.
    early: Option<crate::chunked::Early>,
    /// Which open it is: its tables are `tycho_csv.f<open>.*`.
    #[cfg(target_family = "wasm")]
    open: u64,
    #[cfg(target_family = "wasm")]
    stop: crate::chunked::Stop,
}

/// An end of a load worth saying ([`CsvLoad::end`]).
#[derive(Debug, Clone, PartialEq)]
enum EndMet {
    /// The file's own: the same however it's read.
    File(crate::chunked::Ended),
    /// Why the load stopped, in words, whatever row it had reached: a read
    /// again's chunks are cut elsewhere, so it stops at another row for the
    /// same line.
    Stop(String),
}

/// How a chunked file is read: a CSV's reading and what its first chunk
/// says of it, or a JSON Lines file's (`crate::jsonl::Reading`), which is
/// shown and never corrected.
#[cfg_attr(
    not(target_family = "wasm"),
    expect(dead_code, reason = "only the web build opens files")
)]
#[derive(Debug, Clone)]
enum LoadReading {
    Csv {
        reading: Box<crate::read::Reading>,
        opening: Box<crate::read::Opening>,
    },
    Lines {
        reading: Box<crate::jsonl::Reading>,
        /// It starts with UTF-8's byte-order mark (the copied SQL says so).
        marked: bool,
    },
}

impl LoadReading {
    /// A CSV's reading; none for a JSON Lines file.
    fn csv(&self) -> Option<(&crate::read::Reading, &crate::read::Opening)> {
        match self {
            Self::Csv { reading, opening } => Some((reading, opening)),
            Self::Lines { .. } => None,
        }
    }

    /// A JSON Lines file's reading; none for a CSV.
    fn lines(&self) -> Option<&crate::jsonl::Reading> {
        match self {
            Self::Lines { reading, .. } => Some(reading),
            Self::Csv { .. } => None,
        }
    }
}

/// What a file read in chunks is read as: a CSV, with the corrections it
/// is read with, or a JSON Lines file.
#[cfg(target_family = "wasm")]
#[derive(Debug, Clone, PartialEq)]
enum Chunked {
    Csv(crate::read::Corrections),
    Lines,
}

/// A format's reader of the chunked load, as the workbench shows it.
#[cfg(target_family = "wasm")]
trait ShownReader: crate::chunked::Reader {
    /// A JSON Lines file's: its first chunk's refusals are its own words.
    const LINES: bool;

    /// How the file is read so far.
    fn shown(&self) -> LoadReading;

    /// A JSON Lines file's reading, which each chunk may change (a late
    /// key, a widened column); none for a CSV's, which its menu shows as
    /// the first chunk read it.
    fn lines(&self) -> Option<crate::jsonl::Reading> {
        None
    }
}

#[cfg(target_family = "wasm")]
impl ShownReader for crate::csv::Reader {
    const LINES: bool = false;

    fn shown(&self) -> LoadReading {
        LoadReading::Csv {
            reading: Box::new(self.reading().clone()),
            opening: Box::new(self.opening().clone()),
        }
    }
}

#[cfg(target_family = "wasm")]
impl ShownReader for crate::jsonl::Reader {
    const LINES: bool = true;

    fn shown(&self) -> LoadReading {
        LoadReading::Lines {
            reading: Box::new(self.reading().clone()),
            marked: self.marked(),
        }
    }

    fn lines(&self) -> Option<crate::jsonl::Reading> {
        Some(self.reading().clone())
    }
}

/// A chunked file's load, as its task runs it.
#[cfg(target_family = "wasm")]
struct Loading {
    name: SharedString,
    open: u64,
    stop: crate::chunked::Stop,
    started_at: f64,
}

/// A chunked load's next step, as its task tells the workbench.
#[cfg(target_family = "wasm")]
struct LoadStep {
    /// The open it loads.
    open: u64,
    /// Another chunk, the end, or a failure.
    next: Option<Result<crate::chunked::Chunk, seiza_duckdb::EngineError>>,
    /// A JSON Lines file's reading as its reader holds it now.
    lines: Option<crate::jsonl::Reading>,
    /// What's known of a compressed file, and of how the file ended.
    unzipped: Option<crate::chunked::Unzipped>,
    met: Option<crate::chunked::Ended>,
    /// Why the load failed.
    early: Option<crate::chunked::Early>,
    /// DuckDB's memory, in bytes.
    held: u64,
}

#[cfg(target_family = "wasm")]
impl Loading {
    /// Its first chunk from `started` (its format's start on `host`),
    /// shown, then every chunk after it until the file is in, the load
    /// stops, or another open replaces it. Whether its tables stay.
    async fn run<R: ShownReader>(
        &self,
        this: &WeakEntity<Workbench>,
        cx: &mut AsyncWindowContext,
        host: crate::chunked::Browser,
        started: Result<(R, crate::chunked::First), seiza_duckdb::EngineError>,
    ) -> bool {
        use crate::chunked::Ingest;
        use seiza_duckdb::EngineError;

        let (stop, open) = (&self.stop, self.open);
        let first = async {
            let (reader, first) = started?;
            let mut ingest = Ingest::new(host, reader, open, first);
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
        match first {
            _ if stop.stopped() => false,
            Err(error) => {
                let _ = this.update(cx, |this, cx| {
                    this.chunked_failed(self.name.clone(), error, R::LINES, self.started_at, cx);
                });
                false
            }
            Ok((mut ingest, chunk)) => {
                let shown = this.update_in(cx, |this, window, cx| {
                    this.chunked_opened(
                        self.name.clone(),
                        &ingest,
                        chunk,
                        open,
                        stop.clone(),
                        self.started_at,
                        window,
                        cx,
                    );
                });
                let mut keep = shown.is_ok();
                while keep {
                    let next = ingest.next().await;
                    if stop.stopped() {
                        keep = false;
                        break;
                    }
                    let last = !matches!(next, Some(Ok(_)));
                    let lines = ingest.reader().lines();
                    let (unzipped, met) = (ingest.unzipped(), ingest.met_end());
                    let early = match &next {
                        Some(Err(error)) => Some(ingest.early(error)),
                        _ => None,
                    };
                    let step = LoadStep {
                        open,
                        next,
                        lines,
                        unzipped,
                        met,
                        early,
                        held: ingest.held(),
                    };
                    keep = this
                        .update(cx, |this, cx| this.chunked_progress(step, cx))
                        .is_ok();
                    if last {
                        break;
                    }
                }
                keep
            }
        }
    }
}

/// What `read` is checked against of a CSV's reading; none for a JSON
/// Lines file, which `read` refuses by its kind.
fn read_facts(load: &CsvLoad) -> Option<crate::command::plan::ReadFacts> {
    let (reading, _) = load.reading.csv()?;
    Some(crate::command::plan::ReadFacts {
        sniffed: reading.sniffed.clone(),
        stopped: matches!(load.state, IngestState::Stopped(_)),
    })
}

impl CsvLoad {
    fn state_name(&self) -> &'static str {
        match self.state {
            IngestState::Loading => "loading",
            IngestState::Done => "done",
            IngestState::Stopped(_) => "stopped",
        }
    }

    /// Read as far as the file can be: to its end, or to where it's cut. A
    /// read again makes the same rows, its chunks sized otherwise or not;
    /// one that stopped anywhere else stops at another row.
    #[cfg(target_family = "wasm")]
    fn to_its_end(&self) -> bool {
        self.state == IngestState::Done || matches!(self.met, Some(crate::chunked::Ended::Cut(_)))
    }

    /// Read to the file's end, its checksum there not its contents'.
    fn checksum_wrong(&self) -> bool {
        self.state == IngestState::Done && self.met == Some(crate::chunked::Ended::WrongChecksum)
    }

    /// What its end says, `rows` in, and which end it is: a stop's, but
    /// for the visitor's own (its notice's), or a wrong checksum's.
    fn end(&self, rows: u64) -> Option<(EndMet, crate::chunked::EndSaid)> {
        use crate::chunked::{Ended, stop_said, wrong_checksum_said};

        if self.checksum_wrong() {
            let end = EndMet::File(Ended::WrongChecksum);
            return Some((end, wrong_checksum_said(rows)));
        }
        let IngestState::Stopped(message) = &self.state else {
            return None;
        };
        if self.halted {
            return None;
        }
        let note = match self.reading {
            LoadReading::Csv { .. } => crate::csv::stopped_words(rows, message),
            LoadReading::Lines { .. } => crate::jsonl::stopped_note(rows, message),
        };
        let said = stop_said(note);
        let end = match self.met {
            Some(cut @ Ended::Cut(_)) => EndMet::File(cut),
            _ => EndMet::Stop(said.reply.clone()),
        };
        Some((end, said))
    }

    /// How much of the file is read, in whole percents, rounded down: a
    /// load that has more to read never says 100.
    fn percent(&self) -> u64 {
        self.read.saturating_mul(100) / self.bytes.max(1)
    }

    /// Megabytes (10^6) per second, from the drop to `until`.
    fn throughput(&self, until: f64) -> f64 {
        self.read as f64 / 1e6 / ((until - self.started_at) / 1000.0).max(0.001)
    }

    /// The header strip's words for it.
    fn describe(&self, now: f64) -> String {
        use crate::chunked::{Cut, Ended};
        use crate::gzip::Damage;

        match (&self.state, self.finished_at) {
            _ if self.checksum_wrong() => "loaded, checksum wrong".into(),
            (IngestState::Done, Some(finished)) => format!(
                "loaded in {:.1} s · {:.1} MB/s",
                (finished - self.started_at) / 1000.0,
                self.throughput(finished)
            ),
            // All of it there is was read: a percent would say 100.
            (IngestState::Stopped(_), _)
                if self.met == Some(Ended::Cut(Cut::Damaged(Damage::CutShort))) =>
            {
                "stopped, file ends early".into()
            }
            (IngestState::Stopped(_), _) => format!("stopped at {}%", self.percent().min(99)),
            _ => format!(
                "loading {}% · {:.1} MB/s",
                self.percent(),
                self.throughput(now)
            ),
        }
    }
}

/// The overlay's stats of a chunked load, a CSV's or a JSON Lines file's.
#[cfg(target_family = "wasm")]
const LOAD_METRIC: &str = "File load";
#[cfg(target_family = "wasm")]
const CHUNKS_METRIC: &str = "File chunks";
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
    about: About,
    /// The view a refusal's line is about: it goes when another view is
    /// shown. None: about whichever is shown (one said on the view shown
    /// in a closed one's place).
    #[cfg_attr(
        not(target_family = "wasm"),
        expect(dead_code, reason = "only the web build sets one")
    )]
    view: Option<crate::views::ViewId>,
    /// Its number, a new one each time one is said: the page shows the
    /// same refusal again after it was dismissed
    /// (`crate::frame::NoticeView::id`).
    id: u32,
    /// A remote file's step asked before it fetches (`About::Fetch`): the
    /// ask, its press "Read 318 MB".
    fetch: Option<crate::task::Asks>,
    /// The kept views' live region says it ([`Notice::quiet`]).
    quiet: bool,
    /// Said as a load ends: what else is said then joins it
    /// ([`Notice::beside`]).
    #[cfg_attr(
        not(any(target_family = "wasm", test)),
        expect(dead_code, reason = "only the web build loads a file")
    )]
    ending: bool,
    /// The notices it joins, each cleared by itself ([`Notice::without`]);
    /// none where it says one thing.
    parts: Vec<Self>,
}

thread_local! {
    /// The last notice's number ([`Notice::id`]).
    static NOTICES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

impl Notice {
    /// Whether the visitor's next action clears it, one said after notice
    /// `last` apart: a refusal, which was about the step before.
    #[cfg(any(target_family = "wasm", test))]
    fn answered(&self, last: u32) -> bool {
        self.id <= last
            && matches!(
                self.about,
                About::Click | About::Copy | About::Refused | About::Back
            )
    }

    #[cfg_attr(
        not(any(target_family = "wasm", test)),
        expect(dead_code, reason = "only the web build sets one")
    )]
    fn new(text: SharedString, error: bool, about: About) -> Self {
        let id = NOTICES.get() + 1;
        NOTICES.set(id);
        Self {
            text,
            error,
            about,
            view: None,
            id,
            fetch: None,
            quiet: false,
            ending: false,
            parts: Vec::new(),
        }
    }

    /// Said as a load ends.
    #[cfg(any(target_family = "wasm", test))]
    fn ending(self) -> Self {
        Self {
            ending: true,
            ..self
        }
    }

    /// Said long enough ago that nothing joins it as a load's end.
    #[cfg(any(target_family = "wasm", test))]
    fn settled(mut self) -> Self {
        self.ending = false;
        for part in &mut self.parts {
            part.ending = false;
        }
        self
    }

    /// The one thing it says, or each it joins.
    #[cfg(any(target_family = "wasm", test))]
    fn into_parts(self) -> Vec<Self> {
        if self.parts.is_empty() {
            vec![self]
        } else {
            self.parts
        }
    }

    /// `parts` as one notice, numbered `id`: how a load ended first, a
    /// link's words last (an offer asks), the error's tone if any has it,
    /// and the button of the link's, or else of the first with one.
    #[cfg(any(target_family = "wasm", test))]
    fn joined(mut parts: Vec<Self>, id: u32) -> Option<Self> {
        parts.sort_by_key(|part| match part.about {
            About::Ended => 0,
            About::Link(_) => 2,
            _ => 1,
        });
        if parts.len() < 2 {
            return parts.pop().map(|part| Self { id, ..part });
        }
        let leads = |is: fn(&Self) -> bool| parts.iter().find(|part| is(part));
        let lead = leads(|part| matches!(part.about, About::Link(_)))
            .or_else(|| leads(|part| part.view().button.is_some()))
            .or_else(|| leads(|part| matches!(part.about, About::Down | About::Recovered)))
            .or(parts.last())?
            .clone();
        let texts: Vec<&str> = parts.iter().map(|part| part.text.as_ref()).collect();
        Some(Self {
            text: texts.join(" ").into(),
            error: parts.iter().any(|part| part.error),
            quiet: parts.iter().any(|part| part.quiet),
            ending: parts.iter().any(|part| part.ending),
            id,
            parts,
            ..lead
        })
    }

    /// What's left of it without the parts `gone` says go. Its number
    /// stays, so one dismissed isn't shown again.
    #[cfg(any(target_family = "wasm", test))]
    fn without(self, gone: impl Fn(&Self) -> bool) -> Option<Self> {
        let id = self.id;
        let mut parts = self.into_parts();
        parts.retain(|part| !gone(part));
        Self::joined(parts, id)
    }

    /// Said beside what `shown` says that must not be lost to it: what a
    /// load's end said, one that waits on the visitor, and the recovery's.
    /// "Stop it" stays beside the end of the views' database alone, which
    /// leaves the export it asks about running.
    /// The rest of `shown` it replaces, and one of its own kind.
    #[cfg(any(target_family = "wasm", test))]
    fn beside(self, shown: Option<Self>) -> Self {
        let same = |part: &Self| {
            self.about != About::File
                && std::mem::discriminant(&part.about) == std::mem::discriminant(&self.about)
        };
        let stays = |part: &Self| {
            part.ending
                || (part.about == About::StopExport
                    && matches!(self.about, About::Recovered | About::Unkept))
                || matches!(
                    part.about,
                    About::Link(_)
                        | About::Held(_)
                        | About::Kept(_)
                        | About::Down
                        | About::Recovered
                        | About::Unkept
                )
        };
        let mut parts = shown
            .and_then(|shown| shown.without(|part| same(part) || !stays(part)))
            .map(Self::into_parts)
            .unwrap_or_default();
        let id = self.id;
        parts.push(self);
        Self::joined(parts, id).expect("it holds what was just said")
    }

    /// Its words the kept views' live region hasn't said, said by it from
    /// here ([`Notice::quiet`]).
    #[cfg(any(target_family = "wasm", test))]
    fn hush(&mut self) -> Vec<String> {
        self.quiet = true;
        if self.parts.is_empty() {
            return vec![self.text.to_string()];
        }
        self.parts
            .iter_mut()
            .filter_map(|part| {
                (!std::mem::replace(&mut part.quiet, true)).then(|| part.text.to_string())
            })
            .collect()
    }

    /// Said by the kept views' live region, not by the notice's own role
    /// (`Workbench::kept_notice`).
    #[cfg(target_family = "wasm")]
    fn quiet(self) -> Self {
        Self {
            quiet: true,
            ..self
        }
    }

    /// A remote file's step's ask, `button` its press.
    #[cfg(target_family = "wasm")]
    fn fetch(asks: &crate::task::Asks) -> Self {
        Self {
            fetch: Some(asks.clone()),
            ..Self::new(asks.line.clone().into(), false, About::Fetch)
        }
    }

    /// About view `view` alone.
    #[cfg(target_family = "wasm")]
    fn of(self, view: Option<crate::views::ViewId>) -> Self {
        Self { view, ..self }
    }

    /// As the page draws it over the table's foot: a refusal in the
    /// error's tone, the views' ceiling in the accent's, anything else
    /// plain; a refusal for DuckDB's memory with the way to what it holds.
    fn view(&self) -> crate::frame::NoticeView {
        // A build's peak that doesn't fit.
        let full = self.text.contains(crate::peak::WHILE_IT_BUILDS);
        // Nothing built can be kept until DuckDB is restarted: said, or what
        // a build was refused with.
        let restart =
            self.about == About::Unkept || self.text.contains(crate::recovery::words::UNKEPT);
        crate::frame::NoticeView {
            id: self.id,
            text: self.text.to_string(),
            tone: if self.error && !self.parts.is_empty() {
                "error"
            } else if self.text.as_ref() == crate::views::FULL
                || matches!(self.about, About::Down | About::Recovered | About::Unkept)
            {
                "accent"
            } else if self.error {
                "error"
            } else {
                "plain"
            },
            button: if self.about == About::ReadStopped {
                Some(crate::read::READ_WHOLE.into())
            } else if self.about == About::StopExport {
                Some(STOP_EXPORT.into())
            } else if let Some(fetch) = &self.fetch {
                Some(fetch.button.clone())
            } else if self.about == About::Unanswered {
                Some(crate::remote::TRY_NOW.into())
            } else if let About::Kept(button) = self.about {
                Some(button.into())
            } else if self.about == About::Held(true) {
                Some(crate::written::keep::SHOW_THAT_VERSION.into())
            } else if self.about == About::Link(true) {
                Some(crate::written::link::OPEN_THE_VIEW.into())
            } else if restart {
                Some(crate::recovery::words::RESTART.into())
            } else {
                full.then(|| "What it holds".into())
            },
            restart,
            fetch: self.fetch.is_some(),
            asked: self.fetch.as_ref().map(crate::task::Asks::named),
            try_now: self.about == About::Unanswered,
            trying: false,
            probe: self.about == About::Probe,
            forget: matches!(self.about, About::Kept(_)),
            held: self.about == About::Held(true),
            link: matches!(self.about, About::Link(_)),
            quiet: self.quiet,
        }
    }

    /// Whether an export's end leaves this notice in place: one with a way
    /// on (its button: "Read the whole file", "What it holds", "Try now"),
    /// or the recovery's (DuckDB down, or started again). Told by what it's
    /// about, never by its tone: the views' ceiling shares the recovery's.
    /// A "Stop it" question and an export's own end are the caller's.
    #[cfg_attr(
        not(any(target_family = "wasm", test)),
        expect(dead_code, reason = "only the web build exports")
    )]
    fn outlives_export(&self) -> bool {
        self.view().button.is_some() || matches!(self.about, About::Down | About::Recovered)
    }
}

/// The button of the notice that asks before a step stops an export.
const STOP_EXPORT: &str = "Stop it";

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    not(target_family = "wasm"),
    expect(dead_code, reason = "only the web build sets one")
)]
enum About {
    File,
    /// How a load that ended by itself ended, where that isn't the whole
    /// file as it should be ([`CsvLoad::end`]): cleared by a read of the
    /// file again, or the next notice.
    Ended,
    /// A way back refused: cleared by the visitor's next action on the
    /// rows, or the next way back that works.
    Back,
    /// A copy refused: cleared by the next that starts, or the visitor's
    /// next action.
    Copy,
    /// A menu's or the column list's command refused (a click's, which no
    /// bar is open to answer): cleared by the visitor's next action, a
    /// command that isn't refused ([`Notice::answered`]) or one on the rows.
    Click,
    /// A filter or a sort that couldn't be made: cleared by the visitor's
    /// next action, a command that isn't refused or one on the rows
    /// (`rows::Notice::Cleared`), never by rows landing after it.
    Refused,
    /// No row matches the filters: cleared by the next rows to land.
    NoRows,
    /// A step refused while DuckDB is down: cleared when the shown view's
    /// rows are back.
    Down,
    /// DuckDB stopped and was started again, or the views' database ended and
    /// was put back: cleared by the visitor's next action on the rows.
    Recovered,
    /// The views' database ended and couldn't be put back, with "Restart
    /// DuckDB": cleared as DuckDB stops, and replaced by a fetch's ask or a
    /// host's answer, since a build refused says it again.
    Unkept,
    /// A read of the file again the visitor stopped, with "Read the whole
    /// file": cleared by that press, or the next read.
    ReadStopped,
    /// A step that would stop an export, asked first ("Stop it"): cleared
    /// by its answer (`Workbench::export_stop_answer`).
    StopExport,
    /// How an export ended, saved or failed (`export::Said::notice`):
    /// cleared by the next export pressed.
    Export,
    /// A remote file's step that would fetch past the line, asked first
    /// ("Read 318 MB"): cleared by its answer (`Workbench::fetch_answer`),
    /// or once nothing asks (`Workbench::sync_fetch`).
    Fetch,
    /// A remote file's host stopped answering a read, tried again by
    /// itself, with "Try now" (URL 13): cleared when the file registers
    /// again.
    Unanswered,
    /// What a remote file's host answered a read again that isn't tried
    /// again (a 403, a 404), or the date it doesn't give: cleared by the
    /// next notice.
    Host,
    /// An address refused over the file shown, the file kept
    /// (`Workbench::say_kept`): cleared as the next address is asked of
    /// its host, so giving that one up doesn't bring this one's back.
    Address,
    /// Find refused on a remote file past the line (URL 11): cleared when
    /// find's term goes or is searched.
    Find,
    /// An address opened over the file shown, asked of its host first
    /// (`Workbench::probe_over`): cleared as it answers, or by its ×.
    Probe,
    /// Kept views this file doesn't fit, with their button ("Forget it",
    /// `Workbench::kept_forget_unopened`): cleared by it, or the next
    /// notice.
    Kept(&'static str),
    /// The view shown changed (true, with "Show that version",
    /// `Workbench::kept_show_held`) or closed in another tab: cleared as
    /// the change is taken, dropped by an edit here, or the view left.
    Held(bool),
    /// A view's link over the open file: offered (true, with "Open the
    /// view", `Workbench::link_take`), or one that couldn't be read; its ×
    /// lets the link go (`Workbench::link_dismiss`): cleared by either, or
    /// the next notice, with which the link leaves the page's address.
    Link(bool),
}

/// The group editor's read of a spread's values, out (`Workbench::spread_values`).
#[cfg(target_family = "wasm")]
pub(crate) struct SpreadAsk {
    /// Which ask it is: one answered after another was asked answers
    /// nothing.
    pub(crate) ask: u32,
    /// The query, canceled in DuckDB as this is dropped.
    pub(crate) out: crate::profile::Out,
    /// The editor's answer, sent by the read, or by a task starting
    /// (`spread_held`), which cancels it; dropped unsent otherwise.
    pub(crate) answer: futures::channel::oneshot::Sender<Option<crate::group_editor::SpreadLine>>,
    /// The spread's name, for the held line's words.
    pub(crate) name: String,
}

#[cfg_attr(
    not(target_family = "wasm"),
    expect(dead_code, reason = "only the web build opens files")
)]
pub struct Workbench {
    load: Load,
    notice: Option<Notice>,
    /// Numbers opens, each once (`crate::opens`): every file registers
    /// under its own SQL name, and a sniff that isn't the last choice is
    /// dropped.
    opens: crate::opens::Opens,
    /// Reading a chosen file's first and last bytes (`files::sniff`). A newer
    /// choice replaces it.
    #[cfg(target_family = "wasm")]
    sniffing: Option<Task<()>>,
    /// An open chosen before the engine was locked down: nothing reaches
    /// the engine until it is (`engine::lockdown`), so it waits here, shown
    /// as opening, and starts when the engine is ready.
    #[cfg(target_family = "wasm")]
    held: Option<Held>,
    /// The file from a URL opening or open ([`Workbench::open_url`]): set
    /// before its open starts, carried by every open of the same source
    /// (held, opened afresh), and gone with anything else.
    #[cfg(target_family = "wasm")]
    remote: Option<RemoteFile>,
    /// The worker has registered a remote file since DuckDB started: its
    /// read-ahead is counted as held at every build's admission
    /// (`crate::peak::held`), until DuckDB stops.
    read_ahead: bool,
    /// An address the strict page asks about before it reads from another
    /// site (`crate::remote::Ask`): the page draws the ask (URL 1, 4, 6),
    /// and its "Not now" or any open lets it go.
    ask: Option<crate::frame::AskView>,
    /// An address opened over a file still shown, on the page in its
    /// remote state: its host asked for the file's size and two ends
    /// ([`crate::dataset::probe`]) while the file stays, replaced only
    /// once the address reads (`docs/DECISIONS.md`, "Scope", 2026-12-15,
    /// "An address typed while a file is open, as built…").
    #[cfg(target_family = "wasm")]
    probing: Option<Probing>,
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
    read_counter: Option<crate::sources::ReadCounter>,
    /// The open Parquet file's SQL name and source, to register it again
    /// after a failed read (`TallTableEvent::ReadFailed`).
    #[cfg(target_family = "wasm")]
    parquet_source: Option<(String, crate::sources::FileSource)>,
    /// Registering it again: its machine (`crate::register_again`), reset
    /// as the file closes or opens again after a stop.
    #[cfg(target_family = "wasm")]
    again: crate::register_again::Again,
    /// Wakes the machine when its wait ends.
    #[cfg(target_family = "wasm")]
    again_wake: Option<Task<()>>,
    /// The tries are spent and the notice holding "Try now" isn't shown:
    /// said once the line is free (`say_owed`), and owed again at the next
    /// failed read after it goes.
    #[cfg(target_family = "wasm")]
    again_owed: bool,
    /// DuckDB's worker held by a read whose host stalled past an open's
    /// deadline, and that host: every open is refused in its words until
    /// the worker lets go or DuckDB restarts. Numbered, so a late let-go
    /// clears only its own.
    #[cfg(target_family = "wasm")]
    held_by: Option<(u32, String)>,
    #[cfg(target_family = "wasm")]
    holds: u32,
    /// What sends each view's rows their events (`rowing`): the ids, the
    /// events waiting, the jobs out.
    #[cfg(target_family = "wasm")]
    rowing: rowing::Rowing,
    /// The open file's recovery after the engine stops (`recovering`):
    /// its machine, what is kept to open the file again, the stop heard.
    #[cfg(target_family = "wasm")]
    recovering: recovering::Recovering,
    /// The window, for what closes a view from outside a press (a view's
    /// first rows that couldn't be had).
    #[cfg(target_family = "wasm")]
    window: AnyWindowHandle,

    /// The workbench's root, where focus goes back to when the focused
    /// input or table stops rendering (see [`Workbench::new`]).
    focus_handle: FocusHandle,
    /// What the page's frame was last sent (`crate::frame::publish`).
    shown_frame: Option<FrameView>,
    /// What the page counted of its connections, and what the
    /// Connections section's live region has said (`crate::trust`).
    trust: crate::trust::Trust,
    /// Views kept on the device: the page's storage as last read, the open
    /// file's kept state, and the page's settings (`keeping`).
    #[cfg(target_family = "wasm")]
    keeping: keeping::Keeping,
    /// A view's link: one followed, waiting for its file or offered over
    /// the open one, and the view in front's as last written (`linking`).
    #[cfg(target_family = "wasm")]
    linking: linking::Linking,
    /// Each grouped view's table's layout and sideways scroll as it last
    /// reported them, for the totals row the page draws under the shown
    /// one ([`Workbench::footing_event`]); and the table they were last
    /// sent for.
    #[cfg(target_family = "wasm")]
    footings: std::collections::HashMap<EntityId, Footed>,
    #[cfg(target_family = "wasm")]
    footing_sent: Option<EntityId>,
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
    /// What a remote file's steps asked before they fetch
    /// (`workbench/remoting.rs`).
    #[cfg(target_family = "wasm")]
    fetching: remoting::Fetching,
    /// What a remote file's reads were allowed: the one ledger every read
    /// of it asks (`crate::consent`), shared with every table it makes
    /// (`crate::table::Ledgers`).
    consent: crate::consent::Ledger,
    /// The open waiting on its footer's ask (URL 20): its id, and what the
    /// press sends the open (`remoting`'s `ask_footer`).
    #[cfg(target_family = "wasm")]
    footer_wait: Option<(crate::consent::AskId, futures::channel::oneshot::Sender<()>)>,
    /// The command being run is the group editor's with its shade's
    /// switch off (`crate::frame::pivot`): the pivot it opens opens
    /// unshaded (`Workbench::open_view`).
    unshaded: bool,
    /// The group editor's read of its Pivot field's values, while it's
    /// out (`Workbench::spread_values`): canceled in DuckDB when dropped
    /// (another asked, the editor closed, the file closed, DuckDB stopped).
    #[cfg(target_family = "wasm")]
    spread_ask: Option<SpreadAsk>,
    #[cfg(target_family = "wasm")]
    spread_asks: u32,
    /// The selection's summary out, for the view that asked it
    /// (`workbench/summing.rs`): canceled in DuckDB when dropped.
    #[cfg(target_family = "wasm")]
    summing: Option<summing::Out>,
    /// The Row tab's row, its nested values read whole
    /// (`workbench/nesting.rs`).
    #[cfg(target_family = "wasm")]
    nesting: nesting::Nesting,
    /// The summary reads an overflow asked again for, by view and its
    /// readout's ask: each read in doubles once allowed. One a view, as
    /// each view's readout asks on its own (another's overflow never
    /// takes a waiting one's place).
    doubles: Vec<(crate::views::ViewId, u32)>,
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
    /// The open file's columns as the last context copied of it listed
    /// them: what a column written as its number names while they stand
    /// (`Catalog::numbered`). Let go with the file.
    context_columns: Option<Vec<String>>,
    /// The file's columns as the context written last listed them, noted
    /// only once the page says the clipboard took it
    /// (`Workbench::context_copied`): a refused copy leaves the note.
    context_written: Option<Vec<String>>,
    /// What's opening took an open file's place, or that of one that had
    /// (`FrameView::coming`): said at each close, by what it closed.
    over: bool,
    /// The profiles' revision its column lines were written at.
    catalog_lines: u64,
    /// The table's active cell, by the column's index: its selection's
    /// anchor, which the Row tab follows; none for a range of columns,
    /// which picks no row.
    active: Option<ActiveCell>,
    /// Writes the table's copies to the clipboard (`copy`).
    clipboard: tall_table_bridge::clipboard::Clipboard,
    /// The running copy of a nested column, read for a value the page cut
    /// as its pieces pass (`crate::row::copy_holds_cut`): said once it's
    /// written.
    #[cfg(target_family = "wasm")]
    copy_cut: Option<CopyCut>,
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
    /// The exports' estimates, room, kept copy, and question
    /// (`workbench/exporting.rs`).
    #[cfg(target_family = "wasm")]
    exports: exporting::Exports,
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
    copies: crate::view_rows::Copies<crate::view_rows::EngineRunner>,
    _engine_status: Subscription,
    #[cfg(target_family = "wasm")]
    _engine_word: Subscription,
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
    /// The view it was asked of, and that view's filters then: its answer
    /// speaks of those rows alone.
    view: crate::views::ViewId,
    filters: crate::filter::Filters,
    out: crate::profile::Out,
}

impl Workbench {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let consent = crate::consent::Ledger::default();
        cx.set_global(crate::table::Ledgers(consent.clone()));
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
            opens: Default::default(),
            #[cfg(target_family = "wasm")]
            sniffing: None,
            #[cfg(target_family = "wasm")]
            held: None,
            #[cfg(target_family = "wasm")]
            remote: None,
            read_ahead: false,
            ask: None,
            #[cfg(target_family = "wasm")]
            probing: None,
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
            #[cfg(target_family = "wasm")]
            #[cfg(target_family = "wasm")]
            again: Default::default(),
            #[cfg(target_family = "wasm")]
            again_wake: None,
            #[cfg(target_family = "wasm")]
            again_owed: false,
            #[cfg(target_family = "wasm")]
            held_by: None,
            #[cfg(target_family = "wasm")]
            holds: 0,
            #[cfg(target_family = "wasm")]
            #[cfg(target_family = "wasm")]
            #[cfg(target_family = "wasm")]
            #[cfg(target_family = "wasm")]
            rowing: rowing::Rowing::default(),
            #[cfg(target_family = "wasm")]
            recovering: Default::default(),
            #[cfg(target_family = "wasm")]
            window: window.window_handle(),

            focus_handle: cx.focus_handle(),
            shown_frame: None,
            trust: Default::default(),
            #[cfg(target_family = "wasm")]
            keeping: Default::default(),
            #[cfg(target_family = "wasm")]
            linking: Default::default(),
            #[cfg(target_family = "wasm")]
            footings: Default::default(),
            #[cfg(target_family = "wasm")]
            footing_sent: None,
            columns: Rc::from([]),
            columns_of: None,
            shown_view: None,
            log: Log::default(),
            answer: None,
            answers: 0,
            asking: 0,
            #[cfg(target_family = "wasm")]
            question: None,
            #[cfg(target_family = "wasm")]
            fetching: Default::default(),
            consent,
            #[cfg(target_family = "wasm")]
            footer_wait: None,
            unshaded: false,
            #[cfg(target_family = "wasm")]
            spread_ask: None,
            #[cfg(target_family = "wasm")]
            spread_asks: 0,
            #[cfg(target_family = "wasm")]
            summing: None,
            #[cfg(target_family = "wasm")]
            nesting: Default::default(),
            doubles: Vec::new(),
            laid_out: None,
            #[cfg(target_family = "wasm")]
            unloading: Vec::new(),
            #[cfg(target_family = "wasm")]
            holding: holding::Holding::default(),
            origin: Origin::Pick,
            drawn: Vec::new(),
            shown_catalog: None,
            context_columns: None,
            context_written: None,
            over: false,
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
            exports: Default::default(),
            #[cfg(target_family = "wasm")]
            shown_views: None,
            file_open: 0,
            stored_count: 0,
            #[cfg(target_family = "wasm")]
            copies: Default::default(),
            #[cfg(target_family = "wasm")]
            copy_cut: None,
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
            #[cfg(target_family = "wasm")]
            _engine_word: cx.observe_global::<crate::engine::Word>(Self::start_spoke),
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

    /// The engine's status changed: the open file's recovery hears it
    /// (`recovering`), which decides what a stop means for what's open. A
    /// held file never reached the engine, so it stays held, and opens
    /// once the engine is ready.
    fn engine_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A worker gone takes the read that held it.
        #[cfg(target_family = "wasm")]
        if !engine_ready(cx) {
            self.held_by = None;
        }
        #[cfg(target_family = "wasm")]
        self.engine_status(cx);
        #[cfg(target_family = "wasm")]
        if engine_ready(cx)
            && let Some(held) = self.held.take()
        {
            held.open(self, window, cx);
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
        self.replace_current(cx);
        self.sniffing = None;
        self.notice = None;
        self.origin = Origin::Sample;
        self.kept_fresh();
        let open = self.opens.chosen();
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
                            crate::engine::path(&format!("sample-{}.parquet", open.get())),
                            crate::sources::FileSource::File(file),
                            open,
                            at,
                            window,
                            cx,
                        );
                        if let Load::Opening { sample, .. } = &mut this.load {
                            *sample = true;
                        }
                        this.kept_is_sample();
                    }
                    Err(failed) => {
                        this.load = Load::Failed {
                            name: "the sample".into(),
                            whole: failed.is_network(),
                            message: failed.words().into(),
                            refused: None,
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
            url: None,
        };
        cx.notify();
    }

    /// A file from a URL, `address`, asked for at `at` (`from` the bar, or
    /// a link's), `through` a box, the ask over a file pressed, or a link:
    /// on the strict page it's asked about first, nothing asked of its host
    /// (the ask's `Link` for a link's); on the page in its remote state an
    /// address typed over a file the open would replace is asked about
    /// first too (Context 7), and once pressed it's asked of its host
    /// while the file stays shown ([`Workbench::probe_over`]); otherwise it
    /// opens as a Parquet file opens, registered under a name of Tycho's
    /// own, given up at Cancel, any other open, or
    /// [`crate::remote::WAIT_MS`] without its host's answer.
    #[cfg(target_family = "wasm")]
    pub(crate) fn open_address(
        &mut self,
        address: crate::remote::Address,
        from: Origin,
        at: f64,
        through: Through,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::remote::Ask;
        use crate::sources::{FileSource, GiveUp, Remote};

        self.kept_fresh();
        let replaced = self.replaced();
        if !crate::remote::served_remote() {
            let ask = match &replaced {
                _ if through == Through::Link => Ask::Link,
                Some((name, Some(_))) => Ask::OverFile(name),
                Some((name, None)) => Ask::OverOpening(name),
                None => Ask::Typed,
            };
            let mut view = crate::frame::AskView::of(&address, ask);
            view.command = if through == Through::Typed {
                self.asking
            } else {
                0
            };
            self.ask = Some(view);
            cx.notify();
            return;
        }
        // An open that would stop an export being written waits for the
        // export's question, as a dropped file does; the ask over a file
        // comes after it.
        if self.exporting() {
            self.hold_for_export(
                exporting::Held::OpenUrl {
                    address,
                    from,
                    at,
                    through,
                },
                cx,
            );
            return;
        }
        // An address typed over a file the open would replace asks first:
        // nothing is asked of its host, and the file stands, until the
        // press (`docs/DECISIONS.md`, "Scope", 2026-12-15).
        if through == Through::Typed
            && let Some((name, views)) = &replaced
        {
            let mut view = crate::frame::AskView::replace(&address, name, *views, from);
            view.command = self.asking;
            self.ask = Some(view);
            cx.notify();
            return;
        }
        // A file shown stays until the address reads; with DuckDB down
        // the open is held for it, as any open is.
        if matches!(self.load, Load::Open { .. }) && engine_ready(cx) {
            let command = match through {
                Through::Pressed(command) => command,
                Through::Typed | Through::Link => 0,
            };
            self.probe_over(address, from, at, command, window, cx);
            return;
        }
        // A dropped file still being sniffed is overtaken.
        self.sniffing = None;
        self.notice = None;
        self.origin = from;
        let open = self.opens.chosen();
        let sql_name = crate::engine::path(&format!("url-{}.parquet", open.get()));
        let source = FileSource::Remote(Remote {
            url: address.href(),
            wait_ms: Some(crate::remote::WAIT_MS),
            give_up: GiveUp::new(),
        });
        let name = SharedString::from(address.name());
        // Taken by the open, across the replace of what was open.
        self.remote = Some(RemoteFile {
            address,
            facts: None,
            footer: None,
        });
        self.open(name, sql_name, source, open, at, window, cx);
    }

    /// The file an open would replace: its name, and its views' count
    /// while it's open (none while it's still opening). None with no file,
    /// or a failed open's refusal in its place.
    #[cfg(target_family = "wasm")]
    fn replaced(&self) -> Option<(String, Option<usize>)> {
        match &self.load {
            Load::Open { summary, views, .. } => {
                Some((summary.name.clone(), Some(views.list().len())))
            }
            Load::Opening { name, .. } => Some((name.to_string(), None)),
            Load::Idle | Load::Failed { .. } => None,
        }
    }

    /// `address`, pressed over the file shown on the page in its remote
    /// state: registered under its own name while the file stays, its
    /// host asked only for the file's size and two ends
    /// ([`crate::dataset::probe`]), said in the notice with its × to give
    /// it up. Where it reads, the file is replaced and the open goes on
    /// from what the probe registered; where it reads nothing, the
    /// refusal is said in the notice and the file stays.
    #[cfg(target_family = "wasm")]
    fn probe_over(
        &mut self,
        address: crate::remote::Address,
        from: Origin,
        at: f64,
        command: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::sources::{FileSource, GiveUp, Remote};
        use seiza_duckdb::Engine;

        let engine = cx.global::<Engine>().clone();
        // The newest press wins.
        if let Some(probing) = self.probing.take() {
            probing.give_up(&engine);
        }
        let Some((open_name, _)) = self.replaced() else {
            return;
        };
        let (name, host) = (address.name(), address.host());
        // DuckDB's worker is held by a stalled read: refused in its words,
        // the file kept.
        if let Some((_, held)) = self.held_by.clone() {
            let refused =
                crate::remote::refusal(crate::remote::Refused::Stalled, &held, &name, false);
            self.say_kept(
                crate::remote::kept_open(&refused.title, &refused.detail, &open_name),
                command,
                cx,
            );
            cx.notify();
            return;
        }
        // The last address's refusal is about one the visitor has left.
        self.clear_notice_about(&[About::Address]);
        let open = self.opens.chosen();
        let sql_name = crate::engine::path(&format!("url-{}.parquet", open.get()));
        let give_up = GiveUp::new();
        let source = FileSource::Remote(Remote {
            url: address.href(),
            wait_ms: Some(crate::remote::WAIT_MS),
            give_up: give_up.clone(),
        });
        let notice = Notice::new(
            crate::remote::probing(&name, &host, &open_name).into(),
            false,
            About::Probe,
        );
        let task = {
            let (sql_name, source) = (sql_name.clone(), source.clone());
            cx.spawn_in(window, async move |this, cx| {
                let probed = crate::dataset::probe(&engine, &sql_name, &name, source.clone()).await;
                let _ = this.update_in(cx, |this, window, cx| {
                    // Given up meanwhile (its ×, another open, the file
                    // closed): its name is dropped already.
                    if this
                        .probing
                        .as_ref()
                        .is_none_or(|probing| probing.sql_name != sql_name)
                    {
                        return;
                    }
                    this.probing = None;
                    // A file chosen since (a drop, the sample) is the newer
                    // open: the address gives way to it.
                    if !this.opens.is_last(&open) {
                        drop(cx.global::<Engine>().drop_file(&sql_name));
                        cx.notify();
                        return;
                    }
                    match probed {
                        // An export being written since is asked about
                        // first, as any open over it is; the address is
                        // asked of its host again after the answer.
                        Ok(_) if this.exporting() => {
                            drop(cx.global::<Engine>().drop_file(&sql_name));
                            this.hold_for_export(
                                exporting::Held::OpenUrl {
                                    address,
                                    from,
                                    at,
                                    through: Through::Pressed(command),
                                },
                                cx,
                            );
                        }
                        Ok(probed) => {
                            this.sniffing = None;
                            this.origin = from;
                            this.remote = Some(RemoteFile {
                                address,
                                facts: None,
                                footer: None,
                            });
                            this.open_from(
                                name.into(),
                                sql_name,
                                source,
                                open,
                                at,
                                Some(probed),
                                window,
                                cx,
                            );
                        }
                        // DuckDB stopped under it: the recovery's to say.
                        Err(crate::dataset::Unopened::Engine(error))
                            if this.failed_by_stop(&error, cx) => {}
                        // A host's refusal heard with DuckDB down: the same.
                        Err(crate::dataset::Unopened::Host(_)) if this.engine_went_down(cx) => {}
                        Err(error) => {
                            let kept = this.replaced().map(|(name, _)| name).unwrap_or_default();
                            let line = match crate::frame::RefusedView::of(&error, &address, &name)
                            {
                                Some(refused) => {
                                    crate::remote::kept_open(&refused.title, &refused.detail, &kept)
                                }
                                // DuckDB's own failure, in its words.
                                None => {
                                    let words = match &error {
                                        crate::dataset::Unopened::Engine(error) => {
                                            error.to_string()
                                        }
                                        crate::dataset::Unopened::Host(refusal) => {
                                            refusal.to_string()
                                        }
                                        _ => String::new(),
                                    };
                                    crate::remote::kept_open(
                                        &format!("Couldn't open {name}: {words}"),
                                        "",
                                        &kept,
                                    )
                                }
                            };
                            this.say_kept(line, command, cx);
                        }
                    }
                    cx.notify();
                });
            })
        };
        self.probing = Some(Probing {
            _task: task,
            give_up,
            sql_name,
            notice,
        });
        cx.notify();
    }

    /// An address refused over the file shown, the file kept: said in the
    /// notice, unless the notice holds what waits on a press there (an
    /// ask, "Stop it?", DuckDB's state), when the kept answer says it.
    /// `command` typed the address (0 for none).
    #[cfg(target_family = "wasm")]
    fn say_kept(&mut self, line: String, command: u32, cx: &mut Context<Self>) {
        // The kept answer, where it still holds this address's ask's
        // title, holds the refusal under its command, unsaid while the
        // notice that says it shows (one already showing these words says
        // nothing again, so the kept answer does).
        let asked = self.asked_answer(command);
        let already = self
            .notice
            .as_ref()
            .is_some_and(|notice| notice.text.as_ref() == line.as_str());
        let noticed = self.say_host(line.clone(), true, About::Address);
        if !noticed || asked.is_some() {
            self.say_for(asked.unwrap_or(self.asking), "refused", line, true, cx);
            if noticed
                && !already
                && let (Some(answer), Some(notice)) = (&mut self.answer, &self.notice)
            {
                answer.notice = Some(notice.id);
            }
        }
    }

    /// The page's own address after its `#` (`crate::frame::open_url`):
    /// a file's address, a view's link (`crate::written::address`), or
    /// both. A view goes to the workbench's links ([`Workbench::link_arrived`]);
    /// an address opens as a link's always has.
    #[cfg(target_family = "wasm")]
    pub(crate) fn open_link(
        &mut self,
        fragment: &str,
        at: f64,
        noted: bool,
        footer: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::written::address::Carried;
        let address = match crate::written::address::carried(fragment) {
            None => return,
            Some(Carried::Address(address)) => address,
            Some(Carried::View { address, view }) => {
                match self.link_arrived(fragment, address, view, cx) {
                    Some(address) => address,
                    None => return,
                }
            }
            Some(Carried::Neither) => {
                self.notice = Some(Notice::new(
                    crate::remote::LINK_UNREAD.into(),
                    true,
                    About::File,
                ));
                cx.notify();
                return;
            }
        };
        // The tab's note: the footer this tab allowed for the address
        // asks nothing again at its reload (URL 20).
        if let Some(bytes) = footer {
            self.consent.borrow_mut().restore(&address.href(), bytes);
        }
        // On the page in its remote state, a link's address waits for one
        // press, unless this tab opened it before.
        if crate::remote::served_remote() && !noted {
            self.ask = Some(crate::frame::AskView::open_link(&address));
            cx.notify();
        } else {
            self.open_address(address, Origin::Link, at, Through::Link, window, cx);
        }
    }

    /// Cancel, while a file opens: given up, the first screen back, and
    /// nothing of it kept. An address asked of its host over the file
    /// shown (the notice's ×) is given up, the file kept.
    #[cfg(target_family = "wasm")]
    pub(crate) fn cancel_open(&mut self, cx: &mut Context<Self>) {
        if let Some(probing) = self.probing.take() {
            probing.give_up(cx.global::<seiza_duckdb::Engine>());
            cx.notify();
            return;
        }
        if matches!(self.load, Load::Opening { .. }) {
            self.replace_current(cx);
            self.notice = None;
            cx.notify();
        }
    }

    /// "Open the file": a link's address on the page in its remote state,
    /// or an address typed over a file still shown (Context 7).
    #[cfg(target_family = "wasm")]
    pub(crate) fn open_asked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ask) = self
            .ask
            .take_if(|ask| ask.kind == "open" || ask.kind == "replace")
        else {
            return;
        };
        let through = if ask.kind == "open" {
            Through::Link
        } else {
            Through::Pressed(ask.command)
        };
        self.open_address(
            ask.address,
            ask.from,
            seiza::marks::now(),
            through,
            window,
            cx,
        );
        cx.notify();
    }

    /// The ask's "Not now" (or "Keep gcat.parquet", or Escape in it):
    /// `turned_down`; false where the ask is let go without a press (the
    /// first box's text edited), which says nothing.
    #[cfg(target_family = "wasm")]
    pub(crate) fn dismiss_ask(&mut self, turned_down: bool, cx: &mut Context<Self>) {
        let Some(ask) = self.ask.take() else {
            return;
        };
        // A remote file's link's view goes with its ask.
        self.link_turned_down();
        // An address typed over a file, turned down: the kept answer,
        // which held this ask's title, says what became of it, aloud,
        // since no notice does.
        if turned_down
            && (ask.kind == "over" || ask.kind == "replace")
            && let (Some(said), Some((open, views))) =
                (self.asked_answer(ask.command), self.replaced())
        {
            let words = crate::remote::kept_over(&ask.name, &open, views.is_none());
            self.say_for(said, "refused", words, false, cx);
        }
        cx.notify();
    }

    /// `command`, where its kept answer is still the title of the ask it
    /// drew (`switch`): what became of its address is said under it.
    /// None for 0 (no command) or another answer since.
    #[cfg(target_family = "wasm")]
    fn asked_answer(&self, command: u32) -> Option<u32> {
        self.answer
            .as_ref()
            .filter(|answer| command != 0 && answer.kind == "switch" && answer.ask == command)
            .map(|answer| answer.ask)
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

        let open = self.opens.chosen();
        // An address asked of its host over the file shown gives way to
        // the newer choice.
        if let Some(probing) = self.probing.take() {
            probing.give_up(cx.global::<seiza_duckdb::Engine>());
        }
        self.sniffing = Some(cx.spawn_in(window, async move |this, cx| {
            let kind = sniff(&file).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if !this.opens.is_last(&open) {
                    return;
                }
                this.sniffing = None;
                let name = SharedString::from(file.name());
                let refused = match &kind {
                    Ok(kind) => crate::files::refusal(&name, *kind),
                    Err(error) => Some(format!("Couldn't read {name}: {error}")),
                };
                let refused = refused.or_else(|| {
                    let format = match kind {
                        Ok(Kind::Csv) => crate::limits::Format::Csv,
                        Ok(Kind::JsonLines) => crate::limits::Format::JsonLines,
                        _ => crate::limits::Format::Parquet,
                    };
                    crate::limits::too_large(&name, file.size() as u64, format)
                });
                if let Some(text) = refused {
                    this.notice = Some(Notice::new(text.into(), true, About::File));
                    cx.notify();
                    return;
                }
                // A drop on the page that would open, while an export is
                // written, is held until the notice's question is answered
                // (a file it refuses stops nothing); the file dialog and the
                // sample ask before they open (the page's, `web/src/frame/`).
                if from == Origin::Drop && this.exporting() {
                    this.hold_for_export(
                        exporting::Held::Open {
                            file,
                            at,
                            more,
                            from,
                        },
                        cx,
                    );
                    return;
                }
                this.notice =
                    (more > 0).then(|| {
                        Notice::new(format!(
                        "Opened {name}, the first of {} files. Tycho shows one file at a time.",
                        more + 1
                    )
                    .into(), false, About::File)
                    });
                this.origin = from;
                this.kept_fresh();
                if kind == Ok(Kind::Csv) {
                    // A kept CSV is read with its corrections from its
                    // first chunk; one a link's view of a CSV waits for,
                    // with the link's (`docs/DECISIONS.md`, "Scope", 2026-12-19,
                    // "A view's link in the workbench as built…").
                    let corrections = this
                        .link_corrections()
                        .unwrap_or_else(|| this.kept_corrections(&name));
                    let read = Chunked::Csv(corrections);
                    this.open_chunked(name, file, open, at, read, window, cx);
                    return;
                }
                if kind == Ok(Kind::JsonLines) {
                    this.open_chunked(name, file, open, at, Chunked::Lines, window, cx);
                    return;
                }
                let sql_name = crate::engine::path(&format!("file-{}.parquet", open.get()));
                this.open(
                    name,
                    sql_name,
                    crate::sources::FileSource::File(file),
                    open,
                    at,
                    window,
                    cx,
                );
            });
        }));
    }

    /// DuckDB's worker is held by `host`'s stalled read, which still
    /// registers `name`: held until that name's drop answers (the read let
    /// go) or DuckDB restarts.
    #[cfg(target_family = "wasm")]
    fn worker_held(&mut self, host: String, name: String, cx: &mut Context<Self>) {
        self.holds += 1;
        let hold = self.holds;
        self.held_by = Some((hold, host));
        let dropped = cx.global::<seiza_duckdb::Engine>().drop_file(&name);
        cx.spawn(async move |this, cx| {
            let _ = dropped.await;
            let _ = this.update(cx, |this, cx| {
                if this.held_by.as_ref().is_some_and(|(held, _)| *held == hold)
                    && let Some((_, host)) = this.held_by.take()
                {
                    this.let_go(&host);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// DuckDB's worker let go of `host`'s stalled read by itself: what says
    /// "Restart DuckDB" of it (the first screen's alert, a notice over a
    /// file kept) says the host's silence alone.
    #[cfg(target_family = "wasm")]
    fn let_go(&mut self, host: &str) {
        use crate::remote::{Refused, refusal};
        if let Load::Failed {
            name,
            refused: Some(refused),
            ..
        } = &mut self.load
            && refused.restart
        {
            *refused = crate::frame::RefusedView::from_refused(Refused::LetGo, host, name);
        }
        if let Some(notice) = &mut self.notice
            && notice.about == About::Address
        {
            let held = refusal(Refused::Stalled, host, "", false).detail;
            let free = refusal(Refused::LetGo, host, "", false).detail;
            notice.text = notice.text.replace(&held, &free).into();
        }
    }

    /// An open while DuckDB's worker is held (`worker_held`) would wait
    /// behind it with nothing said: it's refused in the held read's words,
    /// with Restart DuckDB. Whether it was.
    #[cfg(target_family = "wasm")]
    fn refused_held(&mut self, name: &SharedString, cx: &mut Context<Self>) -> bool {
        let Some((_, host)) = self.held_by.clone() else {
            return false;
        };
        self.replace_current(cx);
        self.notice = None;
        self.load = Load::Failed {
            name: name.clone(),
            whole: false,
            message: SharedString::default(),
            refused: Some(crate::frame::RefusedView::from_refused(
                crate::remote::Refused::Stalled,
                &host,
                name,
            )),
        };
        cx.notify();
        true
    }

    /// Replaces what's open for an open. One of a kept handle (`again`:
    /// the file that was open, opened again after a stop, "Open it as it
    /// is now", or read anew by a correction) keeps a context copied of it
    /// noted, so a column's number is refused as moved where its columns
    /// changed (`plan::Numbered`), never as uncopied; a file chosen lets
    /// it go.
    #[cfg(target_family = "wasm")]
    fn replace_for(&mut self, again: bool, cx: &mut Context<Self>) {
        let noted = if again {
            self.context_columns.take()
        } else {
            None
        };
        self.replace_current(cx);
        self.context_columns = noted;
    }

    /// Holds `held` until the engine is ready, in place of what was open
    /// or opening: the file shows as opening, "waiting for the engine".
    #[cfg(target_family = "wasm")]
    /// A drop or a pick is never the sample, whatever it replaced: the
    /// sample's download marks its own hold as the sample once `open` returns
    /// (`open_sample`), as it marks a real open.
    fn hold(&mut self, held: Held, cx: &mut Context<Self>) {
        let name = held.name();
        self.replace_for(held.is_again(), cx);
        self.held = Some(held);
        self.load = Load::Opening {
            name,
            sample: false,
            downloading: false,
            _task: None,
            sent: Default::default(),
            csv: None,
            url: None,
        };
        cx.notify();
    }

    /// Stops whatever is loading or showing, so a new file can take over.
    #[cfg(target_family = "wasm")]
    fn close_current(&mut self, cx: &mut Context<Self>) {
        // What's due of its kept views is written before they go.
        self.keep_now(cx);
        self.let_go_row(cx);
        self.over = match self.load {
            Load::Open { .. } => true,
            Load::Opening { .. } => self.over,
            Load::Idle | Load::Failed { .. } => false,
        };
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        self.held = None;
        // A context copied of this file numbers no other's columns.
        self.context_columns = None;
        self.context_written = None;
        self.forget_fetching();
        self.summing = None;
        self.doubles.clear();
        // A read again of this file has no end to say from here.
        self.recovering.forget_news_begun();
        self.stop_reopening(&engine);
        self.ask = None;
        // An address asked of its host over this file goes with it.
        if let Some(probing) = self.probing.take() {
            probing.give_up(&engine);
        }
        // The open its footer's ask held ends with it.
        self.footer_wait = None;
        // A file from a URL is dropped from the engine once replaced: its
        // name and the worker's handle (`docs/DECISIONS.md`, "Scope",
        // 2026-12-10, "What a remote read holds…"), with every name a
        // failed read registered it under again (`register_again`).
        if let Some((
            name,
            crate::sources::FileSource::Url(_) | crate::sources::FileSource::Remote(_),
        )) = &self.parquet_source
        {
            drop(engine.drop_file(name));
            let base = name.trim_end_matches(".parquet");
            for again in 1..=self.again.names() {
                drop(engine.drop_file(&format!("{base}-r{again}.parquet")));
            }
        }
        match std::mem::replace(&mut self.load, Load::Idle) {
            Load::Opening { sent, csv, url, .. } => {
                // The task is dropped with the state; its sent queries go on
                // in DuckDB unless cancelled.
                for request in sent.borrow().iter() {
                    engine.cancel(*request);
                }
                if let Some(csv) = csv {
                    csv.stop(&engine);
                }
                // A URL's open given up: its registration answers
                // `Cancelled` and leaves no name, whenever it lands; one
                // that landed already is dropped.
                if let Some((give_up, name)) = url {
                    give_up.now();
                    drop(engine.drop_file(&name));
                }
            }
            Load::Open {
                table, csv, views, ..
            } => {
                // The columns asked were this file's (an ask made while the
                // next opens is kept).
                self.profiling.forget();
                // Its exports hear the file closed (a kept copy goes with
                // it), and a question held for an export goes too.
                self.stop_tasks(exporting::Closing::File, cx);
                self.forget_export_question(cx);
                table.update(cx, |table, cx| {
                    table.delegate().forget_all();
                    table.delegate_mut().view_mut().close();
                    table.close(cx);
                });
                // Every other view's table too; each grouping's table goes
                // with the last view reading it.
                for view in views.into_list() {
                    if let Some(parked) = view.payload.parked {
                        parked.table.update(cx, |table, cx| {
                            table.delegate().forget_all();
                            table.delegate_mut().view_mut().close();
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
                    Some(load) => drop(engine.query(&crate::chunked::drop_sql(load.open)).1.keep()),
                    None => {}
                }
            }
            Load::Idle | Load::Failed { .. } => {}
        }
        seiza::perf::set_metric(cx, LOAD_METRIC, "—");
        seiza::perf::set_metric(cx, CHUNKS_METRIC, "—");
        self.shown_csv = None;
        self.mark_shown = None;
        self.read_counter = None;
        self.parquet_source = None;
        self.again.reset();
        self.again_wake = None;
        self.again_owed = false;
        self.rowing.clear();
        self.question = None;
        #[cfg(target_family = "wasm")]
        {
            self.spread_ask = None;
        }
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
    #[expect(
        clippy::too_many_arguments,
        reason = "an open's every part, and the number it was given"
    )]
    fn open(
        &mut self,
        name: SharedString,
        sql_name: String,
        source: crate::sources::FileSource,
        open: crate::opens::Open,
        started_at: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_from(name, sql_name, source, open, started_at, None, window, cx);
    }

    /// [`Workbench::open`], going on from what a probe registered of
    /// `source` as `sql_name` already where `probed` holds it
    /// ([`Workbench::probe_over`]).
    #[cfg(target_family = "wasm")]
    #[expect(
        clippy::too_many_arguments,
        reason = "an open's every part, the number it was given, and its probe"
    )]
    fn open_from(
        &mut self,
        name: SharedString,
        sql_name: String,
        source: crate::sources::FileSource,
        open: crate::opens::Open,
        started_at: f64,
        probed: Option<crate::dataset::Probed>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use std::cell::RefCell;
        use std::rc::Rc;

        use crate::remote::{Deadline, Refused};
        use crate::sources::FileSource;
        use seiza_duckdb::Engine;

        // An open from a kept source ("Open it as it is now", a reopen
        // afresh) gets a way to give it up of its own.
        let source = giving_up(source);
        // A URL's address goes on with its open (held, then sent; opened
        // afresh after a stop); any other open lets it go.
        let remote = match &source {
            FileSource::Url(_) | FileSource::Remote(_) => self.remote.take(),
            FileSource::File(_) => None,
        };
        if !engine_ready(cx) {
            let held = Held::Parquet {
                name: name.clone(),
                sql_name,
                source: source.clone(),
                open,
                started_at,
            };
            self.hold(held, cx);
            self.keep_parquet(name, lasting(&source), cx);
            self.remote = remote;
            return;
        }
        if self.refused_held(&name, cx) {
            return;
        }
        self.replace_for(open.is_again(), cx);
        self.remote = remote;
        // Kept from here, to be opened again if the engine stops.
        self.keep_parquet(name.clone(), lasting(&source), cx);
        let url = match &source {
            FileSource::Remote(remote) => remote
                .give_up
                .clone()
                .map(|give_up| (give_up, sql_name.clone())),
            _ => None,
        };
        // Names its view's tables: a later open has another.
        let open = open.get();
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
            let kept = lasting(&source);
            let address = address_of(&source);
            // A URL's open has one deadline, from here to the file open,
            // its clock stopped while the footer's ask waits on the
            // visitor (`crate::remote::Deadline`); past it the open is
            // given up as Cancel gives it up.
            // It starts at the probe's answer: before it the probe's own
            // wait bounds the host, in its words, and the time the
            // registration queues behind DuckDB's worker is no host's.
            let deadline = address
                .is_some()
                .then(|| Rc::new(std::cell::Cell::new(None::<Deadline>)));
            let ending = url.clone();
            let executor = cx.background_executor().clone();
            cx.spawn_in(window, async move |this, cx| {
                use crate::dataset::Unopened;

                // The footer's read asks the ledger first (URL 20): past
                // the line, the open waits for the press.
                let gate = async |size: u64, length: u64| {
                    // A file of the device's read by range (a check's,
                    // `perf/remote-cost.ts`): the ledger grants it at once.
                    let Some(address) = address else {
                        return this
                            .update(cx, |this, _| this.consent.borrow().small(0))
                            .ok()
                            .flatten();
                    };
                    if let Some(deadline) = &deadline {
                        deadline.set(Some(Deadline::reading(seiza::marks::now(), length)));
                    }
                    let asked = this.update(cx, |this, cx| {
                        this.ask_footer(address.clone(), size, length, cx)
                    });
                    match asked.ok()? {
                        Ok(read) => Some(read),
                        Err(press) => {
                            let clock = |stop: bool| {
                                if let Some(deadline) = &deadline
                                    && let Some(mut now) = deadline.get()
                                {
                                    if stop {
                                        now.pause(seiza::marks::now());
                                    } else {
                                        now.resume(seiza::marks::now());
                                    }
                                    deadline.set(Some(now));
                                }
                            };
                            clock(true);
                            let pressed = press.await;
                            clock(false);
                            pressed.ok()?;
                            this.update(cx, |this, _| this.footer_read(address, length))
                                .ok()
                                .flatten()
                        }
                    }
                };
                let result = {
                    let registering = match probed {
                        Some(probed) => crate::dataset::Registering::Probed(probed),
                        None => crate::dataset::Registering::Source(source),
                    };
                    let opening = crate::dataset::open_from(
                        &engine,
                        &sql_name,
                        &name,
                        registering,
                        |id| sent.borrow_mut().push(id),
                        gate,
                    );
                    match &deadline {
                        None => opening.await,
                        Some(deadline) => {
                            let passed = async {
                                loop {
                                    let left = deadline
                                        .get()
                                        .and_then(|deadline| deadline.left(seiza::marks::now()));
                                    let wait = match left {
                                        Some(left) if left <= 0.0 => return,
                                        Some(left) => left.ceil() as u64,
                                        None => DEADLINE_POLL_MS,
                                    };
                                    executor.timer(std::time::Duration::from_millis(wait)).await;
                                }
                            };
                            futures::pin_mut!(opening);
                            futures::pin_mut!(passed);
                            match futures::future::select(opening, passed).await {
                                futures::future::Either::Left((result, _)) => result,
                                futures::future::Either::Right(((), _)) => {
                                    // Given up as Cancel gives it up; its
                                    // name is dropped once the worker lets
                                    // go (`worker_held`).
                                    if let Some((give_up, _)) = &ending {
                                        give_up.now();
                                    }
                                    Err(Unopened::Told(Refused::Stalled))
                                }
                            }
                        }
                    }
                };
                let _ = this.update_in(cx, |this, window, cx| {
                    // The footer's "Not now" took the open back already;
                    // an ask let go otherwise does the same.
                    if let Err(Unopened::NotNow) = &result {
                        this.cancel_open(cx);
                        return;
                    }
                    // The engine stopped under it: the recovery's to say.
                    let stopped = match &result {
                        Err(Unopened::Engine(error)) => this.failed_by_stop(error, cx),
                        // A host's refusal heard with DuckDB down.
                        Err(Unopened::Host(_)) => this.engine_went_down(cx),
                        _ => false,
                    };
                    if stopped {
                        cx.notify();
                        return;
                    }
                    let sample = this.load.opening(true);
                    // The log's next entry is the file's opening.
                    let opening = this.log.next_id();
                    this.load = match result {
                        Ok(opened) => {
                            let summary = FileSummary::parquet(&name, opened.summary, sample);
                            let read_counter = opened.counter;
                            if let (Some(remote), Some((size, facts))) =
                                (&mut this.remote, opened.remote)
                            {
                                remote.facts = Some((size, facts.modified));
                                remote.footer = opened.footer;
                                this.read_ahead = true;
                                let layout = remote.footer.clone().map(Rc::new);
                                this.consent_to(size, layout);
                            }
                            let mut view = Controller::of_file(
                                SourceView {
                                    kind: if sample {
                                        SourceKind::Sample
                                    } else if this.remote.is_some() {
                                        SourceKind::Url
                                    } else {
                                        SourceKind::Parquet
                                    },
                                    name: summary.name.clone(),
                                    rows: summary.rows,
                                    read: None,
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
                            this.first_open_ended();
                            this.read_counter = read_counter;
                            if this.remote.is_some() {
                                this.again.limit();
                            }
                            this.parquet_source = Some((sql_name.clone(), kept));
                            let table = cx.new(|cx| {
                                crate::table::new(
                                    crate::table::Source::Parquet(crate::table::Parquet::new(
                                        sql_name,
                                        summary.rows,
                                        summary.bytes,
                                        this.remote.is_some(),
                                        this.remote
                                            .as_ref()
                                            .and_then(|remote| remote.footer.clone())
                                            .map(Rc::new),
                                    )),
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
                                views: crate::views::Views::new(viewing::Slot::new(
                                    crate::rows::Machine::file(opening),
                                )),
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
                            // Nothing of a file refused is kept to open
                            // again, and nothing registered (`dataset::open`).
                            let remote = this.remote.take();
                            if remote.is_some() {
                                this.forget_kept();
                            }
                            let refused = remote.as_ref().and_then(|remote| {
                                crate::frame::RefusedView::of(&error, &remote.address, &name)
                            });
                            // DuckDB's worker is held by the stalled read:
                            // every open waits behind it, so each is
                            // refused in its words until it lets go.
                            if let (
                                Unopened::Told(Refused::Stalled),
                                Some(remote),
                                Some((_, held)),
                            ) = (&error, &remote, &ending)
                            {
                                this.worker_held(remote.address.host(), held.clone(), cx);
                            }
                            Load::Failed {
                                name,
                                whole: false,
                                message: match error {
                                    Unopened::Engine(error) => error.to_string(),
                                    Unopened::Host(refusal) => refusal.to_string(),
                                    Unopened::TooLarge(words) => words,
                                    Unopened::Told(_) | Unopened::NotNow => String::new(),
                                }
                                .into(),
                                refused,
                            }
                        }
                    };
                    this.start_log();
                    if matches!(this.load, Load::Open { .. }) {
                        this.kept_opened();
                    }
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
            url,
        };
        cx.notify();
    }

    /// Opens a CSV or a JSON Lines file (`read`): its first chunk becomes
    /// a table (schema and first rows), then the rest follows a chunk at a
    /// time while the table scrolls. One task does it all, detached, so a
    /// stop still drops the tables (`crate::chunked::Stop`).
    #[cfg(target_family = "wasm")]
    #[expect(
        clippy::too_many_arguments,
        reason = "an open's every part, and what it is read as"
    )]
    fn open_chunked(
        &mut self,
        name: SharedString,
        file: web_sys::File,
        open: crate::opens::Open,
        started_at: f64,
        read: Chunked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::chunked::Browser;
        use seiza_duckdb::Engine;

        if !engine_ready(cx) {
            let held = Held::Chunked {
                name: name.clone(),
                file: file.clone(),
                open,
                started_at,
                read: read.clone(),
            };
            self.hold(held, cx);
            self.keep_chunked(name, file, read, cx);
            return;
        }
        if self.refused_held(&name, cx) {
            return;
        }
        self.replace_for(open.is_again(), cx);
        let open = open.get();
        // Kept from here, to be read again if the engine stops.
        self.keep_chunked(name.clone(), file.clone(), read.clone(), cx);
        let marks = FILE_MARKS;
        self.opened_at = started_at;
        seiza::marks::mark_at(marks.start, started_at);
        marks.start(started_at, cx);
        seiza::perf::set_metric(cx, LOAD_METRIC, "…");

        let engine = cx.global::<Engine>().clone();
        let stop = crate::chunked::Stop::default();
        {
            let (stop, name) = (stop.clone(), name.clone());
            cx.spawn_in(window, async move |this, cx| {
                let host = Browser::of(engine.clone(), file, stop.clone()).await;
                let load = Loading {
                    name,
                    open,
                    stop,
                    started_at,
                };
                let keep = match read {
                    Chunked::Csv(corrections) => {
                        let started = crate::csv::start(&host, open, &load.name, corrections).await;
                        load.run(&this, cx, host, started).await
                    }
                    Chunked::Lines => {
                        let started = crate::jsonl::start(&host, open, &load.name).await;
                        load.run(&this, cx, host, started).await
                    }
                };
                if !keep {
                    // Whatever DuckDB was doing for this file has answered
                    // (the loop waits on it), so its tables can go.
                    let _ = engine.query(&crate::chunked::drop_sql(open)).1.keep().await;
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
            url: None,
        };
        cx.notify();
    }

    /// A chunked file's first chunk failed: the engine's stop is the
    /// recovery's to say; a file DuckDB refused (a CSV not UTF-8, a file
    /// that isn't JSON Lines, keys it can't name apart) is the first
    /// screen's refusal, with nothing kept of it; anything else, the
    /// open's failure.
    #[cfg(target_family = "wasm")]
    fn chunked_failed(
        &mut self,
        name: SharedString,
        error: seiza_duckdb::EngineError,
        lines: bool,
        started_at: f64,
        cx: &mut Context<Self>,
    ) {
        if self.failed_by_stop(&error, cx) {
            cx.notify();
            return;
        }
        FILE_MARKS.fail(started_at, cx);
        seiza::perf::set_metric(cx, LOAD_METRIC, "failed");
        let message = error.to_string();
        let (refused, message) = if lines {
            match crate::jsonl::first_failed(&name, &message) {
                crate::jsonl::FirstFailed::Refused(refusal) => (Some(refusal), message),
                crate::jsonl::FirstFailed::Failed(why) => (None, why),
            }
        } else if crate::csv::not_utf8(&message) {
            (Some(crate::files::not_utf8_refusal(&name, false)), message)
        } else if message.starts_with(name.as_ref()) {
            // The load's own: a file cut before its first record ends.
            (Some(message.clone()), message)
        } else {
            (None, message)
        };
        if let Some(refusal) = refused {
            self.forget_kept();
            self.notice = Some(Notice::new(refusal.into(), true, About::File));
            self.load = Load::Idle;
            cx.notify();
            return;
        }
        self.notice = None;
        self.load = Load::Failed {
            name,
            whole: false,
            message: message.into(),
            refused: None,
        };
        cx.notify();
    }

    /// A chunked file's first chunk is a table: show it.
    #[cfg(target_family = "wasm")]
    #[expect(
        clippy::too_many_arguments,
        reason = "the hand-off from the load task to the view"
    )]
    fn chunked_opened<R: ShownReader>(
        &mut self,
        name: SharedString,
        ingest: &crate::chunked::Ingest<crate::chunked::Browser, R>,
        chunk: crate::chunked::Chunk,
        open: u64,
        stop: crate::chunked::Stop,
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
            columns: ingest.columns(),
            credit: None,
        };
        let mut reading = ingest.reader().shown();
        let (kind, read, gone) = match &mut reading {
            // A file opened anew by a correction keeps a column's
            // correction where a column of its name is still there.
            LoadReading::Csv { reading, .. } => {
                let (kept, gone) = reading.corrections.carried(&reading.sniffed);
                reading.corrections = kept.clone();
                self.kept_reads(kept);
                // The corrections alone: every view of the file opens
                // from this one's source.
                let read = reading.corrections.clone().stored();
                (SourceKind::Csv, read, gone)
            }
            LoadReading::Lines { .. } => (SourceKind::Jsonl, None, Vec::new()),
        };
        let view = Controller::of_file(
            SourceView {
                kind,
                name: summary.name.clone(),
                rows: summary.rows,
                read,
            },
            &summary.columns,
        );
        // The first chunk holds more rows than a CSV's sniffer read: a
        // column it widened is text in every row.
        let widened: Vec<crate::read::Widened> = match reading.csv() {
            Some((reading, _)) => {
                let first = reading.columns();
                chunk
                    .widened
                    .iter()
                    .map(|widened| crate::read::Widened {
                        column: widened.column.clone(),
                        was: first
                            .iter()
                            .find(|info| info.name == widened.column)
                            .map(|info| info.data_type.clone())
                            .unwrap_or_default(),
                        rows: 0,
                        why: widened.why,
                    })
                    .collect()
            }
            None => Vec::new(),
        };
        let mut chunks = crate::chunked::Chunks::new(ingest.own_names());
        chunks.take(&chunk);
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        let table = cx.new(|cx| {
            crate::table::new(
                crate::table::Source::Chunks(chunks),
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
        let said = match &reading {
            LoadReading::Csv { opening, .. } => opening.said(),
            LoadReading::Lines { .. } => Vec::new(),
        };
        let mut load = CsvLoad {
            state: IngestState::Loading,
            bytes: ingest.size() as u64,
            read: chunk.bytes_read as u64,
            chunks: 1,
            slowest_ms: chunk.ms,
            started_at,
            finished_at: None,
            widened: widened.clone(),
            reading,
            unzipped: ingest.unzipped(),
            rereading: false,
            halted: false,
            met: ingest.met_end(),
            said: None,
            early: None,
            open,
            stop,
        };
        // A damaged file's one chunk is its last too, and the load's next
        // step says why it stopped.
        if chunk.last && ingest.cut().is_none() {
            load.state = IngestState::Done;
            load.finished_at = Some(seiza::marks::now());
            table.update(cx, |table, _| crate::table::finish(table, chunk.memory));
            self.first_open_ended();
        }
        self.mark_shown = Some(marks);
        self.load = Load::Open {
            summary: Box::new(summary),
            sample: false,
            table,
            view: Box::new(view),
            csv: Some(load),
            views: crate::views::Views::new(viewing::Slot::new(crate::rows::Machine::file(
                self.log.next_id(),
            ))),
        };
        self.start_log();
        // Its kept views come back once it's read to its end.
        self.kept_opened();
        // What the opening says of how the file was read: its entry's
        // lines, then an entry for each column the first chunk widened.
        self.log.opening_says(said);
        for column in gone {
            self.log.note(
                None,
                format!("{column} is read as Tycho finds it"),
                crate::log::Reply::Answer(
                    "The file has no column of that name now, so its correction was dropped."
                        .into(),
                ),
                Origin::Tycho,
                crate::log::now(),
            );
        }
        for widened in &widened {
            self.say_widened(widened);
        }
        // A JSON Lines file's first chunk widens nothing (it is sniffed
        // whole), and one read whole in it has no late column to show.
        self.show_csv_stats(cx);
        cx.notify();
    }

    /// A chunk made a column text: the log says so, in an entry of
    /// Tycho's own with no step and no way back.
    #[cfg(target_family = "wasm")]
    fn say_widened(&mut self, widened: &crate::read::Widened) {
        let (words, why) = widened.said();
        self.say_tycho(words, why);
    }

    /// An entry of Tycho's own in the log, with no step and no way back.
    #[cfg(target_family = "wasm")]
    fn say_tycho(&mut self, words: String, why: String) {
        self.log.note(
            None,
            words,
            crate::log::Reply::Answer(why),
            Origin::Tycho,
            crate::log::now(),
        );
    }

    /// The load task's next step. Not one of a load given up: a file of one
    /// chunk is done as it opens, so nothing stops its task, and another
    /// file, or a read again of this one, may be in its place by the time
    /// its last checkpoint answers.
    #[cfg(target_family = "wasm")]
    fn chunked_progress(&mut self, step: LoadStep, cx: &mut Context<Self>) {
        let LoadStep {
            open,
            next,
            lines,
            unzipped,
            met,
            early,
            held,
        } = step;
        let its_own = matches!(
            &self.load,
            Load::Open { csv: Some(load), .. } if load.open == open && !load.rereading
        );
        if !its_own {
            return;
        }
        // The engine stopped under its read: the recovery's to say, never
        // a read that stopped by itself.
        if let Some(Err(error)) = &next
            && self.failed_by_stop(error, cx)
        {
            return;
        }
        if !matches!(next, Some(Ok(_))) {
            self.first_open_ended();
        }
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
        if let (Some(lines), LoadReading::Lines { reading, .. }) = (lines, &mut load.reading) {
            **reading = lines;
        }
        load.unzipped = unzipped;
        load.met = met;
        let csv = load.reading.csv().is_some();
        let mut said = Vec::new();
        let mut ended = false;
        match next {
            Some(Ok(chunk)) => {
                for widening in &chunk.widened {
                    if let Some(info) = summary
                        .columns
                        .iter_mut()
                        .find(|info| info.name == widening.column)
                    {
                        let was =
                            std::mem::replace(&mut info.data_type, widening.data_type.clone());
                        if csv {
                            let widened = crate::read::Widened {
                                column: widening.column.clone(),
                                was,
                                rows: summary.rows,
                                why: widening.why,
                            };
                            said.push(widened.said());
                            load.widened.push(widened);
                        } else {
                            said.push(crate::jsonl::widened_said(
                                &widening.column,
                                &was,
                                &widening.data_type,
                                summary.rows,
                            ));
                        }
                    }
                }
                // A late column's type widens with the tables' own: given
                // to the table at the load's end, as it is then.
                summary.rows += chunk.rows;
                view.set_rows(summary.rows);
                self.log.set_rows(summary.rows);
                load.read = chunk.bytes_read as u64;
                load.chunks += 1;
                load.slowest_ms = load.slowest_ms.max(chunk.ms);
                table.update(cx, |table, cx| crate::table::grow(table, &chunk, cx));
                // A widening of a column the table shows (never a late
                // one, which it doesn't yet).
                let shown: Vec<&str> = summary
                    .columns
                    .iter()
                    .map(|info| info.name.as_str())
                    .collect();
                if chunk
                    .widened
                    .iter()
                    .any(|widened| shown.contains(&widened.column.as_str()))
                {
                    // The table's columns change, which resets its order:
                    // the controller gives it the view back.
                    view.retype(&summary.columns);
                    let calls = view.calls();
                    table.update(cx, |table, cx| crate::table::retyped(table, calls, cx));
                }
            }
            None => {
                load.state = IngestState::Done;
                // A file of one chunk is done when it opens.
                load.finished_at.get_or_insert_with(seiza::marks::now);
                ended = true;
            }
            Some(Err(error)) => {
                load.state = IngestState::Stopped(error.to_string().into());
                load.early = early;
                ended = true;
            }
        }
        let mut late_said = None;
        if ended {
            table.update(cx, |table, _| crate::table::finish(table, held));
            // Its late columns, given to the table once, last, empty in
            // the rows before them, as their tables hold them now
            // (`docs/DECISIONS.md`, "Scope", 2026-12-20, "A key that first
            // appears after the first rows becomes a column…").
            let columns = load
                .reading
                .lines()
                .map(crate::jsonl::Reading::late_columns);
            late_said = load
                .reading
                .lines()
                .and_then(crate::jsonl::Reading::late_said);
            if let Some(columns) = columns.filter(|columns| !columns.is_empty()) {
                summary.columns.extend(columns);
                view.append(&summary.columns);
                let calls = view.calls();
                let rows = summary.rows;
                table.update(cx, |table, cx| {
                    crate::table::retyped(table, calls, cx);
                    // The pages it holds were read without them: read
                    // again, those in view at once.
                    table.invalidate_rows(0..rows, cx);
                });
            }
        }
        for (words, why) in said {
            self.say_tycho(words, why);
        }
        let late_said = late_said.map(|(notice, head, reply)| {
            self.say_tycho(head, reply);
            notice
        });
        // One notice for all that's said as it ends, how it ended first.
        if ended {
            self.say_end();
        }
        if let Some(late) = late_said {
            self.say_beside(Notice::new(late.into(), false, About::File).ending());
        }
        // Read to its end, or stopped: its kept views can be made.
        if ended {
            self.kept_ready_soon(cx);
        }
        self.show_csv_stats(cx);
        // A whole column's count grows with each chunk, and the load's end
        // reads the figures.
        self.readout_selected(cx);
        cx.notify();
    }

    /// The load's end in the log, where it says something and hasn't yet
    /// ([`CsvLoad::end`]): the notice's text, for the caller to show.
    #[cfg(target_family = "wasm")]
    fn log_end(&mut self) -> Option<SharedString> {
        let Load::Open {
            summary,
            csv: Some(load),
            ..
        } = &mut self.load
        else {
            return None;
        };
        // A read the visitor stopped says nothing of the file's end.
        if load.halted {
            return None;
        }
        let end = load.end(summary.rows);
        let before = std::mem::replace(&mut load.said, end.as_ref().map(|(met, _)| met.clone()));
        let (met, said) = end?;
        if before == Some(met) {
            return None;
        }
        self.say_tycho(said.head, said.reply);
        Some(said.notice.into())
    }

    /// The overlay's load stats: progress and throughput while loading,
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
                crate::remote::mb(load.bytes),
                (finished - load.started_at) / 1000.0,
                load.throughput(finished)
            ),
            _ => load.describe(now),
        };
        seiza::perf::set_metric(cx, LOAD_METRIC, progress);
        seiza::perf::set_metric(
            cx,
            CHUNKS_METRIC,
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
    /// frame is presented, and records start → shown, as long as the
    /// file's table is still the one shown (a file opened meanwhile has
    /// steps of its own).
    #[cfg(target_family = "wasm")]
    fn mark_summary_shown(&mut self, cx: &mut Context<Self>) {
        let Load::Open { table, .. } = &self.load else {
            return;
        };
        let Some(marks) = self.mark_shown.take() else {
            return;
        };
        let table = table.clone();
        // Queued now, inside the render; resolves after the present.
        let shown = seiza::mark_after_current_task(marks.shown);
        let started_at = self.opened_at;
        cx.spawn(async move |this, cx| {
            // No mark, no time: "—" rather than a guess.
            let step = match shown.await {
                Some(shown) => seiza::LoadStep::done(started_at, shown),
                None => seiza::LoadStep::skipped(started_at),
            };
            let _ = this.update(cx, |this, cx| {
                if matches!(&this.load, Load::Open { table: now, .. } if *now == table) {
                    seiza::perf::set_load_step(cx, OPEN_STEPS, marks.schema_step, step);
                }
            });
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
        // The table is held weakly: the listeners live in its own delegate.
        let weak = cx.entity().downgrade();
        let asker = weak.clone();
        let copies = self.copies.clone();
        let builder = weak.clone();
        let held = weak.clone();
        let built_table = table.downgrade();
        let pressed_table = table.downgrade();
        table.update(cx, |table, _| {
            // A job's copy is built off the table, the rows kept; its
            // view's rows land it once it's in.
            table.delegate_mut().on_built(move |job, result, cx| {
                let Some(table) = built_table.upgrade() else {
                    return;
                };
                let _ = builder.update(cx, |this, cx| this.copy_built(&table, job, result, cx));
            });
            // An arrow's press is an event for its view's rows, as is
            // the table's own clear of a sort it refused.
            table.delegate_mut().on_arrow(move |sort, pressed, cx| {
                let Some(table) = pressed_table.upgrade() else {
                    return;
                };
                let _ = weak.update(cx, |this, cx| this.arrow_pressed(&table, sort, pressed, cx));
            });
            // A remote file's filtered page held for the press, or let go:
            // the ask in the table's place is drawn again.
            table.delegate_mut().on_asking(move |cx| {
                let _ = held.update(cx, |_, cx| cx.notify());
            });
            let view = table.delegate_mut().view_mut();
            // A sort another view's copy holds already is read from it
            // (its source's SQL names the file's open, so views of two
            // files never meet).
            view.share_copies(copies);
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
            #[cfg(target_family = "wasm")]
            this.footing_event(&table, event, current, cx);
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
                ) {
                    this.table_changed(&table, event, cx);
                    // A column hidden, shown, or moved changes the cells a
                    // range covers, held by place.
                    #[cfg(target_family = "wasm")]
                    if matches!(
                        event,
                        TallTableEvent::ColumnsMoved { .. } | TallTableEvent::ColumnsHidden(_)
                    ) {
                        this.readout_selected(cx);
                    }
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
                    let view = this.view_of(&table);
                    this.rows_notice(format!("Couldn't sort: {}.", refused.message.trim_end_matches('.')), view);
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
                                // The file's first rows are drawn: its kept
                                // views come back after them, so the opening
                                // is said and marked as any file's is.
                                this.kept_ready_soon(cx);
                            }
                        });
                    })
                    .detach();
                }
                TallTableEvent::ReadFailed if current => this.read_failed(cx),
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
                let active = active_of(*selection, table.read(cx).order());
                if active != self.active {
                    self.active = active;
                    cx.notify();
                }
                self.readout_selected(cx);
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
        let (value, cut) = row
            .and_then(|row| self.cell_text(row, column, crate::row::PRESS_CHARS, cx))
            .unwrap_or_default();
        crate::frame::press(&crate::frame::Press {
            kind,
            rows: self.rows_name(cx).unwrap_or_default(),
            column: crate::frame::ColumnFacts::of(view, column),
            row,
            value,
            cut,
            at,
        });
    }

    /// Cell `row`, `column` (its index)'s exact text, cut at `most`
    /// characters (none for NULL), and whether the page cut it
    /// ([`crate::row::field_text`]), if the table holds its page.
    #[cfg(target_family = "wasm")]
    fn cell_text(
        &self,
        row: u64,
        column: usize,
        most: usize,
        cx: &App,
    ) -> Option<(Option<String>, bool)> {
        let Load::Open { table, view, .. } = &self.load else {
            return None;
        };
        let info = view.columns().get(column)?;
        let (page, at) = table.read(cx).delegate().loaded(row)?;
        let value = seiza_tall_table::TallTablePage::value(&*page, at, column);
        let (text, _, cut) = crate::row::field_text(info, value, most);
        Some((text, cut))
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
        use seiza_tall_table::TallTableCopy;
        match copy {
            TallTableCopy::Started { id, columns, .. } => {
                self.copy_cut = None;
                if let Load::Open { view, .. } = &self.load {
                    let order = table.read(cx).order();
                    let nested: Vec<bool> = columns
                        .clone()
                        .filter_map(|place| order.get(place).copied())
                        .filter(|&index| !view.is_hidden(index))
                        .map(|index| {
                            view.columns()
                                .get(index)
                                .is_some_and(|info| crate::nested::nested(&info.data_type))
                        })
                        .collect();
                    if nested.contains(&true) {
                        self.copy_cut = Some(CopyCut {
                            id: *id,
                            nested,
                            cut: false,
                        });
                    }
                }
            }
            TallTableCopy::Text { id, text, .. } => {
                if let Some(copy) = self.copy_cut.as_mut().filter(|copy| copy.id == *id)
                    && !copy.cut
                {
                    copy.cut = crate::row::copy_holds_cut(text, &copy.nested);
                }
            }
            _ => {}
        }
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
            // Written with a value the page cut: said, as decided.
            Outcome::Written { id, .. }
                if self
                    .copy_cut
                    .take()
                    .is_some_and(|copy| copy.id == id && copy.cut) =>
            {
                Some((crate::nested::COPY_CUT.into(), false))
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

    /// The name of the rows a row's number counts now: the shown table,
    /// and how many times its rows were replaced ([`crate::table::Rows::replaced`]).
    /// A number the page holds from a press, or from a row it read, comes
    /// back with the name it was given under ([`crate::frame::Press`],
    /// [`crate::row::RowValues`]), and a call naming other rows than these
    /// is refused: a sort that lands between a menu's press and its item
    /// would put another row at its number. None with no file open.
    #[cfg(target_family = "wasm")]
    pub(crate) fn rows_name(&self, cx: &App) -> Option<String> {
        let Load::Open { table, .. } = &self.load else {
            return None;
        };
        Some(format!(
            "{}.{}",
            table.entity_id().as_u64(),
            table.read(cx).delegate().replaced()
        ))
    }

    /// Whether `rows` names the rows shown now ([`Self::rows_name`]).
    #[cfg(target_family = "wasm")]
    pub(crate) fn rows_are(&self, rows: &str, cx: &App) -> bool {
        self.rows_name(cx).is_some_and(|name| name == rows)
    }

    /// A menu's item pressed on rows that changed since its press: nothing
    /// done, and said in the notice, as a click's refusal is.
    #[cfg(target_family = "wasm")]
    fn rows_moved(&mut self, cx: &mut Context<Self>) {
        self.notice = Some(Notice::new(ROWS_MOVED.into(), false, About::Click));
        cx.notify();
    }

    /// "Keep rows with this value" or "Leave out rows with this value"
    /// (`keep`), on row `row`'s value of column `column` (its index), the
    /// row named under `rows`: answered with the filter's command, `=` or
    /// `!=` its whole value, a NULL's `is null` or `not null`
    /// (`crate::command::filter_line`), which the page's call runs as a
    /// click's. None, with the notice, where the rows changed since the
    /// press, before or during the read; none too where the read fails.
    #[cfg(target_family = "wasm")]
    pub(crate) fn keep_value(
        &mut self,
        rows: String,
        row: u64,
        column: usize,
        keep: bool,
        answer: futures::channel::oneshot::Sender<Option<String>>,
        cx: &mut Context<Self>,
    ) {
        if !self.rows_are(&rows, cx) {
            self.rows_moved(cx);
            let _ = answer.send(None);
            return;
        }
        let (values, read) = futures::channel::oneshot::channel();
        self.row_values(row, usize::MAX, values, cx);
        cx.spawn(async move |this, cx| {
            let values = read.await.ok().flatten();
            let line = this
                .update(cx, |this, cx| {
                    let Load::Open { view, .. } = &this.load else {
                        return None;
                    };
                    let Some(values) = values.filter(|values| values.rows == rows) else {
                        if !this.rows_are(&rows, cx) {
                            this.rows_moved(cx);
                        }
                        return None;
                    };
                    let field = values.fields.iter().find(|field| field.index == column)?;
                    if field.cut {
                        this.notice = Some(Notice::new(
                            crate::nested::KEEP_CUT.into(),
                            false,
                            About::Click,
                        ));
                        cx.notify();
                        return None;
                    }
                    let columns = view.columns();
                    match &field.value {
                        None => crate::command::filter_line(
                            columns,
                            column,
                            if keep { "is null" } else { "not null" },
                            &[],
                        ),
                        Some(value) => crate::command::filter_line(
                            columns,
                            column,
                            if keep { "=" } else { "!=" },
                            std::slice::from_ref(value),
                        ),
                    }
                })
                .ok()
                .flatten();
            let _ = answer.send(line);
        })
        .detach();
    }

    /// Row `row`'s values, each cut at `most` characters, answered on
    /// `answer`: from the page the table holds, else read alone (Tycho's
    /// rule 3). None with no file open, past the rows, or when the read
    /// fails; and where the table's rows were replaced before the read
    /// answered: a press on a row meant that one, never another's values
    /// (the Row tab follows the number: [`Self::show_row`]).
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
        let name = self.rows_name(cx).unwrap_or_default();
        if let Some((page, at)) = rows.loaded(row) {
            let values = crate::row::RowValues {
                rows: name,
                ..crate::row::read(view, &*page, at, row, most)
            };
            // A read held before it is no longer wanted.
            table.update(cx, |table, cx| table.delegate_mut().let_go_read(cx));
            let _ = answer.send(Some(values));
            return;
        }
        // Asked of the ledger as the table's pages are.
        let replaced = rows.replaced();
        let read = table.update(cx, |table, cx| table.delegate_mut().read(row..row + 1, cx));
        let table = table.clone();
        cx.spawn(async move |this, cx| {
            let page = read.await;
            let _ = this.update(cx, |this, cx| {
                let Load::Open {
                    table: shown, view, ..
                } = &this.load
                else {
                    let _ = answer.send(None);
                    return;
                };
                // Another table now (a view switched, a file opened): its
                // row isn't this one's.
                if *shown != table {
                    let _ = answer.send(None);
                    return;
                }
                // Rows replaced meanwhile (a sort, a filter, a view's rows
                // made again) put another row at its number.
                if shown.read(cx).delegate().replaced() != replaced {
                    return drop(answer.send(None));
                }
                let values = match page {
                    Ok(page) if page.num_rows() == 1 => Some(crate::row::RowValues {
                        rows: name,
                        ..crate::row::read(view, &page, 0, row, most)
                    }),
                    _ => None,
                };
                let _ = answer.send(values);
            });
        })
        .detach();
    }

    /// The open file's own columns (All rows' view's, shown or parked):
    /// what says a grouping's column is a zoned timestamp, and what a
    /// column's number names.
    fn file_columns(&self) -> Option<&[seiza_duckdb::sql::ColumnInfo]> {
        Some(self.file_view()?.columns())
    }

    /// All rows' controller, shown or parked: the file's columns, and its
    /// rows (so far, while a CSV loads).
    fn file_view(&self) -> Option<&Controller> {
        let Load::Open { views, view, .. } = &self.load else {
            return None;
        };
        if views.current() == crate::views::ALL_ROWS {
            return Some(view);
        }
        let parked = views.get(crate::views::ALL_ROWS)?.payload.parked.as_ref()?;
        Some(&parked.view)
    }

    /// The shown view's rows, as the toolbar counts them: the rows on
    /// screen, or, their index built and only their sort's copy to come,
    /// the count known before they are; none while they're counted.
    fn shown_count(&self, cx: &App) -> Option<u64> {
        let Load::Open { table, .. } = &self.load else {
            return None;
        };
        self.views()
            .map(|views| &views.shown().payload.machine)
            .and_then(crate::rows::Machine::counted)
            .unwrap_or_else(|| {
                table
                    .read(cx)
                    .delegate()
                    .view()
                    .filtered()
                    .then(|| table.read(cx).rows())
            })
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
        // The file's columns say whether the spread's is a zoned timestamp.
        #[cfg(target_family = "wasm")]
        if let Some(file) = self.file_columns() {
            grouped.across = grouping.across_chip(file);
        }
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
            && let [filter] = view.filters().drawn()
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
    /// menu's), pressed on `column`: the `rows` command and its words, a
    /// pivot's spread cell its own (`crate::group::CellRows`); none in a
    /// view of rows, or past its rows.
    #[cfg(target_family = "wasm")]
    pub(crate) fn group_rows(
        &mut self,
        rows: String,
        row: u64,
        column: usize,
        answer: futures::channel::oneshot::Sender<Option<crate::group::CellRows>>,
        cx: &mut Context<Self>,
    ) {
        if !self.rows_are(&rows, cx) {
            let _ = answer.send(None);
            return;
        }
        let grouping = match &self.load {
            Load::Open { view, .. } => match view.of() {
                Some(crate::view::Of::Grouping(grouping)) => Some(grouping.clone()),
                _ => None,
            },
            _ => None,
        };
        let Some(grouping) = grouping else {
            let _ = answer.send(None);
            return;
        };
        let across = self
            .file_columns()
            .and_then(|file| grouping.across_name(file));
        let (values, read) = futures::channel::oneshot::channel();
        self.row_values(row, usize::MAX, values, cx);
        cx.spawn(async move |this, cx| {
            let mut rows = read
                .await
                .ok()
                .flatten()
                .filter(|values| values.rows == rows)
                .and_then(|values| {
                    crate::group::CellRows::of(&values, &grouping, Some(column), across.as_deref())
                });
            if let Some(rows) = &mut rows {
                let _ = this.update(cx, |this, cx| this.say_opens(rows, cx));
            }
            let _ = answer.send(rows);
        })
        .detach();
    }

    /// A page read of the open Parquet file failed: whether one was refused
    /// under the file's present name is told to the machine, which lets a
    /// file be whose own bytes are bad, then the file is registered again
    /// as it says.
    #[cfg(target_family = "wasm")]
    fn read_failed(&mut self, cx: &mut Context<Self>) {
        // The counter hears every query's: a build's, a profile's, find's.
        let refused = self
            .read_counter
            .as_ref()
            .is_some_and(crate::sources::ReadCounter::refused)
            || self
                .file_tables(cx)
                .iter()
                .any(|table| table.read(cx).delegate().view().refused());
        self.again.read_failed(refused, seiza::marks::now());
        self.register_again(cx);
    }

    /// The open Parquet file has failed reads: registers the file
    /// again under a new SQL name, then has the table read from it. After a
    /// failed HTTP range read, DuckDB-Wasm reads those bytes wrong under
    /// that name for good (in one of Thrift's three words for bytes it can't
    /// parse, "TProtocolException" among them: `EngineError::is_misread`),
    /// network or not, even registered again under it; a new name starts clean,
    /// at the cost of parsing the footer again. If registering fails too
    /// (still offline), the rows keep their error, and it tries again as
    /// its machine says (`crate::register_again`: its window, then "Try
    /// now" alone after `MOST_TRIES` in a row).
    ///
    /// A remote file's registration is answered as decided
    /// (`docs/DECISIONS.md`, "Scope", 2026-12-10, "When a remote file's
    /// host stops answering…"): a host that doesn't answer is said in the
    /// notice with "Try now" and tried again; a 401, 403, 404, or 410 is
    /// said and never tried again; one that answers has its size and
    /// `Last-Modified` held against its open's, so a file changed on its
    /// host closes (the recovery's `Changed`) and one whose host gives no
    /// date is read as it is, and said.
    #[cfg(target_family = "wasm")]
    fn register_again(&mut self, cx: &mut Context<Self>) {
        let failed = self.again_failed(cx);
        let next = self.again.due(seiza::marks::now(), failed);
        self.again_do(next, cx);
    }

    /// Whether a read of the open URL's file was refused under its present
    /// name, whichever query asked it.
    #[cfg(target_family = "wasm")]
    fn url_refused(&self) -> bool {
        self.remote.is_some()
            && self
                .read_counter
                .as_ref()
                .is_some_and(crate::sources::ReadCounter::refused)
    }

    /// A step's read of a URL's file refused (a filter's, a profile's, an
    /// export's), with no page failed after it: DuckDB reads those bytes
    /// wrong under that name from then on, so the step asked again would
    /// fail with the host never asked. The file is registered again as for
    /// a page's. Looked for as the page is drawn, which every step's end
    /// asks for.
    #[cfg(target_family = "wasm")]
    fn hear_refused(&mut self, cx: &mut Context<Self>) {
        if self.again.state() == crate::register_again::State::Idle && self.url_refused() {
            self.again.read_failed(true, seiza::marks::now());
            self.register_again(cx);
        }
    }

    /// Whether a try may be due: the engine runs, and a read of a URL's
    /// file was refused, or a table of the file's rows (shown or parked)
    /// has failed reads. A timer or a failed registration can come back after
    /// another file opened, or after a success fixed it; with nothing
    /// failed, the host's silence said till now is over.
    #[cfg(target_family = "wasm")]
    fn again_failed(&mut self, cx: &mut Context<Self>) -> bool {
        let engine_up = !cx
            .try_global::<EngineStatus>()
            .is_some_and(EngineStatus::is_down)
            && !cx.global::<seiza_duckdb::Engine>().is_down()
            && !self.recovering.mending();
        let failed = self
            .file_tables(cx)
            .iter()
            .any(|table| table.read(cx).has_failed_reads())
            || self.url_refused();
        if engine_up && !failed {
            self.clear_notice_about(&[About::Unanswered]);
        }
        engine_up && failed && self.parquet_source.is_some()
    }

    /// Carries out what registering again's machine answered.
    #[cfg(target_family = "wasm")]
    fn again_do(&mut self, next: crate::register_again::Do, cx: &mut Context<Self>) {
        use crate::register_again::Do;
        match next {
            Do::Nothing => {
                if !matches!(
                    self.again.state(),
                    crate::register_again::State::Waiting { at: Some(_) }
                ) {
                    self.again_wake = None;
                }
            }
            // Rows in view don't retry on their own: come back then.
            Do::WakeAt(at) => {
                if self.again_wake.is_none() {
                    let wait = (at - seiza::marks::now()).max(0.0);
                    self.again_wake = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(wait as u64))
                            .await;
                        let _ = this.update(cx, |this, cx| {
                            this.again_wake = None;
                            this.register_again(cx);
                        });
                    }));
                }
            }
            Do::Register { name, epoch } => {
                self.again_wake = None;
                self.send_again(name, epoch, cx);
            }
            // "Try now" is the way on: owed unless its notice is up.
            Do::Spent => {
                self.again_wake = None;
                if self
                    .notice
                    .as_ref()
                    .is_none_or(|notice| notice.about != About::Unanswered)
                {
                    self.again_owed = true;
                    cx.notify();
                }
            }
        }
    }

    /// Says the notice "Try now" is owed in, once the line is free: a
    /// notice waiting on the visitor holds it till then.
    #[cfg(target_family = "wasm")]
    fn say_owed(&mut self) {
        if !self.again_owed {
            return;
        }
        let Some(host) = self.remote.as_ref().map(|remote| remote.address.host()) else {
            self.again_owed = false;
            return;
        };
        self.again_owed = !self.say_host(
            crate::remote::stopped_trying(&host),
            false,
            About::Unanswered,
        );
    }

    /// Registers the open file again as `-r<number>`, its answer heard
    /// under `epoch`.
    #[cfg(target_family = "wasm")]
    fn send_again(&mut self, number: u32, epoch: u32, cx: &mut Context<Self>) {
        let Some((name, source)) = self.parquet_source.clone() else {
            return;
        };
        // "Try now" is drawn waiting till it lands.
        cx.notify();
        let name = format!("{}-r{number}.parquet", name.trim_end_matches(".parquet"));
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        let url = matches!(
            source,
            crate::sources::FileSource::Url(_) | crate::sources::FileSource::Remote(_)
        );
        cx.spawn(async move |this, cx| {
            let registered = crate::sources::register_file(&engine, &name, source).await;
            let _ = this.update(cx, |this, cx| {
                let now = seiza::marks::now();
                if !this.again.answered(epoch, registered.is_ok(), now) {
                    // Landed after the file was replaced, or opened again
                    // after a stop: nothing of it is this registration's,
                    // and a URL's name is dropped now.
                    if url && registered.is_ok() {
                        drop(cx.global::<seiza_duckdb::Engine>().drop_file(&name));
                    }
                    return;
                }
                let info = match registered {
                    Ok(info) => info,
                    Err(error) => {
                        // A stop is the recovery's.
                        let stopped = match error.engine() {
                            Some(error) => this.failed_by_stop(error, cx),
                            // A host's refusal heard with DuckDB down.
                            None => this.engine_went_down(cx),
                        };
                        if stopped {
                            return;
                        }
                        this.host_unanswered(&error, cx);
                        // Still offline, say: try again once the window
                        // passes, or at "Try now" once the tries are spent.
                        this.register_again(cx);
                        return;
                    }
                };
                if this.host_answered(&info, cx) {
                    return;
                }
                if let (Some(before), Some(counter)) = (&this.read_counter, info.bytes_read) {
                    this.read_counter = Some(counter.continuing(before));
                }
                // The failures that scheduled it are being retried now, in
                // every view of the file's rows.
                this.again_wake = None;
                for table in this.file_tables(cx) {
                    table.update(cx, |table, cx| {
                        crate::table::read_from(table, name.clone(), cx)
                    });
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The tables of every view that read the open Parquet file's rows,
    /// shown or parked (a grouping's stored table reads none).
    #[cfg(target_family = "wasm")]
    fn file_tables(&self, cx: &App) -> Vec<Entity<RowTable>> {
        self.tables()
            .into_iter()
            .filter(|table| {
                matches!(
                    table.read(cx).delegate().view().query(),
                    crate::table::Source::Parquet(_)
                )
            })
            .collect()
    }

    /// Says a remote file's host's answer in the notice, unless one waits
    /// on the visitor there (an export's question, a fetch's ask, the
    /// recovery's; one that says nothing can be kept stays up until DuckDB
    /// is started again, and is said again by the next build refused, so it
    /// gives way): returns whether it was said. "Stopped answering" said
    /// again keeps its number, so one dismissed stays so.
    #[cfg(target_family = "wasm")]
    fn say_host(&mut self, text: String, error: bool, about: About) -> bool {
        match &mut self.notice {
            Some(notice)
                if matches!(
                    notice.about,
                    About::StopExport | About::Fetch | About::Down | About::Recovered
                ) =>
            {
                false
            }
            Some(notice) if notice.about == About::Unanswered && about == About::Unanswered => {
                notice.text = text.into();
                true
            }
            _ => {
                self.notice = Some(Notice::new(text.into(), error, about));
                true
            }
        }
    }

    /// A remote file's registration again failed: a status trying again
    /// won't change is said and ends the tries (kept on while something
    /// else holds the notice, so it's said at a later try); anything else
    /// says the host stopped answering, with the next try's wait and "Try
    /// now".
    #[cfg(target_family = "wasm")]
    fn host_unanswered(&mut self, error: &crate::sources::Unregistered, cx: &mut Context<Self>) {
        let Some(host) = self.remote.as_ref().map(|remote| remote.address.host()) else {
            return;
        };
        let why = match error {
            crate::sources::Unregistered::Host(why) => Some(why),
            crate::sources::Unregistered::Engine(_) => None,
        };
        match why.and_then(|why| crate::remote::gone(why, &host)) {
            Some(said) => {
                if self.say_host(said, true, About::Host) {
                    self.again.gone();
                    self.again_wake = None;
                }
            }
            None => {
                let said = match self.again.next_wait_ms() {
                    Some(wait) => {
                        crate::remote::tried_again(why, &host, (wait / 1000.0).round() as u32)
                    }
                    None => crate::remote::stopped_trying(&host),
                };
                let shown = self.say_host(said, false, About::Unanswered);
                // Spent: no later try says it, so it's owed till shown.
                self.again_owed = self.again.spent() && !shown;
            }
        }
        cx.notify();
    }

    /// A remote file registered again: its size and `Last-Modified` held
    /// against its open's. A changed file closes, and nothing reads it
    /// (true); one whose host gives no date is read as it is, and said;
    /// the host's silence, said till now, is over.
    #[cfg(target_family = "wasm")]
    fn host_answered(&mut self, info: &crate::sources::FileInfo, cx: &mut Context<Self>) -> bool {
        use crate::remote::Since;
        let Some(remote) = &self.remote else {
            return false;
        };
        let (Some((size, date)), Some(now)) = (&remote.facts, info.size) else {
            return false;
        };
        let now_date = info
            .remote
            .as_ref()
            .and_then(|facts| facts.modified.as_deref());
        let said = (remote.address.host(), remote.address.name());
        match crate::remote::since((*size, date.as_deref()), (now, now_date)) {
            Since::Changed => {
                // Its name is the last `-r<n>`, which the close drops.
                self.recover(crate::recovery::Event::Changed, cx);
                return true;
            }
            Since::Unchecked => {
                self.say_host(
                    crate::remote::unchecked(&said.0, &said.1),
                    false,
                    About::Host,
                );
            }
            Since::Same => self.clear_notice_about(&[About::Unanswered]),
        }
        false
    }

    /// "Try now", the notice's press while a remote file's host isn't
    /// answering: registered again at once, its wait passed over. Nothing
    /// while a try is out, whose wait stands.
    #[cfg(target_family = "wasm")]
    pub(crate) fn try_now(&mut self, cx: &mut Context<Self>) {
        let failed = self.again_failed(cx);
        let next = self.again.try_now(seiza::marks::now(), failed);
        self.again_do(next, cx);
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
                        .map(crate::sources::ReadCounter::get),
                },
                summary.bytes,
                Some(table.clone()),
            ),
            _ => (None, None, None),
        };
        // Bytes transferred, not distinct bytes: DuckDB reads a range again
        // once its readahead buffer has moved on, so past the file's size
        // a share would be meaningless.
        use crate::remote::mb;
        let read = match (read, size) {
            (Some(read), Some(size)) if read > size => {
                format!("{} transferred · file {}", mb(read), mb(size))
            }
            (Some(read), Some(size)) if size > 0 => format!(
                "{} of {} ({:.1}%)",
                mb(read),
                mb(size),
                read as f64 * 100.0 / size as f64
            ),
            (Some(read), _) => mb(read),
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
            #[cfg(target_family = "wasm")]
            recovery: self.recovering.state_name(),
            #[cfg(not(target_family = "wasm"))]
            recovery: "running",
        });
    }

    /// The workbench's one line in the frame: what's loading, or what
    /// failed. The engine's own state is the status bar's
    /// ([`EngineView`]); this adds what it means for the file.
    fn message(&self, cx: &App) -> Option<Line> {
        let engine = cx.try_global::<EngineStatus>().cloned().unwrap_or_default();
        let line = |text: String, error: bool| Some(Line { text, error });
        // The file that closed with the engine, until another is chosen;
        // and while its recovery is offered or under way, nothing here:
        // the shown view's haze says it (`recovery_view`).
        #[cfg(target_family = "wasm")]
        {
            if !matches!(engine, EngineStatus::Failed(_))
                && matches!(self.load, Load::Idle)
                && let Some(closed) = self.closed_line()
            {
                return Some(closed);
            }
            if self.recovering.mending() && matches!(self.load, Load::Open { .. }) {
                return None;
            }
        }
        match (&engine, &self.load, &self.notice) {
            (EngineStatus::Failed(message), _, _) if crate::frame::unable(message) => {
                line(format!("{message}. A newer browser can."), true)
            }
            (EngineStatus::Failed(message), _, _) => line(
                // WebKit's import error ends in a period of its own.
                format!(
                    "The engine didn't load: {}. Retry loads it again.",
                    message.trim_end_matches('.')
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
            // A file from a URL: its host is asked for every byte of the
            // open, the footer's too, so the whole open waits for it.
            #[cfg(target_family = "wasm")]
            (_, Load::Opening { .. }, _) if self.remote.is_some() => line(
                crate::remote::waiting(
                    &self
                        .remote
                        .as_ref()
                        .map(|remote| remote.address.host())
                        .unwrap_or_default(),
                ),
                false,
            ),
            (_, Load::Opening { name, .. }, _) => {
                line(format!("Reading {}…", crate::command::said(name)), false)
            }
            (_, Load::Open { .. }, _) if self.counting_now() => line("Filtering…".into(), false),
            (_, Load::Open { table, view, .. }, _) if table.read(cx).delegate().sorting() => {
                let name = view
                    .sort()
                    .map(|(index, _)| view.columns()[index].name.clone())
                    .unwrap_or_default();
                line(
                    format!("Sorting by {}…", crate::command::said(&name)),
                    false,
                )
            }
            // With a file open a notice is the page's own, over the
            // table's foot (`Workbench::notice_view`).
            (_, Load::Open { .. }, _) => None,
            (_, _, Some(notice)) => line(notice.text.to_string(), notice.error),
            (
                _,
                Load::Failed {
                    refused: Some(refused),
                    ..
                },
                _,
            ) if refused.detail.is_empty() => line(refused.title.clone(), true),
            (
                _,
                Load::Failed {
                    refused: Some(refused),
                    ..
                },
                _,
            ) => line(format!("{}. {}", refused.title, refused.detail), true),
            (
                _,
                Load::Failed {
                    message,
                    whole: true,
                    ..
                },
                _,
            ) => line(message.to_string(), true),
            (_, Load::Failed { name, message, .. }, _) => {
                line(format!("Couldn't open {name}: {message}"), true)
            }
            (EngineStatus::Loading | EngineStatus::Ready { .. }, _, _) => None,
        }
    }

    /// The page's counts of its connections (`App.page_counts`, at most
    /// once a frame), kept for the Connections section.
    #[cfg(target_family = "wasm")]
    pub(crate) fn take_counts(&mut self, counts: crate::trust::Counts, cx: &mut Context<Self>) {
        let was = self.trust.duckdb_in();
        self.trust.take(counts);
        // DuckDB's wasm is in, or another's download began.
        if was != self.trust.duckdb_in() {
            self.start_spoke(cx);
        }
        cx.notify();
    }

    /// The Connections section, written from the page's counts and what
    /// the workbench knows: the page's state, DuckDB's, and the open
    /// file's reads (a file from the device read from the disk, never the
    /// sample, which came over the network; a file from the web as the
    /// ledger counts it).
    fn trust_view(
        &self,
        engine: &EngineStatus,
        file: Option<&FileView>,
        cx: &App,
    ) -> crate::trust::TrustView {
        let sample = cx
            .try_global::<crate::dataset::sample::Url>()
            .map(|url| url.0.to_string())
            .unwrap_or_default();
        // The sample's address on the page's origin, as the page counts it.
        let sample_path = match sample.find("://") {
            Some(at) => sample[at + 3..]
                .find('/')
                .map_or(String::new(), |slash| sample[at + 3 + slash..].to_owned()),
            None => sample,
        };
        let read = match &self.load {
            Load::Open {
                csv: Some(load), ..
            } => Some(load.read),
            #[cfg(target_family = "wasm")]
            Load::Open { .. } => Some(
                self.read_counter
                    .as_ref()
                    .map_or(0, crate::sources::ReadCounter::get),
            ),
            _ => None,
        };
        let remote_figure = file.and_then(|file| file.remote.as_ref()).map(|remote| {
            (
                remote.host.as_str(),
                crate::remote::read_of(remote.read, remote.size),
            )
        });
        let device = match (file, read) {
            (Some(file), Some(read)) if !file.sample && file.remote.is_none() => {
                Some((file.name.as_str(), read))
            }
            _ => None,
        };
        #[cfg(target_family = "wasm")]
        let stored = self.kept_stored();
        #[cfg(not(target_family = "wasm"))]
        let stored: (Vec<crate::trust::KeptViews>, Option<usize>, usize) = Default::default();
        self.trust.view(crate::trust::Context {
            remote: crate::remote::served_remote(),
            engine_ready: matches!(engine, EngineStatus::Ready { .. }),
            sample_path: &sample_path,
            device,
            remote_read: remote_figure
                .as_ref()
                .map(|(host, figure)| (*host, figure.as_str())),
            stored: crate::trust::Stored {
                files: &stored.0,
                settings: stored.1,
                newer: stored.2,
            },
        })
    }

    /// The notice over the table's foot: what was refused, or said of a
    /// step, while a file is open (with none, it's the first screen's
    /// line, [`Workbench::message`]). Apart from the line of progress, and
    /// numbered, so the same refusal said again shows again
    /// (`docs/DECISIONS.md`, "Scope", 2026-11-29).
    fn notice_view(&self) -> Option<crate::frame::NoticeView> {
        #[cfg(target_family = "wasm")]
        if let (Load::Open { .. }, Some(probing)) = (&self.load, &self.probing) {
            return Some(probing.notice.view());
        }
        match (&self.load, &self.notice) {
            (Load::Open { .. }, Some(notice)) => {
                #[cfg_attr(
                    not(target_family = "wasm"),
                    expect(unused_mut, reason = "only the web build tries again")
                )]
                let mut view = notice.view();
                // "Try now" waits while a try is out: a press then would
                // do nothing. The words say so, not the next try's wait.
                #[cfg(target_family = "wasm")]
                if view.try_now && self.again.is_out() {
                    view.trying = true;
                    view.text = crate::remote::trying_now(&view.text);
                }
                Some(view)
            }
            _ => None,
        }
    }

    /// The shown view's filters' index is being built: its count isn't
    /// known yet (one built, waiting for its sort's copy of its rows, is
    /// counted).
    fn counting_now(&self) -> bool {
        self.views().is_some_and(|views| {
            views.shown().payload.machine.building_stage() == crate::rows::Stage::Index
        })
    }

    /// The file opening in another's place, by its name, while nothing of
    /// the open is asked of the visitor ([`FrameView::coming`]).
    fn coming(&self, engine: &EngineStatus) -> Option<String> {
        let Load::Opening { name, sample, .. } = &self.load else {
            return None;
        };
        // The sample's download is held under words, not its file's name.
        let name = if *sample {
            crate::dataset::sample::NAME
        } else {
            name
        };
        #[cfg(target_family = "wasm")]
        let asked = self.ask.is_some() || self.footer_view().is_some();
        #[cfg(not(target_family = "wasm"))]
        let asked = self.ask.is_some();
        let down = matches!(engine, EngineStatus::Failed(_) | EngineStatus::Stopped(_));
        (self.over && !asked && !down).then(|| name.to_string())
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
                    view.source().kind,
                    summary,
                    (!matches!(view.of(), Some(crate::view::Of::Grouping(_)))
                        && table.read(cx).delegate().view().filtered())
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
                #[cfg(target_family = "wasm")]
                remote: self.remote.as_ref().map(|remote| crate::frame::RemoteView {
                    footer: self.consent.borrow().opened(&remote.address.href()),
                    ..crate::frame::RemoteView::of(
                        &remote.address,
                        self.read_counter
                            .as_ref()
                            .map_or(0, crate::sources::ReadCounter::get),
                        remote.facts.as_ref().map_or(0, |(size, _)| *size),
                    )
                }),
                #[cfg(not(target_family = "wasm"))]
                remote: None,
                notes: csv
                    .iter()
                    .flat_map(|load| {
                        // A JSON Lines file's widened columns are its
                        // facts' (JSONL 5).
                        let widened = load.widened.iter().map(|widened| Line {
                            text: widened.note(),
                            error: false,
                        });
                        let end = load.end(summary.rows).map(|(_, said)| Line {
                            text: said.notice,
                            error: true,
                        });
                        widened.chain(end)
                    })
                    .collect(),
                // A JSON Lines file's reading is never corrected.
                editor: csv.as_ref().and_then(|load| load.reading.csv()).map(
                    |(reading, opening)| {
                        let mut editor = reading.editor(
                            opening,
                            &summary.name,
                            summary.bytes,
                            self.views().map_or(1, |views| views.list().len()),
                        );
                        // Each column's badge is the file's, never the shown
                        // view's (a grouping's columns are its own).
                        for column in &mut editor.columns {
                            if let Some(info) =
                                summary.columns.iter().find(|info| info.name == column.name)
                            {
                                column.kind = crate::table::type_name(info);
                            }
                        }
                        editor
                    },
                ),
                read: csv.as_ref().map(|load| {
                    let stopped =
                        matches!(load.state, IngestState::Stopped(_)).then_some(summary.rows);
                    let facts = match &load.reading {
                        LoadReading::Csv { reading, opening } => {
                            reading.facts(opening, &load.widened, stopped)
                        }
                        LoadReading::Lines { reading, .. } => reading.facts(stopped),
                    };
                    // How much it unzips to isn't known before its end.
                    match load.unzipped {
                        Some(unzipped) if load.state != IngestState::Loading => {
                            facts.with_compressed(unzipped.fact(stopped.is_some()))
                        }
                        _ => facts,
                    }
                }),
            }),
            _ => None,
        };
        let busy = match &self.load {
            Load::Opening { sample: true, .. } => Some("sample"),
            // A file from a URL: the first screen offers Cancel.
            #[cfg(target_family = "wasm")]
            Load::Opening { .. } if self.remote.is_some() => Some("url"),
            Load::Opening { .. } => Some("file"),
            _ => None,
        };
        let panel = self.panel();
        let trust = std::rc::Rc::new(self.trust_view(&engine, file.as_ref(), cx));
        FrameView {
            trust,
            #[cfg(target_family = "wasm")]
            engine: self.engine_view(&engine),
            #[cfg(not(target_family = "wasm"))]
            engine: EngineView::of(&engine),
            #[cfg(target_family = "wasm")]
            recovery: self.recovery_view(),
            #[cfg(not(target_family = "wasm"))]
            recovery: None,
            #[cfg(target_family = "wasm")]
            read_news: self.recovering.news(),
            #[cfg(not(target_family = "wasm"))]
            read_news: None,
            #[cfg(target_family = "wasm")]
            reopen: self.reopen_offer(),
            #[cfg(not(target_family = "wasm"))]
            reopen: None,
            #[cfg(target_family = "wasm")]
            restart: self.restart_view(cx),
            #[cfg(not(target_family = "wasm"))]
            restart: None,
            #[cfg(target_family = "wasm")]
            opening: self.remote.as_ref().and_then(|remote| match &self.load {
                Load::Opening { .. } => Some(crate::remote::opening(
                    &remote.address.name(),
                    &remote.address.host(),
                )),
                _ => file
                    .as_ref()
                    .map(|file| crate::remote::opened(&file.name, &file.facts)),
            }),
            #[cfg(not(target_family = "wasm"))]
            opening: None,
            file,
            busy,
            coming: self.coming(&engine),
            ask: self.ask.clone(),
            #[cfg(target_family = "wasm")]
            footer: self.footer_view(),
            #[cfg(not(target_family = "wasm"))]
            footer: None,
            refused: match &self.load {
                Load::Failed { refused, .. } => refused.clone(),
                _ => None,
            },
            message: self.message(cx),
            notice: self.notice_view(),
            panel: seiza::perf::is_visible(cx),
            log: self.log.view(),
            answer: self.answer.clone(),
            active: self.active,
            #[cfg(target_family = "wasm")]
            rows: self.rows_name(cx),
            #[cfg(not(target_family = "wasm"))]
            rows: None,
            row_count: match &self.load {
                Load::Open { table, .. } => table.read(cx).rows(),
                _ => 0,
            },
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
                    // Read from the view's rows (`crate::rows`): the
                    // rows on screen, or, their index built and only their
                    // sort's copy to come, the count known before they are.
                    let machine = self.views().map(|views| &views.shown().payload.machine);
                    let stage = machine.map(crate::rows::Machine::building_stage);
                    let building = matches!(
                        stage,
                        Some(crate::rows::Stage::Index | crate::rows::Stage::RowsCopy)
                    );
                    let shown = self.shown_count(cx);
                    let on_screen = machine.map(|machine| &machine.shown().filters);
                    let mut tools =
                        crate::frame::Tools::of(view, shown, on_screen.filter(|_| building));
                    tools.counting = machine.is_some_and(crate::rows::Machine::counting);
                    tools.unbuilt = machine.is_some_and(crate::rows::Machine::unbuilt_down);
                    tools.to_come = machine.is_some_and(crate::rows::Machine::rows_to_come);
                    // An arrow's sort is the controller's from its press.
                    let waiting = machine.is_some_and(crate::rows::Machine::sort_waits);
                    tools.sort = crate::frame::SortFacts::of(view, view.sort(), waiting);
                    if let Some(grouped) = &mut tools.grouped {
                        self.grouped_tools(grouped, view, table.read(cx));
                    }
                    tools.failed = self
                        .views()
                        .is_some_and(|views| views.shown().payload.failed.is_some());
                    tools.waiting = machine.is_some_and(crate::rows::Machine::down);
                    #[cfg(target_family = "wasm")]
                    {
                        tools.rest = self.rest_view();
                        tools.rebuild = self.rebuild_view(&tools);
                    }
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
            #[cfg(target_family = "wasm")]
            totals: self.totals_written(cx),
            #[cfg(not(target_family = "wasm"))]
            totals: None,
            row_height: cx
                .try_global::<crate::table::Density>()
                .copied()
                .unwrap_or_default()
                .row_px(),
            #[cfg(target_family = "wasm")]
            readout: self.readout_view(cx),
            #[cfg(not(target_family = "wasm"))]
            readout: None,
            #[cfg(target_family = "wasm")]
            export: self.export_view(cx),
            #[cfg(not(target_family = "wasm"))]
            export: Default::default(),
            #[cfg(target_family = "wasm")]
            rows_ask: self.rows_ask_view(cx),
            #[cfg(not(target_family = "wasm"))]
            rows_ask: None,
            #[cfg(target_family = "wasm")]
            keep: self.keep_view(),
            #[cfg(not(target_family = "wasm"))]
            keep: None,
            #[cfg(target_family = "wasm")]
            kept: self.kept_list_view(),
            #[cfg(not(target_family = "wasm"))]
            kept: Default::default(),
            #[cfg(target_family = "wasm")]
            settings: self
                .kept_settings()
                .as_ref()
                .map(crate::written::keep::SettingsView::of),
            #[cfg(not(target_family = "wasm"))]
            settings: None,
            #[cfg(target_family = "wasm")]
            link: self.link_view(),
            #[cfg(not(target_family = "wasm"))]
            link: None,
            #[cfg(target_family = "wasm")]
            copy_link: self.copy_link_view(),
            #[cfg(not(target_family = "wasm"))]
            copy_link: None,
            #[cfg(target_family = "wasm")]
            kept_news: self.kept_news(),
            #[cfg(not(target_family = "wasm"))]
            kept_news: None,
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
        let Load::Open { view, csv, .. } = &self.load else {
            return std::rc::Rc::from([]);
        };
        let footer = self.profiling.footer_nulls();
        // `duplicates` reads a view of the file's own rows: in a grouped
        // view, or a view of a grouping's rows, it's refused, so no lead.
        let own_rows = view.of().is_none();
        // A late column's row is the file's: said in a view of its own
        // rows alone.
        let lines = csv
            .as_ref()
            .and_then(|load| load.reading.lines())
            .filter(|_| own_rows);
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
                profile.first = lines.and_then(|lines| lines.first_appears(&column.name));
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

    /// The selected cell scrolled into view the least distance
    /// (`crate::frame`'s `show_active`): the right panel, opened over the
    /// table's right end for that cell's row, had covered it. A range stays
    /// where it is: it needn't have been in view whole.
    #[cfg(target_family = "wasm")]
    pub(crate) fn show_active(&mut self, cx: &mut Context<Self>) {
        use seiza_tall_table::TallTableSelection;

        let Load::Open { table, .. } = &self.load else {
            return;
        };
        let selection = table.read(cx).selection();
        if let Some(TallTableSelection::Cells { anchor, head }) = selection
            && anchor == head
        {
            table.update(cx, |table, cx| table.select_in_view(selection, cx));
        }
    }

    /// A cell's menu's "Focus row in panel" (`crate::frame`'s `open_row`):
    /// cell `row` of column `column` (its index) selected alone, then its
    /// row opened with focus at its field, once the page has the selection
    /// (`open_after_frame`). A hidden column's cell can't be selected and
    /// isn't opened.
    #[cfg(target_family = "wasm")]
    pub(crate) fn open_row_at(
        &mut self,
        rows: &str,
        row: u64,
        column: usize,
        cx: &mut Context<Self>,
    ) {
        use seiza_tall_table::TallTableSelection;

        if !self.rows_are(rows, cx) {
            return self.rows_moved(cx);
        }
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

    /// A context was written of the open file: its columns as they stand
    /// now, held until the page says the clipboard took it
    /// ([`Workbench::context_copied`]).
    #[cfg_attr(
        not(target_family = "wasm"),
        expect(dead_code, reason = "the context's press is the page's")
    )]
    pub(crate) fn note_context(&mut self) {
        self.context_written = self
            .file_columns()
            .map(|columns| columns.iter().map(|info| info.name.clone()).collect());
    }

    /// The clipboard took the context written last: a column written as
    /// its number names one of the columns it listed, until a `read` moves
    /// them or another file opens. The catalog is published again now, not
    /// at the next render, so the bar's preview takes a number at once.
    #[cfg_attr(
        not(target_family = "wasm"),
        expect(dead_code, reason = "the clipboard's answer is the page's")
    )]
    pub(crate) fn context_copied(&mut self, cx: &mut Context<Self>) {
        if let Some(columns) = self.context_written.take() {
            self.context_columns = Some(columns);
            self.publish_catalog(cx);
            cx.notify();
        }
    }

    /// What a column written as its number names (`Catalog::numbered`):
    /// the columns noted at the last context's press, where the file's
    /// columns still have those names in that order.
    fn numbered(&self) -> crate::command::plan::Numbered {
        crate::command::plan::Numbered::of(self.context_columns.as_deref(), self.file_columns())
    }

    /// The open file's view, for completion and for checking an action.
    fn catalog(&self, cx: &App) -> Option<Catalog> {
        #[cfg(not(target_family = "wasm"))]
        let _ = cx;
        let Load::Open { view, csv, .. } = &self.load else {
            return None;
        };
        #[cfg_attr(not(target_family = "wasm"), expect(unused_mut))]
        let mut checked = (**view).clone();
        // Under a correction's read the reading is the one asked: a second
        // `read` changes that, never the reading the first replaced.
        #[cfg(target_family = "wasm")]
        if matches!(
            self.recovering.state(),
            crate::recovery::State::Rereading(_)
        ) {
            checked.set_read(self.recovering.corrections());
        }
        Some(Catalog {
            view: checked,
            loading: csv
                .as_ref()
                .is_some_and(|load| load.state == IngestState::Loading),
            lines: self.profiling.lines(view.columns()),
            spans: self.profiling.spans(),
            building: self.rows_wait(),
            reading: csv.as_ref().and_then(read_facts),
            #[cfg(target_family = "wasm")]
            export: self.export_facts(cx),
            #[cfg(not(target_family = "wasm"))]
            export: Default::default(),
            numbered: self.numbered(),
            name: self
                .views()
                .map(|views| views.shown().name.text())
                .unwrap_or_default(),
            #[cfg(target_family = "wasm")]
            grouped_from: self.grouped_from(),
            #[cfg(not(target_family = "wasm"))]
            grouped_from: Default::default(),
        })
    }

    /// In a grouped view, the file's columns and the view the grouping
    /// came from as an action is checked against it there
    /// (`crate::command::plan::GroupedFrom`): its own rows' wait, and the
    /// file's facts the shown view's catalog holds. Empty in any other
    /// view.
    #[cfg(target_family = "wasm")]
    fn grouped_from(&self) -> crate::command::plan::GroupedFrom {
        use crate::command::plan::{GroupedFrom, Source};
        let Load::Open { view, csv, .. } = &self.load else {
            return GroupedFrom::default();
        };
        let Some(crate::view::Of::Grouping(_)) = view.of() else {
            return GroupedFrom::default();
        };
        let columns = self.file_columns().map(<[_]>::to_vec).unwrap_or_default();
        let source = self.grouped_source().map(|(id, name, controller)| {
            Box::new(Source {
                id,
                name: name.clone(),
                catalog: Catalog {
                    view: controller.clone(),
                    loading: csv
                        .as_ref()
                        .is_some_and(|load| load.state == IngestState::Loading),
                    // The bar's list and the filter editor's bars are the
                    // shown view's: the plan reads neither.
                    lines: Default::default(),
                    spans: Default::default(),
                    building: self.rows_wait_of(id),
                    reading: csv.as_ref().and_then(read_facts),
                    // An export runs in the view in front, never here.
                    export: Default::default(),
                    numbered: self.numbered(),
                    name,
                    grouped_from: GroupedFrom::default(),
                },
            })
        });
        GroupedFrom {
            columns,
            view: source,
        }
    }

    /// Gives completion the open file's view when it changed: compared in
    /// place, since this runs every render.
    fn publish_catalog(&mut self, cx: &App) {
        let lines = self.profiling.revision();
        let same = match (&self.shown_catalog, &self.load) {
            (Some(Some(shown)), Load::Open { view, csv, .. }) => {
                // Under a read the catalog's view holds the corrections
                // asked (`catalog`): compared the same way.
                #[cfg(target_family = "wasm")]
                let asked = matches!(
                    self.recovering.state(),
                    crate::recovery::State::Rereading(_)
                )
                .then(|| {
                    let mut asked = (**view).clone();
                    asked.set_read(self.recovering.corrections());
                    asked
                });
                #[cfg(not(target_family = "wasm"))]
                let asked: Option<Controller> = None;
                #[cfg(target_family = "wasm")]
                let export = shown.export == self.export_facts(cx);
                #[cfg(not(target_family = "wasm"))]
                let export = true;
                export
                    && self.catalog_lines == lines
                    && shown.building == self.rows_wait()
                    && shown.numbered == self.numbered()
                    && self
                        .views()
                        .is_some_and(|views| shown.name == views.shown().name.text())
                    && self.grouped_from_same(&shown.grouped_from)
                    && shown.view.drawn_alike(asked.as_ref().unwrap_or(view))
                    && shown.loading
                        == csv
                            .as_ref()
                            .is_some_and(|load| load.state == IngestState::Loading)
                    && shown.reading == csv.as_ref().and_then(read_facts)
            }
            (Some(None), Load::Open { .. }) | (None, _) | (Some(Some(_)), _) => false,
            (Some(None), _) => true,
        };
        if same {
            return;
        }
        let catalog = self.catalog(cx);
        #[cfg(target_family = "wasm")]
        {
            crate::frame::set_catalog(catalog.clone());
            crate::frame::set_distincts(match &catalog {
                Some(_) => self.profiling.distincts(),
                None => Default::default(),
            });
        }
        self.shown_catalog = Some(catalog);
        self.catalog_lines = lines;
    }

    /// Whether `published`, a catalog's, is still what [`Self::grouped_from`]
    /// would write: compared in place, since this runs every render.
    fn grouped_from_same(&self, published: &crate::command::plan::GroupedFrom) -> bool {
        #[cfg(target_family = "wasm")]
        {
            let Load::Open { view, csv, .. } = &self.load else {
                return *published == Default::default();
            };
            if !matches!(view.of(), Some(crate::view::Of::Grouping(_))) {
                return *published == Default::default();
            }
            if published.columns.as_slice() != self.file_columns().unwrap_or_default() {
                return false;
            }
            match (&published.view, self.grouped_source()) {
                (None, None) => true,
                (Some(source), Some((id, name, controller))) => {
                    source.id == id
                        && source.name == name
                        && source.catalog.view == *controller
                        && source.catalog.building == self.rows_wait_of(id)
                        && source.catalog.numbered == self.numbered()
                        && source.catalog.loading
                            == csv
                                .as_ref()
                                .is_some_and(|load| load.state == IngestState::Loading)
                }
                _ => false,
            }
        }
        #[cfg(not(target_family = "wasm"))]
        {
            *published == Default::default()
        }
    }

    /// The log starts again with the file just opened.
    #[cfg(target_family = "wasm")]
    fn start_log(&mut self) {
        if let Load::Open { summary, view, .. } = &self.load {
            self.log
                .open(&summary.name, view, self.origin, crate::log::now());
        }
    }

    /// The group editor's command with its shade's switch
    /// (`crate::frame::pivot`): a click's command, the pivot it opens
    /// unshaded where `unshaded`.
    #[cfg(target_family = "wasm")]
    pub(crate) fn command_unshaded(
        &mut self,
        text: &str,
        unshaded: bool,
        ask: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.unshaded = unshaded;
        self.command(text, Origin::Click, ask, window, cx);
        self.unshaded = false;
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
        // A second correction during one's read replaces it, and so does
        // `undo` of it: the steps a view under a read takes.
        let replaces = matches!(
            self.recovering.state(),
            crate::recovery::State::Rereading(_)
        ) && matches!(
            crate::command::parse(text),
            crate::command::Parsed::Action { ref steps, .. }
                if match steps.as_slice() {
                    [crate::command::Step::Read(_)] => true,
                    [crate::command::Step::Undo] => self.undo_reads(),
                    _ => false,
                }
        );
        // A view whose rows aren't back takes no step: refused whole, in
        // the notice's line, and the bar told.
        if !replaces && self.refused_down(cx) {
            let refused = self.recovering.refused_words().to_owned();
            self.say("refused", refused, Vec::new(), false, cx);
            self.asking = 0;
            return;
        }
        if origin == Origin::Click {
            self.clear_notice_about(&[About::Click]);
        }
        let last = NOTICES.get();
        self.run_command(text, origin, window, cx);
        // The visitor went on: a refusal of a step before goes, and one this
        // command said stays.
        if !self
            .answer
            .as_ref()
            .is_some_and(|answer| answer.ask == ask && (answer.error || answer.kind == "refused"))
        {
            self.clear_notice_where(|notice| notice.answered(last));
        }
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

        let parsed = if origin == Origin::Click {
            crate::command::parse_pressed(text)
        } else {
            crate::command::parse(text)
        };
        if parsed == Parsed::Empty {
            return;
        }
        // A question held for its press goes with the next command.
        self.drop_held_question();
        let catalog = self.catalog(cx);
        let open = catalog.is_some();
        // An address, or anything with no file open, is the box's before
        // the grammar's; neither is logged, so no host reaches the log.
        match crate::remote::answer(text, open, crate::remote::served_remote()) {
            crate::remote::Answer::Grammar => {}
            // The first box's line is an answer; an address refused, a
            // fault.
            crate::remote::Answer::Refused { words, address } => {
                self.say("refused", words.into(), Vec::new(), address.is_some(), cx);
                return;
            }
            // The strict page publishes the ask, which the box draws (an
            // export being written is asked about at its Allow, which
            // reloads the page). The remote one opens.
            crate::remote::Answer::Ask(address) => {
                self.open_address(
                    address,
                    origin,
                    seiza::marks::now(),
                    Through::Typed,
                    window,
                    cx,
                );
                self.say(
                    "switch",
                    crate::remote::ASK_TITLE.into(),
                    Vec::new(),
                    false,
                    cx,
                );
                return;
            }
            crate::remote::Answer::Open(address) => {
                let held = self.exporting();
                let waiting = crate::remote::waiting(&address.host());
                self.open_address(
                    address,
                    origin,
                    seiza::marks::now(),
                    Through::Typed,
                    window,
                    cx,
                );
                if held {
                    // Held for the export's question, asked in the notice.
                    self.say("ask", exporting::STOP_IT.into(), Vec::new(), false, cx);
                } else if let Some(ask) = self.ask.as_ref().filter(|ask| ask.kind == "replace") {
                    // Over a file it would replace: the ask (Context 7),
                    // drawn under the box, as the strict page's is.
                    let title = ask.title.clone();
                    self.say("switch", title, Vec::new(), false, cx);
                } else {
                    // What the first screen says of it: the engine still
                    // loading, or its host waited for.
                    let line = self.message(cx).map_or(waiting, |line| line.text);
                    self.say("url", line, Vec::new(), false, cx);
                }
                return;
            }
        }
        let at = crate::log::now();
        let written = shorten(text.trim());
        match parsed {
            Parsed::Empty => {}
            Parsed::Sentence => self.say(
                "sentence",
                plan::SENTENCE.heading.into(),
                Vec::new(),
                false,
                cx,
            ),
            Parsed::Open => self.say("open", plan::OPEN.into(), Vec::new(), false, cx),
            Parsed::Later { verb, goal, step } => {
                let answer = plan::later(verb, goal, step);
                self.log.note(
                    Some(written.clone()),
                    written,
                    Reply::Answer(answer.clone()),
                    origin,
                    at,
                );
                self.say("later", answer, Vec::new(), false, cx);
            }
            // A refused line holding an address (`load https://…`) is said
            // and not logged, so no host or token reaches the log.
            Parsed::Error(why) if text.contains("://") => {
                self.say("refused", why, Vec::new(), true, cx)
            }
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
                // With no file open the box answered above.
                None => {}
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
        // A `read` runs on its own: the file is read again with the whole
        // reading after it, its step logged once the file's bytes are
        // checked (`Workbench::read_file_again`).
        if let Some(corrections) = plan.reads.take() {
            let Some(step) = plan.steps.pop() else {
                return;
            };
            let replaced = self
                .notice
                .clone()
                .filter(|notice| notice.about == About::ReadStopped);
            self.clear_notice_about(&[About::ReadStopped]);
            let asked = recovering::ReadAsked {
                corrections,
                step: Some((Some(step.line), step.words, origin, at)),
                undo: None,
                ask: self.asking,
                replaced,
            };
            self.read_file_again(asked, window, cx);
            return;
        }
        // Find on a remote file past the line refuses the action whole.
        if plan.find.is_some()
            && let Some(why) = self.find_refusal(cx)
        {
            let lines = plan.steps.iter().map(|step| step.line.as_str());
            let lines = shorten(&lines.collect::<Vec<_>>().join("\n"));
            let words = plan.steps.iter().map(|step| step.words.as_str());
            let words = shorten(&words.collect::<Vec<_>>().join("\n"));
            let refusal = crate::command::Refusal {
                step: None,
                written: lines.clone(),
                why,
                error: true,
            };
            self.refused(lines, words, &refusal, origin, at, cx);
            return;
        }
        // An action written for the file's rows, sent while a grouping is
        // in front, runs in the view the grouping came from, which comes
        // to the front first: its steps are that view's log's, and `undo`
        // takes them back there, not the switch. What can refuse it is
        // asked of that view, parked, before anything is touched (the
        // list's room for a view it opens, its rows' refusal), so a
        // refusal leaves the grouping in front as it was; once switched,
        // the view stays in front, and a refusal there (a pin its table
        // can't draw) is said there.
        if let Some(runs_in) = plan.runs_in.take() {
            if let Some(why) = self.runs_in_refusal(runs_in.view, &plan, cx) {
                let lines = plan.steps.iter().map(|step| step.line.as_str());
                let lines = shorten(&lines.collect::<Vec<_>>().join("\n"));
                let words = plan.steps.iter().map(|step| step.words.as_str());
                let words = shorten(&words.collect::<Vec<_>>().join("\n"));
                let refusal = crate::command::Refusal {
                    step: None,
                    written: lines.clone(),
                    why,
                    error: false,
                };
                self.refused(lines, words, &refusal, origin, at, cx);
                return;
            }
            if !self.switch_view(runs_in.view, window, cx) {
                // Closed since the plan: not expected, since the plan is
                // made at Enter, but the bar still hears of it.
                let closed = crate::views::Refused::NoView.to_string();
                self.say("refused", closed, Vec::new(), true, cx);
                return;
            }
        }
        // A question after `clear` steps (the plan takes nothing else before
        // one): the steps run and are logged as any are, then it's asked of
        // the view they leave, an entry of its own (`docs/DECISIONS.md`,
        // "Scope", 2026-12-16).
        if plan.ask.is_some() && plan.steps.len() > 1 {
            let (Some(ask), Some(step)) = (plan.ask.take(), plan.steps.pop()) else {
                return;
            };
            if !self.run_steps(plan, origin, at, false, window, cx) {
                return;
            }
            self.ask(ask, step.line, step.words, origin, at, cx);
            return;
        }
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

    /// Why an action planned for view `id`, parked, can't run there, asked
    /// before it comes to the front: the list's room for a view the
    /// action opens, and what its rows refuse of the view after it.
    #[cfg(target_family = "wasm")]
    fn runs_in_refusal(
        &self,
        id: crate::views::ViewId,
        plan: &crate::command::Plan,
        cx: &App,
    ) -> Option<String> {
        use crate::command::plan::Opening;
        if !matches!(plan.opens, None | Some(Opening::Rows { .. }))
            && let Err(why) = self.views()?.room()
        {
            return Some(why.to_string());
        }
        if plan.changed {
            return self.rows_refusal(id, &plan.view, cx);
        }
        None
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

        // `export` and `sql` run on a line of their own and change nothing
        // of the view: `sql` answers with the view's SQL in the log.
        if let Some(export) = plan.export {
            use crate::command::plan::Exporting;
            use crate::log::Reply;

            let step = &plan.steps[0];
            let (line, words) = (step.line.clone(), step.words.clone());
            match export {
                Exporting::Sql => match self.view_sql(cx) {
                    Ok(sql) => {
                        self.log
                            .note(Some(line), words, Reply::Answer(sql.clone()), origin, at);
                        self.say("answer", sql, Vec::new(), false, cx);
                    }
                    Err(why) => {
                        let refusal = crate::command::Refusal {
                            step: None,
                            written: line.clone(),
                            why: format!(
                                "Couldn't write the view as SQL. {}",
                                crate::command::plan::sentence(&why)
                            ),
                            error: false,
                        };
                        self.refused(line, words, &refusal, origin, at, cx);
                    }
                },
                // The file's write is a task (`workbench/exporting.rs`);
                // the bar says what it saves.
                Exporting::File(format) => {
                    self.export(format, line, words, origin, at, self.asking, cx);
                }
            }
            return true;
        }
        if let Some(ask) = plan.ask.clone() {
            let step = &plan.steps[0];
            self.ask(ask, step.line.clone(), step.words.clone(), origin, at, cx);
            return true;
        }
        let Load::Open { table, .. } = &self.load else {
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
        let (reply, entry) = if plan.changed {
            // What the rows or the sort refuse before a build is asked
            // refuses the whole action, all or none, said in the bar,
            // before anything is touched.
            let current = self.views().map(crate::views::Views::current);
            if let Some(why) = current.and_then(|id| self.rows_refusal(id, &plan.view, cx)) {
                let refusal = crate::command::Refusal {
                    step: None,
                    written: lines.clone(),
                    why,
                    error: true,
                };
                self.refused(lines, words, &refusal, origin, at, cx);
                return false;
            }
            let Load::Open { view, .. } = &mut self.load else {
                return false;
            };
            let before = (**view).clone();
            let columns = !view.same_columns(&plan.view);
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
            // The step, then its view's rows hear of it: what they answer
            // is its reply, and what's built for it.
            let state = view.view();
            let rows = crate::rows::Rows::of(&state);
            let entry = self
                .log
                .step(Some(lines), words, Reply::Counting, origin, at, state);
            if let Some(id) = current {
                self.rows_event(id, crate::rows::Event::Step { entry, rows }, cx);
            }
            self.publish_view();
            let reply = self.reply_of(entry);
            // Refused as its build was asked (not expected past the check
            // above): its entry says why, and so does the bar.
            if let Reply::Error(why) = &reply {
                self.say("refused", why.clone(), Vec::new(), true, cx);
                return false;
            }
            (reply, Some(entry))
        } else {
            // A jump alone, or steps that undo each other (`pin x`, then
            // `unpin x`): no state to keep.
            let reply = Reply::Answer(match (plan.jump, &plan.find) {
                (Some(row), _) => format!("Row {} is in view", format_count(row + 1)),
                (None, Some(_)) => "Its matches are highlighted in the table.".into(),
                (None, None) => "The view is as it was.".into(),
            });
            self.log.note(Some(lines), words, reply.clone(), origin, at);
            (reply, None)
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
        // A step's reply still out (its rows counting) is followed until
        // it lands.
        match (say, entry) {
            (true, Some(entry)) => self.say_done_of(entry, steps, cx),
            (true, None) => self.say("done", reply.text(), steps, false, cx),
            (false, _) => {}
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

    /// A sort asked of a view: held [`SORT_HOLD`], then it waits its turn
    /// in the queue, named for its column ("Sorting by name"). Replaced
    /// within the hold (an arrow pressed twice, a column tried after
    /// another), it never takes a turn, and sends nothing
    /// (`docs/DECISIONS.md`, "Scope", 2026-11-30, "Shared copies").
    #[cfg(target_family = "wasm")]
    fn sort_asked(&mut self, asked: crate::view_rows::SortAsked, cx: &mut Context<Self>) {
        // The copy its view read before: its task goes to another view
        // reading it, or stops.
        self.sync_sort_tasks(None, cx);
        self.works.held.push(asked.clone());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SORT_HOLD).await;
            let queued = this.update(cx, |this, cx| {
                this.works.held.retain(|held| !held.turn.same(&asked.turn));
                this.queue_sort(asked.clone(), cx);
                // An export waiting for the hold queues now, behind the
                // sort's copy it writes, or waits for the next hold.
                this.sort_holds_ended(cx);
                // What waited for it, where it was replaced meanwhile.
                this.start_tasks(cx);
            });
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
    fn queue_sort(&mut self, asked: crate::view_rows::SortAsked, cx: &mut Context<Self>) {
        if asked.turn.is_ended() {
            return;
        }
        let readers = self.copy_readers(&asked.table, None, cx);
        let Some((id, name, build)) = readers.first().copied().and_then(|id| {
            let (_, controller) = self.view_parts(id)?;
            let name = controller.columns().get(asked.column)?.name.clone();
            // Its rows are measured at its turn (`Workbench::measure_sort`).
            Some((id, name, self.sort_build(id, asked.rows, None, cx)?))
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
            tasks::Work::Sort(asked.clone()),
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
                        || [true, false]
                            .into_iter()
                            .any(|built| rows.held_copies(built).iter().any(|held| held == table))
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

    /// What the frame's line says about one of `about` goes.
    #[cfg(target_family = "wasm")]
    fn clear_notice_about(&mut self, about: &[About]) {
        self.clear_notice_where(|notice| about.contains(&notice.about));
    }

    /// What the frame's line says that `gone` tells goes.
    #[cfg(target_family = "wasm")]
    fn clear_notice_where(&mut self, gone: impl Fn(&Notice) -> bool) {
        self.notice = self.notice.take().and_then(|notice| notice.without(gone));
    }

    /// `notice` said beside what's shown and must not be lost to it
    /// ([`Notice::beside`]), by the kept views' region where that says any.
    #[cfg(target_family = "wasm")]
    fn say_beside(&mut self, notice: Notice) {
        let mut notice = notice.beside(self.notice.take());
        if notice.quiet {
            for text in notice.hush() {
                self.kept_say(text);
            }
        }
        self.notice = Some(notice);
    }

    /// How the file's load ended, in the log and the notice, where it says
    /// something and hasn't yet ([`Workbench::log_end`]).
    #[cfg(target_family = "wasm")]
    fn say_end(&mut self) {
        if let Some(end) = self.log_end() {
            self.say_beside(Notice::new(end, true, About::Ended).ending());
        }
    }

    /// A filter or a sort refused, said in the frame's line, about `view`.
    #[cfg(target_family = "wasm")]
    fn rows_notice(&mut self, text: String, view: Option<crate::views::ViewId>) {
        self.notice = Some(Notice::new(text.into(), true, About::Refused).of(view));
    }

    /// View `shown` is shown: a line about another view's rows goes.
    #[cfg(target_family = "wasm")]
    fn clear_other_views_line(&mut self, shown: crate::views::ViewId) {
        self.clear_notice_where(|notice| !outlives_switch(notice.about, notice.view, shown));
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
            sentence: (kind == "sentence").then_some(crate::command::plan::SENTENCE),
            out: kind == "asking",
            entry: None,
            notice: None,
        });
        cx.notify();
    }

    /// The bar's `done` answer for a step logged as entry `entry`: its
    /// reply followed until it lands ([`Answer::follow`], at each publish).
    #[cfg(target_family = "wasm")]
    fn say_done_of(&mut self, entry: u32, steps: Vec<String>, cx: &mut Context<Self>) {
        let reply = self.reply_of(entry);
        self.say("done", reply.text(), steps, false, cx);
        if let Some(answer) = &mut self.answer {
            answer.out = Answer::out_reply(&reply);
            answer.entry = Some(entry);
        }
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

        // On a remote file, asked of the ledger: held for the press where
        // it asks.
        let Some(read) = self.question_read(&ask, (&line, &words, origin, at), cx) else {
            return;
        };
        let Load::Open { view, .. } = &self.load else {
            return;
        };
        // Its SQL names the table's own columns.
        let columns = view.sql_columns().to_vec();
        let filters = view.filters().clone();
        let Some(scan) = self.source_scan(&filters, &read, cx) else {
            return;
        };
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
        // The column it was asked of, or nothing: never another's.
        let Some(column) = columns.get(ask.column) else {
            return;
        };
        let sql = ask.entry.sql(&scan, column, ask.count);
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
        let text_values = crate::filter::Kind::of(column) == crate::filter::Kind::Text;
        let task = cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            // DuckDB's own message, whole, in one pair of quotes.
            let result = result
                .await
                .map_err(|error| crate::command::said_whole(&error.to_string()));
            let _ = this.update(cx, |this, cx| {
                let answer = result.and_then(|result| question.read(&shown, text_values, &result));
                this.answered(entry, answer, cx);
            });
        });
        let asked_of = self
            .views()
            .map_or(crate::views::ALL_ROWS, crate::views::Views::current);
        self.question = Some(Question {
            entry,
            ask: self.asking,
            view: asked_of,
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
                    sentence: None,
                    out: false,
                    entry: None,
                    notice: None,
                });
            }
        }
    }

    /// Cancels the question out if the rows it was asked of are no longer
    /// the view's: another view is shown, or the filters changed without a
    /// command (the log's way back, a filter that couldn't be built given
    /// back). Its answer would speak of rows the view no longer has.
    #[cfg(target_family = "wasm")]
    fn question_outlived(&mut self) {
        let shown = self.views().map(crate::views::Views::current);
        let outlived = match (&self.question, &self.load) {
            (Some(question), Load::Open { view, .. }) => {
                shown != Some(question.view) || question.filters != *view.filters()
            }
            (Some(_), _) => true,
            (None, _) => false,
        };
        if outlived {
            self.cancel_question();
        }
    }

    /// The shown table's source as the profile and the catalog read the
    /// rows `filters` keep of it, the condition left to them: a Parquet
    /// file by its SQL name, a CSV's tables, a grouping's table; and the
    /// view's index, where it's read for its condition
    /// (`ViewRows::kept_index`). The index is the rows' the table shows, so
    /// never for filters asked since, whose own is still to be built.
    #[cfg(target_family = "wasm")]
    fn source_scan(
        &self,
        filters: &crate::filter::Filters,
        read: &crate::consent::Read,
        cx: &App,
    ) -> Option<crate::profile::Scan> {
        let Load::Open { table, .. } = &self.load else {
            return None;
        };
        let rows = table.read(cx).delegate().view();
        let index = rows
            .kept_index()
            .filter(|_| *filters == self.shown_filters());
        Some(tasks::scan_of(rows.query(), read).indexed(index))
    }

    /// A reader's name for the file whose reads go through `door`
    /// (`crate::consent::Door`).
    #[cfg(target_family = "wasm")]
    pub(super) fn door(&self, door: crate::consent::Door) -> crate::consent::Read {
        self.consent.borrow().door(door)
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
        let same = match (&self.shown_view, &view) {
            (Some(Some(shown)), Some(view)) => shown.drawn_alike(view),
            (Some(None), None) => true,
            _ => false,
        };
        if same {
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
        use crate::view_rows::RowSource;

        use crate::profile::Waiting;
        use crate::table::Source;

        // Nothing reads an engine that is down, or a file that isn't back.
        #[cfg(target_family = "wasm")]
        if self.recovering.mending() {
            return;
        }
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
                        Source::Parquet(parquet) => Some(
                            parquet
                                .name(&self.door(crate::consent::Door::Footer))
                                .to_string(),
                        ),
                        Source::Stored(stored) => Some(stored.table.clone()),
                        Source::Chunks(_) => None,
                    },
                    rows: source.rows(),
                    loading: source.busy().is_some(),
                    filters: self.shown_filters(),
                    columns: view.columns().len(),
                })
            }
            _ => None,
        };
        if !self.profiling.take_changed() && self.profile_seen == seen {
            return;
        }
        self.profile_seen = seen;
        // A remote file's stages past the line wait for the press.
        #[cfg(target_family = "wasm")]
        self.profiling.set_fetch(self.profile_fetch(cx));
        let Load::Open { table, view, .. } = &self.load else {
            self.profiling.sync(None, None, &[], false, cx);
            return;
        };
        let columns = view.columns().to_vec();
        self.profiling.set_sql_names(&columns, &view.sql_columns());
        let source = table.read(cx).delegate().view().query();
        let loading = source.busy().is_some();
        // The footer's stage reads the footer alone; every other stage is
        // asked as it's due (`Profiling::set_fetch`).
        let parquet = match source {
            Source::Parquet(parquet) => Some(
                parquet
                    .name(&self.door(crate::consent::Door::Footer))
                    .to_string(),
            ),
            Source::Chunks(_) | Source::Stored(_) => None,
        };
        let shown = self.shown_filters();
        let stage = self.door(crate::consent::Door::Stage);
        let Some(scan) = self.source_scan(&shown, &stage, cx) else {
            return;
        };
        // The filters applied, as the table's rows are: written by the one
        // function that writes them for the index. Filters the columns
        // can't write (a column retyped since) read nothing until they can
        // (`Profiling::key_of`).
        let condition = self.rows_condition(&shown, cx);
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
            Load::Open { table, view, .. }
                if self.find.term.is_some() && self.find.refused.is_none() =>
            {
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
            self.shown_filters()
        } else {
            crate::filter::Filters::new()
        };
        // Find reads the file whole with nothing asked, refused past the
        // line (`find_refusal`): what reads it is the ledger's, at the
        // file's size.
        let bytes = self
            .remote
            .as_ref()
            .and_then(|remote| remote.facts.as_ref())
            .map_or(0, |(size, _)| *size);
        let ledger = self.consent.clone();
        let granted = move || ledger.borrow().small(bytes);
        self.find.sync(shown, &filters, &granted, cx);
    }

    /// Find's bar's text, as typed: the table's highlight, and the counts
    /// with it. Empty is no find.
    pub fn set_find(&mut self, term: String, cx: &mut Context<Self>) {
        let term = (!term.is_empty()).then_some(term);
        // Refused on a remote file past the line: nothing is searched.
        #[cfg(target_family = "wasm")]
        let refused = term.as_ref().and_then(|_| self.find_refusal(cx));
        #[cfg(not(target_family = "wasm"))]
        let refused: Option<String> = None;
        if let Load::Open { table, .. } = &self.load {
            let shared = term
                .clone()
                .filter(|_| refused.is_none())
                .map(SharedString::from);
            table.update(cx, |table, cx| table.set_find(shared, cx));
        }
        self.find.set_term(term);
        #[cfg(target_family = "wasm")]
        self.tell_find_refusal(refused.as_ref());
        self.find.refused = refused;
        cx.notify();
    }

    /// Find's refusal said once in the notice as it starts to be refused
    /// (URL 11), and taken off once it isn't. A notice that waits on the
    /// visitor, or a host's, keeps its place: the bar says it meanwhile,
    /// and the next keystroke or change of the view's source tries again.
    #[cfg(target_family = "wasm")]
    fn tell_find_refusal(&mut self, refused: Option<&String>) {
        let said = self
            .notice
            .as_ref()
            .is_some_and(|notice| notice.about == About::Find);
        let held = self.notice.as_ref().is_some_and(|notice| {
            matches!(
                notice.about,
                About::Unanswered | About::Host | About::Address
            )
        });
        match refused {
            Some(_) if said => self.find.refusal_said = true,
            Some(why) => {
                let said = !held && self.say_host(why.clone(), true, About::Find);
                self.find.refusal_said = said;
            }
            None => {
                self.notice.take_if(|notice| notice.about == About::Find);
            }
        }
    }

    /// A kept term's refusal checked again against the shown view: whether
    /// its rows are the file's changes under it (a sort set or cleared, a
    /// filter's rows landed, a recovery's rebuild; a view switched clears
    /// the term). A term that becomes refused clears the table's find and
    /// is said as a typed one is; one that becomes allowed is searched.
    /// Run before the frame is published and before each step, so neither
    /// the counts nor a step read a remote file past the line.
    #[cfg(target_family = "wasm")]
    fn recheck_find(&mut self, cx: &mut Context<Self>) {
        if self.find.term.is_none() {
            return;
        }
        let refused = self.find_refusal(cx);
        if !self.find.recheck(refused.clone()) {
            return;
        }
        if let Load::Open { table, .. } = &self.load {
            let shared = self
                .find
                .term
                .clone()
                .filter(|_| refused.is_none())
                .map(SharedString::from);
            table.update(cx, |table, cx| table.set_find(shared, cx));
        }
        self.tell_find_refusal(refused.as_ref());
    }

    /// Why find isn't run on the shown view: one whose rows are read from a
    /// remote file larger than the line (find reads every column of every
    /// row, and nothing stops it once it starts).
    #[cfg(target_family = "wasm")]
    fn find_refusal(&self, cx: &App) -> Option<String> {
        let remote = self.remote.as_ref()?;
        let (size, _) = remote.facts.as_ref()?;
        // A sorted view's rows are its copy's, in DuckDB's memory.
        let current = self.views()?.current();
        self.reads_file_rows(current, cx)
            .then(|| crate::remote::find_refusal(*size, &remote.address.host()))
            .flatten()
    }

    /// Find's Enter (`backward`: Shift+Enter) and its buttons: the next or
    /// the previous match, its cell selected; focus stays in the bar.
    pub fn find_step(&mut self, backward: bool, cx: &mut Context<Self>) {
        // A term refused since it was typed steps nowhere: the table's
        // find is cleared here if the render hasn't yet.
        #[cfg(target_family = "wasm")]
        {
            self.recheck_find(cx);
            if self.find.refused.is_some() {
                cx.notify();
                return;
            }
        }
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
        #[cfg(target_family = "wasm")]
        self.send_footing();
        // The kept answer follows a step's reply until it lands, whichever
        // way its entry was settled.
        if let Some(answer) = &mut self.answer
            && let Some(entry) = answer.entry
        {
            let reply = self
                .log
                .entries()
                .iter()
                .find(|logged| logged.id == entry)
                .map(|logged| &logged.reply);
            answer.follow(reply);
        }
        let ready = matches!(
            cx.try_global::<EngineStatus>(),
            Some(EngineStatus::Ready { .. })
        );
        self.trust.settle(ready);
        let view = self.frame_view(cx);
        if self.shown_frame.as_ref() != Some(&view) {
            #[cfg(target_family = "wasm")]
            {
                crate::frame::publish(&view);
                // A kept view may have changed with it: written soon.
                self.kept_due();
            }
            self.shown_frame = Some(view);
        }
        // After the frame, so the page has the selection it follows.
        #[cfg(target_family = "wasm")]
        if let Some((column, row)) = self.open_after_frame.take() {
            self.press("open", column, Some(row), None, cx);
        }
    }
}

/// A table's layout and sideways scroll as it last reported them.
#[cfg(target_family = "wasm")]
struct Footed {
    table: WeakEntity<RowTable>,
    footing: Option<crate::frame::Footing>,
    scroll_x: f32,
}

#[cfg(target_family = "wasm")]
impl Workbench {
    /// `table`'s layout or scroll, `event`, kept for the totals row, and
    /// sent to the page if it's the shown table's. Only a grouped view's
    /// table reports them (`TableCalls::totals`), and the rest only while
    /// measuring.
    fn footing_event(
        &mut self,
        table: &Entity<RowTable>,
        event: &TallTableEvent,
        current: bool,
        cx: &mut Context<Self>,
    ) {
        let (layout, scroll_x) = match event {
            TallTableEvent::Layout(layout) => (Some(layout), None),
            TallTableEvent::Probe(probe) => (None, Some(probe.scroll_x)),
            _ => return,
        };
        let id = table.entity_id();
        let footed = self.footings.entry(id).or_insert_with(|| Footed {
            table: table.downgrade(),
            footing: None,
            scroll_x: 0.0,
        });
        let sent = current && self.footing_sent == Some(id);
        if let Some(layout) = layout {
            let density = cx
                .try_global::<crate::table::Density>()
                .copied()
                .unwrap_or_default();
            let footing = crate::frame::Footing::of(layout, density);
            if footed.footing.as_ref() != Some(&footing) {
                if sent {
                    crate::frame::footing(Some(&footing));
                }
                footed.footing = Some(footing);
                // The row's floats fit their cells' widths: written again.
                if current {
                    cx.notify();
                }
            }
        }
        if let Some(scroll_x) = scroll_x
            && footed.scroll_x != scroll_x
        {
            footed.scroll_x = scroll_x;
            if sent {
                crate::frame::scrolled(scroll_x);
            }
        }
    }

    /// Where the shown table's columns are, as it last reported them.
    pub(super) fn shown_footing(&self) -> Option<&crate::frame::Footing> {
        let Load::Open { table, .. } = &self.load else {
            return None;
        };
        self.footings.get(&table.entity_id())?.footing.as_ref()
    }

    /// The shown table's layout and scroll, to the page as it changes
    /// tables (a switch, a view opened, a file closed); tables gone since
    /// are forgotten then.
    fn send_footing(&mut self) {
        let shown = match &self.load {
            Load::Open { table, .. } => Some(table.entity_id()),
            _ => None,
        };
        if self.footing_sent == shown {
            return;
        }
        self.footing_sent = shown;
        self.footings
            .retain(|_, footed| footed.table.upgrade().is_some());
        let footed = shown.and_then(|id| self.footings.get(&id));
        crate::frame::footing(footed.and_then(|footed| footed.footing.as_ref()));
        crate::frame::scrolled(footed.map_or(0.0, |footed| footed.scroll_x));
    }
}

/// The table's active cell for `selection`, its columns drawn as `order`
/// says: its anchor, which the Row tab follows. A column's range picks no
/// row (its anchor's row is the first in view), so it leaves none: the Row
/// tab says none is selected.
#[cfg(target_family = "wasm")]
fn active_of(
    selection: Option<seiza_tall_table::TallTableSelection>,
    order: &[usize],
) -> Option<ActiveCell> {
    let selection = selection?;
    if matches!(
        selection,
        seiza_tall_table::TallTableSelection::Columns { .. }
    ) {
        return None;
    }
    let (row, place) = selection.anchor();
    Some(ActiveCell {
        row,
        column: order.get(place).copied().unwrap_or(place),
    })
}

/// Each column's width as drawn, by index.
#[cfg(target_family = "wasm")]
fn drawn_widths(table: &Entity<RowTable>, cx: &App) -> Vec<f32> {
    let table = table.read(cx);
    (0..table.columns().len())
        .map(|index| table.column_width(index).map_or(0.0, f32::from))
        .collect()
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
            self.recheck_find(cx);
        }
        #[cfg(target_family = "wasm")]
        self.hear_refused(cx);
        #[cfg(target_family = "wasm")]
        self.say_owed();
        self.publish(window, cx);
        self.publish_view();
        #[cfg(target_family = "wasm")]
        {
            self.question_outlived();
            self.sync_nesting(cx);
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
            self.sync_export(cx);
            self.sync_fetch(cx);
            self.publish_built(cx);
            self.publish_views();
        }
        // After the profiles' sync: the bar's column lines are of the rows
        // it has just read for.
        self.publish_catalog(cx);
        self.publish_frame(cx);
        #[cfg(target_family = "wasm")]
        self.keep_soon(cx);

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

/// Whether the frame's line, about `about` and view `view`, stays when
/// view `shown` is shown: a line about another view's rows (a refusal, no
/// row matching) goes, since it no longer says what's on screen; one that
/// names no view (said in a closed view's place) stays.
#[cfg(any(target_family = "wasm", test))]
fn outlives_switch(
    about: About,
    view: Option<crate::views::ViewId>,
    shown: crate::views::ViewId,
) -> bool {
    !(matches!(
        about,
        About::Refused | About::Back | About::NoRows | About::Down
    ) && view.is_some_and(|view| view != shown))
}

#[cfg(test)]
mod line_tests {
    use super::{About, NOTICES, Notice, outlives_switch};

    #[test]
    fn a_refusal_goes_with_the_next_action_and_one_that_action_said_stays() {
        let notice = |about| Notice::new("Said.".to_owned().into(), true, about);
        let before = [About::Click, About::Copy, About::Refused, About::Back].map(notice);
        let waits = [About::Fetch, About::StopExport, About::Down, About::Ended].map(notice);
        let last = NOTICES.get();
        let after = notice(About::Click);
        assert!(before.iter().all(|notice| notice.answered(last)));
        assert!(!waits.iter().any(|notice| notice.answered(last)));
        assert!(!after.answered(last));
    }

    #[test]
    fn an_exports_end_keeps_the_recoverys_notice_and_no_other_by_its_tone() {
        let notice = |text: &str, about| Notice::new(text.to_owned().into(), false, about);
        assert!(notice("DuckDB stopped.", About::Recovered).outlives_export());
        assert!(notice("DuckDB is starting again.", About::Down).outlives_export());
        // A way on: its button.
        assert!(notice("Stopped reading.", About::ReadStopped).outlives_export());
        // The views' ceiling is drawn in the recovery's tone, and is a
        // refusal like any other.
        let ceiling = notice(crate::views::FULL, About::Click);
        assert_eq!(ceiling.view().tone, "accent");
        assert!(!ceiling.outlives_export());
        assert!(!notice("Couldn't sort.", About::Refused).outlives_export());
    }

    fn said(text: &str, about: About) -> Notice {
        Notice::new(text.to_owned().into(), about == About::Ended, about)
    }

    #[test]
    fn what_a_loads_end_says_is_one_notice_each_part_cleared_by_itself() {
        const KEPT: About = About::Kept(crate::written::keep::FORGET_IT);
        // The end, its late columns, a kept view that doesn't fit, and a
        // link's words, the end first whatever came first.
        let late = said("Late.", About::File).ending().beside(None);
        let both = said("Cut.", About::Ended).ending().beside(Some(late));
        let three = said("Unfit.", KEPT).ending().beside(Some(both));
        let all = said("Link.", About::File).ending().beside(Some(three));
        assert_eq!(all.text.as_ref(), "Cut. Late. Unfit. Link.");
        let view = all.view();
        assert_eq!((view.tone, view.forget), ("error", true));
        assert_eq!(view.button.as_deref(), Some("Forget it"));

        // "Forget it" leaves the damage said, under the same number.
        let id = all.id;
        let forgot = all.clone().without(|part| part.about == KEPT).unwrap();
        assert_eq!(forgot.text.as_ref(), "Cut. Late. Link.");
        assert_eq!((forgot.id, forgot.view().button), (id, None));
        assert_eq!(forgot.view().tone, "error");

        // A correction clears the end and leaves the button.
        let corrected = all.without(|part| part.about == About::Ended).unwrap();
        assert_eq!(corrected.text.as_ref(), "Late. Unfit. Link.");
        assert_eq!(
            (corrected.view().tone, corrected.view().forget),
            ("plain", true)
        );

        // Its read's own end joins what's left; the same kind is replaced.
        let again = said("Bad line.", About::Ended)
            .ending()
            .beside(Some(corrected));
        let again = said("Cut.", About::Ended).ending().beside(Some(again));
        assert_eq!(again.text.as_ref(), "Cut. Late. Unfit. Link.");
        assert!(said("Cut.", About::Ended).without(|_| true).is_none());
    }

    #[test]
    fn an_end_keeps_what_waits_on_the_visitor_and_the_recoverys_words() {
        let offer = said("Open it?", About::Link(true));
        let end = said("Cut.", About::Ended).ending().beside(Some(offer));
        assert_eq!(end.text.as_ref(), "Cut. Open it?");
        assert!(end.view().link && end.view().button.is_some());
        let late = said("Late.", About::File).ending();
        assert_eq!(
            late.beside(Some(end.clone())).text.as_ref(),
            "Cut. Late. Open it?"
        );
        let taken = end.without(|part| part.about == About::Link(true)).unwrap();
        assert_eq!(taken.text.as_ref(), "Cut.");
        assert!(taken.about == About::Ended && !taken.view().link);

        // DuckDB's stop, whichever is said first.
        for (first, then) in [
            (About::Recovered, About::Ended),
            (About::Ended, About::Recovered),
        ] {
            let words = |about| match about {
                About::Ended => said("Cut.", about).ending(),
                _ => said("Back.", about),
            };
            let both = words(then).beside(Some(words(first)));
            assert_eq!(both.text.as_ref(), "Cut. Back.");
            assert!(both.outlives_export());
        }

        // The end of the views' database leaves what waits on the visitor
        // its button, the export's question among it.
        for about in [About::Recovered, About::Unkept] {
            let ended = said("Ran out.", about).beside(Some(said("Stop it?", About::StopExport)));
            assert_eq!(ended.text.as_ref(), "Stop it? Ran out.");
            assert!(ended.about == About::StopExport);
            assert_eq!(ended.view().button.as_deref(), Some(super::STOP_EXPORT));
            let answered = ended.without(|part| part.about == About::StopExport);
            assert!(answered.unwrap().about == about);
            let offered = said("Ran out.", about).beside(Some(said("Open?", About::Link(true))));
            assert!(offered.view().link);
        }
        let end = said("Cut.", About::Ended).ending();
        let end = end.beside(Some(said("Stop it?", About::StopExport)));
        assert_eq!(end.text.as_ref(), "Cut.");
        // An export's end leaves "Restart DuckDB" up, one end at a time.
        let unkept = said("No room.", About::Unkept);
        let saved = said("Saved a.", About::Export).beside(Some(unkept));
        let saved = said("Saved b.", About::Export).beside(Some(saved));
        assert_eq!(saved.text.as_ref(), "No room. Saved b.");
        assert!(saved.about == About::Unkept && saved.view().restart);

        // An ordinary refusal, or an end said long since, is replaced.
        for old in [
            said("Couldn't sort.", About::Refused),
            said("Cut.", About::Ended).ending().settled(),
        ] {
            let next = said("Late.", About::File).ending().beside(Some(old));
            assert_eq!(next.text.as_ref(), "Late.");
        }
    }

    #[test]
    fn each_words_are_said_once_by_the_kept_views_region() {
        let end = said("Cut.", About::Ended).ending();
        let mut two = said("Unfit.", About::File).ending().beside(Some(end));
        assert_eq!(two.hush(), ["Cut.", "Unfit."]);
        let mut three = said("Link.", About::File).ending().beside(Some(two));
        assert!(three.quiet);
        assert_eq!(three.hush(), ["Link."]);
    }

    #[test]
    fn a_line_about_another_views_rows_goes_when_one_is_shown() {
        // A view with no matching rows, then one with rows shown: its
        // "No row matches" goes, as a refusal's does.
        assert!(!outlives_switch(About::NoRows, Some(1), 0));
        assert!(!outlives_switch(About::Refused, Some(1), 0));
        assert!(!outlives_switch(About::Back, Some(1), 0));
        // Shown again, or said in a closed view's place: it stays.
        assert!(outlives_switch(About::NoRows, Some(0), 0));
        assert!(outlives_switch(About::Refused, None, 0));
        // Lines not about a view's rows aren't the switch's.
        assert!(outlives_switch(About::Click, Some(1), 0));
    }
}

/// The address a remote source's open is allowed by in the ledger
/// (`crate::consent::Step::Open`): the URL it fetches. None for a file
/// from the device.
#[cfg(target_family = "wasm")]
pub(super) fn address_of(source: &crate::sources::FileSource) -> Option<String> {
    match source {
        crate::sources::FileSource::Url(url) => Some(url.clone()),
        crate::sources::FileSource::Remote(remote) => Some(remote.url.clone()),
        crate::sources::FileSource::File(_) => None,
    }
}
