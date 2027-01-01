//! The merge's cases: two tabs on one file, each acting on its own views
//! and syncing with what is stored. The model over random sequences is
//! `model.rs`.

use super::*;
use crate::read::Corrections;
use crate::written::entry::tests::{sheet_all_rows, sheet_view, view};
use crate::written::entry::{Found, all_rows_id, read};

const NAME: &str = "gcat.parquet";

/// What a browser's storage holds of the file, and how often it was
/// written.
#[derive(Default)]
pub(super) struct Storage {
    pub entry: Option<Entry>,
    pub writes: usize,
}

impl Storage {
    /// `tab` merges with what is stored, takes the differences, and
    /// writes if it has anything of its own: what a change's write, the
    /// tab's hiding, and another tab's write heard all do. Every entry
    /// written is one the reader reads back as it is.
    pub fn sync(&mut self, tab: &mut Tab, now: u64) -> Vec<Does> {
        let merged = merge(self.entry.as_ref(), tab, now);
        tab.take(self.entry.as_ref(), &merged);
        // A stale write over this tab's off: removed again.
        if merged.does.contains(&Does::Remove) {
            self.entry = None;
        }
        if let Some(entry) = merged.entry {
            assert_eq!(
                read(&entry.key(), &entry.text()),
                Found::Read(entry.clone()),
                "an entry written is read back as it is"
            );
            assert!(tab.keeping(), "a tab that isn't keeping writes nothing");
            tab.wrote(&entry);
            self.entry = Some(entry);
            self.writes += 1;
        }
        merged.does
    }

    /// The switch turned off in `tab`: the entry is removed at once.
    pub fn off(&mut self, tab: &mut Tab, now: u64) {
        tab.turned_off(now);
        self.entry = None;
    }

    /// The stored views' ids, in order.
    pub fn ids(&self) -> Vec<&str> {
        self.entry
            .iter()
            .flat_map(|entry| &entry.views)
            .map(id_of)
            .collect()
    }

    fn name(&self, id: &str) -> Option<&str> {
        self.entry.as_ref()?.view(id)?.name.as_deref()
    }
}

/// The view under `id`, saying `name`.
pub(super) fn named(id: &str, name: &str) -> Written {
    Written {
        name: Some(name.into()),
        ..view(id, 0)
    }
}

fn tab(id: &str) -> Tab {
    Tab::new(id, SourceKind::Parquet, NAME, view(ALL_ROWS_ID, 0), 100)
}

/// Tab `a` keeping All rows and `x`, and tab `b` opened on what it
/// stored, both settled.
fn two() -> (Storage, Tab, Tab) {
    let mut storage = Storage::default();
    let mut a = tab("a");
    a.on(100);
    a.made(named("x", "x1"), 110);
    storage.sync(&mut a, 110);
    let mut b = Tab::back("b", storage.entry.as_ref().unwrap(), 120);
    storage.sync(&mut b, 120);
    assert!(storage.sync(&mut a, 120).is_empty());
    (storage, a, b)
}

// ---------- A workbook's sheets ----------

/// The view `id` of `sheet`, saying `name`.
pub(super) fn on(sheet: &str, id: &str, name: &str) -> Written {
    Written {
        name: Some(name.into()),
        ..sheet_view(sheet, id, 0)
    }
}

/// A tab of the workbook opened on `sheet`, nothing of it stored.
fn book(id: &str, sheet: &str) -> Tab {
    let all_rows = sheet_all_rows(sheet);
    Tab::new(id, SourceKind::Xlsx, "book.xlsx", all_rows, 100)
}

/// `tab` goes to `sheet`, as the page does: what it has of the one it leaves
/// stored, the next one's views made at once.
fn goes(tab: &mut Tab, storage: &mut Storage, sheet: &str, now: u64) -> bool {
    tab.leave_sheet();
    storage.sync(tab, now);
    let had = tab.show_sheet(sheet_all_rows(sheet), None);
    tab.made_again();
    had
}

/// Two tabs of one workbook, `a` on Orders with the view `x`, `b` on March
/// with `m`, each settled.
fn two_sheets() -> (Storage, Tab, Tab) {
    let mut storage = Storage::default();
    let mut a = book("a", "Orders");
    a.on(100);
    a.made(on("Orders", "x", "x1"), 110);
    storage.sync(&mut a, 110);
    let mut b = Tab::back("b", storage.entry.as_ref().unwrap(), 120);
    assert!(!b.show_sheet(sheet_all_rows("March"), None));
    b.made(on("March", "m", "m1"), 121);
    storage.sync(&mut b, 122);
    storage.sync(&mut a, 123);
    (storage, a, b)
}

fn names(views: &[Written]) -> Vec<&str> {
    views.iter().map(id_of).collect()
}

/// A switch closes nothing: the sheet left keeps its views in the tab and in
/// storage, whichever tab writes next.
#[test]
fn a_tab_on_another_sheet_never_closes_a_sheets_views() {
    let (mut storage, mut a, b) = two_sheets();
    let (orders, march) = (all_rows_id(Some("Orders")), all_rows_id(Some("March")));
    assert_eq!(storage.ids(), [&*orders, "x", &*march, "m"]);
    assert_eq!((a.sheet(), b.sheet()), (Some("Orders"), Some("March")));
    assert!(goes(&mut a, &mut storage, "March", 130));
    assert_eq!(a.sheet(), Some("March"));
    a.arrange(&[&march, "m"], "m");
    a.changed(on("March", "m", "m2"), 131);
    storage.sync(&mut a, 131);
    assert!(storage.entry.as_ref().unwrap().closed.is_empty());
    assert_eq!(storage.name("x"), Some("x1"));
    assert_eq!(names(&a.of_sheet(Some("Orders"))), [&*orders, "x"]);
    assert_eq!(names(&b.of_sheet(Some("March"))), [&*march, "m"]);
    // It was last in front, so the workbook opens there.
    assert_eq!(storage.entry.as_ref().unwrap().front.as_deref(), Some("m"));
    // Back on Orders, `x` in front where the page says it was.
    a.leave_sheet();
    assert!(a.show_sheet(sheet_all_rows("Orders"), Some("x")));
    assert_eq!(a.front(), "x");
    // A front of another sheet is none of this one's.
    a.show_sheet(sheet_all_rows("March"), Some("x"));
    assert_eq!(a.front(), march);
}

/// Another tab's work on a sheet not shown is taken at once, never held: a
/// view made, changed, and closed there.
#[test]
fn what_another_tab_does_on_another_sheet_is_taken_and_never_held() {
    let (mut storage, mut a, mut b) = two_sheets();
    b.made(on("March", "n", "n1"), 130);
    storage.sync(&mut b, 130);
    assert!(matches!(&storage.sync(&mut a, 131)[..], [Does::Add(view)] if id_of(view) == "n"));
    assert_eq!(a.sheet(), Some("Orders"));
    b.changed(on("March", "n", "n2"), 132);
    b.closed("m", 133);
    storage.sync(&mut b, 133);
    let does = storage.sync(&mut a, 134);
    assert!(does.contains(&Does::Close("m".into())), "{does:?}");
    assert!(does.iter().any(|does| matches!(does, Does::Change(_))));
    let march = a.of_sheet(Some("March"));
    assert_eq!(march.last().unwrap().name.as_deref(), Some("n2"));
    assert_eq!(names(&march), [&*all_rows_id(Some("March")), "n"]);
}

/// Of the sheet a tab is on its way to, nothing is held for the view in
/// front: none of its views is made, so each is made as storage has it.
#[test]
fn nothing_is_held_while_a_sheet_is_read() {
    let (mut storage, mut a, mut b) = two_sheets();
    a.leave_sheet();
    a.show_sheet(sheet_all_rows("March"), Some("m"));
    assert_eq!(a.front(), "m");
    b.changed(on("March", "m", "m2"), 130);
    storage.sync(&mut b, 130);
    assert!(matches!(&storage.sync(&mut a, 131)[..], [Does::Change(_)]));
    assert_eq!(a.view("m").unwrap().name.as_deref(), Some("m2"));
    // Made, the view in front holds as any does.
    a.made_again();
    b.changed(on("March", "m", "m3"), 132);
    storage.sync(&mut b, 132);
    assert!(matches!(
        &storage.sync(&mut a, 133)[..],
        [Does::Hold { .. }]
    ));
    // Left for another sheet with it held, it takes it.
    a.leave_sheet();
    assert_eq!(a.view("m").unwrap().name.as_deref(), Some("m3"));
    assert_eq!(a.held("m"), None);
}

/// Closed in another tab while its sheet is still read, the view in front
/// gives its place to its sheet's All rows: it is no view of this tab's.
#[test]
fn a_view_in_front_closed_while_its_sheet_is_read_leaves_all_rows_there() {
    let (mut storage, mut a, mut b) = two_sheets();
    a.leave_sheet();
    a.show_sheet(sheet_all_rows("March"), Some("m"));
    b.closed("m", 130);
    storage.sync(&mut b, 130);
    assert_eq!(storage.sync(&mut a, 131), [Does::Close("m".into())]);
    assert_eq!(a.front(), all_rows_id(Some("March")));
    assert_eq!(a.sheet(), Some("March"));
    a.made_again();
    storage.sync(&mut a, 132);
    let front = storage.entry.as_ref().unwrap().front.clone();
    assert_eq!(front, Some(all_rows_id(Some("March"))));
}

/// A new header's row closes that sheet's views, never its All rows, and no
/// other sheet's.
#[test]
fn a_new_header_row_closes_one_sheets_views() {
    let (mut storage, mut a, mut b) = two_sheets();
    a.close_sheet("Orders", 140);
    let mut anew = sheet_all_rows("Orders");
    anew.source.read = Some(Corrections {
        header: Some(4),
        ..Corrections::default()
    });
    assert!(a.changed(anew.clone(), 140));
    storage.sync(&mut a, 140);
    let (orders, march) = (all_rows_id(Some("Orders")), all_rows_id(Some("March")));
    assert_eq!(storage.ids(), [&*orders, &*march, "m"]);
    let entry = storage.entry.as_ref().unwrap();
    assert_eq!(entry.read_of(Some("Orders")).header, Some(4));
    assert_eq!(entry.closed.len(), 1);
    storage.sync(&mut b, 141);
    assert_eq!(names(&b.of_sheet(Some("Orders"))), [&*orders]);
}

/// All rows as Tycho opened it is no tab's change, whatever it is handed
/// with: under its sheet's id, at no time, by no tab.
#[test]
fn all_rows_as_it_opens_is_nobodys_change() {
    let handed = Written {
        id: Some("x9".into()),
        at: Some(900),
        by: Some("z".into()),
        ..sheet_all_rows("March")
    };
    let orders = sheet_all_rows("Orders");
    let mut a = Tab::new("a", SourceKind::Xlsx, "book.xlsx", orders.clone(), 100);
    a.show_sheet(handed, None);
    let had: Vec<Written> = a.views().cloned().collect();
    assert_eq!(had, [orders, sheet_all_rows("March")]);
}

/// The sheet shown is the entry's to open at: going to one this tab has
/// already writes that and nothing else, and staying writes nothing.
#[test]
fn another_sheet_shown_is_written_as_the_one_in_front() {
    let (mut storage, _, mut b) = two_sheets();
    let entry = storage.entry.clone().unwrap();
    assert_eq!(entry.front, Some(all_rows_id(Some("March"))));
    b.show_sheet(sheet_all_rows("March"), None);
    assert_eq!(merge(storage.entry.as_ref(), &b, 130).entry, None);
    b.show_sheet(sheet_all_rows("Orders"), None);
    storage.sync(&mut b, 131);
    let now = storage.entry.clone().unwrap();
    assert_eq!(now.front, Some(all_rows_id(Some("Orders"))));
    assert_eq!(now.views, entry.views);
}

/// How a sheet is read next is what its All rows says: a sheet opened
/// otherwise than it was kept says so there, its filters as they were, and
/// the other tab reads it so from then on. Read so already, nothing changes.
#[test]
fn a_sheets_reading_is_its_all_rows() {
    let (mut storage, mut a, mut b) = two_sheets();
    let orders = all_rows_id(Some("Orders"));
    a.changed(on("Orders", &orders, "says"), 130);
    storage.sync(&mut a, 130);
    let read = Some(Corrections {
        header: Some(4),
        ..Corrections::default()
    });
    a.read_as(Some("Orders"), read.clone(), 131);
    a.read_as(Some("May"), read.clone(), 131);
    storage.sync(&mut a, 131);
    storage.sync(&mut b, 132);
    let all = b.view(&orders).unwrap();
    assert_eq!(
        (&all.source.read, all.name.as_deref()),
        (&read, Some("says"))
    );
    let entry = storage.entry.clone().unwrap();
    assert_eq!(entry.read_of(Some("Orders")).header, Some(4));
    assert_eq!(entry.read_of(Some("March")), Corrections::default());
    b.read_as(Some("Orders"), read, 133);
    assert!(storage.sync(&mut b, 133).is_empty());
    assert_eq!(storage.entry, Some(entry));
}

/// A view closed leaves its own sheet's All rows in front, and All rows of a
/// sheet is never closed, nor left unopened.
#[test]
fn a_sheets_all_rows_stands_in_for_a_view_that_goes() {
    let (mut storage, mut a, _) = two_sheets();
    let orders = all_rows_id(Some("Orders"));
    a.arrange(&[&orders, "x"], "x");
    a.closed("x", 130);
    assert_eq!(a.front(), orders);
    a.closed(&orders, 131);
    assert!(!a.unopened(&orders));
    assert_eq!(names(&a.of_sheet(Some("Orders"))), [&*orders]);
    a.made(on("Orders", "y", "y1"), 132);
    a.arrange(&[&orders, "y"], "y");
    assert!(a.unopened("y"));
    assert_eq!(a.front(), orders);
    storage.sync(&mut a, 133);
}

/// One this tab hasn't open stays after a view of its own sheet, so each
/// sheet's All rows stays first and the entry is read back.
#[test]
fn a_view_not_open_keeps_its_place_among_its_own_sheets() {
    let (mut storage, mut a, mut b) = two_sheets();
    // Stored: Orders, x, March, m, then y of Orders, which doesn't fit `b`.
    a.made(on("Orders", "y", "y1"), 130);
    storage.sync(&mut a, 130);
    storage.sync(&mut b, 131);
    assert!(b.unopened("y"));
    // `b` lists March before Orders.
    let mut back = Tab::back("c", storage.entry.as_ref().unwrap(), 140);
    assert!(back.unopened("y"));
    back.views.sort_by_key(|mine| !mine.is_of(Some("March")));
    back.moved = true;
    storage.sync(&mut back, 141);
    let (orders, march) = (all_rows_id(Some("Orders")), all_rows_id(Some("March")));
    assert_eq!(storage.ids(), [&*march, "m", &*orders, "x", "y"]);
}

/// A sheet's list moved leaves every other sheet's where it is.
#[test]
fn a_sheets_list_is_arranged_among_its_own_places() {
    let (mut storage, mut a, _) = two_sheets();
    a.made(on("Orders", "y", "y1"), 130);
    let (orders, march) = (all_rows_id(Some("Orders")), all_rows_id(Some("March")));
    assert_eq!(a.ids(), [&*orders, "x", &*march, "m", "y"]);
    a.arrange(&[&orders, "y", "x"], "y");
    assert_eq!(a.ids(), [&*orders, "y", &*march, "m", "x"]);
    storage.sync(&mut a, 131);
    // Told the same again, nothing moved.
    a.arrange(&[&orders, "y", "x"], "y");
    assert_eq!(merge(storage.entry.as_ref(), &a, 132).entry, None);
}

fn changed(name: &str) -> Does {
    Does::Change(Box::new(named("x", name)))
}

/// `does` with each view's stamp taken off, to compare by what it says.
fn bare(does: Vec<Does>) -> Vec<Does> {
    let strip = |written: Box<Written>| {
        Box::new(Written {
            at: Some(0),
            by: None,
            ..*written
        })
    };
    does.into_iter()
        .map(|does| match does {
            Does::Add(written) => Does::Add(strip(written)),
            Does::Change(written) => Does::Change(strip(written)),
            Does::Hold {
                id,
                held: Held::Changed(written),
            } => Does::Hold {
                id,
                held: Held::Changed(strip(written)),
            },
            other => other,
        })
        .collect()
}

fn held(name: &str) -> Does {
    Does::Hold {
        id: "x".into(),
        held: Held::Changed(Box::new(named("x", name))),
    }
}

#[test]
fn a_tab_that_isnt_keeping_writes_nothing() {
    let mut storage = Storage::default();
    let mut a = tab("a");
    a.made(named("x", "x1"), 110);
    a.changed(named("x", "x2"), 111);
    a.closed("x", 112);
    assert_eq!(merge(None, &a, 113), Merged::default());
    assert!(storage.sync(&mut a, 113).is_empty());
    assert_eq!((storage.writes, storage.entry.is_none()), (0, true));
}

#[test]
fn the_switch_on_writes_every_open_view() {
    let mut storage = Storage::default();
    let mut a = tab("a");
    a.made(named("x", "x1"), 110);
    a.made(named("y", "y1"), 111);
    a.arrange(&[ALL_ROWS_ID, "y", "x"], "y");
    a.on(120);
    storage.sync(&mut a, 120);
    let entry = storage.entry.as_ref().unwrap();
    assert_eq!(storage.ids(), [ALL_ROWS_ID, "y", "x"]);
    assert_eq!(entry.front.as_deref(), Some("y"));
    assert_eq!(
        (entry.kind, entry.name.as_str()),
        (SourceKind::Parquet, NAME)
    );
    // All rows as Tycho opened it is no change of the visitor's; a view
    // made here is this tab's, at its time.
    assert_eq!(
        Stamp::of(entry.view(ALL_ROWS_ID).unwrap()),
        Stamp { at: 0, by: None }
    );
    assert_eq!(
        Stamp::of(entry.view("x").unwrap()),
        Stamp {
            at: 110,
            by: Some("a".into())
        }
    );
    // Settled: nothing more to write, here or heard again.
    assert!(storage.sync(&mut a, 121).is_empty());
    assert_eq!(storage.writes, 1);
}

#[test]
fn a_file_opened_again_brings_its_views_back_and_says_when() {
    let (mut storage, _, _) = two();
    let opened = storage.entry.as_ref().unwrap().opened;
    let writes = storage.writes;
    let mut c = Tab::back("c", storage.entry.as_ref().unwrap(), 500);
    assert_eq!(c.ids(), [ALL_ROWS_ID, "x"]);
    assert!(c.keeping());
    // The open is the one thing it has of its own.
    assert!(storage.sync(&mut c, 500).is_empty());
    assert_eq!(storage.writes, writes + 1);
    assert!(storage.entry.as_ref().unwrap().opened > opened);
    assert_eq!(storage.name("x"), Some("x1"));
    // A view brought back has no step behind it, and its start is this
    // tab's own: `undo` there does nothing, and never says another tab.
    assert_eq!(c.undo("x"), Undo::Start);
    // The view that was in front is in front.
    let mut a = Tab::back("a", storage.entry.as_ref().unwrap(), 600);
    a.arrange(&[ALL_ROWS_ID, "x"], "x");
    storage.sync(&mut a, 600);
    assert_eq!(
        Tab::back("d", storage.entry.as_ref().unwrap(), 700).front(),
        "x"
    );
}

#[test]
fn a_view_made_changed_and_renamed_in_one_tab_arrives_in_the_other() {
    let (mut storage, mut a, mut b) = two();
    let writes = storage.writes;
    // Made in a: in b at the list's end, parked.
    b.made(named("mine", "b's"), 130);
    storage.sync(&mut b, 130);
    a.made(named("y", "y1"), 131);
    storage.sync(&mut a, 131);
    assert_eq!(
        bare(storage.sync(&mut b, 132)),
        [Does::Add(Box::new(named("y", "y1")))]
    );
    assert_eq!(b.ids(), [ALL_ROWS_ID, "x", "mine", "y"]);
    assert_eq!(b.front(), ALL_ROWS_ID);
    // Changed in a, parked in b: b's takes it at once.
    a.changed(named("y", "y2"), 140);
    storage.sync(&mut a, 140);
    assert_eq!(
        bare(storage.sync(&mut b, 141)),
        [Does::Change(Box::new(named("y", "y2")))]
    );
    assert_eq!(b.view("y").unwrap().name.as_deref(), Some("y2"));
    // Hearing wrote nothing: two tabs never write back and forth.
    assert_eq!(storage.writes, writes + 3);
    assert!(storage.sync(&mut a, 143).is_empty());
    assert_eq!(
        a.ids(),
        [ALL_ROWS_ID, "x", "y", "mine"],
        "b's view came at a's write"
    );
    assert!(storage.sync(&mut b, 143).is_empty());
    assert_eq!(storage.writes, writes + 3);
}

#[test]
fn the_view_shown_holds_another_tabs_change_until_it_is_left() {
    let (mut storage, mut a, mut b) = two();
    b.arrange(&[ALL_ROWS_ID, "x"], "x");
    storage.sync(&mut b, 125);
    a.changed(named("x", "x2"), 130);
    storage.sync(&mut a, 130);
    // b shows x: it keeps what it shows, and holds a's change.
    assert_eq!(bare(storage.sync(&mut b, 131)), [held("x2")]);
    assert_eq!(b.view("x").unwrap().name.as_deref(), Some("x1"));
    assert!(matches!(b.held("x"), Some(Held::Changed(_))));
    // Said once, not at every sync.
    assert!(storage.sync(&mut b, 132).is_empty());
    // A second change while it is held replaces what is held.
    a.changed(named("x", "x3"), 133);
    storage.sync(&mut a, 133);
    assert_eq!(bare(storage.sync(&mut b, 134)), [held("x3")]);
    // Left (or "Show that version"): the view takes it, and nothing is
    // written, since storage has it already.
    let writes = storage.writes;
    let Some(Held::Changed(taken)) = b.leave("x") else {
        panic!("nothing held");
    };
    assert_eq!(taken.name.as_deref(), Some("x3"));
    assert_eq!(b.view("x").unwrap().name.as_deref(), Some("x3"));
    assert_eq!(b.held("x"), None);
    b.arrange(&[ALL_ROWS_ID, "x"], ALL_ROWS_ID);
    storage.sync(&mut b, 135);
    assert_eq!(storage.name("x"), Some("x3"));
    // (The one write is the view in front, which changed here.)
    assert_eq!(storage.writes, writes + 1);
}

#[test]
fn both_tabs_editing_one_shown_view_the_later_is_stored_and_the_earlier_is_told() {
    let (mut storage, mut a, mut b) = two();
    a.arrange(&[ALL_ROWS_ID, "x"], "x");
    b.arrange(&[ALL_ROWS_ID, "x"], "x");
    // a edits, then b, before either has written.
    a.changed(named("x", "from a"), 130);
    b.changed(named("x", "from b"), 131);
    storage.sync(&mut a, 132);
    assert_eq!(storage.name("x"), Some("from a"));
    // b's is the later change: stored, with no word to b.
    assert!(storage.sync(&mut b, 133).is_empty());
    assert_eq!(storage.name("x"), Some("from b"));
    // a, the earlier, gets the notice; neither edit went without a word.
    assert_eq!(bare(storage.sync(&mut a, 134)), [held("from b")]);
    assert_eq!(a.view("x").unwrap().name.as_deref(), Some("from a"));

    // The other order of writes ends the same: b writes first, and a's
    // earlier change is never stored over it.
    let (mut storage, mut a, mut b) = two();
    a.arrange(&[ALL_ROWS_ID, "x"], "x");
    b.arrange(&[ALL_ROWS_ID, "x"], "x");
    a.changed(named("x", "from a"), 130);
    b.changed(named("x", "from b"), 131);
    storage.sync(&mut b, 132);
    assert_eq!(bare(storage.sync(&mut a, 133)), [held("from b")]);
    assert_eq!(storage.name("x"), Some("from b"));
    assert!(storage.sync(&mut b, 134).is_empty());

    // Edited while it holds the other's change: this tab's is the later
    // change and is stored, and the other tab is told in its turn.
    a.changed(named("x", "a again"), 140);
    assert_eq!(a.held("x"), None);
    storage.sync(&mut a, 140);
    assert_eq!(storage.name("x"), Some("a again"));
    assert_eq!(bare(storage.sync(&mut b, 141)), [held("a again")]);
}

#[test]
fn two_changes_of_one_time_are_settled_by_the_tabs_ids() {
    for a_first in [true, false] {
        let (mut storage, mut a, mut b) = two();
        a.changed(named("x", "from a"), 130);
        b.changed(named("x", "from b"), 130);
        assert_eq!(a.view("x").unwrap().at, b.view("x").unwrap().at);
        if a_first {
            storage.sync(&mut a, 131);
            storage.sync(&mut b, 131);
        } else {
            storage.sync(&mut b, 131);
            storage.sync(&mut a, 131);
        }
        storage.sync(&mut a, 132);
        storage.sync(&mut b, 132);
        // Whoever wrote first, both end with b's: the greater id.
        assert_eq!(storage.name("x"), Some("from b"), "a first: {a_first}");
        assert_eq!(a.view("x"), b.view("x"));
    }
}

#[test]
fn a_change_made_here_is_later_than_what_this_tab_saw_whatever_the_clock_says() {
    let (mut storage, mut a, mut b) = two();
    a.changed(named("x", "x2"), 5_000);
    storage.sync(&mut a, 5_000);
    storage.sync(&mut b, 5_001);
    // b's clock reads earlier than a's change (set back since).
    b.arrange(&[ALL_ROWS_ID, "x"], "x");
    assert!(b.changed(named("x", "x3"), 200));
    storage.sync(&mut b, 200);
    assert_eq!(storage.name("x"), Some("x3"));
    // The same text again is no change.
    assert!(!b.changed(named("x", "x3"), 300));
    let writes = storage.writes;
    storage.sync(&mut b, 300);
    assert_eq!(storage.writes, writes);
}

#[test]
fn a_stale_copy_is_never_written_over_a_newer_one() {
    let (mut storage, mut a, mut b) = two();
    a.made(named("y", "y1"), 125);
    storage.sync(&mut a, 125);
    storage.sync(&mut b, 126);
    // b changes x and writes; a hasn't heard, holds x as it was, and
    // writes a change of its own to y.
    b.changed(named("x", "x2"), 130);
    storage.sync(&mut b, 130);
    a.changed(named("y", "y2"), 131);
    let does = storage.sync(&mut a, 131);
    // The whole entry was written from a, and x is still b's.
    assert_eq!(storage.name("x"), Some("x2"));
    assert_eq!(storage.name("y"), Some("y2"));
    assert_eq!(bare(does), [changed("x2")]);
    // And All rows, which a never touched, is never a's to write over
    // b's filter on it.
    b.changed(named(ALL_ROWS_ID, "filtered"), 140);
    storage.sync(&mut b, 140);
    a.changed(named("y", "y3"), 141);
    storage.sync(&mut a, 141);
    assert_eq!(storage.name(ALL_ROWS_ID), Some("filtered"));
}

#[test]
fn a_tab_closed_with_a_change_pending_writes_its_own_and_nothing_it_only_holds() {
    let (mut storage, mut a, mut b) = two();
    a.made(named("y", "y1"), 125);
    storage.sync(&mut a, 125);
    storage.sync(&mut b, 126);
    b.arrange(&[ALL_ROWS_ID, "x", "y"], "x");
    storage.sync(&mut b, 127);
    // b shows x and holds a's change to it, not taken…
    a.changed(named("x", "x2"), 130);
    storage.sync(&mut a, 130);
    assert_eq!(bare(storage.sync(&mut b, 131)), [held("x2")]);
    // …and renames y from its list. Then the tab is closed: its last
    // write holds its own change, and of x what a stored, never the
    // older text it still showed.
    b.changed(named("y", "b's y"), 132);
    storage.sync(&mut b, 133);
    drop(b);
    assert_eq!(storage.name("x"), Some("x2"));
    assert_eq!(storage.name("y"), Some("b's y"));
    assert_eq!(
        bare(storage.sync(&mut a, 134)),
        [Does::Change(Box::new(named("y", "b's y")))]
    );
}

#[test]
fn a_close_is_a_tombstone_set_against_a_view_by_their_times() {
    // Closed in a, parked in b: it closes there.
    let (mut storage, mut a, mut b) = two();
    a.closed("x", 130);
    storage.sync(&mut a, 130);
    assert_eq!(storage.ids(), [ALL_ROWS_ID]);
    assert_eq!(storage.entry.as_ref().unwrap().closed.len(), 1);
    assert_eq!(storage.sync(&mut b, 131), [Does::Close("x".into())]);
    assert_eq!(b.ids(), [ALL_ROWS_ID]);
    assert_eq!(storage.ids(), [ALL_ROWS_ID], "nothing wrote it back");

    // b changed x before a's close and hadn't written: the close is
    // later, so b's older copy is never written back.
    let (mut storage, mut a, mut b) = two();
    b.changed(named("x", "b's"), 129);
    a.closed("x", 130);
    storage.sync(&mut a, 130);
    assert_eq!(storage.sync(&mut b, 131), [Does::Close("x".into())]);
    assert_eq!(storage.ids(), [ALL_ROWS_ID]);

    // b changed x after a's close: the later change wins, and the view is
    // back in a, at its list's end.
    let (mut storage, mut a, mut b) = two();
    a.closed("x", 130);
    b.changed(named("x", "b's"), 131);
    storage.sync(&mut a, 131);
    assert!(storage.sync(&mut b, 132).is_empty());
    assert_eq!(storage.ids(), [ALL_ROWS_ID, "x"]);
    assert!(storage.entry.as_ref().unwrap().closed.is_empty());
    assert_eq!(
        bare(storage.sync(&mut a, 133)),
        [Does::Add(Box::new(named("x", "b's")))]
    );
    // The same, b writing first: a's close is the earlier, and is let go.
    let (mut storage, mut a, mut b) = two();
    a.closed("x", 130);
    b.changed(named("x", "b's"), 131);
    storage.sync(&mut b, 131);
    assert_eq!(
        bare(storage.sync(&mut a, 132)),
        [Does::Add(Box::new(named("x", "b's")))]
    );
    assert_eq!(storage.ids(), [ALL_ROWS_ID, "x"]);
    assert!(storage.sync(&mut a, 133).is_empty());

    // At one time, the view stays.
    let (mut storage, mut a, mut b) = two();
    let seen = a.view("x").unwrap().at.unwrap();
    a.closed("x", seen + 1);
    b.changed(named("x", "b's"), seen + 1);
    storage.sync(&mut a, 200);
    storage.sync(&mut b, 200);
    storage.sync(&mut a, 201);
    assert_eq!(storage.ids(), [ALL_ROWS_ID, "x"]);
    assert_eq!(a.ids(), b.ids());
}

#[test]
fn the_view_shown_closed_in_another_tab_stays_until_it_is_left() {
    let (mut storage, mut a, mut b) = two();
    b.arrange(&[ALL_ROWS_ID, "x"], "x");
    storage.sync(&mut b, 125);
    a.closed("x", 130);
    storage.sync(&mut a, 130);
    let does = storage.sync(&mut b, 131);
    assert!(matches!(
        does.as_slice(),
        [Does::Hold { id, held: Held::Closed { at: 130 } }] if id == "x"
    ));
    // It stays, said once, and nothing of it is written.
    assert_eq!(b.ids(), [ALL_ROWS_ID, "x"]);
    assert!(storage.sync(&mut b, 132).is_empty());
    assert_eq!(storage.ids(), [ALL_ROWS_ID]);
    // Left: it closes here, with no tombstone of its own.
    let mut left = b.clone();
    assert!(matches!(left.leave("x"), Some(Held::Closed { .. })));
    assert_eq!((left.ids(), left.front()), (vec![ALL_ROWS_ID], ALL_ROWS_ID));
    storage.sync(&mut left, 133);
    assert_eq!(storage.ids(), [ALL_ROWS_ID]);
    // Edited instead: this tab's is the later change, and the view is
    // kept again, back in the tab that closed it.
    assert!(b.changed(named("x", "kept after all"), 133));
    storage.sync(&mut b, 133);
    assert_eq!(storage.ids(), [ALL_ROWS_ID, "x"]);
    assert!(storage.entry.as_ref().unwrap().closed.is_empty());
    assert_eq!(
        bare(storage.sync(&mut a, 134)),
        [Does::Add(Box::new(named("x", "kept after all")))]
    );
}

#[test]
fn a_view_never_stored_leaves_no_tombstone_and_all_rows_is_never_closed() {
    let (mut storage, mut a, _) = two();
    a.made(named("y", "y1"), 130);
    a.closed("y", 131);
    a.closed(ALL_ROWS_ID, 132);
    assert_eq!(a.ids(), [ALL_ROWS_ID, "x"]);
    let writes = storage.writes;
    storage.sync(&mut a, 133);
    assert_eq!(storage.writes, writes);
    assert!(storage.entry.as_ref().unwrap().closed.is_empty());
}

#[test]
fn tombstones_leave_at_their_bound_and_a_view_closed_stays_closed() {
    let (mut storage, mut a, mut b) = two();
    a.closed("x", 130);
    storage.sync(&mut a, 130);
    storage.sync(&mut b, 131);
    // Thirty days on, a write drops it.
    let later = 130 + crate::written::entry::TOMBSTONE_AGE + 1;
    a.made(named("y", "y1"), later);
    storage.sync(&mut a, later);
    assert!(storage.entry.as_ref().unwrap().closed.is_empty());
    assert_eq!(
        bare(storage.sync(&mut b, later)),
        [Does::Add(Box::new(named("y", "y1")))]
    );
    assert_eq!(storage.ids(), [ALL_ROWS_ID, "y"]);

    // A tab that still had the view, unchanged, when its tombstone was
    // gone: a tab that hears every write would have heard the close, so
    // storage dropped it in a stale write, and it is written back.
    let (mut storage, mut a, mut b) = two();
    a.closed("x", 130);
    storage.sync(&mut a, 130);
    storage.entry.as_mut().unwrap().closed.clear();
    assert!(storage.sync(&mut b, 131).is_empty());
    assert_eq!(storage.ids(), [ALL_ROWS_ID, "x"]);
}

/// `tab` merges with `old`, a copy of storage from before its last write,
/// and writes over what is stored: a stale write, which `localStorage`'s
/// lack of a lock across tabs allows.
pub(super) fn stale(
    storage: &mut Storage,
    old: Option<&Entry>,
    tab: &mut Tab,
    now: u64,
) -> Vec<Does> {
    let merged = merge(old, tab, now);
    tab.take(old, &merged);
    if let Some(entry) = merged.entry {
        tab.wrote(&entry);
        storage.entry = Some(entry);
        storage.writes += 1;
    }
    merged.does
}

#[test]
fn a_stale_write_never_costs_a_tab_its_newer_version() {
    let (mut storage, mut a, mut b) = two();
    let old = storage.entry.clone();
    // a changes x and stores it; b, from a copy read before, changes y.
    a.changed(named("x", "x2"), 130);
    storage.sync(&mut a, 130);
    b.made(named("y", "y1"), 131);
    stale(&mut storage, old.as_ref(), &mut b, 131);
    assert_eq!(storage.name("x"), Some("x1"));
    // a hears it: it keeps x2, takes y, and writes x2 back.
    let does = bare(storage.sync(&mut a, 132));
    assert_eq!(does, [Does::Add(Box::new(named("y", "y1")))]);
    assert_eq!(a.view("x").and_then(|x| x.name.as_deref()), Some("x2"));
    assert_eq!(storage.name("x"), Some("x2"));
    assert_eq!(storage.name("y"), Some("y1"));
    // b hears that, and takes x2.
    assert_eq!(
        bare(storage.sync(&mut b, 133)),
        [Does::Change(Box::new(named("x", "x2")))]
    );
    assert!(storage.sync(&mut a, 134).is_empty());
}

#[test]
fn a_stale_write_never_drops_a_view_nor_brings_a_closed_one_back() {
    // a makes z and stores it; b's stale write has nothing of it.
    let (mut storage, mut a, mut b) = two();
    let old = storage.entry.clone();
    a.made(named("z", "z1"), 130);
    storage.sync(&mut a, 130);
    b.changed(named("x", "x2"), 131);
    stale(&mut storage, old.as_ref(), &mut b, 131);
    assert_eq!(storage.ids(), [ALL_ROWS_ID, "x"]);
    assert_eq!(
        bare(storage.sync(&mut a, 132)),
        [Does::Change(Box::new(named("x", "x2")))]
    );
    assert_eq!(storage.ids(), [ALL_ROWS_ID, "x", "z"]);
    assert_eq!(storage.name("x"), Some("x2"));

    // a closes x and stores its tombstone; b's stale write still has x.
    let (mut storage, mut a, mut b) = two();
    let old = storage.entry.clone();
    a.closed("x", 130);
    storage.sync(&mut a, 130);
    b.made(named("y", "y1"), 131);
    stale(&mut storage, old.as_ref(), &mut b, 131);
    assert_eq!(storage.ids(), [ALL_ROWS_ID, "x", "y"]);
    // a closes it again rather than taking it back.
    assert_eq!(
        bare(storage.sync(&mut a, 132)),
        [Does::Add(Box::new(named("y", "y1")))]
    );
    assert_eq!(storage.ids(), [ALL_ROWS_ID, "y"]);
    assert_eq!(a.ids(), [ALL_ROWS_ID, "y"]);
    assert_eq!(bare(storage.sync(&mut b, 133)), [Does::Close("x".into())]);

    // The view shown in b held as closed, and a stale write of a's own
    // brings it back: b closes it again in storage, and still holds it.
    let (mut storage, mut a, mut b) = two();
    b.arrange(&[ALL_ROWS_ID, "x"], "x");
    storage.sync(&mut b, 125);
    let old = storage.entry.clone();
    a.closed("x", 130);
    storage.sync(&mut a, 130);
    storage.sync(&mut b, 131);
    assert!(matches!(b.held("x"), Some(Held::Closed { .. })));
    let mut stale_a = Tab::back("a", old.as_ref().unwrap(), 132);
    stale_a.made(named("w", "w1"), 132);
    stale(&mut storage, old.as_ref(), &mut stale_a, 132);
    assert!(storage.ids().contains(&"x"));
    storage.sync(&mut b, 133);
    assert!(!storage.ids().contains(&"x"));
    assert!(matches!(b.held("x"), Some(Held::Closed { .. })));
}

#[test]
fn what_a_tab_holds_is_written_back_over_a_stale_write_until_it_is_stored() {
    // b shows x and holds a's change to it; a is closed, and a stale write
    // puts x back as b shows it. b alone knows a's version.
    let (mut storage, mut a, mut b) = two();
    b.arrange(&[ALL_ROWS_ID, "x"], "x");
    storage.sync(&mut b, 125);
    let old = storage.entry.clone();
    a.changed(named("x", "x2"), 130);
    storage.sync(&mut a, 130);
    assert_eq!(bare(storage.sync(&mut b, 131)), [held("x2")]);
    storage.entry.clone_from(&old);
    // Its write fails, and is offered again.
    let first = merge(storage.entry.as_ref(), &b, 132);
    b.take(storage.entry.as_ref(), &first);
    let again = merge(storage.entry.as_ref(), &b, 133);
    assert!(first.entry.is_some());
    assert_eq!(first.entry, again.entry);
    // Stored, it is said no second time: b holds it still.
    assert!(storage.sync(&mut b, 134).is_empty());
    assert_eq!(storage.name("x"), Some("x2"));
    assert!(storage.sync(&mut b, 135).is_empty());
    assert!(matches!(b.held("x"), Some(Held::Changed(_))));

    // The same of a close.
    let (mut storage, mut a, mut b) = two();
    b.arrange(&[ALL_ROWS_ID, "x"], "x");
    storage.sync(&mut b, 125);
    let old = storage.entry.clone();
    a.closed("x", 130);
    storage.sync(&mut a, 130);
    assert_eq!(storage.sync(&mut b, 131).len(), 1);
    storage.entry.clone_from(&old);
    let first = merge(storage.entry.as_ref(), &b, 132);
    b.take(storage.entry.as_ref(), &first);
    let again = merge(storage.entry.as_ref(), &b, 132);
    assert!(first.entry.is_some());
    assert_eq!(first.entry, again.entry);
    assert!(storage.sync(&mut b, 133).is_empty());
    assert_eq!(storage.ids(), [ALL_ROWS_ID]);
    assert!(storage.sync(&mut b, 134).is_empty());
    assert!(matches!(b.held("x"), Some(Held::Closed { at: 130 })));
}

fn tombstone(id: &str, at: u64) -> Tombstone {
    Tombstone { id: id.into(), at }
}

/// [`two`], and `z` closed in both, its tombstone stored.
fn two_and_a_close() -> (Storage, Tab, Tab) {
    let (mut storage, mut a, mut b) = two();
    a.made(named("z", "z1"), 121);
    storage.sync(&mut a, 121);
    storage.sync(&mut b, 122);
    a.closed("z", 123);
    storage.sync(&mut a, 123);
    assert_eq!(storage.sync(&mut b, 124), [Does::Close("z".into())]);
    assert_eq!(
        storage.entry.as_ref().unwrap().closed,
        [tombstone("z", 123)]
    );
    (storage, a, b)
}

#[test]
fn a_stale_close_never_beats_a_later_version_this_tab_saw_stored() {
    // b saw x2 stored; a stale write puts back an earlier close over it.
    let (mut storage, mut a, mut b) = two_and_a_close();
    a.changed(named("x", "x2"), 140);
    storage.sync(&mut a, 140);
    storage.sync(&mut b, 141);
    let entry = storage.entry.as_mut().unwrap();
    entry.views.retain(|view| id_of(view) != "x");
    entry.closed.push(tombstone("x", 130));
    // Written back, and only its own tombstone goes.
    assert!(storage.sync(&mut b, 142).is_empty());
    assert_eq!(storage.name("x"), Some("x2"));
    let entry = storage.entry.as_ref().unwrap();
    assert_eq!(entry.closed, [tombstone("z", 123)]);

    // The same with x2 held for the view shown: what is held is what
    // storage had, never the older text on screen.
    let (mut storage, mut a, mut b) = two_and_a_close();
    b.arrange(&[ALL_ROWS_ID, "x"], "x");
    storage.sync(&mut b, 125);
    a.changed(named("x", "x2"), 140);
    storage.sync(&mut a, 140);
    storage.sync(&mut b, 141);
    let entry = storage.entry.as_mut().unwrap();
    entry.views.retain(|view| id_of(view) != "x");
    entry.closed.push(tombstone("x", 130));
    assert!(storage.sync(&mut b, 142).is_empty());
    assert_eq!(storage.name("x"), Some("x2"));

    // A change made here after a close takes that close's tombstone out,
    // and no other's.
    let (mut storage, mut a, mut b) = two_and_a_close();
    a.closed("x", 130);
    storage.sync(&mut a, 130);
    b.changed(named("x", "b's"), 131);
    storage.sync(&mut b, 132);
    assert_eq!(storage.name("x"), Some("b's"));
    let entry = storage.entry.as_ref().unwrap();
    assert_eq!(entry.closed, [tombstone("z", 123)]);
}

#[test]
fn every_close_seen_stored_is_remembered_by_its_own_view() {
    // z was closed before x, and a stale write brings x back: it is closed
    // again, at its own time, and z's stays as it was.
    let (mut storage, mut a, _) = two_and_a_close();
    let old = storage.entry.clone();
    a.closed("x", 130);
    storage.sync(&mut a, 130);
    storage.entry = old;
    assert!(storage.sync(&mut a, 131).is_empty());
    assert_eq!(storage.ids(), [ALL_ROWS_ID]);
    assert_eq!(
        storage.entry.as_ref().unwrap().closed,
        [tombstone("z", 123), tombstone("x", 130)]
    );
}

#[test]
fn a_close_of_a_view_storage_lost_is_stored_unless_a_later_one_is() {
    // a closes x, which a stale write has dropped: its tombstone is
    // stored in place of an earlier one, beside the others, whatever
    // their times.
    let (mut storage, mut a, _) = two_and_a_close();
    let entry = storage.entry.as_mut().unwrap();
    entry.views.retain(|view| id_of(view) != "x");
    entry.closed = vec![tombstone("x", 130), tombstone("w", 150)];
    a.closed("x", 131);
    storage.sync(&mut a, 160);
    assert_eq!(
        storage.entry.as_ref().unwrap().closed,
        [tombstone("x", 131), tombstone("w", 150)]
    );
    // A later one stays, and there is nothing to write.
    let (mut storage, mut a, _) = two_and_a_close();
    let entry = storage.entry.as_mut().unwrap();
    entry.views.retain(|view| id_of(view) != "x");
    entry.closed = vec![tombstone("x", 140)];
    a.closed("x", 131);
    let writes = storage.writes;
    storage.sync(&mut a, 160);
    assert_eq!(storage.writes, writes);
    assert_eq!(
        storage.entry.as_ref().unwrap().closed,
        [tombstone("x", 140)]
    );
    // Nor is there where the view was changed after the close.
    let (mut storage, mut a, mut b) = two();
    a.closed("x", 130);
    b.changed(named("x", "b's"), 131);
    storage.sync(&mut b, 131);
    let writes = storage.writes;
    storage.sync(&mut a, 132);
    assert_eq!(storage.writes, writes);
}

#[test]
fn a_change_or_a_close_over_what_is_held_is_later_than_it_whatever_the_clock_says() {
    let held_far = || {
        let (mut storage, mut a, mut b) = two();
        b.arrange(&[ALL_ROWS_ID, "x"], "x");
        storage.sync(&mut b, 125);
        a.changed(named("x", "x2"), 5_000);
        storage.sync(&mut a, 5_000);
        // b's clock reads earlier than a's.
        assert_eq!(bare(storage.sync(&mut b, 200)), [held("x2")]);
        (storage, b)
    };
    let (mut storage, mut b) = held_far();
    assert!(b.changed(named("x", "x3"), 201));
    assert!(storage.sync(&mut b, 201).is_empty());
    assert_eq!(storage.name("x"), Some("x3"));
    let (mut storage, mut b) = held_far();
    b.closed("x", 201);
    assert!(storage.sync(&mut b, 201).is_empty());
    assert_eq!(storage.ids(), [ALL_ROWS_ID]);
}

#[test]
fn a_view_held_as_closed_and_changed_at_that_same_time_stays() {
    let (mut storage, mut a, mut b) = two();
    b.arrange(&[ALL_ROWS_ID, "x"], "x");
    storage.sync(&mut b, 125);
    let mut again = storage.entry.clone().unwrap();
    a.closed("x", 130);
    storage.sync(&mut a, 130);
    assert_eq!(storage.sync(&mut b, 131).len(), 1);
    // A third tab's change, made as the other closed it, is stored.
    for view in again.views.iter_mut().filter(|view| id_of(view) == "x") {
        *view = Written {
            at: Some(130),
            by: Some("c".into()),
            ..named("x", "c's")
        };
    }
    storage.entry = Some(again);
    assert_eq!(bare(storage.sync(&mut b, 132)), [held("c's")]);
    assert_eq!(storage.name("x"), Some("c's"));
}

#[test]
fn the_switch_heard_on_writes_nothing_where_nothing_is_this_tabs() {
    let mut storage = Storage::default();
    let (mut a, mut b) = (tab("a"), tab("b"));
    a.on(110);
    storage.sync(&mut a, 110);
    assert_eq!(storage.sync(&mut b, 111), [Does::SwitchOn]);
    assert_eq!(storage.writes, 1);
}

#[test]
fn a_close_waits_through_a_failed_write_that_brought_another_view() {
    // a closes x; the same merge offers it b's y, and the write fails.
    let (mut storage, mut a, mut b) = two();
    a.closed("x", 130);
    b.made(named("y", "y1"), 131);
    storage.sync(&mut b, 131);
    let first = merge(storage.entry.as_ref(), &a, 132);
    assert_eq!(
        bare(first.does.clone()),
        [Does::Add(Box::new(named("y", "y1")))]
    );
    a.take(storage.entry.as_ref(), &first);
    assert!(storage.sync(&mut a, 133).is_empty());
    assert_eq!((a.ids(), storage.ids()), (vec![ALL_ROWS_ID, "y"], a.ids()));
}

#[test]
fn order_and_the_view_in_front_are_each_tabs_own() {
    let (mut storage, mut a, mut b) = two();
    for (id, at) in [("y", 125), ("z", 126)] {
        a.made(named(id, id), at);
    }
    storage.sync(&mut a, 127);
    storage.sync(&mut b, 128);
    // a drags z to the top and shows it.
    a.arrange(&[ALL_ROWS_ID, "z", "x", "y"], "z");
    let writes = storage.writes;
    storage.sync(&mut a, 130);
    assert_eq!(storage.ids(), [ALL_ROWS_ID, "z", "x", "y"]);
    assert_eq!(storage.entry.as_ref().unwrap().front.as_deref(), Some("z"));
    // b hears, and keeps its own order and its own view in front; it
    // writes nothing, so what is stored is the last writer's.
    assert!(storage.sync(&mut b, 131).is_empty());
    assert_eq!(
        (b.ids(), b.front()),
        (vec![ALL_ROWS_ID, "x", "y", "z"], ALL_ROWS_ID)
    );
    assert_eq!(storage.writes, writes + 1);
    // b changes a view: the whole entry is written in b's order, front
    // and all, and a keeps its own.
    b.changed(named("y", "y2"), 132);
    storage.sync(&mut b, 132);
    assert_eq!(storage.ids(), [ALL_ROWS_ID, "x", "y", "z"]);
    assert_eq!(storage.entry.as_ref().unwrap().front, None);
    storage.sync(&mut a, 133);
    assert_eq!(
        (a.ids(), a.front()),
        (vec![ALL_ROWS_ID, "z", "x", "y"], "z")
    );
    // The same order and front again is no move.
    let writes = storage.writes;
    a.arrange(&[ALL_ROWS_ID, "z", "x", "y"], "z");
    storage.sync(&mut a, 134);
    assert_eq!(storage.writes, writes);
}

#[test]
fn the_switch_is_the_files_off_in_one_tab_is_off_in_both() {
    let (mut storage, mut a, mut b) = two();
    b.changed(named("x", "b's, unwritten"), 129);
    storage.off(&mut a, 129);
    // b hears the entry go: off here too, its views lasting the session,
    // and its pending change is not written back.
    assert_eq!(storage.sync(&mut b, 130), [Does::SwitchOff]);
    assert!(!b.keeping());
    assert_eq!(b.ids(), [ALL_ROWS_ID, "x"]);
    b.changed(named("x", "still here"), 131);
    b.closed("x", 132);
    assert!(storage.sync(&mut b, 133).is_empty());
    assert!(storage.entry.is_none());
    assert_eq!(storage.sync(&mut a, 133), []);

    // On again in a: a's views are kept, and b, whose switch is the same
    // file's, is on too, with its own views beside them.
    b.made(named("y", "b's y"), 134);
    a.on(134);
    storage.sync(&mut a, 135);
    assert_eq!(storage.ids(), [ALL_ROWS_ID, "x"]);
    assert_eq!(
        bare(storage.sync(&mut b, 136)),
        [Does::SwitchOn, Does::Add(Box::new(named("x", "x1")))]
    );
    assert!(b.keeping());
    assert_eq!(storage.ids(), [ALL_ROWS_ID, "y", "x"]);
    assert_eq!(
        bare(storage.sync(&mut a, 137)),
        [Does::Add(Box::new(named("y", "b's y")))]
    );
    // From here a close in b is a tombstone again.
    b.closed("y", 138);
    storage.sync(&mut b, 138);
    assert_eq!(storage.sync(&mut a, 139), [Does::Close("y".into())]);
}

#[test]
fn a_view_this_tabs_file_doesnt_fit_stays_kept_and_isnt_offered_again() {
    let (mut storage, mut a, mut b) = two();
    a.made(named("y", "y1"), 130);
    storage.sync(&mut a, 130);
    assert_eq!(storage.sync(&mut b, 131).len(), 1);
    // b's file doesn't have y's column: not open there.
    b.unopened("y");
    assert_eq!(b.ids(), [ALL_ROWS_ID, "x"]);
    assert!(storage.sync(&mut b, 132).is_empty());
    // b writes its own change: y is carried as it was.
    b.changed(named("x", "x2"), 133);
    storage.sync(&mut b, 133);
    assert_eq!(storage.ids(), [ALL_ROWS_ID, "x", "y"]);
    assert_eq!(storage.name("y"), Some("y1"));
    // Changed in a, it is offered to b once more.
    a.changed(named("y", "y2"), 134);
    storage.sync(&mut a, 134);
    assert_eq!(
        bare(storage.sync(&mut b, 135)),
        [Does::Add(Box::new(named("y", "y2")))]
    );
    b.unopened("y");
    // "Forget it" in b is a close: gone from storage, and closed in a.
    b.forgot("y", 136);
    storage.sync(&mut b, 136);
    assert_eq!(storage.ids(), [ALL_ROWS_ID, "x"]);
    assert_eq!(a.view("x").unwrap().name.as_deref(), Some("x2"));
    assert_eq!(bare(storage.sync(&mut a, 137)), [Does::Close("y".into())]);
    // A view b knows and hasn't open, closed in a: b knows nothing of it
    // any more (the model's seed 289 found b still counting it).
    a.made(named("z", "z1"), 137);
    storage.sync(&mut a, 137);
    storage.sync(&mut b, 138);
    b.unopened("z");
    a.closed("z", 139);
    storage.sync(&mut a, 139);
    assert!(storage.sync(&mut b, 140).is_empty());
    assert_eq!(b.settled(), a.settled());
    // A file opened on an entry with such a view: the same.
    let mut c = Tab::back("c", storage.entry.as_ref().unwrap(), 150);
    c.unopened("x");
    storage.sync(&mut c, 150);
    assert_eq!(
        (c.ids(), storage.ids()),
        (vec![ALL_ROWS_ID], vec![ALL_ROWS_ID, "x"])
    );
    assert!(storage.sync(&mut c, 151).is_empty());
}

#[test]
fn undo_never_goes_back_past_another_tabs_change() {
    let (mut storage, mut a, mut b) = two();
    // b's own steps on x can be taken back.
    assert_eq!(b.undo("x"), Undo::Start);
    b.changed(named("x", "b1"), 130);
    b.changed(named("x", "b2"), 131);
    assert_eq!(b.undo("x"), Undo::Step);
    assert!(b.undone(named("x", "b1"), 132));
    assert_eq!(b.undo("x"), Undo::Step);
    storage.sync(&mut b, 133);
    // a's change arrives while x is parked in b: that version is the
    // view's start there, and `undo` says so.
    storage.sync(&mut a, 134);
    a.changed(named("x", "a1"), 135);
    storage.sync(&mut a, 135);
    assert_eq!(bare(storage.sync(&mut b, 136)), [changed("a1")]);
    assert_eq!(b.undo("x"), Undo::Foreign);
    assert_eq!(
        UNDO_THERE,
        "This view was changed in another tab; undo it there."
    );
    // A step of b's own after it can be taken back, and no further.
    b.changed(named("x", "b3"), 137);
    assert_eq!(b.undo("x"), Undo::Step);
    b.undone(named("x", "a1"), 138);
    assert_eq!(b.undo("x"), Undo::Foreign);

    // Held for the view shown, the change is the start once it is taken;
    // until then the steps are this tab's own.
    b.arrange(&[ALL_ROWS_ID, "x"], "x");
    b.changed(named("x", "b4"), 140);
    storage.sync(&mut b, 140);
    storage.sync(&mut a, 141);
    a.changed(named("x", "a2"), 142);
    storage.sync(&mut a, 142);
    assert_eq!(bare(storage.sync(&mut b, 143)), [held("a2")]);
    assert_eq!(b.undo("x"), Undo::Step);
    b.leave("x");
    assert_eq!(b.undo("x"), Undo::Foreign);
    // A view that arrived from another tab has no steps behind it here.
    a.made(named("y", "y1"), 150);
    storage.sync(&mut a, 150);
    storage.sync(&mut b, 151);
    assert_eq!(b.undo("y"), Undo::Foreign);
    assert_eq!(a.undo("y"), Undo::Start);
}

#[test]
fn a_write_that_failed_is_offered_again() {
    let (storage, mut a, _) = two();
    a.changed(named("x", "x2"), 130);
    a.made(named("y", "y1"), 131);
    let first = merge(storage.entry.as_ref(), &a, 132);
    a.take(storage.entry.as_ref(), &first);
    // The page couldn't store it: `wrote` is never called, and the next
    // merge answers the same entry.
    let again = merge(storage.entry.as_ref(), &a, 132);
    assert!(first.entry.is_some());
    assert_eq!(first.entry, again.entry);
}

#[test]
fn an_entry_gone_while_a_first_write_was_due_is_not_written_back() {
    // a turned the switch on and b wrote the entry first; the entry is
    // then forgotten: a, which has seen it stored, goes off with it.
    let mut storage = Storage::default();
    let mut a = tab("a");
    let mut b = tab("b");
    b.on(110);
    storage.sync(&mut b, 110);
    a.on(111);
    assert!(storage.sync(&mut a, 111).is_empty());
    storage.off(&mut b, 112);
    assert_eq!(storage.sync(&mut a, 112), [Does::SwitchOff]);
    assert!(storage.entry.is_none());
}

#[test]
fn the_latest_time_storage_can_hold_breaks_nothing() {
    use crate::written::AT_MOST;
    // An entry whose times are near the latest the reader takes: opened,
    // and a view changed, closed, and forgotten over it, each later than
    // what was stored and none past the end.
    let (mut storage, mut a, _) = two();
    a.made(named("y", "y1"), 125);
    storage.sync(&mut a, 125);
    let entry = storage.entry.as_mut().unwrap();
    entry.opened = AT_MOST - 10;
    for view in &mut entry.views {
        view.at = Some(AT_MOST - 10);
    }
    let mut c = Tab::back("c", storage.entry.as_ref().unwrap(), 500);
    assert!(c.changed(named("x", "after"), 500));
    storage.sync(&mut c, 500);
    assert_eq!(storage.name("x"), Some("after"));
    assert_eq!(storage.entry.as_ref().unwrap().opened, AT_MOST - 9);
    c.closed("x", 501);
    c.unopened("y");
    c.forgot("y", 502);
    storage.sync(&mut c, 502);
    assert_eq!(storage.ids(), [ALL_ROWS_ID]);

    // At the end itself nothing is written past it (every entry `sync`
    // writes is read back), and a change there is settled by the tabs'
    // ids: c's is after a's.
    let (mut storage, mut a, _) = two();
    let entry = storage.entry.as_mut().unwrap();
    entry.opened = AT_MOST;
    for view in &mut entry.views {
        view.at = Some(AT_MOST);
    }
    let mut c = Tab::back("c", storage.entry.as_ref().unwrap(), 500);
    assert!(c.changed(named("x", "after"), 500));
    c.changed(named(ALL_ROWS_ID, "filtered"), 501);
    storage.sync(&mut c, 501);
    assert_eq!(c.view("x").unwrap().at, Some(AT_MOST));
    assert_eq!(storage.name("x"), Some("after"));
    storage.sync(&mut a, 502);
    assert_eq!(a.view("x"), c.view("x"));

    // A clock at u64's own end, which only a caller could hand in: no
    // sum overflows, and what is written is still read back.
    let mut end = Tab::new(
        "e",
        SourceKind::Parquet,
        NAME,
        view(ALL_ROWS_ID, 0),
        u64::MAX,
    );
    let mut storage = Storage::default();
    end.on(u64::MAX);
    end.made(named("z", "z1"), u64::MAX);
    end.changed(named("z", "z2"), u64::MAX);
    storage.sync(&mut end, u64::MAX);
    end.closed("z", u64::MAX);
    storage.sync(&mut end, u64::MAX);
    assert_eq!(storage.entry.as_ref().unwrap().opened, AT_MOST);
}

#[test]
fn a_stale_write_never_turns_the_switch_back_on() {
    // a's visitor turns it off; b, from a copy that still had the entry,
    // writes a change over the removal.
    let (mut storage, mut a, mut b) = two();
    let old = storage.entry.clone();
    storage.off(&mut a, 130);
    b.changed(named("x", "x2"), 131);
    stale(&mut storage, old.as_ref(), &mut b, 131);
    assert!(storage.entry.is_some());
    // a takes it as stale: removed again, still off.
    assert_eq!(storage.sync(&mut a, 132), [Does::Remove]);
    assert!(storage.entry.is_none() && !a.keeping());
    // b hears the removal, and is off too.
    assert_eq!(storage.sync(&mut b, 133), [Does::SwitchOff]);
    assert!(!b.keeping());

    // A press in b after a's off turns it on in a.
    b.on(140);
    storage.sync(&mut b, 140);
    assert_eq!(storage.sync(&mut a, 141)[0], Does::SwitchOn);
    assert!(a.keeping() && b.keeping());
}

#[test]
fn a_view_that_isnt_open_leaves_the_front_only_if_it_was_there() {
    let (_, mut a, _) = two();
    a.made(named("y", "y1"), 130);
    a.arrange(&[ALL_ROWS_ID, "x", "y"], "y");
    a.unopened("x");
    assert_eq!((a.ids(), a.front()), (vec![ALL_ROWS_ID, "y"], "y"));
    a.unopened("y");
    assert_eq!((a.ids(), a.front()), (vec![ALL_ROWS_ID], ALL_ROWS_ID));
}

#[test]
fn a_view_this_tab_hasnt_open_keeps_its_stored_place() {
    // A visit over a file that doesn't fit "b" writes the others' changes
    // and never moves "b" to the end.
    let (mut storage, mut a, _) = two();
    a.made(named("b", "b"), 129);
    a.made(named("c", "c"), 130);
    a.arrange(&[ALL_ROWS_ID, "x", "b", "c"], "c");
    storage.sync(&mut a, 131);
    assert_eq!(storage.ids(), [ALL_ROWS_ID, "x", "b", "c"]);
    a.unopened("b");
    a.changed(named("c", "c, changed"), 132);
    storage.sync(&mut a, 133);
    assert_eq!(storage.ids(), [ALL_ROWS_ID, "x", "b", "c"]);
    a.unopened("x");
    a.changed(named("c", "c, again"), 134);
    storage.sync(&mut a, 135);
    assert_eq!(storage.ids(), [ALL_ROWS_ID, "x", "b", "c"]);
}

#[test]
fn a_view_offered_to_a_tab_goes_at_its_end_in_storage_as_in_the_tab() {
    // b writes its new "y" in the same merge that offers it a's "z",
    // stored before it: z goes at b's list's end and storage's alike (the
    // last writer's order), and a write after it changes nothing.
    let (mut storage, mut a, mut b) = two();
    a.made(named("z", "a's z"), 129);
    storage.sync(&mut a, 130);
    b.made(named("y", "b's y"), 131);
    storage.sync(&mut b, 135);
    assert_eq!(storage.ids(), b.ids());
    let order: Vec<String> = storage.ids().iter().map(|id| id.to_string()).collect();
    b.changed(named("y", "b's y, again"), 136);
    storage.sync(&mut b, 137);
    assert_eq!(storage.ids(), order);
}

#[test]
fn a_view_closed_in_another_tab_is_not_the_tabs_to_leave() {
    let mut tab = Tab::back(
        "a",
        &{
            let mut entry = Entry::new(SourceKind::Parquet, NAME, 1);
            entry.views.push(view(ALL_ROWS_ID, 0));
            entry.views.push(view("x", 5));
            entry
        },
        10,
    );
    // All rows is always open; a view the tab has stays kept, once.
    assert!(!tab.unopened(ALL_ROWS_ID));
    assert!(tab.unopened("x"));
    assert!(!tab.unopened("x"));
}
