//! `format`'s date forms: the cells drawn as written in a frame, counted a
//! column, for the layout probe (`ColumnProbe::as_written`), and
//! [`TallTableEvent::DatesAsWritten`] told once a column per form set
//! (`set_columns` sets them again), at the first frame that draws one: a
//! scroll through a column of mostly good dates would otherwise send one a
//! frame (`docs/DECISIONS.md`, "Features", 2026-12-01).

use gpui_kit::Context;

use super::{TallTableEvent, TallTableState};
use crate::delegate::TallTableDelegate;

/// The counts and what's been told, by column index.
#[derive(Debug, Default)]
pub(crate) struct DateState {
    /// The last frame's cells drawn as written, a column.
    pub(crate) drawn: Vec<usize>,
    /// The counts the last layout probe carried.
    published: Vec<usize>,
    /// Whether a column's `DatesAsWritten` was emitted since its form was
    /// set.
    told: Vec<bool>,
}

impl<D: TallTableDelegate> TallTableState<D> {
    /// A frame drew `as_written` cells as written in each column (by
    /// index): kept for the probe, and each column's first told. Emitted
    /// in render, as every event that marks a frame is.
    pub(super) fn note_as_written(&mut self, as_written: Vec<usize>, cx: &mut Context<Self>) {
        let state = &mut self.date_state;
        state.told.resize(as_written.len(), false);
        for (column, (&count, told)) in as_written.iter().zip(&mut state.told).enumerate() {
            if count > 0 && !*told {
                *told = true;
                cx.emit(TallTableEvent::DatesAsWritten { column });
            }
        }
        state.drawn = as_written;
    }

    /// The forms set again (`set_columns`): each column told again at its
    /// next cell drawn as written.
    pub(super) fn reset_as_written(&mut self) {
        self.date_state.told.clear();
    }

    /// Whether the counts changed since the layout probe last carried
    /// them; taken as published.
    pub(super) fn republish_as_written(&mut self) -> bool {
        let state = &mut self.date_state;
        if state.published == state.drawn {
            return false;
        }
        state.published.clone_from(&state.drawn);
        true
    }
}
