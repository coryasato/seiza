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
//! - **Every sheet's views are the workbook's kept state's**
//!   (`super::keeping`, `crate::written::merge::Tab`), as they are written,
//!   never their rows, whether the switch is on or not: given to it as the
//!   sheet shown closes for another of its workbook
//!   ([`Workbench::leave_sheet`]), and made again once that sheet is read to
//!   its end ([`Workbench::sheet_ready`]), as a kept file's are. What comes
//!   back is what a kept view holds: no scroll, no selection, no view it
//!   came from. What's kept here of a sheet left is which view was in front
//!   and how it was read ([`Left`]). A new header row closes that sheet's
//!   views alone.
//! - **The ceiling of views is the workbook's:** every sheet's count
//!   ([`Workbench::set_aside`]).
//! - **The log goes on** (`crate::log::Log::open_sheet`): an entry of
//!   another sheet is a record, and `undo` stops at the sheet's opening.

use gpui_kit::*;

use super::{About, Load, Notice, Workbench};
use crate::log::Origin;
use crate::opening::{ReadAs, What};
use crate::read::Corrections;

/// A step that asks for a sheet: its command line, its words, where it came
/// from, and when.
pub(super) type Step = (Option<String>, String, Origin, f64);

/// A sheet left in this tab, and the view that was in front, by its kept id.
struct Left {
    sheet: String,
    front: Option<String>,
}

/// What the page holds of the open workbook beside the sheet shown.
#[derive(Default)]
pub(super) struct Sheets {
    /// The sheets left, each once.
    left: Vec<Left>,
    /// The file shown is closing for another sheet of its own workbook: its
    /// log goes on.
    within: bool,
    /// A sheet asked while an export was written, held with its question.
    pub(super) held: Option<Asked>,
}

impl Sheets {
    /// Whether the file now closing gives way to another sheet of its own
    /// workbook.
    pub(super) fn within(&self) -> bool {
        self.within
    }

    fn of(&self, sheet: &str) -> Option<&Left> {
        self.left.iter().find(|left| left.sheet == sheet)
    }

    /// Whether `sheet` was open in this tab before.
    pub(super) fn been_to(&self, sheet: &str) -> bool {
        self.of(sheet).is_some()
    }
}

/// What an open of a sheet of the workbook shown carries under its number
/// (`super::opening::Run`).
pub(super) struct Asked {
    pub(super) sheet: String,
    pub(super) read: Corrections,
    /// The visitor asks for `read`'s header's row now: one that holds
    /// nothing is refused, and the sheet's views close, its columns new. One
    /// that only comes along (kept, a link's, as the sheet was left) is found
    /// again where it holds nothing.
    pub(super) anew: bool,
    pub(super) step: Option<Step>,
    /// The command it answers in the bar (`Workbench::asking`; 0: none).
    pub(super) ask: u32,
    /// The link whose view the sheet is opened for.
    pub(super) link: Option<super::linking::Linked>,
}

impl Workbench {
    /// How the open sheet was read; none where no workbook is open.
    pub(super) fn sheet_read(&self) -> Option<&crate::xlsx::Reading> {
        match &self.load {
            Load::Open {
                csv: Some(load), ..
            } => match &load.reading {
                super::LoadReading::Sheet { reading } => Some(reading),
                _ => None,
            },
            _ => None,
        }
    }

    /// The open sheet's name; none where no workbook is open.
    pub(super) fn open_sheet_name(&self) -> Option<&str> {
        self.sheet_read().map(|reading| &*reading.sheet)
    }

    /// The open workbook's sheets; none where no workbook is open.
    pub(super) fn book_sheets(&self) -> &[crate::xlsx::Sheet] {
        self.sheet_read().map_or(&[], |reading| &reading.sheets)
    }

    /// How many views the sheets not shown hold between them, "All rows"
    /// of each among them.
    pub(super) fn set_aside(&self) -> usize {
        let shown = self.open_sheet_name();
        let others = self.book_sheets().iter();
        others
            .filter(|sheet| Some(&*sheet.name) != shown)
            .map(|sheet| self.sheet_views(&sheet.name))
            .sum()
    }

    /// `read sheet`: `sheet` of the open workbook, by its own name for it,
    /// read as it was last, here or in another tab (`kept_reading`). Refused
    /// while DuckDB is down, as a step is.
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
        let asked = Asked {
            read: self.kept_reading(&sheet).unwrap_or_default(),
            sheet,
            anew: false,
            step: Some(step),
            ask: self.asking,
            link: None,
        };
        self.open_sheet(asked, cx);
    }

    /// Asks the open's machine for a sheet of the workbook shown, as `asked`
    /// says: its handle is the one the recovery keeps.
    pub(super) fn open_sheet(&mut self, asked: Asked, cx: &mut Context<Self>) {
        let Some((kept, file)) = self.recovering.kept_file() else {
            return;
        };
        let from = match (&asked.step, &asked.link) {
            (Some(step), _) => step.2,
            (None, Some(_)) => Origin::Link,
            (None, None) => Origin::Tycho,
        };
        let what = What {
            read: ReadAs::Sheet(asked.sheet.clone(), asked.read.clone()),
            from,
            ..kept
        };
        let (open, effects) = self.opening.sheet(what, seiza::marks::now());
        self.sheet_asked(open, file, asked);
        self.carry_opening(effects, cx);
    }

    /// The file shown closes for another open; `within`, for another sheet
    /// of its own workbook, so its views are written down first. With no
    /// sheet shown (a switch held for the engine begins again) what was
    /// written down as it closed stands.
    pub(super) fn leave_sheet(&mut self, within: bool) {
        self.sheets.within = within;
        let Some(sheet) = self.open_sheet_name().filter(|_| within) else {
            return;
        };
        let sheet = sheet.to_owned();
        // Left again before its views were made: the one that was in front
        // is still the one to show.
        let front = match self.kept_sheet_left() {
            Some(front) => Some(front),
            None => self.sheets.of(&sheet).and_then(|left| left.front.clone()),
        };
        self.sheets.left.retain(|left| left.sheet != sheet);
        self.sheets.left.push(Left { sheet, front });
    }

    /// The file shown has closed: whatever closes next is no sheet's
    /// giving way to another.
    pub(super) fn sheet_left(&mut self) {
        self.sheets.within = false;
    }

    /// A file is shown that no sheet's name asked for: nothing of a workbook
    /// before it stays.
    pub(super) fn sheets_forgotten(&mut self) {
        self.sheets = Sheets::default();
    }

    /// A sheet of the workbook was just shown, asked for by `asked`: the
    /// views it was left with, or what's kept of it, wait for its rows; read
    /// with a header's row the visitor just asked for, its columns are new,
    /// and its views close.
    pub(super) fn sheet_shown(&mut self, asked: &Asked) {
        self.sheets.within = false;
        if asked.anew {
            self.sheets.left.retain(|left| left.sheet != asked.sheet);
        }
        let front = self.sheets.of(&asked.sheet);
        let front = front.and_then(|left| left.front.clone());
        self.kept_sheet_shown(front.as_deref(), asked.anew);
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
            // The sheet shown has the list's, once its views are made.
            let held = if open && !self.sheet_unmade() {
                views.list().len()
            } else {
                self.sheet_views(&sheet.name)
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
