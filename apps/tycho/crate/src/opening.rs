//! A file's open as one machine (`docs/DECISIONS.md`, "Scope", 2026-12-30,
//! "The open is one machine…"): from a drop, a pick, the sample's press, or
//! an address, to the file shown, refused, or failed. Pure: no GPUI, no
//! engine, no page. Events come in ([`Machine::handle`], and
//! [`Machine::chosen`] and [`Machine::anew`], which answer the number they
//! gave), effects go out as data ([`Effect`]), and whoever holds the
//! machine only carries them out, in order, and answers each with its event.
//! What a decision needs of the moment comes with the event ([`Facts`]).
//!
//! It ends where the file is open: the file is handed over once
//! ([`Effect::Show`], a [`File`]: its address, its corrections, the name
//! DuckDB has it under), and what happens to it from there (its load's next
//! chunks, a failed read, DuckDB's stop) is the file's, never the open's.
//!
//! # What it holds
//!
//! **The page's one file** ([`State`]):
//!
//! - **Idle:** the first screen, a refused file's notice over it or none.
//! - **Downloading:** the sample, on its way.
//! - **Held:** the engine isn't locked down yet, or is down; nothing of the
//!   file has reached it, and it opens once the engine is ready.
//! - **Registering:** DuckDB registers a Parquet file, and an address's
//!   host is asked for its size and two ends. The page's own wait bounds
//!   the host here, in its words.
//! - **Asking:** an address's footer is asked of the ledger of what a remote
//!   read is allowed (`crate::consent`), and past its line, of the visitor.
//! - **Reading:** DuckDB reads the footer and the metadata, or a CSV's, a
//!   JSON Lines file's, or a sheet's first chunk. An address's has one [`Deadline`], from
//!   its registration's answer, its clock stopped while the visitor is asked.
//! - **Open:** handed over.
//! - **Failed:** the first screen says why.
//!
//! **A choice that hasn't taken that file's place yet** ([`Beside`]): a
//! dropped or picked file being sniffed, a workbook among them whose sheets
//! are being listed (what reads it fetched first, where it never was), or an
//! address asked of its host over a file shown. There is one, the newest; until it is taken, nothing
//! open or opening is touched, and one that ends here leaves it so. A step
//! that can take seconds or fail before the file shown gives way is one more
//! of these, never a state of the page's file.
//!
//! **An address waiting for a press** ([`Asked`]), and **the host whose
//! stalled read still holds DuckDB's worker** (every open is refused in its
//! words until the worker lets go, or DuckDB goes down).
//!
//! # The rules
//!
//! - **A number names one open** (`crate::opens`), given as the file is
//!   chosen, or as an address is asked of its host. It ends in exactly one
//!   effect: [`Effect::Show`], [`Effect::GiveUp`], or [`Effect::AskExport`];
//!   the holder keeps what it has of an open (a file, a task, a
//!   registration) under its number, and has nothing left of it after. An
//!   answer that comes later changes nothing.
//! - **The newest choice wins.** A file chosen gives up the one being
//!   sniffed, or the address being asked; an address asked, or the sample
//!   pressed, the same. A file the sniff refuses, or a workbook that can't
//!   be opened, stops nothing, the sample's download included.
//! - **A workbook opens once its sheets are listed** ([`Effect::List`]), at the
//!   sheet the listing says: no word of it reaches DuckDB before, so it
//!   waits for no engine, and asks of an export only then.
//! - **What was open closes as an open begins** ([`Effect::Replace`]), and
//!   once more as a held one starts: whatever was asked meanwhile goes.
//! - **An address's name in DuckDB is the open's until the file is shown,**
//!   and is dropped wherever the open ends. An answer that failed left none.
//!   A dropped file's name stays registered: it holds no bytes.
//! - **DuckDB down says nothing here** ([`Failure::Down`], or
//!   [`Event::EngineDown`]): the file's recovery (`crate::recovery`) closes
//!   what was opening ([`Event::Closed`]) or has it opened anew. Until it
//!   does, the open is lost: no answer, press, or clock moves it. An address
//!   asked over the file shown is lost the same, and goes at its answer; no
//!   name of an engine that's gone is dropped. One held never reached
//!   DuckDB, and stays held.
//! - **An export being written is asked about** before an open that would
//!   stop it ([`Effect::AskExport`]): a drop once it is known to open, and
//!   an address once pressed, and again where one started while its host
//!   was asked. The answer sends the choice again, whole. The file dialog
//!   and the sample ask on the page, before they open.
//! - **A sheet of the workbook shown** ([`Machine::sheet`]) is a choice beside
//!   it, as a dropped workbook is while its sheets are listed: another sheet,
//!   or the same one under another header's row, takes the place of the one
//!   shown only once its start is read, so one that can't be read leaves
//!   what is shown untouched. It goes with its workbook: closed, or replaced
//!   by another open, the file takes the sheet asked of it along.
//! - **A file opened anew** ([`Machine::anew`]) is one the holder kept: a
//!   CSV under a new delimiter or first row, a file in its first read when
//!   the visitor restarted DuckDB, "Open it as it is now". It names what it
//!   is read as ([`ReadAs`]), keeps its address, and takes a number no
//!   choice has. **Nothing here restarts DuckDB.**
//!
//! Its cases: `opening/tests.rs`; its model test over random sequences:
//! `opening/model.rs`.

use crate::files::{Kind, Unfetched};
use crate::limits::Format;
use crate::log::Origin;
use crate::opens::{Open, Opens};
use crate::read::Corrections;
use crate::remote::{self, Address, Deadline, Refused};
use crate::sources::Refusal;

/// The sample while it downloads, and in its failure.
pub const THE_SAMPLE: &str = "the sample";

/// Where a file comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// The visitor's device: the holder has its handle under its number.
    Device,
    /// Tycho's sample, downloaded whole.
    Sample,
    Url(Address),
}

/// What a file is read as. What a visitor chose of its reading rides here.
#[derive(Debug, Clone, PartialEq)]
pub enum ReadAs {
    Parquet,
    Csv(Corrections),
    JsonLines,
    /// A workbook's sheet, by its name, with what the visitor said of how
    /// it is read (its header's row, a column as text, numbers, or dates).
    Sheet(String, Corrections),
}

/// A file to open.
#[derive(Debug, Clone, PartialEq)]
pub struct What {
    /// As the page shows it.
    pub name: String,
    pub source: Source,
    pub read: ReadAs,
    /// Its opening entry's origin.
    pub from: Origin,
}

/// A file open, handed over: its holder's from here.
#[derive(Debug, Clone, PartialEq)]
pub struct File {
    /// What names its tables.
    pub open: u64,
    pub what: What,
    /// What DuckDB has a Parquet file under; an address's is dropped as the
    /// file closes.
    pub sql_name: Option<String>,
    /// When it was dropped, picked, or pressed (ms from `timeOrigin`).
    pub at: f64,
}

/// What an address's host said of the file: its size, and the footer's
/// length its last bytes claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Footer {
    pub size: u64,
    pub length: u64,
}

/// How an address came.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Through {
    /// Typed or pasted in a box, by the command of this number: asked about
    /// over a file it would replace.
    Typed(u32),
    /// "Open the file" pressed in that ask, whose title is that command's
    /// answer (0 for none): what became of the address is said there.
    Pressed(u32),
    /// A link's, the page's own `#`; `asks`, it waits for a press first
    /// (this tab hasn't opened it before).
    Link { asks: bool },
}

/// What an address waiting for a press asks (`crate::frame::AskView`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asks {
    /// The strict page's, for the switch: typed or pasted.
    Allow,
    /// The strict page's, for a link's.
    AllowLink,
    /// The remote page's, "Open the file": a link's.
    OpenLink,
    /// The remote page's: typed over a file it would replace.
    Replace,
}

/// A file an open would replace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replaced {
    pub name: String,
    /// Its views' count; none while it's still opening.
    pub views: Option<usize>,
}

/// An address waiting for a press.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub asks: Asks,
    pub address: Address,
    pub from: Origin,
    /// The command whose answer is the ask's title; 0 for none.
    pub command: u32,
    /// The file it would replace, as it was asked.
    pub over: Option<Replaced>,
}

/// An open held behind an export's question, to be sent again whole.
#[derive(Debug, Clone, PartialEq)]
pub enum Again {
    /// The file dropped under this number, whose handle the holder has.
    File { open: u64, more: u32, at: f64 },
    /// A sheet of the workbook shown ([`Machine::sheet`]), whose handle the
    /// recovery keeps.
    Sheet { open: u64, what: Box<What>, at: f64 },
    Address {
        address: Address,
        from: Origin,
        at: f64,
        through: Through,
    },
}

/// What a decision reads of the moment its event lands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Facts {
    /// The engine takes files: loaded and locked down.
    pub ready: bool,
    /// An open would stop an export.
    pub exporting: bool,
    /// The page was served in its remote state.
    pub remote_page: bool,
    /// The open file's views.
    pub views: usize,
    /// ms from `timeOrigin`.
    pub now: f64,
}

/// Why a step of an open failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// DuckDB went down under it, or refused it as it stopped.
    Down,
    /// DuckDB's words, or the load's.
    Engine(String),
    /// An address's host refused.
    Host(Refusal),
    /// What the file's two ends say it is, or how its host left the open.
    Told(Refused),
    /// Past the size limit, in its words.
    TooLarge(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A chosen file's first and last bytes read: its kind, or why they
    /// couldn't be. `corrections` are a CSV's: a link's, or the kept ones.
    Sniffed {
        open: u64,
        told: Result<Kind, String>,
        corrections: Corrections,
    },
    /// A workbook's sheets listed: the one it opens at, and how the visitor
    /// reads it (a link's sheet and corrections, or the kept ones), or why
    /// it doesn't open. One asked for by its name says the same: as it was
    /// asked, or without a header's row that holds nothing and that the
    /// visitor didn't ask for now.
    Listed {
        open: u64,
        told: Result<(String, Corrections), crate::xlsx::Refused>,
    },
    /// The sample's row pressed.
    Sample {
        at: f64,
    },
    /// The sample is in (the holder has its handle), or isn't.
    Downloaded {
        open: u64,
        got: Result<(), Unfetched>,
    },
    /// An address to open.
    Address {
        address: Address,
        from: Origin,
        at: f64,
        through: Through,
    },
    /// "Open the file", in the ask of an address.
    AskPressed,
    /// The ask let go: turned down by a press, or its text edited.
    AskGone {
        turned_down: bool,
    },
    /// An address's host answered, the file shown still there.
    Probed {
        open: u64,
        answer: Result<Footer, Failure>,
    },
    /// The file is registered; an address's with what its host said.
    Registered {
        open: u64,
        answer: Result<Option<Footer>, Failure>,
    },
    /// The ledger's answer to the footer: granted, or the visitor is asked.
    FooterAnswered {
        open: u64,
        granted: bool,
    },
    /// The footer's box pressed.
    FooterPressed {
        allow: bool,
    },
    /// The time asked for by [`Effect::Wake`] passed.
    Woke {
        open: u64,
    },
    /// DuckDB read the file's metadata, or its first chunk.
    Read {
        open: u64,
        answer: Result<(), Failure>,
    },
    /// Cancel, or the × of an address being asked of its host or of a
    /// workbook being listed.
    Cancel,
    /// The visitor closes the file.
    CloseFile,
    /// The recovery closed the file.
    Closed,
    EngineReady,
    /// The engine stopped, or failed to start.
    EngineDown,
    /// "Restart DuckDB" was pressed: the engine is being stopped.
    Restarting,
    /// DuckDB's worker let go of the stalled read `hold`.
    Freed {
        hold: u32,
    },
}

/// What the holder does, in order.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Read the file's first and last bytes ([`Event::Sniffed`]).
    Sniff {
        open: u64,
    },
    /// Open the workbook in what reads one, and list its sheets
    /// ([`Event::Listed`]).
    List {
        open: u64,
    },
    /// Download the sample ([`Event::Downloaded`]).
    Download {
        open: u64,
    },
    /// Register the address and ask its host, the file shown still there
    /// ([`Event::Probed`]).
    Probe {
        open: u64,
        name: String,
        address: Address,
    },
    /// Whatever is open or opening goes, with the page's state of it; the
    /// recovery hears it was replaced. `again`: the same file is coming
    /// back, so a context copied of it still numbers its columns.
    Replace {
        again: bool,
    },
    /// The file is kept, to be opened again if DuckDB stops.
    Keep {
        open: u64,
        what: What,
    },
    /// Nothing is kept to open again.
    ForgetKept,
    /// It starts, pressed at `at`: the marks.
    Started {
        at: f64,
    },
    /// Register it ([`Event::Registered`]).
    Register {
        open: u64,
        name: String,
        source: Source,
    },
    /// Ask the ledger for the footer ([`Event::FooterAnswered`]), and the
    /// visitor where it isn't granted ([`Event::FooterPressed`]).
    AskFooter {
        open: u64,
        address: Address,
        footer: Footer,
    },
    /// Read its metadata, or its first chunk ([`Event::Read`]).
    Read {
        open: u64,
        name: Option<String>,
        read: ReadAs,
    },
    /// Come back in `ms` ([`Event::Woke`]).
    Wake {
        open: u64,
        ms: f64,
    },
    /// It's open: shown, its log begun, its views brought back.
    Show(Box<File>),
    /// Whatever the holder has under `open` goes: its task, its queries,
    /// its registration still out, its file; and DuckDB lets go of `name`.
    GiveUp {
        open: u64,
        name: Option<String>,
    },
    /// DuckDB lets go of `name`, which its worker's stalled read holds:
    /// told once it has ([`Event::Freed`]).
    Free {
        hold: u32,
        name: String,
    },
    /// The open that began at `at` failed: the marks.
    MarkFailed {
        at: f64,
    },
    /// "Stop it?" is asked of the export, and `held` sent again if so.
    AskExport(Again),
    /// The notice over the page: a refusal, or what was opened of several.
    Notice {
        text: String,
        error: bool,
    },
    ClearNotice,
    /// The last address's refusal goes, if the notice is one.
    ClearRefusal,
    /// An address refused, the file kept: said in the notice, and under
    /// `command` where its answer is still the ask's title.
    SayKept {
        line: String,
        command: u32,
    },
    /// An address turned down at its ask: said under `command`.
    SayTurnedDown {
        line: String,
        command: u32,
    },
    /// The ask of an address is gone: a link's view goes with it.
    AskGone,
}

type Out = Vec<Effect>;

/// An open under way.
#[derive(Debug)]
pub struct Job {
    number: Open,
    what: What,
    at: f64,
    /// It took an open file's place, or that of one that had.
    over: bool,
    /// What an address's host said, once it has.
    footer: Option<Footer>,
    deadline: Option<Deadline>,
    /// DuckDB went down under it.
    lost: bool,
}

impl Job {
    fn new(number: Open, what: What, at: f64) -> Self {
        Self {
            number,
            what,
            at,
            over: false,
            footer: None,
            deadline: None,
            lost: false,
        }
    }

    pub fn open(&self) -> u64 {
        self.number.get()
    }

    pub fn what(&self) -> &What {
        &self.what
    }

    pub fn is_sample(&self) -> bool {
        self.what.source == Source::Sample
    }

    /// Whether it took an open file's place.
    pub fn over(&self) -> bool {
        self.over
    }

    /// Its address, where it has one.
    pub fn address(&self) -> Option<&Address> {
        match &self.what.source {
            Source::Url(address) => Some(address),
            Source::Device | Source::Sample => None,
        }
    }

    /// What DuckDB has it under: Tycho's name, never the file's, which
    /// `read_parquet` would read as a pattern. A chunked file's tables are
    /// named by its number instead.
    fn sql_name(&self) -> Option<String> {
        if self.what.read != ReadAs::Parquet {
            return None;
        }
        let stem = match self.what.source {
            _ if self.number.is_again() => "file-a",
            Source::Device => "file-",
            Source::Sample => "sample-",
            Source::Url(_) => "url-",
        };
        let name = format!("{stem}{}.parquet", self.open());
        Some(crate::engine::path(&name))
    }

    /// What of it DuckDB must let go of, where it ends unopened with its
    /// registration out or in.
    fn dropped(&self) -> Option<String> {
        self.address().filter(|_| !self.lost)?;
        self.sql_name()
    }

    /// DuckDB went down under it: the recovery's from here.
    fn lose(&mut self) {
        self.lost = true;
        self.deadline = None;
    }
}

/// A file that didn't open, as the first screen says it.
#[derive(Debug, Clone, PartialEq)]
pub struct Unopened {
    pub name: String,
    pub why: Why,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Why {
    /// The sample's download.
    Download(Unfetched),
    /// After "Couldn't open {name}: ".
    Words(String),
    /// An address's alert: its host, and why.
    Refused { host: String, why: Refused },
    /// An address's file past the size limit: the alert's words alone.
    TooLarge(String),
}

impl Unopened {
    /// The first screen's line.
    pub fn line(&self) -> String {
        match &self.why {
            Why::Download(Unfetched::Network) | Why::TooLarge(_) => self.words(),
            Why::Download(_) | Why::Words(_) => {
                format!("Couldn't open {}: {}", self.name, self.words())
            }
            Why::Refused { host, why } => {
                let said = remote::refusal(*why, host, &self.name, false);
                if said.detail.is_empty() {
                    said.title
                } else {
                    format!("{}. {}", said.title, said.detail)
                }
            }
        }
    }

    /// Why, in the words of what failed, for the checks' probe; none of an
    /// address whose own bytes, or its host's silence, refused it.
    pub fn words(&self) -> String {
        match &self.why {
            Why::Download(why) => why.words(),
            Why::Words(words) | Why::TooLarge(words) => words.clone(),
            Why::Refused { why, .. } => match why {
                Refused::Host(refusal) => refusal.to_string(),
                _ => String::new(),
            },
        }
    }
}

/// The page's one file.
#[derive(Debug, Default)]
pub enum State {
    #[default]
    Idle,
    Downloading(Job),
    Held(Job),
    Registering(Job),
    Asking(Job),
    Reading(Job),
    Open {
        name: String,
    },
    Failed(Unopened),
}

/// A choice that hasn't taken the page's file's place.
#[derive(Debug)]
pub enum Beside {
    /// A file from the device, its kind not known yet; `more` were dropped
    /// with it.
    Sniffing {
        number: Open,
        name: String,
        size: u64,
        more: u32,
        from: Origin,
        at: f64,
    },
    /// A workbook, its sheets being listed: the same file, sniffed. That
    /// takes seconds, the open file in use meanwhile: `asks`, whether an
    /// export running once they're listed is one nothing asked about yet.
    ///
    /// `sheet`: a sheet of the workbook shown asked for by its name, another
    /// one or the same under another header's row ([`Machine::sheet`]). Its
    /// worker is started again and its start read before anything gives way,
    /// so one that can't be read leaves the sheet shown as it was.
    Listing {
        number: Open,
        name: String,
        more: u32,
        from: Origin,
        at: f64,
        asks: bool,
        sheet: Option<Box<What>>,
    },
    /// An address, its host asked over the file shown, pressed in an ask of
    /// `command`'s.
    Probing { job: Box<Job>, command: u32 },
}

/// DuckDB's worker held by `host`'s stalled read.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stalled {
    hold: u32,
    host: String,
}

#[derive(Debug, Default)]
pub struct Machine {
    numbers: Opens,
    state: State,
    beside: Option<Beside>,
    asked: Option<Asked>,
    stalled: Option<Stalled>,
    holds: u32,
}

impl Machine {
    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn beside(&self) -> Option<&Beside> {
        self.beside.as_ref()
    }

    /// The address waiting for a press.
    pub fn asked(&self) -> Option<&Asked> {
        self.asked.as_ref()
    }

    /// The open under way in the page's file's place.
    pub fn job(&self) -> Option<&Job> {
        match &self.state {
            State::Downloading(job)
            | State::Held(job)
            | State::Registering(job)
            | State::Asking(job)
            | State::Reading(job) => Some(job),
            State::Idle | State::Open { .. } | State::Failed(_) => None,
        }
    }

    /// Whether DuckDB has what's opening, so its stop takes the open: not
    /// the sample's download, nor a file held.
    pub fn in_engine(&self) -> bool {
        matches!(
            self.state,
            State::Registering(_) | State::Asking(_) | State::Reading(_)
        )
    }

    /// The line over the file shown while an address is asked of its host,
    /// or a workbook's sheets are listed.
    pub fn beside_line(&self) -> Option<String> {
        let State::Open { name: open } = &self.state else {
            return None;
        };
        match self.beside.as_ref()? {
            Beside::Sniffing { .. } => None,
            // A sheet of the workbook shown is no other file's.
            Beside::Listing { sheet: Some(_), .. } => None,
            Beside::Listing { name, .. } => Some(crate::xlsx::listing(name, open)),
            Beside::Probing { job, .. } => {
                let host = job.address()?.host();
                Some(remote::probing(&job.what.name, &host, open))
            }
        }
    }

    /// The workbook whose sheets are being listed.
    pub fn listing(&self) -> Option<&str> {
        match self.beside.as_ref()? {
            Beside::Listing { name, .. } => Some(name),
            Beside::Sniffing { .. } | Beside::Probing { .. } => None,
        }
    }

    /// A number for what isn't an open: the tables a kept file is read
    /// again into, under its views.
    pub fn number_again(&mut self) -> u64 {
        self.numbers.again().get()
    }

    /// A file was dropped or picked, the first of `more` others: its
    /// number, which the holder keeps its handle under before it carries
    /// the effects out.
    pub fn chosen(
        &mut self,
        name: String,
        size: u64,
        more: u32,
        from: Origin,
        at: f64,
    ) -> (u64, Out) {
        let mut out = Vec::new();
        self.let_go_beside(&mut out);
        let number = self.numbers.chosen();
        let open = number.get();
        self.beside = Some(Beside::Sniffing {
            number,
            name,
            size,
            more,
            from,
            at,
        });
        out.push(Effect::Sniff { open });
        (open, out)
    }

    /// A sheet of the workbook shown is asked for as `what` names it
    /// ([`ReadAs::Sheet`]: another sheet, or the same under another header's
    /// row): its number, under which the holder keeps the file's handle
    /// before it carries the effects out. It is a choice beside the file
    /// shown until its start is read ([`Event::Listed`]).
    pub fn sheet(&mut self, what: What, at: f64) -> (u64, Out) {
        let mut out = Vec::new();
        self.let_go_beside(&mut out);
        let number = self.numbers.again();
        let open = number.get();
        self.beside = Some(Beside::Listing {
            number,
            name: what.name.clone(),
            more: 0,
            from: what.from,
            at,
            asks: true,
            sheet: Some(Box::new(what)),
        });
        out.push(Effect::List { open });
        (open, out)
    }

    /// A file the holder kept is opened anew as `what`: its number, as
    /// [`Machine::chosen`]'s. `corrected`: by a correction of how it is
    /// read, so what the notice says is of the load this one replaces.
    pub fn anew(&mut self, what: What, corrected: bool, at: f64, facts: &Facts) -> (u64, Out) {
        let mut out = Vec::new();
        if corrected {
            out.push(Effect::ClearNotice);
        }
        let job = Job::new(self.numbers.again(), what, at);
        let open = job.open();
        self.begin(job, facts, &mut out);
        (open, out)
    }

    pub fn handle(&mut self, event: Event, facts: &Facts) -> Out {
        let mut out = Vec::new();
        match event {
            Event::Sniffed {
                open,
                told,
                corrections,
            } => self.sniffed(open, told, corrections, facts, &mut out),
            Event::Listed { open, told } => self.listed(open, told, facts, &mut out),
            Event::Sample { at } => self.sample(at, &mut out),
            Event::Downloaded { open, got } => self.downloaded(open, got, facts, &mut out),
            Event::Address {
                address,
                from,
                at,
                through,
            } => self.address(address, from, at, through, facts, &mut out),
            Event::AskPressed => self.ask_pressed(facts, &mut out),
            Event::AskGone { turned_down } => self.ask_gone(turned_down, facts, &mut out),
            Event::Probed { open, answer } => self.probed(open, answer, facts, &mut out),
            Event::Registered { open, answer } => self.registered(open, answer, facts, &mut out),
            Event::FooterAnswered { open, granted } => {
                self.footer_answered(open, granted, facts, &mut out);
            }
            Event::FooterPressed { allow } => self.footer_pressed(allow, facts, &mut out),
            Event::Woke { open } => self.woke(open, facts, &mut out),
            Event::Read { open, answer } => self.read(open, answer, &mut out),
            Event::Cancel => self.cancel(&mut out),
            Event::CloseFile => self.close(&mut out),
            Event::Closed => {
                self.clear(&mut out);
            }
            Event::EngineReady => {
                if matches!(self.state, State::Held(_)) {
                    let Some(job) = self.take_job() else {
                        return out;
                    };
                    self.begin(job, facts, &mut out);
                }
            }
            Event::EngineDown => {
                self.stalled = None;
                if let State::Registering(job) | State::Asking(job) | State::Reading(job) =
                    &mut self.state
                {
                    job.lose();
                }
                if let Some(Beside::Probing { job, .. }) = &mut self.beside {
                    job.lose();
                }
            }
            Event::Restarting => {
                if self.failed_stalled() {
                    self.state = State::Idle;
                }
            }
            Event::Freed { hold } => self.freed(hold),
        }
        out
    }

    // ---------- What it holds, taken and let go ----------

    /// The open under way, taken out of the state, which is Idle after.
    fn take_job(&mut self) -> Option<Job> {
        self.job()?;
        match std::mem::take(&mut self.state) {
            State::Downloading(job)
            | State::Held(job)
            | State::Registering(job)
            | State::Asking(job)
            | State::Reading(job) => Some(job),
            State::Idle | State::Open { .. } | State::Failed(_) => None,
        }
    }

    /// The choice beside the page's file, given up.
    fn let_go_beside(&mut self, out: &mut Out) {
        match self.beside.take() {
            Some(Beside::Sniffing { number, .. } | Beside::Listing { number, .. }) => {
                out.push(Effect::GiveUp {
                    open: number.get(),
                    name: None,
                });
            }
            Some(Beside::Probing { job, .. }) => out.push(Effect::GiveUp {
                open: job.open(),
                name: job.dropped(),
            }),
            None => {}
        }
    }

    /// An address asked of its host over the file shown is given up with
    /// it. A file being sniffed, or listed, isn't: it opens in whatever is
    /// there.
    fn let_go_probe(&mut self, out: &mut Out) {
        if matches!(self.beside, Some(Beside::Probing { .. })) {
            self.let_go_beside(out);
        }
    }

    /// Whatever is open, opening, asked, or failed goes, and the state is
    /// Idle: whether an open file's place is left, or that of one that had
    /// taken one.
    fn clear(&mut self, out: &mut Out) -> bool {
        let mut over = matches!(self.state, State::Open { .. });
        self.let_go_probe(out);
        // A sheet asked of the workbook that goes is no other file's: it
        // goes with it, or its listing would bring the workbook back.
        if matches!(self.beside, Some(Beside::Listing { sheet: Some(_), .. })) {
            self.let_go_beside(out);
        }
        self.asked = None;
        let engine = self.in_engine();
        if let Some(job) = self.take_job() {
            over = job.over;
            out.push(Effect::GiveUp {
                open: job.open(),
                name: engine.then(|| job.dropped()).flatten(),
            });
        }
        self.state = State::Idle;
        over
    }

    /// The file an open would replace; none with no file, or a failed
    /// open's words in its place.
    fn replaced(&self, facts: &Facts) -> Option<Replaced> {
        match &self.state {
            State::Open { name } => Some(Replaced {
                name: name.clone(),
                views: Some(facts.views),
            }),
            _ => self.job().map(|job| Replaced {
                name: job.what.name.clone(),
                views: None,
            }),
        }
    }

    // ---------- A file from the device, and the sample ----------

    fn sniffed(
        &mut self,
        open: u64,
        told: Result<Kind, String>,
        corrections: Corrections,
        facts: &Facts,
        out: &mut Out,
    ) {
        if !matches!(&self.beside, Some(Beside::Sniffing { number, .. }) if number.get() == open) {
            return;
        }
        let Some(Beside::Sniffing {
            number,
            name,
            size,
            more,
            from,
            at,
        }) = self.beside.take()
        else {
            return;
        };
        match read_as(&name, size, told, corrections) {
            Ok(Told::As(read)) => {
                let asks = from == Origin::Drop;
                self.take_place(number, name, read, more, from, at, asks, facts, out);
            }
            Ok(Told::Workbook) => {
                self.beside = Some(Beside::Listing {
                    number,
                    name,
                    more,
                    from,
                    at,
                    // The page asked before its dialog of one running then.
                    asks: from == Origin::Drop || !facts.exporting,
                    sheet: None,
                });
                out.push(Effect::List { open });
            }
            Err(text) => {
                out.push(Effect::GiveUp { open, name: None });
                out.push(Effect::Notice { text, error: true });
            }
        }
    }

    fn listed(
        &mut self,
        open: u64,
        told: Result<(String, Corrections), crate::xlsx::Refused>,
        facts: &Facts,
        out: &mut Out,
    ) {
        if !matches!(&self.beside, Some(Beside::Listing { number, .. }) if number.get() == open) {
            return;
        }
        let Some(Beside::Listing {
            number,
            name,
            more,
            from,
            at,
            asks,
            sheet,
        }) = self.beside.take()
        else {
            return;
        };
        match (told, sheet) {
            // The sheet asked for, read as asked: what stops an export asks
            // first, and is sent again whole.
            (Ok(_), Some(what)) if facts.exporting => {
                out.push(Effect::AskExport(Again::Sheet { open, what, at }));
            }
            // Read as its listing says: a header's row nobody asks for now
            // may have been let go.
            (Ok((sheet, corrections)), Some(what)) => {
                out.push(Effect::ClearNotice);
                let what = What {
                    read: ReadAs::Sheet(sheet, corrections),
                    ..*what
                };
                self.begin(Job::new(number, what, at), facts, out);
            }
            (Ok((sheet, corrections)), None) => {
                let read = ReadAs::Sheet(sheet, corrections);
                self.take_place(number, name, read, more, from, at, asks, facts, out);
            }
            (Err(why), _) => {
                out.push(Effect::GiveUp { open, name: None });
                out.push(Effect::Notice {
                    text: why.words(&name),
                    error: true,
                });
            }
        }
    }

    /// A file from the device, known to open, takes the page's file's place,
    /// or asks first where that stops an export and `asks` says it may be one
    /// nothing asked about.
    #[expect(clippy::too_many_arguments, reason = "the choice's own parts, once")]
    fn take_place(
        &mut self,
        number: Open,
        name: String,
        read: ReadAs,
        more: u32,
        from: Origin,
        at: f64,
        asks: bool,
        facts: &Facts,
        out: &mut Out,
    ) {
        if asks && facts.exporting {
            out.push(Effect::AskExport(Again::File {
                open: number.get(),
                more,
                at,
            }));
            return;
        }
        out.push(if more > 0 {
            Effect::Notice {
                text: format!(
                    "Opened {name}, the first of {} files. Tycho shows one file at a time.",
                    more + 1
                ),
                error: false,
            }
        } else {
            Effect::ClearNotice
        });
        let what = What {
            name,
            source: Source::Device,
            read,
            from,
        };
        self.begin(Job::new(number, what, at), facts, out);
    }

    fn sample(&mut self, at: f64, out: &mut Out) {
        // One press downloads it once.
        if self.job().is_some_and(Job::is_sample) {
            return;
        }
        let over = self.clear(out);
        self.let_go_beside(out);
        out.push(Effect::Replace { again: false });
        out.push(Effect::ClearNotice);
        let what = What {
            name: THE_SAMPLE.into(),
            source: Source::Sample,
            read: ReadAs::Parquet,
            from: Origin::Sample,
        };
        let mut job = Job::new(self.numbers.chosen(), what, at);
        job.over = over;
        out.push(Effect::Download { open: job.open() });
        self.state = State::Downloading(job);
    }

    fn downloaded(&mut self, open: u64, got: Result<(), Unfetched>, facts: &Facts, out: &mut Out) {
        if !matches!(&self.state, State::Downloading(job) if job.open() == open) {
            return;
        }
        let Some(mut job) = self.take_job() else {
            return;
        };
        match got {
            Ok(()) => {
                job.what.name = crate::dataset::sample::NAME.into();
                self.begin(job, facts, out);
            }
            Err(why) => {
                out.push(Effect::GiveUp { open, name: None });
                self.state = State::Failed(Unopened {
                    name: THE_SAMPLE.into(),
                    why: Why::Download(why),
                });
            }
        }
    }

    // ---------- An address ----------

    fn address(
        &mut self,
        address: Address,
        from: Origin,
        at: f64,
        through: Through,
        facts: &Facts,
        out: &mut Out,
    ) {
        let replaced = self.replaced(facts);
        let asks = match through {
            Through::Link { .. } if !facts.remote_page => Some(Asks::AllowLink),
            Through::Typed(_) | Through::Pressed(_) if !facts.remote_page => Some(Asks::Allow),
            Through::Link { asks: true } => Some(Asks::OpenLink),
            // An export is asked about first, and the file after.
            Through::Typed(_) if replaced.is_some() && !facts.exporting => Some(Asks::Replace),
            _ => None,
        };
        if let Some(asks) = asks {
            let command = match through {
                Through::Typed(command) => command,
                Through::Pressed(_) | Through::Link { .. } => 0,
            };
            self.asked = Some(Asked {
                asks,
                address,
                from,
                command,
                over: replaced,
            });
            return;
        }
        if facts.exporting {
            // Its command is over by the time it's answered.
            let through = match through {
                Through::Typed(_) => Through::Typed(0),
                other => other,
            };
            out.push(Effect::AskExport(Again::Address {
                address,
                from,
                at,
                through,
            }));
            return;
        }
        self.let_go_beside(out);
        let what = What {
            name: address.name(),
            source: Source::Url(address.clone()),
            read: ReadAs::Parquet,
            from,
        };
        let job = Job::new(self.numbers.chosen(), what, at);
        // A file shown stays until the address reads; with DuckDB down it's
        // held for it, as any open is.
        if let (State::Open { .. }, true, Some(name)) = (&self.state, facts.ready, job.sql_name()) {
            out.push(Effect::ClearRefusal);
            out.push(Effect::Probe {
                open: job.open(),
                name,
                address,
            });
            let command = match through {
                Through::Pressed(command) => command,
                Through::Typed(_) | Through::Link { .. } => 0,
            };
            self.beside = Some(Beside::Probing {
                job: Box::new(job),
                command,
            });
            return;
        }
        out.push(Effect::ClearNotice);
        self.begin(job, facts, out);
    }

    fn ask_pressed(&mut self, facts: &Facts, out: &mut Out) {
        let opens = |asked: &mut Asked| matches!(asked.asks, Asks::OpenLink | Asks::Replace);
        let Some(asked) = self.asked.take_if(opens) else {
            return;
        };
        let through = match asked.asks {
            Asks::Replace => Through::Pressed(asked.command),
            _ => Through::Link { asks: false },
        };
        self.address(asked.address, asked.from, facts.now, through, facts, out);
    }

    fn ask_gone(&mut self, turned_down: bool, facts: &Facts, out: &mut Out) {
        let Some(asked) = self.asked.take() else {
            return;
        };
        out.push(Effect::AskGone);
        if turned_down
            && matches!(asked.asks, Asks::Allow | Asks::Replace)
            && asked.over.is_some()
            && let Some(kept) = self.replaced(facts)
        {
            out.push(Effect::SayTurnedDown {
                line: remote::kept_over(&asked.address.name(), &kept.name, kept.views.is_none()),
                command: asked.command,
            });
        }
    }

    fn probed(&mut self, open: u64, answer: Result<Footer, Failure>, facts: &Facts, out: &mut Out) {
        if !matches!(&self.beside, Some(Beside::Probing { job, .. }) if job.open() == open) {
            return;
        }
        let Some(Beside::Probing { mut job, command }) = self.beside.take() else {
            return;
        };
        // Lost with DuckDB, its registration went with it, whatever it says.
        let answer = if job.lost { Err(Failure::Down) } else { answer };
        match answer {
            // One started since: its host is asked again after the answer.
            Ok(_) if facts.exporting => {
                out.push(Effect::GiveUp {
                    open,
                    name: job.dropped(),
                });
                if let Source::Url(address) = job.what.source {
                    out.push(Effect::AskExport(Again::Address {
                        address,
                        from: job.what.from,
                        at: job.at,
                        through: Through::Pressed(command),
                    }));
                }
            }
            Ok(footer) => {
                job.footer = Some(footer);
                self.begin(*job, facts, out);
            }
            Err(failure) => {
                out.push(Effect::GiveUp { open, name: None });
                let kept = match &self.state {
                    State::Open { name } => name.as_str(),
                    _ => "",
                };
                let host = job.address().map(Address::host).unwrap_or_default();
                if let Some(line) = kept_line(failure, &job.what.name, &host, kept) {
                    out.push(Effect::SayKept { line, command });
                }
            }
        }
    }

    // ---------- The page's file, opening ----------

    /// `job` takes the page's file's place: held where the engine takes no
    /// file, refused where its worker is held, else begun, from what its
    /// host said where it was asked already.
    fn begin(&mut self, mut job: Job, facts: &Facts, out: &mut Out) {
        job.over |= self.clear(out);
        let open = job.open();
        let refused = self.stalled.as_ref().filter(|_| facts.ready);
        if let Some(stalled) = refused {
            let why = Why::Refused {
                host: stalled.host.clone(),
                why: Refused::Stalled,
            };
            out.push(Effect::Replace { again: false });
            out.push(Effect::GiveUp { open, name: None });
            out.push(Effect::ClearNotice);
            self.state = State::Failed(Unopened {
                name: job.what.name,
                why,
            });
            return;
        }
        out.push(Effect::Replace {
            again: job.number.is_again(),
        });
        out.push(Effect::Keep {
            open,
            what: job.what.clone(),
        });
        if !facts.ready {
            job.footer = None;
            self.state = State::Held(job);
            return;
        }
        out.push(Effect::Started { at: job.at });
        match (job.footer, job.sql_name()) {
            (Some(_), _) => self.ask_footer(job, facts, out),
            (None, Some(name)) => {
                out.push(Effect::Register {
                    open,
                    name,
                    source: job.what.source.clone(),
                });
                self.state = State::Registering(job);
            }
            (None, None) => self.start_read(job, facts, out),
        }
    }

    fn registered(
        &mut self,
        open: u64,
        answer: Result<Option<Footer>, Failure>,
        facts: &Facts,
        out: &mut Out,
    ) {
        if !self.awaits(open, |state| matches!(state, State::Registering(_))) {
            return;
        }
        let Some(mut job) = self.take_job() else {
            return;
        };
        match answer {
            Ok(Some(footer)) => {
                job.footer = Some(footer);
                self.ask_footer(job, facts, out);
            }
            Ok(None) => self.start_read(job, facts, out),
            Err(Failure::Down) => {
                job.lose();
                self.state = State::Registering(job);
            }
            Err(failure) => self.fail(job, failure, out),
        }
    }

    /// The footer's read is asked of the ledger; its one deadline runs from
    /// the first ask.
    fn ask_footer(&mut self, mut job: Job, facts: &Facts, out: &mut Out) {
        if let (Some(address), Some(footer)) = (job.address().cloned(), job.footer) {
            job.deadline
                .get_or_insert_with(|| Deadline::reading(facts.now, footer.length));
            out.push(Effect::AskFooter {
                open: job.open(),
                address,
                footer,
            });
        }
        self.state = State::Asking(job);
    }

    fn footer_answered(&mut self, open: u64, granted: bool, facts: &Facts, out: &mut Out) {
        if !self.awaits(open, |state| matches!(state, State::Asking(_))) {
            return;
        }
        if granted {
            let Some(job) = self.take_job() else { return };
            self.start_read(job, facts, out);
        } else if let State::Asking(job) = &mut self.state
            && let Some(deadline) = &mut job.deadline
        {
            deadline.pause(facts.now);
        }
    }

    fn footer_pressed(&mut self, allow: bool, facts: &Facts, out: &mut Out) {
        if !matches!(self.state, State::Asking(_)) {
            return;
        }
        if !allow {
            return self.close(out);
        }
        // Lost with DuckDB: what was allowed is the ledger's, for its next.
        if self.job().is_some_and(|job| job.lost) {
            return;
        }
        let Some(mut job) = self.take_job() else {
            return;
        };
        if let Some(deadline) = &mut job.deadline {
            deadline.resume(facts.now);
        }
        self.ask_footer(job, facts, out);
    }

    fn start_read(&mut self, job: Job, facts: &Facts, out: &mut Out) {
        let open = job.open();
        out.push(Effect::Read {
            open,
            name: job.sql_name(),
            read: job.what.read.clone(),
        });
        if let Some(ms) = job.deadline.and_then(|deadline| deadline.left(facts.now)) {
            out.push(Effect::Wake { open, ms });
        }
        self.state = State::Reading(job);
    }

    fn woke(&mut self, open: u64, facts: &Facts, out: &mut Out) {
        if !self.awaits(open, |state| matches!(state, State::Reading(_))) {
            return;
        }
        let left = self
            .job()
            .and_then(|job| job.deadline)
            .and_then(|deadline| deadline.left(facts.now));
        match left {
            Some(ms) if ms > 0.0 => out.push(Effect::Wake { open, ms }),
            Some(_) => {
                let Some(job) = self.take_job() else { return };
                let held = job.address().map(Address::host).zip(job.dropped());
                self.fail(job, Failure::Told(Refused::Stalled), out);
                // The worker is still in the read: every open waits behind
                // it, so each is refused until it lets go.
                if let Some((host, name)) = held {
                    self.holds += 1;
                    let hold = self.holds;
                    self.stalled = Some(Stalled { hold, host });
                    out.push(Effect::Free { hold, name });
                }
            }
            None => {}
        }
    }

    fn read(&mut self, open: u64, answer: Result<(), Failure>, out: &mut Out) {
        if !self.awaits(open, |state| matches!(state, State::Reading(_))) {
            return;
        }
        let Some(mut job) = self.take_job() else {
            return;
        };
        match answer {
            Ok(()) => {
                self.state = State::Open {
                    name: job.what.name.clone(),
                };
                out.push(Effect::Show(Box::new(File {
                    open,
                    sql_name: job.sql_name(),
                    what: job.what,
                    at: job.at,
                })));
            }
            Err(Failure::Down) => {
                job.lose();
                self.state = State::Reading(job);
            }
            Err(failure) => self.fail(job, failure, out),
        }
    }

    /// Whether the page's file waits on `open`'s answer, in a state `is`,
    /// not lost with DuckDB.
    fn awaits(&self, open: u64, is: impl Fn(&State) -> bool) -> bool {
        is(&self.state)
            && self
                .job()
                .is_some_and(|job| job.open() == open && !job.lost)
    }

    /// `job` didn't open: a file its first chunk refuses is said in the
    /// notice, the first screen as it was; anything else on the first
    /// screen. Nothing of it is kept.
    fn fail(&mut self, job: Job, failure: Failure, out: &mut Out) {
        out.push(Effect::GiveUp {
            open: job.open(),
            name: None,
        });
        out.push(Effect::MarkFailed { at: job.at });
        out.push(Effect::ForgetKept);
        let host = job.address().map(Address::host);
        let name = job.what.name;
        let why = match (failure, host) {
            (Failure::Engine(message), _) => match first_chunk(&job.what.read, &name, message) {
                Ok(words) => Why::Words(words),
                Err(refusal) => {
                    out.push(Effect::Notice {
                        text: refusal,
                        error: true,
                    });
                    self.state = State::Idle;
                    return;
                }
            },
            (Failure::Host(refusal), Some(host)) => Why::Refused {
                host,
                why: Refused::Host(refusal),
            },
            (Failure::Told(why), Some(host)) => Why::Refused { host, why },
            (Failure::TooLarge(words), Some(_)) => Why::TooLarge(words),
            (Failure::TooLarge(words), None) => Why::Words(words),
            // An address's alone; a file from the device has no host.
            (Failure::Host(_) | Failure::Told(_) | Failure::Down, _) => Why::Words(String::new()),
        };
        out.push(Effect::ClearNotice);
        self.state = State::Failed(Unopened { name, why });
    }

    // ---------- Its ends from outside ----------

    fn cancel(&mut self, out: &mut Out) {
        if matches!(
            self.beside,
            Some(Beside::Probing { .. } | Beside::Listing { .. })
        ) {
            self.let_go_beside(out);
        } else if self.job().is_some() {
            self.close(out);
        }
    }

    fn close(&mut self, out: &mut Out) {
        self.clear(out);
        out.push(Effect::Replace { again: false });
        out.push(Effect::ClearNotice);
    }

    fn failed_stalled(&self) -> bool {
        matches!(
            &self.state,
            State::Failed(Unopened {
                why: Why::Refused {
                    why: Refused::Stalled,
                    ..
                },
                ..
            })
        )
    }

    /// The worker let go of the read `hold`: a refusal that said "Restart
    /// DuckDB" of it says its host's silence alone.
    fn freed(&mut self, hold: u32) {
        let let_go = self.stalled.take_if(|stalled| stalled.hold == hold);
        if let_go.is_some()
            && self.failed_stalled()
            && let State::Failed(Unopened {
                why: Why::Refused { why, .. },
                ..
            }) = &mut self.state
        {
            *why = Refused::LetGo;
        }
    }
}

/// What a file's first and last bytes say of how it's read.
enum Told {
    As(ReadAs),
    /// By a sheet of it, once they're listed.
    Workbook,
}

/// What the file named `name`, of `size` bytes, is read as, by what its
/// first and last bytes `told`; or why it isn't opened, in words.
fn read_as(
    name: &str,
    size: u64,
    told: Result<Kind, String>,
    corrections: Corrections,
) -> Result<Told, String> {
    let kind = told.map_err(|error| format!("Couldn't read {name}: {error}"))?;
    if let Some(refusal) = crate::files::refusal(name, kind) {
        return Err(refusal);
    }
    let (read, format) = match kind {
        Kind::Csv => (Told::As(ReadAs::Csv(corrections)), Format::Csv),
        Kind::JsonLines => (Told::As(ReadAs::JsonLines), Format::JsonLines),
        Kind::Workbook => (Told::Workbook, Format::Workbook),
        // Every other kind was refused.
        _ => (Told::As(ReadAs::Parquet), Format::Parquet),
    };
    match crate::limits::too_large(name, size, format) {
        Some(refusal) => Err(refusal),
        None => Ok(read),
    }
}

/// What DuckDB's `message` over a file's first read says: why it couldn't
/// open, after "Couldn't open {name}: ", or the file's refusal, whole.
fn first_chunk(read: &ReadAs, name: &str, message: String) -> Result<String, String> {
    use crate::jsonl::FirstFailed;
    match read {
        ReadAs::Parquet => Ok(message),
        ReadAs::JsonLines => match crate::jsonl::first_failed(name, &message) {
            FirstFailed::Refused(refusal) => Err(refusal),
            FirstFailed::Failed(why) => Ok(why),
        },
        ReadAs::Csv(_) if crate::csv::not_utf8(&message) => {
            Err(crate::files::not_utf8_refusal(name, false))
        }
        ReadAs::Sheet(..) if crate::xlsx::is_refusal(name, &message) => Err(message),
        ReadAs::Sheet(..) => Ok(message),
        // The load's own: a file cut before its first record ends.
        ReadAs::Csv(_) if message.starts_with(name) => Err(message),
        ReadAs::Csv(_) => Ok(message),
    }
}

/// What the notice says of an address refused over `kept`, the file shown;
/// nothing where DuckDB went down, which the recovery says.
fn kept_line(failure: Failure, name: &str, host: &str, kept: &str) -> Option<String> {
    let why = match failure {
        Failure::Down => return None,
        Failure::Engine(words) => {
            let title = format!("Couldn't open {name}: {words}");
            return Some(remote::kept_open(&title, "", kept));
        }
        Failure::TooLarge(words) => return Some(remote::kept_open(&words, "", kept)),
        Failure::Host(refusal) => Refused::Host(refusal),
        Failure::Told(why) => why,
    };
    let line = remote::refusal(why, host, name, false);
    Some(remote::kept_open(&line.title, &line.detail, kept))
}

#[cfg(test)]
mod model;
#[cfg(test)]
mod tests;
