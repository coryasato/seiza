//! The open's machine's model test: random sequences of what the visitor,
//! the browser, a file's host, DuckDB, and an export do (`Do`), sent to a
//! [`Machine`] while a fake workbench carries out its effects and answers
//! them as the real one would ([`Model`]), with what must hold checked as
//! each effect comes out and after every event ([`Model::check`]).
//!
//! Its DuckDB is small, and its own: the rows' model's knows no sniff and
//! no registration of a new file, and this one knows no view. It loads,
//! stops, and starts again; it holds the names registered with it; and a
//! host's stalled read holds its worker, which then answers nothing. Its
//! host answers, refuses, never answers (the page's own wait says so), or
//! answers and then stalls. The recovery is the part of it an open meets: a
//! file DuckDB had in its first read when it stopped is closed, or, the
//! visitor's own restart, opened anew once DuckDB is up.
//!
//! A sequence is plain data, made from a seed ([`sequence`]) and defined
//! whatever came before it, so one that fails is shortened by deleting its
//! events one at a time while it still fails ([`shorten`]), and printed as
//! a test to paste below ([`pasted`]). Every sequence ends with a drain:
//! DuckDB up, every question answered, and everything awaited, until
//! nothing is left.
//!
//! What is held of every sequence:
//!
//! - **An open's number is given once, and ends once:** shown, given up, or
//!   held behind an export's question. Nothing is sent for it after, and
//!   the holder has a file, a task, or a registration only of the open
//!   under way and the choice beside it.
//! - **One deadline an open:** an address DuckDB is reading has exactly one
//!   wake out, and is given up when the time it was read for, none of the
//!   visitor's, is all it was allowed.
//! - **Every address registered is dropped or owned:** by the choice beside,
//!   the open under way, the file shown, or the stalled read that holds it.
//! - **An address goes with its own file:** what is shown and what is kept
//!   to open again have the address chosen under their number, or none.
//! - **A choice that ends beside the file changes nothing of it,** and of
//!   the choices, a newer one is never replaced by an older.
//! - **Nothing reaches DuckDB while it is down,** nor for an open it was
//!   lost under; and no open begins over an export that would ask first.
//! - **Nothing is left waiting** once everything is answered.
//!
//! `cargo test -p tycho opening::model` runs [`COUNT`] seeds from 1;
//! `OPENING_MODEL_SEED` and `OPENING_MODEL_COUNT` set the first and how
//! many.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Once;

use super::*;

/// The seeds an ordinary run tries.
const COUNT: u64 = 3_000;
/// Events a sequence.
const LENGTH: u64 = 80;
/// Addresses to choose from.
const ADDRESSES: u8 = 3;

/// One thing that happens. Awaited answers are picked by their place
/// (modulo how many there are), and how they answer by a number each kind
/// of answer reads its own way.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Do {
    /// A file dropped (`true`) or picked.
    Choose(bool),
    Sample,
    /// One of the addresses, through a box, or a link that asks or not.
    Address(u8, u8),
    /// "Open the file" in the ask.
    Press,
    /// The ask let go: turned down, or its text edited.
    AskGone(bool),
    /// The n-th answer awaited, given as the n-th way it can answer.
    Answer(usize, u8),
    /// The footer's box pressed.
    Footer(bool),
    /// Seconds pass.
    Wait(u8),
    Cancel,
    CloseFile,
    /// The open CSV read anew under another delimiter.
    Anew,
    /// Another sheet of the workbook shown asked for.
    Sheet,
    /// An export starts being written.
    Export,
    /// "Stop it?" answered, or the export ended by itself.
    ExportEnds(bool),
    /// DuckDB stops: `true`, what it was asked fails first.
    EngineStops(bool),
    /// "Restart DuckDB".
    Restart(bool),
    EngineUp,
}

impl Do {
    fn word(self) -> &'static str {
        match self {
            Do::Choose(_) => "choose",
            Do::Sample => "sample",
            Do::Address(..) => "address",
            Do::Press => "press",
            Do::AskGone(_) => "ask_gone",
            Do::Answer(..) => "answer",
            Do::Footer(_) => "footer",
            Do::Wait(_) => "wait",
            Do::Cancel => "cancel",
            Do::CloseFile => "close",
            Do::Anew => "anew",
            Do::Sheet => "sheet",
            Do::Export => "export",
            Do::ExportEnds(_) => "export_ends",
            Do::EngineStops(_) => "down",
            Do::Restart(_) => "restart",
            Do::EngineUp => "up",
        }
    }
}

/// What the machine waits on the workbench for.
#[derive(Debug, Clone, PartialEq)]
enum Await {
    Sniff,
    /// A workbook's sheets.
    List,
    Download,
    Probe,
    Register,
    Read,
    /// The stalled read's name let go, under its hold.
    Free(u32, String),
}

impl Await {
    /// DuckDB's: fails as it stops, and waits behind a stalled read.
    fn duckdb(&self) -> bool {
        !matches!(self, Await::Sniff | Await::List | Await::Download)
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Awaited {
    open: u64,
    what: Await,
    /// Sent to a DuckDB that stopped since: it can only fail, down, and
    /// may after anything else has happened.
    dead: bool,
}

/// What the fake workbench has of an open.
#[derive(Debug, Clone)]
struct Run {
    /// Its address, once it's known to have one.
    address: Option<Address>,
    dropped: bool,
    /// The deadline's time, by the first footer its host claimed, and the
    /// time DuckDB has read it for.
    allowed: Option<f64>,
    read_for: f64,
}

/// How often each end was reached, so a generator that stops reaching one
/// is seen.
#[derive(Debug, Default, Clone, Copy)]
struct Tally {
    shown: u64,
    listed: u64,
    unlisted: u64,
    shown_addresses: u64,
    refused: u64,
    failed: u64,
    kept: u64,
    stalled: u64,
    refused_stalled: u64,
    let_go: u64,
    held: u64,
    lost: u64,
    anew: u64,
    sheets: u64,
    sheets_shown: u64,
    asked_export: u64,
    turned_down: u64,
    footers_asked: u64,
}

struct Model {
    machine: Machine,
    remote_page: bool,
    ready: bool,
    exporting: bool,
    now: f64,
    runs: BTreeMap<u64, Run>,
    given: BTreeSet<u64>,
    ended: BTreeSet<u64>,
    /// The addresses' names DuckDB has or is asked to, and whose they are.
    names: BTreeMap<String, u64>,
    awaiting: Vec<Awaited>,
    /// Each wake out: its open, and when.
    wakes: Vec<(u64, f64)>,
    /// The ledger is asked for this open's footer, then the visitor.
    ledger: Option<u64>,
    footer: Option<u64>,
    /// Addresses whose footer was allowed.
    allowed: Vec<Address>,
    /// A host's stalled read holds DuckDB's worker.
    stuck: bool,
    file: Option<File>,
    kept: Option<(u64, What)>,
    /// Held behind the export's question.
    question: Option<Again>,
    /// The visitor's restart opens the kept file anew once DuckDB is up.
    reopen: bool,
    /// The newest choice shown.
    newest: u64,
    /// The place an open took was an open file's.
    over: bool,
    tally: Tally,
}

fn address_of(at: u8) -> Address {
    let name = ["a", "b", "c"][usize::from(at % ADDRESSES)];
    Address::parse(&format!("https://{name}.example/{name}.parquet")).expect("an address")
}

impl Model {
    fn new(remote_page: bool) -> Self {
        Self {
            machine: Machine::default(),
            remote_page,
            // The page paints before the engine loads.
            ready: false,
            exporting: false,
            now: 0.0,
            runs: BTreeMap::new(),
            given: BTreeSet::new(),
            ended: BTreeSet::new(),
            names: BTreeMap::new(),
            awaiting: Vec::new(),
            wakes: Vec::new(),
            ledger: None,
            footer: None,
            allowed: Vec::new(),
            stuck: false,
            file: None,
            kept: None,
            question: None,
            reopen: false,
            newest: 0,
            over: false,
            tally: Tally::default(),
        }
    }

    /// Every event, then the drain, then what must hold at rest: what was
    /// reached.
    fn always(remote_page: bool, events: &[Do]) -> Tally {
        let mut model = Model::new(remote_page);
        for (at, event) in events.iter().enumerate() {
            let held = catch_unwind(AssertUnwindSafe(|| {
                model.event(*event);
                model.check();
            }));
            if let Err(panic) = held {
                panic!("at {at} ({event:?}): {}", said(&*panic));
            }
        }
        model.drain();
        model.tally
    }

    fn facts(&self) -> Facts {
        Facts {
            ready: self.ready,
            exporting: self.exporting,
            remote_page: self.remote_page,
            views: 1,
            now: self.now,
        }
    }

    // ---------- What happens ----------

    fn send(&mut self, event: Event) {
        // An answer that ends a choice beside the file changes nothing of it.
        let beside = match &event {
            Event::Sniffed { told, .. } => {
                matches!(told, Err(_) | Ok(Kind::Workbook | Kind::Empty))
            }
            Event::Listed { told, .. } => told.is_err(),
            Event::Probed { answer, .. } => answer.is_err(),
            _ => false,
        };
        // What would stop an export asks before it begins.
        let asks = matches!(event, Event::Address { .. } | Event::Probed { .. })
            || matches!(&event, Event::Sniffed { open, .. } | Event::Listed { open, .. }
                if self.runs.get(open).is_some_and(|run| run.dropped));
        let (before, asks) = (
            format!("{:?}", self.machine.state()),
            asks && self.exporting,
        );
        let place = self.place();
        let facts = self.facts();
        let effects = self.machine.handle(event, &facts);
        if beside {
            assert_eq!(
                before,
                format!("{:?}", self.machine.state()),
                "a choice that ended beside the file changed it"
            );
        }
        let replaces = |effect: &Effect| matches!(effect, Effect::Replace { .. });
        if beside || asks {
            assert!(
                !effects.iter().any(replaces),
                "the file was replaced: {effects:?}"
            );
        }
        self.carry(place, effects);
    }

    /// Whether what the page shows is an open file, or an open that took
    /// one's place.
    fn place(&self) -> bool {
        self.file.is_some() || (self.machine.job().is_some() && self.over)
    }

    fn event(&mut self, event: Do) {
        match event {
            Do::Choose(dropped) => self.choose(dropped),
            Do::Sample => {
                // The page asks of an export before it presses.
                if !self.exporting {
                    self.send(Event::Sample { at: self.now });
                }
            }
            Do::Address(at, through) => {
                let through = match through % 4 {
                    0 | 1 => Through::Typed(7),
                    2 => Through::Link { asks: true },
                    _ => Through::Link { asks: false },
                };
                self.address(address_of(at), through);
            }
            Do::Press => self.send(Event::AskPressed),
            Do::AskGone(turned_down) => self.send(Event::AskGone { turned_down }),
            Do::Answer(at, how) => {
                // Behind a stalled read nothing of DuckDB's answers but the
                // read itself, let go.
                let able: Vec<usize> = (0..self.awaiting.len())
                    .filter(|at| {
                        let Awaited { what, dead, .. } = &self.awaiting[*at];
                        !self.stuck || *dead || !what.duckdb() || matches!(what, Await::Free(..))
                    })
                    .collect();
                if !able.is_empty() {
                    self.answer(able[at % able.len()], how);
                }
            }
            Do::Footer(allow) => {
                // The box is drawn while the ledger asks.
                if let Some(open) = self.footer.take() {
                    if allow && let Some(address) = self.runs[&open].address.clone() {
                        self.allowed.push(address);
                    }
                    self.send(Event::FooterPressed { allow });
                }
            }
            Do::Wait(seconds) => self.wait(f64::from(seconds) * 1_000.0),
            Do::Cancel => self.send(Event::Cancel),
            Do::CloseFile => {
                // Closing an exporting view's file asks on the page.
                if !self.exporting {
                    self.send(Event::CloseFile);
                }
            }
            Do::Anew => {
                let csv = self
                    .file
                    .as_ref()
                    .filter(|file| matches!(file.what.read, ReadAs::Csv(_)))
                    .map(|file| file.what.clone());
                if let Some(what) = csv.filter(|_| self.ready && !self.exporting) {
                    self.anew(what, true);
                }
            }
            Do::Sheet => {
                let shown = self
                    .file
                    .as_ref()
                    .filter(|file| matches!(file.what.read, ReadAs::Sheet(..)))
                    .map(|file| file.what.clone());
                if let Some(what) = shown.filter(|_| self.ready) {
                    self.sheet(what);
                }
            }
            Do::Export => {
                self.exporting |= self.ready && self.file.is_some();
            }
            Do::ExportEnds(yes) => {
                self.exporting = false;
                match self.question.take().filter(|_| yes) {
                    Some(Again::File { .. }) => self.choose(true),
                    Some(Again::Sheet { what, .. }) => {
                        // Asked again only of the workbook still shown.
                        if self.ready && self.file.is_some() {
                            self.sheet(*what);
                        }
                    }
                    Some(Again::Address {
                        address, through, ..
                    }) => self.address(address, through),
                    None => {}
                }
            }
            Do::EngineStops(early) => self.stop(early, false),
            Do::Restart(early) => {
                if self.ready {
                    self.send(Event::Restarting);
                    self.stop(early, true);
                }
            }
            Do::EngineUp => {
                if self.ready {
                    return;
                }
                self.ready = true;
                self.send(Event::EngineReady);
                if std::mem::take(&mut self.reopen)
                    && let Some((_, what)) = self.kept.clone()
                {
                    self.anew(what, false);
                }
            }
        }
    }

    fn choose(&mut self, dropped: bool) {
        let from = if dropped { Origin::Drop } else { Origin::Pick };
        let place = self.place();
        let (open, effects) = self.machine.chosen("d.csv".into(), 10, 0, from, self.now);
        self.give(open, None, dropped);
        self.carry(place, effects);
    }

    fn address(&mut self, address: Address, through: Through) {
        self.send(Event::Address {
            address,
            from: Origin::Typed,
            at: self.now,
            through,
        });
    }

    /// Another sheet of `what`'s workbook, or the same one read otherwise.
    fn sheet(&mut self, mut what: What) {
        self.tally.sheets += 1;
        let corrections = Corrections {
            header: Some((self.tally.sheets % 3) as u32),
            ..Corrections::default()
        };
        what.read = ReadAs::Sheet("March".into(), corrections);
        let place = self.place();
        let (open, effects) = self.machine.sheet(what, self.now);
        self.give(open, None, false);
        self.carry(place, effects);
    }

    fn anew(&mut self, what: What, corrected: bool) {
        self.tally.anew += 1;
        let place = self.place();
        let address = match &what.source {
            Source::Url(address) => Some(address.clone()),
            _ => None,
        };
        let facts = self.facts();
        let (open, effects) = self.machine.anew(what, corrected, self.now, &facts);
        self.give(open, address, false);
        self.carry(place, effects);
    }

    fn give(&mut self, open: u64, address: Option<Address>, dropped: bool) {
        assert!(self.given.insert(open), "number {open} was given twice");
        let run = Run {
            address,
            dropped,
            allowed: None,
            read_for: 0.0,
        };
        self.runs.insert(open, run);
    }

    /// DuckDB goes, its names and its stalled read with it: what it was
    /// asked fails before its stop is heard (`early`), or later, as an
    /// answer awaited.
    fn stop(&mut self, early: bool, by_visitor: bool) {
        if !self.ready {
            // A start that failed: a file held stays held.
            self.send(Event::EngineDown);
            return;
        }
        self.ready = false;
        self.exporting = false;
        self.question = None;
        self.stuck = false;
        self.names.clear();
        self.awaiting
            .retain(|awaited| !matches!(awaited.what, Await::Free(..)));
        for awaited in &mut self.awaiting {
            awaited.dead |= awaited.what.duckdb();
        }
        if early {
            while let Some(at) = self.awaiting.iter().position(|awaited| awaited.dead) {
                self.answer(at, 0);
            }
        }
        self.send(Event::EngineDown);
        // The recovery's: what DuckDB had in its first read closes, or is
        // opened anew after the visitor's own restart.
        if self.machine.in_engine() {
            self.tally.lost += 1;
            if by_visitor {
                self.reopen = true;
            } else {
                self.send(Event::Closed);
            }
        }
    }

    /// `open`'s `what`, sent to a DuckDB that stopped, fails.
    fn fails_down(&mut self, open: u64, what: &Await) {
        self.send(match what {
            Await::Probe => Event::Probed {
                open,
                answer: Err(Failure::Down),
            },
            Await::Register => Event::Registered {
                open,
                answer: Err(Failure::Down),
            },
            _ => Event::Read {
                open,
                answer: Err(Failure::Down),
            },
        });
    }

    /// `ms` pass, each wake answered at its time.
    fn wait(&mut self, ms: f64) {
        let until = self.now + ms;
        loop {
            let next = (0..self.wakes.len())
                .filter(|at| self.wakes[*at].1 <= until)
                .min_by(|a, b| self.wakes[*a].1.total_cmp(&self.wakes[*b].1));
            let Some(at) = next else { break };
            let (open, due) = self.wakes.remove(at);
            self.pass(due);
            self.send(Event::Woke { open });
        }
        self.pass(until);
    }

    fn pass(&mut self, until: f64) {
        let passed = (until - self.now).max(0.0);
        // One lost with DuckDB is read no more.
        if self.ready
            && let State::Reading(job) = self.machine.state()
            && let Some(run) = self.runs.get_mut(&job.open())
        {
            run.read_for += passed;
        }
        self.now = self.now.max(until);
    }

    fn answer(&mut self, at: usize, how: u8) {
        let Awaited { open, what, dead } = self.awaiting.remove(at);
        if dead {
            return self.fails_down(open, &what);
        }
        let address = self.runs.get(&open).and_then(|run| run.address.clone());
        match what {
            Await::Sniff => {
                let told = match how % 8 {
                    0 | 1 => Ok(Kind::Parquet),
                    2 => Ok(Kind::Workbook),
                    3 | 4 => Ok(Kind::Csv),
                    5 => Ok(Kind::JsonLines),
                    6 => Err("it couldn't be read".to_owned()),
                    _ => Ok(Kind::Empty),
                };
                self.tally.refused += u64::from(how % 8 > 5);
                // A kind that's refused is an answer, read by the machine.
                self.send(Event::Sniffed {
                    open,
                    told,
                    corrections: Corrections::default(),
                });
            }
            Await::List => {
                use crate::xlsx::Refused as Why;
                let told = match how % 4 {
                    0 => Ok(("Orders".to_owned(), Corrections::default())),
                    // A link's sheet, or a kept one, read its own way.
                    1 => {
                        let header = Some((how % 5) as u32);
                        let read = Corrections {
                            header,
                            ..Corrections::default()
                        };
                        Ok(("March".to_owned(), read))
                    }
                    2 => Err(Why::Password),
                    _ => Err(Why::Unfetched),
                };
                self.tally.listed += u64::from(told.is_ok());
                self.tally.unlisted += u64::from(told.is_err());
                self.send(Event::Listed { open, told });
            }
            Await::Download => {
                let got = if how.is_multiple_of(5) {
                    Err(Unfetched::Network)
                } else {
                    Ok(())
                };
                self.send(Event::Downloaded { open, got });
            }
            Await::Probe | Await::Register => {
                let footer = |length| Footer {
                    size: 1_000_000_000,
                    length,
                };
                let failure = match how % 8 {
                    0..=4 => None,
                    5 => Some(Failure::Host(Refusal::Status(403))),
                    // Never answered: the page's own wait says so.
                    6 => Some(Failure::Host(Refusal::TimedOut)),
                    _ => Some(Failure::Told(Refused::NotParquet)),
                };
                // A dropped file's registration fails as DuckDB says.
                let failure = match (&address, failure) {
                    (None, Some(_)) => Some(Failure::Engine("no".into())),
                    (_, failure) => failure,
                };
                if failure.is_some() {
                    // A failed answer leaves no name.
                    self.names.retain(|_, of| *of != open);
                }
                // Past the line, it's asked about.
                let footer = footer(if how % 8 == 4 { 50_000_000 } else { 400 });
                self.send(if what == Await::Probe {
                    Event::Probed {
                        open,
                        answer: failure.map_or(Ok(footer), Err),
                    }
                } else {
                    let said = address.is_some().then_some(footer);
                    Event::Registered {
                        open,
                        answer: failure.map_or(Ok(said), Err),
                    }
                });
            }
            Await::Read => {
                let failure = match (how % 8, &address) {
                    (0..=4, _) => None,
                    // The host answered, then stalls: the read stays out,
                    // the worker held with it.
                    (5 | 6, Some(_)) => {
                        self.stuck = true;
                        self.awaiting.push(Awaited { open, what, dead });
                        return;
                    }
                    (_, Some(_)) => Some(Failure::Told(Refused::LetGo)),
                    (5, None) => Some(Failure::Engine("d.csv ends too early".into())),
                    (_, None) => Some(Failure::Engine("no memory".into())),
                };
                if failure.is_some() {
                    self.names.retain(|_, of| *of != open);
                }
                let answer = failure.map_or(Ok(()), Err);
                self.send(Event::Read { open, answer });
            }
            Await::Free(hold, name) => {
                self.stuck = false;
                self.names.remove(&name);
                let held = self.machine.stalled.is_some();
                self.send(Event::Freed { hold });
                let let_go = held && self.machine.stalled.is_none();
                self.tally.let_go += u64::from(let_go);
            }
        }
    }

    // ---------- What the workbench does ----------

    /// The machine's effects, in order; `place`, whether a file's place was
    /// there to take.
    fn carry(&mut self, place: bool, effects: Vec<Effect>) {
        for effect in effects {
            self.effect(place, effect);
        }
        assert!(self.awaiting.len() < 12, "answers pile up");
        // The ledger answers at once, after the effects.
        if let Some(open) = self.ledger.take()
            && let Some(run) = self.runs.get(&open)
            && let Some(address) = run.address.clone()
        {
            let small = run
                .allowed
                .is_some_and(|ms| ms < f64::from(remote::WAIT_MS) + 1_000.0);
            let granted = small || self.allowed.contains(&address);
            if !granted {
                self.footer = Some(open);
                self.tally.footers_asked += 1;
            }
            self.send(Event::FooterAnswered { open, granted });
        }
    }

    fn live(&self, open: u64, sent: &str) {
        assert!(
            self.runs.contains_key(&open),
            "{sent} for number {open}, which ended"
        );
    }

    fn to_duckdb(&self, open: u64, sent: &str) {
        self.live(open, sent);
        assert!(self.ready, "{sent} with DuckDB down");
    }

    fn effect(&mut self, place: bool, effect: Effect) {
        let awaits = |open, what| Awaited {
            open,
            what,
            dead: false,
        };
        match effect {
            Effect::Sniff { open } => {
                self.live(open, "a sniff");
                self.awaiting.push(awaits(open, Await::Sniff));
            }
            Effect::List { open } => {
                self.live(open, "a listing");
                self.awaiting.push(awaits(open, Await::List));
            }
            Effect::Download { open } => {
                self.give(open, None, false);
                self.awaiting.push(awaits(open, Await::Download));
            }
            Effect::Probe {
                open,
                name,
                address,
            } => {
                assert!(self.file.is_some(), "a probe over no file");
                self.give(open, Some(address), false);
                self.to_duckdb(open, "a probe");
                self.register(open, name);
                self.awaiting.push(awaits(open, Await::Probe));
            }
            Effect::Replace { .. } => {
                self.close_file();
                self.kept = None;
                self.reopen = false;
                self.exporting = false;
                self.question = None;
                self.over = place;
            }
            Effect::Keep { open, what } => {
                // An address opened straight is first heard of here.
                if !self.given.contains(&open) {
                    let Source::Url(address) = &what.source else {
                        panic!("number {open} came from nowhere");
                    };
                    self.give(open, Some(address.clone()), false);
                }
                self.live(open, "a file kept");
                self.owns_address(open, &what);
                self.kept = Some((open, what));
            }
            Effect::ForgetKept => self.kept = None,
            Effect::Started { .. } => assert!(self.ready, "a start with DuckDB down"),
            Effect::Register { open, name, source } => {
                self.to_duckdb(open, "a registration");
                if matches!(source, Source::Url(_)) {
                    self.register(open, name);
                }
                self.awaiting.push(awaits(open, Await::Register));
            }
            Effect::AskFooter {
                open,
                address,
                footer,
            } => {
                self.to_duckdb(open, "a footer");
                let run = self.runs.get_mut(&open).expect("a run");
                assert_eq!(run.address.as_ref(), Some(&address), "another's address");
                let ms =
                    f64::from(remote::WAIT_MS) + footer.length as f64 / remote::FOOTER_BYTES_PER_MS;
                run.allowed.get_or_insert(ms);
                self.ledger = Some(open);
            }
            Effect::Read { open, name, .. } => {
                self.to_duckdb(open, "a read");
                if self.runs[&open].address.is_some() {
                    let name = name.expect("an address's name");
                    assert_eq!(self.names.get(&name), Some(&open), "a name DuckDB lacks");
                }
                self.awaiting.push(awaits(open, Await::Read));
            }
            Effect::Wake { open, ms } => {
                self.live(open, "a wake");
                assert!(ms > 0.0, "a wake for a time gone");
                self.wakes.push((open, self.now + ms));
            }
            Effect::Show(file) => {
                self.end(file.open);
                self.tally.shown += 1;
                let asked = matches!(&file.what.read, ReadAs::Sheet(sheet, _) if sheet == "March");
                self.tally.sheets_shown += u64::from(asked);
                self.tally.shown_addresses += u64::from(matches!(file.what.source, Source::Url(_)));
                // A choice is never replaced by an older one.
                if file.open <= u64::from(u32::MAX) {
                    assert!(file.open > self.newest, "an older choice opened");
                    self.newest = file.open;
                }
                self.file = Some(*file);
            }
            Effect::GiveUp { open, name } => {
                if let Some(name) = name {
                    assert!(self.ready, "a name of an engine that's gone: {name}");
                    assert_eq!(self.names.remove(&name), Some(open), "not its name");
                }
                // An address refused behind a stalled read is first heard of
                // as it ends.
                if !self.given.contains(&open) {
                    assert!(self.machine.failed_stalled(), "number {open} is unheard of");
                    self.give(open, None, false);
                }
                self.end(open);
                self.awaiting.retain(|awaited| {
                    awaited.open != open || matches!(awaited.what, Await::Free(..))
                });
            }
            Effect::Free { hold, name } => {
                self.tally.stalled += 1;
                let of = *self.names.get(&name).expect("a name to free");
                self.awaiting.push(awaits(of, Await::Free(hold, name)));
            }
            Effect::MarkFailed { .. } => self.tally.failed += 1,
            Effect::AskExport(again) => {
                assert!(self.exporting, "a question with no export");
                self.tally.asked_export += 1;
                if let Again::File { open, .. } | Again::Sheet { open, .. } = &again {
                    self.end(*open);
                }
                self.question = Some(again);
            }
            Effect::SayKept { .. } => self.tally.kept += 1,
            Effect::SayTurnedDown { .. } => self.tally.turned_down += 1,
            Effect::Notice { .. }
            | Effect::ClearNotice
            | Effect::ClearRefusal
            | Effect::AskGone => {}
        }
    }

    fn register(&mut self, open: u64, name: String) {
        let taken = self.names.insert(name, open);
        assert_eq!(taken, None, "a name registered twice");
    }

    /// The file shown closes, an address's name dropped with it.
    fn close_file(&mut self) {
        if let Some(file) = self.file.take()
            && let Some(name) = file.sql_name
        {
            self.names.remove(&name);
        }
    }

    /// `open` ends: once.
    fn end(&mut self, open: u64) {
        assert!(self.ended.insert(open), "number {open} ended twice");
        let run = self.runs.remove(&open).expect("a run to end");
        if self.footer == Some(open) {
            self.footer = None;
        }
        let wakes = self.wakes.iter().filter(|(of, _)| *of == open).count();
        assert!(wakes <= 1, "more than one deadline");
        if let Some(allowed) = run.allowed {
            assert!(
                run.read_for <= allowed + 0.001,
                "read past its deadline: {} of {allowed}",
                run.read_for
            );
        }
        if let Some((_, what)) = &self.kept
            && self.kept.as_ref().is_some_and(|(kept, _)| *kept == open)
        {
            let address = match &what.source {
                Source::Url(address) => Some(address),
                _ => None,
            };
            assert_eq!(address, run.address.as_ref(), "another's address");
        }
    }

    fn owns_address(&self, open: u64, what: &What) {
        let address = match &what.source {
            Source::Url(address) => Some(address),
            _ => None,
        };
        assert_eq!(
            address,
            self.runs[&open].address.as_ref(),
            "another's address"
        );
    }

    // ---------- What must hold ----------

    fn check(&mut self) {
        let job = self.machine.job();
        let beside = self.machine.beside().map(|beside| match beside {
            Beside::Sniffing { number, .. } | Beside::Listing { number, .. } => number.get(),
            Beside::Probing { job, .. } => job.open(),
        });
        let wanted: BTreeSet<u64> = job.map(Job::open).into_iter().chain(beside).collect();
        let has: BTreeSet<u64> = self.runs.keys().copied().collect();
        assert_eq!(has, wanted, "what's kept of an open that isn't there");

        // Every address registered is owned.
        let owned: BTreeSet<&str> = self
            .file
            .iter()
            .filter_map(|file| file.sql_name.as_deref())
            .chain(
                self.awaiting
                    .iter()
                    .filter_map(|awaited| match &awaited.what {
                        Await::Free(_, name) => Some(name.as_str()),
                        _ => None,
                    }),
            )
            .collect();
        for (name, open) in &self.names {
            assert!(
                self.runs.contains_key(open) || owned.contains(name.as_str()),
                "{name} is registered and nobody's"
            );
        }

        assert_eq!(
            matches!(self.machine.state(), State::Open { .. }),
            self.file.is_some(),
            "the file shown isn't the machine's"
        );
        if let Some(job) = job {
            assert_eq!(job.over(), self.over, "whose place it took");
            self.tally.held += u64::from(matches!(self.machine.state(), State::Held(_)));
        }
        if matches!(self.machine.beside(), Some(Beside::Probing { .. })) {
            assert!(self.file.is_some(), "a host asked over no file");
        }
        // What's kept to open again is what is open or opening.
        if let Some((kept, _)) = &self.kept {
            let its = self.file.as_ref().map(|file| file.open);
            let its = its.or(job.map(Job::open));
            // The recovery closed it, or a restart will open it.
            assert!(
                its == Some(*kept) || its.is_none(),
                "another file is kept to open again"
            );
        }
        // A stalled worker is known, and no file is open over it.
        if self.machine.stalled.is_some() {
            assert!(
                self.ready && self.file.is_none(),
                "a file open over a stall"
            );
            self.tally.refused_stalled += u64::from(self.machine.failed_stalled());
        }
        // One deadline: exactly one wake while DuckDB reads an address.
        if let State::Reading(job) = self.machine.state()
            && self.ready
            && let Some(run) = self.runs.get(&job.open())
            && let Some(allowed) = run.allowed
        {
            let wakes: Vec<f64> = self
                .wakes
                .iter()
                .filter(|(open, _)| *open == job.open())
                .map(|(_, due)| due - self.now)
                .collect();
            assert_eq!(wakes.len(), 1, "{} wakes for one read", wakes.len());
            assert!(
                (wakes[0] - (allowed - run.read_for)).abs() < 0.001,
                "woken after {} with {} left",
                wakes[0],
                allowed - run.read_for
            );
        }
    }

    /// Everything answered, until nothing is left.
    fn drain(&mut self) {
        for _ in 0..200 {
            if !self.ready {
                self.event(Do::EngineUp);
            } else if self.exporting || self.question.is_some() {
                self.event(Do::ExportEnds(true));
            } else if self.machine.asked().is_some() {
                self.event(Do::AskGone(true));
            } else if self.footer.is_some() {
                self.event(Do::Footer(true));
            } else if self.stuck {
                let free = |awaited: &Awaited| matches!(awaited.what, Await::Free(..));
                let timed = |job: &Job| self.runs[&job.open()].allowed.is_some();
                if let Some(free) = self.awaiting.iter().position(free) {
                    self.answer(free, 0);
                } else if matches!(self.machine.state(), State::Reading(job) if timed(job)) {
                    // Until its deadline.
                    self.event(Do::Wait(250));
                } else {
                    // The stalled read's open was replaced before its
                    // deadline: what came after waits, as the page does,
                    // until the host lets go.
                    self.stuck = false;
                }
            } else if !self.awaiting.is_empty() {
                self.event(Do::Answer(0, 1));
            } else {
                break;
            }
            self.check();
        }
        assert!(self.awaiting.is_empty(), "the drain didn't end");
        assert!(
            self.machine.job().is_none() && self.machine.beside().is_none(),
            "an open never ended: {:?}",
            self.machine
        );
        assert_eq!(self.given, self.ended, "a number never ended");
        assert!(self.runs.is_empty() && self.names.len() <= 1);
    }
}

// The sequences.

/// A seed's numbers (xorshift).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn event(&mut self) -> Do {
        match self.below(100) {
            0..10 => Do::Choose(self.below(3) != 0),
            10..13 => Do::Sample,
            13..23 => Do::Address(self.below(u64::from(ADDRESSES)) as u8, self.below(4) as u8),
            23..30 => Do::Press,
            30..32 => Do::AskGone(self.below(3) != 0),
            32..64 => Do::Answer(self.below(3) as usize, self.below(8) as u8),
            64..66 => Do::Sheet,
            66..71 => Do::Footer(self.below(4) != 0),
            71..77 => Do::Wait(self.below(40) as u8),
            77..79 => Do::Sheet,
            79..81 => Do::Cancel,
            81..82 => Do::CloseFile,
            82..84 => Do::Anew,
            84..87 => Do::Export,
            87..90 => Do::ExportEnds(self.below(3) != 0),
            90..92 => Do::EngineStops(self.below(2) == 0),
            92..93 => Do::Restart(self.below(2) == 0),
            _ => Do::EngineUp,
        }
    }
}

/// A seed's page, one in four the strict one, and its events.
fn sequence(seed: u64) -> (bool, Vec<Do>) {
    let mut rng = Rng::new(seed);
    let remote_page = rng.below(4) != 0;
    (remote_page, (0..LENGTH).map(|_| rng.event()).collect())
}

// What a failure prints.

thread_local! {
    static QUIET: Cell<bool> = const { Cell::new(false) };
}

/// A panic's words.
fn said(panic: &(dyn std::any::Any + Send)) -> String {
    panic
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| panic.downcast_ref::<&str>().map(|why| (*why).to_owned()))
        .unwrap_or_else(|| "a panic with no words".to_owned())
}

/// Runs `run`, a panic caught and unsaid: its message.
fn quietly<T>(run: impl FnOnce() -> T) -> Result<T, String> {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let said = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |panic| {
            if !QUIET.get() {
                said(panic);
            }
        }));
    });
    QUIET.set(true);
    let ran = catch_unwind(AssertUnwindSafe(run));
    QUIET.set(false);
    ran.map_err(|panic| said(&*panic))
}

/// What kind of failure `why` is: its words after the event's place, up
/// to the detail.
fn kind(why: &str) -> &str {
    let why = why.split_once("): ").map_or(why, |(_, rest)| rest);
    why.split([':', '(', '\n']).next().unwrap_or(why)
}

/// `events` with every event taken out that can be while they still fail.
fn shorten(mut events: Vec<Do>, fails: impl Fn(&[Do]) -> bool) -> Vec<Do> {
    loop {
        let mut cut = false;
        let mut at = 0;
        while at < events.len() {
            let mut without = events.clone();
            without.remove(at);
            if fails(&without) {
                events = without;
                cut = true;
            } else {
                at += 1;
            }
        }
        if !cut {
            return events;
        }
    }
}

/// A failing sequence as a test to paste, named for its events.
fn pasted(remote_page: bool, events: &[Do]) -> String {
    let mut name = String::from("found");
    for event in events.iter().take(8) {
        name.push('_');
        name.push_str(event.word());
    }
    if events.len() > 8 {
        name.push_str("_and_more");
    }
    let mut test = format!("#[test]\nfn {name}() {{\n    Model::always({remote_page}, &[\n");
    for event in events {
        let _ = writeln!(test, "        Do::{event:?},");
    }
    test.push_str("    ]);\n}");
    test
}

fn from_env(name: &str, or: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|set| set.parse().ok())
        .unwrap_or(or)
}

#[test]
fn random_sequences_hold_what_must_always_hold() {
    let first = from_env("OPENING_MODEL_SEED", 1);
    let count = from_env("OPENING_MODEL_COUNT", COUNT);
    let mut tally = Tally::default();
    for seed in first..first.saturating_add(count) {
        let (remote_page, events) = sequence(seed);
        match quietly(|| Model::always(remote_page, &events)) {
            Ok(reached) => tally.add(reached),
            Err(why) => {
                let short = shorten(events, |events| {
                    quietly(|| Model::always(remote_page, events))
                        .is_err_and(|other| kind(&other) == kind(&why))
                });
                let why = quietly(|| Model::always(remote_page, &short))
                    .err()
                    .unwrap_or(why);
                panic!(
                    "seed {seed}: {why}\n\nThe shortest sequence that still fails, as a test \
                     to paste into opening/model.rs:\n\n{}\n",
                    pasted(remote_page, &short)
                );
            }
        }
    }
    // A few seeds, replayed, needn't reach them all.
    assert!(
        count < COUNT / 10 || tally.reaches(count),
        "the generator reaches too little: {tally:?}"
    );
}

impl Tally {
    fn add(&mut self, other: Tally) {
        self.shown += other.shown;
        self.listed += other.listed;
        self.unlisted += other.unlisted;
        self.shown_addresses += other.shown_addresses;
        self.refused += other.refused;
        self.failed += other.failed;
        self.kept += other.kept;
        self.stalled += other.stalled;
        self.refused_stalled += other.refused_stalled;
        self.let_go += other.let_go;
        self.held += other.held;
        self.lost += other.lost;
        self.anew += other.anew;
        self.sheets += other.sheets;
        self.sheets_shown += other.sheets_shown;
        self.asked_export += other.asked_export;
        self.turned_down += other.turned_down;
        self.footers_asked += other.footers_asked;
    }

    /// Whether `count` sequences reached every end often enough.
    fn reaches(&self, count: u64) -> bool {
        self.shown > count
            && self.listed > count / 10
            && self.unlisted > count / 10
            && self.shown_addresses > count / 5
            && self.refused > count / 2
            && self.failed > count
            && self.kept > count / 40
            && self.stalled > count / 25
            && self.refused_stalled > count / 15
            && self.let_go > count / 25
            && self.held > count
            && self.lost > count / 4
            && self.anew > count / 20
            && self.sheets > count / 100
            && self.sheets_shown > count / 1000
            && self.asked_export > count / 8
            && self.turned_down > count / 12
            && self.footers_asked > count / 10
    }
}

#[test]
fn a_failing_sequence_is_shortened_and_printed() {
    let events = [Do::Sample, Do::Cancel, Do::Press];
    let fails = |events: &[Do]| events.contains(&Do::Cancel);
    let short = shorten(events.to_vec(), fails);
    assert_eq!(short, vec![Do::Cancel]);
    assert_eq!(
        pasted(true, &short),
        "#[test]\nfn found_cancel() {\n    Model::always(true, &[\n        Do::Cancel,\n    ]);\n}"
    );
}

#[test]
fn a_violation_is_caught_with_its_words() {
    // A holder that keeps something of an open given up is caught.
    let mut model = Model::new(true);
    model.event(Do::Choose(true));
    model.runs.insert(99, model.runs[&1].clone());
    let why = quietly(|| model.check()).unwrap_err();
    assert!(why.contains("kept of an open that isn't there"), "{why}");
}
