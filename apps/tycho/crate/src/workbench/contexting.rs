//! The context's press (Share's two items, the sentence's answer): the
//! workbench's side of `crate::instructions::context`. It gathers what is
//! held at the press (the view in front, the file's columns and rows, what
//! the footer and the profiles already read, and for the copy with sample
//! rows the rows the table holds) and sends nothing: no query in any state
//! of the file (`docs/DECISIONS.md`, "Scope", 2026-12-15, "The context is
//! one text, written at the press…").

use gpui_kit::*;
use seiza_tall_table::TallTablePage;

use super::{IngestState, Load, Workbench};
use crate::instructions::context::{self, Cells, Context, Facts, NAME_MOST, SAMPLE_ROWS};

/// What a press with no file open says.
const NO_FILE: &str = "No file is open.";

impl Workbench {
    /// The context of the view in front, plain or with sample rows
    /// (`cells`), its first line naming `instructions` (the page's origin
    /// and `crate::instructions::PATH`); or why not, with no file open. The
    /// file's columns are held as it lists them, and noted once the page
    /// says the clipboard took it (`Workbench::context_copied`): a column
    /// written as its number names them from then, and a refused copy
    /// notes nothing.
    pub(crate) fn context(
        &mut self,
        cells: bool,
        instructions: &str,
        cx: &App,
    ) -> Result<Context, String> {
        let written = self.write_context(cells, instructions, cx)?;
        self.note_context();
        Ok(written)
    }

    fn write_context(&self, cells: bool, instructions: &str, cx: &App) -> Result<Context, String> {
        let Load::Open {
            table, view, csv, ..
        } = &self.load
        else {
            return Err(NO_FILE.into());
        };
        let views = self.views().ok_or(NO_FILE)?;
        let file = self.file_view().ok_or(NO_FILE)?;
        let shown = views.shown();
        let of_file = view.of().is_none();
        let known = self.profiling.known(of_file);
        let machine = &shown.payload.machine;
        let making = self.tasks.making(views.current()).is_some();
        // Rows forgotten when DuckDB stopped, ones at rest until "Try again",
        // or a task that made none: the table's count isn't theirs.
        let gone = machine.unbuilt_down()
            || machine.rest().is_some()
            || machine.is_unmade()
            || shown.payload.failed.is_some();
        // The toolbar's count, or an unfiltered view's own rows; none while
        // they're counted or made, or gone.
        let view_rows = (!making && !gone && !machine.counting()).then(|| {
            self.shown_count(cx)
                .unwrap_or_else(|| table.read(cx).rows())
        });
        let facts = Facts {
            view,
            view_name: &shown.name.text(),
            name_of_values: shown.name.of_values(),
            view_rows,
            file: file.columns(),
            file_rows: file.rows(),
            loading: csv
                .as_ref()
                .is_some_and(|load| load.state == IngestState::Loading),
            known: &known,
            instructions,
        };
        if !cells {
            return Ok(context::write(&facts, None));
        }
        let common = self.profiling.common(of_file);
        // The first rows the table holds, where they're the view's: none
        // while its rows are made or built again (the rows on screen, if
        // any, are the last ones), or before a page is in (a CSV's first
        // chunk, a remote page held for its ask).
        let settled = machine.building_stage() == crate::rows::Stage::AtRest && !gone && !making;
        let table = table.read(cx);
        let rows = settled.then(|| {
            let source = table.delegate();
            let held: Vec<Vec<Option<String>>> = (0..table.rows().min(SAMPLE_ROWS as u64))
                .map_while(|row| {
                    let (page, at) = source.loaded(row)?;
                    Some(
                        (0..view.columns().len())
                            .map(|index| {
                                crate::row::text(
                                    TallTablePage::value(&*page, at, index),
                                    NAME_MOST + 1,
                                )
                                .0
                            })
                            .collect(),
                    )
                })
                .collect();
            held
        });
        // A view with rows and none held: no row was loaded yet.
        let rows = rows.filter(|held| !held.is_empty() || facts.view_rows == Some(0));
        Ok(context::write(
            &facts,
            Some(&Cells {
                rows: rows.as_deref(),
                common: &common,
            }),
        ))
    }
}
