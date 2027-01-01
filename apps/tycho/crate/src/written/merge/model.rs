//! The merge's model test: two tabs on one file making random changes
//! from a seed, each writing and hearing at random moments
//! (`docs/DECISIONS.md`, "Scope", 2026-12-19, "Two tabs on one file are
//! one set of views, merged…").
//!
//! **What a tab does** ([`Op`]): makes a view, changes one, renames one,
//! closes one, moves its list, shows another view (leaving the shown
//! one), takes what is held ("Show that version"), takes a step back
//! (`undo`), turns the switch off or on, finds a view its file doesn't
//! fit and forgets one, is closed and opened again, syncs with storage
//! (a change's write, or another tab's write heard), has a write fail
//! (its next merge must offer the same again), and writes from a
//! stale copy: merges with storage as it was before the other tab's last
//! write, which it hadn't heard yet, and writes over it (`localStorage`
//! has no lock across tabs). The clock stands still between some steps,
//! so two changes share a time, and is set back now and then.
//!
//! **Every other seed's file is a workbook of two sheets,** the tabs opened
//! on one each: every step above is of the sheet a tab shows, and a tab also
//! goes to the other sheet (some of its steps passing while that sheet's
//! views aren't made, when it can only sync), and reads its sheet with
//! another header's row, which closes that sheet's views.
//!
//! **What is held:**
//!
//! - every entry written is one the reader reads back as it is, All rows
//!   first (each sheet's before its others), no id twice
//!   (`tests::Storage::sync`), and a tab that isn't keeping writes nothing;
//! - **a view goes only by a close:** a tab on one sheet never costs the
//!   other sheet's views, which the next rule holds;
//! - **what is stored of a view never goes back** but by a stale write:
//!   each other write leaves every view at the version stored before or
//!   a later one, so a copy a tab holds is never written over a newer
//!   one, and a view a close took out was closed later than its last
//!   change;
//! - **nothing ever stored is lost once the tabs settle,** stale writes
//!   and all: each view is stored at its latest version stored, or a
//!   close later than that version was;
//! - **no `undo` restores a state from before another tab's change to
//!   that view:** the model keeps each view's steps beside the tab, each
//!   marked with how many of another tab's changes the view had taken,
//!   and a step back is always to one made since the last; and where the
//!   tab says there is no step, the model has none either;
//! - once the tabs stop and each has synced, **both have the same set of
//!   views, storage's:** in a few rounds, with nothing more to write;
//!   and the switch is on in both or off in both.
//!
//! `cargo test -p tycho written::merge::model` runs [`COUNT`] seeds from
//! 1; `MERGE_MODEL_SEED` and `MERGE_MODEL_COUNT` set the first and how
//! many, and `just tycho models` runs it long with the machines'. A
//! failure prints its seed and every step taken, not shortened: run the
//! seed again by `MERGE_MODEL_SEED=<seed> MERGE_MODEL_COUNT=1`.

use std::collections::BTreeMap;

use super::tests::{Storage, named, on, stale};
use super::*;
use crate::read::Corrections;
use crate::written::entry::tests::{sheet_all_rows, view};

/// The seeds an ordinary run tries.
const COUNT: u64 = 3_000;

/// The steps a seed takes before the tabs stop.
const STEPS: usize = 80;

const NAME: &str = "gcat.parquet";

/// The workbook's sheets, and the file's name.
const SHEETS: [&str; 2] = ["Orders", "March"];
const BOOK: &str = "book.xlsx";

/// The view `id` saying `name`, of `sheet` or of the file.
fn says(sheet: Option<&str>, id: &str, name: &str) -> Written {
    match sheet {
        Some(sheet) => on(sheet, id, name),
        None => named(id, name),
    }
}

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

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }
}

/// A view's steps as the log would hold them for one tab.
#[derive(Debug, Default, Clone)]
struct Steps {
    /// How many of another tab's changes the view has taken here.
    taken: u32,
    /// What the view said before each of this tab's changes, with `taken`
    /// as it was then.
    before: Vec<(String, u32)>,
}

/// One tab, and what a log beside it would know.
struct Side {
    tab: Tab,
    steps: BTreeMap<String, Steps>,
    /// The sheet shown, whose views aren't made while `reading`.
    sheet: Option<&'static str>,
    reading: bool,
    /// The header's row the sheets were last read with here.
    header: u32,
}

impl Side {
    fn new(id: &str, storage: &Storage, sheet: Option<&'static str>, now: u64) -> Self {
        let mut tab = match (&storage.entry, sheet) {
            (Some(entry), _) => Tab::back(id, entry, now),
            (None, None) => Tab::new(id, SourceKind::Parquet, NAME, view(ALL_ROWS_ID, 0), now),
            (None, Some(sheet)) => Tab::new(id, SourceKind::Xlsx, BOOK, sheet_all_rows(sheet), now),
        };
        if let Some(sheet) = sheet {
            tab.show_sheet(sheet_all_rows(sheet), None);
        }
        let steps = tab
            .ids()
            .into_iter()
            .map(|id| (id.to_owned(), Steps::default()))
            .collect();
        Self {
            tab,
            steps,
            sheet,
            reading: false,
            header: 0,
        }
    }

    /// The views of the file, or of the sheet shown: what the page lists.
    fn ids(&self) -> Vec<String> {
        let views = self.tab.of_sheet(self.sheet);
        views.iter().map(|view| id_of(view).to_owned()).collect()
    }

    /// Each view of the sheet shown starts again here, as one brought back.
    fn start_sheet(&mut self) {
        for id in self.ids() {
            self.steps.insert(id, Steps::default());
        }
    }

    /// All rows of the file, or of the sheet shown.
    fn all(&self) -> String {
        all_rows_id(self.sheet)
    }

    fn says(&self, id: &str) -> String {
        self.tab
            .view(id)
            .and_then(|view| view.name.clone())
            .unwrap_or_default()
    }

    /// The tab's order and front told again, as the workbench does after
    /// anything that changes its list.
    fn arrange(&mut self, order: &[String], front: &str) {
        let order: Vec<&str> = order.iter().map(String::as_str).collect();
        self.tab.arrange(&order, front);
    }

    /// Another tab's version of `id` is what this tab's view says now:
    /// its start here.
    fn start_again(&mut self, id: &str) {
        let steps = self.steps.entry(id.to_owned()).or_default();
        steps.taken += 1;
        steps.before.clear();
    }

    /// What is held for `id` is taken, as it is left or at "Show that
    /// version".
    fn leave(&mut self, id: &str) {
        match self.tab.leave(id) {
            Some(Held::Changed(_)) => self.start_again(id),
            Some(Held::Closed { .. }) => {
                self.steps.remove(id);
            }
            None => {}
        }
    }

    /// What a merge answered, carried out beside the tab.
    fn carry(&mut self, does: &[Does], tally: &mut Tally) {
        for does in does {
            match does {
                Does::Add(written) => {
                    tally.added += 1;
                    self.start_again(written.id.as_deref().unwrap());
                }
                Does::Change(written) => {
                    tally.changed += 1;
                    self.start_again(written.id.as_deref().unwrap());
                }
                Does::Hold { held, .. } => match held {
                    Held::Changed(_) => tally.held += 1,
                    Held::Closed { .. } => tally.held_closed += 1,
                },
                Does::Close(id) => {
                    tally.closed += 1;
                    self.steps.remove(id);
                }
                Does::SwitchOff => tally.off += 1,
                Does::SwitchOn => tally.on += 1,
                Does::Remove => tally.removed += 1,
            }
        }
    }
}

/// How often each thing happened, so an ordinary run is known to have
/// met them all.
#[derive(Debug, Default)]
struct Tally {
    added: u64,
    changed: u64,
    held: u64,
    held_closed: u64,
    closed: u64,
    off: u64,
    on: u64,
    undone: u64,
    undo_foreign: u64,
    undo_start: u64,
    ties: u64,
    taken: u64,
    tombstones: u64,
    stale: u64,
    healed: u64,
    removed: u64,
    refused: u64,
    switched: u64,
    read_anew: u64,
    elsewhere: u64,
}

/// Storage after a write, held to "never goes back": `latest` is each
/// view's last stored version since the entry was last made.
fn never_back(
    storage: &Storage,
    latest: &mut BTreeMap<String, Stamp>,
    tally: &mut Tally,
) -> Result<(), String> {
    let Some(entry) = &storage.entry else {
        latest.clear();
        return Ok(());
    };
    for view in &entry.views {
        let (id, stamp) = (id_of(view).to_owned(), Stamp::of(view));
        if let Some(before) = latest.get(&id) {
            if stamp < *before {
                return Err(format!("{id} went back from {before:?} to {stamp:?}"));
            }
            if stamp.at == before.at && stamp.by != before.by {
                tally.ties += 1;
            }
        }
        latest.insert(id, stamp);
    }
    // A view a close took out was closed later than its last change.
    for tombstone in &entry.closed {
        if let Some(before) = latest.get(&tombstone.id)
            && tombstone.at <= before.at
        {
            return Err(format!(
                "{} closed at {}, no later than its change at {}",
                tombstone.id, tombstone.at, before.at
            ));
        }
    }
    Ok(())
}

/// Every version and close ever stored, the latest of each id, while an
/// entry is stored: what the tabs must not lose.
#[derive(Default)]
struct Ever {
    views: BTreeMap<String, Stamp>,
    closes: BTreeMap<String, u64>,
}

impl Ever {
    fn note(&mut self, storage: &Storage) {
        let Some(entry) = &storage.entry else {
            *self = Self::default();
            return;
        };
        for view in &entry.views {
            let stamp = Stamp::of(view);
            let latest = self
                .views
                .entry(id_of(view).to_owned())
                .or_insert(stamp.clone());
            if stamp > *latest {
                *latest = stamp;
            }
        }
        for tombstone in &entry.closed {
            let latest = self.closes.entry(tombstone.id.clone()).or_insert(0);
            *latest = (*latest).max(tombstone.at);
        }
    }

    /// Whether what is stored still holds each, and how many a stale
    /// write had cost before the tabs healed it.
    fn held(&self, entry: &Entry) -> Result<(), String> {
        for (id, latest) in &self.views {
            match entry.view(id) {
                Some(view) if Stamp::of(view) >= *latest => {}
                Some(view) => {
                    return Err(format!(
                        "{id} ends at {:?}, and {latest:?} was stored",
                        Stamp::of(view)
                    ));
                }
                None if self.closes.get(id).is_some_and(|at| *at > latest.at) => {}
                None => return Err(format!("{id} is gone, never closed after {latest:?}")),
            }
        }
        Ok(())
    }
}

/// One seed: its steps, then the tabs stopped and synced. The error says
/// what broke; `trace` holds every step taken.
fn run(seed: u64, tally: &mut Tally, trace: &mut Vec<String>) -> Result<(), String> {
    let mut rng = Rng::new(seed);
    let mut storage = Storage::default();
    let mut now = 1_000;
    let workbook = seed.is_multiple_of(2);
    let sheet = |at: usize| workbook.then_some(SHEETS[at]);
    let mut sides = [
        Side::new("a", &storage, sheet(0), now),
        Side::new("b", &storage, sheet(1), now),
    ];
    let mut latest: BTreeMap<String, Stamp> = BTreeMap::new();
    let mut ever = Ever::default();
    let mut made = 0;
    // Storage's writes when each tab last read it, and storage before the
    // last write, its writes then, and which tab wrote: a stale copy.
    let mut synced = [0usize; 2];
    let mut before: Option<(Option<Entry>, usize, usize)> = None;
    let mut was_stale = false;

    for _ in 0..STEPS {
        // The clock stands still, runs, and now and then is set back.
        now = match rng.below(40) {
            0 => now - 20,
            _ => now + rng.below(3) as u64,
        };
        let which = rng.below(2);
        let tab_id = ["a", "b"][which];
        let side = &mut sides[which];
        let ids = side.ids();
        let front = side.tab.front().to_owned();
        let any = ids[rng.below(ids.len())].clone();
        let (at, all) = (side.sheet, side.all());
        // While a sheet is read none of its views is made: it is, or the
        // tab syncs.
        let roll = match (side.reading, workbook) {
            (true, _) => [100, 0][rng.below(2)],
            (false, true) => match rng.below(108) {
                100.. => 101 + rng.below(8).min(1),
                roll => roll,
            },
            (false, false) => rng.below(100),
        };
        let writes = storage.writes;
        let previous = storage.entry.clone();
        // All rows is never closed: in place of its close, a write fails.
        let refused = matches!(roll, 63..=69) && any == all;
        let read = refused || matches!(roll, 0..=29 | 95 | 101);
        let step = match roll {
            // Syncs: a change's write, or the other tab's write heard.
            0..=29 => {
                let does = storage.sync(&mut side.tab, now);
                side.carry(&does, tally);
                // A view that arrived doesn't always fit this tab's file,
                // which is known as it's made: of the sheet shown, read.
                for does in &does {
                    let Does::Add(written) = does else {
                        continue;
                    };
                    if written.source.sheet.as_deref() != at {
                        tally.elsewhere += 1;
                    } else if !side.reading && !is_all_rows(id_of(written)) && rng.below(8) == 0 {
                        let id = written.id.as_deref().unwrap();
                        side.tab.unopened(id);
                        side.steps.remove(id);
                        if rng.below(3) == 0 {
                            side.tab.forgot(id, now);
                        }
                    }
                }
                format!("sync: {} differences", does.len())
            }
            30..=39 => {
                made += 1;
                let id = format!("v{made}");
                side.tab.made(says(at, &id, &format!("made {made}")), now);
                side.steps.insert(id.clone(), Steps::default());
                format!("make {id}")
            }
            40..=62 => {
                made += 1;
                let before = side.says(&any);
                let mut written = says(at, &any, &format!("says {made}"));
                // A rename is a change with the name the visitor's.
                written.renamed = any != all && roll >= 58;
                if !side.tab.changed(written, now) {
                    return Err(format!("a change of {any} was no change"));
                }
                let steps = side.steps.entry(any.clone()).or_default();
                steps.before.push((before, steps.taken));
                format!("change {any}")
            }
            63..=69 if any != all => {
                side.tab.closed(&any, now);
                side.steps.remove(&any);
                let order = side.ids();
                let front = side.tab.front().to_owned();
                side.arrange(&order, &front);
                format!("close {any}")
            }
            70..=74 => {
                let mut order = ids.clone();
                if order.len() > 2 {
                    let from = 1 + rng.below(order.len() - 1);
                    let moved = order.remove(from);
                    order.insert(1 + rng.below(order.len()), moved);
                }
                side.arrange(&order, &front);
                format!("move to {order:?}")
            }
            // Another view shown: the shown one is left.
            75..=81 => {
                side.leave(&front);
                let order = side.ids();
                let to = if order.contains(&any) { any } else { all };
                side.arrange(&order, &to);
                format!("show {to}, leaving {front}")
            }
            82..=84 => {
                if side.tab.held(&front).is_some() {
                    tally.taken += 1;
                }
                side.leave(&front);
                format!("show that version of {front}")
            }
            85..=91 => {
                let known = side.steps.entry(front.clone()).or_default();
                match side.tab.undo(&front) {
                    Undo::Step => {
                        let Some((before, taken)) = known.before.pop() else {
                            return Err(format!("undo in {front} has a step the log doesn't"));
                        };
                        if taken != known.taken {
                            return Err(format!(
                                "undo in {front} restores a state from before another tab's change"
                            ));
                        }
                        let mut written = says(at, &front, &before);
                        if before.is_empty() {
                            written.name = None;
                        }
                        if !side.tab.undone(written, now) {
                            return Err(format!("undo in {front} changed nothing"));
                        }
                        tally.undone += 1;
                    }
                    at => {
                        if !known.before.is_empty() {
                            return Err(format!(
                                "undo in {front} has no step, and the log has {}",
                                known.before.len()
                            ));
                        }
                        match at {
                            Undo::Foreign => tally.undo_foreign += 1,
                            _ => tally.undo_start += 1,
                        }
                    }
                }
                format!("undo in {front}")
            }
            92..=94 => {
                if side.tab.keeping() {
                    storage.off(&mut side.tab, now);
                    "switch off".to_owned()
                } else {
                    side.tab.on(now);
                    "switch on".to_owned()
                }
            }
            // The tab is closed (its last write as it hides) and opened
            // again on what is stored.
            95 => {
                let does = storage.sync(&mut side.tab, now);
                side.carry(&does, tally);
                // A workbook, at the sheet it was last in front on.
                let kept = storage.entry.as_ref().and_then(Entry::opens_at);
                let on = match (at, kept) {
                    (Some(_), Some((kept, _))) => SHEETS.into_iter().find(|has| *has == kept),
                    _ => at,
                };
                *side = Side::new(tab_id, &storage, on, now);
                "closed and opened again".to_owned()
            }
            // The sheet on its way in is read: its views are made.
            100 => {
                side.tab.made_again();
                side.reading = false;
                side.start_sheet();
                format!("{at:?} is read")
            }
            // To the other sheet: what this one has written as it goes, the
            // view it shows there its first or its last.
            101 => {
                tally.switched += 1;
                side.tab.leave_sheet();
                let does = storage.sync(&mut side.tab, now);
                side.carry(&does, tally);
                let to = SHEETS[usize::from(at == Some(SHEETS[0]))];
                let there = side.tab.of_sheet(Some(to));
                let last = there.last().map(|view| id_of(view).to_owned());
                let front = last.filter(|_| rng.below(2) == 0);
                side.tab.show_sheet(sheet_all_rows(to), front.as_deref());
                side.sheet = Some(to);
                side.reading = true;
                format!("to {to}, {front:?} in front")
            }
            // The sheet shown, under another header's row: its views close.
            102 => {
                tally.read_anew += 1;
                let sheet = at.unwrap_or_default();
                side.tab.leave_sheet();
                side.tab.close_sheet(sheet, now);
                side.header += 1;
                let mut anew = sheet_all_rows(sheet);
                anew.source.read = Some(Corrections {
                    header: Some(side.header * 2 + which as u32),
                    ..Corrections::default()
                });
                side.tab.changed(anew.clone(), now);
                side.tab.show_sheet(anew, None);
                side.tab.made_again();
                side.steps.retain(|id, _| side.tab.view(id).is_some());
                side.start_sheet();
                if side.ids() != [all] {
                    return Err(format!("{sheet} read anew lists {:?}", side.ids()));
                }
                format!("{sheet} under another header")
            }
            // A stale write: this tab merges with storage as it was before
            // the other tab's last write, which it read last and hasn't
            // heard since, and writes over it.
            96..=99 => match &before {
                Some((old, at, by))
                    if *by != which && synced[which] == *at && side.tab.keeping() =>
                {
                    let old = old.clone();
                    let does = stale(&mut storage, old.as_ref(), &mut side.tab, now);
                    side.carry(&does, tally);
                    if storage.writes > writes {
                        tally.stale += 1;
                        was_stale = true;
                    }
                    "a stale write".to_owned()
                }
                _ => "nothing".to_owned(),
            },
            // A write the page couldn't store: the merge is taken, and the
            // next offers the same again.
            _ if refused => {
                let merged = merge(storage.entry.as_ref(), &side.tab, now);
                side.tab.take(storage.entry.as_ref(), &merged);
                side.carry(&merged.does, tally);
                if merged.does.contains(&Does::Remove) {
                    storage.entry = None;
                }
                let again = merge(storage.entry.as_ref(), &side.tab, now);
                if again.entry != merged.entry {
                    return Err(format!(
                        "a write that failed offered {:?}, then {:?}",
                        merged.entry, again.entry
                    ));
                }
                tally.refused += u64::from(merged.entry.is_some());
                "a write that failed".to_owned()
            }
            _ => "nothing".to_owned(),
        };
        if storage.writes > writes {
            before = Some((previous, writes, which));
        } else if previous.is_some() && storage.entry.is_none() {
            // The switch turned off: the other tab may still write from a
            // copy that has the entry.
            before = Some((previous, writes, which));
        } else if storage.entry.is_none() {
            before = None;
        }
        if read || storage.writes > writes {
            synced[which] = storage.writes;
        }
        trace.push(format!("{now} {tab_id}: {step}"));
        if was_stale {
            // A stale write may go back: what it left is the next writes'
            // ground, and what it cost is the tabs' to heal.
            was_stale = false;
            latest.clear();
            never_back(&storage, &mut latest, tally)?;
        } else if storage.writes > writes || storage.entry.is_none() {
            let healing = storage.entry.as_ref().is_some_and(|entry| {
                entry.views.iter().any(|view| {
                    latest
                        .get(id_of(view))
                        .is_some_and(|before| Stamp::of(view) > *before)
                        && ever.views.get(id_of(view)) == Some(&Stamp::of(view))
                })
            });
            never_back(&storage, &mut latest, tally)?;
            tally.healed += u64::from(healing);
        }
        ever.note(&storage);
        // The list is All rows first, no id twice, the shown view in it.
        for side in &sides {
            let ids = side.ids();
            let mut unique = ids.clone();
            unique.sort();
            unique.dedup();
            if ids.first() != Some(&side.all())
                || unique.len() != ids.len()
                || !ids.iter().any(|id| id == side.tab.front())
            {
                return Err(format!("a list of {ids:?}, showing {}", side.tab.front()));
            }
        }
    }

    // The tabs stop; each syncs until neither has anything to write or to
    // take.
    let mut rounds = 0;
    loop {
        let writes = storage.writes;
        let mut differences = 0;
        for side in &mut sides {
            let does = storage.sync(&mut side.tab, now);
            side.carry(&does, tally);
            differences += does.len();
            never_back(&storage, &mut latest, tally)?;
            ever.note(&storage);
        }
        trace.push(format!("round {rounds}: {differences} differences"));
        if storage.writes == writes && differences == 0 {
            break;
        }
        rounds += 1;
        if rounds > 4 {
            return Err("the tabs never settled".into());
        }
    }
    let [a, b] = &sides;
    match &storage.entry {
        None => {
            if a.tab.keeping() || b.tab.keeping() {
                return Err("nothing stored, and a tab still keeping".into());
            }
        }
        Some(entry) => {
            if !(a.tab.keeping() && b.tab.keeping()) {
                return Err("an entry stored, and a tab not keeping".into());
            }
            let mut kept: Vec<(String, Stamp)> = entry
                .views
                .iter()
                .map(|view| (id_of(view).to_owned(), Stamp::of(view)))
                .collect();
            kept.sort();
            for side in [a, b] {
                if side.tab.settled() != kept {
                    return Err(format!(
                        "a tab ends with {:?}, and storage with {kept:?}",
                        side.tab.settled()
                    ));
                }
            }
            tally.tombstones += entry.closed.len() as u64;
            ever.held(entry)?;
        }
    }
    Ok(())
}

fn from_env(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(default)
}

#[test]
fn random_sequences_hold_what_must_always_hold() {
    let first = from_env("MERGE_MODEL_SEED", 1);
    let count = from_env("MERGE_MODEL_COUNT", COUNT);
    let mut tally = Tally::default();
    for seed in first..first.saturating_add(count) {
        let mut trace = Vec::new();
        if let Err(why) = run(seed, &mut tally, &mut trace) {
            panic!("seed {seed}: {why}\n{}", trace.join("\n"));
        }
    }
    // An ordinary run meets every difference a tab can be handed, a tie
    // between the tabs, and `undo` at each place it can stand.
    if count >= COUNT {
        let Tally {
            added,
            changed,
            held,
            held_closed,
            closed,
            off,
            on,
            undone,
            undo_foreign,
            undo_start,
            ties,
            taken,
            tombstones,
            stale,
            healed,
            removed,
            refused,
            switched,
            read_anew,
            elsewhere,
        } = tally;
        for (what, times) in [
            ("a view added", added),
            ("a parked view changed", changed),
            ("a change held", held),
            ("a close held", held_closed),
            ("a parked view closed", closed),
            ("the switch off heard", off),
            ("the switch on heard", on),
            ("a step undone", undone),
            ("undo at another tab's change", undo_foreign),
            ("undo at a view's start", undo_start),
            ("two changes of one time", ties),
            ("a held change taken", taken),
            ("a tombstone left at the end", tombstones),
            ("a stale write", stale),
            ("a stale write healed", healed),
            ("a stale write over an off removed", removed),
            ("a write that failed", refused),
            ("a tab to the other sheet", switched),
            ("a sheet under another header", read_anew),
            ("a view added on a sheet not shown", elsewhere),
        ] {
            assert!(times >= 20, "{what}: {times} times in {count} seeds");
        }
    }
}
