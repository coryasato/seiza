//! What Tycho registers with the engine through calls of its own, the Rust
//! half of `web/src/engine/calls.ts`: a dropped Parquet file with its reads
//! counted, a URL's file with its host asked first ([`Remote`], its
//! [`RemoteFacts`], its [`Refusal`]), and a file of the browser's storage
//! for a query to write ([`register_writable`]). The engine's own
//! `register_file` takes a `File` or an address and asks nothing; each of
//! these adds what a plugin of Tycho's does in DuckDB's worker
//! (`web/src/engine/plugins.ts`), and is sent through the engine's
//! `Engine::host_call`, which refuses it while the engine is down and
//! hears a stop through it. A CSV's chunks are registered with the
//! engine's own call (`csv.rs`): nothing counts them.

use std::fmt;

/// Whether DuckDB's read of a registered file was refused, by its host or
/// by the browser, rather than its bytes being bad: a range that failed, or
/// a file it couldn't size as it opened it, which DuckDB tells as no file
/// of that name, or as one that failed to open.
pub fn read_refused(error: &seiza_duckdb::EngineError) -> bool {
    use seiza_duckdb::EngineError;
    (error.is_read_failure() && !error.is_misread())
        || matches!(error, EngineError::Engine(message)
            if ["No files found that match the pattern", "Failed to open file"]
                .iter()
                .any(|words| message.contains(words)))
}

/// The status a read counter keeps of the last read refused, 0 where no
/// answer came (`web/src/engine/reads.ts`).
pub fn status_kept(kept: i64) -> Option<u16> {
    u16::try_from(kept).ok().filter(|status| *status != 0)
}

/// Why a URL was refused as it was registered, as far as a page can tell
/// (`web/src/engine/remote.ts`, `RemoteRefusalKind`).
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
    /// From the page's error: its `kind`, and its `status` where it has
    /// one. None for a kind this crate doesn't know, which then reads as
    /// the engine's error with its message.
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

/// Why a registration didn't answer.
#[derive(Debug, Clone, PartialEq)]
pub enum Unregistered {
    /// The engine's: DuckDB's own failure, a stop, the open given up
    /// (`Cancelled`), or the engine down.
    Engine(seiza_duckdb::EngineError),
    /// A URL's host can't be read by range, before anything is registered.
    /// `crate::remote` words it.
    Host(Refusal),
}

impl fmt::Display for Unregistered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Engine(error) => write!(f, "{error}"),
            Self::Host(refusal) => write!(f, "{refusal}"),
        }
    }
}

impl Unregistered {
    /// The engine's error, if it is one: what tells a stop.
    pub fn engine(&self) -> Option<&seiza_duckdb::EngineError> {
        match self {
            Self::Engine(error) => Some(error),
            Self::Host(_) => None,
        }
    }
}

#[cfg(target_family = "wasm")]
pub use web::{
    Calls, FileInfo, FileSource, GiveUp, ReadCounter, Remote, RemoteFacts, fetch_xlsx,
    open_workbook, open_writer, register_file, register_writable, set_calls,
};

#[cfg(target_family = "wasm")]
mod web {
    use std::cell::RefCell;

    use js_sys::{Promise, Uint8Array};
    use seiza_duckdb::{Engine, EngineError, HostCallError};
    use wasm_bindgen::prelude::*;

    use super::{Refusal, Unregistered};

    #[wasm_bindgen]
    extern "C" {
        /// The page's side (`web/src/main.ts`, `calls`): Tycho's own calls
        /// that reach DuckDB's worker.
        #[derive(Clone)]
        pub type Calls;

        #[wasm_bindgen(method, catch, js_name = registerCounted)]
        fn register_counted(
            this: &Calls,
            name: &str,
            file: &web_sys::File,
        ) -> Result<Promise, JsValue>;

        #[wasm_bindgen(method, catch, js_name = registerRemote)]
        fn register_remote(this: &Calls, name: &str, source: &JsValue) -> Result<Promise, JsValue>;

        #[wasm_bindgen(method, catch, js_name = registerWritable)]
        fn register_writable(this: &Calls, name: &str, path: &str) -> Result<Promise, JsValue>;

        /// No call to the engine: a workbook opened in its reader's own
        /// worker (`web/src/xlsx/book.ts`).
        #[wasm_bindgen(method, catch, js_name = openWorkbook)]
        fn open_workbook(
            this: &Calls,
            file: &web_sys::File,
            signal: Option<web_sys::AbortSignal>,
        ) -> Result<Promise, JsValue>;

        #[wasm_bindgen(method, catch, js_name = fetchXlsx)]
        fn fetch_xlsx(this: &Calls) -> Result<Promise, JsValue>;

        /// Its rows come from DuckDB's worker, by a query sent apart.
        #[wasm_bindgen(method, catch, js_name = openWriter)]
        fn open_writer(
            this: &Calls,
            path: Option<&str>,
            names: Vec<String>,
            kinds: &str,
            large: bool,
            sizes: bool,
            signal: Option<web_sys::AbortSignal>,
        ) -> Result<Promise, JsValue>;

        type JsFileInfo;

        #[wasm_bindgen(method, getter)]
        fn name(this: &JsFileInfo) -> String;

        #[wasm_bindgen(method, getter)]
        fn size(this: &JsFileInfo) -> Option<f64>;

        #[wasm_bindgen(method, getter, js_name = bytesRead)]
        fn bytes_read(this: &JsFileInfo) -> Option<js_sys::BigInt64Array>;

        #[wasm_bindgen(method, getter)]
        fn remote(this: &JsFileInfo) -> Option<JsRemoteFacts>;

        type JsRemoteFacts;

        #[wasm_bindgen(method, getter, js_name = lastModified)]
        fn last_modified(this: &JsRemoteFacts) -> Option<String>;

        #[wasm_bindgen(method, getter)]
        fn head(this: &JsRemoteFacts) -> Uint8Array;

        #[wasm_bindgen(method, getter)]
        fn tail(this: &JsRemoteFacts) -> Uint8Array;

        /// `Atomics.load` with a number index. js-sys's `load_bigint` passes the
        /// index as a BigInt, which `Atomics.load` rejects.
        #[wasm_bindgen(js_namespace = Atomics, js_name = load)]
        fn atomics_load(array: &js_sys::BigInt64Array, index: u32) -> JsValue;
    }

    /// The name of the error `registerRemote` rejects with when a URL's
    /// host can't be read by range (`REMOTE_REFUSED` in
    /// `web/src/engine/remote.ts`).
    const REMOTE_REFUSED: &str = "RemoteRefused";

    thread_local! {
        /// The page's calls, set once as the app starts.
        static CALLS: RefCell<Option<Calls>> = const { RefCell::new(None) };
    }

    /// Takes the page's calls (`crate::start`).
    pub fn set_calls(calls: Calls) {
        CALLS.set(Some(calls));
    }

    /// One of the page's calls, as the promise `Engine::host_call` sends:
    /// a throw before it returns, or no calls given, is its rejection.
    fn call(send: impl FnOnce(&Calls) -> Result<Promise, JsValue>) -> Promise {
        let sent = CALLS.with_borrow(|calls| match calls {
            Some(calls) => send(calls),
            None => Err(js_sys::Error::new("the page gave no engine calls").into()),
        });
        sent.unwrap_or_else(|thrown| Promise::reject(&thrown))
    }

    /// What to register, to read: a dropped file, or a URL, on any origin
    /// ([`Remote`]). A file to write is [`register_writable`]'s.
    #[derive(Clone)]
    pub enum FileSource {
        File(web_sys::File),
        Remote(Remote),
    }

    /// A URL to read by range (`web/src/engine/remote.ts`, `RemoteSource`).
    #[derive(Clone)]
    pub struct Remote {
        pub url: String,
        /// How long the host may take to answer what registering asks of
        /// it, in milliseconds, before [`Refusal::TimedOut`]; the page's
        /// own (30 s) when None.
        pub wait_ms: Option<u32>,
        /// Gives the open up ([`GiveUp::now`]).
        pub give_up: Option<GiveUp>,
    }

    /// The way to give a URL's open up: [`register_file`] then answers
    /// `EngineError::Cancelled` and the name is left unregistered,
    /// whenever it lands. For an open replaced by another, or a visitor's
    /// Cancel.
    #[derive(Clone)]
    pub struct GiveUp(web_sys::AbortController);

    impl GiveUp {
        /// None only where the browser has no `AbortController` (none Tycho
        /// supports).
        pub fn new() -> Option<Self> {
            web_sys::AbortController::new().ok().map(Self)
        }

        pub fn now(&self) {
            self.0.abort();
        }

        /// Gives it up as what this answers is dropped, unless it's kept.
        pub fn on_drop() -> OnDrop {
            OnDrop(Self::new())
        }

        /// What the page hears it by.
        pub fn signal(&self) -> web_sys::AbortSignal {
            self.0.signal()
        }
    }

    /// An open given up as this is dropped ([`GiveUp::on_drop`]): held across
    /// the wait for it, so a task dropped meanwhile leaves nothing running.
    pub struct OnDrop(Option<GiveUp>);

    impl OnDrop {
        /// What the page hears it by.
        pub fn signal(&self) -> Option<web_sys::AbortSignal> {
            self.0.as_ref().map(GiveUp::signal)
        }

        /// It answered: nothing is given up.
        pub fn keep(mut self) {
            self.0 = None;
        }
    }

    impl Drop for OnDrop {
        fn drop(&mut self) {
            if let Some(give_up) = &self.0 {
                give_up.now();
            }
        }
    }

    /// The page's open of the workbook `file` (`crate::xlsx::Book`), given up
    /// by `signal`.
    pub fn open_workbook(file: &web_sys::File, signal: Option<web_sys::AbortSignal>) -> Promise {
        call(|calls| calls.open_workbook(file, signal))
    }

    /// The module that reads and writes a workbook, fetched if it isn't in.
    pub fn fetch_xlsx() -> Promise {
        call(Calls::fetch_xlsx)
    }

    /// The page's writer of a workbook (`crate::export::xlsx::Writer`), given
    /// up by `signal`.
    pub fn open_writer(
        path: Option<&str>,
        names: Vec<String>,
        kinds: &str,
        (large, sizes): (bool, bool),
        signal: Option<web_sys::AbortSignal>,
    ) -> Promise {
        call(|calls| calls.open_writer(path, names, kinds, large, sizes, signal))
    }

    /// What a registration reports back.
    #[derive(Debug, Clone)]
    pub struct FileInfo {
        pub name: String,
        /// Bytes: a `File`'s own, or a URL's as its host answered (a host
        /// that gives none is refused).
        pub size: Option<u64>,
        /// How much of it DuckDB has read, live.
        pub bytes_read: Option<ReadCounter>,
        /// A URL's facts; None for a dropped file.
        pub remote: Option<RemoteFacts>,
    }

    /// What registering a URL read of its file as it asked its host.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct RemoteFacts {
        /// The host's `Last-Modified`, as sent; None where it sends none.
        /// With the size, how a file replaced is noticed.
        pub modified: Option<String>,
        /// The file's first bytes (16, or all of a shorter file) and its
        /// last eight: enough to tell what the file is before DuckDB is
        /// asked.
        pub head: Vec<u8>,
        pub tail: Vec<u8>,
    }

    /// The bytes DuckDB has read from one registered file, counted inside
    /// its worker as they arrive (`web/src/engine/reads.ts`): a URL's range
    /// responses, or a dropped file's slices. Read with `Atomics.load`, so
    /// reading it is no call.
    #[derive(Debug, Clone)]
    pub struct ReadCounter {
        counter: js_sys::BigInt64Array,
        /// What earlier registrations of the same file read (see
        /// [`ReadCounter::continuing`]).
        base: u64,
    }

    impl ReadCounter {
        pub fn get(&self) -> u64 {
            self.base
                + i64::try_from(atomics_load(&self.counter, 0))
                    .map_or(0, |bytes| bytes.max(0) as u64)
        }

        /// Whether a read of the file was refused under this registration's
        /// name, whichever query asked it (a page, a build, a profile).
        pub fn refused(&self) -> bool {
            i64::try_from(atomics_load(&self.counter, 1)).is_ok_and(|reads| reads > 0)
        }

        /// What the host answered the last read refused; none where no
        /// answer came, or none was refused.
        pub fn refused_status(&self) -> Option<u16> {
            super::status_kept(i64::try_from(atomics_load(&self.counter, 2)).ok()?)
        }

        /// This counter, for a file registered again: it counts on from
        /// what `before` (the last registration's, which stops counting)
        /// read.
        pub fn continuing(self, before: &ReadCounter) -> Self {
            Self {
                base: before.get(),
                ..self
            }
        }
    }

    /// A rejection that isn't the engine's own, read: a URL's refusal by
    /// its kind, anything else as the engine's error in its own words.
    fn rejected(value: JsValue) -> Unregistered {
        let Some(error) = value.dyn_ref::<js_sys::Error>() else {
            return Unregistered::Engine(EngineError::Engine(
                value
                    .as_string()
                    .unwrap_or_else(|| "unknown engine error".into()),
            ));
        };
        if error.name() == REMOTE_REFUSED {
            let field = |key: &str| js_sys::Reflect::get(error, &JsValue::from_str(key)).ok();
            let kind = field("kind").and_then(|kind| kind.as_string());
            let status = field("status")
                .and_then(|status| status.as_f64())
                .map(|status| status as u16);
            if let Some(refusal) = Refusal::parse(kind.as_deref().unwrap_or_default(), status) {
                return Unregistered::Host(refusal);
            }
        }
        Unregistered::Engine(EngineError::Engine(error.message().into()))
    }

    fn unregistered(error: HostCallError) -> Unregistered {
        match error {
            HostCallError::Engine(error) => Unregistered::Engine(error),
            HostCallError::Rejected(value) => rejected(value),
        }
    }

    /// Makes `source` readable from SQL as `name`, its reads counted. Files
    /// are read lazily, never copied whole. A URL's host is asked first
    /// what DuckDB's worker will ask and for the file's two ends: one that
    /// can't be read by range is refused here ([`Unregistered::Host`]),
    /// with nothing registered.
    pub fn register_file(
        engine: &Engine,
        name: &str,
        source: FileSource,
    ) -> impl Future<Output = Result<FileInfo, Unregistered>> + 'static {
        let sent = engine.host_call(|| match source {
            FileSource::File(file) => call(|calls| calls.register_counted(name, &file)),
            FileSource::Remote(remote) => {
                let source = js_sys::Object::new();
                let set = |key: &str, value: JsValue| {
                    let _ = js_sys::Reflect::set(&source, &JsValue::from_str(key), &value);
                };
                set("url", JsValue::from(remote.url));
                if let Some(wait) = remote.wait_ms {
                    set("waitMs", JsValue::from(wait));
                }
                if let Some(give_up) = remote.give_up {
                    set("signal", give_up.0.signal().into());
                }
                call(|calls| calls.register_remote(name, &source))
            }
        });
        async move {
            let info: JsFileInfo = sent.await.map_err(unregistered)?.unchecked_into();
            Ok(FileInfo {
                name: info.name(),
                size: info.size().map(|size| size as u64),
                bytes_read: info
                    .bytes_read()
                    .map(|counter| ReadCounter { counter, base: 0 }),
                remote: info.remote().map(|facts| RemoteFacts {
                    modified: facts.last_modified(),
                    head: facts.head().to_vec(),
                    tail: facts.tail().to_vec(),
                }),
            })
        }
    }

    /// Makes a file of the origin's private file system writable from SQL
    /// as `name`: `path` is the file's from the storage's root
    /// (`<dir>/<file>`), one the page has made, and DuckDB's worker opens
    /// it there itself, since Safari won't post a handle to a worker
    /// (`web/src/engine/storage.ts`). A `COPY … TO '<name>' (…,
    /// USE_TMP_FILE false)` then writes it in place, outside DuckDB's
    /// memory; without the option the `COPY` answers and the file stays
    /// empty. The file is the page's, to make and to remove, and it keeps
    /// a handle of its own to read it by. DuckDB's worker holds the file
    /// open, exclusively, from this call until the engine's `drop_file`; a
    /// path with an empty, `.`, or `..` part, or with no file there, is
    /// refused.
    pub fn register_writable(
        engine: &Engine,
        name: &str,
        path: &str,
    ) -> impl Future<Output = Result<(), EngineError>> + 'static {
        let sent = engine.host_call(|| call(|calls| calls.register_writable(name, path)));
        async move {
            match sent.await.map_err(unregistered) {
                Ok(_) => Ok(()),
                Err(Unregistered::Engine(error)) => Err(error),
                Err(Unregistered::Host(refusal)) => Err(EngineError::Engine(refusal.to_string())),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_kept_status_is_none_where_no_answer_came() {
        assert_eq!(status_kept(403), Some(403));
        assert_eq!(status_kept(0), None);
        assert_eq!(status_kept(-1), None);
    }

    /// A refusal is the host's or the browser's; Thrift's words may be the
    /// file's own bytes, and a query's error is neither.
    #[test]
    fn a_read_refused_is_told_from_a_file_misread() {
        use seiza_duckdb::EngineError;
        let refused = |words: &str| super::read_refused(&EngineError::Engine(words.into()));
        assert!(refused(
            "Error: Range request for http://x failed with error: TimeoutError"
        ));
        assert!(refused(
            "IO Error: No files found that match the pattern \"tycho/url-1-r2.parquet\""
        ));
        assert!(refused(
            "Invalid Error: Opening file 'tycho/url-1.parquet' failed with error: Failed to open file: tycho/url-1.parquet"
        ));
        assert!(!refused("Invalid Error: don't know what type: "));
        assert!(!refused("Binder Error: no column"));
        assert!(!super::read_refused(&EngineError::Cancelled));
    }

    use super::*;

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
            Unregistered::Host(Refusal::Status(404)).to_string(),
            "the file's host answered 404 where a byte range (206) was asked"
        );
    }

    #[test]
    fn a_refusal_is_no_read_failure_and_no_stop() {
        // What the engine's own test held of `EngineError::Remote`: a
        // host's refusal is never the engine's error, so registering again
        // under a new name isn't tried for it.
        let refused = Unregistered::Host(Refusal::Network);
        assert_eq!(refused.engine(), None);
        let stopped = Unregistered::Engine(seiza_duckdb::EngineError::Stopped("gone".into()));
        assert!(matches!(
            stopped.engine(),
            Some(seiza_duckdb::EngineError::Stopped(_))
        ));
    }
}
