//! The probes' events, in a window of GPUI's test app, in every build: a
//! frame that changes nothing reports none of them again, and
//! `republish_probes` makes the next frame report each (`Probe`, `Layout`,
//! `Scrollbar`, and with `group-headers` `Groups`), unchanged: a host that
//! publishes several tables' probes to one place shows one again.

use std::borrow::Cow;
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::{App, TestAppContext, px, size};

use super::super::{TallTableEvent, TallTableState};
use crate::column::{ColumnKind, TallTableColumn};
use crate::delegate::{CellValue, PageLoad, TallTableDelegate, TallTablePage};

struct Rows(u64);

impl TallTablePage for Rows {
    fn value(&self, row: usize, column: usize) -> Option<CellValue<'_>> {
        let row = self.0 + row as u64;
        Some(CellValue::Text(Cow::Owned(format!("r{row}c{column}"))))
    }

    fn heap_bytes(&self) -> usize {
        1024
    }
}

/// Every read answered at once.
struct Memory;

impl TallTableDelegate for Memory {
    type Page = Rows;
    type Request = ();

    fn load_page(&mut self, rows: Range<u64>, _: &mut App) -> ((), PageLoad<Rows>) {
        ((), Box::pin(std::future::ready(Ok(Rows(rows.start)))))
    }

    fn cancel(&mut self, _: (), _: &mut App) {}
}

/// The probes' kinds among `events`, in order.
fn kinds(events: &mut Vec<TallTableEvent>) -> Vec<&'static str> {
    events
        .drain(..)
        .filter_map(|event| match event {
            TallTableEvent::Probe(_) => Some("probe"),
            TallTableEvent::Layout(_) => Some("layout"),
            TallTableEvent::Scrollbar { .. } => Some("scrollbar"),
            #[cfg(feature = "group-headers")]
            TallTableEvent::Groups(_) => Some("groups"),
            _ => None,
        })
        .collect()
}

/// Runs what can run, then draws a frame (twice: the body is measured in
/// the first).
fn draw(cx: &mut gpui_kit::VisualTestContext) {
    for _ in 0..2 {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }
}

#[gpui_kit::test]
fn republished_probes_are_reported_again_unchanged(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::component::init(cx);
        crate::init(cx);
    });
    let columns = (0..4)
        .map(|index| TallTableColumn::new(format!("c{index}"), ColumnKind::Text))
        .collect::<Vec<_>>();
    let (table, cx) = cx.add_window_view(move |_, cx| {
        TallTableState::new(Memory, columns, 10_000, Default::default(), cx).probe_frames(true)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    let events: Rc<RefCell<Vec<TallTableEvent>>> = Rc::default();
    let _subscription = cx.update(|_, cx| {
        let events = events.clone();
        cx.subscribe(&table, move |_, event: &TallTableEvent, _| {
            events.borrow_mut().push(event.clone());
        })
    });
    draw(cx);
    // The first frames reported each, before the subscription.
    let published = table.read_with(cx, |table, _| {
        (
            table.published_probe.is_some(),
            table.published_layout.is_some(),
            table.published_scrollbar.is_some(),
        )
    });
    assert_eq!(published, (true, true, true));
    events.borrow_mut().clear();
    // Nothing changed: nothing reported again.
    draw(cx);
    assert_eq!(kinds(&mut events.borrow_mut()), Vec::<&str>::new());
    table.update(cx, |table, cx| table.republish_probes(cx));
    draw(cx);
    let mut again = kinds(&mut events.borrow_mut());
    again.sort_unstable();
    #[cfg(not(feature = "group-headers"))]
    let expected = vec!["layout", "probe", "scrollbar"];
    #[cfg(feature = "group-headers")]
    let expected = vec!["groups", "layout", "probe", "scrollbar"];
    assert_eq!(again, expected, "each reported once");
    // And once only.
    draw(cx);
    assert_eq!(kinds(&mut events.borrow_mut()), Vec::<&str>::new());
}
