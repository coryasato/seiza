//! The ledger's cases, rule by rule as the module's header says them.

use super::*;
use crate::fetch::ChunkRow;

/// 30 row groups of 10 MB, back to back (`table/ask/tests.rs`'s): a
/// lone group fetches about 21 MB, two three apart about 43 MB, past the
/// line.
pub(super) fn layout() -> Rc<Layout> {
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

pub(super) const SIZE: u64 = 300_000_004;
const PAST: u64 = ASK_ABOVE + 1;

fn remote() -> Consent {
    let mut consent = Consent::new();
    consent.file(Some(SIZE));
    consent.footer(layout());
    consent
}

fn task(id: TaskId) -> Step {
    Step::Task(id)
}

fn page(page: u64, groups: &[usize]) -> Page {
    Page {
        page,
        groups: Groups::of(groups.iter().copied()),
        view: Groups::of((0..30).step_by(3)),
    }
}

fn asked(answer: Answer) -> AskId {
    match answer {
        Answer::Ask(id) => id,
        Answer::Granted(_) => panic!("granted, not asked"),
    }
}

fn figure(consent: &Consent, id: AskId) -> Figure {
    let ask = consent.asking().iter().find(|ask| ask.id == id);
    ask.expect("asks").figure.clone()
}

fn screen(consent: &Consent, id: AskId) -> u64 {
    match figure(consent, id) {
        Figure::Pages { screen, .. } => screen,
        Figure::Bytes(_) => panic!("a step's ask"),
    }
}

fn rest(consent: &Consent, id: AskId) -> u64 {
    match figure(consent, id) {
        Figure::Pages { rest, .. } => rest,
        Figure::Bytes(_) => panic!("a step's ask"),
    }
}

#[test]
fn a_file_from_the_device_is_granted_at_once() {
    let mut consent = Consent::new();
    assert!(consent.request(task(1), u64::MAX).granted());
    consent.file(None);
    assert!(consent.request(task(1), u64::MAX).granted());
    assert!(consent.request_page(0, None, page(1, &[0, 3])).granted());
    assert!(consent.asking().is_empty());
}

#[test]
fn a_step_under_the_line_is_granted_and_one_past_it_asks() {
    let mut consent = remote();
    assert!(consent.request(task(1), ASK_ABOVE).granted());
    let id = asked(consent.request(task(1), PAST));
    assert_eq!(consent.asking().len(), 1);
    assert_eq!(figure(&consent, id), Figure::Bytes(PAST));
}

#[test]
fn the_same_figure_keeps_its_ask_and_another_replaces_it() {
    let mut consent = remote();
    let first = asked(consent.request(task(1), PAST));
    assert_eq!(asked(consent.request(task(1), PAST)), first);
    let second = asked(consent.request(task(1), PAST + 5));
    assert_ne!(second, first);
    assert_eq!(consent.asking().len(), 1, "one ask a key");
    assert_eq!(
        consent.answer(first, PAST, Press::Allow),
        None,
        "the old id is gone"
    );
}

#[test]
fn allow_grants_the_figure_shown_and_no_more() {
    let mut consent = remote();
    let id = asked(consent.request(task(1), PAST));
    let answered = consent.answer(id, PAST, Press::Allow).expect("answered");
    assert!(answered.allowed);
    assert!(consent.asking().is_empty());
    assert!(consent.request(task(1), PAST).granted());
    assert!(consent.request(task(1), PAST - 10).granted());
    // Reckoned again at its turn, past what was allowed: asked again.
    assert!(!consent.request(task(1), PAST + 1).granted());
    // Another task isn't covered.
    assert!(!consent.request(task(2), PAST).granted());
}

#[test]
fn a_press_that_isnt_the_asks_changes_nothing() {
    let mut consent = remote();
    let id = asked(consent.request(task(1), PAST));
    let before = consent.clone();
    assert_eq!(
        consent.answer(id, PAST - 1, Press::Allow),
        None,
        "other bytes"
    );
    assert_eq!(
        consent.answer(id, PAST, Press::Screen),
        None,
        "a table's press"
    );
    assert_eq!(
        consent.answer(AskId(id.0 + 7), PAST, Press::Allow),
        None,
        "no such id"
    );
    assert_eq!(consent, before);
}

#[test]
fn a_doubled_press_answers_once() {
    let mut consent = remote();
    let a = asked(consent.request(task(1), PAST));
    let b = asked(consent.request(task(2), PAST));
    assert!(consent.answer(a, PAST, Press::Allow).is_some());
    assert_eq!(consent.answer(a, PAST, Press::Allow), None);
    assert!(!consent.request(task(2), PAST).granted(), "B still asks");
    assert_eq!(
        consent.ask_of(&Key::Step(task(2))).map(|ask| ask.id),
        Some(b)
    );
}

#[test]
fn not_now_lets_the_ask_go_and_grants_nothing() {
    let mut consent = remote();
    let id = asked(consent.request(task(1), PAST));
    let answered = consent.answer(id, PAST, Press::NotNow).expect("answered");
    assert!(!answered.allowed);
    assert!(consent.asking().is_empty());
    let again = asked(consent.request(task(1), PAST));
    assert_ne!(again, id, "a new ask");
}

#[test]
fn a_step_granted_since_drops_its_ask() {
    let mut consent = remote();
    asked(consent.request(task(1), PAST));
    assert!(consent.request(task(1), 10).granted());
    assert!(consent.asking().is_empty());
}

#[test]
fn a_summarys_grant_is_one_read() {
    let mut consent = remote();
    let step = Step::Summary { view: 0, ask: 4 };
    let id = asked(consent.request(step.clone(), PAST));
    consent.answer(id, PAST, Press::Allow);
    assert!(consent.request(step.clone(), PAST).granted());
    assert!(!consent.request(step, PAST).granted(), "spent");
}

#[test]
fn a_grouping_covers_its_totals_only_once_allowed() {
    let mut consent = remote();
    consent.cover(&task(1), Step::Totals(0));
    assert!(
        !consent.request(Step::Totals(0), PAST).granted(),
        "from nothing"
    );
    let id = asked(consent.request(task(1), PAST));
    consent.answer(id, PAST, Press::Allow);
    consent.cover(&task(1), Step::Totals(0));
    assert!(consent.asking().is_empty(), "the totals' ask went with it");
    assert!(consent.request(Step::Totals(0), u64::MAX).granted());
    consent.end(Scope::Filters(0));
    assert!(
        !consent.request(Step::Totals(0), PAST).granted(),
        "a filter typed"
    );
}

#[test]
fn a_page_under_the_line_reads_and_its_groups_count_as_allowed() {
    let mut consent = remote();
    assert!(consent.request_page(0, Some("f"), page(1, &[0])).granted());
    // Group 0 with 3 is past the line, but 0 is allowed: 3 alone is under.
    assert!(consent.request_page(0, Some("f"), page(2, &[3])).granted());
    assert!(
        consent
            .request_page(0, Some("f"), page(3, &[0, 3]))
            .granted()
    );
}

#[test]
fn held_pages_join_one_ask_and_this_screen_allows_their_groups() {
    let mut consent = remote();
    let first = asked(consent.request_page(0, Some("f"), page(1, &[0, 3])));
    let second = asked(consent.request_page(0, Some("f"), page(2, &[6, 9])));
    assert_ne!(first, second, "the ask changed");
    assert_eq!(consent.asking().len(), 1);
    let shown = screen(&consent, second);
    assert_eq!(shown, layout().groups(&[0, 3, 6, 9]));
    assert_eq!(
        consent.answer(first, shown, Press::Screen),
        None,
        "the old ask"
    );
    let answered = consent
        .answer(second, shown, Press::Screen)
        .expect("answered");
    assert_eq!(answered.pages, vec![1, 2]);
    assert!(
        consent
            .request_page(0, Some("f"), page(1, &[0, 3]))
            .granted()
    );
    assert!(
        consent
            .request_page(0, Some("f"), page(2, &[6, 9]))
            .granted()
    );
    // Past what was allowed: asked again.
    let again = asked(consent.request_page(0, Some("f"), page(3, &[12, 15])));
    assert!(matches!(
        figure(&consent, again),
        Figure::Pages { again: true, .. }
    ));
}

#[test]
fn scroll_freely_allows_every_group_of_the_view() {
    let mut consent = remote();
    let id = asked(consent.request_page(0, Some("f"), page(1, &[0, 3])));
    let shown = rest(&consent, id);
    assert_eq!(
        shown,
        layout().groups(&(0..30).step_by(3).collect::<Vec<_>>())
    );
    consent.answer(id, shown, Press::View).expect("answered");
    assert!(
        consent
            .request_page(0, Some("f"), page(2, &[24, 27]))
            .granted()
    );
    assert!(
        !consent
            .request_page(0, Some("f"), page(3, &[1, 4]))
            .granted()
    );
}

#[test]
fn a_withdrawn_page_leaves_its_ask() {
    let mut consent = remote();
    asked(consent.request_page(0, None, page(1, &[0, 3])));
    let both = asked(consent.request_page(0, None, page(2, &[6, 9])));
    consent.withdraw_page(0, None, 2);
    let one = consent.asking()[0].id;
    assert_ne!(one, both, "the ask changed under it");
    assert_eq!(screen(&consent, one), layout().groups(&[0, 3]));
    consent.withdraw_page(0, None, 1);
    assert!(consent.asking().is_empty());
}

#[test]
fn a_page_with_no_footer_costs_the_files_size() {
    let mut consent = Consent::new();
    consent.file(Some(SIZE));
    let id = asked(consent.request_page(0, None, page(1, &[0, 3])));
    assert_eq!(screen(&consent, id), SIZE);
    consent.footer(layout());
    let ask = consent.asking()[0].id;
    assert_ne!(ask, id, "its figure changed: a new ask");
    assert_eq!(screen(&consent, ask), layout().groups(&[0, 3]), "refigured");
}

#[test]
fn a_page_held_before_the_footer_goes_once_its_figure_is_under_the_line() {
    let mut consent = Consent::new();
    consent.file(Some(SIZE));
    asked(consent.request_page(0, None, page(1, &[0])));
    let both = asked(consent.request_page(0, None, page(2, &[0, 3, 6, 9])));
    let released = consent.footer(layout());
    let key = Key::Pages {
        view: 0,
        filter: None,
    };
    assert_eq!(released, vec![(key, 1)], "about 21 MB: it decides again");
    let ask = &consent.asking()[0];
    assert_ne!(ask.id, both, "the ask changed under it");
    assert_eq!(ask.pages().collect::<Vec<_>>(), vec![2]);
    assert_eq!(screen(&consent, ask.id), layout().groups(&[0, 3, 6, 9]));
    assert!(consent.request_page(0, None, page(1, &[0])).granted());
}

#[test]
fn a_page_whose_rows_cant_be_placed_costs_every_group() {
    let mut consent = remote();
    let unplaced = Page {
        page: 1,
        groups: Groups::Every,
        view: Groups::Every,
    };
    let id = asked(consent.request_page(0, Some("f"), unplaced.clone()));
    let shown = screen(&consent, id);
    assert_eq!(shown, layout().groups(&(0..30).collect::<Vec<_>>()));
    consent.answer(id, shown, Press::Screen).expect("answered");
    assert!(consent.request_page(0, Some("f"), unplaced).granted());
}

#[test]
fn a_pages_grant_is_of_its_filter() {
    let mut consent = remote();
    let id = asked(consent.request_page(0, Some("f"), page(1, &[0, 3])));
    let shown = screen(&consent, id);
    consent.answer(id, shown, Press::Screen);
    assert!(
        !consent
            .request_page(0, Some("g"), page(1, &[0, 3]))
            .granted()
    );
    assert!(!consent.request_page(0, None, page(1, &[0, 3])).granted());
    assert!(
        !consent
            .request_page(1, Some("f"), page(1, &[0, 3]))
            .granted()
    );
}

#[test]
fn a_grant_ends_with_its_scope() {
    let mut consent = remote();
    let allow = |consent: &mut Consent, step: Step| {
        let id = asked(consent.request(step.clone(), PAST));
        consent.answer(id, PAST, Press::Allow).expect("answered");
    };
    let question = Step::Question {
        view: 1,
        filters: Some("f".into()),
        column: "a".into(),
    };
    let profile = Step::Profile {
        view: 2,
        rows: "r".into(),
        column: "a".into(),
        stage: Stage::Exact,
    };
    for step in [task(1), question.clone(), profile.clone()] {
        allow(&mut consent, step);
    }
    consent.end(Scope::Task(1));
    assert!(!consent.request(task(1), PAST).granted());
    consent.end(Scope::Filters(1));
    assert!(!consent.request(question, PAST).granted());
    assert!(consent.request(profile.clone(), PAST).granted());
    consent.end(Scope::ProfileRows("r".into()));
    assert!(!consent.request(profile, PAST).granted());
}

#[test]
fn a_press_that_runs_nothing_leaves_nothing_allowed() {
    let mut consent = remote();
    let question = Step::Question {
        view: 1,
        filters: None,
        column: "a".into(),
    };
    let id = asked(consent.request(question.clone(), PAST));
    consent.answer(id, PAST, Press::Allow).expect("answered");
    consent.revoke(question.clone());
    assert!(!consent.request(question, PAST).granted());
}

#[test]
fn a_stop_ends_every_ask_and_keeps_the_pages_and_the_open() {
    let mut consent = remote();
    let open = Step::Open {
        address: "https://h/f.parquet".into(),
    };
    let id = asked(consent.request(open.clone(), PAST));
    consent.answer(id, PAST, Press::Allow);
    let id = asked(consent.request_page(0, None, page(1, &[0, 3])));
    let shown = screen(&consent, id);
    consent.answer(id, shown, Press::Screen);
    let id = asked(consent.request(task(1), PAST));
    consent.answer(id, PAST, Press::Allow);
    asked(consent.request(task(2), PAST));
    consent.end(Scope::Stop);
    assert!(consent.asking().is_empty());
    assert!(
        !consent.request(task(1), PAST).granted(),
        "a rebuild asks again"
    );
    assert!(consent.request_page(0, None, page(1, &[0, 3])).granted());
    assert!(consent.request(open, PAST).granted());
}

#[test]
fn the_opens_grant_outlives_the_file_at_no_larger_a_footer() {
    let address = "https://h/f.parquet";
    let open = || Step::Open {
        address: address.into(),
    };
    let mut consent = remote();
    let id = asked(consent.request(open(), PAST));
    consent.answer(id, PAST, Press::Allow);
    assert_eq!(consent.opened(address), Some(PAST));
    consent.file(Some(SIZE));
    assert!(consent.request(open(), PAST).granted(), "reopened");
    assert!(
        !consent.request(open(), PAST + 1).granted(),
        "a larger footer"
    );
    // A reload: a new ledger, handed the tab's note.
    let mut reloaded = Consent::new();
    reloaded.restore(address, PAST);
    reloaded.file(Some(SIZE));
    assert!(reloaded.request(open(), PAST).granted());
    reloaded.end(Scope::Open(address.into()));
    assert!(
        !reloaded.request(open(), PAST).granted(),
        "open it as it is now"
    );
}

#[test]
fn the_file_ends_every_grant_and_ask() {
    let mut consent = remote();
    let id = asked(consent.request(task(1), PAST));
    consent.answer(id, PAST, Press::Allow);
    asked(consent.request(task(2), PAST));
    consent.file(Some(SIZE));
    assert!(consent.asking().is_empty());
    assert!(!consent.request(task(1), PAST).granted());
}

#[test]
fn ids_are_never_reused() {
    let mut consent = remote();
    let a = asked(consent.request(task(1), PAST));
    consent.end(Scope::File);
    consent.file(Some(SIZE));
    let b = asked(consent.request(task(1), PAST));
    assert!(b > a);
}

/// The probe of ungranted queries counts what reads the file while it
/// lives: each way a `Read` is handed out, and none once it's dropped (an
/// ask hands out none).
#[test]
fn a_read_is_counted_while_it_lives() {
    let before = live_reads();
    let mut consent = remote();
    let Answer::Granted(step) = consent.request(task(1), 1) else {
        panic!("a step under the line is granted");
    };
    let small = consent.small(1).expect("under the line");
    let door = consent.door(Door::Turn);
    assert_eq!(live_reads(), before + 3);
    assert!(matches!(consent.request(task(2), PAST), Answer::Ask(_)));
    assert_eq!(live_reads(), before + 3);
    drop((step, small));
    assert_eq!(live_reads(), before + 1);
    drop(door);
    assert_eq!(live_reads(), before);
}

fn pages(view: ViewId) -> Key {
    Key::Pages { view, filter: None }
}

#[test]
fn a_read_again_needs_a_live_grant_and_asks_nothing() {
    let mut consent = Consent::new();
    consent.file(None);
    assert!(consent.read_again(&pages(0), &Groups::Every).is_ok());

    let mut consent = remote();
    let group = Groups::of([3]);
    let before = consent.clone();
    let cost = consent.read_again(&pages(0), &group).unwrap_err();
    assert!(cost <= ASK_ABOVE, "under the line, and still not allowed");
    assert!(consent == before, "asking changed the ledger");
    // Its page, read under the line, allows its groups, for its own view
    // and filter alone.
    assert!(consent.request_page(0, None, page(1, &[3])).granted());
    assert!(consent.read_again(&pages(0), &group).is_ok());
    assert!(consent.read_again(&pages(1), &group).is_err());
    assert!(consent.read_again(&pages(0), &Groups::of([3, 4])).is_err());
    assert!(consent.read_again(&pages(0), &Groups::Every).is_err());
    // Gone with its filters; a stop leaves it, as the pages' own.
    consent.end(Scope::Stop);
    assert!(consent.read_again(&pages(0), &group).is_ok());
    consent.end(Scope::Filters(0));
    assert_eq!(consent.read_again(&pages(0), &group).unwrap_err(), cost);
}

#[test]
fn a_press_to_read_again_allows_its_groups_at_the_figure_shown() {
    let mut consent = remote();
    let group = Groups::of([3]);
    let cost = consent.read_again(&pages(0), &group).unwrap_err();
    let before = consent.clone();
    assert!(!consent.allow_again(&pages(0), &group, cost + 1));
    assert!(
        consent == before,
        "another figure's press changed the ledger"
    );
    assert!(consent.allow_again(&pages(0), &group, cost));
    assert!(consent.read_again(&pages(0), &group).is_ok());
    // Pressed twice, it changes nothing.
    let before = consent.clone();
    assert!(consent.allow_again(&pages(0), &group, cost));
    assert!(consent == before);
}

#[test]
fn a_press_to_read_again_lets_go_the_held_pages_it_covers() {
    let mut consent = remote();
    let first = asked(consent.request_page(0, None, page(1, &[0, 3])));
    let second = asked(consent.request_page(0, None, page(2, &[6, 9])));
    assert_ne!(first, second);
    let groups = Groups::of([0, 3]);
    let cost = consent.read_again(&pages(0), &groups).unwrap_err();
    assert!(consent.allow_again(&pages(0), &groups, cost));
    let ask = &consent.asking()[0];
    assert_eq!(ask.pages().collect::<Vec<_>>(), [2]);
    assert_ne!(ask.id, second, "its figure is another: a new ask");
    let left = Groups::of([6, 9]);
    let cost = consent.read_again(&pages(0), &left).unwrap_err();
    assert!(consent.allow_again(&pages(0), &left, cost));
    assert!(consent.asking().is_empty());
}

#[test]
fn a_closed_file_leaves_none_remote() {
    let mut consent = Consent::new();
    assert!(!consent.remote());
    consent.file(None);
    assert!(!consent.remote());
    consent.file(Some(SIZE));
    assert!(consent.remote());
    // Closed, with no file opened after it: nothing is asked of a host.
    consent.end(Scope::File);
    assert!(!consent.remote());
    assert!(consent.request(task(1), PAST).granted());
}

#[test]
fn a_press_that_runs_nothing_ends_its_own_ask_alone() {
    let mut consent = remote();
    asked(consent.request(task(1), PAST));
    let other = asked(consent.request(task(2), PAST));
    consent.revoke(task(1));
    let left: Vec<AskId> = consent.asking().iter().map(|ask| ask.id).collect();
    assert_eq!(left, [other]);
}

#[test]
fn a_page_of_no_groups_reads_before_the_footer() {
    let mut consent = Consent::new();
    consent.file(Some(SIZE));
    assert!(consent.request_page(0, None, page(1, &[])).granted());
    assert!(!consent.request_page(0, None, page(2, &[0])).granted());
}

/// An unfiltered view's pages name every group of the file as their
/// view's (`table/ask.rs`): asked again, "Scroll freely" shows what is
/// left of them.
#[test]
fn scroll_freely_shows_what_an_unfiltered_view_has_left() {
    let mut consent = remote();
    let unfiltered = |name: u64, groups: &[usize]| Page {
        view: Groups::Every,
        ..page(name, groups)
    };
    let every = layout().groups(&(0..30).collect::<Vec<_>>());
    let id = asked(consent.request_page(0, None, unfiltered(1, &[0, 1, 2, 3])));
    assert_eq!(rest(&consent, id), every, "nothing allowed yet");
    let shown = screen(&consent, id);
    consent.answer(id, shown, Press::Screen).expect("answered");
    let id = asked(consent.request_page(0, None, unfiltered(2, &[10, 14])));
    let left = layout().groups(&(4..30).collect::<Vec<_>>());
    assert!(left < every);
    assert_eq!(rest(&consent, id), left);
}
