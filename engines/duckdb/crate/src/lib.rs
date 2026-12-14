//! DuckDB-Wasm for GPUI apps: the engine as the UI sees it (its load status
//! and errors), the Arrow IPC reader for its results, and (on the web) the
//! client that queries it through `@seiza/duckdb`'s bridge
//! (`engines/duckdb/web/`).
//!
//! It knows no app and doesn't depend on `seiza`: what the host shows about
//! the engine's load (panel rows, marks) comes from [`EngineEvent`]s.
//!
//! The `tall-table` feature makes it a `seiza-tall-table` source
//! ([`tall_table`]): query results as pages of rows, and registered Parquet
//! files read a page at a time; and a source's rows filtered and sorted in
//! DuckDB ([`view`]), searched with `find`.

use std::fmt;

use gpui_kit::{Global, SharedString};

mod answer;
pub mod arrow;
#[cfg(target_family = "wasm")]
mod bridge;
pub mod sql;
#[cfg(feature = "tall-table")]
pub mod tall_table;
#[cfg(feature = "tall-table")]
pub mod view;

pub use answer::{Answer, Answered};
use arrow::DecodeError;

#[cfg(target_family = "wasm")]
pub use bridge::{
    Bridge, ENGINE_READY_MARK, ENGINE_START_MARK, Engine, FileInfo, FileSource, GiveUp,
    ReadCounter, Remote, RemoteFacts, RequestId, WARM_UP_SQL, init, retry, start, start_locked,
};

/// A host's lockdown of the engine: once it's on, no query reads or writes
/// anything but the files registered under one directory, and nothing
/// changes a setting, loads an extension, or attaches a database
/// (`docs/DECISIONS.md`, "Engine and bridge"). Off unless a host asks for
/// it ([`start_locked`]); the directory is the host's, since the engine
/// knows no app.
#[derive(Debug, Clone, PartialEq)]
pub struct Lockdown {
    directory: String,
    before: Vec<String>,
}

impl Lockdown {
    /// Allows reads and writes under `directory` alone: one name of ASCII
    /// letters, digits, `-`, or `_` (it's written into SQL and into paths).
    ///
    /// # Panics
    ///
    /// If `directory` is empty or holds any other character.
    pub fn new(directory: impl Into<String>) -> Self {
        let directory = directory.into();
        assert!(
            !directory.is_empty()
                && directory
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'),
            "a lockdown's directory is one plain name, not {directory:?}"
        );
        Self {
            directory,
            before: Vec::new(),
        }
    }

    /// Runs `sql` before the lock, after the Parquet extension has loaded:
    /// what the host can't send once it's on (an `ATTACH`, a `SET`). Each
    /// statement must be safe to run twice (`IF NOT EXISTS`): after a
    /// failure, Retry runs the steps that didn't finish again.
    pub fn before(mut self, sql: impl Into<String>) -> Self {
        self.before.push(sql.into());
        self
    }

    /// `name` inside the directory: what a host registers a file as.
    pub fn path(&self, name: &str) -> String {
        format!("{}/{name}", self.directory)
    }

    /// The statements that lock the engine, in order: the host's, then the
    /// three that lock it. `enable_external_access = false` alone would
    /// refuse every registered file too; `allowed_directories` lets the
    /// directory's through, and `lock_configuration` keeps any `SET` from
    /// undoing it. `LOAD` is refused once external access is off, so every
    /// extension loads before (the Parquet extension, by [`start_locked`]).
    pub fn steps(&self) -> Vec<String> {
        let mut steps = self.before.clone();
        steps.push(format!(
            "SET allowed_directories = [{}]",
            sql::string_literal(&format!("{}/", self.directory))
        ));
        steps.push("SET enable_external_access = false".into());
        steps.push("SET lock_configuration = true".into());
        steps
    }

    /// The query that reads the lock back after its last step, on every
    /// start: one row of `access` and `locked` (the two switches), and
    /// `directories`, whether DuckDB allows the directory and nothing else
    /// but its own temp directory, which it adds as external access goes
    /// off (`<temp_directory>/`, none when that's empty). `listed`, the
    /// allowed directories as text, is for the failure's words. Judged by
    /// [`Lockdown::judge`].
    pub fn read_back_sql(&self) -> String {
        format!(
            "SELECT current_setting('enable_external_access') AS access, \
             current_setting('lock_configuration') AS locked, \
             list_sort(current_setting('allowed_directories')) = list_sort(list_distinct([{}] || \
             CASE WHEN current_setting('temp_directory') = '' THEN [] \
             ELSE [rtrim(current_setting('temp_directory'), '/') || '/'] END)) AS directories, \
             array_to_string(current_setting('allowed_directories'), ', ') AS listed",
            sql::string_literal(&format!("{}/", self.directory))
        )
    }

    /// Whether [`Lockdown::read_back_sql`]'s row says the lock is on: its
    /// first three cells, in order, then `listed`. Anything but external
    /// access off, the configuration locked, and the directories as asked
    /// (a cell missing or of another type among them) is the reason the
    /// engine didn't lock.
    pub fn judge(
        access: Option<arrow::Value<'_>>,
        locked: Option<arrow::Value<'_>>,
        directories: Option<arrow::Value<'_>>,
        listed: Option<arrow::Value<'_>>,
    ) -> Result<(), String> {
        use arrow::Value;
        let read = |value: Option<Value<'_>>| match value {
            Some(Value::Bool(value)) => value.to_string(),
            Some(Value::Str(text)) => format!("[{text}]"),
            Some(Value::Null) => "null".into(),
            Some(other) => format!("{other:?}"),
            None => "nothing".into(),
        };
        let mut wrong = Vec::new();
        if access != Some(Value::Bool(false)) {
            wrong.push(format!("enable_external_access is {}", read(access)));
        }
        if locked != Some(Value::Bool(true)) {
            wrong.push(format!("lock_configuration is {}", read(locked)));
        }
        if directories != Some(Value::Bool(true)) {
            wrong.push(format!("allowed_directories is {}", read(listed)));
        }
        if wrong.is_empty() {
            Ok(())
        } else {
            Err(format!("the lockdown didn't hold: {}", wrong.join("; ")))
        }
    }
}

/// Whether DuckDB can take queries yet. The engine starts loading right after
/// the first frame, so the first frame always shows `Loading`. With a
/// [`Lockdown`], it's `Ready` only once the lockdown is on, so a host that
/// opens files only while `Ready` never opens one on an unlocked engine.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum EngineStatus {
    #[default]
    Loading,
    /// `ready_ms`: when the engine opened, in ms from `performance.timeOrigin`.
    Ready { ready_ms: f64 },
    /// It never opened: its code, worker, or wasm didn't load.
    Failed(SharedString),
    /// It opened, then its worker stopped (out of memory, say). Every
    /// registered file and query went with it.
    Stopped(SharedString),
}

impl EngineStatus {
    /// Failed or stopped: nothing answers until a retry.
    pub fn is_down(&self) -> bool {
        matches!(self, Self::Failed(_) | Self::Stopped(_))
    }
}

impl Global for EngineStatus {}

/// What the engine reports to its host, for its load steps and marks. Times
/// are in ms from `performance.timeOrigin`. Each start (and each retry)
/// reports `Loading`, then `Ready` or `Failed`; after `Ready`, exactly one of
/// `ParquetReady` or `ParquetFailed` for the prefetch, then, after a
/// `ParquetFailed`, a `ParquetReady` when a later load succeeds. With a
/// [`Lockdown`], the prefetch's event is followed by exactly one of `Locked`
/// or `LockFailed`. The host gets them through the handler it passes to
/// [`start`]; [`EngineStatus`] is the global to observe for what the UI says.
#[derive(Debug, Clone, PartialEq)]
pub enum EngineEvent {
    /// The warm-up query was sent, which starts the load.
    Loading { at: f64 },
    /// DuckDB is open: `started_ms` is when the JS side began loading it,
    /// `ready_ms` when it opened.
    Ready { started_ms: f64, ready_ms: f64 },
    /// It didn't open: its code, worker, or wasm didn't load.
    Failed { started_ms: f64, at: f64 },
    /// The Parquet extension loaded and its metadata cache is on: the
    /// prefetch after [`EngineEvent::Ready`], or a later caller's
    /// [`Engine::load_parquet`] after the prefetch failed.
    /// After a [`retry`] on a worker that had it loaded (a failed lockdown
    /// step), `at` is this start's ready time.
    ParquetReady { at: f64 },
    /// The prefetch couldn't load the Parquet extension. The next
    /// `load_parquet` tries again.
    ParquetFailed { at: f64 },
    /// The [`Lockdown`] is on: [`EngineStatus::Ready`] is set with it.
    Locked { at: f64 },
    /// The [`Lockdown`] couldn't finish: the Parquet extension didn't load
    /// or one of its statements failed ([`EngineStatus::Failed`] is set, and
    /// [`retry`] runs what didn't finish again), or the worker stopped under
    /// it ([`EngineStatus::Stopped`], and [`retry`] starts over on a new one).
    LockFailed { at: f64 },
}

/// Why a bridge call didn't produce a result.
#[derive(Debug, Clone, PartialEq)]
pub enum EngineError {
    /// `cancel` was called for this request.
    Cancelled,
    /// DuckDB, the worker, or the network reported an error.
    Engine(String),
    /// The result bytes weren't a readable Arrow IPC stream.
    Decode(DecodeError),
    /// DuckDB's worker stopped after it had loaded. Sets
    /// [`EngineStatus::Stopped`].
    Stopped(String),
    /// A URL's host can't be read by range: `register_file`'s answer for a
    /// URL, before anything is registered. The host of the engine words it.
    Remote(Refusal),
}

/// Why a URL was refused as it was registered, as far as a page can tell
/// (`web/src/engine.ts`, `RemoteRefusalKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// A request threw, and the browser gives a page no reason: a host that
    /// isn't there, a network that's down, and a host that allows no other
    /// origin all read alike.
    Network,
    /// The host answered with this status where a byte range (a 206) was
    /// asked: a 403, a 404, a 416, a 200 that ignored the range.
    Status(u16),
    /// The same, its answer an HTML page where a file was asked.
    Page(u16),
    /// The host answers ranges but gives the file's size neither way (its
    /// ranged `HEAD` isn't a 206, its `Content-Range` isn't exposed).
    Unsized,
    /// The host didn't answer within the wait.
    TimedOut,
}

impl Refusal {
    /// From the bridge's error: its `kind`, and its `status` where it has
    /// one. None for a kind this crate doesn't know (a newer JS side),
    /// which then reads as an [`EngineError::Engine`] with its message.
    pub fn parse(kind: &str, status: Option<u16>) -> Option<Self> {
        match (kind, status) {
            ("network", _) => Some(Self::Network),
            ("status", Some(status)) => Some(Self::Status(status)),
            ("page", Some(status)) => Some(Self::Page(status)),
            ("unsized", _) => Some(Self::Unsized),
            ("timeout", _) => Some(Self::TimedOut),
            _ => None,
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network => f.write_str(
                "the request failed: the file's host can't be reached, or doesn't allow other sites to read it",
            ),
            Self::Status(status) => write!(
                f,
                "the file's host answered {status} where a byte range (206) was asked"
            ),
            Self::Page(status) => write!(
                f,
                "the file's host answered {status} with an HTML page where a file was asked"
            ),
            Self::Unsized => f.write_str(
                "the file's host gives no size: its ranged HEAD isn't a 206 and its Content-Range isn't exposed",
            ),
            Self::TimedOut => f.write_str("the file's host didn't answer in time"),
        }
    }
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("cancelled"),
            Self::Engine(message) => f.write_str(message),
            Self::Decode(error) => write!(f, "{error}"),
            Self::Stopped(message) => write!(f, "the engine stopped ({message})"),
            Self::Remote(refusal) => write!(f, "{refusal}"),
        }
    }
}

impl std::error::Error for EngineError {}

impl EngineError {
    /// Whether DuckDB failed to read the file's bytes, which registering it
    /// again under a new name can fix: a failed HTTP range read, the Thrift
    /// errors every later read of those bytes gives under the old name,
    /// or a dropped file the browser can no longer read. Not a query
    /// or decode error, nor a stopped engine: registering again can't help.
    pub fn is_read_failure(&self) -> bool {
        const SIGNS: [&str; 4] = [
            "Range request for",
            "TProtocolException",
            "NotReadableError",
            "NotFoundError",
        ];
        matches!(self, Self::Engine(message) if SIGNS.iter().any(|sign| message.contains(sign)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_failures_are_told_apart() {
        let engine = |message: &str| EngineError::Engine(message.into());
        assert!(engine("Invalid Error: Error: Range request for http://x/data/a.parquet failed with error: NetworkError").is_read_failure());
        assert!(engine("Invalid Error: TProtocolException: Invalid data").is_read_failure());
        assert!(engine("NotReadableError: The requested file could not be read").is_read_failure());
        assert!(!engine("Binder Error: column \"x\" not found").is_read_failure());
        assert!(!EngineError::Stopped("Range request for".into()).is_read_failure());
        assert!(!EngineError::Cancelled.is_read_failure());
        assert!(!EngineError::Remote(Refusal::Network).is_read_failure());
    }

    #[test]
    fn a_urls_refusal_is_read_by_its_kind() {
        assert_eq!(Refusal::parse("network", None), Some(Refusal::Network));
        assert_eq!(
            Refusal::parse("status", Some(403)),
            Some(Refusal::Status(403))
        );
        assert_eq!(Refusal::parse("page", Some(200)), Some(Refusal::Page(200)));
        assert_eq!(Refusal::parse("unsized", None), Some(Refusal::Unsized));
        assert_eq!(Refusal::parse("timeout", None), Some(Refusal::TimedOut));
        // A status with none given, and a kind of a newer JS side.
        assert_eq!(Refusal::parse("status", None), None);
        assert_eq!(Refusal::parse("redirected", None), None);
        // Its words never hold an address.
        assert_eq!(
            EngineError::Remote(Refusal::Status(404)).to_string(),
            "the file's host answered 404 where a byte range (206) was asked"
        );
    }

    #[test]
    fn a_lockdown_runs_the_hosts_sql_then_locks() {
        let lockdown = Lockdown::new("app").before("ATTACH IF NOT EXISTS ':memory:' AS t");
        assert_eq!(lockdown.path("file-1.parquet"), "app/file-1.parquet");
        assert_eq!(
            lockdown.steps(),
            [
                "ATTACH IF NOT EXISTS ':memory:' AS t",
                "SET allowed_directories = ['app/']",
                "SET enable_external_access = false",
                "SET lock_configuration = true",
            ]
        );
    }

    #[test]
    fn a_lockdown_is_read_back_before_it_counts() {
        use crate::arrow::Value::{Bool, Str};
        let sql = Lockdown::new("app").read_back_sql();
        assert!(sql.contains("list_distinct(['app/']"), "{sql}");
        let listed = Some(Str(".tmp/, app/"));
        assert_eq!(
            Lockdown::judge(
                Some(Bool(false)),
                Some(Bool(true)),
                Some(Bool(true)),
                listed
            ),
            Ok(())
        );
        // A switch left on, the configuration unlocked, a wider directory list:
        // each is named.
        assert_eq!(
            Lockdown::judge(
                Some(Bool(true)),
                Some(Bool(false)),
                Some(Bool(false)),
                Some(Str(".tmp/, /, app/"))
            ),
            Err("the lockdown didn't hold: enable_external_access is true; \
                 lock_configuration is false; allowed_directories is [.tmp/, /, app/]"
                .into())
        );
        // A missing row or a cell of another type is no lock.
        assert!(Lockdown::judge(None, None, None, None).is_err());
        assert!(
            Lockdown::judge(
                Some(Str("false")),
                Some(Bool(true)),
                Some(Bool(true)),
                listed
            )
            .is_err()
        );
    }

    #[test]
    #[should_panic(expected = "one plain name")]
    fn a_lockdowns_directory_is_one_plain_name() {
        Lockdown::new("app/../x");
    }
}
