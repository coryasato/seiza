//! What is kept on the device, as text: a file's entry and the page's
//! settings (`docs/DECISIONS.md`, "Scope", 2026-12-19, "Kept views are
//! stored in `localStorage`, one entry a file…", "The caps…", "The switch
//! is one file's…", "The page's settings are kept without the switch…",
//! and "The kept list as built…"). The page stores what this module
//! writes and hands back what it stored; nothing here touches a browser.
//!
//! - **One entry a file** ([`Entry`]), under a key of where the file came
//!   from and its name ([`key`]): the sample, the device, or a URL
//!   ([`Where`]), so a file from the device and one read from a host don't
//!   take each other's views. It holds the file's name and kind, when it
//!   was last opened, its views in order (each a [`Written`] with its
//!   kept id, its time, and the tab that changed it), the view in front,
//!   and the closed views' tombstones ([`Tombstone`]). A view its file
//!   didn't fit is carried as it was written, opened or not.
//! - **All rows is a view like another,** first, under [`ALL_ROWS_ID`]:
//!   two tabs' All rows are one view.
//! - **A workbook is one entry** ([`Where::Workbook`]), each view naming
//!   its sheet (`docs/DECISIONS.md`, "Scope", 2026-12-30, "A workbook is
//!   kept as one entry…"): every sheet kept has an All rows of its own,
//!   before its other views, under an id its sheet's name makes
//!   ([`all_rows_id`]), so two tabs' All rows of one sheet are one view and
//!   of two are two. The caps count every sheet's views together.
//! - **The caps:** [`super::VIEW_MOST`] a view, [`ENTRY_MOST`] an entry,
//!   [`FILES_MOST`] files, each in UTF-8 bytes of the text stored
//!   ([`Entry::fits`], [`List::room_for`]). A size is [`Entry::size`], and
//!   an estimate is the size of the entry that would be written.
//! - **An entry is read whole or not at all** ([`read`]): one this build
//!   can't read is dropped alone ([`List::dropped`]); one of a later
//!   version is left as it is, never listed, never written over, and its
//!   file's switch is held ([`Keeps::Newer`]). A later version's view
//!   inside an entry makes the entry a later version's.
//! - **A tombstone is kept [`TOMBSTONE_AGE`] at most, and the
//!   [`TOMBSTONES_MOST`] latest** ([`bound`]).
//! - **Whether a file is kept is asked in one function** ([`keeps`]),
//!   which reads the file's entry today; a setting of the device's that
//!   keeps every file would be read there.

use serde::{Deserialize, Serialize};

use super::{AT_MOST, From, Unread, VIEW_MOST, Written, is_id, read_value, version_of};
use crate::read::Corrections;
use crate::table::Density;
use crate::view::SourceKind;

#[cfg(test)]
pub(crate) mod tests;

/// A file's entry's version: a build reads its
/// own and every earlier one, and leaves a later one as it is. It goes up
/// with [`super::VERSION`], and whenever an entry gains what an earlier
/// build would lose by writing it back. An entry is written at its file's
/// kind's version ([`version_of`]), as its views are.
pub const ENTRY_VERSION: u32 = 2;

/// The settings' version: they gained nothing at 2, so an older build's
/// tab still reads and writes them.
pub const SETTINGS_VERSION: u32 = 1;

/// The most a file's entry holds, in UTF-8 bytes of its text.
pub const ENTRY_MOST: usize = 256 * 1024;

/// The most files kept: at one more, the one opened longest ago is
/// forgotten ([`List::room_for`]).
pub const FILES_MOST: usize = 10;

/// How long a tombstone is kept, in milliseconds: 30 days.
pub const TOMBSTONE_AGE: u64 = 30 * 24 * 60 * 60 * 1000;

/// The most tombstones a file's entry holds, the latest: a loop that
/// makes and closes views can't fill the entry with them.
pub const TOMBSTONES_MOST: usize = 100;

/// What every key of Tycho's starts with: the page lists and forgets by
/// it.
pub const PREFIX: &str = "tycho:";

/// The settings' key.
pub const SETTINGS_KEY: &str = "tycho:settings";

/// What a file's key starts with, before where it's from and its name.
const VIEWS: &str = "tycho:views:";

/// All rows' kept id, in every tab and every file but a workbook
/// ([`all_rows_id`]). No made id is this short.
pub const ALL_ROWS_ID: &str = "all";

/// All rows' kept id where it is of `sheet`, a workbook's: "all-" and the
/// name's FNV-1a hash, so every tab and every visit gives one sheet's the
/// same. An id holds too few characters, and no made one a `-`, for the
/// name itself. None: [`ALL_ROWS_ID`].
pub fn all_rows_id(sheet: Option<&str>) -> String {
    let Some(sheet) = sheet else {
        return ALL_ROWS_ID.to_owned();
    };
    let hash = sheet.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{ALL_ROWS_ID}-{hash:016x}")
}

/// Whether `id` is an All rows', of a file or of a sheet.
pub fn is_all_rows(id: &str) -> bool {
    id.strip_prefix(ALL_ROWS_ID)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
}

/// The id of the All rows beside `view`: its file's, or its sheet's.
pub fn all_rows_beside(view: &Written) -> String {
    all_rows_id(view.source.sheet.as_deref())
}

/// The most the settings' text holds: a few words, so anything longer is
/// not Tycho's.
const SETTINGS_MOST: usize = 1024;

/// Where a kept file came from: part of its entry's key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Where {
    /// Tycho's own sample.
    Sample,
    /// The visitor's device: a Parquet file, a CSV, or a JSON Lines file,
    /// told apart by their names.
    Device,
    /// A workbook from the visitor's device, its views each of a sheet: a
    /// key of its own, since one under a CSV's name opens too, and a file
    /// of no sheet must never take its entry.
    Workbook,
    /// A host's address. Only its name is kept, never the address.
    Url,
}

impl Where {
    pub fn of(kind: SourceKind) -> Self {
        match kind {
            SourceKind::Sample => Self::Sample,
            SourceKind::Parquet | SourceKind::Csv | SourceKind::Jsonl => Self::Device,
            SourceKind::Xlsx => Self::Workbook,
            SourceKind::Url => Self::Url,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Self::Sample => "sample",
            Self::Device => "device",
            Self::Workbook => "workbook",
            Self::Url => "url",
        }
    }
}

/// The key a file's entry is stored under: `tycho:views:device:gcat.parquet`.
/// The name is the file's own, whole: a key is any text.
pub fn key(kind: SourceKind, name: &str) -> String {
    format!("{VIEWS}{}:{name}", Where::of(kind).word())
}

/// A closed view: its kept id and when it was closed, so another tab's
/// older copy of it isn't written back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tombstone {
    pub id: String,
    /// Milliseconds since the epoch.
    pub at: u64,
}

/// `closed` as an entry holds it: one tombstone an id (its latest), none
/// older than [`TOMBSTONE_AGE`] at `now`, the [`TOMBSTONES_MOST`] latest,
/// by time and then id, so two tabs write the same list.
pub fn bound(closed: &mut Vec<Tombstone>, now: u64) {
    closed.sort_by(|a, b| a.id.cmp(&b.id).then(b.at.cmp(&a.at)));
    closed.dedup_by(|later, first| later.id == first.id);
    closed.retain(|tombstone| now.saturating_sub(tombstone.at) <= TOMBSTONE_AGE);
    closed.sort_by(|a, b| a.at.cmp(&b.at).then_with(|| a.id.cmp(&b.id)));
    let past = closed.len().saturating_sub(TOMBSTONES_MOST);
    closed.drain(..past);
}

/// A kept file: what its key holds.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entry {
    pub v: u32,
    /// The file's kind when it was last written: with the name, its key.
    pub kind: SourceKind,
    /// The file's name as the device, the sample, or an address's last
    /// segment gave it.
    pub name: String,
    /// When the file was last opened with its views kept, in milliseconds
    /// since the epoch.
    pub opened: u64,
    /// The view in front, by its kept id, as the last tab to write left
    /// it; none reads as All rows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub front: Option<String>,
    /// The views, All rows first (a workbook's: each sheet's before its
    /// others), in the order of the last tab to write.
    pub views: Vec<Written>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub closed: Vec<Tombstone>,
}

/// An entry as it's parsed, its views not read yet.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Parsed {
    v: u32,
    kind: SourceKind,
    name: String,
    opened: u64,
    #[serde(default)]
    front: Option<String>,
    views: Vec<serde_json::Value>,
    #[serde(default)]
    closed: Vec<Tombstone>,
}

/// What can't be kept as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Past {
    /// A view past [`VIEW_MOST`]: its kept id and its bytes.
    View { id: String, bytes: usize },
    /// The entry past [`ENTRY_MOST`]: its bytes.
    Entry { bytes: usize },
}

impl Entry {
    /// A file's entry with nothing in it yet.
    pub fn new(kind: SourceKind, name: &str, opened: u64) -> Self {
        Self {
            v: version_of(kind),
            kind,
            name: name.to_owned(),
            opened,
            front: None,
            views: Vec::new(),
            closed: Vec::new(),
        }
    }

    pub fn key(&self) -> String {
        key(self.kind, &self.name)
    }

    /// What is stored.
    pub fn text(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Its size as the switch and the Connections section say it: the
    /// stored text's UTF-8 bytes. Before anything is stored, the estimate.
    pub fn size(&self) -> usize {
        self.text().len()
    }

    /// Whether it can be stored: every view within a view's cap, then the
    /// whole within an entry's. The reader drops one past either.
    pub fn fits(&self) -> Result<(), Past> {
        for view in &self.views {
            let bytes = view.text().len();
            if bytes > VIEW_MOST {
                return Err(Past::View {
                    id: view.id.clone().unwrap_or_default(),
                    bytes,
                });
            }
        }
        match self.size() {
            bytes if bytes > ENTRY_MOST => Err(Past::Entry { bytes }),
            _ => Ok(()),
        }
    }

    /// The view kept under `id`.
    pub fn view(&self, id: &str) -> Option<&Written> {
        self.views
            .iter()
            .find(|view| view.id.as_deref() == Some(id))
    }

    /// The view in front: the one `front` names, else All rows.
    pub fn in_front(&self) -> Option<&Written> {
        self.front
            .as_deref()
            .and_then(|id| self.view(id))
            .or_else(|| self.views.first())
    }

    /// The sheet a workbook opens at, its view in front's, and how the
    /// visitor reads it: its All rows' (every view of a sheet has one
    /// reading). None for any other file.
    pub fn opens_at(&self) -> Option<(String, Corrections)> {
        let sheet = self.in_front()?.source.sheet.clone()?;
        let read = self.read_of(Some(&sheet));
        Some((sheet, read))
    }

    /// How the visitor reads the file, or `sheet` of a workbook.
    pub fn read_of(&self, sheet: Option<&str>) -> Corrections {
        self.view(&all_rows_id(sheet))
            .and_then(|all| all.source.read.clone())
            .unwrap_or_default()
    }
}

/// What a key's text turned out to be.
#[derive(Debug, Clone, PartialEq)]
pub enum Found<T> {
    Read(T),
    /// A later version's: left as it is.
    Newer,
    /// Not what any build this old writes: dropped.
    Unreadable,
}

/// The text's version, read before anything else, so a later build's new
/// field reads as its version and not as a field no entry has: past
/// `newest`, a later build's.
fn versioned<T>(text: &str, most: usize, newest: u32) -> Result<serde_json::Value, Found<T>> {
    if text.len() > most {
        return Err(Found::Unreadable);
    }
    let value: serde_json::Value = serde_json::from_str(text).map_err(|_| Found::Unreadable)?;
    match value.get("v").and_then(serde_json::Value::as_u64) {
        Some(version) if version > u64::from(newest) => Err(Found::Newer),
        Some(version) if version >= 1 => Ok(value),
        _ => Err(Found::Unreadable),
    }
}

/// `text`, stored under `key`, read as a file's entry: within its cap, of
/// a version this build reads, no time past [`AT_MOST`], every view read
/// as a kept one
/// ([`super::read`]) and within a view's cap, All rows first (each sheet's
/// before its others), no id twice, each view of this file, and the whole
/// under the key its own name and kind make. Storage is input from outside:
/// an extension, the browser's tools, or another build can have written it.
pub fn read(key: &str, text: &str) -> Found<Entry> {
    let value = match versioned(text, ENTRY_MOST, ENTRY_VERSION) {
        Ok(value) => value,
        Err(found) => return found,
    };
    let Ok(parsed) = serde_json::from_value::<Parsed>(value) else {
        return Found::Unreadable;
    };
    if parsed.v < version_of(parsed.kind)
        || self::key(parsed.kind, &parsed.name) != key
        || parsed.name.is_empty()
        || parsed.name.contains('/')
        || parsed.opened > AT_MOST
        || parsed.closed.iter().any(|tombstone| tombstone.at > AT_MOST)
    {
        return Found::Unreadable;
    }
    let from = Where::of(parsed.kind);
    let mut views: Vec<Written> = Vec::with_capacity(parsed.views.len());
    for value in parsed.views {
        // A view's cap is on its own text, as a link's is.
        if serde_json::to_string(&value).map_or(true, |text| text.len() > VIEW_MOST) {
            return Found::Unreadable;
        }
        let view = match read_value(value, From::Kept) {
            Ok(view) => view,
            Err(Unread::Newer) => return Found::Newer,
            Err(_) => return Found::Unreadable,
        };
        let again = views.iter().any(|before| before.id == view.id);
        if again || view.source.name != parsed.name || Where::of(view.source.kind) != from {
            return Found::Unreadable;
        }
        // The first view of the file, or of a sheet, is its All rows, and
        // no other view has such an id.
        let first = views
            .iter()
            .all(|before| before.source.sheet != view.source.sheet);
        let id = view.id.as_deref().unwrap_or_default();
        if first != (id == all_rows_beside(&view)) || !first && is_all_rows(id) {
            return Found::Unreadable;
        }
        views.push(view);
    }
    if views.is_empty() {
        return Found::Unreadable;
    }
    if parsed.front.as_deref().is_some_and(|id| !is_id(id))
        || parsed.closed.iter().any(|tombstone| !is_id(&tombstone.id))
    {
        return Found::Unreadable;
    }
    let open = |id: &str| views.iter().any(|view| view.id.as_deref() == Some(id));
    // What only a writer that lost its place leaves is tidied, not
    // refused: a front that names no view, a tombstone of an open view or
    // of All rows, an id closed twice.
    let front = parsed.front.filter(|id| open(id));
    let mut closed: Vec<Tombstone> = parsed
        .closed
        .into_iter()
        .filter(|tombstone| !open(&tombstone.id))
        .collect();
    bound(&mut closed, 0);
    Found::Read(Entry {
        v: version_of(parsed.kind),
        kind: parsed.kind,
        name: parsed.name,
        opened: parsed.opened,
        front,
        views,
        closed,
    })
}

/// Whether a file's views are kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keeps {
    No,
    Yes,
    /// A newer Tycho kept them: nothing is brought back, and the switch
    /// isn't taken, so this build never writes over them.
    Newer,
}

/// Whether the file whose key holds `stored` is kept: **the one place
/// that says so.** A file is kept if its entry is there, and the switch
/// needs no flag of its own; a setting of the device's that keeps every
/// file would be read here, beside the entry.
pub fn keeps(stored: Option<&Found<Entry>>) -> Keeps {
    match stored {
        Some(Found::Read(_)) => Keeps::Yes,
        Some(Found::Newer) => Keeps::Newer,
        Some(Found::Unreadable) | None => Keeps::No,
    }
}

/// The page's theme, once the visitor picked one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Light,
    Dark,
}

/// The page's settings, kept with no switch: none is a file's text. Each
/// is left out while it is as a first visit has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub v: u32,
    /// None follows the system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<Theme>,
    #[serde(default, skip_serializing_if = "is_comfortable")]
    pub density: Density,
    /// The left panel (the views and the columns), open at a wide page.
    #[serde(default = "open", skip_serializing_if = "is_open")]
    pub left: bool,
    /// The right panel (the log, the row, the engine), open at a wide
    /// page.
    #[serde(default = "open", skip_serializing_if = "is_open")]
    pub right: bool,
}

fn is_comfortable(density: &Density) -> bool {
    *density == Density::Comfortable
}

fn open() -> bool {
    true
}

fn is_open(open: &bool) -> bool {
    *open
}

impl Default for Settings {
    /// A first visit's: the system's theme, Comfortable, both panels open.
    fn default() -> Self {
        Self {
            v: SETTINGS_VERSION,
            theme: None,
            density: Density::Comfortable,
            left: true,
            right: true,
        }
    }
}

impl Settings {
    /// What is stored under [`SETTINGS_KEY`].
    pub fn text(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// `text`, stored under [`SETTINGS_KEY`], read.
    pub fn read(text: &str) -> Found<Self> {
        let value = match versioned(text, SETTINGS_MOST, SETTINGS_VERSION) {
            Ok(value) => value,
            Err(found) => return found,
        };
        match serde_json::from_value::<Self>(value) {
            Ok(settings) => Found::Read(Self {
                v: SETTINGS_VERSION,
                ..settings
            }),
            Err(_) => Found::Unreadable,
        }
    }
}

/// A kept file as the list holds it.
#[derive(Debug, Clone, PartialEq)]
pub struct File {
    pub key: String,
    pub entry: Entry,
    /// Its stored text's UTF-8 bytes.
    pub bytes: usize,
}

/// A key left as it is: a later version's entry, or a key under Tycho's
/// prefix that this build doesn't know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Left {
    pub key: String,
    pub bytes: usize,
}

/// Everything kept on the device, read.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct List {
    /// The kept files, the last opened first: what the first screen and
    /// the Connections section list.
    pub files: Vec<File>,
    /// The settings and their bytes; none stored, or none this build
    /// reads, is a first visit's.
    pub settings: Option<(Settings, usize)>,
    /// What a newer Tycho wrote: never listed, never dropped by itself,
    /// counted in the total, and removed by "Forget everything".
    pub newer: Vec<Left>,
    /// The keys whose text can't be read: each is removed and said, the
    /// others untouched.
    pub dropped: Vec<String>,
}

/// The stored `(key, text)` pairs under [`PREFIX`], read: each entry by
/// itself, so one that fails takes no other with it.
pub fn list<'a>(stored: impl IntoIterator<Item = (&'a str, &'a str)>) -> List {
    let mut list = List::default();
    for (key, text) in stored {
        if !key.starts_with(PREFIX) {
            continue;
        }
        let bytes = text.len();
        let left = |list: &mut List| {
            list.newer.push(Left {
                key: key.to_owned(),
                bytes,
            });
        };
        if key == SETTINGS_KEY {
            match Settings::read(text) {
                Found::Read(settings) => list.settings = Some((settings, bytes)),
                Found::Newer => left(&mut list),
                Found::Unreadable => list.dropped.push(key.to_owned()),
            }
        } else if key.starts_with(VIEWS) {
            match read(key, text) {
                Found::Read(entry) => list.files.push(File {
                    key: key.to_owned(),
                    entry,
                    bytes,
                }),
                Found::Newer => left(&mut list),
                Found::Unreadable => list.dropped.push(key.to_owned()),
            }
        } else {
            // A kind of key a later build added.
            left(&mut list);
        }
    }
    list.files
        .sort_by(|a, b| b.entry.opened.cmp(&a.entry.opened).then(a.key.cmp(&b.key)));
    list.newer.sort_by(|a, b| a.key.cmp(&b.key));
    list.dropped.sort();
    list
}

impl List {
    /// The kept file under `key`.
    pub fn file(&self, key: &str) -> Option<&File> {
        self.files.iter().find(|file| file.key == key)
    }

    /// Everything stored under Tycho's prefix that stays, in UTF-8 bytes
    /// of text: what "Forget everything" removes.
    pub fn bytes(&self) -> usize {
        self.files.iter().map(|file| file.bytes).sum::<usize>()
            + self.settings.as_ref().map_or(0, |(_, bytes)| *bytes)
            + self.newer.iter().map(|left| left.bytes).sum::<usize>()
    }

    /// Another tab's write heard: `text` stored under `key` now, or
    /// removed (none). The key is read as [`list`] reads one; text this
    /// build can't read is left out of the list and never removed here,
    /// since the tab that wrote it may read it.
    pub fn heard(&mut self, key: &str, text: Option<&str>) {
        self.files.retain(|file| file.key != key);
        self.newer.retain(|left| left.key != key);
        if key == SETTINGS_KEY {
            self.settings = None;
        }
        let Some(text) = text else {
            return;
        };
        let read = list([(key, text)]);
        self.files.extend(read.files);
        self.newer.extend(read.newer);
        if read.settings.is_some() {
            self.settings = read.settings;
        }
        self.files
            .sort_by(|a, b| b.entry.opened.cmp(&a.entry.opened).then(a.key.cmp(&b.key)));
        self.newer.sort_by(|a, b| a.key.cmp(&b.key));
    }

    /// Whether the removal of the file under `key`, heard from another
    /// tab, was a forget to make room: the list held more files than
    /// [`FILES_MOST`] with it, which only another file's first write
    /// makes, since a tab writes a new file's entry before it removes the
    /// one it forgets.
    pub fn forgot_for_room(&self, key: &str) -> bool {
        self.file(key).is_some() && self.files.len() > FILES_MOST
    }

    /// The files to forget so the file under `key` can be kept: none if
    /// it is kept already or there is room, else the ones opened longest
    /// ago, until [`FILES_MOST`] hold with it.
    pub fn room_for(&self, key: &str) -> Vec<&File> {
        if self.file(key).is_some() {
            return Vec::new();
        }
        let past = (self.files.len() + 1).saturating_sub(FILES_MOST);
        self.files.iter().rev().take(past).collect()
    }
}

/// What is said of a file forgotten for another's room.
pub fn forgotten_said(name: &str) -> String {
    format!(
        "{}'s views were forgotten to make room.",
        crate::remote::shown_name(name)
    )
}
