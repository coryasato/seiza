//! What a remote file's reads were allowed: one ledger every read of the
//! file goes through (`docs/DECISIONS.md`, "Scope", 2026-12-12, "What a
//! remote read was allowed is one ledger…").
//! Pure: no GPUI, no engine; the workbench asks it before a read and
//! draws its asks where each is drawn today.
//!
//! - **A read asks the ledger first** ([`Consent::request`] for a step's
//!   bytes, [`Consent::request_page`] for a page's row groups), and reads
//!   only with the [`Read`] a [`Answer::Granted`] hands out. A file from
//!   the device, or none, is granted at once ([`Consent::file`]).
//! - **Granted** where the read fetches [`ASK_ABOVE`] or less, or a live
//!   grant of its key covers it: a step's bytes up to what was allowed,
//!   a page's row groups among those allowed. A page under the line reads
//!   and its groups count as allowed, as before the ledger
//!   (`crate::table::ask`), so a page of the same key still held shows
//!   less of the view left, under a new id. Any other **asks**: one ask a key, with an id
//!   no other ask has had ([`AskId`]); a request with another figure
//!   replaces it under a new id, the same figure keeps it, and a step
//!   granted since drops it. A page held joins its key's ask (its figure
//!   the union's), and the ask is new.
//! - **A press names its ask** ([`Consent::answer`]): its id and the
//!   bytes the visitor was shown. An id that is gone, bytes that aren't
//!   the ask's (it changed under the pointer), or a press the ask doesn't
//!   draw change nothing. "Allow" grants a step's figure, "This screen"
//!   the held pages' groups, "Scroll freely" every group of the view, and
//!   "Not now" lets the ask go, granting nothing.
//! - **A summary's grant is one read:** the read it allows spends it.
//! - **A grouping's press covers its totals** ([`Consent::cover`]) while
//!   no filter is typed: only from a live grant, never from nothing.
//! - **A grant ends with its scope** ([`Consent::end`], [`Scope`]): the
//!   file (every key), a view (its keys), a view's filters (its pages,
//!   questions, totals, profiles, summaries), a task, a profile's rows,
//!   and DuckDB's stop, which ends every ask (a rebuild asks again) and
//!   every grant but the pages' and the open's (`docs/DECISIONS.md`,
//!   "Scope", 2026-12-12).
//! - **The open's grant outlives the file** for the tab's life: the
//!   footer's bytes allowed for an address cover any open of it with a
//!   footer no larger (DuckDB's reopen; a reload, handed back through
//!   [`Consent::restore`] from the tab's note, [`Consent::opened`]).
//!   "Open it as it is now" ends it ([`Scope::Open`]).
//!
//! Its cases: `consent/tests.rs`; its model test over random sequences:
//! `consent/model.rs`.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use crate::fetch::Layout;
use crate::remote::ASK_ABOVE;
use crate::task::TaskId;
use crate::views::ViewId;

/// What reads the file: handed out only with [`Answer::Granted`],
/// [`Consent::small`], or [`Consent::door`], so a reader that holds one
/// went through the ledger.
///
/// **Held until its query is sent** (a page read's until its read
/// answers, a task's from its turn until it ends): while one lives it's
/// counted ([`live_reads`]), and while measuring the page's host counts
/// a query that names the remote file sent while none does
/// (`web/src/main.ts`, `__tychoUngranted`; `perf/remote.ts` fails on
/// any).
#[derive(Debug, PartialEq, Eq)]
#[must_use]
pub struct Read(());

thread_local! {
    static LIVE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Read {
    fn new() -> Self {
        LIVE.with(|live| live.set(live.get() + 1));
        Read(())
    }
}

impl Drop for Read {
    fn drop(&mut self) {
        LIVE.with(|live| live.set(live.get().saturating_sub(1)));
    }
}

/// How many [`Read`]s live now: the probe of ungranted queries' count.
pub fn live_reads() -> usize {
    LIVE.with(std::cell::Cell::get)
}

/// The ledger one workbench keeps, shared with each of its tables' rows:
/// a page read asks it from the table's own source.
pub type Ledger = std::rc::Rc<std::cell::RefCell<Consent>>;

/// A reader whose name for the file is made before its reads are asked,
/// and the door each of its reads goes through instead
/// ([`Consent::door`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Door {
    /// A task's work, built as it's queued: the queue starts it only once
    /// [`Consent::request`] grants it again at its turn.
    Turn,
    /// A profile's scan, made at a sync: each stage's query is asked as
    /// it's due (the workbench's `Profiling::set_fetch`).
    Stage,
    /// The footer alone (`parquet_file_metadata`: the export's estimate,
    /// the profile's footer stage), which the open read and its grant
    /// covers.
    Footer,
}

/// An ask's id: never one an earlier ask had, in any key or file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AskId(pub u64);

/// A profile's stage: the sample's, or every row's, which covers its
/// bins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stage {
    Sample,
    Exact,
}

/// A read allowed by its bytes, and the scope of its grant.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Step {
    /// The open of the file at `address`: its footer's bytes.
    Open { address: String },
    /// A task's work, a pivot's field's values read as its task reads
    /// them.
    Task(TaskId),
    /// A grouped view's totals.
    Totals(ViewId),
    /// A catalog question of a view's `column` under its filters (their
    /// `WHERE`, `crate::filter::where_sql`'s).
    Question {
        view: ViewId,
        filters: Option<String>,
        column: String,
    },
    /// A profile's stage of `column`, `rows` the profile's key as text.
    Profile {
        view: ViewId,
        rows: String,
        column: String,
        stage: Stage,
    },
    /// The selection's summary, `ask` the readout's read: one read.
    Summary { view: ViewId, ask: u64 },
}

/// What a grant is of.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Key {
    Step(Step),
    /// A view's pages under its filter (`WHERE`, none unfiltered).
    Pages {
        view: ViewId,
        filter: Option<String>,
    },
}

impl Key {
    fn view(&self) -> Option<ViewId> {
        match self {
            Key::Step(Step::Totals(view))
            | Key::Step(Step::Question { view, .. })
            | Key::Step(Step::Profile { view, .. })
            | Key::Step(Step::Summary { view, .. })
            | Key::Pages { view, .. } => Some(*view),
            Key::Step(Step::Open { .. } | Step::Task(_)) => None,
        }
    }
}

/// Row groups, by place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Groups {
    Of(BTreeSet<usize>),
    /// Every group of the file: what a page whose rows can't be placed
    /// reads (no footer, or its count failed).
    Every,
}

impl Groups {
    pub fn of(groups: impl IntoIterator<Item = usize>) -> Self {
        Self::Of(groups.into_iter().collect())
    }

    fn join(&mut self, other: &Groups) {
        match (&mut *self, other) {
            (Groups::Of(mine), Groups::Of(theirs)) => mine.extend(theirs),
            _ => *self = Groups::Every,
        }
    }
}

/// A page read: the caller's name for it, its row groups, and every row
/// group of its view (what "Scroll freely" allows).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub page: u64,
    pub groups: Groups,
    pub view: Groups,
}

/// A request's answer.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    Granted(Read),
    /// Held: drawn as this ask.
    Ask(AskId),
}

impl Answer {
    pub fn granted(&self) -> bool {
        matches!(self, Answer::Granted(_))
    }
}

/// A press in an ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Press {
    /// A step's "Allow" (its button, "Read 318 MB").
    Allow,
    /// The table's "This screen": the held pages' groups.
    Screen,
    /// The table's "Scroll freely": every group of the view.
    View,
    NotNow,
}

/// What an ask shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Figure {
    /// A step's bytes.
    Bytes(u64),
    /// The held pages: what they fetch (`screen`), what the view's groups
    /// not yet allowed fetch (`rest`, all of them before a press), and
    /// whether a press was made under this key (asked again).
    Pages { screen: u64, rest: u64, again: bool },
}

/// An ask, as the frame draws it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub id: AskId,
    pub key: Key,
    pub figure: Figure,
    /// The held pages, by the caller's name, with their groups.
    held: BTreeMap<u64, Groups>,
    /// Every row group of the held pages' view.
    view: Groups,
}

impl Ask {
    /// The pages held for this ask, by the caller's name.
    pub fn pages(&self) -> impl Iterator<Item = u64> + '_ {
        self.held.keys().copied()
    }
}

/// A press that answered its ask.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answered {
    pub key: Key,
    /// Whether it allowed anything ("Not now" didn't).
    pub allowed: bool,
    /// The pages held for it, by the caller's name: each decides again.
    pub pages: Vec<u64>,
}

/// What was allowed.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Grant {
    Bytes(u64),
    Groups {
        every: bool,
        groups: BTreeSet<usize>,
        /// A press was made: an ask now is asked again.
        pressed: bool,
    },
}

/// What ends ([`Consent::end`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// The file closed or replaced: every grant and ask but the opens'
    /// grants.
    File,
    View(ViewId),
    /// The view's filters changed.
    Filters(ViewId),
    Task(TaskId),
    /// The profile's key changed from `rows`.
    ProfileRows(String),
    /// DuckDB stopped.
    Stop,
    /// "Open it as it is now": the address's open asks again.
    Open(String),
}

/// The remote file open: its size, and its footer once read.
#[derive(Debug, Clone, PartialEq)]
struct Remote {
    size: u64,
    layout: Option<Rc<Layout>>,
}

/// The ledger: one a workbench.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Consent {
    /// None: a file from the device, or none open: every read granted.
    remote: Option<Remote>,
    grants: Vec<(Key, Grant)>,
    asks: Vec<Ask>,
    /// The footer's bytes allowed for each address, for the tab's life.
    opens: BTreeMap<String, u64>,
    next: u64,
}

impl Consent {
    pub fn new() -> Self {
        Self::default()
    }

    /// The file open now: a remote one of `size` bytes, or (none) one from
    /// the device. Whatever was open before has ended ([`Scope::File`]).
    pub fn file(&mut self, remote: Option<u64>) {
        self.end(Scope::File);
        self.remote = remote.map(|size| Remote { size, layout: None });
    }

    /// The remote file's footer, read: its pages are costed by it from
    /// now on (before it, a page costs the file's size).
    /// The pages it lets go, each to decide again: those held whose
    /// figure is now under the line. An ask whose figure changed is new.
    pub fn footer(&mut self, layout: Rc<Layout>) -> Vec<(Key, u64)> {
        let Some(remote) = &mut self.remote else {
            return Vec::new();
        };
        remote.layout = Some(layout);
        let remote = remote.clone();
        let mut released = Vec::new();
        for ask in &mut self.asks {
            let covered = |groups: &Groups| {
                self.grants.iter().any(|(of, grant)| {
                    *of == ask.key
                        && matches!(grant, Grant::Groups { every, groups: allowed, .. }
                            if *every || matches!(groups, Groups::Of(of) if of.is_subset(allowed)))
                })
            };
            let going: Vec<u64> = ask
                .held
                .iter()
                .filter(|(_, groups)| remote.cost(groups) <= ASK_ABOVE || covered(groups))
                .map(|(page, _)| *page)
                .collect();
            for page in going {
                ask.held.remove(&page);
                released.push((ask.key.clone(), page));
            }
        }
        self.asks
            .retain(|ask| !matches!(ask.key, Key::Pages { .. }) || !ask.held.is_empty());
        let let_go: Vec<Key> = released.iter().map(|(key, _)| key.clone()).collect();
        self.refigure_renewing(&let_go);
        released
    }

    /// The footer's bytes allowed for `address`, from the tab's note.
    pub fn restore(&mut self, address: &str, bytes: u64) {
        let allowed = self.opens.entry(address.to_owned()).or_default();
        *allowed = (*allowed).max(bytes);
    }

    /// The footer's bytes allowed for `address`: what the tab's note
    /// keeps.
    pub fn opened(&self, address: &str) -> Option<u64> {
        self.opens.get(address).copied()
    }

    /// Every ask outstanding, oldest first.
    pub fn asking(&self) -> &[Ask] {
        &self.asks
    }

    /// The ask of `key`, if it asks.
    pub fn ask_of(&self, key: &Key) -> Option<&Ask> {
        self.asks.iter().find(|ask| ask.key == *key)
    }

    /// A read no ask can draw (the group editor's Pivot field's values):
    /// granted where it fetches no more than the line, or the file is from
    /// the device; none past it, nothing asked.
    pub fn small(&self, bytes: u64) -> Option<Read> {
        (self.remote.is_none() || bytes <= ASK_ABOVE).then(Read::new)
    }

    /// A reader's name for the file whose reads go through `door`.
    pub fn door(&self, door: Door) -> Read {
        let (Door::Turn | Door::Stage | Door::Footer) = door;
        Read::new()
    }

    /// Whether a remote file is open: none for one from the device.
    pub fn remote(&self) -> bool {
        self.remote.is_some()
    }

    /// Whether `step` has a live grant: what a grouping's press covers its
    /// totals from ([`Consent::cover`]).
    pub fn granted(&self, step: &Step) -> bool {
        self.grant(&Key::Step(step.clone())).is_some()
    }

    /// The row groups `key`'s pages may read unasked: every group
    /// (`true`), or these. None where nothing was allowed or read.
    pub fn allowed(&self, key: &Key) -> Option<(bool, &BTreeSet<usize>)> {
        match self.grant(key)? {
            Grant::Groups { every, groups, .. } => Some((*every, groups)),
            Grant::Bytes(_) => None,
        }
    }

    /// Whether a read of `groups` again, for `key`'s pages, reads now: only
    /// where a live grant holds them, however little it fetches (a row's
    /// nested values read whole, whose page is already drawn: being under
    /// the line isn't enough). Asks nothing and allows nothing; not
    /// allowed, what it would fetch, for the caller to say.
    pub fn read_again(&self, key: &Key, groups: &Groups) -> Result<Read, u64> {
        let Some(remote) = &self.remote else {
            return Ok(Read::new());
        };
        if self.covers(key, groups) {
            Ok(Read::new())
        } else {
            Err(remote.cost(groups))
        }
    }

    /// The press on what [`Consent::read_again`] said, shown `shown` bytes:
    /// `groups` allowed for `key`'s pages, as a table's "This screen" allows
    /// its own. The key's held pages it covers let go, each to decide
    /// again. Whether they are allowed now: not where the figure isn't the
    /// one shown, which changes nothing.
    pub fn allow_again(&mut self, key: &Key, groups: &Groups, shown: u64) -> bool {
        let Some(remote) = &self.remote else {
            return true;
        };
        if self.covers(key, groups) {
            return true;
        }
        if remote.cost(groups) != shown {
            return false;
        }
        let grant = self.grant_mut(key, Grant::no_groups());
        grant.allow(groups);
        if let Grant::Groups { pressed, .. } = grant {
            *pressed = true;
        }
        let mut let_go = Vec::new();
        if let Some(at) = self.asks.iter().position(|ask| ask.key == *key) {
            let going: Vec<u64> = self.asks[at]
                .held
                .iter()
                .filter(|(_, groups)| self.covers(key, groups))
                .map(|(page, _)| *page)
                .collect();
            for page in &going {
                self.asks[at].held.remove(page);
            }
            if self.asks[at].held.is_empty() {
                self.asks.remove(at);
            } else if !going.is_empty() {
                let_go.push(key.clone());
            }
        }
        self.refigure_renewing(&let_go);
        true
    }

    /// Whether `key`'s live grant holds every one of `groups`.
    fn covers(&self, key: &Key, groups: &Groups) -> bool {
        matches!(self.grant(key), Some(Grant::Groups { every, groups: allowed, .. })
            if *every || matches!(groups, Groups::Of(of) if of.is_subset(allowed)))
    }

    /// Whether step `step` reads `bytes` now: granted, or asked.
    pub fn request(&mut self, step: Step, bytes: u64) -> Answer {
        if self.remote.is_none() {
            return Answer::Granted(Read::new());
        }
        let key = Key::Step(step);
        let covered = match &key {
            Key::Step(Step::Open { address }) => {
                self.opens.get(address).is_some_and(|&b| b >= bytes)
            }
            _ => matches!(self.grant(&key), Some(Grant::Bytes(allowed)) if *allowed >= bytes),
        };
        if covered || bytes <= ASK_ABOVE {
            if matches!(key, Key::Step(Step::Summary { .. })) {
                self.grants.retain(|(of, _)| *of != key);
            }
            self.asks.retain(|ask| ask.key != key);
            return Answer::Granted(Read::new());
        }
        if let Some(ask) = self.asks.iter().find(|ask| ask.key == key)
            && ask.figure == Figure::Bytes(bytes)
        {
            return Answer::Ask(ask.id);
        }
        self.asks.retain(|ask| ask.key != key);
        let id = self.id();
        self.asks.push(Ask {
            id,
            key,
            figure: Figure::Bytes(bytes),
            held: BTreeMap::new(),
            view: Groups::of([]),
        });
        Answer::Ask(id)
    }

    /// Whether a page of `view`'s rows under `filter` reads now: granted
    /// (its groups allowed, or fetching no more than the line, which
    /// allows them), or held for its key's ask.
    pub fn request_page(&mut self, view: ViewId, filter: Option<&str>, page: Page) -> Answer {
        let Some(remote) = &self.remote else {
            return Answer::Granted(Read::new());
        };
        let key = Key::Pages {
            view,
            filter: filter.map(str::to_owned),
        };
        let cost = remote.cost(&page.groups);
        let at = self.grants.iter().position(|(of, _)| *of == key);
        if let Some(at) = at
            && let Grant::Groups { every, groups, .. } = &self.grants[at].1
            && (*every || matches!(&page.groups, Groups::Of(of) if of.is_subset(groups)))
        {
            self.withdraw_page(view, filter, page.page);
            return Answer::Granted(Read::new());
        }
        if cost <= ASK_ABOVE {
            self.withdraw_page(view, filter, page.page);
            let at = self.grants.iter().position(|(of, _)| *of == key);
            let grant = match at {
                Some(at) => &mut self.grants[at].1,
                None => {
                    self.grants.push((key, Grant::no_groups()));
                    &mut self.grants.last_mut().expect("pushed").1
                }
            };
            grant.allow(&page.groups);
            // The key's ask, if a page of it is still held, now shows less
            // of the view not yet allowed: a new figure, a new ask.
            self.refigure_renewing(&[]);
            return Answer::Granted(Read::new());
        }
        let mut ask = match self.asks.iter().position(|ask| ask.key == key) {
            Some(at) => self.asks.remove(at),
            None => Ask {
                id: AskId(0),
                key,
                figure: Figure::Bytes(0),
                held: BTreeMap::new(),
                view: Groups::of([]),
            },
        };
        let same = ask.held.get(&page.page) == Some(&page.groups) && ask.view == page.view;
        ask.held.insert(page.page, page.groups);
        ask.view = page.view;
        if !same || ask.id == AskId(0) {
            ask.id = self.id();
        }
        let id = ask.id;
        self.asks.push(ask);
        self.refigure();
        Answer::Ask(id)
    }

    /// Page `page` of `view` under `filter` isn't wanted (the table
    /// cancelled it): it leaves its ask, which is new if any page stays.
    pub fn withdraw_page(&mut self, view: ViewId, filter: Option<&str>, page: u64) {
        let key = Key::Pages {
            view,
            filter: filter.map(str::to_owned),
        };
        let Some(at) = self.asks.iter().position(|ask| ask.key == key) else {
            return;
        };
        if self.asks[at].held.remove(&page).is_none() {
            return;
        }
        if self.asks[at].held.is_empty() {
            self.asks.remove(at);
        } else {
            self.asks[at].id = self.id();
            self.refigure();
        }
    }

    /// Step `step`'s ask isn't wanted (its read was given up).
    pub fn withdraw(&mut self, step: Step) {
        let key = Key::Step(step);
        self.asks.retain(|ask| ask.key != key);
    }

    /// Step `step`'s grant and ask ended: a press answered for a read
    /// that no longer runs (a question whose view was switched as it was
    /// pressed) leaves nothing allowed, so the read asked again asks.
    pub fn revoke(&mut self, step: Step) {
        let key = Key::Step(step);
        self.grants.retain(|(of, _)| *of != key);
        self.asks.retain(|ask| ask.key != key);
    }

    /// A press on ask `id`, shown `shown` bytes. What it answered, or none
    /// where it changed nothing: an id that is gone, bytes that aren't the
    /// ask's, a press the ask doesn't draw.
    pub fn answer(&mut self, id: AskId, shown: u64, press: Press) -> Option<Answered> {
        let at = self.asks.iter().position(|ask| ask.id == id)?;
        let ask = &self.asks[at];
        let allowed = match (&ask.figure, press) {
            (Figure::Bytes(bytes), Press::Allow | Press::NotNow) if *bytes == shown => {
                press == Press::Allow
            }
            (Figure::Pages { screen, .. }, Press::Screen | Press::NotNow) if *screen == shown => {
                press == Press::Screen
            }
            (Figure::Pages { rest, .. }, Press::View) if *rest == shown => true,
            _ => return None,
        };
        let ask = self.asks.remove(at);
        if allowed {
            match (&ask.key, &ask.figure) {
                (Key::Step(Step::Open { address }), Figure::Bytes(bytes)) => {
                    self.restore(address, *bytes)
                }
                (_, Figure::Bytes(bytes)) => {
                    let grant = self.grant_mut(&ask.key, Grant::Bytes(0));
                    if let Grant::Bytes(allowed) = grant {
                        *allowed = (*allowed).max(*bytes);
                    }
                }
                (_, Figure::Pages { .. }) => {
                    let grant = self.grant_mut(&ask.key, Grant::no_groups());
                    if press == Press::View {
                        grant.allow(&ask.view);
                    } else {
                        for groups in ask.held.values() {
                            grant.allow(groups);
                        }
                    }
                    if let Grant::Groups { pressed, .. } = grant {
                        *pressed = true;
                    }
                }
            }
            self.refigure();
        }
        Some(Answered {
            pages: ask.pages().collect(),
            key: ask.key,
            allowed,
        })
    }

    /// `to` is covered wherever `from` was allowed (a grouping's press
    /// covers its totals): nothing where `from` has no live grant.
    pub fn cover(&mut self, from: &Step, to: Step) {
        if self.remote.is_none() || self.grant(&Key::Step(from.clone())).is_none() {
            return;
        }
        let key = Key::Step(to);
        self.asks.retain(|ask| ask.key != key);
        *self.grant_mut(&key, Grant::Bytes(0)) = Grant::Bytes(u64::MAX);
    }

    /// `scope` ended: its grants and asks go.
    pub fn end(&mut self, scope: Scope) {
        let ends = |key: &Key| match &scope {
            Scope::File => true,
            // Every key of a view is of its filters: its pages' and a
            // question's name them, a profile's rows and a summary's read
            // hold them, and its totals are covered only while none is
            // typed.
            Scope::View(view) | Scope::Filters(view) => key.view() == Some(*view),
            Scope::Task(task) => *key == Key::Step(Step::Task(*task)),
            Scope::ProfileRows(of) => {
                matches!(key, Key::Step(Step::Profile { rows, .. }) if rows == of)
            }
            Scope::Stop => !matches!(key, Key::Pages { .. }),
            Scope::Open(address) => {
                matches!(key, Key::Step(Step::Open { address: of }) if of == address)
            }
        };
        self.grants.retain(|(key, _)| !ends(key));
        if scope == Scope::Stop {
            self.asks.clear();
        } else {
            self.asks.retain(|ask| !ends(&ask.key));
        }
        match &scope {
            Scope::File => self.remote = None,
            Scope::Open(address) => {
                self.opens.remove(address);
            }
            _ => {}
        }
        self.refigure();
    }

    /// Refigures every ask of pages, and gives a new id to each whose
    /// figure changed or whose key is in `renew`: a press on the figure
    /// it showed before is a press on an ask that's gone.
    fn refigure_renewing(&mut self, renew: &[Key]) {
        let before: Vec<(AskId, Figure)> = self
            .asks
            .iter()
            .map(|ask| (ask.id, ask.figure.clone()))
            .collect();
        self.refigure();
        let changed: Vec<usize> = (0..self.asks.len())
            .filter(|&at| {
                let ask = &self.asks[at];
                let was = before.iter().find(|(id, _)| *id == ask.id);
                was.is_none_or(|(_, figure)| *figure != ask.figure) || renew.contains(&ask.key)
            })
            .collect();
        for at in changed {
            self.asks[at].id = self.id();
        }
    }

    fn id(&mut self) -> AskId {
        self.next += 1;
        AskId(self.next)
    }

    fn grant(&self, key: &Key) -> Option<&Grant> {
        self.grants
            .iter()
            .find(|(of, _)| of == key)
            .map(|(_, grant)| grant)
    }

    fn grant_mut(&mut self, key: &Key, or: Grant) -> &mut Grant {
        let at = match self.grants.iter().position(|(of, _)| of == key) {
            Some(at) => at,
            None => {
                self.grants.push((key.clone(), or));
                self.grants.len() - 1
            }
        };
        &mut self.grants[at].1
    }

    /// Every page ask's figures, from its pages and what's allowed.
    fn refigure(&mut self) {
        let Some(remote) = &self.remote else {
            return;
        };
        for ask in &mut self.asks {
            if !matches!(ask.key, Key::Pages { .. }) {
                continue;
            }
            let mut held = Groups::of([]);
            for groups in ask.held.values() {
                held.join(groups);
            }
            let screen = remote.cost(&held);
            let grant = self
                .grants
                .iter()
                .find(|(of, _)| *of == ask.key)
                .map(|(_, grant)| grant);
            let (again, rest) = match grant {
                Some(Grant::Groups {
                    pressed: true,
                    every,
                    groups,
                }) => (true, remote.rest(&ask.view, *every, groups)),
                _ => (false, remote.cost(&ask.view)),
            };
            ask.figure = Figure::Pages {
                screen,
                rest: rest.max(screen),
                again,
            };
        }
    }
}

impl Grant {
    fn no_groups() -> Self {
        Grant::Groups {
            every: false,
            groups: BTreeSet::new(),
            pressed: false,
        }
    }

    fn allow(&mut self, allowed: &Groups) {
        if let Grant::Groups { every, groups, .. } = self {
            match allowed {
                Groups::Every => *every = true,
                Groups::Of(of) => groups.extend(of),
            }
        }
    }
}

impl Remote {
    /// What a read of `groups` fetches: the footer's figure, the file's
    /// size before the footer is read or for groups it can't place.
    fn cost(&self, groups: &Groups) -> u64 {
        match (&self.layout, groups) {
            (Some(layout), Groups::Of(of)) => {
                layout.groups(&of.iter().copied().collect::<Vec<_>>())
            }
            (Some(layout), Groups::Every) => {
                layout.groups(&(0..layout.row_groups()).collect::<Vec<_>>())
            }
            (None, Groups::Of(of)) if of.is_empty() => 0,
            (None, _) => self.size,
        }
    }

    /// What `view`'s groups not in `allowed` fetch.
    fn rest(&self, view: &Groups, every: bool, allowed: &BTreeSet<usize>) -> u64 {
        if every {
            return 0;
        }
        match (&self.layout, view) {
            (Some(layout), Groups::Every) => self.cost(&Groups::of(
                (0..layout.row_groups()).filter(|group| !allowed.contains(group)),
            )),
            (_, Groups::Of(of)) => self.cost(&Groups::of(of.difference(allowed).copied())),
            (None, Groups::Every) => self.size,
        }
    }
}

#[cfg(test)]
mod model;
#[cfg(test)]
mod tests;
