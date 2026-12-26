//! The ledger's model test: random sequences of what the workbench and
//! the visitor do (`Do`), sent to a [`Consent`] and to a model of what
//! was allowed kept beside it from the presses alone ([`Model`]), with
//! what must hold checked after every event ([`Model::check`]).
//!
//! A sequence is plain data, made from a seed ([`sequence`]) and defined
//! whatever came before it: a press on an ask that isn't there, or a
//! page withdrawn that isn't held, does nothing. So a sequence that
//! fails is shortened by deleting its events one at a time while it still
//! fails ([`shorten`]), and printed as a test to paste below ([`pasted`]).
//!
//! What is held of every sequence:
//!
//! - **No read past the line starts without a live grant of at least its
//!   bytes,** and none under it, or within what was allowed, is held:
//!   every request's answer is the model's, which grants only what a
//!   press on the ask's live id showed, and ends it with its file, view,
//!   filters, task, profile's rows, or DuckDB's stop.
//! - **A press on an id that is gone, or with other bytes than the ask
//!   shows, or that the ask doesn't draw, changes nothing,** the ledger
//!   compared whole before and after; a press on a live ask answers it.
//! - **A read again** (a row's nested values, whole) reads only under a
//!   live grant of its groups, however few its bytes, and asks nothing;
//!   its press allows them at the figure it was told, and no other.
//! - **The asks are the model's:** one a key, each with the id its last
//!   request answered (a new one, never seen, where its figure changed),
//!   its figure what the model reckons from the footer.
//!
//! `cargo test -p tycho consent::model` runs [`COUNT`] seeds from 1;
//! `CONSENT_MODEL_SEED` and `CONSENT_MODEL_COUNT` set the first and how
//! many.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Once;

use super::tests::{SIZE, layout};
use super::*;

/// The seeds an ordinary run tries.
const COUNT: u64 = 3_000;
/// Events a sequence.
const LENGTH: u64 = 80;

const VIEWS: ViewId = 3;
const TASKS: TaskId = 4;
const FILTERS: [Option<&str>; 3] = [None, Some("f"), Some("g")];
const COLUMNS: [&str; 2] = ["a", "b"];
const ROWS: [&str; 2] = ["r1", "r2"];
const ADDRESSES: [&str; 2] = ["u1", "u2"];
/// A step's figures: under the line, at it, just past it, past it twice
/// over, and the whole file.
const BYTES: [u64; 5] = [1_000_000, ASK_ABOVE, ASK_ABOVE + 1, 70_000_000, SIZE];

/// A step, by small numbers (each picked modulo its list).
#[derive(Debug, Clone, Copy, PartialEq)]
enum S {
    Open(usize),
    Task(TaskId),
    Totals(ViewId),
    Question(ViewId, usize, usize),
    Profile(ViewId, usize, usize, bool),
    Summary(ViewId, u64),
}

impl S {
    fn step(self) -> Step {
        match self {
            S::Open(at) => Step::Open {
                address: ADDRESSES[at % ADDRESSES.len()].to_owned(),
            },
            S::Task(task) => Step::Task(task),
            S::Totals(view) => Step::Totals(view),
            S::Question(view, filter, column) => Step::Question {
                view,
                filters: FILTERS[filter % FILTERS.len()].map(str::to_owned),
                column: COLUMNS[column % COLUMNS.len()].to_owned(),
            },
            S::Profile(view, rows, column, exact) => Step::Profile {
                view,
                rows: ROWS[rows % ROWS.len()].to_owned(),
                column: COLUMNS[column % COLUMNS.len()].to_owned(),
                stage: if exact { Stage::Exact } else { Stage::Sample },
            },
            S::Summary(view, ask) => Step::Summary { view, ask },
        }
    }
}

/// A page's groups: a few of its view's, or every group (its rows can't
/// be placed).
#[derive(Debug, Clone, Copy, PartialEq)]
enum G {
    /// The view's groups from the n-th, this many.
    Run(usize, usize),
    /// Every n-th of the view's groups from the first, three of them.
    Spread(usize),
    Every,
}

/// One thing that happens.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Do {
    /// A file opens: remote (of [`SIZE`] bytes) or from the device.
    File(bool),
    /// The remote file's footer is read.
    Footer,
    /// A step asks to read this many bytes (by [`BYTES`]' place).
    Request(S, usize),
    /// A task is replaced by another of the same kind and view.
    Replace(TaskId, TaskId, usize),
    /// A page of a view under a filter (by [`FILTERS`]' place), its name
    /// and its groups.
    Page(ViewId, usize, u64, G),
    /// A row's groups read again (its nested values, whole): only under a
    /// live grant, nothing asked.
    ReadAgain(ViewId, usize, G),
    /// The press that allows it; `true`: with the bytes it was told.
    AllowAgain(ViewId, usize, G, bool),
    /// The table cancels a page.
    Withdraw(ViewId, usize, u64),
    /// A step's read is given up.
    GiveUp(S),
    /// A press on the n-th ask drawn; `true`: with the bytes it shows.
    Press(usize, Press, bool),
    /// A press on the n-th id ever answered, with what its key's ask
    /// shows now: a late press, or one on a replaced ask.
    Late(usize, Press),
    /// A grouping's task covers its view's totals.
    Cover(TaskId, ViewId),
    /// A view closes.
    Close(ViewId),
    /// Its filters change.
    Filters(ViewId),
    /// A task ends.
    End(TaskId),
    /// The profile's key changes (a filter, a switch of view).
    Rows(usize),
    /// DuckDB stops.
    Stop,
    /// "Open it as it is now".
    Reopen(usize),
    /// The last request or page sent again, as a read decides again
    /// after a press.
    Again,
}

impl Do {
    fn word(&self) -> &'static str {
        match self {
            Do::File(..) => "file",
            Do::Footer => "footer",
            Do::Request(..) => "request",
            Do::Replace(..) => "replace",
            Do::Page(..) => "page",
            Do::ReadAgain(..) => "read_again",
            Do::AllowAgain(..) => "allow_again",
            Do::Withdraw(..) => "withdraw",
            Do::GiveUp(..) => "give_up",
            Do::Press(..) => "press",
            Do::Late(..) => "late",
            Do::Cover(..) => "cover",
            Do::Close(..) => "close",
            Do::Filters(..) => "filters",
            Do::End(..) => "end",
            Do::Rows(..) => "rows",
            Do::Stop => "stop",
            Do::Reopen(..) => "reopen",
            Do::Again => "again",
        }
    }
}

/// The view's groups under a filter: every third, every fifth, or all.
fn view_groups(filter: usize) -> Vec<usize> {
    match filter % FILTERS.len() {
        0 => (0..30).collect(),
        1 => (0..30).step_by(3).collect(),
        _ => (0..30).step_by(5).collect(),
    }
}

fn page_groups(filter: usize, groups: G) -> (Groups, Groups) {
    let view = view_groups(filter);
    let of = match groups {
        G::Run(from, many) => {
            let from = from % view.len();
            Groups::of(
                view[from..(from + 1 + many % 3).min(view.len())]
                    .iter()
                    .copied(),
            )
        }
        G::Spread(by) => Groups::of(view.iter().copied().step_by(1 + by % 4).take(3)),
        G::Every => return (Groups::Every, Groups::Every),
    };
    // An unfiltered view's pages name every group (`table/ask.rs`).
    if FILTERS[filter % FILTERS.len()].is_none() {
        return (of, Groups::Every);
    }
    (of, Groups::of(view))
}

/// What was allowed of a key, as the model keeps it.
#[derive(Debug, Clone, PartialEq)]
enum Allowed {
    Bytes(u64),
    Groups {
        every: bool,
        groups: BTreeSet<usize>,
        pressed: bool,
    },
}

/// A key's ask, as the model keeps it.
#[derive(Debug, Clone, PartialEq)]
struct Asked {
    id: AskId,
    /// A step's bytes; none for pages.
    bytes: Option<u64>,
    held: BTreeMap<u64, Groups>,
    view: Groups,
}

/// The ledger, and beside it what the presses allowed.
struct Model {
    consent: Consent,
    remote: bool,
    footer: bool,
    allowed: BTreeMap<String, Allowed>,
    keys: BTreeMap<String, Key>,
    opens: BTreeMap<String, u64>,
    asked: BTreeMap<String, Asked>,
    /// Every id a request answered, in order.
    ids: Vec<AskId>,
    last: AskId,
    /// The last request or page sent ([`Do::Again`]).
    sent: Option<Do>,
}

/// A key as the model's maps name it.
fn name(key: &Key) -> String {
    format!("{key:?}")
}

impl Model {
    fn new() -> Self {
        Self {
            consent: Consent::new(),
            remote: false,
            footer: false,
            allowed: BTreeMap::new(),
            keys: BTreeMap::new(),
            opens: BTreeMap::new(),
            asked: BTreeMap::new(),
            ids: Vec::new(),
            last: AskId(0),
            sent: None,
        }
    }

    /// Runs `events`, checked after each.
    fn always(events: &[Do]) {
        let mut model = Model::new();
        for (at, event) in events.iter().enumerate() {
            model.event(*event);
            model
                .check()
                .unwrap_or_else(|why| panic!("after event {at} ({event:?}): {why}"));
        }
    }

    fn cost(&self, groups: &Groups) -> u64 {
        match (self.footer, groups) {
            (_, Groups::Of(of)) if of.is_empty() => 0,
            (false, _) => SIZE,
            (true, Groups::Of(of)) => layout().groups(&of.iter().copied().collect::<Vec<_>>()),
            (true, Groups::Every) => layout().groups(&(0..30).collect::<Vec<_>>()),
        }
    }

    /// An ask of pages' figure: what its held pages fetch, what the view's
    /// groups not yet allowed fetch (all before a press), and whether a
    /// press was made.
    fn pages_figure(&self, key: &str, asked: &Asked) -> (u64, u64, bool) {
        let mut held = Groups::of([]);
        for groups in asked.held.values() {
            match (&mut held, groups) {
                (Groups::Of(mine), Groups::Of(theirs)) => mine.extend(theirs),
                _ => held = Groups::Every,
            }
        }
        let screen = self.cost(&held);
        let (again, rest) = match self.allowed.get(key) {
            Some(Allowed::Groups {
                pressed: true,
                every,
                groups,
            }) => {
                let rest = if *every {
                    0
                } else {
                    let view: Vec<usize> = match &asked.view {
                        Groups::Of(of) => of.iter().copied().collect(),
                        Groups::Every => (0..30).collect(),
                    };
                    let left = view.into_iter().filter(|group| !groups.contains(group));
                    match (&asked.view, self.footer) {
                        (Groups::Every, false) => SIZE,
                        _ => self.cost(&Groups::of(left)),
                    }
                };
                (true, rest)
            }
            _ => (false, self.cost(&asked.view)),
        };
        (screen, rest.max(screen), again)
    }

    fn new_id(&mut self, id: AskId, was: Option<AskId>) {
        assert!(
            id > self.last,
            "ask {id:?} isn't new (last {:?}, was {was:?})",
            self.last
        );
        self.last = id;
        self.ids.push(id);
    }

    fn event(&mut self, event: Do) {
        match event {
            Do::File(remote) => {
                self.consent.file(remote.then_some(SIZE));
                self.end(|_| true);
                self.remote = remote;
                self.footer = false;
            }
            Do::Footer => {
                let released = self.consent.footer(layout());
                if !self.remote {
                    assert_eq!(released, vec![], "a file from the device let pages go");
                    return;
                }
                let was = self.footer;
                let before: BTreeMap<String, (u64, u64, bool)> = self
                    .asked
                    .iter()
                    .filter(|(_, asked)| asked.bytes.is_none())
                    .map(|(key, asked)| (key.clone(), self.pages_figure(key, asked)))
                    .collect();
                self.footer = true;
                // A held page now under the line, or within what was
                // allowed, goes: it decides again.
                let mut expect = Vec::new();
                for (key, asked) in &self.asked {
                    for (page, groups) in &asked.held {
                        if self.cost(groups) <= ASK_ABOVE || self.covers(key, groups) {
                            expect.push((self.keys[key].clone(), *page));
                        }
                    }
                }
                let mut got = released.clone();
                got.sort_by_key(|(key, page)| (name(key), *page));
                expect.sort_by_key(|(key, page)| (name(key), *page));
                assert_eq!(
                    got, expect,
                    "the footer let go other pages (it was read: {was})"
                );
                for (key, page) in &expect {
                    let named = name(key);
                    let asked = self.asked.get_mut(&named).expect("asks");
                    asked.held.remove(page);
                    if asked.held.is_empty() {
                        self.asked.remove(&named);
                    }
                }
                // An ask whose figure changed is a new one.
                let mut changed = Vec::new();
                for (key, figure) in before {
                    let Some(asked) = self.asked.get(&key).cloned() else {
                        continue;
                    };
                    if self.pages_figure(&key, &asked) != figure
                        || expect.iter().any(|(of, _)| name(of) == key)
                    {
                        let id = self
                            .consent
                            .asking()
                            .iter()
                            .find(|ask| name(&ask.key) == key);
                        changed.push((id.expect("the ask stays").id, key, asked.id));
                    }
                }
                changed.sort();
                for (id, key, was) in changed {
                    self.asked.get_mut(&key).expect("asks").id = id;
                    self.new_id(id, Some(was));
                }
            }
            Do::Request(step, bytes) => {
                self.sent = Some(event);
                self.request(step.step(), BYTES[bytes % BYTES.len()]);
            }
            Do::Again => {
                if let Some(sent) = self.sent {
                    self.event(sent);
                }
            }
            Do::Replace(old, new, bytes) => {
                self.event(Do::End(old));
                self.request(Step::Task(new), BYTES[bytes % BYTES.len()]);
            }
            Do::Page(view, filter, page, groups) => {
                self.sent = Some(event);
                self.page(view, filter, page, groups);
            }
            Do::ReadAgain(view, filter, groups) => {
                self.read_again(view, filter, groups);
            }
            Do::AllowAgain(view, filter, groups, right) => {
                self.allow_again(view, filter, groups, right);
            }
            Do::Withdraw(view, filter, page) => {
                let f = FILTERS[filter % FILTERS.len()];
                self.consent.withdraw_page(view, f, page);
                let key = name(&Key::Pages {
                    view,
                    filter: f.map(str::to_owned),
                });
                if let Some(asked) = self.asked.get_mut(&key)
                    && asked.held.remove(&page).is_some()
                {
                    if asked.held.is_empty() {
                        self.asked.remove(&key);
                    } else {
                        let was = asked.id;
                        let id = self
                            .consent
                            .asking()
                            .iter()
                            .find(|ask| name(&ask.key) == key);
                        let id = id.expect("the ask stays").id;
                        self.asked.get_mut(&key).expect("asks").id = id;
                        self.new_id(id, Some(was));
                    }
                }
            }
            Do::GiveUp(step) => {
                let step = step.step();
                self.asked.remove(&name(&Key::Step(step.clone())));
                self.consent.withdraw(step);
            }
            Do::Press(nth, press, right) => {
                let Some(ask) = self.consent.asking().get(nth % 8).cloned() else {
                    return;
                };
                let shown = shown(&ask, press);
                let shown = if right { shown } else { shown.wrapping_add(1) };
                self.press(ask.id, shown, press);
            }
            Do::Late(nth, press) => {
                let Some(&id) = self.ids.get(nth % 16) else {
                    return;
                };
                // What its key's ask shows now, or what it showed.
                let ask = self
                    .consent
                    .asking()
                    .iter()
                    .find(|ask| ask.id == id)
                    .cloned();
                let shown = ask.map_or(BYTES[nth % BYTES.len()], |ask| shown(&ask, press));
                self.press(id, shown, press);
            }
            Do::Cover(task, view) => {
                self.consent.cover(&Step::Task(task), Step::Totals(view));
                let from = name(&Key::Step(Step::Task(task)));
                if self.remote && self.allowed.contains_key(&from) {
                    let key = Key::Step(Step::Totals(view));
                    self.asked.remove(&name(&key));
                    self.allow(&key, Allowed::Bytes(u64::MAX));
                }
            }
            Do::Close(view) => {
                self.consent.end(Scope::View(view));
                self.end(|key| key.view() == Some(view));
            }
            Do::Filters(view) => {
                self.consent.end(Scope::Filters(view));
                self.end(|key| key.view() == Some(view));
            }
            Do::End(task) => {
                self.consent.end(Scope::Task(task));
                self.end(|key| *key == Key::Step(Step::Task(task)));
            }
            Do::Rows(rows) => {
                let rows = ROWS[rows % ROWS.len()];
                self.consent.end(Scope::ProfileRows(rows.to_owned()));
                self.end(
                    |key| matches!(key, Key::Step(Step::Profile { rows: of, .. }) if of == rows),
                );
            }
            Do::Stop => {
                self.consent.end(Scope::Stop);
                self.asked.clear();
                let keys = self.keys.clone();
                self.allowed
                    .retain(|key, _| matches!(keys.get(key), Some(Key::Pages { .. })));
            }
            Do::Reopen(at) => {
                let address = ADDRESSES[at % ADDRESSES.len()];
                self.consent.end(Scope::Open(address.to_owned()));
                self.opens.remove(address);
                self.end(
                    |key| matches!(key, Key::Step(Step::Open { address: of }) if of == address),
                );
            }
        }
    }

    /// Every grant and ask of a key `ends` picks goes.
    fn end(&mut self, ends: impl Fn(&Key) -> bool) {
        let keys = self.keys.clone();
        let ended = |name: &String| keys.get(name).is_some_and(&ends);
        self.allowed.retain(|key, _| !ended(key));
        self.asked.retain(|key, _| !ended(key));
    }

    fn allow(&mut self, key: &Key, allowed: Allowed) {
        self.keys.insert(name(key), key.clone());
        self.allowed.insert(name(key), allowed);
    }

    fn request(&mut self, step: Step, bytes: u64) {
        let key = Key::Step(step.clone());
        let named = name(&key);
        self.keys.insert(named.clone(), key.clone());
        let covered = match &step {
            Step::Open { address } => self.opens.get(address).is_some_and(|&b| b >= bytes),
            _ => matches!(self.allowed.get(&named), Some(Allowed::Bytes(b)) if *b >= bytes),
        };
        let expect = !self.remote || covered || bytes <= ASK_ABOVE;
        let answer = self.consent.request(step.clone(), bytes);
        match answer {
            Answer::Granted(_) => {
                assert!(
                    expect,
                    "{step:?} read {bytes} bytes with nothing allowed ({:?})",
                    self.allowed.get(&named)
                );
                if self.remote {
                    self.asked.remove(&named);
                    if matches!(step, Step::Summary { .. }) {
                        self.allowed.remove(&named);
                    }
                }
            }
            Answer::Ask(id) => {
                assert!(!expect, "{step:?} of {bytes} bytes asked, though allowed");
                let was = self.asked.get(&named).cloned();
                match was {
                    Some(was) if was.bytes == Some(bytes) => {
                        assert_eq!(id, was.id, "the same figure keeps its ask");
                    }
                    was => self.new_id(id, was.map(|was| was.id)),
                }
                self.asked.insert(
                    named,
                    Asked {
                        id,
                        bytes: Some(bytes),
                        held: BTreeMap::new(),
                        view: Groups::of([]),
                    },
                );
            }
        }
    }

    /// Whether what was allowed of `key` covers `groups`.
    fn covers(&self, key: &str, groups: &Groups) -> bool {
        match self.allowed.get(key) {
            Some(Allowed::Groups {
                every,
                groups: allowed,
                ..
            }) => *every || matches!(groups, Groups::Of(of) if of.is_subset(allowed)),
            _ => false,
        }
    }

    fn page(&mut self, view: ViewId, filter: usize, page: u64, groups: G) {
        let f = FILTERS[filter % FILTERS.len()];
        let (groups, of_view) = page_groups(filter, groups);
        let key = Key::Pages {
            view,
            filter: f.map(str::to_owned),
        };
        let named = name(&key);
        self.keys.insert(named.clone(), key.clone());
        let covered = self.covers(&named, &groups);
        let under = self.cost(&groups) <= ASK_ABOVE;
        let expect = !self.remote || covered || under;
        let answer = self.consent.request_page(
            view,
            f,
            Page {
                page,
                groups: groups.clone(),
                view: of_view.clone(),
            },
        );
        match answer {
            Answer::Granted(_) => {
                assert!(
                    expect,
                    "page {page} of {named} read {groups:?} with nothing allowed"
                );
                if !self.remote {
                    return;
                }
                let renewed = self.drop_page(&named, page);
                if !covered {
                    let before = self
                        .asked
                        .get(&named)
                        .map(|asked| self.pages_figure(&named, asked));
                    let mut allowed = match self.allowed.remove(&named) {
                        Some(allowed) => allowed,
                        None => Allowed::Groups {
                            every: false,
                            groups: BTreeSet::new(),
                            pressed: false,
                        },
                    };
                    grow(&mut allowed, &groups);
                    self.allowed.insert(named.clone(), allowed);
                    // A page still held under the key shows less of the
                    // view not yet allowed: a new figure, a new ask (one
                    // new id, if the page's leaving gave it one already).
                    if let Some(before) = before
                        && !renewed
                    {
                        let asked = self.asked[&named].clone();
                        if self.pages_figure(&named, &asked) != before {
                            let id = self
                                .consent
                                .asking()
                                .iter()
                                .find(|ask| name(&ask.key) == named);
                            let id = id.expect("the ask stays").id;
                            self.asked.get_mut(&named).expect("asks").id = id;
                            self.new_id(id, Some(asked.id));
                        }
                    }
                }
            }
            Answer::Ask(id) => {
                assert!(!expect, "page {page} of {named} held, though allowed");
                let mut asked = self.asked.remove(&named).unwrap_or(Asked {
                    id: AskId(0),
                    bytes: None,
                    held: BTreeMap::new(),
                    view: Groups::of([]),
                });
                let same = asked.id != AskId(0)
                    && asked.held.get(&page) == Some(&groups)
                    && asked.view == of_view;
                if same {
                    assert_eq!(id, asked.id, "the same page keeps its ask");
                } else {
                    let was = (asked.id != AskId(0)).then_some(asked.id);
                    self.new_id(id, was);
                }
                asked.id = id;
                asked.held.insert(page, groups);
                asked.view = of_view;
                self.asked.insert(named, asked);
            }
        }
    }

    /// A row's groups read again: read only where the model allowed them,
    /// however few bytes, and the ledger left as it was.
    fn read_again(&mut self, view: ViewId, filter: usize, groups: G) {
        let f = FILTERS[filter % FILTERS.len()];
        let (groups, _) = page_groups(filter, groups);
        let key = Key::Pages {
            view,
            filter: f.map(str::to_owned),
        };
        let before = self.consent.clone();
        let answer = self.consent.read_again(&key, &groups);
        assert!(self.consent == before, "a read again changed the ledger");
        let named = name(&key);
        match answer {
            Ok(_) => assert!(
                !self.remote || self.covers(&named, &groups),
                "{named} read {groups:?} again with nothing allowed"
            ),
            Err(bytes) => {
                assert!(
                    self.remote && !self.covers(&named, &groups),
                    "{named} refused {groups:?} again, though allowed"
                );
                assert_eq!(bytes, self.cost(&groups));
            }
        }
    }

    /// The press on a read again: allowed at its figure, else nothing
    /// changes; the key's held pages it covers let go.
    fn allow_again(&mut self, view: ViewId, filter: usize, groups: G, right: bool) {
        let f = FILTERS[filter % FILTERS.len()];
        let (groups, _) = page_groups(filter, groups);
        let key = Key::Pages {
            view,
            filter: f.map(str::to_owned),
        };
        let named = name(&key);
        let covered = !self.remote || self.covers(&named, &groups);
        let cost = self.cost(&groups);
        let shown = if right { cost } else { cost.wrapping_add(1) };
        let before = self.consent.clone();
        let allowed = self.consent.allow_again(&key, &groups, shown);
        assert_eq!(allowed, covered || right, "{named}'s press on {groups:?}");
        if covered || !right {
            assert!(self.consent == before, "a press on another figure allowed");
            return;
        }
        let was = self
            .asked
            .get(&named)
            .map(|asked| (asked.id, self.pages_figure(&named, asked)));
        let mut grown = self.allowed.remove(&named).unwrap_or(Allowed::Groups {
            every: false,
            groups: BTreeSet::new(),
            pressed: false,
        });
        grow(&mut grown, &groups);
        if let Allowed::Groups { pressed, .. } = &mut grown {
            *pressed = true;
        }
        self.allow(&key, grown);
        let Some((id, figure)) = was else {
            return;
        };
        let mut asked = self.asked.remove(&named).expect("asks");
        let held = asked.held.len();
        asked.held.retain(|_, page| !self.covers(&named, page));
        if asked.held.is_empty() {
            return;
        }
        if asked.held.len() < held || self.pages_figure(&named, &asked) != figure {
            let new = self.consent.ask_of(&key).expect("the ask stays").id;
            asked.id = new;
            self.asked.insert(named, asked);
            self.new_id(new, Some(id));
        } else {
            self.asked.insert(named, asked);
        }
    }

    /// A page granted leaves its key's ask, which is new if any stays:
    /// whether it was given a new id.
    fn drop_page(&mut self, named: &str, page: u64) -> bool {
        let Some(asked) = self.asked.get_mut(named) else {
            return false;
        };
        if asked.held.remove(&page).is_none() {
            return false;
        }
        if asked.held.is_empty() {
            self.asked.remove(named);
            return false;
        }
        let was = asked.id;
        let id = self
            .consent
            .asking()
            .iter()
            .find(|ask| name(&ask.key) == named);
        let id = id.expect("the ask stays").id;
        self.asked.get_mut(named).expect("asks").id = id;
        self.new_id(id, Some(was));
        true
    }

    /// A press on `id`, shown `shown`: answered where the model has it as
    /// its key's live ask, shown its figure, and drawn with that press;
    /// else nothing changes.
    fn press(&mut self, id: AskId, shown: u64, press: Press) {
        let live = self.asked.iter().find(|(_, asked)| asked.id == id);
        let live = live.map(|(key, asked)| (key.clone(), asked.clone()));
        let fits = live.as_ref().and_then(|(key, asked)| {
            let allows = match asked.bytes {
                Some(bytes) => match press {
                    Press::Allow if shown == bytes => Some(true),
                    Press::NotNow if shown == bytes => Some(false),
                    _ => None,
                },
                None => {
                    let (screen, rest, _) = self.pages_figure(key, asked);
                    match press {
                        Press::Screen if shown == screen => Some(true),
                        Press::NotNow if shown == screen => Some(false),
                        Press::View if shown == rest => Some(true),
                        _ => None,
                    }
                }
            };
            allows.map(|allows| (key.clone(), asked.clone(), allows))
        });
        let before = self.consent.clone();
        let answered = self.consent.answer(id, shown, press);
        let Some((named, asked, allows)) = fits else {
            assert_eq!(
                answered, None,
                "a press on {id:?} ({press:?}, {shown}) answered"
            );
            assert!(
                self.consent == before,
                "a press on {id:?} that is gone changed the ledger"
            );
            return;
        };
        let answered = answered.unwrap_or_else(|| panic!("a press on live {id:?} did nothing"));
        assert_eq!(answered.allowed, allows);
        assert_eq!(
            answered.pages,
            asked.held.keys().copied().collect::<Vec<_>>()
        );
        self.asked.remove(&named);
        if !allows {
            return;
        }
        let key = self.keys[&named].clone();
        match (&key, asked.bytes) {
            (Key::Step(Step::Open { address }), Some(bytes)) => {
                let open = self.opens.entry(address.clone()).or_default();
                *open = (*open).max(bytes);
            }
            (_, Some(bytes)) => {
                let was = match self.allowed.get(&named) {
                    Some(Allowed::Bytes(was)) => *was,
                    _ => 0,
                };
                self.allow(&key, Allowed::Bytes(was.max(bytes)));
            }
            (_, None) => {
                let mut allowed = self.allowed.remove(&named).unwrap_or(Allowed::Groups {
                    every: false,
                    groups: BTreeSet::new(),
                    pressed: false,
                });
                if press == Press::View {
                    grow(&mut allowed, &asked.view);
                } else {
                    for groups in asked.held.values() {
                        grow(&mut allowed, groups);
                    }
                }
                if let Allowed::Groups { pressed, .. } = &mut allowed {
                    *pressed = true;
                }
                self.allow(&key, allowed);
            }
        }
    }

    /// The asks are the model's: one a key, with its id and figure.
    fn check(&self) -> Result<(), String> {
        let asking = self.consent.asking();
        if !self.remote && !asking.is_empty() {
            return Err(format!("a file from the device asks: {asking:?}"));
        }
        let mut ids = BTreeSet::new();
        for ask in asking {
            if !ids.insert(ask.id) {
                return Err(format!("two asks share {:?}", ask.id));
            }
            let named = name(&ask.key);
            let Some(asked) = self.asked.get(&named) else {
                return Err(format!(
                    "{named} asks ({:?}), and nothing is held for it",
                    ask.id
                ));
            };
            if asked.id != ask.id {
                return Err(format!("{named} asks as {:?}, not {:?}", ask.id, asked.id));
            }
            let figure = match asked.bytes {
                Some(bytes) => Figure::Bytes(bytes),
                None => {
                    let (screen, rest, again) = self.pages_figure(&named, asked);
                    Figure::Pages {
                        screen,
                        rest,
                        again,
                    }
                }
            };
            if ask.figure != figure {
                return Err(format!("{named} shows {:?}, not {figure:?}", ask.figure));
            }
        }
        if asking.len() != self.asked.len() {
            let missing: Vec<_> = self.asked.keys().collect();
            return Err(format!(
                "{} asks, the model holds {missing:?}",
                asking.len()
            ));
        }
        for (address, bytes) in &self.opens {
            if self.consent.opened(address) != Some(*bytes) {
                return Err(format!(
                    "{address}'s open allowed {:?}",
                    self.consent.opened(address)
                ));
            }
        }
        Ok(())
    }
}

fn grow(allowed: &mut Allowed, groups: &Groups) {
    if let Allowed::Groups {
        every,
        groups: mine,
        ..
    } = allowed
    {
        match groups {
            Groups::Every => *every = true,
            Groups::Of(of) => mine.extend(of),
        }
    }
}

/// The bytes an ask shows for `press`.
fn shown(ask: &Ask, press: Press) -> u64 {
    match (&ask.figure, press) {
        (Figure::Bytes(bytes), _) => *bytes,
        (Figure::Pages { rest, .. }, Press::View) => *rest,
        (Figure::Pages { screen, .. }, _) => *screen,
    }
}

// The generator.

/// splitmix64: a seed's sequence is the same everywhere.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    fn below(&mut self, limit: u64) -> u64 {
        self.next() % limit
    }

    fn at(&mut self, limit: usize) -> usize {
        self.below(limit as u64) as usize
    }

    fn one_in(&mut self, of: u64) -> bool {
        self.below(of) == 0
    }

    fn view(&mut self) -> ViewId {
        self.below(u64::from(VIEWS)) as ViewId
    }

    fn task(&mut self) -> TaskId {
        self.below(u64::from(TASKS)) as TaskId
    }

    fn press(&mut self) -> Press {
        [Press::Allow, Press::Screen, Press::View, Press::NotNow][self.at(4)]
    }

    fn step(&mut self) -> S {
        match self.below(10) {
            0 => S::Open(self.at(2)),
            1..=3 => S::Task(self.task()),
            4 => S::Totals(self.view()),
            5 => S::Question(self.view(), self.at(3), self.at(2)),
            6 | 7 => S::Profile(self.view(), self.at(2), self.at(2), self.one_in(2)),
            _ => S::Summary(self.view(), self.below(3)),
        }
    }

    fn groups(&mut self) -> G {
        match self.below(8) {
            0 => G::Every,
            1..=2 => G::Spread(self.at(4)),
            _ => G::Run(self.at(30), self.at(3)),
        }
    }

    fn event(&mut self, last: Option<Do>) -> Do {
        // A press doubled: the same again.
        if let Some(press @ (Do::Press(..) | Do::Late(..))) = last
            && self.one_in(4)
        {
            return press;
        }
        // A read decides again after a press, and again after that.
        if matches!(last, Some(Do::Press(..) | Do::Late(..) | Do::Again)) && self.one_in(2) {
            return Do::Again;
        }
        match self.below(50) {
            40..=43 => Do::Again,
            44..=46 => Do::ReadAgain(self.view(), self.at(3), self.groups()),
            47..=49 => Do::AllowAgain(self.view(), self.at(3), self.groups(), !self.one_in(5)),
            0 => Do::File(!self.one_in(6)),
            1 | 2 => Do::Footer,
            3..=10 => Do::Request(self.step(), self.at(BYTES.len())),
            11 => Do::Replace(self.task(), self.task(), self.at(BYTES.len())),
            12..=19 => Do::Page(self.view(), self.at(3), self.below(4), self.groups()),
            20 | 21 => Do::Withdraw(self.view(), self.at(3), self.below(4)),
            22 => Do::GiveUp(self.step()),
            23..=28 => Do::Press(self.at(4), self.press(), !self.one_in(5)),
            29 | 30 => Do::Late(self.at(16), self.press()),
            31 => Do::Cover(self.task(), self.view()),
            32 => Do::Close(self.view()),
            33 | 34 => Do::Filters(self.view()),
            35 => Do::End(self.task()),
            36 => Do::Rows(self.at(2)),
            37 | 38 => Do::Stop,
            _ => Do::Reopen(self.at(2)),
        }
    }
}

/// A seed's events: a remote file first, most often with its footer read.
fn sequence(seed: u64) -> Vec<Do> {
    let mut rng = Rng::new(seed);
    let mut events = vec![Do::File(true)];
    if !rng.one_in(5) {
        events.push(Do::Footer);
    }
    while (events.len() as u64) < LENGTH {
        let event = rng.event(events.last().copied());
        events.push(event);
    }
    events
}

// What a failure prints.

thread_local! {
    static QUIET: Cell<bool> = const { Cell::new(false) };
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
    ran.map_err(|panic| {
        panic
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| panic.downcast_ref::<&str>().map(|why| (*why).to_owned()))
            .unwrap_or_else(|| "a panic with no words".to_owned())
    })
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
fn pasted(events: &[Do]) -> String {
    let mut name = String::from("found");
    for event in events.iter().take(8) {
        name.push('_');
        name.push_str(event.word());
    }
    if events.len() > 8 {
        name.push_str("_and_more");
    }
    // The events' fields print without their enums' names.
    let mut test = format!(
        "#[test]\nfn {name}() {{\n    use {{G::*, Press::*, S::*}};\n    Model::always(&[\n"
    );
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
    let first = from_env("CONSENT_MODEL_SEED", 1);
    let count = from_env("CONSENT_MODEL_COUNT", COUNT);
    let (mut asked, mut granted, mut answered) = (0, 0, 0);
    for seed in first..first.saturating_add(count) {
        let events = sequence(seed);
        if let Err(why) = quietly(|| Model::always(&events)) {
            let short = shorten(events, |events| {
                quietly(|| Model::always(events)).is_err_and(|other| kind(&other) == kind(&why))
            });
            let why = quietly(|| Model::always(&short)).err().unwrap_or(why);
            panic!(
                "seed {seed}: {why}\n\nThe shortest sequence that still fails, as a test to \
                 paste into consent/model.rs:\n\n{}\n",
                pasted(&short)
            );
        }
        // A tally, so a generator that stops reaching a press is seen.
        let mut model = Model::new();
        for event in &events {
            let before = model.consent.asking().len();
            model.event(*event);
            match event {
                Do::Press(..) | Do::Late(..) if model.consent.asking().len() < before => {
                    answered += 1
                }
                Do::Request(..) | Do::Page(..) if model.consent.asking().len() > before => {
                    asked += 1
                }
                Do::Request(..) | Do::Page(..) => granted += 1,
                _ => {}
            }
        }
    }
    assert!(
        asked > count && granted > count && answered > count / 2,
        "the generator reaches too little: {asked} asked, {granted} granted, {answered} answered"
    );
}

#[test]
fn a_failing_sequence_is_shortened_and_printed() {
    let events = [
        Do::File(true),
        Do::Footer,
        Do::Stop,
        Do::Request(S::Task(1), 2),
    ];
    let fails = |events: &[Do]| events.contains(&Do::Stop);
    let short = shorten(events.to_vec(), fails);
    assert_eq!(short, vec![Do::Stop]);
    assert_eq!(
        pasted(&short),
        "#[test]\nfn found_stop() {\n    use {G::*, Press::*, S::*};\n    Model::always(&[\n        Do::Stop,\n    ]);\n}"
    );
}

#[test]
fn a_violation_is_caught_with_its_words() {
    // A ledger that forgot its file is remote grants past the line with
    // nothing pressed.
    let mut model = Model::new();
    model.event(Do::File(true));
    model.consent.remote = None;
    let why = quietly(|| model.request(Step::Task(1), SIZE)).unwrap_err();
    assert!(why.contains("with nothing allowed"), "{why}");
}

#[test]
fn found_a_doubled_press_on_pages() {
    Model::always(&[
        Do::File(true),
        Do::Footer,
        Do::Page(0, 1, 1, G::Spread(0)),
        Do::Press(0, Press::Screen, true),
        Do::Press(0, Press::Screen, true),
        Do::Page(0, 1, 2, G::Run(5, 2)),
        Do::Late(0, Press::View),
    ]);
}

/// A summary's grant spent by its one read (found by planting the bug).
#[test]
fn found_file_request_press_again_again() {
    use {Press::*, S::*};
    Model::always(&[
        Do::File(true),
        Do::Request(Summary(0, 2), 2),
        Do::Press(0, Allow, true),
        Do::Again,
        Do::Again,
    ]);
}

/// The ask's figure is compared with the key's grant in place: taken out
/// to grow, it read as never pressed (found by the long run, 325,408,546,925,716).
#[test]
fn found_file_footer_page_press_page_page() {
    use {G::*, Press::*};
    Model::always(&[
        Do::File(true),
        Do::Footer,
        Do::Page(0, 2, 3, Run(7, 1)),
        Do::Press(0, Screen, true),
        Do::Page(0, 2, 2, Every),
        Do::Page(0, 2, 1, Run(29, 2)),
    ]);
}

/// A page under the line, granted beside a page still held, changes the
/// held one's "rest of the view": its ask is refigured under a new id
/// (found by the nightly's random seeds, 257,113,188,103,519).
#[test]
fn found_file_page_press_page_footer_page() {
    use {G::*, Press::*};
    Model::always(&[
        Do::File(true),
        Do::Page(0, 0, 0, Run(29, 0)),
        Do::Press(0, Screen, true),
        Do::Page(0, 0, 0, Spread(3)),
        Do::Footer,
        Do::Page(0, 0, 2, Run(4, 1)),
    ]);
}
