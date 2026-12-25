//! The table's fixtures (`fixtures/`; its README says what each holds), run
//! against the table itself. Paging scenarios drive a [`TallTableState`] in
//! GPUI's test app, on its clock, so the settle times are the table's own
//! timers; the delegate answers a page only when the scenario says. Cell text
//! goes through the cells' own formatting ([`shown_text`]). Each fixture has
//! negative controls, which must fail it.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use futures::channel::oneshot;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::{App, AppContext as _, Bounds, Context, Entity, TestAppContext, point, px, size};
use serde_json::Value;

use super::{Drag, Paging, TallTableState, ViewAt, row_height, shown_text};
use crate::column::{CellKind, ColumnKind, LaidOutColumn, TallTableColumn};
use crate::delegate::{CellValue, PageError, PageLoad, TallTableDelegate, TallTablePage};

/// `paint.json`, with the feature.
#[cfg(feature = "custom-cells")]
mod paint;

/// `live`'s re-reads drawn in a window, on this file's scripted delegate.
#[cfg(feature = "live")]
mod live;

/// `follow` drawn in a window: the flag, the pin, and its events.
#[cfg(feature = "follow")]
mod follow;

/// `cells.json`'s `resize` section, and the bands, the drag, and the fit
/// in a window.
#[cfg(feature = "resize")]
mod resize;

/// `selection.json`, and the presses, drag, keys, and drawing in a window.
#[cfg(feature = "select")]
mod select;

/// `sort.json`'s cycle, and the arrows, their target, and what a sort
/// does, in a window.
#[cfg(feature = "sort")]
mod sort;

/// `pin.json`, and the pin drawn and driven in a window.
#[cfg(feature = "pin")]
mod pin;

/// `copy.json` and its controls: a selection's text and the limits,
/// through the keys and the host's `copy` in a window.
#[cfg(feature = "copy")]
mod copy;

/// The flash, and `paint.json`'s `flash` section, with both features.
#[cfg(all(feature = "live", feature = "custom-cells"))]
mod flash;

/// `density`: `fixtures/density.json` and its controls, and the density in
/// a window.
#[cfg(feature = "density")]
mod density;

/// `format`: `cells.json`'s `format` section and its controls, and
/// formatted columns drawn in a window.
#[cfg(feature = "format")]
mod format;

/// `format`'s date forms: `cells.json`'s `dates` section and its
/// controls, and date columns drawn in a window.
#[cfg(feature = "format")]
mod dates;

/// `reorder`: `fixtures/reorder.json` and its controls, and the order drawn
/// and driven in a window.
#[cfg(feature = "reorder")]
mod reorder;

/// `group-headers.json` (the drawing half), with the feature: the group
/// rows drawn in a window, beside each other feature built.
#[cfg(feature = "group-headers")]
mod groups;

/// `clicks`: no fixture; the presses' kinds, targets, and what they do
/// beside each other feature, in a window.
#[cfg(feature = "clicks")]
mod click;

/// `hide`: no fixture of its own (each fixture's `hidden` cases run in its
/// feature's file); a hidden column drawn and hit nowhere, the setters,
/// and each built feature's rule, in a window.
#[cfg(feature = "hide")]
mod hide;

/// `find`: `fixtures/find.json` and its controls, and the steps, the
/// landing, the cancels, and the drawing in a window.
#[cfg(feature = "find")]
mod find;

/// `popover`: the popover in a window, no fixture of its own: its
/// opening, closing, button, cue, placing, and each feature's rule.
#[cfg(feature = "popover")]
mod popover;

/// `header-icon`: no fixture; the icons drawn, raised, and pressed in a
/// window, and each built feature's rule.
#[cfg(feature = "header-icon")]
mod header_icon;
// `clicks`' header tap, with the header's other targets and `select`.
#[cfg(all(
    feature = "clicks",
    feature = "sort",
    feature = "resize",
    feature = "select",
    feature = "header-icon"
))]
mod header_tap;

/// `footer`: no fixture; the host's row drawn under the body, the
/// viewport less it, its tooltip and press, and each built feature's rule.
#[cfg(feature = "footer")]
mod footer;

/// `replace_rows`, in every build: what it clears and keeps, the targets,
/// the swap, and its meeting with each feature built.
mod replace;

/// `republish_probes`, in every build: each probe's event reported again
/// at the next frame, unchanged, and once.
mod probes;

const PAGING: &str = include_str!("../../fixtures/paging.json");

/// A fixture case's `hidden` places (`hide`; `fixtures/README.md`), none
/// with no field.
#[cfg(any(
    all(feature = "pin", feature = "hide"),
    feature = "reorder",
    feature = "group-headers"
))]
fn hidden_places(case: &Value) -> Vec<usize> {
    case["hidden"]
        .as_array()
        .map(|places| {
            places
                .iter()
                .map(|place| place.as_u64().expect("a place") as usize)
                .collect()
        })
        .unwrap_or_default()
}

/// A case's `hidden` places as `set_hidden`'s flags over `count` columns
/// in the list's own order (a place its index), `None` with no field.
#[cfg(any(feature = "select", all(feature = "hide", feature = "copy")))]
fn hidden_flags(case: &Value, count: usize) -> Option<Vec<bool>> {
    let places = case["hidden"].as_array()?;
    let mut hidden = vec![false; count];
    for place in places {
        hidden[place.as_u64().expect("a place") as usize] = true;
    }
    Some(hidden)
}
const CELLS: &str = include_str!("../../fixtures/cells.json");

// --- paging ---

/// A page whose every value is the request that read it: the scenarios
/// watch which pages are read, `live`'s tests which read is drawn, and its
/// bytes are what the cache's budget counts.
struct Blank {
    bytes: usize,
    request: u32,
}

impl TallTablePage for Blank {
    fn value(&self, _: usize, _: usize) -> Option<CellValue<'_>> {
        Some(CellValue::Float(f64::from(self.request)))
    }

    fn heap_bytes(&self) -> usize {
        self.bytes
    }
}

/// A read the scenario hasn't answered yet.
struct Read {
    page: u64,
    request: u32,
    cancelled: bool,
    answer: oneshot::Sender<Result<Blank, PageError>>,
}

/// What the delegate was asked, in order (`load <page>`, `cancel <page>`),
/// and the reads still open.
#[derive(Default)]
struct Reads {
    log: Vec<String>,
    open: Vec<Read>,
    next: u32,
    /// The rows the source holds: a read must ask for a page's rows of them.
    rows: u64,
    /// Reads answer when sent, as a source with the rows in hand does
    /// (`live`'s tests).
    #[cfg(feature = "live")]
    at_once: Option<AtOnce>,
}

/// How a read answers when sent (`live`'s tests).
#[cfg(feature = "live")]
#[derive(Clone)]
enum AtOnce {
    /// A page of these bytes.
    Page(usize),
    Error(PageError),
}

/// A delegate whose reads answer only when the scenario says.
struct Script {
    reads: Rc<RefCell<Reads>>,
    page_rows: u64,
}

impl TallTableDelegate for Script {
    type Page = Blank;
    type Request = u32;

    fn load_page(&mut self, rows: Range<u64>, _: &mut App) -> (u32, PageLoad<Blank>) {
        let page = rows.start / self.page_rows;
        let start = page * self.page_rows;
        let mut reads = self.reads.borrow_mut();
        assert_eq!(
            rows,
            start..(start + self.page_rows).min(reads.rows),
            "page {page}'s rows"
        );
        let (answer, answered) = oneshot::channel();
        let request = reads.next;
        reads.next += 1;
        reads.log.push(format!("load {page}"));
        #[cfg(feature = "live")]
        if let Some(at_once) = reads.at_once.clone() {
            let answer = match at_once {
                AtOnce::Page(bytes) => Ok(Blank { bytes, request }),
                AtOnce::Error(error) => Err(error),
            };
            return (request, Box::pin(std::future::ready(answer)));
        }
        reads.open.push(Read {
            page,
            request,
            cancelled: false,
            answer,
        });
        (
            request,
            Box::pin(async move { answered.await.unwrap_or(Err(PageError::Cancelled)) }),
        )
    }

    fn cancel(&mut self, request: u32, _: &mut App) {
        let mut reads = self.reads.borrow_mut();
        let read = reads
            .open
            .iter_mut()
            .find(|read| read.request == request)
            .expect("a cancel names an open read");
        read.cancelled = true;
        let page = read.page;
        reads.log.push(format!("cancel {page}"));
    }

    /// Every sort accepted, and logged.
    #[cfg(feature = "sort")]
    fn sort(&mut self, keys: &[crate::Sort], _: &mut App) -> Result<(), crate::SortRefused> {
        let sort = keys.first().copied();
        let logged = match sort {
            Some(sort) => format!("sort {} {}", sort.column, direction_name(sort.direction)),
            None => "sort none".to_string(),
        };
        self.reads.borrow_mut().log.push(logged);
        Ok(())
    }
}

/// A direction as the fixtures write it.
#[cfg(feature = "sort")]
pub(super) fn direction_name(direction: crate::SortDirection) -> &'static str {
    match direction {
        crate::SortDirection::Ascending => "ascending",
        crate::SortDirection::Descending => "descending",
    }
}

/// A fixture's direction.
#[cfg(feature = "sort")]
pub(super) fn direction_of(name: &Value) -> crate::SortDirection {
    match name.as_str() {
        Some("ascending") => crate::SortDirection::Ascending,
        Some("descending") => crate::SortDirection::Descending,
        other => panic!("not a direction: {other:?}"),
    }
}

/// `Paging`'s fields, as the fixture names them.
const PAGING_FIELDS: [&str; 6] = [
    "page_rows",
    "prefetch",
    "budget_bytes",
    "max_in_flight",
    "scroll_settle_ms",
    "drag_settle_ms",
];

/// `paging` with a fixture's or a control's fields over it. A key it
/// doesn't know is an error: a misspelt control would change nothing.
fn paging_with(mut paging: Paging, fields: &Value) -> Paging {
    for key in fields.as_object().expect("paging fields").keys() {
        assert!(
            PAGING_FIELDS.contains(&key.as_str()),
            "unknown paging field {key}"
        );
    }
    let number = |key: &str| fields.get(key).and_then(Value::as_u64);
    if let Some(value) = number("page_rows") {
        paging.page_rows = value;
    }
    if let Some(value) = number("prefetch") {
        paging.prefetch = value;
    }
    if let Some(value) = number("budget_bytes") {
        paging.budget_bytes = value as usize;
    }
    if let Some(value) = number("max_in_flight") {
        paging.max_in_flight = value as usize;
    }
    if let Some(value) = number("scroll_settle_ms") {
        paging.scroll_settle = Duration::from_millis(value);
    }
    if let Some(value) = number("drag_settle_ms") {
        paging.drag_settle = Duration::from_millis(value);
    }
    paging
}

/// Whether `scenario` names `feature` among those it needs.
#[cfg(feature = "sort")]
fn needs(scenario: &Value, feature: &str) -> bool {
    scenario["features"]
        .as_array()
        .is_some_and(|features| features.iter().any(|named| named == feature))
}

/// Whether this build has every feature `scenario` needs (`features`) and
/// none it's skipped under (`without`).
fn applies(scenario: &Value) -> bool {
    let built = |feature: &Value| match feature.as_str() {
        Some("live") => cfg!(feature = "live"),
        Some("follow") => cfg!(feature = "follow"),
        Some("sort") => cfg!(feature = "sort"),
        other => panic!("a scenario names an unknown feature: {other:?}"),
    };
    let features = |key: &str| scenario[key].as_array().cloned().unwrap_or_default();
    features("features").iter().all(built) && !features("without").iter().any(built)
}

/// A `live` control's way of getting re-reads wrong, by its fixture name.
#[cfg(feature = "live")]
fn live_control(name: &str) -> crate::pages::Control {
    use crate::pages::Control;
    match name {
        "reread-unwanted" => Control::RereadUnwanted,
        "restart-stale" => Control::RestartStale,
        "drop-grown" => Control::DropGrown,
        other => panic!("unknown live control {other:?}"),
    }
}

/// A `cache` control's way of getting the base's cache wrong, by its
/// fixture name.
fn cache_control(name: &str) -> crate::pages::Control {
    use crate::pages::Control;
    match name {
        "keep-past-end" => Control::KeepPastShrink,
        other => panic!("unknown cache control {other:?}"),
    }
}

/// A `follow` control's way of getting following wrong, by its fixture name.
#[cfg(feature = "follow")]
fn follow_control(name: &str) -> super::follow::Control {
    use super::follow::Control;
    match name {
        "follow-at-end" => Control::FollowAtEnd,
        "follow-ignores-reader" => Control::IgnoresReader,
        "pin-to-rows" => Control::PinToRows,
        "top-first" => Control::TopFirst,
        "let-go-to-end" => Control::LetGoToEnd,
        other => panic!("unknown follow control {other:?}"),
    }
}

/// A `replace` or `sort` control's way of getting the reset they share
/// wrong, by its fixture name.
fn reset_control(name: &str) -> crate::pages::Control {
    use crate::pages::Control;
    match name {
        "keep-pages" => Control::ResetKeepsPages,
        other => panic!("unknown reset control {other:?}"),
    }
}

/// A control that isn't a paging field: a way of keeping pages (`cache`),
/// of replacing the rows (`replace`), of re-reading (`live`), of following
/// (`follow`), or of sorting (`sort`), by its fixture name.
#[derive(Debug, Clone, Copy)]
enum Wrong<'a> {
    Cache(&'a str),
    Replace(&'a str),
    #[cfg_attr(not(feature = "live"), expect(dead_code))]
    Live(&'a str),
    #[cfg_attr(not(feature = "follow"), expect(dead_code))]
    Follow(&'a str),
    #[cfg_attr(not(feature = "sort"), expect(dead_code))]
    Sort(&'a str),
}

/// What a step may check besides its requests.
const CHECKS: [&str; 4] = ["expect", "why", "following", "bottom"];

/// One scenario under `paging` (and a `cache`, `live`, or `follow` control,
/// if one is named): `Err` names the first step whose requests (or checks)
/// weren't the expected ones.
fn run_scenario(
    cx: &mut TestAppContext,
    paging: Paging,
    control: Option<Wrong>,
    scenario: &Value,
) -> Result<(), String> {
    let name = scenario["name"].as_str().unwrap_or("?");
    let rows = scenario["rows"].as_u64().expect("rows");
    let viewport_rows = scenario["viewport_rows"].as_f64().expect("viewport_rows");
    let page_bytes = scenario["page_bytes"].as_u64().expect("page_bytes") as usize;
    let reads = Rc::new(RefCell::new(Reads {
        rows,
        ..Reads::default()
    }));
    let mut table: Option<Entity<TallTableState<Script>>> = None;

    for (index, step) in scenario["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .enumerate()
    {
        let action = step
            .as_object()
            .and_then(|step| step.keys().find(|key| !CHECKS.contains(&key.as_str())))
            .cloned()
            .expect("a step has an action");
        let argument = &step[action.as_str()];
        match action.as_str() {
            "open" => {
                let delegate = Script {
                    reads: reads.clone(),
                    page_rows: paging.page_rows,
                };
                #[cfg_attr(not(feature = "sort"), expect(unused_mut))]
                let mut column = TallTableColumn::new("value", ColumnKind::Float);
                // Sortable only where a scenario sorts: the others are
                // pinned without the feature.
                #[cfg(feature = "sort")]
                {
                    column = column.sortable(needs(scenario, "sort"));
                }
                let opened =
                    cx.new(|cx| TallTableState::new(delegate, vec![column], rows, paging, cx));
                // The body the first frame measures: `viewport_rows` rows
                // above the horizontal scrollbar.
                let bar = f32::from(Scrollbar::width());
                let height = viewport_rows as f32 * f32::from(row_height()) + bar;
                opened.update(cx, |table, cx| {
                    table.set_body(
                        Bounds::new(point(px(0.), px(0.)), size(px(1200.), px(height))),
                        cx,
                    );
                    assert_eq!(
                        table.scroll.viewport_rows(),
                        viewport_rows,
                        "{name}: the viewport"
                    );
                    match control {
                        Some(Wrong::Cache(name)) => table.cache.control = cache_control(name),
                        Some(Wrong::Replace(name)) => table.cache.control = reset_control(name),
                        #[cfg(feature = "live")]
                        Some(Wrong::Live(name)) => table.cache.control = live_control(name),
                        #[cfg(feature = "follow")]
                        Some(Wrong::Follow(name)) => table.follow_control = follow_control(name),
                        #[cfg(feature = "sort")]
                        Some(Wrong::Sort(name)) => table.cache.control = reset_control(name),
                        _ => {}
                    }
                });
                table = Some(opened);
            }
            "scroll" => {
                let delta = argument.as_f64().expect("scroll: rows");
                on_table(cx, &table, |table, cx| table.scroll_by(delta, 0.0, cx));
            }
            // A sideways wheel, in pixels.
            "scroll_x" => {
                let x = argument.as_f64().expect("scroll_x: px") as f32;
                on_table(cx, &table, |table, cx| table.scroll_by(0.0, x, cx));
            }
            #[cfg(feature = "follow")]
            "follow" => on_table(cx, &table, |table, cx| table.follow(cx)),
            #[cfg(feature = "follow")]
            "let_go" => on_table(cx, &table, |table, cx| table.let_go(cx)),
            "jump" => {
                let row = argument.as_u64().expect("jump: a row");
                on_table(cx, &table, |table, cx| table.jump_to(row, cx));
            }
            "fraction" => {
                let fraction = argument.as_f64().expect("fraction");
                on_table(cx, &table, |table, cx| {
                    table.scroll_to_fraction(fraction, cx)
                });
            }
            // The thumb dragged (or a track pressed) to `fraction`: the
            // drag's own path from there (`drag_to` maps the pointer to a
            // fraction first).
            "drag" => {
                let fraction = argument.as_f64().expect("drag: a fraction");
                on_table(cx, &table, |table, cx| {
                    table.drag.get_or_insert(Drag::Vertical { grab: 0.0 });
                    table.scroll_to_fraction(fraction, cx);
                });
            }
            "release" => on_table(cx, &table, |table, cx| table.end_drag(cx)),
            // The table sorted by a column and direction, or `null`.
            #[cfg(feature = "sort")]
            "sort" => {
                let sort = (!argument.is_null()).then(|| {
                    let column = argument["column"].as_u64().expect("sort: a column") as usize;
                    crate::Sort::new(column, direction_of(&argument["direction"]))
                });
                on_table(cx, &table, |table, cx| {
                    table
                        .set_sort(Vec::from_iter(sort), cx)
                        .expect("the scenario's sort");
                });
            }
            // Every row index means another row: the source swapped for one
            // of `rows` rows, and `replace_rows` called, in one update (with
            // `paging`, `replace_rows_with`).
            "replace" => {
                let rows = argument["rows"].as_u64().expect("replace: rows");
                let at = match &argument["at"] {
                    Value::String(at) if at == "top" => ViewAt::Top,
                    Value::String(at) if at == "end" => ViewAt::End,
                    at => ViewAt::Row(at.as_u64().expect("replace: at a row, top, or end")),
                };
                reads.borrow_mut().rows = rows;
                // With `paging`, its fields over the paging in effect
                // (`replace_rows_with`); the source reads at its page size.
                match argument.get("paging") {
                    Some(fields) => on_table(cx, &table, |table, cx| {
                        let paging = paging_with(table.paging(), fields);
                        table.delegate.page_rows = paging.page_rows;
                        table.replace_rows_with(rows, at, paging, cx);
                    }),
                    None => on_table(cx, &table, |table, cx| table.replace_rows(rows, at, cx)),
                }
            }
            // The source now holds that many rows.
            "rows" => {
                let rows = argument.as_u64().expect("rows: a count");
                reads.borrow_mut().rows = rows;
                on_table(cx, &table, |table, cx| table.set_rows(rows, cx));
            }
            #[cfg(feature = "live")]
            "invalidate" => {
                let rows: Vec<u64> = argument
                    .as_array()
                    .expect("invalidate: [start, end]")
                    .iter()
                    .map(|row| row.as_u64().expect("a row"))
                    .collect();
                let [start, end] = rows[..] else {
                    panic!("{name}: invalidate takes [start, end]");
                };
                on_table(cx, &table, |table, cx| {
                    table.invalidate_rows(start..end, cx);
                });
            }
            "wait" => {
                let ms = argument.as_u64().expect("wait: ms");
                cx.executor().advance_clock(Duration::from_millis(ms));
            }
            "answer" | "fail" => {
                let pages: Option<Vec<u64>> = argument.as_array().map(|pages| {
                    pages
                        .iter()
                        .map(|page| page.as_u64().expect("a page"))
                        .collect()
                });
                let fail = action == "fail";
                match pages {
                    Some(pages) => {
                        for page in pages {
                            if !answer(&reads, Some(page), fail, page_bytes) {
                                return Err(format!(
                                    "{name}, step {index}: no read of page {page} is open"
                                ));
                            }
                            cx.run_until_parked();
                        }
                    }
                    // "all": until no read is open, the reads it starts too.
                    None => {
                        while answer(&reads, None, fail, page_bytes) {
                            cx.run_until_parked();
                        }
                    }
                }
            }
            other => panic!("{name}: unknown step {other:?}"),
        }
        cx.run_until_parked();

        let expected: Vec<String> = step["expect"]
            .as_array()
            .expect("a step's expect")
            .iter()
            .map(|event| event.as_str().expect("an event").to_string())
            .collect();
        let actual = normalized(std::mem::take(&mut reads.borrow_mut().log));
        if actual != expected {
            return Err(format!(
                "{name}, step {index} ({action} {argument}): expected {expected:?}, got {actual:?}"
            ));
        }
        // The view's bottom (the end of the rows in view), and following.
        let view = table.as_ref().map(|table| {
            table.read_with(cx, |table, _| {
                #[cfg(feature = "follow")]
                let following = Some(table.is_following());
                #[cfg(not(feature = "follow"))]
                let following = None::<bool>;
                (table.scroll.visible().end, following)
            })
        });
        if let Some(bottom) = step.get("bottom") {
            let bottom = bottom.as_u64().expect("bottom: a row");
            let actual = view.expect("the table is open").0;
            if actual != bottom {
                return Err(format!(
                    "{name}, step {index} ({action} {argument}): the bottom at {actual}, not {bottom}"
                ));
            }
        }
        if let Some(following) = step.get("following") {
            let following = following.as_bool().expect("following: a bool");
            let actual = view.and_then(|(_, following)| following);
            if actual != Some(following) {
                return Err(format!(
                    "{name}, step {index} ({action} {argument}): following {actual:?}, not {following}"
                ));
            }
        }
    }
    Ok(())
}

/// Runs `update` on the open table.
fn on_table(
    cx: &mut TestAppContext,
    table: &Option<Entity<TallTableState<Script>>>,
    update: impl FnOnce(&mut TallTableState<Script>, &mut Context<TallTableState<Script>>),
) {
    let table = table.as_ref().expect("the table is open");
    table.update(cx, update);
}

/// Answers the oldest open read (of `page`, if given): a cancelled read
/// answers `Cancelled`, the rest with a page or a failure. Returns whether
/// there was one.
fn answer(reads: &Rc<RefCell<Reads>>, page: Option<u64>, fail: bool, bytes: usize) -> bool {
    let mut reads = reads.borrow_mut();
    let Some(index) = reads
        .open
        .iter()
        .position(|read| page.is_none_or(|page| read.page == page))
    else {
        return false;
    };
    let read = reads.open.remove(index);
    let result = if read.cancelled {
        Err(PageError::Cancelled)
    } else if fail {
        Err(PageError::Failed {
            message: "the fixture failed it".into(),
            read_failure: false,
        })
    } else {
        Ok(Blank {
            bytes,
            request: read.request,
        })
    };
    let _ = read.answer.send(result);
    true
}

/// Cancels from one decision are a set (the table finds them in a hash
/// map): each run of them is put in page order, as the fixture writes it.
fn normalized(mut log: Vec<String>) -> Vec<String> {
    let page = |event: &String| event[7..].parse::<u64>().unwrap_or(u64::MAX);
    let mut start = 0;
    while start < log.len() {
        let end = (start..log.len())
            .find(|&index| !log[index].starts_with("cancel "))
            .unwrap_or(log.len());
        log[start..end].sort_by_key(page);
        start = end + 1;
    }
    log
}

fn paging_fixture() -> (Paging, Value) {
    let fixture: Value = serde_json::from_str(PAGING).expect("paging.json");
    // Every field, so a TS side reading it misses none.
    for key in PAGING_FIELDS {
        assert!(
            fixture["paging"][key].is_u64(),
            "paging.json's paging has no {key}"
        );
    }
    let paging = paging_with(Paging::default(), &fixture["paging"]);
    (paging, fixture)
}

#[gpui_kit::test]
fn paging_scenarios(cx: &mut TestAppContext) {
    let (paging, fixture) = paging_fixture();
    // The fixture pins the defaults: a change to them must change it too.
    assert_eq!(
        paging,
        Paging::default(),
        "paging.json's paging is the table's default"
    );
    let failures: Vec<String> = fixture["scenarios"]
        .as_array()
        .expect("scenarios")
        .iter()
        .filter(|scenario| applies(scenario))
        .filter_map(|scenario| run_scenario(cx, paging, None, scenario).err())
        .collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

#[gpui_kit::test]
fn paging_controls_fail(cx: &mut TestAppContext) {
    let (paging, fixture) = paging_fixture();
    let scenarios: Vec<&Value> = fixture["scenarios"]
        .as_array()
        .expect("scenarios")
        .iter()
        .filter(|scenario| applies(scenario))
        .collect();
    for control in fixture["controls"].as_array().expect("controls") {
        // A paging field changed, or a way of keeping pages (`cache`), of
        // replacing the rows (`replace`), of re-reading (`live`), of
        // following (`follow`), or of sorting (`sort`).
        let wrong = match (
            control["cache"].as_str(),
            control["live"].as_str(),
            control["follow"].as_str(),
            control["sort"].as_str(),
        ) {
            _ if control["replace"].is_string() => Some(Wrong::Replace(
                control["replace"].as_str().unwrap_or_default(),
            )),
            (Some(name), _, _, _) => Some(Wrong::Cache(name)),
            (_, Some(_), _, _) if !cfg!(feature = "live") => continue,
            (_, _, Some(_), _) if !cfg!(feature = "follow") => continue,
            (_, _, _, Some(_)) if !cfg!(feature = "sort") => continue,
            (_, Some(name), _, _) => Some(Wrong::Live(name)),
            (_, _, Some(name), _) => Some(Wrong::Follow(name)),
            (_, _, _, Some(name)) => Some(Wrong::Sort(name)),
            _ => None,
        };
        let changed = match wrong {
            Some(_) => paging,
            None => {
                let changed = paging_with(paging, &control["paging"]);
                assert_ne!(changed, paging, "a control changes the paging: {control}");
                changed
            }
        };
        let failed = scenarios
            .iter()
            .filter(|scenario| run_scenario(cx, changed, wrong, scenario).is_err())
            .count();
        assert!(
            failed > 0,
            "control {} passed every scenario",
            control["name"]
        );
    }
}

// --- cells ---

/// The fixture's cells whose text `shown` (the column, the value) or `exact`
/// (the value) doesn't give, at each column's pinned budget plus `skew`:
/// the top section's (with its `rounding`) and each scenario's
/// (`scenarios`, its own columns at its stop's budgets). A text column's
/// value is handed to the table as `text` makes it from the fixture's (the
/// source's decoding), and its exact text is the value's own.
fn cell_mismatches(skew: isize, exact: fn(f64) -> String, text: fn(&str) -> String) -> Vec<String> {
    let fixture: Value = serde_json::from_str(CELLS).expect("cells.json");
    let mut sections = vec![(
        "cells",
        &fixture,
        fixture["rounding"].as_array().expect("rounding").as_slice(),
    )];
    if let Some(scenarios) = fixture["scenarios"].as_object() {
        sections.extend(
            scenarios
                .iter()
                .map(|(name, section)| (name.as_str(), section, &[][..])),
        );
    }
    let mut mismatches = Vec::new();
    for (section_name, section, rounding) in sections {
        let budgets: Vec<(String, CellKind, usize)> = section["columns"]
            .as_array()
            .expect("columns")
            .iter()
            .map(|column| {
                let kind = match column["kind"].as_str() {
                    Some("float") => CellKind::Float,
                    Some("text") => CellKind::Text,
                    other => panic!("the fixture's columns are floats or text, not {other:?}"),
                };
                let budget = column["budget"].as_u64().expect("budget") as isize + skew;
                (
                    column["name"].as_str().expect("name").to_string(),
                    kind,
                    budget.max(1) as usize,
                )
            })
            .collect();
        let drawn = section["cells"].as_array().expect("cells");
        assert!(!drawn.is_empty(), "{section_name}: no cells");
        for cell in drawn.iter().chain(rounding) {
            let name = cell["column"].as_str().expect("column");
            let (kind, budget) = budgets
                .iter()
                .find(|(column, _, _)| column == name)
                .map(|(_, kind, budget)| (*kind, *budget))
                .expect("the cell's column is listed");
            let column = LaidOutColumn {
                #[cfg(feature = "header-text")]
                header: gpui_kit::SharedString::default(),
                name: name.to_string().into(),
                x: 0.0,
                width: 0.0,
                kind,
                budget,
                #[cfg(feature = "format")]
                format: None,
                #[cfg(feature = "format")]
                date: None,
                #[cfg(feature = "reorder")]
                index: 0,
                #[cfg(feature = "hide")]
                hidden: false,
            };
            let (value, exact_text) = match (kind, cell["value"].as_str()) {
                (_, None) => (CellValue::Null, CellValue::Null.to_string()),
                (CellKind::Text, Some(value)) => {
                    let value = CellValue::Text(text(value).into());
                    let exact_text = value.to_string();
                    (value, exact_text)
                }
                (_, Some(value)) => {
                    let value: f64 = value.parse().expect("a value");
                    (CellValue::Float(value), exact(value))
                }
            };
            let shown = shown_text(&column, value);
            if exact_text != cell["exact"] || shown != cell["shown"] {
                mismatches.push(format!(
                    "{section_name}: {name} {}: exact {exact_text:?}, shown {shown:?}; the fixture's {} {}",
                    cell["value"], cell["exact"], cell["shown"]
                ));
            }
        }
    }
    mismatches
}

/// The table's exact text: a float's shortest round-trip text, as `Debug`
/// writes it ([`CellValue`]'s `Display`).
fn table_exact(value: f64) -> String {
    CellValue::Float(value).to_string()
}

/// A text value as the source hands it: the fixture's, unchanged.
fn as_read(text: &str) -> String {
    text.to_string()
}

/// The control's text: its UTF-8 read as Latin-1, as a source decoding the
/// wrong charset would hand it.
fn as_latin1(text: &str) -> String {
    text.bytes().map(char::from).collect()
}

#[test]
fn cell_text() {
    let mismatches = cell_mismatches(0, table_exact, as_read);
    assert!(mismatches.is_empty(), "{mismatches:#?}");
}

#[test]
fn cell_controls_fail() {
    // A float's `Display` writes what JS's `toString` writes for these
    // (`15` for 15.0), not the table's text.
    let display = cell_mismatches(0, |value| format!("{value}"), as_read);
    assert!(!display.is_empty(), "Display text passed the cell fixture");
    // Text decoded as Latin-1 isn't the file's (every scenario of text has
    // characters past ASCII).
    let latin1 = cell_mismatches(0, table_exact, as_latin1);
    assert!(!latin1.is_empty(), "Latin-1 text passed the cell fixture");
    // A character more or less of room rounds differently.
    for skew in [-1, 1] {
        assert!(
            !cell_mismatches(skew, table_exact, as_read).is_empty(),
            "a budget {skew:+} passed the cell fixture"
        );
    }
}
