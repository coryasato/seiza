//! A view's link, in the workbench (`docs/DECISIONS.md`, "Scope",
//! 2026-12-19, "A view's link…", "A link is input from outside…", and "A
//! link's view is said on the first screen…", and "A view's link in the
//! workbench as built…"; `crate::written`'s
//! `address` and `link` are the pure parts). What's here is what they
//! can't know: the view in front, the open file, the page's own address,
//! and when a file's columns are known.
//!
//! - **Copy link** ([`Workbench::copy_link`]): the view in front written
//!   as a link (`Written::linked`) on the page's own address, after a
//!   remote file's address where one is open, or why it has none; Share's
//!   line for it is published with the frame ([`Workbench::copy_link_view`]),
//!   the link written again only when the view or the address changed.
//! - **A link followed** ([`Workbench::link_arrived`]): read in one place
//!   (`address::carried`). A view of no open file waits for one, said on
//!   the first screen ([`Workbench::link_view`]); one that can't be read
//!   is one line, with nothing built, saved, or fetched. A remote file's
//!   view rides beside its address through the built ask, and applies
//!   only to that file. Over an open file (an address pasted into the bar)
//!   it's offered in the notice with a press ([`Workbench::link_take`]),
//!   never applied by itself; its CSV corrections aren't taken there, and
//!   that is said. **A view of another sheet of the open workbook** is
//!   offered with "Open it there" (Excel 9), which opens that sheet with
//!   the view to come; one of a sheet the workbook lacks is said, with
//!   nothing to press.
//! - **Applied when the file's columns are known** ([`Workbench::link_ready`],
//!   after the kept views come back): checked against the file
//!   (`Written::over`), made as a kept view is (`Workbench::kept_view`,
//!   origin `link`), beside All rows and in front; one an open view
//!   already shows switched to; at the list's ceiling not made; one the
//!   file doesn't fit leaves it open as All rows, the columns named. The
//!   frame then holds no link, and the page takes the view out of its own
//!   address.
//! - **A CSV's corrections:** a link's view of a CSV reads the file it is
//!   followed with from the first chunk, over a kept entry's (the owner's
//!   form; [`Workbench::link_corrections`]).
//! - **A workbook opens at the link's view's sheet,** read as the link
//!   reads it ([`Workbench::link_opens_at`]); where it has no such sheet,
//!   at another, without the view, and that is said.

use std::cell::RefCell;

use gpui_kit::*;

use super::{About, Load, Notice, Workbench};
use crate::log::Origin;
use crate::remote::Address;
use crate::written::address::{self, NoLink};
use crate::written::link::{self, CopyLinkView, LinkView, OnSheet};
use crate::written::{Unread, Written};

/// The workbench's links.
#[derive(Default)]
pub(super) struct Linking {
    /// A link's view waiting for its file: the first screen says it until
    /// a file opens with it, or it's dismissed.
    waiting: Option<Linked>,
    /// A link's view offered over the open file, in the notice.
    offered: Option<Linked>,
    /// The file the last link came over (`Workbench::file_open`), none on
    /// the first screen: what is held over it stays as its load ends, and
    /// goes as another file opens.
    over: Option<u64>,
    /// A link whose view couldn't be read: the fragment it came in and its
    /// line, under the first screen's group until a file opens or another
    /// link arrives.
    unread: Option<(String, &'static str)>,
    /// The view in front's link as last written: what it was written from
    /// (the view's text, the address), and the link or why it has none.
    written: RefCell<Option<(String, Result<String, NoLink>)>>,
}

/// A link's view, read.
pub(super) struct Linked {
    /// The page's address after its `#` as the link brought it.
    fragment: String,
    written: Box<Written>,
    /// The remote file's address beside it; none for a file from the
    /// device or the sample.
    address: Option<Address>,
}

/// The page's own address, no `#` and no query: what a link is written on.
fn page() -> String {
    let location = js_sys::Reflect::get(&js_sys::global(), &"location".into()).ok();
    let part = |name: &str| {
        location
            .as_ref()
            .and_then(|location| js_sys::Reflect::get(location, &name.into()).ok())
            .and_then(|value| value.as_string())
            .unwrap_or_default()
    };
    format!("{}{}", part("origin"), part("pathname"))
}

impl Workbench {
    // ---------- Copy link ----------

    /// The view in front's link, or why it has none; none with no file
    /// open. Written again only when the view or the address changed.
    fn front_link(&self) -> Option<Result<String, NoLink>> {
        let Load::Open { view, views, .. } = &self.load else {
            return None;
        };

        // All rows' link opens a view beside All rows, named as a new one
        // is: its own name would make two "All rows".
        let shown = views.shown();
        let name = (shown.id != crate::views::ALL_ROWS).then_some(&shown.name);
        let written = Written::linked(view, name);
        let address = self.remote().map(|remote| &remote.address);
        let key = format!(
            "{}\n{}",
            address.map(Address::fragment).unwrap_or_default(),
            written.text()
        );
        let mut cache = self.linking.written.borrow_mut();
        if let Some((was, link)) = cache.as_ref()
            && *was == key
        {
            return Some(link.clone());
        }
        let link = address::link(&page(), address, &written);
        *cache = Some((key, link.clone()));
        Some(link)
    }

    /// Share's "Copy link": its line, or why the view has none; none with
    /// no file open.
    pub(super) fn copy_link_view(&self) -> Option<CopyLinkView> {
        self.front_link().as_ref().map(CopyLinkView::of)
    }

    /// "Copy link" pressed (`App.copy_link`): the link to copy in the
    /// press's own task, or why there's none. It reads no rows, so it
    /// copies while a view's rows build or a CSV loads.
    pub(crate) fn copy_link(&self) -> Result<String, String> {
        match self.front_link() {
            Some(Ok(link)) => Ok(link),
            Some(Err(why)) => Err(why.to_string()),
            None => Err("No file is open.".into()),
        }
    }

    /// What the copy says once the clipboard took it.
    pub(crate) fn link_copied(&self) -> &'static str {
        match self.open_sheet_name() {
            Some(_) => link::COPIED_SHEET,
            None => link::COPIED,
        }
    }

    // ---------- A link followed ----------

    /// A link's view, in the page's address after its `#` (`fragment`,
    /// whole): `address`, a remote file's beside it, and the view read or
    /// why not. The address the open goes on with, if any: a remote file's
    /// opens as its link always has, the view waiting for it. An earlier
    /// offer or line over the open file goes.
    pub(super) fn link_arrived(
        &mut self,
        fragment: &str,
        address: Option<Address>,
        view: Result<Box<Written>, Unread>,
        cx: &mut Context<Self>,
    ) -> Option<Address> {
        self.link_let_go();
        self.linking.unread = None;
        cx.notify();
        let open = matches!(self.load, Load::Open { .. });
        self.linking.over = open.then_some(self.file_open());
        // Over the open file: a view of no address, or of the open file's
        // own; of another address, it waits for that file, which the built
        // ask opens.
        let over_open = open
            && match &address {
                None => true,
                Some(address) => self
                    .remote()
                    .is_some_and(|remote| remote.address == *address),
            };
        let written = match view {
            Ok(written) => written,
            Err(why) => {
                self.linking.unread = Some((fragment.to_owned(), why.line()));
                if open {
                    // Said in the notice, whose × lets it go; an address
                    // beside it that isn't the open file's opens as All
                    // rows, the open file's is opened nothing again.
                    self.kept_notice(Notice::new(why.line().into(), true, About::Link(false)));
                    return (!over_open).then_some(address).flatten();
                }
                self.kept_say(why.line());
                self.linking.waiting = None;
                return address;
            }
        };
        let linked = Linked {
            fragment: fragment.to_owned(),
            written,
            address,
        };
        if over_open {
            self.link_offer(linked);
            return None;
        }
        let address = linked.address.clone();
        self.linking.waiting = Some(linked);
        address
    }

    /// `linked` offered over the open file, in the notice.
    fn link_offer(&mut self, linked: Linked) {
        let Some((_, file)) = self.open_source_name() else {
            return;
        };
        let name = link::name(&linked.written);
        let sheet = linked.written.source.sheet.as_deref().unwrap_or_default();
        let (line, error, about) = match self.link_on_sheet(&linked.written) {
            OnSheet::Here => (link::offer(&name, &file), false, About::Link(true)),
            OnSheet::There => (link::offer_there(&name, sheet), false, About::LinkThere),
            // Nothing to press: the link is let go as it's said.
            OnSheet::Nowhere => {
                let line = link::no_sheet(&name, sheet, &file);
                (line, true, About::Link(false))
            }
        };
        self.kept_notice(Notice::new(line.into(), error, about));
        self.linking.offered = (about != About::Link(false)).then_some(linked);
    }

    /// Where a link's view `written` opens over the open file.
    fn link_on_sheet(&self, written: &Written) -> OnSheet {
        let shown = self.open_sheet_name().unwrap_or_default();
        link::on_sheet(written, self.book_sheets(), shown)
    }

    /// What is held over the open file (an offer, or a line that couldn't
    /// be read) let go, with its notice.
    fn link_let_go(&mut self) {
        self.linking.offered = None;
        if self.notice_is_link() {
            self.linking.unread = None;
        }
        self.clear_notice_about(&[About::Link(true), About::Link(false), About::LinkThere]);
    }

    /// The notice is a link's: an offer, or a line that couldn't be read.
    fn notice_is_link(&self) -> bool {
        // One joined to others leads them (`Notice::joined`).
        self.notice
            .as_ref()
            .is_some_and(|notice| matches!(notice.about, About::Link(_) | About::LinkThere))
    }

    /// The open file's kind and name.
    fn open_source_name(&self) -> Option<(crate::view::SourceKind, String)> {
        let Load::Open { view, .. } = &self.load else {
            return None;
        };
        let source = view.source();
        Some((source.kind, source.name.clone()))
    }

    /// The offer's "Open the view" (`App.link_take`): the view checked
    /// against the open file and opened, as a link followed is; while
    /// DuckDB is down under it, refused as a command is, and while a CSV is
    /// still read, kept and said. A CSV's corrections the file isn't read
    /// with aren't taken, and are said.
    pub(crate) fn link_take(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.linking.offered.is_none() || self.refused_down(cx) {
            return;
        }
        // Of another sheet of the open workbook: that sheet opens, as a
        // press of its name does, the view to come once it's read.
        let there = self
            .linking
            .offered
            .take_if(|linked| linked.written.source.sheet.is_some());
        if let Some(linked) = there {
            if self.link_on_sheet(&linked.written) == OnSheet::There {
                self.clear_notice_about(&[About::LinkThere]);
                let source = &linked.written.source;
                let sheet = source.sheet.clone().unwrap_or_default();
                // Read as it was here; the link's way, where it never was.
                let asked = super::sheets::Asked {
                    read: self
                        .kept_reading(&sheet)
                        .unwrap_or_else(|| source.read.clone().unwrap_or_default()),
                    sheet,
                    anew: false,
                    step: None,
                    ask: 0,
                    link: Some(linked),
                };
                return self.open_sheet(asked, cx);
            }
            self.linking.offered = Some(linked);
        }
        if let Load::Open {
            csv: Some(load), ..
        } = &self.load
            && load.state == super::IngestState::Loading
        {
            self.kept_notice(Notice::new(
                link::loading().into(),
                false,
                About::Link(true),
            ));
            cx.notify();
            return;
        }
        let Some(linked) = self.linking.offered.take() else {
            return;
        };
        self.clear_notice_about(&[About::Link(true)]);
        let not_read = self.not_read_now(&linked.written);
        self.apply_link(&linked.written, not_read, window, cx);
    }

    /// What is said where `written`, a link's view of a CSV or of the sheet
    /// shown, reads the open file otherwise than it's read now; none where
    /// it doesn't.
    fn not_read_now(&self, written: &Written) -> Option<String> {
        use crate::view::SourceKind;

        let Load::Open { view, .. } = &self.load else {
            return None;
        };
        let source = view.source();
        if written.source.kind != source.kind
            || written.source.sheet != source.sheet
            || !matches!(source.kind, SourceKind::Csv | SourceKind::Xlsx)
        {
            return None;
        }
        let now = view.source().read.clone().unwrap_or_default();
        link::not_read(&written.source.read.clone().unwrap_or_default(), &now)
    }

    /// "Dismiss the link" (`App.link_dismiss`), Escape on its block, or the
    /// offer's ×: the link let go, the first screen as ever, and the page
    /// takes the view out of its address.
    pub(crate) fn link_dismiss(&mut self, cx: &mut Context<Self>) {
        self.link_let_go();
        self.linking.waiting = None;
        self.linking.unread = None;
        cx.notify();
    }

    /// The ask of a remote file's link turned down: its view goes with it.
    pub(super) fn link_turned_down(&mut self) {
        if self
            .linking
            .waiting
            .as_ref()
            .is_some_and(|linked| linked.address.is_some())
        {
            self.linking.waiting = None;
        }
    }

    /// The corrections a CSV chosen while a link's view of a CSV waits is
    /// read with from its first chunk, over a kept entry's; none where no
    /// such link waits.
    pub(super) fn link_corrections(&self) -> Option<crate::read::Corrections> {
        let linked = self.linking.waiting.as_ref()?;
        if linked.address.is_some() || linked.written.source.kind != crate::view::SourceKind::Csv {
            return None;
        }
        linked.written.source.read.clone()
    }

    /// The sheet a workbook chosen while a link's view of one waits opens
    /// at, and the corrections the link's view reads it with, if any; none
    /// where no such link waits.
    pub(super) fn link_opens_at(&self) -> Option<(String, Option<crate::read::Corrections>)> {
        let linked = self.linking.waiting.as_ref()?;
        if linked.address.is_some() {
            return None;
        }
        let source = &linked.written.source;
        Some((source.sheet.clone()?, source.read.clone()))
    }

    /// The sheet a link's view is of was opened for it: the view waits for
    /// the sheet's rows, as one waits for its file.
    pub(super) fn link_comes(&mut self, linked: Linked) {
        self.linking.waiting = Some(linked);
    }

    /// What the frame says of a link: the first screen's block, or the
    /// line of one that can't be read; over the open file, an offer or a
    /// line only while its notice stands, so a link nothing on screen can
    /// take or let go leaves the page's address.
    pub(super) fn link_view(&self) -> Option<LinkView> {
        if let Some(linked) = &self.linking.waiting {
            return Some(LinkView::read(&linked.fragment, &linked.written));
        }
        let open = matches!(self.load, Load::Open { .. });
        if open && !self.notice_is_link() {
            return None;
        }
        if let Some(linked) = &self.linking.offered {
            return Some(LinkView::read(&linked.fragment, &linked.written));
        }
        self.linking
            .unread
            .as_ref()
            .map(|(fragment, line)| LinkView::unread(fragment, line))
    }

    /// A new file's columns are known, its kept views back: a link's view
    /// waiting is applied to it, a remote file's only to that file (any
    /// other file opened lets the link go); an unread link's line and
    /// whatever was held over the file before go. A CSV read otherwise than
    /// the link's view reads it (one chosen as the link arrived) is said.
    pub(super) fn link_ready(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.linking.over != Some(self.file_open()) {
            self.link_let_go();
            self.linking.unread = None;
        }
        cx.notify();
        let Some(linked) = self.linking.waiting.take() else {
            return;
        };
        if let Some(address) = &linked.address
            && !self
                .remote()
                .is_some_and(|remote| remote.address == *address)
        {
            return;
        }
        match self.link_on_sheet(&linked.written) {
            OnSheet::Here => {}
            // The workbook was on its way in as the link came.
            OnSheet::There => {
                self.linking.over = Some(self.file_open());
                return self.link_offer(linked);
            }
            OnSheet::Nowhere => return self.link_nowhere(&linked.written, cx),
        }
        let not_read = self.not_read_now(&linked.written);
        self.apply_link(&linked.written, not_read, window, cx);
    }

    /// The workbook just opened has no such sheet as `written`, a link's
    /// view, is of: it's open without the view, said in the notice and the
    /// log.
    fn link_nowhere(&mut self, written: &Written, cx: &mut Context<Self>) {
        let Some((_, file)) = self.open_source_name() else {
            return;
        };
        let sheet = written.source.sheet.as_deref().unwrap_or_default();
        let line = link::no_sheet(&link::name(written), sheet, &file);
        let line = format!("{line} {}", crate::written::OPEN_AS_ALL_ROWS);
        self.log.note(
            None,
            line.clone(),
            crate::log::Reply::Answer(String::new()),
            Origin::Link,
            crate::log::now(),
        );
        self.opening_notice(Notice::new(line.into(), true, About::File));
        cx.notify();
    }

    /// `written`, a link's view, checked against the open file and opened
    /// beside All rows, in front; `also`, a line said after what's said of
    /// it. One entry in the log, of the link's origin.
    fn apply_link(
        &mut self,
        written: &Written,
        also: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((source, file)) = self.file_parts(cx) else {
            return;
        };
        let columns = file.columns().to_vec();
        let room = crate::view::Room::of(window);
        let opened = written.over(&columns).and_then(|opening| {
            let mut view = self.made(&opening, &file, room);
            opening.settle(&mut view)?;
            Ok((opening, view))
        });
        let mut said: Vec<String> = Vec::new();
        let mut error = false;
        let words = match opened {
            Err(why) => {
                // Open as All rows, as said.
                self.switch_view(crate::views::ALL_ROWS, window, cx);
                let line = link::unfit(&why);
                said.push(line.clone());
                error = true;
                line
            }
            Ok((opening, view)) => {
                if let Some(stray) = crate::written::stray_said(&opening.stray) {
                    said.push(stray);
                }
                // The view in front once it's open, by the name it took: the
                // link's own, or the one a new view takes.
                let front = match self.showing(&view, &opening) {
                    // An open view already shows these rows: switched to.
                    Some(id) => Some(id).filter(|id| self.switch_view(*id, window, cx)),
                    None if !matches!(
                        self.views().map(crate::views::Views::room),
                        Some(Ok(()))
                    ) =>
                    {
                        None
                    }
                    None => self
                        .kept_view(written, None, opening, view, &source, Origin::Link, cx)
                        .filter(|id| self.switch_view(*id, window, cx)),
                };
                match front.and(self.views()) {
                    Some(views) => link::opened(&views.shown().name.text()),
                    // At the list's ceiling: not made, and said.
                    None => {
                        said.insert(0, crate::views::FULL.into());
                        crate::views::FULL.into()
                    }
                }
            }
        };
        said.extend(also);
        // Opened with nothing else to say: the log's words, in the region.
        if said.is_empty() {
            self.kept_say(words.clone());
        }
        self.log.note(
            None,
            words,
            crate::log::Reply::Answer(String::new()),
            Origin::Link,
            crate::log::now(),
        );
        if !said.is_empty() {
            self.opening_notice(Notice::new(said.join(" ").into(), error, About::File));
        }
        self.publish_views();
        cx.notify();
    }

    /// The open view that shows what `view` would: the same filters, sort,
    /// and what its rows are made of. A pivot whose values aren't read yet
    /// holds no filter or sort on them, so what each was written with of
    /// those is compared beside it (`Opening::on_values`): none for a pivot
    /// typed here.
    fn showing(
        &self,
        view: &crate::view::Controller,
        opening: &crate::written::Opening,
    ) -> Option<crate::views::ViewId> {
        let views = self.views()?;
        let on_values = opening.on_values();
        views.list().iter().map(|open| open.id).find(|id| {
            let theirs = self.kept_opening(*id).map(|kept| kept.on_values());
            if theirs.unwrap_or_default() != on_values {
                return false;
            }
            self.view_parts(*id).is_some_and(|(_, open)| {
                open.filters() == view.filters()
                    && open.sort() == view.sort()
                    && open.of() == view.of()
            })
        })
    }
}
