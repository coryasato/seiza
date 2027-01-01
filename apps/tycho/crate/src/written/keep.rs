//! What the page is told of kept views, every word the app's
//! (`docs/DECISIONS.md`, "Scope", 2026-12-19, "The switch is one
//! file's…", "The caps…", "A kept file is matched by its name…", "Views
//! brought back…", and "Keep last, say it", the owner's forms at Part C):
//!
//! - **The keep row** ([`KeepView`], Views 6): the switch, its estimate
//!   while off and its stored size while on, the note, the browser's own
//!   limit, and what a write that couldn't land says ([`Failed`]).
//! - **The first screen's list** ([`ListView`], Start 5): each kept file's
//!   name, its count, and when it was opened, in the visitor's own clock
//!   ([`when`]).
//! - **What is said as views come back:** the log's one entry
//!   ([`brought_back`]), a view the file doesn't fit ([`unfit`]), and
//!   an entry that couldn't be read ([`dropped`]).
//!
//! Pure: natively tested.

use serde::Serialize;

use super::entry::{self, ENTRY_MOST, List, Where};
use super::{Misfit, VIEW_MOST};
use crate::command::said;
use crate::dataset::format_count;
use crate::view::SourceKind;

#[cfg(test)]
mod tests;

/// The switch's words, off.
pub const KEEP: &str = "Keep on this device";
/// On.
pub const KEPT: &str = "Kept on this device";

/// What every browser may do to it, said beside the note and under the
/// Connections section's head: no page can tell it's in a private window.
pub const LIMIT: &str = "Your browser may clear this by itself: a private window does when it \
     closes, and Safari after seven days in which you didn't click or type here.";

/// What a switch turned off in another tab leaves here.
const SESSION: &str = "The views open here stay until this tab closes.";

/// The first screen's list's head (Start 5).
pub const LIST_HEAD: &str = "Views kept on this device. Drop the file again to get them back.";

/// A view the file doesn't fit: its notice's button.
pub const FORGET_IT: &str = "Forget it";
pub const FORGET_THEM: &str = "Forget them";

/// A size in KB (1,024 bytes): one decimal under 10, whole above, never
/// "0" for something stored. The section's other sizes are MiB, which
/// would say "under 1 MiB" of every kept list.
pub fn kb(bytes: usize) -> String {
    if bytes == 0 {
        return "0 KB".into();
    }
    let kb = bytes as f64 / 1024.0;
    if kb < 0.1 {
        "0.1 KB".into()
    } else if kb < 10.0 {
        format!("{:.1} KB", (kb * 10.0).round() / 10.0)
    } else {
        format!("{} KB", format_count(kb.round() as u64))
    }
}

fn views(n: usize) -> String {
    format!(
        "{} view{}",
        format_count(n as u64),
        if n == 1 { "" } else { "s" }
    )
}

/// Why a file's views aren't kept as they are now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failed {
    /// The browser refused the write: its storage is full.
    Full,
    /// The browser has no storage for the page (`localStorage` null, or
    /// throwing).
    Off,
    /// The file's views are past [`ENTRY_MOST`] written.
    Past { bytes: usize },
    /// One view is past [`VIEW_MOST`] written.
    PastView { name: String, bytes: usize },
    /// A newer Tycho kept this file's views: its entry is left as it is,
    /// and the switch held.
    Newer,
    /// Another tab turned the switch off: the views open here last the
    /// session.
    OffThere,
    /// Another tab kept an eleventh file, and this one, opened longest
    /// ago, was forgotten to make room: `name` its name.
    Room { name: String },
}

impl Failed {
    /// What the switch's row says: `kept`, the file's views are kept (the
    /// last entry that landed stays, and the next change tries again), or
    /// not (the switch was turned on, and stays off).
    pub fn line(&self, kept: bool) -> String {
        let storage = |why: &str| {
            if kept {
                format!("Couldn't keep the latest changes: this browser's storage is {why}.")
            } else {
                format!("Couldn't keep these views: this browser's storage is {why}.")
            }
        };
        match self {
            Self::Full => storage("full"),
            Self::Off => storage("turned off"),
            Self::Past { bytes } if kept => format!(
                "These views are past what can be kept ({}): {} now, so the latest changes \
                 aren't kept.",
                kb(ENTRY_MOST),
                kb(*bytes)
            ),
            Self::Past { bytes } => format!(
                "These views are too large to keep: {}, and a file's views can hold {}.",
                kb(*bytes),
                kb(ENTRY_MOST)
            ),
            Self::PastView { name, bytes } if kept => format!(
                "The view {} is past what can be kept ({}): {} now, so the latest changes \
                 aren't kept.",
                said(name),
                kb(VIEW_MOST),
                kb(*bytes)
            ),
            Self::PastView { name, bytes } => format!(
                "The view {} is too large to keep: {}, and a view can hold {}.",
                said(name),
                kb(*bytes),
                kb(VIEW_MOST)
            ),
            Self::Newer => {
                "A newer Tycho kept this file's views. Reload this page to keep them here.".into()
            }
            Self::OffThere => {
                format!("Turned off in another tab. {SESSION}")
            }
            Self::Room { name } => format!("{} {SESSION}", entry::forgotten_said(name)),
        }
    }

    /// What the row itself says in the switch's words' place, short so the
    /// row keeps its one line; [`Self::line`] is the whole of it, in the
    /// note (Views 9; the owner's form at Part E, 2026-12-19).
    pub fn head(&self, kept: bool) -> &'static str {
        match self {
            Self::Full | Self::Off if !kept => "Couldn't keep these views",
            Self::Past { .. } | Self::PastView { .. } if !kept => "Too large to keep",
            Self::Full | Self::Off | Self::Past { .. } | Self::PastView { .. } => {
                "Couldn't keep the latest changes"
            }
            Self::Newer => "Kept by a newer Tycho",
            Self::OffThere => "Turned off in another tab",
            Self::Room { .. } => "Forgotten to make room",
        }
    }

    /// The head and the note in the error's tone: a write that didn't
    /// land, never what another tab or a newer Tycho did.
    pub fn is_error(&self) -> bool {
        matches!(
            self,
            Self::Full | Self::Off | Self::Past { .. } | Self::PastView { .. }
        )
    }

    /// The failure an entry past its caps is: `name_of` names a view by its
    /// kept id.
    pub fn of(past: &entry::Past, name_of: impl Fn(&str) -> String) -> Self {
        match past {
            entry::Past::View { id, bytes } => Self::PastView {
                name: name_of(id),
                bytes: *bytes,
            },
            entry::Past::Entry { bytes } => Self::Past { bytes: *bytes },
        }
    }
}

/// The keep row, as the page draws it under the views list
/// (`web/src/frame/state.ts`, `KeepView`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeepView {
    /// The switch is on: the file's views are kept.
    pub on: bool,
    /// "Keep on this device", or "Kept on this device".
    pub label: &'static str,
    /// Off, an estimate ("about 1.2 KB"); on, the size stored.
    pub size: String,
    /// On: what it means, and that turning it off forgets them.
    pub note: Option<String>,
    /// What every browser may do to it ([`LIMIT`]).
    pub limit: &'static str,
    /// What a write that couldn't land says ([`Failed::line`]): whole, in
    /// the note.
    pub line: Option<String>,
    /// The row's words in the switch's words' place while `line` stands
    /// ([`Failed::head`]).
    pub head: Option<&'static str>,
    /// `line` and `head` are a refusal's, in the error's tone.
    pub error: bool,
    /// A newer Tycho kept this file's views: the switch takes no press.
    pub held: bool,
    /// The file forgotten to make room for this one
    /// ([`crate::written::entry::forgotten_said`]), in the note while the
    /// switch is on.
    pub room: Option<String>,
}

/// What the file is, for the note's last sentence and the list's press.
fn again(kind: SourceKind, name: &str) -> String {
    match Where::of(kind) {
        Where::Sample => "Open the sample again and they come back.".into(),
        Where::Device | Where::Workbook => format!(
            "Drop {} here again and they come back.",
            crate::remote::shown_name(name)
        ),
        Where::Url => "Open its address again and they come back.".into(),
    }
}

/// The note, the switch on: `count` views kept of the file `name`.
pub fn note(count: usize, kind: SourceKind, name: &str) -> String {
    let workbook = kind == SourceKind::Xlsx;
    let what = if count == 1 {
        let sheet = if workbook { " sheet," } else { "" };
        format!(
            "This view is kept in this browser. Its name,{sheet} filters, sort, and hidden columns."
        )
    } else {
        let sheets = if workbook { " sheets," } else { "" };
        format!(
            "These {} views are kept in this browser. Their names,{sheets} filters, sorts, and \
             hidden columns.",
            format_count(count as u64)
        )
    };
    format!(
        "{what} Never the file or its rows. {} Turning this off forgets {}.",
        again(kind, name),
        if count == 1 { "it" } else { "them" }
    )
}

/// The keep row: `stored`, the entry's bytes where the file is kept;
/// `estimate`, what this tab's views would be written as; `count`, the
/// views kept (or to be kept).
pub fn keep_view(
    stored: Option<usize>,
    estimate: usize,
    count: usize,
    kind: SourceKind,
    name: &str,
    failed: Option<&Failed>,
    room: Option<&str>,
) -> KeepView {
    let on = stored.is_some();
    KeepView {
        on,
        label: if on { KEPT } else { KEEP },
        size: match stored {
            Some(bytes) => kb(bytes),
            None => format!("about {}", kb(estimate)),
        },
        note: on.then(|| note(count, kind, name)),
        limit: LIMIT,
        line: failed.map(|failed| failed.line(on)),
        head: failed.map(|failed| failed.head(on)),
        error: failed.is_some_and(Failed::is_error),
        held: failed == Some(&Failed::Newer),
        room: room.filter(|_| on).map(str::to_owned),
    }
}

/// The days since the epoch of `ms` in the visitor's own clock, whose
/// offset from UTC is `offset` minutes (as the page's `Date` gives it:
/// UTC minus local).
fn local_day(ms: u64, offset: i32) -> i64 {
    let local = ms as i64 - i64::from(offset) * 60_000;
    local.div_euclid(86_400_000)
}

/// The civil date of `day` days since the epoch: (year, month 1–12, day).
fn civil(day: i64) -> (i64, u32, u32) {
    // Howard Hinnant's days_from_civil, inverted.
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// When a kept file was opened, in the visitor's own clock: "today",
/// "yesterday", "6 days ago", "on Dec 2", or "on Dec 2, 2025" in another
/// year. A time after `now` (a clock set back) is today.
pub fn when(opened: u64, now: u64, offset: i32) -> String {
    let (then, today) = (local_day(opened, offset), local_day(now, offset));
    match today - then {
        ..=0 => "today".into(),
        1 => "yesterday".into(),
        days @ 2..=6 => format!("{days} days ago"),
        _ => {
            let (year, month, day) = civil(then);
            let (this_year, _, _) = civil(today);
            let month = MONTHS[month as usize - 1];
            if year == this_year {
                format!("on {month} {day}")
            } else {
                format!("on {month} {day}, {year}")
            }
        }
    }
}

/// A kept file as the first screen lists it (Start 5).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeptFileView {
    /// Its key: what its Forget names.
    pub key: String,
    /// Its name, as the device or the sample named it.
    pub name: String,
    /// Where it came from, which says what its press does: `sample` (the
    /// sample's download), `device` (the file dialog), or `url` (the
    /// address asked again).
    pub from: &'static str,
    /// "5 views · opened 2 days ago".
    pub line: String,
    /// Its Forget, asked in its row (Link 7): "Forget gcat.parquet's 5
    /// views?", with [`FORGET_NOTE`].
    pub ask: String,
}

/// Under a row's Forget's ask (Link 7), and its two presses.
pub const FORGET_NOTE: &str = "They can't be brought back.";
pub const FORGET: &str = "Forget";
pub const KEEP_THEM: &str = "Keep";

/// A kept file's Forget, asked in its row.
pub fn forget_ask(name: &str, count: usize) -> String {
    let name = crate::remote::shown_name(name);
    if count == 1 {
        format!("Forget {name}'s view?")
    } else {
        format!("Forget {name}'s {} views?", format_count(count as u64))
    }
}

/// The first screen's list of kept files, the last opened first.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListView {
    /// None with no file kept.
    pub head: Option<&'static str>,
    /// Under each row's Forget's ask, and its presses.
    pub note: &'static str,
    pub forget: &'static str,
    pub keep: &'static str,
    pub files: Vec<KeptFileView>,
    /// What was forgotten by itself since the page opened: an entry that
    /// couldn't be read, or the oldest file at the eleventh.
    pub said: Option<String>,
}

fn word(kind: SourceKind) -> &'static str {
    match Where::of(kind) {
        Where::Sample => "sample",
        // A workbook is the device's too: the file dialog.
        Where::Device | Where::Workbook => "device",
        Where::Url => "url",
    }
}

/// The list as the first screen draws it, at `now` in a clock `offset`
/// minutes behind UTC.
pub fn list_view(list: &List, now: u64, offset: i32, said: Option<String>) -> ListView {
    let files: Vec<KeptFileView> = list
        .files
        .iter()
        .map(|file| KeptFileView {
            key: file.key.clone(),
            name: file.entry.name.clone(),
            from: word(file.entry.kind),
            line: format!(
                "{} · opened {}",
                views(file.entry.views.len()),
                when(file.entry.opened, now, offset)
            ),
            ask: forget_ask(&file.entry.name, file.entry.views.len()),
        })
        .collect();
    ListView {
        head: (!files.is_empty()).then_some(LIST_HEAD),
        note: FORGET_NOTE,
        forget: FORGET,
        keep: KEEP_THEM,
        files,
        said,
    }
}

/// What the kept views' live region says as the switch turns on: `count`
/// views of the file `name` (the owner's form at Part E, 2026-12-19).
pub fn kept_said(count: usize, name: &str) -> String {
    let name = crate::remote::shown_name(name);
    if count == 1 {
        format!("{name}'s view is kept on this device.")
    } else {
        format!(
            "{name}'s {} views are kept on this device.",
            format_count(count as u64)
        )
    }
}

/// The switch turned off here: the file's views forgotten, open still.
pub fn forgotten_here(name: &str) -> String {
    format!("{} {SESSION}", forgotten(name))
}

/// A kept file's Forget, its views open nowhere.
pub fn forgotten(name: &str) -> String {
    format!(
        "{}'s views were forgotten.",
        crate::remote::shown_name(name)
    )
}

/// "Forget everything".
pub const FORGOT_ALL: &str = "Everything kept on this device was forgotten.";

/// A view moved in the list: its place, counted from All rows's, of
/// `of`.
pub fn moved(name: &str, place: usize, of: usize) -> String {
    format!(
        "{} moved to {} of {}.",
        said(name),
        format_count(place as u64),
        format_count(of as u64)
    )
}

/// The log's one entry for the views brought back: `n` of them, All rows
/// counted where it came back changed.
pub fn brought_back(n: usize) -> String {
    format!("{} brought back from this device", views(n))
}

/// The name a key gives its file: what follows its kind.
pub fn name_of_key(key: &str) -> &str {
    key.strip_prefix(entry::PREFIX)
        .and_then(|rest| rest.split_once(':'))
        .and_then(|(_, rest)| rest.split_once(':'))
        .map_or(key, |(_, name)| name)
}

/// What is said of entries that couldn't be read, each dropped alone:
/// `keys` theirs.
pub fn dropped(keys: &[String]) -> Option<String> {
    match keys {
        [] => None,
        [key] if key.as_str() == entry::SETTINGS_KEY => {
            Some("The settings kept on this device couldn't be read, so they were reset.".into())
        }
        [key] => Some(format!(
            "The views kept for {} couldn't be read, so they were forgotten.",
            said(name_of_key(key))
        )),
        keys => Some(format!(
            "The views kept for {} files couldn't be read, so they were forgotten.",
            format_count(keys.len() as u64)
        )),
    }
}

/// What is said where All rows opened as Tycho opens it, what was kept of
/// it refused over this file (`why`, a misfit's line or the controller's):
/// it stays kept until it's changed here, and there's nothing to forget.
pub fn all_rows_unfit(why: &str) -> String {
    format!("All rows opened without what was kept of it. {why}")
}

/// What the log says where the sheet a workbook's kept views were last in
/// front on is gone, and another opened: the entry, and its reply.
pub fn sheet_gone(sheet: &str) -> (String, String) {
    (
        format!("The sheet {} isn't in this file", said(sheet)),
        "Its kept views were the last in front. They stay kept, and another sheet opened.".into(),
    )
}

/// The same where the header's row kept for `sheet`, `row`, names nothing in
/// this file.
pub fn header_gone(sheet: &str, row: u32) -> (String, String) {
    (
        format!(
            "Row {} of the sheet {} holds nothing in this file",
            format_count(row.into()),
            said(sheet)
        ),
        "It named the columns when this sheet was read last, so the header row is found again."
            .into(),
    )
}

/// The notice for kept views the file doesn't fit, each its name and
/// why, and its button ([`FORGET_IT`], or [`FORGET_THEM`]).
pub fn unfit(views: &[(String, Misfit)]) -> Option<(String, &'static str)> {
    match views {
        [] => None,
        [(name, why)] => Some((
            format!("The kept view {} isn't open. {why}", said(name)),
            FORGET_IT,
        )),
        [(name, why), rest @ ..] => Some((
            format!(
                "{} kept views aren't open. {} isn't: {why}{}",
                format_count(views.len() as u64),
                said(name),
                match rest.len() {
                    1 => " One more doesn't fit this file either.".to_owned(),
                    n => format!(
                        " {} more don't fit this file either.",
                        format_count(n as u64)
                    ),
                }
            ),
            FORGET_THEM,
        )),
    }
}

/// A kept view closed as its first rows couldn't be had, or were stopped:
/// what is kept of it stays.
pub fn still_kept(name: &str) -> String {
    format!(
        "The view {} is still kept, and opens again with the file.",
        said(name)
    )
}

/// The notice's button over the view shown, another tab's change held.
pub const SHOW_THAT_VERSION: &str = "Show that version";

/// The notice over the view shown, `name`, another tab's change held:
/// `changed`, a new version of it, with [`SHOW_THAT_VERSION`]; else, a
/// close, with nothing to press.
pub fn held(name: &str, changed: bool) -> String {
    if changed {
        format!(
            "{} was changed in another tab. Leave it and it takes that version.",
            said(name)
        )
    } else {
        format!(
            "{} was closed in another tab. It stays here until you leave it.",
            said(name)
        )
    }
}

/// What is said where the view shown, `name`, couldn't take another tab's
/// version of it: `why`, where there's something to say.
pub fn version_refused(name: &str, why: &str) -> String {
    let head = format!(
        "{} was changed in another tab, and that version can't open here.",
        said(name)
    );
    if why.is_empty() {
        head
    } else {
        format!("{head} {why}")
    }
}

/// What another tab did to this file's views, as one line of this tab's
/// log: views it changed, made, and closed, by name, each once. A burst
/// is one line: what comes while the line is the log's last joins it
/// ([`There::join`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct There {
    pub changed: Vec<String>,
    pub made: Vec<String>,
    pub closed: Vec<String>,
}

impl There {
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.made.is_empty() && self.closed.is_empty()
    }

    /// `other` added, each name once in its list.
    pub fn join(&mut self, other: There) {
        let add = |to: &mut Vec<String>, from: Vec<String>| {
            for name in from {
                if !to.contains(&name) {
                    to.push(name);
                }
            }
        };
        add(&mut self.changed, other.changed);
        add(&mut self.made, other.made);
        add(&mut self.closed, other.closed);
    }

    /// The line: "Changed in another tab: heavy", and what else it did
    /// after a semicolon ("…; made there: recent; closed there: old").
    pub fn line(&self) -> String {
        let names = |names: &[String]| {
            names
                .iter()
                .map(|name| said(name))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let parts: Vec<(&str, &[String])> = [
            ("Changed", self.changed.as_slice()),
            ("Made", self.made.as_slice()),
            ("Closed", self.closed.as_slice()),
        ]
        .into_iter()
        .filter(|(_, names)| !names.is_empty())
        .collect();
        parts
            .iter()
            .enumerate()
            .map(|(at, (verb, list))| {
                if at == 0 {
                    format!("{verb} in another tab: {}", names(list))
                } else {
                    format!("{} there: {}", verb.to_lowercase(), names(list))
                }
            })
            .collect::<Vec<_>>()
            .join("; ")
    }
}

/// The page's settings as stored, for the page to apply once, right after
/// the first frame (`docs/DECISIONS.md`, "Scope", 2026-12-19, "The page's
/// settings are kept without the switch…"): every field said, a first
/// visit's included.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    /// None follows the system.
    pub theme: Option<entry::Theme>,
    pub density: crate::table::Density,
    /// Each panel open, at a wide page.
    pub left: bool,
    pub right: bool,
}

impl SettingsView {
    pub fn of(settings: &entry::Settings) -> Self {
        Self {
            theme: settings.theme,
            density: settings.density,
            left: settings.left,
            right: settings.right,
        }
    }
}

/// A setting the page says the visitor changed: `name` and its `value`,
/// each a word the page's types name; none for one this build doesn't
/// know, which the page's call refuses.
pub fn setting(settings: &mut entry::Settings, name: &str, value: &str) -> Option<()> {
    match (name, value) {
        ("theme", "light") => settings.theme = Some(entry::Theme::Light),
        ("theme", "dark") => settings.theme = Some(entry::Theme::Dark),
        ("theme", "system") => settings.theme = None,
        ("density", value) => settings.density = crate::table::Density::named(value)?,
        ("left" | "right", "open" | "closed") => {
            let open = value == "open";
            if name == "left" {
                settings.left = open;
            } else {
                settings.right = open;
            }
        }
        _ => return None,
    }
    Some(())
}
