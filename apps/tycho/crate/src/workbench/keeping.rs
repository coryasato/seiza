//! Views kept on the device, in the workbench (`docs/DECISIONS.md`,
//! "Scope", 2026-12-19, the kept views' entries; `crate::written`'s
//! `entry`, `merge`, and `keep` are the pure parts). What's here is what
//! they can't know: the open file's views, their ids, the page's storage,
//! and the clock.
//!
//! - **The page stores what the app hands it and nothing else**
//!   (`web/src/frame/kept.ts`): the crate reads a key, writes one, and
//!   removes one through the frame's sink, each at once, since
//!   `localStorage` is synchronous. The kept list is handed in after the
//!   first frame ([`Workbench::kept_list`]).
//! - **Every write is the stored entry read, this tab's changes merged
//!   into it, and the whole written back** ([`Workbench::keep_now`]):
//!   coalesced, after the frame shows a change ([`Workbench::keep_soon`]),
//!   never in a frame, and at once as the tab is hidden
//!   ([`Workbench::kept_flush`]). A write the browser refuses, or one
//!   past a cap, leaves the last entry that landed whole and says so on
//!   the switch; the next change tries again (the owner's forms, Part C).
//! - **Views come back when the file's columns are known**
//!   ([`Workbench::kept_ready`]): each kept view checked against the file
//!   (`Written::over`), made parked with a start of its own in the log
//!   (`Log::start`), its rows built as it's shown, a grouping's by its
//!   task (`Remake::kept`), the one in front in front, and one the file
//!   doesn't fit kept unopened and said with "Forget it". Rows it asks
//!   and can't have (a build failed, or stopped) are kept all the same,
//!   until the visitor changes the view ([`Workbench::close_unopened`],
//!   `crate::written::lost`).
//! - **A workbook's kept state is one for all its sheets** (`docs/DECISIONS.md`,
//!   "Scope", 2026-12-31, "A workbook's sheets are one tab's views…"), made
//!   as its first sheet is shown ([`Workbench::kept_opened`]) and lasting
//!   over a switch: what is a sheet's alone here (its views' ids, what
//!   waits for them) goes as it's left ([`Workbench::kept_sheet_left`]),
//!   its views staying in the [`Tab`]; the next's are made from there once
//!   it's read to its end ([`Workbench::sheet_ready`]), and until then
//!   nothing of the page is given to the tab ([`Kept::unmade`]). What
//!   another tab does on a sheet not shown is the tab's alone.
//! - **A file opened again under its views** (the recovery's, a
//!   correction's read) keeps its kept state; views that didn't survive it
//!   are closes ([`Workbench::kept_opened`]).
//! - **Another tab's write is heard** (the page's `storage` event,
//!   [`Workbench::kept_heard`]) and merged as a write is; what the merge
//!   says this tab does ([`Does`]) is carried out on GPUI's next turn
//!   ([`Workbench::kept_apply`]): a view new there made parked at the
//!   list's end and checked against this file; a parked view given the
//!   other tab's version in place, its earlier log entries keeping their
//!   ways back, its new start one `undo` stops at
//!   (`crate::written::merge::UNDO_THERE`); the view shown keeping what
//!   it shows, the notice saying so, until "Show that version" or it is
//!   left ([`Workbench::kept_left`]); a parked view closed; the switch
//!   off or on with the file's entry, said on the keep row. Each is one
//!   line of the log, a burst one line (`keep::There`).

use gpui_kit::*;

use super::viewing::Making;
use super::{About, Load, Notice, Workbench};
use crate::frame::with_sink;
use crate::log::Origin;
use crate::rows::{Event, Lost, Rows};
use crate::task::Kind as TaskKind;
use crate::view::{Controller, Of, SourceKind};
use crate::views::{ALL_ROWS, ViewId};
use crate::written::entry::{self, ALL_ROWS_ID, Entry, Found, Keeps, List, Settings};
use crate::written::keep::{self, Failed, KeepView, ListView, There};
use crate::written::lost::LostRows;
use crate::written::merge::{self, Does, Held, Tab, same};
use crate::written::{From, Misfit, Opening, Written};

/// How long after a change the views are written: changes within it are
/// one write.
const COALESCE: std::time::Duration = std::time::Duration::from_millis(400);

/// The time now, in ms since the epoch, as kept views hold it.
fn now() -> u64 {
    js_sys::Date::now() as u64
}

/// The visitor's clock's offset from UTC, as the page's `Date` gives it.
fn offset() -> i32 {
    js_sys::Date::new_0().get_timezone_offset() as i32
}

/// A random id of `n` letters and digits: a tab's, or a kept view's.
fn random_id(n: usize) -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    (0..n)
        .map(|_| {
            let at = (js_sys::Math::random() * ALPHABET.len() as f64) as usize;
            ALPHABET[at.min(ALPHABET.len() - 1)] as char
        })
        .collect()
}

/// Why another tab's version wasn't taken by a view here.
enum Unapplied {
    /// Not yet: a pivot waiting for its values (or frozen, as kept).
    Wait,
    /// Refused, with why where there's something to say.
    Refused(String),
}

/// What the page's storage answered a write.
enum Wrote {
    Done,
    Full,
    Off,
}

/// The stored text under `key`: none where nothing is, `Err` where the
/// browser gives the page no storage.
fn read_key(key: &str) -> Result<Option<String>, ()> {
    with_sink(|sink| sink.kept_read(key).map_err(|_| ())).unwrap_or(Ok(None))
}

fn write_key(key: &str, text: &str) -> Wrote {
    match with_sink(|sink| sink.kept_write(key, text)) {
        Some(Ok(word)) if word == "ok" => Wrote::Done,
        Some(Ok(word)) if word == "full" => Wrote::Full,
        _ => Wrote::Off,
    }
}

fn remove_key(key: &str) {
    with_sink(|sink| sink.kept_remove(key));
}

/// The stored entry under `key`, read.
fn stored_entry(key: &str) -> Result<Option<Found<Entry>>, ()> {
    Ok(read_key(key)?.map(|text| entry::read(key, &text)))
}

/// The page's storage, as the workbench keeps it.
pub(super) struct Keeping {
    /// This tab's id, which every view it changes names.
    tab: String,
    /// What is stored under Tycho's prefix, as last read or written; none
    /// until the page hands the list in.
    list: Option<List>,
    /// What was forgotten by itself since the page opened.
    said: Option<String>,
    /// The open file's, once its views can be made.
    file: Option<Kept>,
    /// The next open is a new file's, whose views are brought back
    /// (none for one opened again under its views).
    fresh: bool,
    /// A file opened, its views to bring back once they can be made.
    pending: bool,
    /// A change the frame showed, not written yet.
    due: bool,
    timer: Option<Task<()>>,
    /// The page's settings, as stored.
    settings: Settings,
    /// They were read (the list arrived): the page applies them once.
    settings_read: bool,
    /// What the merge said this tab does, to carry out with the window
    /// ([`Workbench::kept_apply`]).
    does: Vec<Does>,
    /// The open file's entry was heard removed to make room for another
    /// file's: its name, said as the switch goes off.
    room: Option<String>,
    /// The log's line of another tab's last burst, while it is the log's
    /// last entry: its id and what it says.
    there: Option<(u32, There)>,
    /// What the kept views' live region was last told
    /// ([`Workbench::kept_say`]).
    news: Option<crate::frame::ReadNews>,
    /// The frame has published `news` since it was last said: the next
    /// is news of its own, not more of the same update's.
    news_published: std::cell::Cell<bool>,
}

impl Default for Keeping {
    fn default() -> Self {
        Self {
            tab: random_id(12),
            list: None,
            said: None,
            file: None,
            fresh: true,
            pending: false,
            due: false,
            timer: None,
            settings: Settings::default(),
            settings_read: false,
            does: Vec::new(),
            room: None,
            there: None,
            news: None,
            news_published: std::cell::Cell::new(true),
        }
    }
}

/// The open file's kept state.
pub(super) struct Kept {
    key: String,
    kind: SourceKind,
    name: String,
    tab: Tab,
    /// The workbook's sheet shown has views to make once it's read to its
    /// end: what the page shows of it meanwhile isn't given to the tab.
    unmade: bool,
    /// Each open view's kept id.
    ids: Vec<(ViewId, String)>,
    /// The open views that came from what is kept, here or by another tab:
    /// one whose first rows can't be had closes and stays kept
    /// ([`Workbench::close_unopened`]).
    brought: Vec<ViewId>,
    /// What this tab last gave its [`Tab`] of each view, by kept id: a
    /// view written the same again is no change, so a view brought back
    /// as the file doesn't fit it (All rows) is never written over until
    /// the visitor changes it.
    fed: Vec<(String, Written)>,
    /// The kept views this file doesn't fit: their ids, names, and why.
    unfit: Vec<(String, String, Misfit)>,
    /// A pivot brought back whose values aren't read yet: what was
    /// written of its spread columns, given once they are.
    spread: Vec<(ViewId, Opening)>,
    /// Views brought back that their file refused once their values were
    /// read (a pivot's filter on a label that's gone): never fed, so what
    /// is kept of them stays until they're closed.
    frozen: Vec<ViewId>,
    failed: Option<Failed>,
    /// The entry's bytes as stored, while the file is kept.
    stored: Option<usize>,
    /// What each open view lost to a failure, which stays kept.
    lost: LostRows,
    /// Another tab's versions a view here couldn't take yet (a pivot
    /// waiting for its values, or one refused while parked): tried again
    /// once its values are read and as it's shown. Such a view isn't fed,
    /// so its own state is never written over the other tab's.
    pending: Vec<(ViewId, Box<Written>)>,
    /// What this tab's views would be written as, in bytes.
    estimate: usize,
    /// The views the entry holds (or would).
    count: usize,
    /// The file forgotten to make room for this one by a write that
    /// landed, said in the keep row's note until the switch turns (here or
    /// in another tab).
    room: Option<String>,
}

impl Kept {
    /// The kept state of the file `name`, `tab` its views and `all_rows`
    /// its All rows as Tycho opened it.
    fn new(kind: SourceKind, name: &str, tab: Tab, all_rows: Written) -> Self {
        let mut kept = Self {
            key: entry::key(kind, name),
            kind,
            name: name.to_owned(),
            count: tab.ids().len(),
            tab,
            unmade: false,
            ids: Vec::new(),
            brought: Vec::new(),
            fed: Vec::new(),
            unfit: Vec::new(),
            spread: Vec::new(),
            frozen: Vec::new(),
            failed: None,
            stored: None,
            lost: LostRows::default(),
            pending: Vec::new(),
            estimate: 0,
            room: None,
        };
        kept.shows(all_rows);
        // The row's estimate from the first frame it's drawn in, before any
        // change feeds the tab.
        kept.estimate = kept.estimate(0).size();
        kept
    }

    /// The file, or a sheet of it, is shown with All rows alone, as Tycho
    /// opened it (`all_rows`): what was held of the views of the one before
    /// goes, the tab's own staying.
    fn shows(&mut self, all_rows: Written) {
        let id = all_rows.id.clone().unwrap_or_default();
        self.ids = vec![(ALL_ROWS, id.clone())];
        self.fed = vec![(id, all_rows)];
        self.brought.clear();
        self.unfit.retain(Self::of_no_sheet);
        self.spread.clear();
        self.frozen.clear();
        self.pending.clear();
        self.lost = LostRows::default();
    }

    /// Whether a view that isn't open is of a sheet the workbook lacks:
    /// true of it whichever sheet is shown.
    fn of_no_sheet((_, _, why): &(String, String, Misfit)) -> bool {
        matches!(why, Misfit::Sheet(_))
    }

    fn id_of(&self, view: ViewId) -> Option<&str> {
        self.ids
            .iter()
            .find(|(id, _)| *id == view)
            .map(|(_, kept)| kept.as_str())
    }

    /// Whether view `view`'s own state is never given to the tab: a pivot
    /// waiting for its values is as it was brought back, one its file
    /// refused then stays as it was kept, and one waits to take another
    /// tab's version.
    fn unfed(&self, view: ViewId) -> bool {
        self.spread.iter().any(|(id, _)| *id == view)
            || self.frozen.contains(&view)
            || self.pending.iter().any(|(id, _)| *id == view)
    }

    fn view_of(&self, kept: &str) -> Option<ViewId> {
        self.ids
            .iter()
            .find(|(_, id)| id == kept)
            .map(|(view, _)| *view)
    }

    fn fed(&self, kept: &str) -> Option<&Written> {
        self.fed
            .iter()
            .find(|(id, _)| id == kept)
            .map(|(_, written)| written)
    }

    fn feed(&mut self, kept: &str, written: Written) {
        match self.fed.iter_mut().find(|(id, _)| id == kept) {
            Some(fed) => fed.1 = written,
            None => self.fed.push((kept.to_owned(), written)),
        }
    }

    /// What this tab has of the file, as an entry: the switch's estimate.
    fn estimate(&self, opened: u64) -> Entry {
        let mut entry = Entry::new(self.kind, &self.name, opened);
        entry.views = self
            .tab
            .ids()
            .iter()
            .filter_map(|id| self.tab.view(id).cloned())
            .collect();
        entry
    }
}

impl Workbench {
    // ---------- What the page hands in ----------

    /// The page's storage under Tycho's prefix, `(key, text)` pairs, read
    /// after the first frame, and again when the store is cleared under
    /// the tab: each entry read by itself, one that can't be read removed
    /// and said, the settings taken.
    pub(crate) fn kept_list(&mut self, stored: Vec<(String, String)>, cx: &mut Context<Self>) {
        let list = entry::list(
            stored
                .iter()
                .map(|(key, text)| (key.as_str(), text.as_str())),
        );
        for key in &list.dropped {
            remove_key(key);
        }
        if let Some(said) = keep::dropped(&list.dropped) {
            self.keeping.said = Some(said);
        }
        self.keeping.settings = list
            .settings
            .as_ref()
            .map(|(settings, _)| settings.clone())
            .unwrap_or_default();
        self.keeping.settings_read = true;
        // Handed in again: the whole store was cleared under this tab (by
        // the browser's tools, or an extension), so the open file's entry
        // is merged as another tab's write is.
        let again = self.keeping.list.is_some();
        self.keeping.list = Some(List {
            dropped: Vec::new(),
            ..list
        });
        if again && self.keeping.file.is_some() {
            self.feed_tab();
            self.write_kept(false, true, cx);
        }
        cx.notify();
    }

    // ---------- A file's open ----------

    /// The next open is a new file's: a drop, a pick, the sample, an
    /// address. Its kept views come back once it's open.
    pub(super) fn kept_fresh(&mut self) {
        self.keeping.fresh = true;
    }

    /// The file's table is made (`Load::Open`): a new file's views wait to
    /// come back ([`Workbench::kept_ready`]); a file opened again under
    /// its views keeps its kept state, the views that didn't survive it
    /// closed in it.
    pub(super) fn kept_opened(&mut self) {
        let Some((kind, name)) = self.open_source() else {
            return;
        };
        let key = entry::key(kind, &name);
        let again = !self.keeping.fresh
            && self
                .keeping
                .file
                .as_ref()
                .is_some_and(|kept| kept.key == key);
        if kind == SourceKind::Xlsx {
            if !again {
                self.keeping.file = self.all_rows_written().map(|all_rows| {
                    let (kept, _) = self.kept_of(kind, &name, all_rows);
                    kept
                });
            }
            return self.kept_sheet_shown(None, false);
        }
        if !again {
            self.keeping.fresh = false;
            self.keeping.file = None;
            self.keeping.pending = true;
            return;
        }
        let open: Vec<ViewId> = self
            .views()
            .map(|views| views.list().iter().map(|view| view.id).collect())
            .unwrap_or_default();
        let at = now();
        if let Some(kept) = &mut self.keeping.file {
            let gone: Vec<(ViewId, String)> = kept
                .ids
                .iter()
                .filter(|(view, _)| !open.contains(view))
                .cloned()
                .collect();
            for (view, id) in gone {
                kept.tab.closed(&id, at);
                kept.ids.retain(|(open, _)| *open != view);
                kept.fed.retain(|(fed, _)| *fed != id);
            }
            kept.spread.retain(|(view, _)| open.contains(view));
        }
        self.keeping.due = true;
    }

    /// The open file's All rows as it is now, as it's kept.
    fn all_rows_written(&self) -> Option<Written> {
        let (_, all) = self.view_parts(ALL_ROWS)?;
        let name = crate::views::Name::written("All rows", false, false)?;
        let id = entry::all_rows_id(all.source().sheet.as_deref());
        Some(Written::kept(all, &name, &id, 0))
    }

    /// The kept state of the file just opened, and what is stored of it, if
    /// this build reads it.
    fn kept_of(&self, kind: SourceKind, name: &str, all_rows: Written) -> (Kept, Option<Entry>) {
        let (key, at) = (entry::key(kind, name), now());
        let new = || Tab::new(&self.keeping.tab, kind, name, all_rows.clone(), at);
        let found = stored_entry(&key).ok().flatten();
        match (entry::keeps(found.as_ref()), found) {
            (Keeps::Yes, Some(Found::Read(entry))) => {
                let tab = Tab::back(&self.keeping.tab, &entry, at);
                let mut kept = Kept::new(kind, name, tab, all_rows);
                kept.stored = read_key(&key).ok().flatten().map(|text| text.len());
                (kept, Some(entry))
            }
            (keeps, _) => {
                let mut kept = Kept::new(kind, name, new(), all_rows);
                kept.failed = (keeps == Keeps::Newer).then_some(Failed::Newer);
                (kept, None)
            }
        }
    }

    // ---------- A workbook's sheets ----------

    /// What is stored of the workbook `name`, if it's kept.
    pub(super) fn kept_entry(&self, name: &str) -> Option<Entry> {
        match stored_entry(&entry::key(SourceKind::Xlsx, name)) {
            Ok(Some(Found::Read(entry))) => Some(entry),
            _ => None,
        }
    }

    /// How `sheet` of the open workbook is read by what this tab has of its
    /// views; none where it has none.
    pub(super) fn kept_reading(&self, sheet: &str) -> Option<crate::read::Corrections> {
        let kept = self.keeping.file.as_ref()?;
        let all = kept.tab.view(&entry::all_rows_id(Some(sheet)))?;
        Some(all.source.read.clone().unwrap_or_default())
    }

    /// How many views this tab has of `sheet`, All rows with them.
    pub(super) fn sheet_views(&self, sheet: &str) -> usize {
        self.keeping.file.as_ref().map_or(0, |kept| {
            let views = kept.tab.views();
            views
                .filter(|view| view.source.sheet.as_deref() == Some(sheet))
                .count()
        })
    }

    /// Whether the sheet shown has views still to be made, once it's read.
    pub(super) fn sheet_unmade(&self) -> bool {
        self.keeping.file.as_ref().is_some_and(|kept| kept.unmade)
    }

    /// The sheet shown closes for another of its workbook: its views are
    /// given to the tab, which keeps them, and what another tab did to one
    /// meanwhile is taken. The view in front, by its kept id; none where its
    /// views weren't made yet, which the tab has as they were.
    pub(super) fn kept_sheet_left(&mut self) -> Option<String> {
        self.feed_tab();
        let read = self.recovering.corrections().stored();
        let kept = self.keeping.file.as_mut()?;
        if std::mem::replace(&mut kept.unmade, true) {
            // A correction made while its views waited is the sheet's all
            // the same: only what this tab changed of it is given.
            let opened = kept.fed.first().map(|(_, all)| all.source.clone());
            if let Some(opened) = opened.filter(|opened| opened.read != read) {
                kept.tab.read_as(opened.sheet.as_deref(), read, now());
            }
            return None;
        }
        kept.tab.leave_sheet();
        // One closed in another tab, held as it was shown, is gone: the
        // tab's front is then its sheet's All rows.
        Some(kept.tab.front().to_owned())
    }

    /// A sheet of the workbook is shown with All rows alone: what the tab
    /// has of its views waits for its rows ([`Workbench::sheet_ready`]), the
    /// one under the kept id `front` in front. `anew`: read with another
    /// header's row than they were, so they close.
    pub(super) fn kept_sheet_shown(&mut self, front: Option<&str>, anew: bool) {
        self.keeping.fresh = false;
        self.keeping.pending = true;
        self.keeping.due = true;
        let Some(all_rows) = self.all_rows_written() else {
            return;
        };
        let at = now();
        let Some(kept) = &mut self.keeping.file else {
            return;
        };
        kept.shows(all_rows.clone());
        let sheet = all_rows.source.sheet.clone().unwrap_or_default();
        if anew {
            kept.tab.close_sheet(&sheet, at);
            kept.tab.changed(all_rows.clone(), at);
        } else {
            // Opened otherwise than it was kept (a link's way, or a header's
            // row found again): that is how it's read from here.
            let read = all_rows.source.read.clone();
            kept.tab.read_as(Some(&sheet), read, at);
        }
        kept.tab.show_sheet(all_rows.clone(), front);
        // Nothing to bring back: the page's own from here.
        let views = kept.tab.of_sheet(Some(&sheet));
        kept.unmade = !matches!(views.as_slice(), [all] if same(all, &all_rows));
        if kept.unmade {
            kept.tab.leave_sheet();
        } else {
            kept.tab.made_again();
        }
        kept.estimate = kept.estimate(0).size();
        if !kept.tab.keeping() {
            kept.count = kept.tab.ids().len();
        }
    }

    /// The sheet shown is read to its end: the views the tab has of it are
    /// made, the one in front shown; and on the workbook's first, the kept
    /// views of a sheet this file doesn't have are said.
    fn sheet_ready(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = self.open_sheet_name().map(str::to_owned) else {
            return;
        };
        let missing = self.kept_missing();
        let back = self.sheets.been_to(&sheet);
        if let Some(kept) = &mut self.keeping.file {
            let unmade = std::mem::replace(&mut kept.unmade, false);
            kept.tab.made_again();
            // With none waiting, those another tab made while it was read.
            let mut views = kept.tab.of_sheet(Some(&sheet));
            views.retain(|view| {
                let id = view.id.as_deref().unwrap_or_default();
                unmade || kept.view_of(id).is_none()
            });
            if unmade {
                // What another tab did since is in these already.
                self.keeping
                    .does
                    .retain(|does| matches!(does, Does::SwitchOff | Does::SwitchOn | Does::Remove));
            }
            // A sheet's own views, back as this tab left them, are no news.
            if !views.is_empty() {
                self.bring_back(&views, !back, window, cx);
            }
        }
        if let Some(kept) = &mut self.keeping.file
            && !missing.is_empty()
        {
            kept.unfit.extend(missing);
            self.say_unfit(None);
        }
        self.keeping.due = true;
        self.keep_soon(cx);
        cx.notify();
    }

    /// The kept views of a sheet the open workbook doesn't have, or of one
    /// with no cells, All rows of it left out: kept, and not open. Each is
    /// told once.
    fn kept_missing(&mut self) -> Vec<(String, String, Misfit)> {
        let sheets: Vec<String> = self
            .book_sheets()
            .iter()
            .filter(|sheet| sheet.cells)
            .map(|sheet| sheet.name.clone())
            .collect();
        let Some(kept) = &mut self.keeping.file else {
            return Vec::new();
        };
        let missing: Vec<(String, String, Misfit)> = kept
            .tab
            .views()
            .filter_map(|view| {
                let (id, sheet) = (view.id.clone()?, view.source.sheet.clone()?);
                if sheets.contains(&sheet) || entry::is_all_rows(&id) {
                    return None;
                }
                let name = view.name(From::Kept).map(|name| name.text());
                let name = name.unwrap_or_else(|| "a view".into());
                Some((id, name, Misfit::Sheet(sheet)))
            })
            .collect();
        for (id, _, _) in &missing {
            kept.tab.unopened(id);
        }
        missing
    }

    /// The open file's kind and name.
    fn open_source(&self) -> Option<(SourceKind, String)> {
        let Load::Open { view, .. } = &self.load else {
            return None;
        };
        let source = view.source();
        Some((source.kind, source.name.clone()))
    }

    /// The corrections a kept CSV of `name` was read with, to read it with
    /// from its first chunk: All rows' (every view of a file has one
    /// reading).
    pub(super) fn kept_corrections(&self, name: &str) -> crate::read::Corrections {
        let key = entry::key(SourceKind::Csv, name);
        match stored_entry(&key) {
            Ok(Some(Found::Read(entry))) => entry
                .view(ALL_ROWS_ID)
                .and_then(|all| all.source.read.clone())
                .unwrap_or_default(),
            _ => Default::default(),
        }
    }

    /// The file's views can be made (a Parquet file open, a CSV read to
    /// its end or stopped): on GPUI's next turn, with the window,
    /// [`Workbench::kept_ready`].
    pub(super) fn kept_ready_soon(&mut self, cx: &mut Context<Self>) {
        if !self.keeping.pending {
            return;
        }
        let (window, this) = (self.window, cx.entity().downgrade());
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.kept_ready(window, cx);
                    // A CSV still being read waits for its end.
                    if !this.keeping.pending {
                        this.link_ready(window, cx);
                    }
                });
            });
        });
    }

    /// A new file's views can be made: the file's entry read, and its
    /// views brought back where it's kept.
    pub(super) fn kept_ready(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.keeping.pending {
            return;
        }
        // A CSV still being read makes no view: its end calls again.
        if let Load::Open {
            csv: Some(load), ..
        } = &self.load
            && load.state == super::IngestState::Loading
        {
            return;
        }
        self.keeping.pending = false;
        let Some((kind, name)) = self.open_source() else {
            return;
        };
        // A workbook's kept state is there already, as its sheet was shown.
        if kind == SourceKind::Xlsx {
            return self.sheet_ready(window, cx);
        }
        let Some(all_rows) = self.all_rows_written() else {
            return;
        };
        let (kept, entry) = self.kept_of(kind, &name, all_rows);
        self.keeping.file = Some(kept);
        if let Some(entry) = entry {
            self.bring_back(&entry.views, true, window, cx);
        }
        self.keeping.due = true;
        self.keep_soon(cx);
    }

    /// `views`, kept, made over the open file: each checked against its
    /// columns, made parked, its start in the log; the one in front shown;
    /// one the file doesn't fit kept unopened, and said.
    fn bring_back(
        &mut self,
        views: &[Written],
        say: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((source, file)) = self.file_parts(cx) else {
            return;
        };
        let file_columns = file.columns().to_vec();
        let room = crate::view::Room::of(window);
        let mut brought = 0;
        let mut unfit = Vec::new();
        // All rows is open whatever it was kept as: where what was kept of
        // it doesn't fit, that is said, with nothing to forget.
        let mut all_rows = None;
        for written in views {
            let Some(id) = written.id.clone() else {
                continue;
            };
            let is_all_rows = entry::is_all_rows(&id);
            let name = written
                .name(From::Kept)
                .map(|name| name.text())
                .unwrap_or_else(|| "a view".into());
            let opened = written.over(&file_columns).and_then(|opening| {
                let mut view = self.made(&opening, &file, room);
                opening.settle(&mut view)?;
                Ok((opening, view))
            });
            let (opening, view) = match opened {
                Ok(made) => made,
                Err(why) if is_all_rows => {
                    all_rows = Some(keep::all_rows_unfit(&why.to_string()));
                    continue;
                }
                Err(why) => {
                    unfit.push((id, name, why));
                    continue;
                }
            };
            if is_all_rows {
                match self.kept_all_rows(view, window, cx) {
                    Ok(true) => brought += 1,
                    Ok(false) => {}
                    Err(why) => all_rows = Some(keep::all_rows_unfit(&why)),
                }
                continue;
            }
            match self.kept_view(
                written,
                Some(&id),
                opening,
                view,
                &source,
                Origin::Device,
                cx,
            ) {
                Some(_) => brought += 1,
                // The list's ceiling: an entry holds no more views than it,
                // so only views open before these meet it. Kept, unopened.
                None => {
                    if let Some(kept) = &mut self.keeping.file {
                        kept.tab.unopened(&id);
                    }
                }
            }
        }
        // Each view the file didn't fit stays kept and unopened, and is
        // said; All rows is open whatever it was kept as.
        let any_unfit = !unfit.is_empty();
        if let Some(kept) = &mut self.keeping.file {
            for (id, _, _) in &unfit {
                kept.tab.unopened(id);
            }
            kept.unfit.retain(Kept::of_no_sheet);
            kept.unfit.extend(unfit);
        }
        // The one in front, in front.
        let front = self
            .keeping
            .file
            .as_ref()
            .and_then(|kept| kept.view_of(kept.tab.front()));
        if let Some(front) = front
            && front != ALL_ROWS
        {
            self.switch_view(front, window, cx);
        }
        // A sheet's own views, back as its workbook left them, are no news.
        if brought > 0 && say {
            self.kept_say(format!("{}.", keep::brought_back(brought)));
            self.log.note(
                None,
                keep::brought_back(brought),
                crate::log::Reply::Answer(String::new()),
                crate::log::Origin::Device,
                crate::log::now(),
            );
        }
        if any_unfit || all_rows.is_some() {
            self.say_unfit(all_rows);
        }
        self.publish_views();
        cx.notify();
    }

    /// A kept view's controller, made as Tycho opens one made of the same
    /// thing over the open file (a grouped one fitted to the window's table).
    pub(super) fn made(
        &self,
        opening: &Opening,
        file: &Controller,
        room: crate::view::Room,
    ) -> Controller {
        let mut source = file.view().source;
        let mut view = match &opening.of {
            Some(Of::Grouping(grouping)) => {
                source.rows = 0;
                let labels = grouping.labels(&opening.columns).unwrap_or_default();
                opening.made(source).labeled(labels)
            }
            _ => {
                let mut view = opening.made(source);
                if let Some(why) = file.sort_refusal() {
                    view = view.unsortable(why.to_owned());
                }
                view
            }
        };
        view.fit_to_table(room);
        view
    }

    /// All rows as it was kept: given its state as `undo` gives one back,
    /// its start in the log, its rows asked. Whether it changed, or why
    /// its state was refused.
    fn kept_all_rows(
        &mut self,
        view: Controller,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<bool, String> {
        let state = view.view();
        let same = self
            .view_parts(ALL_ROWS)
            .is_some_and(|(_, all)| all.view() == state);
        if same {
            return Ok(false);
        }
        if self.views().map(crate::views::Views::current) != Some(ALL_ROWS) {
            self.switch_view(ALL_ROWS, window, cx);
        }
        self.restore(&state, window, cx)?;
        let entry = self.log.start(ALL_ROWS, state.clone(), Origin::Device);
        let rows = Rows::of(&state);
        self.kept_coming(ALL_ROWS, entry, &rows);
        self.rows_event(ALL_ROWS, crate::rows::Event::Back { entry, rows }, cx);
        Ok(true)
    }

    /// A kept view made parked: its name, its start in the log (`origin`,
    /// the device's, another tab's, or a link's), its rows opened (built
    /// when it's shown; a grouping's by its task). `kept_id`, its kept id;
    /// none for a link's, which takes one as any new view does. Its id;
    /// none where the list has no room.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn kept_view(
        &mut self,
        written: &Written,
        kept_id: Option<&str>,
        opening: Opening,
        view: Controller,
        source: &crate::table::Source,
        origin: Origin,
        cx: &mut Context<Self>,
    ) -> Option<ViewId> {
        let (kind, task) = match view.of() {
            Some(Of::Grouping(_)) => (crate::views::Kind::Group, Some(TaskKind::Group)),
            Some(Of::AllRows { .. }) => (crate::views::Kind::Rows, Some(TaskKind::AllRows)),
            None => (crate::views::Kind::Rows, None),
        };
        let (table_source, rows) = match view.of() {
            Some(Of::Grouping(grouping)) => (
                crate::table::Source::Stored(crate::table::Stored {
                    table: String::new(),
                    rows: 0,
                    paint: None,
                    repeated: 0,
                    count: grouping.keys.len(),
                }),
                0,
            ),
            _ => (source.clone(), view.view().source.rows),
        };
        // A link's name is text from outside.
        let name = written.name(match origin {
            Origin::Link => From::Link,
            _ => From::Kept,
        });
        let base = name
            .as_ref()
            .map(crate::views::Name::text)
            .unwrap_or_else(|| "All rows".into());
        let state = view.view();
        let pivot = opening.is_pivot();
        let making = Making {
            base: base.clone(),
            kind,
            view,
            source: table_source,
            rows,
            stored: None,
            made_by_task: task.is_some(),
        };
        let id = self.add_view(making, ALL_ROWS, cx).ok()?;
        if let Some(name) = name
            && let Load::Open { views, .. } = &mut self.load
        {
            views.set_name(id, name);
        }
        if let Some(task) = task {
            self.set_remake(id, super::tasks::Remake::kept(task, &base));
            if let Load::Open { views, .. } = &mut self.load
                && let Some(slot) = views.get_mut(id)
            {
                slot.payload.remaking = true;
            }
        }
        let entry = self.log.start(id, state.clone(), origin);
        let rows = Rows::of(&state);
        self.rows_event(id, crate::rows::Event::Opened { entry, rows }, cx);
        if let Some(kept) = &mut self.keeping.file {
            if let Some(kept_id) = kept_id {
                kept.ids.push((id, kept_id.to_owned()));
                kept.brought.push(id);
            }
            if pivot {
                kept.spread.push((id, opening));
            }
        }
        Some(id)
    }

    /// The notice for kept views this file doesn't fit, with "Forget it",
    /// after what's said of All rows where it opened without what was kept
    /// of it (`all_rows`), which has nothing to forget.
    fn say_unfit(&mut self, all_rows: Option<String>) {
        let Some(kept) = &self.keeping.file else {
            return;
        };
        let views: Vec<(String, Misfit)> = kept
            .unfit
            .iter()
            .map(|(_, name, why)| (name.clone(), why.clone()))
            .collect();
        let notice = match (all_rows, keep::unfit(&views)) {
            (all_rows, Some((text, button))) => {
                let text = match all_rows {
                    Some(all_rows) => format!("{all_rows} {text}"),
                    None => text,
                };
                Notice::new(text.into(), false, About::Kept(button))
            }
            (Some(all_rows), None) => Notice::new(all_rows.into(), false, About::File),
            (None, None) => return,
        };
        self.opening_notice(notice);
    }

    /// A pivot brought back whose values were just read: what was written
    /// of its spread columns, once (`Workbench::spread_read`).
    pub(super) fn kept_spread(&mut self, view: ViewId) -> Option<Opening> {
        let kept = self.keeping.file.as_mut()?;
        let at = kept.spread.iter().position(|(id, _)| *id == view)?;
        Some(kept.spread.remove(at).1)
    }

    /// What pivot `view` was written with, while its values aren't read.
    pub(super) fn kept_opening(&self, view: ViewId) -> Option<&Opening> {
        let kept = self.keeping.file.as_ref()?;
        let waits = kept.spread.iter().find(|(id, _)| *id == view)?;
        Some(&waits.1)
    }

    /// View `view` closes as its first rows failed or were stopped. One
    /// brought back from what is kept isn't closed there: it stays kept as
    /// it was, not open here, and that is said, after the failure's notice
    /// where one was (`refused`).
    pub(super) fn close_unopened(
        &mut self,
        view: ViewId,
        refused: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self
            .views()
            .and_then(|views| views.get(view))
            .map(|slot| slot.name.text());
        self.close_view(view, window, cx);
        // Where it couldn't close, it is open and kept as any.
        let open = self.views().is_some_and(|views| views.is_open(view));
        let (Some(name), false) = (name, open) else {
            return;
        };
        let Some(kept) = &mut self.keeping.file else {
            return;
        };
        if !kept.brought.contains(&view) {
            return;
        }
        let Some(id) = kept.id_of(view).map(str::to_owned) else {
            return;
        };
        // One closed in another tab, held while this one showed it, went
        // from the tab as it closed here: it isn't kept.
        let stays = kept.tab.unopened(&id);
        kept.ids.retain(|(open, _)| *open != view);
        kept.fed.retain(|(fed, _)| *fed != id);
        kept.spread.retain(|(open, _)| *open != view);
        kept.pending.retain(|(open, _)| *open != view);
        // With the switch off, nothing is kept to say so of.
        if !stays || !kept.tab.keeping() {
            return;
        }
        let line = keep::still_kept(&name);
        match &mut self.notice {
            Some(notice) if refused => notice.text = format!("{} {line}", notice.text).into(),
            // Stopped, or failed with its line gone since: beside what is
            // up, which may be about another view.
            _ => self.opening_notice(Notice::new(line.into(), false, About::Click)),
        }
        cx.notify();
    }

    // ---------- Rows lost to a failure ----------

    /// Open view `view` was given a kept version, `entry` its start in the
    /// log, whose `rows` are asked now.
    fn kept_coming(&mut self, view: ViewId, entry: u32, rows: &Rows) {
        if let Some(kept) = &mut self.keeping.file {
            kept.lost.comes(view, entry, rows);
        }
    }

    /// `event` is about to reach view `view`'s rows.
    pub(super) fn kept_rows_event(&mut self, view: ViewId, event: &Event) {
        let asked = match event {
            Event::Step { .. } => self.machine(view).map(|machine| machine.asked().clone()),
            _ => None,
        };
        let Some(kept) = &mut self.keeping.file else {
            return;
        };
        match (event, asked) {
            (Event::Step { rows, .. }, Some(asked)) => kept.lost.stepped(view, &asked, rows),
            (Event::Reread { dropped }, _) => kept.lost.reread(view, dropped),
            _ => {}
        }
    }

    /// View `view`'s rows heard an event, its effects carried out: the
    /// rows that `landed`, and what it `lost` to a failure, no step of the
    /// visitor's changing them. What is kept of it keeps those until the
    /// visitor changes the view, as one that closes stays kept whole
    /// (`crate::written::lost`).
    pub(super) fn kept_rows_heard(
        &mut self,
        view: ViewId,
        landed: Option<&Rows>,
        lost: Option<Lost>,
    ) {
        if let Some(rows) = landed
            && let Some(kept) = &mut self.keeping.file
        {
            kept.lost.landed(view, rows);
        }
        if let Some(lost) = lost {
            self.kept_lost(view, lost);
        }
        let Load::Open { views, .. } = &self.load else {
            return;
        };
        let machine = views.get(view).map(|slot| &slot.payload.machine);
        if let Some(kept) = &mut self.keeping.file {
            kept.lost.heard(view, |entry| {
                machine.is_some_and(|machine| machine.waits_on(entry))
            });
        }
    }

    fn kept_lost(&mut self, view: ViewId, lost: Lost) {
        // With the switch off nothing is kept to lose: turned on, it keeps
        // what's on screen.
        let Some(kept) = (self.keeping.file.as_ref()).filter(|kept| kept.tab.keeping()) else {
            return;
        };
        let Some((_, controller)) = self.view_parts(view) else {
            return;
        };
        let now = Rows::of(&controller.view());
        let Some(rows) = kept.lost.kept_rows(view, lost, &now) else {
            return;
        };
        let Some(name) = self
            .views()
            .and_then(|views| views.get(view))
            .map(|slot| &slot.name)
        else {
            return;
        };
        let drawn = Written::kept(controller, name, "", 0);
        let mut had = controller.clone();
        had.set_filters(rows.filters);
        had.set_sort(super::rowing::sort_index(&had, rows.sort.as_ref()));
        let whole = Written::kept(&had, name, "", 0);
        if let Some(kept) = &mut self.keeping.file {
            kept.lost.lose(view, now, drawn, whole);
        }
    }

    /// Whether no rows of view `view` are waited for.
    fn rows_rest(&self, view: ViewId) -> bool {
        self.machine(view).is_none_or(|machine| !machine.waits())
    }

    /// A pivot brought back that its file refused once its values were
    /// read: what is kept of it stays as it was.
    pub(super) fn kept_frozen(&mut self, view: ViewId) {
        if let Some(kept) = &mut self.keeping.file {
            kept.frozen.push(view);
        }
    }

    // ---------- Writing ----------

    /// After the frame showed a change: the views written once no change
    /// came for a moment, off the frame.
    pub(super) fn keep_soon(&mut self, cx: &mut Context<Self>) {
        if !self.keeping.due || self.keeping.timer.is_some() || self.keeping.file.is_none() {
            return;
        }
        self.keeping.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COALESCE).await;
            let _ = this.update(cx, |this, cx| {
                this.keeping.timer = None;
                this.keep_now(cx);
            });
        }));
    }

    /// The frame changed: a kept view may have.
    pub(super) fn kept_due(&mut self) {
        self.keeping.due = true;
    }

    /// The tab is hidden or left (`App.kept_flush`): what's due, written
    /// now.
    pub(crate) fn kept_flush(&mut self, cx: &mut Context<Self>) {
        self.keeping.timer = None;
        self.keep_now(cx);
    }

    /// This tab's views given to its [`Tab`], then, where the file is
    /// kept, merged with what's stored and written back.
    pub(super) fn keep_now(&mut self, cx: &mut Context<Self>) {
        self.keeping.due = false;
        let Some((kind, name)) = self.open_source() else {
            return;
        };
        if self
            .keeping
            .file
            .as_ref()
            .is_none_or(|kept| kept.key != entry::key(kind, &name))
        {
            return;
        }
        self.feed_tab();
        self.write_kept(false, false, cx);
    }

    /// Each open view as it is now, to the tab: a new one made, a changed
    /// one changed, a closed one closed; then the list's order and the
    /// view in front.
    fn feed_tab(&mut self) {
        // A sheet's views wait for its rows: the tab's are what is kept.
        if self.sheet_unmade() {
            return;
        }
        let at = now();
        let Some(views) = self.views() else {
            return;
        };
        let current = views.current();
        let now_open: Vec<(ViewId, crate::views::Name)> = views
            .list()
            .iter()
            .map(|view| (view.id, view.name.clone()))
            .collect();
        let mut fresh = Vec::new();
        let mut written = Vec::new();
        let Some(kept) = self.keeping.file.as_ref() else {
            return;
        };
        for (view, name) in &now_open {
            if kept.unfed(*view) {
                continue;
            }
            let Some((_, controller)) = self.view_parts(*view) else {
                continue;
            };
            match kept.id_of(*view) {
                Some(id) => {
                    let now = Written::kept(controller, name, id, 0);
                    written.push((*view, id.to_owned(), now, self.rows_rest(*view)));
                }
                None => {
                    let id = random_id(16);
                    let now = Written::kept(controller, name, &id, 0);
                    fresh.push((*view, now, id, self.rows_rest(*view)));
                }
            }
        }
        let Some(kept) = self.keeping.file.as_mut() else {
            return;
        };
        if !kept.tab.keeping() {
            kept.lost.clear();
        }
        for (view, id, now, rests) in written {
            let view = kept.lost.given(view, now, rests);
            if kept.fed(&id).is_some_and(|fed| same(fed, &view)) {
                continue;
            }
            kept.tab.changed(view.clone(), at);
            kept.feed(&id, view);
        }
        for (view, now, id, rests) in fresh {
            let written = kept.lost.given(view, now, rests);
            kept.tab.made(written.clone(), at);
            kept.ids.push((view, id.clone()));
            kept.feed(&id, written);
        }
        let open: Vec<ViewId> = now_open.iter().map(|(view, _)| *view).collect();
        let gone: Vec<(ViewId, String)> = kept
            .ids
            .iter()
            .filter(|(view, _)| !open.contains(view))
            .cloned()
            .collect();
        for (view, id) in gone {
            kept.tab.closed(&id, at);
            kept.ids.retain(|(open, _)| *open != view);
            kept.fed.retain(|(fed, _)| *fed != id);
            kept.pending.retain(|(open, _)| *open != view);
        }
        let order: Vec<String> = now_open
            .iter()
            .filter_map(|(view, _)| kept.id_of(*view).map(str::to_owned))
            .collect();
        let order: Vec<&str> = order.iter().map(String::as_str).collect();
        let front = kept.id_of(current).or(kept.id_of(ALL_ROWS));
        let front = front.unwrap_or(ALL_ROWS_ID).to_owned();
        kept.tab.arrange(&order, &front);
        kept.estimate = kept.estimate(0).size();
        if !kept.tab.keeping() {
            kept.count = kept.tab.ids().len();
        }
        // An edit here over another tab's change held for the view shown
        // is the later change: the notice goes with what was held.
        let held = kept.tab.held(kept.tab.front()).is_some();
        if !held {
            self.clear_notice_about(&[About::Held(true), About::Held(false)]);
        }
    }

    /// The file's entry merged and written, where it's kept: `turned_on`,
    /// the switch was just pressed, so a write that fails turns it off
    /// again; `heard`, another tab wrote it, which may turn the switch on
    /// here too. A newer Tycho's entry is left as it is.
    fn write_kept(&mut self, turned_on: bool, heard: bool, cx: &mut Context<Self>) {
        let at = now();
        let Some(kept) = self.keeping.file.as_mut() else {
            return;
        };
        if !kept.tab.keeping() && !heard {
            // Not kept: nothing is read for it until another tab's write
            // is heard, whose entry would switch it on.
            return;
        }
        let stored = match stored_entry(&kept.key) {
            Ok(Some(Found::Read(entry))) => Some(entry),
            Ok(Some(Found::Newer)) => {
                kept.failed = Some(Failed::Newer);
                kept.tab.off();
                kept.stored = None;
                cx.notify();
                return;
            }
            Ok(Some(Found::Unreadable) | None) => None,
            Err(()) => {
                kept.failed = Some(Failed::Off);
                if turned_on {
                    kept.tab.off();
                }
                cx.notify();
                return;
            }
        };
        let merged = merge::merge(stored.as_ref(), &kept.tab, at);
        kept.tab.take(stored.as_ref(), &merged);
        let does = merged.does.clone();
        let Some(mut entry) = merged.entry else {
            if let Some(stored) = &stored {
                kept.stored = Some(stored.size());
                kept.count = stored.views.len();
            }
            self.kept_does(does, cx);
            return;
        };
        entry::bound(&mut entry.closed, at);
        if let Err(past) = entry.fits() {
            let names: Vec<(String, String)> = entry
                .views
                .iter()
                .map(|view| {
                    (
                        view.id.clone().unwrap_or_default(),
                        view.name.clone().unwrap_or_else(|| "All rows".into()),
                    )
                })
                .collect();
            kept.failed = Some(Failed::of(&past, |id| {
                names
                    .iter()
                    .find(|(kept, _)| kept == id)
                    .map(|(_, name)| name.clone())
                    .unwrap_or_default()
            }));
            if turned_on {
                kept.tab.off();
            }
            self.kept_does(does, cx);
            cx.notify();
            return;
        }
        // At the eleventh file, the one opened longest ago is forgotten.
        let key = kept.key.clone();
        let text = entry.text();
        let forgotten: Vec<(String, String)> = self
            .keeping
            .list
            .as_ref()
            .map(|list| {
                list.room_for(&key)
                    .iter()
                    .map(|file| (file.key.clone(), file.entry.name.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let Some(kept) = self.keeping.file.as_mut() else {
            return;
        };
        let wrote = write_key(&key, &text);
        let mut landed: Vec<String> = Vec::new();
        match wrote {
            Wrote::Done => {
                kept.tab.wrote(&entry);
                kept.failed = None;
                kept.stored = Some(text.len());
                kept.count = entry.views.len();
                for (key, name) in &forgotten {
                    remove_key(key);
                    let said = entry::forgotten_said(name);
                    kept.room = Some(said.clone());
                    self.keeping.said = Some(said.clone());
                    landed.push(said);
                }
                if let Some(list) = &mut self.keeping.list {
                    list.files
                        .retain(|file| !forgotten.iter().any(|(gone, _)| *gone == file.key));
                    let file = entry::File {
                        key: key.clone(),
                        bytes: text.len(),
                        entry,
                    };
                    match list.files.iter_mut().find(|kept| kept.key == key) {
                        Some(kept) => *kept = file,
                        None => list.files.insert(0, file),
                    }
                    list.files.sort_by(|a, b| {
                        b.entry.opened.cmp(&a.entry.opened).then(a.key.cmp(&b.key))
                    });
                }
            }
            Wrote::Full | Wrote::Off => {
                kept.failed = Some(match wrote {
                    Wrote::Full => Failed::Full,
                    _ => Failed::Off,
                });
                // Turned on and refused, the switch stays off.
                if turned_on {
                    kept.tab.off();
                }
            }
        }
        // A file forgotten by a write that landed is said as it lands, in
        // the one live region (the first screen's list holds it too).
        for said in landed {
            self.kept_say(said);
        }
        self.kept_does(does, cx);
        cx.notify();
    }

    /// What a merge said this tab does with another tab's changes: carried
    /// out on GPUI's next turn, with the window ([`Workbench::kept_apply`]).
    /// The [`Tab`] has taken them already.
    fn kept_does(&mut self, does: Vec<Does>, cx: &mut Context<Self>) {
        if does.is_empty() {
            return;
        }
        self.keeping.does.extend(does);
        let (window, this) = (self.window, cx.entity().downgrade());
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| this.kept_apply(window, cx));
            });
        });
        cx.notify();
    }

    // ---------- Another tab ----------

    /// Another tab wrote `text` under `key`, or removed it (none): the
    /// list kept as storage holds it, and where it's the open file's
    /// entry, merged as a write is, what the merge says carried out.
    pub(crate) fn kept_heard(
        &mut self,
        key: String,
        text: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Before the list is handed in, its read holds whatever is heard.
        let Some(list) = &mut self.keeping.list else {
            return;
        };
        let room = text.is_none() && list.forgot_for_room(&key);
        list.heard(&key, text.as_deref());
        let open = self
            .keeping
            .file
            .as_ref()
            .filter(|kept| kept.key == key)
            .map(|kept| kept.name.clone());
        if let Some(name) = open {
            self.keeping.room = room.then_some(name);
            self.feed_tab();
            self.write_kept(false, true, cx);
            self.kept_apply(window, cx);
        }
        cx.notify();
    }

    /// The view under the kept id `id`, and its name as it's written.
    fn kept_named(&self, id: &str) -> Option<(ViewId, String)> {
        let view = self.keeping.file.as_ref()?.view_of(id)?;
        let name = self.views()?.get(view).map(|slot| slot.name.text())?;
        Some((view, name))
    }

    /// What the merge said, carried out: each a line of the log's, a burst
    /// one line.
    pub(super) fn kept_apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let does = std::mem::take(&mut self.keeping.does);
        if does.is_empty() {
            return;
        }
        let mut there = There::default();
        let mut unfit = false;
        for did in does {
            match did {
                Does::Add(written) => {
                    if let Some(added) = self.kept_add(&written, window, cx) {
                        match added {
                            Ok(name) => there.made.push(name),
                            Err(()) => unfit = true,
                        }
                    }
                }
                Does::Change(written) => {
                    let Some(id) = written.id.clone() else {
                        continue;
                    };
                    let Some((view, _)) = self.kept_named(&id) else {
                        continue;
                    };
                    if let Some(name) = self.kept_take(view, &id, written, window, cx) {
                        there.changed.push(name);
                    }
                }
                Does::Hold { id, held } => self.kept_hold(&id, &held, window, cx),
                Does::Close(id) => {
                    let Some((view, name)) = self.kept_named(&id) else {
                        continue;
                    };
                    if let Some(kept) = &mut self.keeping.file {
                        kept.ids.retain(|(open, _)| *open != view);
                        kept.fed.retain(|(fed, _)| *fed != id);
                        kept.spread.retain(|(open, _)| *open != view);
                        kept.pending.retain(|(open, _)| *open != view);
                    }
                    self.close_view(view, window, cx);
                    there.closed.push(name);
                }
                Does::SwitchOff => {
                    let room = self.keeping.room.take();
                    if let Some(kept) = &mut self.keeping.file {
                        kept.stored = None;
                        kept.room = None;
                        let failed = match room {
                            Some(name) => Failed::Room { name },
                            None => Failed::OffThere,
                        };
                        let line = failed.line(false);
                        kept.failed = Some(failed);
                        self.kept_say(line);
                    }
                    self.clear_notice_about(&[About::Held(true), About::Held(false)]);
                }
                Does::SwitchOn => {
                    if let Some(kept) = &mut self.keeping.file
                        && kept.failed != Some(Failed::Newer)
                    {
                        kept.failed = None;
                        kept.room = None;
                        let said = keep::kept_said(kept.count, &kept.name);
                        self.kept_say(format!("Turned on in another tab. {said}"));
                    }
                }
                // Another tab wrote over this tab's off from a stale copy:
                // removed again, and that tab hears the off.
                Does::Remove => {
                    if let Some(key) = self.keeping.file.as_ref().map(|kept| kept.key.clone()) {
                        remove_key(&key);
                        if let Some(list) = &mut self.keeping.list {
                            list.files.retain(|file| file.key != key);
                        }
                    }
                }
            }
        }
        self.keeping.room = None;
        if !there.is_empty() {
            self.there_line(there);
        }
        if unfit {
            self.say_unfit(None);
        }
        self.publish_views();
        cx.notify();
    }

    /// A view another tab made, made here parked at the list's end,
    /// checked against this file as a kept view is: its name, or `Err`
    /// where the file doesn't fit it (kept unopened, said); none where it
    /// is open already, or the list has no room (kept unopened).
    fn kept_add(
        &mut self,
        written: &Written,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Result<String, ()>> {
        let id = written.id.clone()?;
        let kept = self.keeping.file.as_ref()?;
        // One of a sheet not shown is the tab's alone, and so is one of a
        // sheet still being read, which takes no view yet: both are made
        // once it's read (`sheet_ready`).
        if kept.view_of(&id).is_some()
            || self.keeping.pending
            || written.source.sheet.as_deref() != kept.tab.sheet()
        {
            return None;
        }
        let (source, file) = self.file_parts(cx)?;
        let name = written
            .name(From::Kept)
            .map(|name| name.text())
            .unwrap_or_else(|| "a view".into());
        let room = crate::view::Room::of(window);
        let opened = written.over(file.columns()).and_then(|opening| {
            let mut view = self.made(&opening, &file, room);
            opening.settle(&mut view)?;
            Ok((opening, view))
        });
        let (opening, view) = match opened {
            Ok(made) => made,
            Err(why) => {
                let kept = self.keeping.file.as_mut()?;
                kept.tab.unopened(&id);
                kept.unfit.push((id, name, why));
                return Some(Err(()));
            }
        };
        let Some(made) =
            self.kept_view(written, Some(&id), opening, view, &source, Origin::Tab, cx)
        else {
            self.keeping.file.as_mut()?.tab.unopened(&id);
            return None;
        };
        self.kept_fed(made, &id);
        Some(Ok(name))
    }

    /// What this tab gives its [`Tab`] of view `view` (kept as `id`) is
    /// what it has now: a view taken from another tab is no change of
    /// this tab's.
    fn kept_fed(&mut self, view: ViewId, id: &str) {
        let Some(name) = self
            .views()
            .and_then(|views| views.get(view))
            .map(|slot| slot.name.clone())
        else {
            return;
        };
        let Some(written) = self
            .view_parts(view)
            .map(|(_, controller)| Written::kept(controller, &name, id, 0))
        else {
            return;
        };
        let rests = self.rows_rest(view);
        if let Some(kept) = &mut self.keeping.file {
            let written = kept.lost.given(view, written, rests);
            kept.feed(id, written);
        }
    }

    /// View `view`, kept as `id`, given another tab's version of it,
    /// `written`, in place, shown or parked: its controller and table as
    /// that version says, its name, and a start in the log `undo` stops
    /// at, its rows told as a way back's are. Its earlier entries keep
    /// their ways back. Its name, or why not (it stays as it was).
    fn kept_version(
        &mut self,
        view: ViewId,
        id: &str,
        written: &Written,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<String, Unapplied> {
        let refused = |why: String| Unapplied::Refused(why);
        let waiting = self.keeping.file.as_ref().is_some_and(|kept| {
            kept.spread.iter().any(|(open, _)| *open == view) || kept.frozen.contains(&view)
        });
        if waiting {
            return Err(Unapplied::Wait);
        }
        let (_, file) = self.file_parts(cx).ok_or_else(|| refused(String::new()))?;
        let opening = written
            .over(file.columns())
            .map_err(|why| refused(why.to_string()))?;
        let (_, current) = self
            .view_parts(view)
            .ok_or_else(|| refused(String::new()))?;
        let mut version = current.as_opened();
        opening
            .settle(&mut version)
            .map_err(|why| refused(why.to_string()))?;
        let state = version.view();
        let shown = self.views().map(crate::views::Views::current) == Some(view);
        if shown {
            if !self.restore(&state, window, cx).map_err(refused)? {
                return Err(refused(String::new()));
            }
        } else {
            let mut next = current.clone();
            next.restore(&state)
                .map_err(|why| refused(why.to_string()))?;
            if let Some(why) = self.rows_refusal(view, &next, cx) {
                return Err(refused(why));
            }
            let (table, controller) = self
                .view_parts_mut(view)
                .ok_or_else(|| refused(String::new()))?;
            let columns = !controller.same_columns(&next);
            *controller = next;
            let calls = controller.calls();
            let pinned = table.update(cx, |table, cx| {
                calls.arrange(columns, table, cx);
                table.pinned()
            });
            if let Some((_, controller)) = self.view_parts_mut(view) {
                controller.set_pinned(pinned);
            }
        }
        if let Some(name) = written.name(From::Kept)
            && let Load::Open { views, .. } = &mut self.load
        {
            views.set_name(view, name);
        }
        let entry = self.log.start(view, state.clone(), Origin::Tab);
        let rows = Rows::of(&state);
        self.kept_coming(view, entry, &rows);
        self.rows_event(view, crate::rows::Event::Back { entry, rows }, cx);
        self.kept_fed(view, id);
        if shown {
            self.publish_view();
        }
        Ok(self
            .views()
            .and_then(|views| views.get(view))
            .map(|slot| slot.name.text())
            .unwrap_or_default())
    }

    /// The view shown was changed or closed in another tab: it keeps what
    /// it shows, and the notice says so. Left meanwhile, it takes it now.
    fn kept_hold(&mut self, id: &str, held: &Held, window: &mut Window, cx: &mut Context<Self>) {
        let Some((view, name)) = self.kept_named(id) else {
            return;
        };
        let shown = self.views().map(crate::views::Views::current) == Some(view);
        if !shown {
            return self.kept_left(view, window, cx);
        }
        let changed = matches!(held, Held::Changed(_));
        self.kept_notice(
            Notice::new(
                keep::held(&name, changed).into(),
                false,
                About::Held(changed),
            )
            .of(Some(view)),
        );
        cx.notify();
    }

    /// View `view` was left (another shown, or this one closed): what
    /// another tab did to it while it was shown, held, is taken now,
    /// unless this tab changed it since. On GPUI's next turn, since the
    /// view may be on its way out.
    pub(super) fn kept_left(&mut self, view: ViewId, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_notice_where(|notice| {
            matches!(notice.about, About::Held(_)) && notice.view == Some(view)
        });
        let Some(id) = self
            .keeping
            .file
            .as_ref()
            .and_then(|kept| kept.id_of(view))
            .map(str::to_owned)
        else {
            return;
        };
        if self
            .keeping
            .file
            .as_ref()
            .is_none_or(|kept| kept.tab.held(&id).is_none())
        {
            return;
        }
        // An edit here since is the later change, and lets go of it.
        self.feed_tab();
        // A change is let go of only once the view has taken it
        // ([`Workbench::kept_take`]); a close, at once.
        let did = match self
            .keeping
            .file
            .as_ref()
            .and_then(|kept| kept.tab.held(&id).cloned())
        {
            Some(Held::Changed(written)) => Does::Change(written),
            Some(Held::Closed { .. }) => {
                if let Some(kept) = &mut self.keeping.file {
                    kept.tab.leave(&id);
                }
                Does::Close(id)
            }
            None => return,
        };
        let _ = window;
        self.kept_does(vec![did], cx);
    }

    /// View `view`, kept as `id`, takes another tab's version, `written`:
    /// its name, once taken (what was held of it let go only then). Not
    /// taken, it waits, unfed, so its own state is never written over the
    /// other tab's: until its values are read, or until it's shown, where
    /// a refusal is said and what was held let go.
    fn kept_take(
        &mut self,
        view: ViewId,
        id: &str,
        written: Box<Written>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let shown = self.views().map(crate::views::Views::current) == Some(view);
        let outcome = self.kept_version(view, id, &written, window, cx);
        let kept = self.keeping.file.as_mut()?;
        kept.pending.retain(|(open, _)| *open != view);
        let held_this = matches!(kept.tab.held(id), Some(Held::Changed(held)) if *held == written);
        match outcome {
            Ok(name) => {
                if held_this {
                    kept.tab.leave(id);
                }
                Some(name)
            }
            Err(Unapplied::Refused(why)) if shown => {
                if held_this {
                    kept.tab.leave(id);
                }
                let name = self
                    .views()
                    .and_then(|views| views.get(view))
                    .map(|slot| slot.name.text())
                    .unwrap_or_default();
                self.kept_notice(
                    Notice::new(
                        keep::version_refused(&name, &why).into(),
                        true,
                        About::Held(false),
                    )
                    .of(Some(view)),
                );
                self.kept_fed(view, id);
                None
            }
            Err(_) => {
                kept.pending.push((view, written));
                None
            }
        }
    }

    /// Another tab's versions waiting here, tried again on GPUI's next
    /// turn: a pivot's values read, or a view shown.
    pub(super) fn kept_retry_soon(&mut self, cx: &mut Context<Self>) {
        if self
            .keeping
            .file
            .as_ref()
            .is_none_or(|kept| kept.pending.is_empty())
        {
            return;
        }
        let (window, this) = (self.window, cx.entity().downgrade());
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| this.kept_retry(window, cx));
            });
        });
    }

    fn kept_retry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kept) = self.keeping.file.as_mut() else {
            return;
        };
        let pending = std::mem::take(&mut kept.pending);
        let mut there = There::default();
        for (view, written) in pending {
            let Some(id) = written.id.clone() else {
                continue;
            };
            if let Some(name) = self.kept_take(view, &id, written, window, cx) {
                there.changed.push(name);
            }
        }
        if !there.is_empty() {
            self.there_line(there);
            self.publish_views();
        }
        cx.notify();
    }

    /// The notice's "Show that version": the view shown takes what
    /// another tab made of it.
    pub(crate) fn kept_show_held(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.views().map(crate::views::Views::current) else {
            return;
        };
        let Some(id) = self
            .keeping
            .file
            .as_ref()
            .and_then(|kept| kept.id_of(view))
            .map(str::to_owned)
        else {
            return;
        };
        self.feed_tab();
        let held = self
            .keeping
            .file
            .as_ref()
            .and_then(|kept| kept.tab.held(&id).cloned());
        let Some(Held::Changed(written)) = held else {
            self.clear_notice_about(&[About::Held(true)]);
            return cx.notify();
        };
        // Taken, the notice goes; refused, it says why (`kept_take`).
        self.clear_notice_about(&[About::Held(true)]);
        if let Some(name) = self.kept_take(view, &id, written, window, cx) {
            self.there_line(There {
                changed: vec![name],
                ..There::default()
            });
        }
        self.publish_views();
        cx.notify();
    }

    /// One line of the log for what another tab did: joined to the last
    /// one while that is the log's last entry.
    fn there_line(&mut self, there: There) {
        self.kept_say(format!("{}.", there.line()));
        let at = crate::log::now();
        if let Some((id, joined)) = &mut self.keeping.there {
            let mut all = joined.clone();
            all.join(there.clone());
            if self.log.renote(*id, all.line(), at) {
                *joined = all;
                return;
            }
        }
        let id = self.log.note(
            None,
            there.line(),
            crate::log::Reply::Answer(String::new()),
            Origin::Tab,
            at,
        );
        self.keeping.there = Some((id, there));
    }

    // ---------- The page's presses ----------

    /// The keep row's switch: on keeps the file's views, writing them now;
    /// off forgets them at once, the views open for the session.
    pub(crate) fn keep_views(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.keeping.file.is_none() {
            return;
        }
        self.feed_tab();
        let Some(kept) = self.keeping.file.as_mut() else {
            return;
        };
        if kept.failed == Some(Failed::Newer) {
            return;
        }
        if on {
            if kept.tab.keeping() {
                return;
            }
            kept.tab.on(now());
            kept.failed = None;
            kept.room = None;
            self.write_kept(true, false, cx);
            if let Some(kept) = &self.keeping.file {
                let said = match &kept.failed {
                    Some(failed) => failed.line(kept.tab.keeping()),
                    None => keep::kept_said(kept.count, &kept.name),
                };
                self.kept_say(said);
            }
        } else {
            let key = kept.key.clone();
            let said = keep::forgotten_here(&kept.name);
            kept.tab.turned_off(now());
            kept.failed = None;
            kept.room = None;
            kept.stored = None;
            remove_key(&key);
            if let Some(list) = &mut self.keeping.list {
                list.files.retain(|file| file.key != key);
            }
            self.kept_say(said);
        }
        cx.notify();
    }

    /// A kept file's Forget (the first screen's row, the Connections
    /// section's): only an entry the list holds. The open file's is the
    /// switch turned off.
    pub(crate) fn kept_forget(&mut self, key: String, cx: &mut Context<Self>) {
        let listed = self
            .keeping
            .list
            .as_ref()
            .is_some_and(|list| list.file(&key).is_some());
        if !listed {
            return;
        }
        if self
            .keeping
            .file
            .as_ref()
            .is_some_and(|kept| kept.key == key && kept.tab.keeping())
        {
            return self.keep_views(false, cx);
        }
        remove_key(&key);
        let mut name = None;
        if let Some(list) = &mut self.keeping.list {
            name = list.file(&key).map(|file| file.entry.name.clone());
            list.files.retain(|file| file.key != key);
        }
        if let Some(name) = name {
            self.kept_say(keep::forgotten(&name));
        }
        cx.notify();
    }

    /// "Forget everything": every key under Tycho's prefix the list holds,
    /// a newer Tycho's and the settings among them.
    pub(crate) fn kept_forget_all(&mut self, cx: &mut Context<Self>) {
        let Some(list) = self.keeping.list.take() else {
            return;
        };
        for file in &list.files {
            remove_key(&file.key);
        }
        for left in &list.newer {
            remove_key(&left.key);
        }
        if list.settings.is_some() {
            remove_key(entry::SETTINGS_KEY);
        }
        self.keeping.list = Some(List::default());
        self.keeping.settings = Settings::default();
        if let Some(kept) = &mut self.keeping.file {
            kept.tab.turned_off(now());
            kept.stored = None;
            if kept.failed == Some(Failed::Newer) {
                kept.failed = None;
            }
        }
        self.kept_say(keep::FORGOT_ALL);
        cx.notify();
    }

    /// The notice's "Forget it": the kept views this file doesn't fit,
    /// forgotten (each a close).
    pub(crate) fn kept_forget_unopened(&mut self, cx: &mut Context<Self>) {
        let at = now();
        let Some(kept) = &mut self.keeping.file else {
            return;
        };
        for (id, _, _) in std::mem::take(&mut kept.unfit) {
            kept.tab.forgot(&id, at);
        }
        self.clear_notice_about(&[About::Kept(keep::FORGET_IT), About::Kept(keep::FORGET_THEM)]);
        self.keeping.due = true;
        self.keep_now(cx);
    }

    // ---------- The page's settings ----------

    /// A setting changed: the theme, the density, or a panel; stored with
    /// no switch, each as a first visit has it left out.
    pub(crate) fn kept_setting(&mut self, change: impl FnOnce(&mut Settings)) {
        // What is stored now, read first: a change made before the list
        // arrived, or after another tab's, changes that and nothing else;
        // a newer Tycho's is left as it is, and so is the setting.
        match read_key(entry::SETTINGS_KEY) {
            Ok(Some(text)) => match Settings::read(&text) {
                Found::Read(stored) => self.keeping.settings = stored,
                Found::Newer => return,
                Found::Unreadable => {}
            },
            Ok(None) => {}
            Err(()) => return,
        }
        let before = self.keeping.settings.clone();
        change(&mut self.keeping.settings);
        if self.keeping.settings == before {
            return;
        }
        let settings = &self.keeping.settings;
        if *settings == Settings::default() {
            remove_key(entry::SETTINGS_KEY);
            if let Some(list) = &mut self.keeping.list {
                list.settings = None;
            }
            return;
        }
        let text = settings.text();
        if let Wrote::Done = write_key(entry::SETTINGS_KEY, &text)
            && let Some(list) = &mut self.keeping.list
        {
            list.settings = Some((settings.clone(), text.len()));
        }
    }

    // ---------- What the frame says ----------

    /// The keep row, with a file open whose views can be kept.
    pub(super) fn keep_view(&self) -> Option<KeepView> {
        let kept = self.keeping.file.as_ref()?;
        let stored = kept.tab.keeping().then_some(kept.stored).flatten();
        Some(keep::keep_view(
            stored,
            kept.estimate,
            kept.count,
            kept.kind,
            &kept.name,
            kept.failed.as_ref(),
            kept.room.as_deref(),
        ))
    }

    /// The kept views' live region says `text`, a new number each time
    /// (`docs/DECISIONS.md`, "Scope", 2026-12-19, "Views brought back…":
    /// one region for what is kept, forgotten, brought back, changed in
    /// another tab, opened from a link or refused, and moved).
    ///
    /// What one update says is joined, in the order said, so nothing said
    /// before a frame is published is lost to what's said after it in the
    /// same turn (a held view's notice and the log's line of the same
    /// burst; views brought back and one that doesn't fit): a quiet
    /// notice's words are always heard.
    pub(super) fn kept_say(&mut self, text: impl Into<String>) {
        let text = text.into();
        let fresh = self.keeping.news_published.replace(false);
        match &mut self.keeping.news {
            Some(news) if !fresh => {
                if !news.text.contains(&text) {
                    news.text.push(' ');
                    news.text.push_str(&text);
                }
            }
            news => {
                let id = news.as_ref().map_or(1, |news| news.id + 1);
                *news = Some(crate::frame::ReadNews { id, text });
            }
        }
    }

    /// `notice` shown and said by the region alone, its own role dropped.
    pub(super) fn kept_notice(&mut self, notice: Notice) {
        self.kept_say(notice.text.to_string());
        self.notice = Some(notice.quiet());
    }

    /// [`Workbench::kept_notice`] as a load ends: beside what else is said
    /// then, in one notice.
    pub(super) fn opening_notice(&mut self, notice: Notice) {
        let mut notice = notice.ending().beside(self.notice.take());
        for text in notice.hush() {
            self.kept_say(text);
        }
        self.notice = Some(notice);
    }

    /// What the region was last told.
    pub(super) fn kept_news(&self) -> Option<crate::frame::ReadNews> {
        self.keeping.news_published.set(true);
        self.keeping.news.clone()
    }

    /// The first screen's list of kept files.
    pub(super) fn kept_list_view(&self) -> ListView {
        match &self.keeping.list {
            Some(list) => keep::list_view(list, now(), offset(), self.keeping.said.clone()),
            None => ListView::default(),
        }
    }

    /// The page's settings, once read: the page applies them once.
    pub(super) fn kept_settings(&self) -> Option<Settings> {
        self.keeping
            .settings_read
            .then(|| self.keeping.settings.clone())
    }

    /// What the Connections section lists of the page's storage.
    pub(super) fn kept_stored(&self) -> (Vec<crate::trust::KeptViews>, Option<usize>, usize) {
        let Some(list) = &self.keeping.list else {
            return (Vec::new(), None, 0);
        };
        let (at, offset) = (now(), offset());
        let open = self.keeping.file.as_ref();
        let files = list
            .files
            .iter()
            .map(|file| crate::trust::KeptViews {
                key: file.key.clone(),
                name: file.entry.name.clone(),
                views: file.entry.views.len(),
                not_open: open
                    .filter(|kept| kept.key == file.key)
                    .map_or(0, |kept| kept.unfit.len()),
                bytes: file.bytes,
                opened: format!("opened {}", keep::when(file.entry.opened, at, offset)),
            })
            .collect();
        (
            files,
            list.settings.as_ref().map(|(_, bytes)| *bytes),
            list.newer.iter().map(|left| left.bytes).sum(),
        )
    }
}
