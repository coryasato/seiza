use super::*;
use crate::fetch::ChunkRow;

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
    Rc::new(Layout::from_chunks(&chunks, &["a"], 300_000_004))
}

/// Kept: 10 rows in every third group (0, 3, …, 27), places 0 to 99.
fn sparse() -> Kept {
    Kept::of(&(0..10).map(|n| (n * 3, 10)).collect::<Vec<_>>())
}

/// Decides `rows` for request `request`, its counts in already.
fn decide(asking: &mut Asking<u32>, request: u32, rows: Range<u64>) -> Decision {
    let decision = asking.decide(request, "i1", rows);
    if !matches!(decision, Decision::Wait(_)) {
        asking.done(request);
    }
    decision
}

fn counted(kept: Kept) -> Asking<u32> {
    let mut asking = Asking::new(Some(layout()));
    asking.follow(Some("x > 1"), Some("i1"));
    assert!(matches!(asking.decide(0, "i1", 0..10), Decision::Count(_)));
    asking.counted("i1", Some(kept));
    asking.done(0);
    asking
}

#[test]
fn the_kept_rows_are_counted_by_row_group() {
    let layout = layout();
    assert_eq!(
        kept_sql("tycho_view.v1", &layout),
        "SELECT __seiza_row // 1000 AS g, count(*) AS n FROM tycho_view.v1 GROUP BY g ORDER BY g"
    );
    // Groups of other sizes: by the last first row at or before each.
    let chunks = [(0, 500), (1, 700)].map(|(group, rows)| ChunkRow {
        group,
        rows,
        path: "a".into(),
        at: 4 + group * 100,
        bytes: 100,
    });
    let uneven = Layout::from_chunks(&chunks, &["a"], 204);
    assert_eq!(
        kept_sql("t", &uneven),
        "SELECT b.g AS g, count(*) AS n FROM t AS i ASOF JOIN (VALUES (0, 0), (1, 500)) AS b(g, first) ON i.__seiza_row >= b.first GROUP BY b.g ORDER BY b.g"
    );
    let kept = sparse();
    assert_eq!(kept.groups_of(0..10), vec![0]);
    assert_eq!(kept.groups_of(5..25), vec![0, 3, 6]);
    assert_eq!(kept.groups_of(90..300), vec![27]);
    assert_eq!(kept.groups_of(3..3), Vec::<usize>::new());
    assert_eq!(kept.all().len(), 10);
}

#[test]
fn a_page_under_the_line_reads_and_one_past_it_is_held() {
    let mut asking = counted(sparse());
    // One lone group: about 21 MB.
    assert!(matches!(decide(&mut asking, 1, 0..10), Decision::Read));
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
}

#[test]
fn this_screen_allows_its_groups_and_a_page_past_them_asks_again() {
    let mut asking = counted(sparse());
    let Decision::Held(slot) = decide(&mut asking, 1, 10..30) else {
        panic!("held");
    };
    assert!(asking.allow(Allow::Screen));
    assert!(slot.released());
    assert_eq!(asking.asked(), None);
    // Read again (evicted, say): allowed, nothing asked.
    assert!(matches!(decide(&mut asking, 2, 10..30), Decision::Read));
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
fn scroll_freely_allows_every_group_of_the_view() {
    let mut asking = counted(sparse());
    let Decision::Held(slot) = decide(&mut asking, 1, 10..30) else {
        panic!("held");
    };
    assert!(asking.allow(Allow::View));
    assert!(slot.released());
    assert!(matches!(decide(&mut asking, 2, 30..100), Decision::Read));
    assert!(matches!(decide(&mut asking, 3, 0..100), Decision::Read));
}

#[test]
fn the_allowance_is_kept_while_the_filter_stands() {
    let mut asking = counted(sparse());
    let Decision::Held(_) = decide(&mut asking, 1, 10..30) else {
        panic!("held");
    };
    asking.allow(Allow::View);
    // An index built again for the same filter (a recovery's): its rows
    // counted again, the allowance kept.
    asking.follow(Some("x > 1"), Some("i2"));
    assert!(matches!(asking.decide(2, "i2", 0..100), Decision::Count(_)));
    asking.counted("i2", Some(sparse()));
    assert!(matches!(asking.decide(2, "i2", 0..100), Decision::Read));
    asking.done(2);
    // Cleared, then the same filter again: asked again.
    asking.follow(None, None);
    asking.follow(Some("x > 1"), Some("i2"));
    assert!(matches!(asking.decide(3, "i2", 10..30), Decision::Held(_)));
    assert!(!asking.asked().expect("asked").again);
}

#[test]
fn a_held_page_cancelled_lets_go_and_the_ask_goes() {
    let mut asking = counted(sparse());
    let Decision::Held(slot) = decide(&mut asking, 1, 10..30) else {
        panic!("held");
    };
    assert!(asking.cancel(1));
    assert!(slot.released());
    assert_eq!(asking.asked(), None);
    // A press with nothing held allows nothing.
    assert!(!asking.allow(Allow::View));
}

#[test]
fn reads_wait_for_the_count_and_one_cancelled_meanwhile_reads_as_cancelled() {
    let mut asking: Asking<u32> = Asking::new(Some(layout()));
    asking.follow(Some("x > 1"), Some("i1"));
    assert!(matches!(asking.decide(1, "i1", 10..30), Decision::Count(_)));
    let Decision::Wait(slot) = asking.decide(2, "i1", 30..50) else {
        panic!("waits");
    };
    assert!(!asking.cancel(2));
    asking.counted("i1", Some(sparse()));
    assert!(slot.released());
    // The cancelled one reads (its engine read answers cancelled).
    assert!(matches!(asking.decide(2, "i1", 30..50), Decision::Read));
    asking.done(2);
    assert!(matches!(asking.decide(1, "i1", 10..30), Decision::Held(_)));
    // A count that failed reads as before the ask.
    let mut failed: Asking<u32> = Asking::new(Some(layout()));
    failed.follow(Some("x > 1"), Some("i1"));
    assert!(matches!(failed.decide(1, "i1", 10..30), Decision::Count(_)));
    failed.counted("i1", None);
    assert!(matches!(failed.decide(1, "i1", 10..30), Decision::Read));
}

#[test]
fn a_source_with_no_footer_never_asks() {
    let mut asking: Asking<u32> = Asking::new(None);
    assert!(!asking.asks());
    assert!(matches!(asking.decide(1, "i1", 0..100), Decision::Read));
}

#[test]
fn a_read_cancelled_before_it_first_decides_is_never_held() {
    let mut asking = counted(sparse());
    // Asked for, then cancelled in the same turn, before its task runs.
    asking.enter(1);
    assert!(!asking.cancel(1));
    assert!(matches!(asking.decide(1, "i1", 10..30), Decision::Read));
    asking.done(1);
    assert_eq!(asking.asked(), None);
}

#[test]
fn a_count_for_another_index_lets_the_reads_waiting_on_the_old_one_go() {
    let mut asking: Asking<u32> = Asking::new(Some(layout()));
    asking.follow(Some("x > 1"), Some("i1"));
    assert!(matches!(asking.decide(1, "i1", 0..10), Decision::Count(_)));
    let Decision::Wait(slot) = asking.decide(2, "i1", 10..30) else {
        panic!("waits");
    };
    // Another filter lands before the count answers.
    asking.follow(Some("x > 2"), Some("i2"));
    assert!(matches!(asking.decide(3, "i2", 0..10), Decision::Count(_)));
    assert!(slot.released());
    // The old index's reads are stale: read unheld, never counted again.
    assert!(matches!(asking.decide(2, "i1", 10..30), Decision::Read));
    assert!(matches!(asking.decide(1, "i1", 0..10), Decision::Read));
    // The old count's answer is nobody's; the new one's waits on its own.
    asking.counted("i1", Some(sparse()));
    assert!(matches!(asking.decide(4, "i2", 10..30), Decision::Wait(_)));
}
