use super::*;
use crate::consent::{Consent, Press, Step};
use crate::fetch::ChunkRow;
use crate::remote::ASK_ABOVE;

const SIZE: u64 = 300_000_004;

/// A file of 30 row groups of 1,000 rows, each 10 MB of one column, back
/// to back: a lone group fetches about 21 MB (the read-ahead's steps), two
/// three apart about 43 MB, past the line.
fn layout() -> Rc<Layout> {
    let chunks: Vec<ChunkRow> = (0..30u64)
        .map(|group| ChunkRow {
            group,
            rows: 1_000,
            path: "a".into(),
            at: 4 + group * 10_000_000,
            bytes: 10_000_000,
        })
        .collect();
    Rc::new(Layout::from_chunks(&chunks, &["a"], SIZE))
}

/// Kept: 10 rows in every third group (0, 3, …, 27), places 0 to 99.
fn sparse() -> Kept {
    Kept::of(&(0..10).map(|n| (n * 3, 10)).collect::<Vec<_>>())
}

/// A ledger with the remote file open, its footer read (or not).
fn ledger(footer: bool) -> Ledger {
    let mut consent = Consent::new();
    consent.file(Some(SIZE));
    if footer {
        let _ = consent.footer(layout());
    }
    Rc::new(RefCell::new(consent))
}

/// View 1's pages, of 30,000 rows, filtered by `x > 1` through `i1`.
fn filtered(ledger: &Ledger) -> Asking<u32> {
    let mut asking = Asking::new(ledger.clone(), 1, true, Some(layout()), 30_000, None);
    asking.follow(Some("x > 1"), Some("i1"));
    asking
}

/// Decides `rows` of index `i1` for request `request`, its counts in
/// already.
fn decide(asking: &mut Asking<u32>, request: u32, rows: Range<u64>) -> Decision {
    let decision = asking.decide(request, Reading::Index("i1"), rows);
    if !matches!(decision, Decision::Wait(_)) {
        asking.done(request);
    }
    decision
}

fn counted(ledger: &Ledger, kept: Kept) -> Asking<u32> {
    let mut asking = filtered(ledger);
    assert!(matches!(
        asking.decide(0, Reading::Index("i1"), 0..10),
        Decision::Count(_)
    ));
    asking.counted("i1", Ok(kept));
    asking.done(0);
    asking
}

/// A press on the ask as it's drawn, and the held pages it lets go.
fn press(ledger: &Ledger, asking: &mut Asking<u32>, press: Press) {
    let asked = asking.asked().expect("asked");
    let shown = match press {
        Press::View => asked.rest,
        _ => asked.screen,
    };
    assert!(ledger.borrow_mut().answer(asked.id, shown, press).is_some());
    asking.resync();
}

#[test]
fn a_page_under_the_line_reads_and_one_past_it_is_held() {
    let ledger = ledger(true);
    let mut asking = counted(&ledger, sparse());
    // One lone group: about 21 MB.
    assert!(matches!(decide(&mut asking, 1, 0..10), Decision::Read(_)));
    assert_eq!(asking.asked(), None);
    // Two groups apart: past the line.
    let Decision::Held(slot) = decide(&mut asking, 2, 10..30) else {
        panic!("held");
    };
    let asked = asking.asked().expect("asked");
    assert!(!asked.again);
    assert_eq!(asked.first_row, 10);
    assert!(asked.screen > ASK_ABOVE);
    // The first time, the view's figure is all its rows'.
    assert_eq!(asked.rest, layout().groups(sparse().all()));
    assert_eq!(asked.rest_rows, 100);
    assert!(!slot.released());
    // It's the ledger's one ask of the view's pages.
    assert_eq!(ledger.borrow().asking().len(), 1);
    assert_eq!(ledger.borrow().asking()[0].id, asked.id);
}

#[test]
fn this_screen_allows_its_groups_and_a_page_past_them_asks_again() {
    let ledger = ledger(true);
    let mut asking = counted(&ledger, sparse());
    let Decision::Held(slot) = decide(&mut asking, 1, 10..30) else {
        panic!("held");
    };
    press(&ledger, &mut asking, Press::Screen);
    assert!(slot.released());
    // Let go, it decides again, and reads.
    assert!(matches!(decide(&mut asking, 1, 10..30), Decision::Read(_)));
    assert_eq!(asking.asked(), None);
    // Read again (evicted, say): allowed, nothing asked.
    assert!(matches!(decide(&mut asking, 2, 10..30), Decision::Read(_)));
    // Past it: asked again, the rest not counting what was allowed.
    let Decision::Held(_) = decide(&mut asking, 3, 30..50) else {
        panic!("held");
    };
    let asked = asking.asked().expect("asked again");
    assert!(asked.again);
    // Places 10 to 29 are groups 3 and 6; group 0 was never read.
    let rest: Vec<usize> = [0].into_iter().chain((3..10).map(|n| n * 3)).collect();
    assert_eq!(asked.rest, layout().groups(&rest));
    // Its rows: the 80 kept in those eight groups, not the view's 100.
    assert_eq!(asked.rest_rows, 80);
}

#[test]
fn a_press_on_an_ask_drawn_before_changes_nothing() {
    let ledger = ledger(true);
    let mut asking = counted(&ledger, sparse());
    let Decision::Held(first) = decide(&mut asking, 1, 10..30) else {
        panic!("held");
    };
    let drawn = asking.asked().expect("asked");
    // Another page joins it: a new ask, the one drawn is gone.
    let Decision::Held(_) = decide(&mut asking, 2, 30..50) else {
        panic!("held");
    };
    assert!(
        ledger
            .borrow_mut()
            .answer(drawn.id, drawn.screen, Press::Screen)
            .is_none()
    );
    assert!(!asking.resync());
    assert!(!first.released());
}

#[test]
fn scroll_freely_allows_every_group_of_the_view() {
    let ledger = ledger(true);
    let mut asking = counted(&ledger, sparse());
    let Decision::Held(slot) = decide(&mut asking, 1, 10..30) else {
        panic!("held");
    };
    press(&ledger, &mut asking, Press::View);
    assert!(slot.released());
    assert!(matches!(decide(&mut asking, 2, 30..100), Decision::Read(_)));
    assert!(matches!(decide(&mut asking, 3, 0..100), Decision::Read(_)));
}

#[test]
fn the_allowance_is_kept_while_the_filter_stands() {
    let ledger = ledger(true);
    let mut asking = counted(&ledger, sparse());
    let Decision::Held(_) = decide(&mut asking, 1, 10..30) else {
        panic!("held");
    };
    press(&ledger, &mut asking, Press::View);
    // An index built again for the same filter (a recovery's): its rows
    // counted again, the allowance kept.
    asking.follow(Some("x > 1"), Some("i2"));
    let mut read = |request, rows| asking.decide(request, Reading::Index("i2"), rows);
    assert!(matches!(read(2, 0..100), Decision::Count(_)));
    asking.counted("i2", Ok(sparse()));
    assert!(matches!(
        asking.decide(2, Reading::Index("i2"), 0..100),
        Decision::Read(_)
    ));
    asking.done(2);
    // Cleared, then the same filter again: asked again.
    asking.follow(None, None);
    asking.follow(Some("x > 1"), Some("i2"));
    assert!(matches!(
        asking.decide(3, Reading::Index("i2"), 10..30),
        Decision::Held(_)
    ));
    assert!(!asking.asked().expect("asked").again);
}

#[test]
fn a_filter_changed_ends_every_grant_of_the_views_filters() {
    let ledger = ledger(true);
    let mut asking = counted(&ledger, sparse());
    let question = Step::Question {
        view: 1,
        filters: Some("x > 1".into()),
        column: "a".into(),
    };
    let Answer::Ask(id) = ledger.borrow_mut().request(question.clone(), 40_000_000) else {
        panic!("asks");
    };
    ledger.borrow_mut().answer(id, 40_000_000, Press::Allow);
    assert!(ledger.borrow().granted(&question));
    asking.follow(Some("x > 2"), Some("i3"));
    assert!(!ledger.borrow().granted(&question));
}

#[test]
fn a_held_page_cancelled_lets_go_and_the_ask_goes() {
    let ledger = ledger(true);
    let mut asking = counted(&ledger, sparse());
    let Decision::Held(slot) = decide(&mut asking, 1, 10..30) else {
        panic!("held");
    };
    asking.enter(1);
    assert!(asking.cancel(1));
    assert!(slot.released());
    assert_eq!(asking.asked(), None);
    assert!(ledger.borrow().asking().is_empty());
    // Deciding again, it's cancelled (the engine answers a page so).
    assert!(matches!(
        decide(&mut asking, 1, 10..30),
        Decision::Cancelled
    ));
}

#[test]
fn reads_wait_for_the_count_and_one_cancelled_meanwhile_reads_as_cancelled() {
    let ledger = ledger(true);
    let mut asking = filtered(&ledger);
    let index = Reading::Index("i1");
    assert!(matches!(
        asking.decide(1, index, 10..30),
        Decision::Count(_)
    ));
    let Decision::Wait(slot) = asking.decide(2, index, 30..50) else {
        panic!("waits");
    };
    assert!(!asking.cancel(2));
    asking.counted("i1", Ok(sparse()));
    assert!(slot.released());
    // The cancelled one is cancelled (its engine read answers so).
    assert!(matches!(
        asking.decide(2, index, 30..50),
        Decision::Cancelled
    ));
    asking.done(2);
    assert!(matches!(asking.decide(1, index, 10..30), Decision::Held(_)));
}

/// A count canceled is counted again at the next page, one failed once
/// more, and failing again every page is held with the view's whole
/// figure until the filters change (it read every page unasked before).
#[test]
fn a_count_that_fails_holds_its_pages() {
    let ledger = ledger(true);
    let index = Reading::Index("i1");
    let mut asking = filtered(&ledger);
    let count = |asking: &mut Asking<u32>| {
        let decision = asking.decide(1, index, 10..30);
        asking.done(1);
        matches!(decision, Decision::Count(_))
    };
    assert!(count(&mut asking));
    asking.counted("i1", Err(Uncounted::Cancelled));
    assert!(count(&mut asking), "a cancel is counted again");
    asking.counted("i1", Err(Uncounted::Cancelled));
    assert!(count(&mut asking), "and again: a cancel is no error");
    asking.counted("i1", Err(Uncounted::Failed));
    assert!(count(&mut asking), "an error is counted once more");
    asking.counted("i1", Err(Uncounted::Failed));
    let Decision::Held(_) = asking.decide(1, index, 10..30) else {
        panic!("held with the view's whole figure");
    };
    let asked = asking.asked().expect("asked");
    assert!(!asked.placed);
    let whole = layout().groups(&(0..30).collect::<Vec<_>>());
    assert_eq!((asked.screen, asked.rest), (whole, whole));
    // Another filter is counted afresh.
    asking.follow(Some("x > 2"), Some("i2"));
    asking.done(1);
    assert!(asking.asked().is_none());
    assert!(matches!(
        asking.decide(2, Reading::Index("i2"), 0..10),
        Decision::Count(_)
    ));
}

/// A footer that can't say a row group's rows places no row: a filtered
/// page isn't counted by groups (`kept_sql` reads the groups' first rows)
/// but held with the view's whole figure (it was counted before).
#[test]
fn a_footer_that_cant_place_rows_holds_a_filtered_page_with_the_whole_figure() {
    let chunks: Vec<ChunkRow> = (0..30u64)
        .map(|group| ChunkRow {
            group,
            rows: if group == 7 {
                crate::fetch::UNKNOWN_ROWS
            } else {
                1_000
            },
            path: "a".into(),
            at: 4 + group * 10_000_000,
            bytes: 10_000_000,
        })
        .collect();
    let unplaced = Rc::new(Layout::from_chunks(&chunks, &["a"], SIZE));
    assert!(unplaced.unplaced());
    let ledger = ledger(false);
    let _ = ledger.borrow_mut().footer(unplaced.clone());
    let mut asking = Asking::new(ledger.clone(), 1, true, Some(unplaced), 30_000, None);
    asking.follow(Some("x > 1"), Some("i1"));
    let Decision::Held(_) = asking.decide(1, Reading::Index("i1"), 0..10) else {
        panic!("held, not counted");
    };
    assert!(!asking.asked().expect("asked").placed);
}

#[test]
fn a_source_that_is_no_remote_file_never_asks() {
    let ledger = ledger(true);
    let mut asking: Asking<u32> = Asking::new(ledger, 1, false, None, 30_000, None);
    assert!(!asking.asks());
    assert!(matches!(
        asking.decide(1, Reading::File, 0..30_000),
        Decision::Read(_)
    ));
}

/// With no footer read, a page's groups can't be known: it costs the
/// file's size, and asks (it read every page unasked before).
#[test]
fn with_no_footer_read_a_page_asks_with_the_files_size() {
    let ledger = ledger(false);
    let mut unfiltered: Asking<u32> = Asking::new(ledger.clone(), 1, true, None, 30_000, None);
    assert!(matches!(
        unfiltered.decide(1, Reading::File, 0..1_024),
        Decision::Held(_)
    ));
    assert_eq!(unfiltered.asked().expect("asked").screen, SIZE);
    let mut filtered: Asking<u32> = Asking::new(ledger, 2, true, None, 30_000, None);
    filtered.follow(Some("x > 1"), Some("i1"));
    // Nothing to count its rows by: held at once.
    assert!(matches!(
        filtered.decide(1, Reading::Index("i1"), 0..256),
        Decision::Held(_)
    ));
    assert_eq!(filtered.asked().expect("asked").screen, SIZE);
}

/// An unfiltered page is costed by its row groups, as a filtered one is
/// (`docs/DECISIONS.md`, "Scope", 2026-12-12, "An unfiltered page past
/// 32 MB asks…"): it read unasked before.
#[test]
fn an_unfiltered_page_past_the_line_asks_and_one_under_it_reads() {
    let ledger = ledger(true);
    let mut asking: Asking<u32> =
        Asking::new(ledger.clone(), 1, true, Some(layout()), 30_000, None);
    // Rows 0 to 1,023: groups 0 and 1, 20 MB side by side.
    assert!(matches!(
        asking.decide(1, Reading::File, 0..1_024),
        Decision::Read(_)
    ));
    asking.done(1);
    // Rows 5,000 to 8,999: groups 5 to 8, past the line.
    let Decision::Held(slot) = asking.decide(2, Reading::File, 5_000..9_000) else {
        panic!("held");
    };
    let asked = asking.asked().expect("asked");
    assert_eq!(asked.screen, layout().groups(&[5, 6, 7, 8]));
    assert_eq!((asked.first_row, asked.rest_rows), (5_000, 30_000));
    press(&ledger, &mut asking, Press::Screen);
    assert!(slot.released());
    assert!(matches!(
        asking.decide(2, Reading::File, 5_000..9_000),
        Decision::Read(_)
    ));
    asking.done(2);
    // Past it: asked again, the rows not yet allowed or read.
    assert!(matches!(
        asking.decide(3, Reading::File, 12_000..16_000),
        Decision::Held(_)
    ));
    let again = asking.asked().expect("asked again");
    assert!(again.again);
    // Groups 0, 1, and 5 to 8 were read or allowed: 24 of 30 left.
    assert_eq!(again.rest_rows, 24_000);
}

#[test]
fn a_read_cancelled_before_it_first_decides_is_never_held() {
    let ledger = ledger(true);
    let mut asking = counted(&ledger, sparse());
    // Asked for, then cancelled in the same turn, before its task runs.
    asking.enter(1);
    assert!(!asking.cancel(1));
    assert!(matches!(
        decide(&mut asking, 1, 10..30),
        Decision::Cancelled
    ));
    assert_eq!(asking.asked(), None);
}

#[test]
fn a_count_for_another_index_lets_the_reads_waiting_on_the_old_one_go() {
    let ledger = ledger(true);
    let mut asking = filtered(&ledger);
    let (old, new) = (Reading::Index("i1"), Reading::Index("i2"));
    assert!(matches!(asking.decide(1, old, 0..10), Decision::Count(_)));
    let Decision::Wait(slot) = asking.decide(2, old, 10..30) else {
        panic!("waits");
    };
    // Another filter lands before the count answers.
    asking.follow(Some("x > 2"), Some("i2"));
    assert!(matches!(asking.decide(3, new, 0..10), Decision::Count(_)));
    assert!(slot.released());
    // The old index's reads are stale: read unheld, never counted again.
    assert!(matches!(asking.decide(2, old, 10..30), Decision::Read(_)));
    assert!(matches!(asking.decide(1, old, 0..10), Decision::Read(_)));
    // The old count's answer is nobody's; the new one's waits on its own.
    asking.counted("i1", Ok(sparse()));
    assert!(matches!(asking.decide(4, new, 10..30), Decision::Wait(_)));
}

/// What a read of the view's places reads, asked nothing: a filter's by
/// its counted groups, every group before its count; the file's rows by
/// the footer's groups. The selection's summary is costed by it.
#[test]
fn a_ranges_groups_are_its_rows_groups() {
    let ledger = ledger(true);
    let mut asking = filtered(&ledger);
    assert_eq!(
        asking.groups_of(Reading::Index("i1"), 0..30),
        Groups::Every,
        "before its count"
    );
    assert!(matches!(
        asking.decide(0, Reading::Index("i1"), 0..10),
        Decision::Count(_)
    ));
    asking.counted("i1", Ok(sparse()));
    asking.done(0);
    // Places 10 to 29: the second and third groups kept, 3 and 6.
    assert_eq!(
        asking.groups_of(Reading::Index("i1"), 10..30),
        Groups::of([3, 6])
    );
    assert_eq!(
        asking.groups_of(Reading::File, 1_500..4_200),
        Groups::of([1, 2, 3, 4])
    );
    assert!(ledger.borrow().asking().is_empty(), "nothing asked");
}

/// DuckDB's stop under a count is no error of the count's: counted again,
/// as a cancel is, so two stops never leave the view's pages at the whole
/// figure.
#[test]
fn a_stop_under_a_count_counts_it_again() {
    use seiza_duckdb::EngineError;
    assert_eq!(
        Uncounted::of(&EngineError::Stopped("gone".into())),
        Uncounted::Cancelled
    );
    assert_eq!(Uncounted::of(&EngineError::Cancelled), Uncounted::Cancelled);
    assert_eq!(
        Uncounted::of(&EngineError::Engine("no such table".into())),
        Uncounted::Failed
    );
}

/// A filtered range past `LISTED_MOST` rows is read by its bounds: every
/// group between its first kept row's and its last's. Up to it, its rows'
/// groups, and those across a gap the read-ahead reads.
#[test]
fn a_filtered_ranges_groups_are_those_its_read_fetches() {
    let ledger = ledger(true);
    // 5,000 kept rows in group 0 and 5,000 in group 29: a range of all
    // 10,000 is past `LISTED_MOST`.
    let ends = Kept::of(&[(0, 5_000), (29, 5_000)]);
    let asking = counted(&ledger, ends);
    assert_eq!(
        asking.groups_of(Reading::Index("i1"), 0..10_000),
        Groups::of(0..=29),
        "read by its bounds"
    );
    // Listed: groups 0 and 29, 290 MB apart, read alone.
    assert_eq!(
        asking.groups_of(Reading::Index("i1"), 4_990..5_010),
        Groups::of([0, 29])
    );
}
