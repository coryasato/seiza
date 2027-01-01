//! The Engine tab's Connections section, in words: what the browser
//! enforces, then what was counted (`docs/DECISIONS.md`, "Scope",
//! 2026-12-16, "The section's words and figures…" and the Trust entries
//! beside it; the design canvas's Trust 1 to 10).
//!
//! The page collects (its Resource Timing, DuckDB's worker's through the
//! engine's `watch`, the refusals, the storage's files: `web/src/trust.ts`)
//! and hands the app [`Counts`] in one call at most once a frame
//! (`frame::web::page_counts`); [`Trust`] keeps them, and [`Trust::view`]
//! writes every word, which the workbench publishes with the frame
//! ([`TrustView`]). Pure: natively tested.

use serde::{Deserialize, Serialize};

use crate::dataset::format_count;
use crate::holds::size_text;
use crate::written::keep::{LIMIT, kb};

/// What the page counted (`web/src/trust.ts`, `PageCounts`), read by its
/// keys, held to the page's type by the frame's fixture: one key missing
/// or renamed is no reading at all.
#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Counts {
    /// The page's own host, as the section names it.
    pub host: String,
    /// Each address of the page's own origin fetched this visit, once.
    pub fetched: Vec<Fetched>,
    /// Refused connections, merged by host and directive, in the order
    /// each was first heard.
    pub blocked: Vec<Blocked>,
    /// The export directory's files; none where the browser gives no
    /// storage.
    pub kept: Option<Vec<Kept>>,
    /// This tab's note holds the address it opened.
    pub note: bool,
    /// React is in and the faces have settled.
    pub loaded: bool,
    /// DuckDB's wasm, its bytes so far in the load under way.
    pub duckdb: f64,
    /// It is all in: the worker's own timeline lists it.
    pub duckdb_in: bool,
    /// The browser is WebKit, some of whose versions report no connection
    /// refused in a worker.
    pub webkit: bool,
    /// DuckDB's worker has reported a refusal this visit.
    pub worker_refused: bool,
    /// The page's connection policy, as Tycho's build writes it for the
    /// page's state; none until React's chunk hands it in.
    pub rule: Option<String>,
    /// What reads and writes XLSX files, fetched apart: whether it is in.
    pub xlsx: Support,
    /// Its size as the build made it, compressed as it is served; 0 where
    /// the build didn't say.
    pub xlsx_bytes: f64,
}

/// Whether a part of Tycho fetched apart is in (`web/src/trust.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Support {
    /// Never asked for.
    #[default]
    None,
    Loading,
    Failed,
    In,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Fetched {
    /// Its path and query on the page's own origin.
    pub path: String,
    /// Its body's decoded size.
    pub size: f64,
    /// DuckDB's worker fetched it.
    pub worker: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Blocked {
    /// The address cut to its host: text from outside. A refusal of no
    /// connection (`inline`, `eval`, `data:`, `blob:`) never reaches the
    /// app (`web/src/trust.ts`, `hostOf`).
    pub host: String,
    /// The directive that refused it, as the browser names it.
    pub directive: String,
    pub count: f64,
}

/// A file in the storage's export directory (`web/src/frame/export.ts`,
/// `Kept`).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Kept {
    /// Its name in the directory: what a Remove names.
    pub file: String,
    /// The name this tab saved it as; none for another tab's, or one
    /// still being written.
    pub name: Option<String>,
    /// Its size, from its own file; none where it can't be read.
    pub size: Option<f64>,
    /// This tab's.
    pub mine: bool,
    /// An export still writes or saves it: no Remove.
    pub busy: bool,
}

/// Bytes as a count the page sent: `as` saturates, so a negative or NaN
/// figure is 0.
fn bytes(figure: f64) -> u64 {
    figure as u64
}

// ---------- The words ----------

/// The section's name.
pub const TITLE: &str = "Connections";
/// Its scope, beside the name: the strict page's and the remote one's.
pub const SCOPE: &str = "This site only";
pub const SCOPE_REMOTE: &str = "Any https site";

/// The rule in one sentence, on the strict page (2026-12-16, "What the
/// policy can't stop…", word for word).
pub fn lead(host: &str) -> String {
    format!(
        "Your browser refuses this page's requests to any site but {host}. That rule is the \
         browser's, not Tycho's code, and you can read it in the page's response headers \
         (Content-Security-Policy)."
    )
}

/// The page in its remote state: the strict sentence is never said there.
pub const LEAD_REMOTE: &str = "While files from the web are on, this page may send requests to \
     any https address, and to this computer's own.";

/// Never apart from the lead (2026-12-16, word for word).
pub const LIMITS: &str = "What the rule doesn't cover: a link you press; a browser extension or \
     an AI agent you run here, which can read what the page shows and send it its own way; \
     other tabs; the browser itself. And three ways out have no rule a browser enforces here \
     (opening another page, a WebRTC connection, a connection opened ahead of a request): \
     those are closed by Tycho's code never using them.";

/// Why "Sent" has no figure, on the strict page.
pub const SENT: &str = "Only the requests above, and the switch's own form when you turn it. A \
     page can't measure what it sends, so Tycho draws no figure.";

/// The same in the remote state, `host` the open file's, if one is.
pub fn sent_remote(host: Option<&str>) -> String {
    match host {
        Some(host) => format!(
            "Only the requests above: Tycho's own, and the reads from {host}. A page can't \
             measure what it sends, so Tycho draws no figure."
        ),
        None => "Only the requests above: Tycho's own, and the reads of a file from the web. A \
                 page can't measure what it sends, so Tycho draws no figure."
            .into(),
    }
}

/// From the moment the page has loaded and while DuckDB is up.
pub const OFFLINE: &str = "Files from your device no longer need the network.";
/// The same until XLSX support is in (Excel 21 on the design canvas;
/// `docs/DECISIONS.md`, "Scope", 2026-12-30, "Until XLSX support is
/// loaded…"): a workbook dropped then needs it fetched.
pub const OFFLINE_BUT_XLSX: &str = "CSV, JSONL, and Parquet files no longer need the network.";

/// The line on XLSX support until it is in, with its press where it has
/// one: "support", not "extension", which a visitor may take for a
/// browser's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct XlsxLine {
    /// `none`, `loading`, or `failed`.
    pub state: &'static str,
    pub text: &'static str,
    /// "Load it (195 KiB)", "Try again": `App`'s page loads it.
    pub button: Option<String>,
}

/// The offline line while `support` is what it is.
fn offline_line(support: Support) -> &'static str {
    match support {
        Support::In => OFFLINE,
        _ => OFFLINE_BUT_XLSX,
    }
}

/// The line on XLSX support, of `bytes` as the build made it; none once it
/// is in.
pub fn xlsx_line(support: Support, bytes: f64) -> Option<XlsxLine> {
    let line = |state, text, button: Option<String>| XlsxLine {
        state,
        text,
        button,
    };
    let kib = (bytes / 1024.0).round();
    match support {
        Support::In => None,
        Support::None => Some(line(
            "none",
            "XLSX support isn't loaded yet.",
            Some(if kib >= 1.0 {
                format!("Load it ({} KiB)", format_count(kib as u64))
            } else {
                "Load it".into()
            }),
        )),
        Support::Loading => Some(line("loading", "Loading XLSX support…", None)),
        Support::Failed => Some(line(
            "failed",
            "XLSX support couldn't be loaded.",
            Some("Try again".into()),
        )),
    }
}

/// The first screen's foot once [`OFFLINE`] holds (Trust 10, and the foot's option):
/// the strict page's and the remote one's.
pub const FOOT: &str = "Your file stays in this tab, and no longer needs the network";
pub const FOOT_REMOTE: &str = "A file from this device stays in this tab, and no longer needs the \
     network";

/// Where the browser is WebKit, until DuckDB's worker reports a refusal:
/// some of its versions report none, and a version that does proves it
/// with the first.
pub const WEBKIT: &str = "This browser (Safari's engine, as every browser on iPhone and iPad) \
     may not report a connection refused inside DuckDB's worker, so those may not be counted \
     here. Each is refused all the same.";

/// What a file from the device gives up on the page in its remote state
/// (Trust 7).
pub fn remote_note(host: &str) -> String {
    format!(
        "A file from this device, opened here, is still read by Tycho's engine alone, but your \
         browser no longer holds this page to {host}."
    )
}

/// What a remote file's line says of a redirect (Trust 7).
pub const REDIRECT: &str =
    "A host it sends a read on to isn't known to the page, and sees your network address too.";

pub const RULE_TITLE: &str = "The rule, as Tycho's build writes it";
pub const RULE_WHERE: &str = "Your browser shows the one it enforces: in its developer tools, \
     Network, the page's first request, its response headers.";

/// An export's copy kept for Save again, this tab's (Trust 5).
pub const KEPT_MINE: &str = "Your last export's copy, kept for Save again. Gone at the next \
     export, the file's close, or the page's next open.";
/// Another tab's.
pub const KEPT_OTHER: &str = "An export's copy another tab of Tycho keeps for Save again. Gone at \
     that tab's next export or its file's close, or when Tycho next opens with that tab gone.";
/// One an export still writes or saves: no Remove.
pub const KEPT_BUSY: &str = "An export is writing or saving it. Once it's done it is removed, or \
     kept for Save again.";

/// The kinds of file fetched from the page's origin, in the section's
/// order (Trust 3).
const TYCHO: &str = "Tycho: the page, its wasm, scripts, and stylesheet";
const DUCKDB: &str = "DuckDB: its worker, its wasm, the Parquet and JSON extensions";
const FACES: &str = "Type faces";

/// What the section's live region says once: a site's first refusal, or
/// the offline line as it becomes true. A new number each time.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct News {
    pub id: u32,
    pub text: String,
}

/// A line of the section: its label, its figure, and a note under it.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Row {
    pub label: String,
    pub value: String,
    pub note: Option<String>,
}

/// A kind of file fetched, under "Fetched from …" opened.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KindRow {
    pub label: String,
    pub files: String,
    pub size: String,
}

/// A refused site and kind, counted: "example.com · connect · 26×".
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BlockedRow {
    /// Text from outside, drawn as text, never a link.
    pub host: String,
    pub kind: String,
    pub count: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct BlockedView {
    /// "None", "1 connection", "41 connections".
    pub value: String,
    /// The first five sites' rows, the most refused first.
    pub rows: Vec<BlockedRow>,
    /// "and 2 more sites, 2 connections".
    pub more: Option<String>,
}

/// A line of "Kept on this device".
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeptRow {
    pub label: String,
    pub value: String,
    pub note: Option<String>,
    /// An export's copy: its name in the storage, busy or not, which keys
    /// its row; none for the head, the switch, and the tab's note.
    pub file: Option<String>,
    /// The file a Remove removes (its name in the storage); none where
    /// there is no Remove.
    pub remove: Option<String>,
    /// A kept file's views: the key a Forget removes (`App.kept_forget`).
    pub forget: Option<String>,
    /// The head, where anything is kept in the page's storage: "Forget
    /// everything" (`App.kept_forget_all`), asked once.
    pub forget_all: bool,
}

/// A kept file's views, as the section lists them (`crate::written::entry`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct KeptViews {
    /// Its key, which its Forget names.
    pub key: String,
    pub name: String,
    /// Its views kept, All rows among them.
    pub views: usize,
    /// Of those, the ones this tab's file doesn't fit: kept, not open.
    pub not_open: usize,
    /// Its entry's bytes as stored (UTF-8).
    pub bytes: usize,
    /// "opened 2 days ago" (`crate::written::keep::when`).
    pub opened: String,
}

/// What the page's storage holds of Tycho's, as the workbench last read
/// it: each kept file's views, the settings, and a newer Tycho's.
#[derive(Debug, Clone, Copy, Default)]
pub struct Stored<'a> {
    pub files: &'a [KeptViews],
    /// The settings' bytes, where any are stored.
    pub settings: Option<usize>,
    /// A newer Tycho's entries' bytes: counted, never listed apart.
    pub newer: usize,
}

impl Stored<'_> {
    fn bytes(&self) -> usize {
        self.files.iter().map(|file| file.bytes).sum::<usize>()
            + self.settings.unwrap_or_default()
            + self.newer
    }

    fn any(&self) -> bool {
        !self.files.is_empty() || self.settings.is_some() || self.newer > 0
    }
}

/// The settings' row's note.
pub const SETTINGS_NOTE: &str = "The theme, the density, and which panels are open.";
/// A newer Tycho's row's note.
pub const NEWER_NOTE: &str = "Kept by a newer Tycho, in another tab. Forget everything removes \
     it too.";

/// The section as the page draws it (`web/src/frame/state.ts`,
/// `TrustView`).
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustView {
    pub title: &'static str,
    /// "This site only", or "Any https site".
    pub scope: &'static str,
    pub remote: bool,
    pub lead: String,
    /// "Fetched from tycho.seiza.io · 14 files · 51 MiB", opening to the
    /// files by kind.
    pub fetched: Row,
    pub kinds: Vec<KindRow>,
    /// What was read from the device, said apart: a file from it open.
    pub device: Option<Row>,
    /// A file from the web open: its host's reads, as the ledger says them.
    pub remote_read: Option<Row>,
    pub blocked: BlockedView,
    pub sent: Row,
    /// Its head first ("Kept on this device"), then each thing kept; one
    /// row alone where nothing is.
    pub kept: Vec<KeptRow>,
    /// "Kept on this device"'s foot where the head has "Forget everything"
    /// (Trust 11): the total, the button, and its ask, asked once in
    /// place.
    pub kept_all: KeptAll,
    /// The offline line, from the moment it's true.
    pub offline: Option<&'static str>,
    /// Until XLSX support is in: that it isn't, and the press that loads
    /// it.
    pub xlsx: Option<XlsxLine>,
    /// The first screen's foot, from the same moment.
    pub foot: Option<&'static str>,
    /// What a file from the device gives up on the remote page.
    pub remote_note: Option<String>,
    /// Where the browser is WebKit.
    pub webkit: Option<&'static str>,
    pub rule_title: &'static str,
    /// The policy's directives, a line each, as Tycho's build writes them;
    /// none until React's chunk hands the text in.
    pub rule: Vec<String>,
    pub rule_where: &'static str,
    pub limits: &'static str,
    pub news: Option<News>,
}

/// What the section reads beside the page's counts, the workbench's.
#[derive(Debug, Clone, Copy, Default)]
pub struct Context<'a> {
    /// The page was served in its remote state.
    pub remote: bool,
    /// DuckDB is up and locked.
    pub engine_ready: bool,
    /// The sample's address on the page's origin.
    pub sample_path: &'a str,
    /// The open file from the device (never the sample, which came from
    /// the network): its name and the bytes read of it.
    pub device: Option<(&'a str, u64)>,
    /// The open file from the web: its host and the ledger's "6.2 of 412
    /// MB".
    pub remote_read: Option<(&'a str, &'a str)>,
    /// What the page's storage holds of Tycho's: kept views and settings.
    pub stored: Stored<'a>,
}

/// The page's counts as last handed in, and what the live region has said.
#[derive(Debug, Clone, Default)]
pub struct Trust {
    counts: Counts,
    /// Every site the live region has named.
    said: std::collections::BTreeSet<String>,
    /// The offline line as it was said, while it still holds.
    offline_said: Option<&'static str>,
    news: Option<News>,
    next: u32,
}

impl Trust {
    /// The page's new counts: a site refused for the first time is said
    /// once.
    pub fn take(&mut self, counts: Counts) {
        let new: Vec<&str> = counts
            .blocked
            .iter()
            .map(|row| row.host.as_str())
            .filter(|host| !self.said.contains(*host))
            .collect();
        if let Some(first) = new.first() {
            let mut seen = std::collections::BTreeSet::new();
            let others = new.iter().filter(|host| seen.insert(**host)).count() - 1;
            let text = match others {
                0 => format!("Blocked a connection to {}.", cut(first)),
                1 => format!("Blocked connections to {} and 1 more site.", cut(first)),
                n => format!("Blocked connections to {} and {n} more sites.", cut(first)),
            };
            self.say(text);
            self.said.extend(new.iter().map(|host| (*host).to_owned()));
        }
        self.counts = counts;
    }

    fn say(&mut self, text: String) {
        self.next += 1;
        self.news = Some(News {
            id: self.next,
            text,
        });
    }

    /// Whether stored file `file` is one the section offers a Remove on:
    /// listed in the page's last counts, no export writing or saving it.
    /// A Remove names nothing else.
    pub fn removable(&self, file: &str) -> bool {
        self.counts
            .kept
            .iter()
            .flatten()
            .any(|kept| kept.file == file && !kept.busy)
    }

    /// The bytes of DuckDB's wasm in the load under way: the status bar's
    /// "Loading DuckDB · 12 MiB", from 1 MiB.
    pub fn duckdb_bytes(&self) -> u64 {
        bytes(self.counts.duckdb)
    }

    /// DuckDB's wasm is in, in the load under way: what its start does
    /// after it is timed for silence (`Workbench::start_spoke`).
    pub fn duckdb_in(&self) -> bool {
        self.counts.duckdb_in
    }

    /// Whether what reads and writes XLSX files is in.
    pub fn xlsx_in(&self) -> bool {
        self.counts.xlsx == Support::In
    }

    /// Whether files from the device no longer need the network: the page
    /// loaded (React in, the faces settled) and DuckDB up and locked.
    pub fn offline(&self, engine_ready: bool) -> bool {
        self.counts.loaded && engine_ready
    }

    /// Before each frame: the offline line said once as it becomes true,
    /// again each time it does after DuckDB was down, and as it comes to
    /// hold for XLSX files too.
    pub fn settle(&mut self, engine_ready: bool) {
        let offline = self
            .offline(engine_ready)
            .then(|| offline_line(self.counts.xlsx));
        if let Some(line) = offline
            && self.offline_said != offline
        {
            self.say(line.into());
        }
        self.offline_said = offline;
    }

    /// The section, written.
    pub fn view(&self, cx: Context) -> TrustView {
        written(&self.counts, cx, self.news.clone())
    }
}

/// A host as the section shows it: never longer than a host can be.
fn cut(host: &str) -> String {
    host.chars().take(253).collect()
}

fn files(n: u64) -> String {
    format!("{} file{}", format_count(n), if n == 1 { "" } else { "s" })
}

/// The section's words from `counts` and the workbench's `cx`.
pub fn written(counts: &Counts, cx: Context, news: Option<News>) -> TrustView {
    let host = if counts.host.is_empty() {
        "this site"
    } else {
        counts.host.as_str()
    };
    let offline = counts.loaded && cx.engine_ready;
    TrustView {
        title: TITLE,
        scope: if cx.remote { SCOPE_REMOTE } else { SCOPE },
        remote: cx.remote,
        lead: if cx.remote {
            LEAD_REMOTE.into()
        } else {
            lead(host)
        },
        fetched: Row {
            label: format!("Fetched from {host}"),
            value: format!(
                "{} · {}",
                files(counts.fetched.len() as u64),
                size_text(counts.fetched.iter().map(|file| bytes(file.size)).sum())
            ),
            note: None,
        },
        kinds: kinds(counts, cx.sample_path),
        device: cx.device.map(|(name, read)| Row {
            label: "Read from your device".into(),
            value: size_text(read),
            note: Some(format!("{name}, read from the disk: no network")),
        }),
        remote_read: cx.remote_read.map(|(host, read)| Row {
            label: format!("Read from {host}"),
            value: read.into(),
            note: Some(REDIRECT.into()),
        }),
        blocked: blocked(&counts.blocked),
        sent: Row {
            label: "Sent".into(),
            value: "No figure".into(),
            note: Some(if cx.remote {
                sent_remote(cx.remote_read.map(|(host, _)| host))
            } else {
                SENT.into()
            }),
        },
        kept: kept(counts, cx.remote, &cx.stored),
        kept_all: KEPT_ALL,
        offline: offline.then(|| offline_line(counts.xlsx)),
        xlsx: xlsx_line(counts.xlsx, counts.xlsx_bytes),
        foot: offline.then_some(if cx.remote { FOOT_REMOTE } else { FOOT }),
        remote_note: cx.remote.then(|| remote_note(host)),
        webkit: (counts.webkit && !counts.worker_refused).then_some(WEBKIT),
        rule_title: RULE_TITLE,
        rule: counts.rule.as_deref().map(rule_lines).unwrap_or_default(),
        rule_where: RULE_WHERE,
        limits: LIMITS,
        news,
    }
}

/// The policy's text a directive a line, each but the last ending in `;`.
pub fn rule_lines(text: &str) -> Vec<String> {
    let parts: Vec<&str> = text
        .split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    let last = parts.len().saturating_sub(1);
    parts
        .iter()
        .enumerate()
        .map(|(i, part)| {
            if i == last {
                (*part).to_owned()
            } else {
                format!("{part};")
            }
        })
        .collect()
}

/// The files fetched, by kind: DuckDB's worker's, the faces, the sample,
/// and Tycho's own (the page, its wasm, scripts, and stylesheet), each
/// kind there only if something of it was.
fn kinds(counts: &Counts, sample_path: &str) -> Vec<KindRow> {
    let face = |path: &str| {
        let path = path.split('?').next().unwrap_or(path).to_ascii_lowercase();
        [".woff2", ".woff", ".ttf", ".otf"]
            .iter()
            .any(|ext| path.ends_with(ext))
    };
    let sample =
        |path: &str| !sample_path.is_empty() && path.split('?').next() == Some(sample_path);
    let mut sums = [(0u64, 0u64); 4];
    for file in &counts.fetched {
        let kind = if file.worker {
            1
        } else if face(&file.path) {
            2
        } else if sample(&file.path) {
            3
        } else {
            0
        };
        sums[kind].0 += 1;
        sums[kind].1 += bytes(file.size);
    }
    let sample_label = format!("The sample, {}", crate::dataset::sample::NAME);
    [TYCHO, DUCKDB, FACES, sample_label.as_str()]
        .into_iter()
        .zip(sums)
        .filter(|(_, (n, _))| *n > 0)
        .map(|(label, (n, size))| KindRow {
            label: label.into(),
            files: files(n),
            size: size_text(size),
        })
        .collect()
}

/// A directive as a kind of request: "connect", "image", "font".
pub fn kind_of(directive: &str) -> String {
    let base = directive
        .trim()
        .trim_end_matches("-elem")
        .trim_end_matches("-attr");
    match base {
        "connect-src" | "default-src" => "connect",
        "img-src" => "image",
        "font-src" => "font",
        "script-src" => "script",
        "style-src" => "style",
        "worker-src" | "child-src" => "worker",
        "frame-src" => "frame",
        "media-src" => "media",
        "object-src" => "object",
        "form-action" => "form",
        "manifest-src" => "manifest",
        "base-uri" => "base",
        "require-trusted-types-for" | "trusted-types" => "trusted types",
        other => return other.trim_end_matches("-src").chars().take(40).collect(),
    }
    .into()
}

/// The sites shown before "and N more".
pub const SITES_SHOWN: usize = 5;

/// "Blocked": merged by host and kind, the first five sites by their
/// counts, then the rest in one line.
fn blocked(rows: &[Blocked]) -> BlockedView {
    // Merged again by kind: two directives may be one kind (`script-src`
    // and `script-src-elem`).
    let mut merged: Vec<(String, String, u64)> = Vec::new();
    for row in rows {
        let host = cut(&row.host);
        let kind = kind_of(&row.directive);
        match merged.iter_mut().find(|(h, k, _)| *h == host && *k == kind) {
            Some(known) => known.2 += bytes(row.count),
            None => merged.push((host, kind, bytes(row.count))),
        }
    }
    let total: u64 = merged.iter().map(|(_, _, n)| n).sum();
    if total == 0 {
        return BlockedView {
            value: "None".into(),
            rows: Vec::new(),
            more: None,
        };
    }
    // Sites by their whole count, the first heard first among equals.
    let mut sites: Vec<(String, u64)> = Vec::new();
    for (host, _, n) in &merged {
        match sites.iter_mut().find(|(h, _)| h == host) {
            Some(site) => site.1 += n,
            None => sites.push((host.clone(), *n)),
        }
    }
    sites.sort_by_key(|site| std::cmp::Reverse(site.1));
    let shown: Vec<&str> = sites
        .iter()
        .take(SITES_SHOWN)
        .map(|(host, _)| host.as_str())
        .collect();
    let mut rows: Vec<(usize, &(String, String, u64))> = merged
        .iter()
        .filter_map(|row| {
            shown
                .iter()
                .position(|host| *host == row.0)
                .map(|at| (at, row))
        })
        .collect();
    rows.sort_by(|(a, x), (b, y)| a.cmp(b).then(y.2.cmp(&x.2)));
    let rest: Vec<&(String, u64)> = sites.iter().skip(SITES_SHOWN).collect();
    let rest_count: u64 = rest.iter().map(|(_, n)| n).sum();
    BlockedView {
        value: connections(total),
        rows: rows
            .into_iter()
            .map(|(_, (host, kind, n))| BlockedRow {
                host: host.clone(),
                kind: kind.clone(),
                count: format!("{}×", format_count(*n)),
            })
            .collect(),
        more: (!rest.is_empty()).then(|| {
            format!(
                "and {} more site{}, {}",
                format_count(rest.len() as u64),
                if rest.len() == 1 { "" } else { "s" },
                connections(rest_count)
            )
        }),
    }
}

fn connections(n: u64) -> String {
    format!(
        "{} connection{}",
        format_count(n),
        if n == 1 { "" } else { "s" }
    )
}

/// "Kept on this device": its head with the total of what the page's
/// storage holds, "Forget everything", and the browser's own sentence;
/// in the remote state the switch and this tab's note; each kept file's
/// views (its count, those not open, its size in KB, when it was opened,
/// and Forget), the settings, and a newer Tycho's; and each export's copy,
/// this tab's and another's, with its size and a Remove where no export
/// still writes or saves it. The directory itself is never listed; with
/// nothing kept the row says so.
fn kept(counts: &Counts, remote: bool, stored: &Stored<'_>) -> Vec<KeptRow> {
    let row = |label: String, value: String, note: Option<String>| KeptRow {
        label,
        value,
        note,
        file: None,
        remove: None,
        forget: None,
        forget_all: false,
    };
    let mut rows = Vec::new();
    if remote {
        rows.push(row(
            "Files from the web: on".into(),
            String::new(),
            Some("Kept until you turn it off from the globe's menu.".into()),
        ));
        if counts.note {
            rows.push(row(
                "This tab's note".into(),
                "its address".into(),
                Some("Gone with the file, the switch, or the tab.".into()),
            ));
        }
    }
    for file in stored.files {
        let mut count = format!(
            "{} view{}",
            format_count(file.views as u64),
            if file.views == 1 { "" } else { "s" }
        );
        if file.not_open > 0 {
            count.push_str(&format!(
                ", {} not open",
                format_count(file.not_open as u64)
            ));
        }
        let mut opened = file.opened.clone();
        if let Some(first) = opened.get_mut(0..1) {
            first.make_ascii_uppercase();
        }
        rows.push(KeptRow {
            forget: Some(file.key.clone()),
            ..row(
                crate::remote::shown_name(&file.name),
                format!("{count} · {}", kb(file.bytes)),
                Some(format!("{opened}.")),
            )
        });
    }
    if let Some(bytes) = stored.settings {
        rows.push(row(
            "Settings".into(),
            kb(bytes),
            Some(SETTINGS_NOTE.into()),
        ));
    }
    if stored.newer > 0 {
        rows.push(row(
            "A newer Tycho's".into(),
            kb(stored.newer),
            Some(NEWER_NOTE.into()),
        ));
    }
    for file in counts.kept.iter().flatten() {
        let value = file
            .size
            .map(|size| size_text(bytes(size)))
            .unwrap_or_default();
        let (label, note) = if file.busy {
            ("An export under way".to_owned(), KEPT_BUSY)
        } else if file.mine {
            (
                file.name
                    .clone()
                    .unwrap_or_else(|| "Your last export".into()),
                KEPT_MINE,
            )
        } else {
            ("Another tab's export".to_owned(), KEPT_OTHER)
        };
        rows.push(KeptRow {
            file: Some(file.file.clone()),
            remove: (!file.busy).then(|| file.file.clone()),
            ..row(label, value, Some(note.into()))
        });
    }
    if rows.is_empty() {
        return vec![row(HEAD.into(), "No copy of a file".into(), None)];
    }
    let head = if stored.any() {
        KeptRow {
            forget_all: true,
            ..row(HEAD.into(), kb(stored.bytes()), Some(LIMIT.into()))
        }
    } else {
        row(HEAD.into(), String::new(), None)
    };
    let mut all = vec![head];
    all.extend(rows);
    all
}

/// "Kept on this device"'s head.
const HEAD: &str = "Kept on this device";

/// The words of "Kept on this device"'s foot (Trust 11), the total its
/// head's value.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeptAll {
    pub label: &'static str,
    pub button: &'static str,
    /// Asked in the foot's place once pressed, with `yes` and `no`.
    pub ask: &'static str,
    pub note: &'static str,
    pub yes: &'static str,
    pub no: &'static str,
}

impl Default for KeptAll {
    fn default() -> Self {
        KEPT_ALL
    }
}

pub const KEPT_ALL: KeptAll = KeptAll {
    label: "In all",
    button: "Forget everything",
    ask: "Forget everything kept on this device?",
    note: "Every file's views and the settings. They can't be brought back.",
    yes: "Forget",
    no: "Keep",
};

#[cfg(test)]
mod tests;
