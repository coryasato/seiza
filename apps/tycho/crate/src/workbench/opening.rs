//! A file's open in the workbench: the machine (`crate::opening`) is sent
//! what the visitor chose, what the browser and DuckDB answered, and what
//! became of the engine, and what it answers is carried out, in order.
//! Nothing here decides anything of an open: which file wins, what is
//! asked first, what is held, refused, given up, or said is the machine's,
//! read from its state by the frame. What's left here is what the machine
//! can't know: each open's `File`, its task, its registration's way to be
//! given up, and what a step read, kept under the open's number
//! ([`Run`]) until the machine says the open ended.
//!
//! **An answer goes back as an event, whatever happened meanwhile:** the
//! machine drops one of an open that's over. A failure is asked of the
//! engine first (`Workbench::failed_by_stop`), so a stop is the
//! recovery's to say.
//!
//! **A file shown is handed over once** ([`Workbench::show`]): what it keeps
//! of its open is its own from there (`super::OpenFile`), gone as it closes.
//!
//! **A new way a file opens is an event of the machine,** never a branch
//! here (`.claude/rules/tycho/opening.md`).

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use gpui_kit::*;
use seiza_duckdb::{Engine, EngineError};

use super::{
    About, CsvLoad, FILE_MARKS, FirstChunk, IngestState, LOAD_METRIC, Load, LoadReading, Loading,
    Notice, OpenFile, RemoteFile, Workbench, engine_ready, exporting, viewing,
};
use crate::dataset::{FileSummary, Opened, Probed, Unopened, sample};
use crate::log::Origin;
use crate::opening::{
    Again, Beside, Effect, Event, Facts, Failure, File, ReadAs, Source, Through, What,
};
use crate::read::Corrections;
use crate::remote::Address;
use crate::sources::{FileSource, GiveUp, Refusal, Remote};
use crate::view::{Controller, SourceKind, SourceView};

/// What the page has of the opens under way.
#[derive(Default)]
pub(super) struct Opener {
    runs: HashMap<u64, Run>,
    /// The machine's effects not carried out yet, and whether they are
    /// being: an event sent by one adds its own after them.
    effects: VecDeque<Effect>,
    carrying: bool,
}

/// What the page has of one open, by its number: all of it gone as the
/// open ends, whichever way.
#[derive(Default)]
struct Run {
    /// The visitor's file, or the sample once it's in; none for an address.
    file: Option<web_sys::File>,
    /// The step under way: dropped, it stops at its next await. A chunked
    /// file's read runs on to drop its tables ([`Run::stop`]).
    task: Option<Task<()>>,
    /// The deadline's wake.
    wake: Option<Task<()>>,
    /// An address's registration, given up.
    give_up: Option<GiveUp>,
    /// The line over the file shown while an address's host is asked, or a
    /// workbook's sheets are listed,
    /// drawn in the notice's place over whatever the notice holds: no other
    /// notice takes its × away.
    asking: Option<Notice>,
    /// What registering it read, and what the ledger let read its footer.
    probed: Option<Probed>,
    granted: Option<crate::consent::Read>,
    /// The queries its read sent.
    sent: Rc<RefCell<Vec<seiza_duckdb::RequestId>>>,
    stop: Option<crate::chunked::Stop>,
    /// A workbook open in its reader's worker, which ends with it.
    book: Option<crate::xlsx::Book>,
    /// A sheet of the workbook shown, asked for by its name
    /// (`super::sheets`): what its listing starts reading.
    sheet: Option<super::sheets::Asked>,
    /// What its read made, to be shown.
    read: Option<Read>,
    /// What the log says of how a workbook was opened, where it isn't as it
    /// is kept: an entry's words and its reply, each.
    notes: Vec<(String, String)>,
}

enum Read {
    Parquet(Box<Opened>),
    Chunked(Box<FirstChunk>),
}

/// `address` to register, `give_up` its way to be given up while an open
/// waits on it.
fn remote_source(address: &Address, give_up: Option<GiveUp>) -> FileSource {
    FileSource::Remote(Remote {
        url: address.href(),
        wait_ms: Some(crate::remote::WAIT_MS),
        give_up,
    })
}

/// Where `what` is registered from: its address, or the `file` kept.
pub(super) fn source_of(
    what: &What,
    file: Option<&web_sys::File>,
    give_up: Option<GiveUp>,
) -> Option<FileSource> {
    match &what.source {
        Source::Url(address) => Some(remote_source(address, give_up)),
        Source::Device | Source::Sample => file.cloned().map(FileSource::File),
    }
}

/// Starts reading `sheet` of the workbook `file` into open `open`'s tables:
/// through `book`, where it's open in its reader already, else opened here.
pub(super) async fn start_sheet(
    engine: &Engine,
    file: web_sys::File,
    stop: crate::chunked::Stop,
    book: Option<crate::xlsx::Book>,
    open: u64,
    sheet: &str,
    read: &Corrections,
) -> Result<
    (
        crate::chunked::Browser,
        (crate::xlsx::Reader, crate::chunked::First),
    ),
    EngineError,
> {
    use crate::chunked::Browser;

    let name = file.name();
    let book = match book {
        Some(book) => book,
        None => crate::xlsx::Book::open(&file)
            .await
            .map_err(|why| EngineError::Engine(why.words(&name)))?,
    };
    let sheets = book.listed().sheets.clone();
    // One asked for by its name is being read already (`list_sheets`).
    if !book.is_reading() {
        book.read(sheet, read);
    }
    let host = Browser::sheet(engine.clone(), file, stop, book);
    let Browser::Sheet(rows) = &host else {
        unreachable!("a sheet's host");
    };
    let started = crate::xlsx::start(rows, open, &name, sheet, sheets, read).await?;
    Ok((host, started))
}

impl Workbench {
    // ---------- What the visitor does ----------

    /// The first screen's sample row, pressed at `at`.
    pub(crate) fn open_sample(&mut self, at: f64, cx: &mut Context<Self>) {
        self.opening_event(Event::Sample { at }, cx);
    }

    /// A file was dropped or picked (`from`) at `at`, the first of `more`
    /// others.
    pub(crate) fn file_chosen(
        &mut self,
        file: web_sys::File,
        at: f64,
        more: u32,
        from: Origin,
        cx: &mut Context<Self>,
    ) {
        let size = file.size() as u64;
        let (open, effects) = self.opening.chosen(file.name(), size, more, from, at);
        self.opener.runs.entry(open).or_default().file = Some(file);
        self.carry_opening(effects, cx);
    }

    /// A file from a URL, `address`, asked for at `at` (`from` the bar, or
    /// a link's), `through` a box, the ask over a file pressed, or a link.
    pub(crate) fn open_address(
        &mut self,
        address: Address,
        from: Origin,
        at: f64,
        through: Through,
        cx: &mut Context<Self>,
    ) {
        let event = Event::Address {
            address,
            from,
            at,
            through,
        };
        self.opening_event(event, cx);
    }

    /// The page's own address after its `#` (`crate::frame::open_url`):
    /// a file's address, a view's link (`crate::written::address`), or
    /// both. A view goes to the workbench's links ([`Workbench::link_arrived`]);
    /// an address opens as a link's always has.
    pub(crate) fn open_link(
        &mut self,
        fragment: &str,
        at: f64,
        noted: bool,
        footer: Option<u64>,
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
        let through = Through::Link { asks: !noted };
        self.open_address(address, Origin::Link, at, through, cx);
    }

    /// Cancel, while a file opens, or the × of an address asked of its host
    /// over the file shown.
    pub(crate) fn cancel_open(&mut self, cx: &mut Context<Self>) {
        self.opening_event(Event::Cancel, cx);
    }

    /// "Open the file": a link's address on the page in its remote state,
    /// or an address typed over a file still shown (Context 7).
    pub(crate) fn open_asked(&mut self, cx: &mut Context<Self>) {
        self.opening_event(Event::AskPressed, cx);
    }

    /// The ask's "Not now" (or "Keep gcat.parquet", or Escape in it):
    /// `turned_down`; false where the ask is let go without a press (the
    /// first box's text edited), which says nothing.
    pub(crate) fn dismiss_ask(&mut self, turned_down: bool, cx: &mut Context<Self>) {
        self.opening_event(Event::AskGone { turned_down }, cx);
    }

    /// "Close the file": the offer's, and a slow file's while it's read
    /// again.
    pub(crate) fn close_file(&mut self, cx: &mut Context<Self>) {
        self.opening_event(Event::CloseFile, cx);
    }

    /// An open held behind an export's question, sent again.
    pub(super) fn open_again(
        &mut self,
        again: Again,
        file: Option<web_sys::File>,
        sheet: Option<Box<super::sheets::Asked>>,
        cx: &mut Context<Self>,
    ) {
        match (again, file) {
            (Again::File { more, at, .. }, Some(file)) => {
                self.file_chosen(file, at, more, Origin::Drop, cx);
            }
            (Again::File { .. }, None) => {}
            (Again::Sheet { .. }, _) => {
                if let Some(asked) = sheet {
                    self.open_sheet(*asked, cx);
                }
            }
            (
                Again::Address {
                    address,
                    from,
                    at,
                    through,
                },
                _,
            ) => self.open_address(address, from, at, through, cx),
        }
    }

    /// The file the recovery kept is opened anew as `what`, from its handle
    /// where it has one: `corrected`, by a correction of how it is read.
    pub(super) fn open_anew(
        &mut self,
        what: What,
        file: Option<web_sys::File>,
        corrected: bool,
        cx: &mut Context<Self>,
    ) {
        let (facts, at) = (self.opening_facts(cx), seiza::marks::now());
        let (open, effects) = self.opening.anew(what, corrected, at, &facts);
        self.opener.runs.entry(open).or_default().file = file;
        self.carry_opening(effects, cx);
    }

    /// A sheet of the workbook shown was asked of the machine as open
    /// `open`: its handle and what was asked, kept under its number.
    pub(super) fn sheet_asked(
        &mut self,
        open: u64,
        file: web_sys::File,
        asked: super::sheets::Asked,
    ) {
        let run = self.opener.runs.entry(open).or_default();
        run.file = Some(file);
        run.sheet = Some(asked);
    }

    /// Whether open `open` is of a sheet of the workbook shown.
    pub(super) fn sheet_was_asked(&self, open: u64) -> bool {
        let run = self.opener.runs.get(&open);
        run.is_some_and(|run| run.sheet.is_some())
    }

    // ---------- The machine ----------

    fn opening_facts(&self, cx: &App) -> Facts {
        Facts {
            ready: engine_ready(cx),
            exporting: self.exporting(),
            remote_page: crate::remote::served_remote(),
            views: self.views().map_or(0, |views| views.list().len()),
            now: seiza::marks::now(),
        }
    }

    /// `event` happened to an open, or to what one rests on: the machine
    /// hears it, and what it answers is carried out.
    pub(super) fn opening_event(&mut self, event: Event, cx: &mut Context<Self>) {
        let facts = self.opening_facts(cx);
        let effects = self.opening.handle(event, &facts);
        self.carry_opening(effects, cx);
    }

    pub(super) fn carry_opening(&mut self, effects: Vec<Effect>, cx: &mut Context<Self>) {
        self.opener.effects.extend(effects);
        if std::mem::replace(&mut self.opener.carrying, true) {
            return;
        }
        while let Some(effect) = self.opener.effects.pop_front() {
            self.carry_open(effect, cx);
        }
        self.opener.carrying = false;
        cx.notify();
    }

    fn carry_open(&mut self, effect: Effect, cx: &mut Context<Self>) {
        match effect {
            Effect::Sniff { open } => self.sniff_file(open, cx),
            Effect::List { open } => {
                self.say_beside_file(open);
                self.list_sheets(open, cx);
            }
            Effect::Download { open } => self.download_sample(open, cx),
            Effect::Probe {
                open,
                name,
                address,
            } => {
                self.say_beside_file(open);
                self.register_open(open, name, &Source::Url(address), true, cx);
            }
            Effect::Replace { again } => self.replace_for(again, cx),
            Effect::Keep { open, what } => {
                let run = self.opener.runs.get(&open);
                let file = run.and_then(|run| run.file.clone());
                self.keep(what, file, cx);
            }
            Effect::ForgetKept => self.forget_kept(),
            Effect::Started { at } => {
                self.opened_at = at;
                seiza::marks::mark_at(FILE_MARKS.start, at);
                FILE_MARKS.start(at, cx);
            }
            Effect::Register { open, name, source } => {
                self.register_open(open, name, &source, false, cx);
            }
            Effect::AskFooter {
                open,
                address,
                footer,
            } => {
                let read = self.ask_footer(address.href(), footer.size, footer.length);
                let granted = read.is_some();
                self.opener.runs.entry(open).or_default().granted = read;
                self.opening_event(Event::FooterAnswered { open, granted }, cx);
            }
            Effect::Read { open, name, read } => match (read, name) {
                (ReadAs::Parquet, Some(name)) => self.read_parquet(open, name, cx),
                (ReadAs::Parquet, None) => {}
                (read, _) => self.read_chunked(open, read, cx),
            },
            Effect::Wake { open, ms } => {
                let wait = std::time::Duration::from_millis(ms.max(0.0).ceil() as u64);
                let wake = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(wait).await;
                    let _ = this.update(cx, |this, cx| {
                        this.opening_event(Event::Woke { open }, cx);
                    });
                });
                self.opener.runs.entry(open).or_default().wake = Some(wake);
            }
            Effect::Show(file) => self.show(*file, cx),
            Effect::GiveUp { open, name } => self.give_up_open(open, name.as_deref(), cx),
            Effect::Free { hold, name } => {
                let dropped = cx.global::<Engine>().drop_file(&name);
                cx.spawn(async move |this, cx| {
                    let _ = dropped.await;
                    let _ = this.update(cx, |this, cx| {
                        this.opening_event(Event::Freed { hold }, cx);
                    });
                })
                .detach();
            }
            Effect::MarkFailed { at } => FILE_MARKS.fail(at, cx),
            Effect::AskExport(again) => {
                // Held whole: nothing of it stays here under its number.
                let run = match &again {
                    Again::File { open, .. } | Again::Sheet { open, .. } => {
                        self.opener.runs.remove(open)
                    }
                    Again::Address { .. } => None,
                };
                // A sheet's step is asked again with it.
                let (file, sheet) = run.map_or((None, None), |run| (run.file, run.sheet));
                let sheet = sheet.map(Box::new);
                self.hold_for_export(exporting::Held::Open { again, file, sheet }, cx);
            }
            Effect::Notice { text, error } => {
                self.notice = Some(Notice::new(text.into(), error, About::File));
            }
            Effect::ClearNotice => self.notice = None,
            Effect::ClearRefusal => self.clear_notice_about(&[About::Address]),
            Effect::SayKept { line, command } => self.say_kept(line, command, cx),
            Effect::SayTurnedDown { line, command } => {
                // The kept answer, which held the ask's title, says what
                // became of it, aloud, since no notice does.
                if let Some(said) = self.asked_answer(command) {
                    self.say_for(said, "refused", line, false, cx);
                }
            }
            // A remote file's link's view goes with its ask.
            Effect::AskGone => self.link_turned_down(),
        }
    }

    /// The open numbered `open` ends unshown: its step stopped, its queries
    /// canceled, its registration given up (it answers `Cancelled` and
    /// leaves no name, whenever it lands), and `name`, landed already,
    /// dropped.
    fn give_up_open(&mut self, open: u64, name: Option<&str>, cx: &mut Context<Self>) {
        let engine = cx.global::<Engine>();
        if let Some(run) = self.opener.runs.remove(&open) {
            for request in run.sent.borrow().iter() {
                engine.cancel(*request);
            }
            if let Some(stop) = &run.stop {
                stop.stop(engine);
            }
            if let Some(give_up) = &run.give_up {
                give_up.now();
            }
        }
        if let Some(name) = name {
            drop(engine.drop_file(name));
        }
    }

    /// What the open beside the file shown says over it, kept with it.
    fn say_beside_file(&mut self, open: u64) {
        let line = self.opening.beside_line();
        self.opener.runs.entry(open).or_default().asking =
            line.map(|line| Notice::new(line.into(), false, About::Probe));
    }

    /// The line over the file shown while an address is asked of its host,
    /// or a workbook's sheets are listed.
    pub(super) fn asking_host(&self) -> Option<&Notice> {
        let open = match self.opening.beside()? {
            Beside::Probing { job, .. } => job.open(),
            Beside::Listing { number, .. } => number.get(),
            Beside::Sniffing { .. } => return None,
        };
        self.opener.runs.get(&open)?.asking.as_ref()
    }

    // ---------- Its steps ----------

    /// The first and last bytes of the file chosen as `open`, and, a CSV's,
    /// what it's read with: a link's corrections where its view of a CSV
    /// waits, else the kept ones (`docs/DECISIONS.md`, "Scope", 2026-12-19,
    /// "A view's link in the workbench as built…").
    fn sniff_file(&mut self, open: u64, cx: &mut Context<Self>) {
        let Some(run) = self.opener.runs.get_mut(&open) else {
            return;
        };
        let Some(file) = run.file.clone() else {
            return;
        };
        run.task = Some(cx.spawn(async move |this, cx| {
            let told = crate::files::sniff(&file).await;
            let _ = this.update(cx, |this, cx| {
                let corrections = if told == Ok(crate::files::Kind::Csv) {
                    this.link_corrections()
                        .unwrap_or_else(|| this.kept_corrections(&file.name()))
                } else {
                    Corrections::default()
                };
                let event = Event::Sniffed {
                    open,
                    told,
                    corrections,
                };
                this.opening_event(event, cx);
            });
        }));
    }

    /// The workbook chosen as `open`, opened in its reader's worker and its
    /// sheets listed: kept there for its read, or gone with its refusal.
    fn list_sheets(&mut self, open: u64, cx: &mut Context<Self>) {
        let Some(run) = self.opener.runs.get_mut(&open) else {
            return;
        };
        let Some(file) = run.file.clone() else {
            return;
        };
        // A sheet asked for by its name: its read is started, and what it
        // says first heard, so one that can't be read ends here.
        let sheet = run.sheet.as_ref();
        let asked = sheet.map(|asked| (asked.sheet.clone(), asked.read.clone()));
        let anew = sheet.is_some_and(|asked| asked.anew);
        run.task = Some(cx.spawn(async move |this, cx| {
            let mut opened = crate::xlsx::Book::open(&file).await;
            // Chosen: at a link's sheet, or the one it was kept at, read as
            // either says.
            let (mut at, mut notes) = (asked.clone().unwrap_or_default(), Vec::new());
            if let (Ok(book), None) = (&opened, &asked) {
                let listed = book.listed().clone();
                let wanted =
                    this.update(cx, |this, _| this.book_opens_at(&file.name(), &listed));
                (at, notes) = wanted.unwrap_or_default();
            }
            let start = async |book: &crate::xlsx::Book, at: &(String, Corrections)| {
                book.read(&at.0, &at.1);
                book.started().await
            };
            let starts = asked.is_some() || at.1.header.is_some();
            let mut started = match &opened {
                Ok(book) if starts => start(book, &at).await,
                _ => Ok(()),
            };
            // A header's row that holds nothing in this file is let go,
            // never a refusal, but where the visitor asks for it now.
            if started == Err(crate::xlsx::Refused::NoHeader) && !anew {
                let row = at.1.header.take().unwrap_or_default();
                notes.push(crate::written::keep::header_gone(&at.0, row));
                opened = crate::xlsx::Book::open(&file).await;
                started = match &opened {
                    Ok(book) => start(book, &at).await,
                    Err(_) => Ok(()),
                };
            }
            if let Err(why) = started {
                opened = Err(why);
            }
            let _ = this.update(cx, |this, cx| {
                // A sheet asked that can't be read: said under its command
                // too, in its own words, since the one shown stays.
                let refused = match (&opened, &asked) {
                    (Err(why), Some((sheet, read))) => {
                        let name = file.name();
                        Some(match why {
                            crate::xlsx::Refused::NoHeader => {
                                crate::xlsx::no_header(&name, sheet, read.header)
                            }
                            why => why.words(&name),
                        })
                    }
                    _ => None,
                };
                let ask = this.opener.runs.get(&open).and_then(|run| run.sheet.as_ref());
                let ask = ask.map_or(0, |asked| asked.ask);
                let told = opened.map(|book| {
                    if let Some(run) = this.opener.runs.get_mut(&open) {
                        run.book = Some(book);
                        run.notes = notes;
                    }
                    at
                });
                let live = this.opening.beside().is_some_and(
                    |beside| matches!(beside, Beside::Listing { number, .. } if number.get() == open),
                );
                this.opening_event(Event::Listed { open, told }, cx);
                if let Some(words) = refused.filter(|_| live) {
                    this.say_for(ask, "refused", words.clone(), true, cx);
                    this.notice = Some(Notice::new(words.into(), true, About::File));
                }
            });
        }));
    }

    /// The sheet the workbook `name`, chosen, opens at, and how it's read: a
    /// link's view's that waits, else the one its kept views were last in
    /// front on, else the first `listed` says. With what the log says where
    /// the kept one is gone.
    fn book_opens_at(
        &self,
        name: &str,
        listed: &crate::xlsx::Listed,
    ) -> ((String, Corrections), Vec<(String, String)>) {
        let has = |sheet: &str| {
            let mut sheets = listed.sheets.iter();
            sheets.any(|has| has.name == sheet && has.cells)
        };
        let kept = self.kept_entry(name);
        let read_as_kept = |sheet: &str| {
            kept.as_ref()
                .map(|entry| entry.read_of(Some(sheet)))
                .unwrap_or_default()
        };
        if let Some((sheet, read)) = self.link_opens_at().filter(|(sheet, _)| has(sheet)) {
            let read = read.unwrap_or_else(|| read_as_kept(&sheet));
            return ((sheet, read), Vec::new());
        }
        let first = || {
            let sheet = listed.sheets.get(listed.first);
            let sheet = sheet.map(|sheet| sheet.name.clone()).unwrap_or_default();
            let read = read_as_kept(&sheet);
            (sheet, read)
        };
        match kept.as_ref().and_then(|entry| entry.opens_at()) {
            Some((sheet, read)) if has(&sheet) => ((sheet, read), Vec::new()),
            Some((sheet, _)) => (first(), vec![crate::written::keep::sheet_gone(&sheet)]),
            None => (first(), Vec::new()),
        }
    }

    /// The sample, downloaded whole and held in memory.
    fn download_sample(&mut self, open: u64, cx: &mut Context<Self>) {
        let url = cx.global::<sample::Url>().0.clone();
        let task = cx.spawn(async move |this, cx| {
            let got = crate::files::download(&url, sample::NAME).await;
            let _ = this.update(cx, |this, cx| {
                let got = got.map(|file| {
                    if let Some(run) = this.opener.runs.get_mut(&open) {
                        run.file = Some(file);
                    }
                });
                this.opening_event(Event::Downloaded { open, got }, cx);
            });
        });
        self.opener.runs.entry(open).or_default().task = Some(task);
    }

    /// Registers `source` as `name`: an address asked of its host, `over`
    /// a file still shown or not.
    fn register_open(
        &mut self,
        open: u64,
        name: String,
        source: &Source,
        over: bool,
        cx: &mut Context<Self>,
    ) {
        let engine = cx.global::<Engine>().clone();
        let run = self.opener.runs.entry(open).or_default();
        let remote = matches!(source, Source::Url(_));
        let (source, shown) = match (source, &run.file) {
            (Source::Url(address), _) => {
                run.give_up = GiveUp::new();
                let source = remote_source(address, run.give_up.clone());
                (source, address.name())
            }
            (_, Some(file)) => (FileSource::File(file.clone()), file.name()),
            (_, None) => return,
        };
        run.task = Some(cx.spawn(async move |this, cx| {
            let probed = if over {
                crate::dataset::probe(&engine, &name, &shown, source).await
            } else {
                crate::dataset::register(&engine, &name, &shown, source).await
            };
            let _ = this.update(cx, |this, cx| {
                let answer = match probed {
                    Ok(probed) => {
                        // A file of the device's read by range (a check's,
                        // `perf/remote-cost.ts`) asks nothing of the ledger.
                        let footer = probed.footer().filter(|_| remote);
                        if let Some(run) = this.opener.runs.get_mut(&open) {
                            run.probed = Some(probed);
                        }
                        Ok(footer)
                    }
                    Err(error) => Err(this.failure(error, cx)),
                };
                let event = if over {
                    let answer =
                        answer.and_then(|footer| footer.ok_or(Failure::Host(Refusal::Unsized)));
                    Event::Probed { open, answer }
                } else {
                    Event::Registered { open, answer }
                };
                this.opening_event(event, cx);
            });
        }));
    }

    /// Why a step of an open failed, as the machine hears it: DuckDB's stop,
    /// told to the recovery here if it wasn't yet, or the failure's own.
    fn failure(&mut self, error: Unopened, cx: &mut Context<Self>) -> Failure {
        let stopped = match &error {
            Unopened::Engine(error) => self.failed_by_stop(error, cx),
            // A host's refusal heard with DuckDB down.
            Unopened::Host(_) => self.engine_went_down(cx),
            _ => false,
        };
        match error {
            _ if stopped => Failure::Down,
            Unopened::Engine(error) => Failure::Engine(error.to_string()),
            Unopened::Host(refusal) => Failure::Host(refusal),
            Unopened::Told(why) => Failure::Told(why),
            Unopened::TooLarge(words) => Failure::TooLarge(words),
            // The recovery's alone (`dataset::open`).
            Unopened::NotNow => Failure::Engine(String::new()),
        }
    }

    /// Reads the metadata of the file registered as `name`.
    fn read_parquet(&mut self, open: u64, name: String, cx: &mut Context<Self>) {
        let engine = cx.global::<Engine>().clone();
        let window = self.window;
        let small = self.consent.borrow().small(0);
        let Some(run) = self.opener.runs.get_mut(&open) else {
            return;
        };
        let Some(probed) = run.probed.take() else {
            return;
        };
        // One of the device's is granted at once.
        let granted = run.granted.take().or(small);
        let sent = run.sent.clone();
        run.task = Some(cx.spawn(async move |this, cx| {
            let sent = |id| sent.borrow_mut().push(id);
            let read = crate::dataset::read(&engine, &name, probed, granted, sent).await;
            let _ = window.update(cx, |_, window, cx| {
                this.update(cx, |this, cx| {
                    let answer = match read {
                        Ok(opened) => Ok(Read::Parquet(Box::new(opened))),
                        Err(error) => Err(this.failure(error, cx)),
                    };
                    this.read_answered(open, answer, window, cx);
                })
            });
        }));
    }

    /// Reads a CSV, a JSON Lines file, or a sheet (`read`): its first chunk becomes
    /// a table (schema and first rows), then the rest follows a chunk at a
    /// time while the table scrolls. One task does it all, detached, so a
    /// stop still drops the tables (`crate::chunked::Stop`).
    fn read_chunked(&mut self, open: u64, read: ReadAs, cx: &mut Context<Self>) {
        let engine = cx.global::<Engine>().clone();
        let Some(run) = self.opener.runs.get_mut(&open) else {
            return;
        };
        let Some(file) = run.file.clone() else {
            return;
        };
        seiza::perf::set_metric(cx, LOAD_METRIC, "…");
        let stop = crate::chunked::Stop::default();
        run.stop = Some(stop.clone());
        // Opened as it was listed; one opened anew opens it again.
        let book = run.book.take();
        let window = self.window;
        cx.spawn(async move |this, cx| {
            use crate::chunked::Browser;

            let name = file.name();
            let load = Loading {
                open,
                stop: stop.clone(),
                window,
            };
            let keep = match read {
                ReadAs::Sheet(sheet, read) => {
                    let started = start_sheet(&engine, file, stop, book, open, &sheet, &read).await;
                    match started {
                        Ok((host, started)) => load.run(&this, cx, host, Ok(started)).await,
                        Err(error) => load.failed(&this, cx, &error),
                    }
                }
                ReadAs::Csv(corrections) => {
                    let host = Browser::of(engine.clone(), file, stop).await;
                    let started = crate::csv::start(&host, open, &name, corrections).await;
                    load.run(&this, cx, host, started).await
                }
                ReadAs::JsonLines | ReadAs::Parquet => {
                    let host = Browser::of(engine.clone(), file, stop).await;
                    let started = crate::jsonl::start(&host, open, &name).await;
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

    /// A chunked file's first chunk is a table.
    pub(super) fn first_chunk_in(
        &mut self,
        open: u64,
        first: FirstChunk,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let read = Read::Chunked(Box::new(first));
        self.read_answered(open, Ok(read), window, cx);
    }

    /// A chunked file's first chunk failed.
    pub(super) fn first_chunk_failed(
        &mut self,
        open: u64,
        error: &seiza_duckdb::EngineError,
        cx: &mut Context<Self>,
    ) {
        let failure = if self.failed_by_stop(error, cx) {
            Failure::Down
        } else {
            seiza::perf::set_metric(cx, LOAD_METRIC, "failed");
            Failure::Engine(error.to_string())
        };
        let answer = Err(failure);
        self.opening_event(Event::Read { open, answer }, cx);
    }

    /// The first read of the file `open` answered: shown, it takes the
    /// focus.
    fn read_answered(
        &mut self,
        open: u64,
        answer: Result<Read, Failure>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let answer = answer.map(|read| {
            if let Some(run) = self.opener.runs.get_mut(&open) {
                run.read = Some(read);
            }
        });
        self.opening_event(Event::Read { open, answer }, cx);
        if self.file_open() == open
            && let Load::Open { table, .. } = &self.load
        {
            let focus = table.read(cx).focus_handle().clone();
            window.focus(&focus, cx);
        }
    }

    // ---------- The file shown ----------

    /// `file` is open: its table, its log, and its kept views to come.
    fn show(&mut self, file: File, cx: &mut Context<Self>) {
        let Some(run) = self.opener.runs.remove(&file.open) else {
            return;
        };
        self.stored_count = 0;
        match run.read {
            Some(Read::Parquet(opened)) => {
                let source = source_of(&file.what, run.file.as_ref(), None);
                self.show_parquet(file, source, *opened, cx);
            }
            Some(Read::Chunked(first)) => {
                self.show_chunked(file, *first, run.sheet, run.notes, cx);
            }
            None => {}
        }
    }

    /// The log starts again with the file just opened, and its kept views
    /// come back once they can be made.
    fn file_shown(&mut self, from: Origin) {
        if let Load::Open { summary, view, .. } = &self.load {
            self.log.open(&summary.name, view, from, crate::log::now());
        }
        self.kept_opened();
    }

    fn show_parquet(
        &mut self,
        file: File,
        source: Option<FileSource>,
        opened: Opened,
        cx: &mut Context<Self>,
    ) {
        let (what, open) = (file.what, file.open);
        // Nothing of a workbook shown before it stays.
        self.sheets_forgotten();
        let sql_name = file.sql_name.unwrap_or_default();
        let sample = what.source == Source::Sample;
        let summary = FileSummary::parquet(&what.name, opened.summary, sample);
        let footer = opened.footer;
        let remote = match what.source {
            Source::Url(address) => {
                if let Some((size, _)) = &opened.remote {
                    self.read_ahead = true;
                    self.consent_to(*size, footer.clone().map(Rc::new));
                }
                self.again.limit();
                Some(RemoteFile {
                    address,
                    facts: opened.remote.map(|(size, facts)| (size, facts.modified)),
                    footer: footer.clone(),
                })
            }
            Source::Device | Source::Sample => None,
        };
        let mut view = Controller::of_file(
            SourceView {
                kind: if sample {
                    SourceKind::Sample
                } else if remote.is_some() {
                    SourceKind::Url
                } else {
                    SourceKind::Parquet
                },
                name: summary.name.clone(),
                rows: summary.rows,
                read: None,
                sheet: None,
            },
            &summary.columns,
        );
        // A file too large to sort draws no arrow.
        if let Some(why) = summary.bytes.and_then(crate::table::parquet_sort_refusal) {
            view = view.unsortable(why);
        }
        self.mark_shown = Some(FILE_MARKS);
        self.first_open_ended();
        self.read_counter = opened.counter;
        let parquet = crate::table::Parquet::new(
            sql_name.clone(),
            summary.rows,
            summary.bytes,
            remote.is_some(),
            footer.filter(|_| remote.is_some()).map(Rc::new),
        );
        let engine = cx.global::<Engine>().clone();
        let table = cx.new(|cx| {
            crate::table::new(
                crate::table::Source::Parquet(parquet),
                open,
                crate::views::ALL_ROWS,
                summary.rows,
                view.calls(),
                engine,
                cx,
            )
        });
        self.watch_table(&table, Some(FILE_MARKS), file.at, cx);
        self.load = Load::Open {
            summary: Box::new(summary),
            sample,
            table,
            view: Box::new(view),
            csv: None,
            // The log's next entry is the file's opening.
            views: crate::views::Views::new(viewing::Slot::new(crate::rows::Machine::file(
                self.log.next_id(),
            ))),
            file: Box::new(OpenFile {
                open,
                parquet: source.map(|source| (sql_name, source)),
                remote,
            }),
        };
        self.file_shown(what.from);
    }

    /// A chunked file's first chunk, `first`, is a table: show it.
    fn show_chunked(
        &mut self,
        file: File,
        first: FirstChunk,
        asked: Option<super::sheets::Asked>,
        notes: Vec<(String, String)>,
        cx: &mut Context<Self>,
    ) {
        let FirstChunk {
            chunk,
            bytes,
            columns,
            names,
            mut reading,
            unzipped,
            met,
            cut,
            stop,
        } = first;
        let open = file.open;
        let summary = FileSummary {
            name: file.what.name,
            bytes: Some(bytes),
            rows: chunk.rows,
            row_groups: None,
            columns,
            credit: None,
        };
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
            // A sheet's are kept whole: a column may arrive after its first
            // rows, and the module reads it as asked from then. A new
            // header's row carries none (`plan::sheet_changes`).
            LoadReading::Sheet { reading } => {
                self.kept_reads(reading.read.clone());
                (SourceKind::Xlsx, reading.read.clone().stored(), Vec::new())
            }
        };
        let view = Controller::of_file(
            SourceView {
                kind,
                name: summary.name.clone(),
                rows: summary.rows,
                read,
                sheet: match &reading {
                    LoadReading::Sheet { reading } => Some(reading.sheet.clone()),
                    _ => None,
                },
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
        let mut chunks = crate::chunked::Chunks::new(names);
        chunks.take(&chunk);
        let engine = cx.global::<Engine>().clone();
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
        self.watch_table(&table, Some(FILE_MARKS), file.at, cx);
        let said = match &reading {
            LoadReading::Csv { opening, .. } => opening.said(),
            LoadReading::Sheet { reading } => reading.said(),
            LoadReading::Lines { .. } => Vec::new(),
        };
        // A sheet's opening says which it is, before its rows.
        let opened = match &reading {
            LoadReading::Sheet { reading } => Some(reading.opened_said()),
            _ => None,
        };
        let mut load = CsvLoad {
            state: IngestState::Loading,
            bytes,
            read: chunk.bytes_read as u64,
            chunks: 1,
            slowest_ms: chunk.ms,
            started_at: file.at,
            finished_at: None,
            widened: widened.clone(),
            reading,
            unzipped,
            rereading: false,
            halted: false,
            met,
            said: None,
            early: None,
            open,
            stop,
        };
        // A damaged file's one chunk is its last too, and the load's next
        // step says why it stopped.
        if chunk.last && !cut {
            load.state = IngestState::Done;
            load.finished_at = Some(seiza::marks::now());
            table.update(cx, |table, _| crate::table::finish(table, chunk.memory));
            self.first_open_ended();
        }
        self.mark_shown = Some(FILE_MARKS);
        self.load = Load::Open {
            summary: Box::new(summary),
            sample: false,
            table,
            view: Box::new(view),
            csv: Some(Box::new(load)),
            views: crate::views::Views::new(viewing::Slot::new(crate::rows::Machine::file(
                self.log.next_id(),
            ))),
            file: Box::new(OpenFile {
                open,
                parquet: None,
                remote: None,
            }),
        };
        // Its kept views come back once it's read to its end.
        let sheet = opened.is_some();
        match (asked, opened) {
            // A sheet of the workbook that was shown: the log goes on, and
            // what the sheet was left with waits for its rows.
            (Some(asked), Some(opened)) => {
                self.sheet_shown(&asked);
                if let Load::Open { view, .. } = &self.load {
                    let (line, words, origin, at) = asked.step.clone().unwrap_or_else(|| {
                        (None, opened.clone(), file.what.from, crate::log::now())
                    });
                    self.log
                        .open_sheet(line, words, opened.clone(), view, origin, at);
                }
                // The bar's answer, of the step that asked.
                if asked.step.is_some() {
                    self.say_for(asked.ask, "done", format!("{opened}."), false, cx);
                }
                if let Some(link) = asked.link {
                    self.link_comes(link);
                }
            }
            (_, opened) => {
                self.sheets_forgotten();
                self.file_shown(file.what.from);
                if let Some(opened) = opened {
                    self.log.lead_opening(opened);
                }
            }
        }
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
        for (words, why) in notes {
            self.say_tycho(words, why);
        }
        for widened in &widened {
            self.say_widened(widened);
        }
        // A sheet's rows passed over above its header are its notice's.
        if sheet {
            self.sheet_says(true, false);
        }
        // A JSON Lines file's first chunk widens nothing (it is sniffed
        // whole), and one read whole in it has no late column to show.
        self.show_csv_stats(cx);
    }

    // ---------- What the open file keeps of its open ----------

    /// What the open file's open handed over; none with no file open.
    pub(super) fn open_file(&self) -> Option<&OpenFile> {
        match &self.load {
            Load::Open { file, .. } => Some(file),
            Load::None => None,
        }
    }

    /// The open file's number, which names its tables; 0 (no open's) with
    /// no file open.
    pub(super) fn file_open(&self) -> u64 {
        self.open_file().map_or(0, |file| file.open)
    }

    /// The open file's address and facts, where it's from a URL.
    pub(super) fn remote(&self) -> Option<&RemoteFile> {
        self.open_file()?.remote.as_ref()
    }

    /// The open Parquet file's SQL name, and where it's registered from.
    pub(super) fn parquet_source(&self) -> Option<&(String, FileSource)> {
        self.open_file()?.parquet.as_ref()
    }

    /// The open Parquet file is registered as `name` from here.
    pub(super) fn parquet_named(&mut self, name: String) {
        if let Load::Open { file, .. } = &mut self.load
            && let Some((named, _)) = &mut file.parquet
        {
            *named = name;
        }
    }
}
