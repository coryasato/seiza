//! The open workbook's sheets in the workbench (`docs/DECISIONS.md`, "Scope",
//! 2026-12-30, "Another sheet is chosen beside the file's name…" and "Each
//! sheet remembers its views…"): one sheet is open at a time, and what the
//! page holds of the others is here.
//!
//! - **A sheet is asked of the open's machine** ([`Workbench::open_sheet`],
//!   `crate::opening::Machine::sheet`): another one, or the one shown under
//!   another header's row. It is a choice beside the sheet shown until its
//!   start is read, so one that can't be read leaves what is shown as it was.
//!   Nothing here decides that.
//! - **A sheet left keeps its views as they are written**
//!   ([`Sheets::left`], each a `crate::written::Written`), never its rows:
//!   set aside as the sheet shown closes for another of its workbook
//!   ([`Workbench::leave_sheet`]), and made again once that sheet is read to
//!   its end ([`Workbench::sheet_ready`]), as a kept file's are. What comes
//!   back is what a kept view holds: no scroll, no selection, no view it
//!   came from. Its corrections ride with it. A new header row closes that
//!   sheet's views alone: what was set aside of it is dropped.
//! - **The ceiling of views is the workbook's:** every sheet's count
//!   ([`Sheets::set_aside`]).
//! - **The log goes on** (`crate::log::Log::open_sheet`): an entry of
//!   another sheet is a record, and `undo` stops at the sheet's opening.

use gpui_kit::*;

use super::{About, Load, Notice, Workbench};
use crate::log::Origin;
use crate::opening::{ReadAs, What};
use crate::read::Corrections;
use crate::views::ALL_ROWS;
use crate::written::Written;
use crate::written::entry::{ALL_ROWS_ID, Entry};

/// A step that asks for a sheet: its command line, its words, where it came
/// from, and when.
pub(super) type Step = (Option<String>, String, Origin, f64);

/// A sheet set aside: its views as written, the one in front by its name,
/// and how the visitor reads it.
pub(super) struct Left {
    sheet: String,
    views: Entry,
    front: Option<String>,
    read: Corrections,
}

/// What the page holds of the open workbook beside the sheet shown.
#[derive(Default)]
pub(super) struct Sheets {
    /// The sheets left, each once.
    left: Vec<Left>,
    /// The sheet shown as it closes for another sheet of its workbook.
    leaving: Option<Left>,
    /// The file shown is closing for another sheet of its own workbook: its
    /// log goes on.
    within: bool,
    /// The views of the sheet now shown, to make once it's read to its end.
    coming: Option<Left>,
    /// The step of a sheet asked while an export was written, held with its
    /// question, and the command it answers.
    pub(super) held: Option<(Option<Step>, u32)>,
}

impl Sheets {
    /// Whether the file now closing gives way to another sheet of its own
    /// workbook.
    pub(super) fn within(&self) -> bool {
        self.within
    }

    /// How many views the sheets not shown hold between them, "All rows"
    /// of each among them.
    pub(super) fn set_aside(&self) -> usize {
        self.left.iter().map(|left| left.views.views.len()).sum()
    }

    /// How many views the sheet `sheet` was left with; none for one never
    /// opened, or the one shown.
    pub(super) fn views_of(&self, sheet: &str) -> Option<usize> {
        let left = self.left.iter().find(|left| left.sheet == sheet)?;
        Some(left.views.views.len())
    }

    /// How the visitor read `sheet` when it was left.
    fn read_of(&self, sheet: &str) -> Corrections {
        let left = self.left.iter().find(|left| left.sheet == sheet);
        left.map(|left| left.read.clone()).unwrap_or_default()
    }
}

/// What an open of a sheet of the workbook shown carries under its number
/// (`super::opening::Run`).
pub(super) struct Asked {
    pub(super) sheet: String,
    pub(super) read: Corrections,
    pub(super) step: Option<Step>,
    /// The command it answers in the bar (`Workbench::asking`; 0: none).
    pub(super) ask: u32,
}

impl Workbench {
    /// The open sheet's name; none where no workbook is open.
    pub(super) fn open_sheet_name(&self) -> Option<&str> {
        match &self.load {
            Load::Open {
                csv: Some(load), ..
            } => match &load.reading {
                super::LoadReading::Sheet { reading } => Some(&reading.sheet),
                _ => None,
            },
            _ => None,
        }
    }

    /// `read sheet`: `sheet` of the open workbook, by its own name for it,
    /// read as it was when it was left. Refused while DuckDB is down, as a
    /// step is.
    pub(super) fn switch_sheet(&mut self, sheet: String, step: Step, cx: &mut Context<Self>) {
        use crate::recovery::State;

        if !matches!(
            self.recovering.state(),
            State::Running | State::Rereading(_)
        ) || cx.global::<seiza_duckdb::Engine>().is_down()
        {
            let refused = self.recovering.refused_words().to_owned();
            return self.say("refused", refused, Vec::new(), false, cx);
        }
        let said = format!("Opening the sheet {}…", crate::command::said(&sheet));
        self.say("done", said, Vec::new(), false, cx);
        let read = self.sheets.read_of(&sheet);
        self.open_sheet(sheet, read, Some(step), self.asking, cx);
    }

    /// Asks the open's machine for `sheet` of the workbook shown, read as
    /// `read` says: its handle is the one the recovery keeps.
    pub(super) fn open_sheet(
        &mut self,
        sheet: String,
        read: Corrections,
        step: Option<Step>,
        ask: u32,
        cx: &mut Context<Self>,
    ) {
        let Some((kept, file)) = self.recovering.kept_file() else {
            return;
        };
        let from = step.as_ref().map_or(Origin::Tycho, |step| step.2);
        let what = What {
            read: ReadAs::Sheet(sheet.clone(), read.clone()),
            from,
            ..kept
        };
        let (open, effects) = self.opening.sheet(what, seiza::marks::now());
        let asked = Asked {
            sheet,
            read,
            step,
            ask,
        };
        self.sheet_asked(open, file, asked);
        self.carry_opening(effects, cx);
    }

    /// The file shown closes for another open; `within`, for another sheet
    /// of its own workbook, so its views are written down to be set aside.
    /// With no sheet shown (a switch held for the engine begins again) what
    /// was written down as it closed stands.
    pub(super) fn leave_sheet(&mut self, within: bool) {
        self.sheets.within = within;
        if !within {
            self.sheets.leaving = None;
            return;
        }
        let Some(sheet) = self.open_sheet_name().map(str::to_owned) else {
            return;
        };
        // Left again before it was read to its end: the views it was set
        // aside with aren't made yet, and none can be while it loads.
        let unmade = self.sheets.coming.take();
        if let Some(unmade) = unmade.filter(|unmade| unmade.sheet == sheet) {
            self.sheets.leaving = Some(unmade);
            return;
        }
        self.sheets.leaving = None;
        let Some(views) = self.views() else {
            return;
        };
        let mut entry = Entry::new(crate::view::SourceKind::Xlsx, &sheet, 0);
        let mut read = Corrections::default();
        for view in views.list() {
            let Some((_, controller)) = self.view_parts(view.id) else {
                continue;
            };
            let id = if view.id == ALL_ROWS {
                read = controller.source().read.clone().unwrap_or_default();
                ALL_ROWS_ID.to_owned()
            } else {
                format!("s{}", view.id)
            };
            entry
                .views
                .push(Written::kept(controller, &view.name, &id, 0));
        }
        let front = (views.current() != ALL_ROWS).then(|| views.shown().name.text());
        self.sheets.leaving = Some(Left {
            sheet,
            views: entry,
            front,
            read,
        });
    }

    /// The file shown has closed: whatever closes next is no sheet's
    /// giving way to another.
    pub(super) fn sheet_left(&mut self) {
        self.sheets.within = false;
    }

    /// A sheet of the workbook was just shown, asked for by `asked`; or,
    /// with none, another file was: nothing of a workbook before it stays.
    /// The sheet that closed for it is set aside, unless it is the same one
    /// read anew, whose views close; and what was set aside of the one shown
    /// waits for its rows.
    pub(super) fn sheet_shown(&mut self, asked: Option<&Asked>) {
        let Some(asked) = asked else {
            self.sheets = Sheets::default();
            return;
        };
        self.sheets.within = false;
        self.sheets.coming = None;
        if let Some(leaving) = self.sheets.leaving.take()
            && leaving.sheet != asked.sheet
        {
            self.sheets.left.retain(|left| left.sheet != leaving.sheet);
            self.sheets.left.push(leaving);
        }
        let at = self
            .sheets
            .left
            .iter()
            .position(|left| left.sheet == asked.sheet);
        if let Some(at) = at {
            let left = self.sheets.left.remove(at);
            // Read with another header's row since: its columns are new.
            if left.read.header == asked.read.header {
                self.sheets.coming = Some(left);
            }
        }
    }

    /// The sheet shown is read to its end: the views it was left with are
    /// made again, the one in front shown.
    pub(super) fn sheet_ready(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(coming) = self.sheets.coming.take() else {
            return;
        };
        if self.open_sheet_name() != Some(&*coming.sheet) {
            return;
        }
        self.bring_back(&coming.views, false, window, cx);
        let front = coming.front.and_then(|name| {
            let views = self.views()?;
            let named = views.list().iter().find(|view| view.name.text() == name)?;
            Some(named.id)
        });
        if let Some(front) = front {
            self.switch_view(front, window, cx);
        }
        self.publish_views();
        cx.notify();
    }

    /// What the opening of the sheet shown says of how it was read, in its
    /// entry's lines, as it is read now; and, with `notice`, the one thing
    /// its notice says ([`crate::xlsx::Reading::notice`]): `ended`, only a
    /// column of formulas saved with no result, since the rows passed over
    /// were said as it opened.
    pub(super) fn sheet_says(&mut self, notice: bool, ended: bool) {
        use crate::xlsx::Noticed;

        let Load::Open {
            csv: Some(load), ..
        } = &self.load
        else {
            return;
        };
        let super::LoadReading::Sheet { reading } = &load.reading else {
            return;
        };
        let (said, noticed) = (reading.said(), reading.notice());
        self.log.opening_says(said);
        // Each once: the rows above the header as it opens, and what its
        // whole came to as it ends, which a small sheet knows as it opens.
        let notice = match noticed.filter(|_| notice) {
            Some(Noticed::Unsaved(text)) if ended => Notice::new(text.into(), false, About::File),
            Some(Noticed::Above(text)) if !ended => Notice::new(text.into(), false, About::Header),
            _ => return,
        };
        self.opening_notice(notice);
    }

    /// The sheets of the open workbook as the control beside the file's name
    /// lists them (Excel 7): none for a workbook of one sheet with cells.
    pub(super) fn sheet_view(&self) -> Option<crate::frame::SheetView> {
        use crate::frame::{SheetItem, SheetView};

        let Load::Open {
            csv: Some(load),
            views,
            ..
        } = &self.load
        else {
            return None;
        };
        let super::LoadReading::Sheet { reading } = &load.reading else {
            return None;
        };
        let read = reading.sheets.iter().filter(|sheet| sheet.cells).count();
        if read < 2 {
            return None;
        }
        let counted = |views: usize| match views {
            0 | 1 => String::new(),
            views => format!("{views} views"),
        };
        let place = reading
            .sheets
            .iter()
            .filter(|sheet| sheet.cells)
            .position(|sheet| sheet.name == reading.sheet);
        let sheets = reading.sheets.iter().map(|sheet| {
            let open = sheet.name == reading.sheet;
            let held = if open {
                views.list().len()
            } else {
                self.sheets.views_of(&sheet.name).unwrap_or(0)
            };
            let note = match (sheet.chart, sheet.cells, sheet.hidden) {
                (true, ..) => "a chart".to_owned(),
                (_, false, _) => "no cells".to_owned(),
                (_, _, true) => match counted(held) {
                    views if views.is_empty() => "hidden in the workbook".to_owned(),
                    views => format!("hidden in the workbook · {views}"),
                },
                _ => counted(held),
            };
            SheetItem {
                name: sheet.name.clone(),
                note,
                open,
                pressable: sheet.cells && !sheet.chart,
                command: crate::command::read_line(&[crate::command::ReadChange::Sheet(
                    sheet.name.clone(),
                )
                .written_as("")]),
            }
        });
        Some(SheetView {
            name: reading.sheet.clone(),
            place: place.map_or_else(String::new, |at| format!("{} of {read}", at + 1)),
            sheets: sheets.collect(),
            foot: "One sheet is open at a time. Each keeps its views while the workbook is open."
                .into(),
        })
    }
}
