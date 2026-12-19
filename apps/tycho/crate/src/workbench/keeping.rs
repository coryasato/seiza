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
//!   doesn't fit kept unopened and said with "Forget it".
//! - **A file opened again under its views** (the recovery's, a
//!   correction's read) keeps its kept state; views that didn't survive it
//!   are closes ([`Workbench::kept_opened`]).

use gpui_kit::*;

use super::viewing::Making;
use super::{About, Load, Notice, Workbench};
use crate::frame::with_sink;
use crate::task::Kind as TaskKind;
use crate::view::{Controller, Of, SourceKind};
use crate::views::{ALL_ROWS, ViewId};
use crate::written::entry::{self, ALL_ROWS_ID, Entry, Found, Keeps, List, Settings};
use crate::written::keep::{self, Failed, KeepView, ListView};
use crate::written::merge::{self, Does, Tab};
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
        }
    }
}

/// The open file's kept state.
pub(super) struct Kept {
    key: String,
    kind: SourceKind,
    name: String,
    tab: Tab,
    /// Each open view's kept id.
    ids: Vec<(ViewId, String)>,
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
    /// What this tab's views would be written as, in bytes.
    estimate: usize,
    /// The views the entry holds (or would).
    count: usize,
}

impl Kept {
    fn id_of(&self, view: ViewId) -> Option<&str> {
        self.ids
            .iter()
            .find(|(id, _)| *id == view)
            .map(|(_, kept)| kept.as_str())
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

/// Whether two written views say the same, whenever and by whichever tab.
fn same(a: &Written, b: &Written) -> bool {
    let bare = |view: &Written| Written {
        at: None,
        by: None,
        ..view.clone()
    };
    bare(a) == bare(b)
}

impl Workbench {
    // ---------- What the page hands in ----------

    /// The page's storage under Tycho's prefix, `(key, text)` pairs, read
    /// after the first frame: each entry read by itself, one that can't
    /// be read removed and said, the settings taken.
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
        self.keeping.list = Some(List {
            dropped: Vec::new(),
            ..list
        });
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
                let _ = this.update(cx, |this, cx| this.kept_ready(window, cx));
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
        let Some((_, all)) = self.view_parts(ALL_ROWS) else {
            return;
        };
        let key = entry::key(kind, &name);
        let at = now();
        let all_rows = Written::kept(
            all,
            &crate::views::Name::written("All rows", false, false).expect("a name"),
            ALL_ROWS_ID,
            0,
        );
        let found = stored_entry(&key).ok().flatten();
        let mut kept = Kept {
            key,
            kind,
            name: name.clone(),
            tab: Tab::new(&self.keeping.tab, kind, &name, all_rows.clone(), at),
            ids: vec![(ALL_ROWS, ALL_ROWS_ID.to_owned())],
            fed: vec![(ALL_ROWS_ID.to_owned(), all_rows)],
            unfit: Vec::new(),
            spread: Vec::new(),
            frozen: Vec::new(),
            failed: None,
            stored: None,
            estimate: 0,
            count: 1,
        };
        match (entry::keeps(found.as_ref()), found) {
            (Keeps::Newer, _) => kept.failed = Some(Failed::Newer),
            (Keeps::Yes, Some(Found::Read(entry))) => {
                kept.tab = Tab::back(&self.keeping.tab, &entry, at);
                kept.stored = read_key(&kept.key).ok().flatten().map(|text| text.len());
                self.keeping.file = Some(kept);
                self.bring_back(&entry, window, cx);
                self.keeping.due = true;
                self.keep_soon(cx);
                return;
            }
            _ => {}
        }
        self.keeping.file = Some(kept);
        self.keeping.due = true;
        self.keep_soon(cx);
    }

    /// `entry`'s views made over the open file: each checked against its
    /// columns, made parked, its start in the log; the one in front shown;
    /// one the file doesn't fit kept unopened, and said.
    fn bring_back(&mut self, entry: &Entry, window: &mut Window, cx: &mut Context<Self>) {
        let Some((source, file)) = self.file_parts(cx) else {
            return;
        };
        let file_columns = file.columns().to_vec();
        let width = f32::from(window.viewport_size().width);
        let mut brought = 0;
        let mut unfit = Vec::new();
        // All rows is open whatever it was kept as: where what was kept of
        // it doesn't fit, that is said, with nothing to forget.
        let mut all_rows = None;
        for written in &entry.views {
            let Some(id) = written.id.clone() else {
                continue;
            };
            let name = written
                .name(From::Kept)
                .map(|name| name.text())
                .unwrap_or_else(|| "a view".into());
            let opened = written.over(&file_columns).and_then(|opening| {
                let mut view = self.made(&opening, &file, width);
                opening.settle(&mut view)?;
                Ok((opening, view))
            });
            let (opening, view) = match opened {
                Ok(made) => made,
                Err(why) if id == ALL_ROWS_ID => {
                    all_rows = Some(keep::all_rows_unfit(&why.to_string()));
                    continue;
                }
                Err(why) => {
                    unfit.push((id, name, why));
                    continue;
                }
            };
            if id == ALL_ROWS_ID {
                match self.kept_all_rows(view, window, cx) {
                    Ok(true) => brought += 1,
                    Ok(false) => {}
                    Err(why) => all_rows = Some(keep::all_rows_unfit(&why)),
                }
                continue;
            }
            match self.kept_view(written, &id, opening, view, &source, cx) {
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
        if let Some(kept) = &mut self.keeping.file {
            for (id, _, _) in &unfit {
                kept.tab.unopened(id);
            }
            kept.unfit = unfit;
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
        if brought > 0 {
            self.log.note(
                None,
                keep::brought_back(brought),
                crate::log::Reply::Answer(String::new()),
                crate::log::Origin::Device,
                crate::log::now(),
            );
        }
        self.say_unfit(all_rows);
        self.publish_views();
        cx.notify();
    }

    /// A kept view's controller, made as Tycho opens one made of the same
    /// thing over the open file (a pivot fitted to the window's table).
    fn made(&self, opening: &Opening, file: &Controller, width: f32) -> Controller {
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
        if opening.is_pivot() {
            view.fit_pivot(width);
        }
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
        let entry = self.log.start(ALL_ROWS, state.clone());
        let rows = crate::rows::Rows::of(&state);
        self.rows_event(ALL_ROWS, crate::rows::Event::Back { entry, rows }, cx);
        Ok(true)
    }

    /// A kept view made parked: its name, its start in the log, its rows
    /// opened (built when it's shown; a grouping's by its task). Its id;
    /// none where the list has no room.
    fn kept_view(
        &mut self,
        written: &Written,
        kept_id: &str,
        opening: Opening,
        view: Controller,
        source: &crate::table::Source,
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
        let name = written.name(From::Kept);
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
        let entry = self.log.start(id, state.clone());
        let rows = crate::rows::Rows::of(&state);
        self.rows_event(id, crate::rows::Event::Opened { entry, rows }, cx);
        if let Some(kept) = &mut self.keeping.file {
            kept.ids.push((id, kept_id.to_owned()));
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
        self.notice = match (all_rows, keep::unfit(&views)) {
            (all_rows, Some((text, button))) => {
                let text = match all_rows {
                    Some(all_rows) => format!("{all_rows} {text}"),
                    None => text,
                };
                Some(Notice::new(text.into(), false, About::Kept(button)))
            }
            (Some(all_rows), None) => Some(Notice::new(all_rows.into(), false, About::File)),
            (None, None) => return,
        };
    }

    /// A pivot brought back whose values were just read: what was written
    /// of its spread columns, once (`Workbench::spread_read`).
    pub(super) fn kept_spread(&mut self, view: ViewId) -> Option<Opening> {
        let kept = self.keeping.file.as_mut()?;
        let at = kept.spread.iter().position(|(id, _)| *id == view)?;
        Some(kept.spread.remove(at).1)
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
        self.write_kept(false, cx);
    }

    /// Each open view as it is now, to the tab: a new one made, a changed
    /// one changed, a closed one closed; then the list's order and the
    /// view in front.
    fn feed_tab(&mut self) {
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
            // A pivot waiting for its values is as it was brought back,
            // and one its file refused then stays as it was kept.
            if kept.spread.iter().any(|(id, _)| id == view) || kept.frozen.contains(view) {
                continue;
            }
            let Some((_, controller)) = self.view_parts(*view) else {
                continue;
            };
            match kept.id_of(*view) {
                Some(id) => written.push((id.to_owned(), Written::kept(controller, name, id, 0))),
                None => {
                    let id = random_id(16);
                    fresh.push((*view, Written::kept(controller, name, &id, 0), id));
                }
            }
        }
        let Some(kept) = self.keeping.file.as_mut() else {
            return;
        };
        for (id, view) in written {
            if kept.fed(&id).is_some_and(|fed| same(fed, &view)) {
                continue;
            }
            kept.tab.changed(view.clone(), at);
            kept.feed(&id, view);
        }
        for (view, written, id) in fresh {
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
        }
        let order: Vec<String> = now_open
            .iter()
            .filter_map(|(view, _)| kept.id_of(*view).map(str::to_owned))
            .collect();
        let order: Vec<&str> = order.iter().map(String::as_str).collect();
        let front = kept.id_of(current).unwrap_or(ALL_ROWS_ID).to_owned();
        kept.tab.arrange(&order, &front);
        kept.estimate = kept.estimate(0).size();
        if !kept.tab.keeping() {
            kept.count = kept.tab.ids().len();
        }
    }

    /// The file's entry merged and written, where it's kept: `turned_on`,
    /// the switch was just pressed, so a write that fails turns it off
    /// again. A newer Tycho's entry is left as it is.
    fn write_kept(&mut self, turned_on: bool, cx: &mut Context<Self>) {
        let at = now();
        let Some(kept) = self.keeping.file.as_mut() else {
            return;
        };
        if !kept.tab.keeping() {
            // Not kept: an entry another tab made would switch it on, once
            // another tab's writes are heard; nothing is read for it here.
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
        match wrote {
            Wrote::Done => {
                kept.tab.wrote(&entry);
                kept.failed = None;
                kept.stored = Some(text.len());
                kept.count = entry.views.len();
                for (key, name) in &forgotten {
                    remove_key(key);
                    self.keeping.said = Some(entry::forgotten_said(name));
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
        self.kept_does(does, cx);
        cx.notify();
    }

    /// What a merge said this tab does with another tab's changes. What
    /// another tab wrote isn't heard yet (`PLAN.md`): here, the switch
    /// follows the file's entry, and the rest waits.
    fn kept_does(&mut self, does: Vec<Does>, cx: &mut Context<Self>) {
        for did in does {
            match did {
                Does::SwitchOff => {
                    if let Some(kept) = &mut self.keeping.file {
                        kept.stored = None;
                    }
                }
                Does::SwitchOn | Does::Add(_) | Does::Change(_) | Does::Hold { .. } => {}
                Does::Close(_) => {}
            }
        }
        cx.notify();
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
            kept.tab.on();
            kept.failed = None;
            self.write_kept(true, cx);
        } else {
            let key = kept.key.clone();
            kept.tab.off();
            kept.failed = None;
            kept.stored = None;
            remove_key(&key);
            if let Some(list) = &mut self.keeping.list {
                list.files.retain(|file| file.key != key);
            }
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
        if let Some(list) = &mut self.keeping.list {
            list.files.retain(|file| file.key != key);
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
            kept.tab.off();
            kept.stored = None;
            if kept.failed == Some(Failed::Newer) {
                kept.failed = None;
            }
        }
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
        ))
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
