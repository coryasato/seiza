//! What is kept of a view that lost rows to a failure, as one pure record
//! (`docs/DECISIONS.md`, "Scope", 2026-12-26): a sort or a filter that
//! couldn't be built leaves the view drawn without it, and what is kept
//! keeps it until the visitor changes the view.
//!
//! Two facts a view: the kept version it was given and whose rows it still
//! waits for ([`LostRows::comes`]), and, once rows are lost, the view as
//! it's drawn since with the view as it stays kept ([`LostRows::lose`]).
//! Every state the workbench gives its tab goes through
//! [`LostRows::given`]: the view as it's drawn since the loss is given as
//! it stays kept, however often it comes back to that. So a retry that
//! fails too, or is stopped, or taken back by `undo`, loses nothing.
//!
//! The loss is forgotten as a change takes effect: other rows land
//! ([`LostRows::landed`]), a step asks for the rows drawn since, over
//! others being built ([`LostRows::stepped`]), another version is given,
//! or the view, its rows at rest, is written otherwise (a column hidden,
//! a new name, a correction to how its file is read).

use super::{Written, merge::same};
use crate::filter::Filter;
use crate::rows::{EntryId, Lost, Rows};
use crate::views::ViewId;

#[derive(Debug, Clone, PartialEq)]
struct Loss {
    /// The rows drawn since.
    rows: Rows,
    /// The view as it's drawn since, and as it stays kept.
    drawn: Written,
    whole: Written,
}

/// Each open view's, of one file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LostRows {
    /// Kept versions given to a view already open (All rows as it comes
    /// back, another tab's version), waiting for their rows: each one's
    /// entry in the log, and the rows it asks.
    coming: Vec<(ViewId, EntryId, Rows)>,
    views: Vec<(ViewId, Loss)>,
}

impl LostRows {
    /// Open view `view` was given a kept version, `entry` its start in the
    /// log, asking `rows`.
    pub fn comes(&mut self, view: ViewId, entry: EntryId, rows: &Rows) {
        self.forget(view);
        self.coming.retain(|(open, ..)| *open != view);
        self.coming.push((view, entry, rows.clone()));
    }

    /// An event of `view`'s was heard: a version given to it has come, or
    /// was left, once its rows wait on its entry no more (`waits`).
    pub fn heard(&mut self, view: ViewId, waits: impl Fn(EntryId) -> bool) {
        self.coming
            .retain(|(open, entry, _)| *open != view || waits(*entry));
    }

    /// The file was read again, and its columns can't write `dropped` now.
    pub fn reread(&mut self, view: ViewId, dropped: &[Filter]) {
        for (open, _, rows) in &mut self.coming {
            if *open == view {
                rows.filters.retain(|filter| !dropped.contains(filter));
            }
        }
    }

    /// The rows `view` is kept with, having `lost` some, `now` its rows.
    /// None where nothing kept was lost: the visitor's own going back that
    /// couldn't be had.
    pub fn kept_rows(&self, view: ViewId, lost: Lost, now: &Rows) -> Option<Rows> {
        match lost {
            Lost::Sort(sort) => Some(Rows {
                filters: now.filters.clone(),
                sort: Some(sort),
            }),
            Lost::Back(to) => self
                .coming
                .iter()
                .find(|(open, entry, _)| {
                    *open == view && to.is_none_or(|refused| refused == *entry)
                })
                .map(|(_, _, rows)| rows.clone()),
        }
    }

    /// `view` draws `rows` since it lost some, written `drawn`, and stays
    /// kept as `whole`.
    pub fn lose(&mut self, view: ViewId, rows: Rows, drawn: Written, whole: Written) {
        self.forget(view);
        self.views.push((view, Loss { rows, drawn, whole }));
    }

    /// The visitor's step on `view` asks for `rows`, where `asked` were:
    /// for those drawn since the loss, over others, is a change to them.
    pub fn stepped(&mut self, view: ViewId, asked: &Rows, rows: &Rows) {
        if asked != rows {
            self.views
                .retain(|(open, loss)| *open != view || loss.rows != *rows);
        }
    }

    /// `rows` landed on `view`'s table: others than those drawn since the
    /// loss are a change.
    pub fn landed(&mut self, view: ViewId, rows: &Rows) {
        self.views
            .retain(|(open, loss)| *open != view || loss.rows == *rows);
    }

    /// What is given to the tab of `view`, written `now`; `rests`, no rows
    /// of it are waited for.
    pub fn given(&mut self, view: ViewId, now: Written, rests: bool) -> Written {
        let Some((_, loss)) = self.views.iter().find(|(open, _)| *open == view) else {
            return now;
        };
        let under = |written: &Written| Written {
            id: now.id.clone(),
            ..written.clone()
        };
        if same(&under(&loss.drawn), &now) {
            return under(&loss.whole);
        }
        if rests {
            self.forget(view);
        }
        now
    }

    /// Nothing is kept: a view is given as it's drawn.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    fn forget(&mut self, view: ViewId) {
        self.views.retain(|(open, _)| *open != view);
    }
}

#[cfg(test)]
mod tests;
