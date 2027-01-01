//! The page's frame and the app between them: the top bar, the first
//! screen, and the status bar are DOM (`web/src/frame/`), and the canvas
//! holds the table alone (`docs/DECISIONS.md`, "Scope", 2026-11-20, "Only
//! the table is canvas"). The logic stays here: the workbench describes
//! what the frame shows as one [`FrameView`], published to the page each
//! time it changes, and the page's presses come back through the
//! `#[wasm_bindgen]` calls below.
//!
//! The command bar and the log are the page's to draw and the app's to
//! run: the page sends the bar's text (`command`, `complete`) and the log's
//! way back (`back_to`), and the frame's state carries the log and the
//! bar's last answer (`docs/DECISIONS.md`, "Scope", 2026-11-24, "The
//! thread's two proposed items are taken").
//!
//! The table's presses that open the page's menus and its Row tab reach the
//! page as one event each ([`Press`], through the sink's `press`), and the
//! Row tab reads its row's values with [`web::row`]. The page's menus act
//! through `command` (a click's line, as the bar's), and Fit through `fit`.

use serde::Serialize;

use crate::dataset::{FileSummary, format_count};
use crate::log::LogView;

/// What the frame shows, as the page reads it (`web/src/frame/state.ts`,
/// `FrameState`, spells the same fields; the fixture test holds the two
/// together, `tests::fixture`). Crossed as its JSON, every key camelCase.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameView {
    pub engine: EngineView,
    /// The file whose rows are shown; none on the first screen.
    pub file: Option<FileView>,
    /// What's opening: `file` (a drop or a pick), `sample`, or `url` (a
    /// file from a URL, which the visitor can cancel: `cancel_open`).
    pub busy: Option<&'static str>,
    /// The name of a file opening in another's place: the workbench stays
    /// around it, its rows' place under the haze (`tasks.tsx`), until its
    /// first rows are in or it's refused (the first screen, which says
    /// why). None for one opened from the first screen, and while the open
    /// waits on a press or the engine is down.
    pub coming: Option<String>,
    /// The strict page's ask before it reads from another site, or a
    /// link's one press on the page in its remote state.
    pub ask: Option<AskView>,
    /// The first screen's box while an open waits on its footer's ask
    /// (URL 20); its presses are `footer_answer`'s.
    pub footer: Option<FooterAskView>,
    /// What a screen reader hears of a file from a URL: "Opening <name>
    /// from <host>" while it opens, its name and facts once it's open.
    pub opening: Option<String>,
    /// A file from a URL refused, as the first screen's alert draws it;
    /// `message` says it in one line too.
    pub refused: Option<RefusedView>,
    /// The workbench's one line: what's loading, a file refused, or why an
    /// open failed. None when there's nothing to say beyond the engine.
    pub message: Option<Line>,
    /// What was refused, or said of a step, while a file is open: the
    /// notice over the table's foot.
    pub notice: Option<NoticeView>,
    /// The perf panel is open: it draws on the canvas, under the first
    /// screen's ghost of a table, which steps aside for it.
    pub panel: bool,
    /// The open file's log (`crate::log`); empty with none open.
    pub log: LogView,
    /// The command bar's last answer.
    pub answer: Option<Answer>,
    /// The table's active cell (its selection's anchor), which the Row
    /// tab shows the row of; none with nothing selected, or a range of
    /// columns (it picks no row).
    pub active: Option<ActiveCell>,
    /// The name of the rows the table shows (`Workbench::rows_name`), which
    /// the Row tab reads its row again on: another view shown, or its rows
    /// replaced, at the same row number. None with no file open.
    pub rows: Option<String>,
    /// How many rows the table shows, which `active` counts its row in: the
    /// view's own under a filter or in a grouping, never the file's.
    pub row_count: u64,
    /// The open file's columns in the view's order, hidden ones included:
    /// the left panel's list. Empty with none open. Shared, so the frame's
    /// comparison every render is a pointer's while it's unchanged.
    pub columns: std::rc::Rc<[ColumnFacts]>,
    /// The toolbar's: the view's filters and sort, and the rows in view.
    pub tools: Tools,
    /// Find's bar: its term, its count, its step (`crate::find`).
    pub find: crate::find::FindFacts,
    /// The asked columns' profiles, as the left panel draws them
    /// (`crate::panel`).
    /// Shared, so the frame's comparison every render is a pointer's
    /// while they're unchanged.
    pub profiles: std::rc::Rc<[crate::panel::PanelProfile]>,
    /// Each column's null share, by name, where it has nulls and the share
    /// is known of every row in view: "0.3% null".
    pub null_shares: std::rc::Rc<std::collections::BTreeMap<String, String>>,
    /// The open file's views, the list's order (`crate::views`); empty with
    /// none open.
    pub views: Vec<crate::views::ViewFacts>,
    /// What DuckDB holds: the views list's foot and the Engine tab
    /// (`crate::holds`). Shared, compared by pointer while it's unchanged.
    pub holds: std::rc::Rc<crate::holds::HoldsFacts>,
    /// The slow tasks, the running one first (`crate::task`).
    /// And the top bar's list's head: "1 running · 1 waiting, one at a
    /// time". Shared, compared by pointer while the queue is unchanged.
    /// Crossed as two fields, `tasks` and `tasksHead`.
    #[serde(flatten)]
    pub tasks: crate::task::Written,
    /// DuckDB stopped under the open file and isn't back: what the shown
    /// view's haze says (`crate::recovery::words`). None while it runs.
    pub recovery: Option<RecoveryView>,
    /// What a screen reader was last told of a read again: its start, then
    /// its end, `undo`'s read's too; the page says each new number once.
    pub read_news: Option<ReadNews>,
    /// The file closed as changed on disk, and the first screen offers it
    /// as it is now: `pick` (the file dialog: a held file whose bytes
    /// changed can't be read again in Chromium or WebKit) or `fetch` (a
    /// URL, fetched again).
    pub reopen: Option<&'static str>,
    /// The Engine tab's "Restart DuckDB" (`web/src/frame/state.ts`,
    /// `Restart`); none with no file open.
    pub restart: Option<RestartView>,
    /// The shown grouped view's totals row, a cell a column of its table
    /// by index (`crate::totals::written`), which the page draws under the
    /// canvas; none for a view of rows, or before its totals are in.
    pub totals: Option<std::rc::Rc<[crate::totals::Written]>>,
    /// A table row's height at the density in effect
    /// (`crate::table::Density`): the totals row's, kept from the moment a
    /// grouped view is shown, before its table reports where its columns
    /// are ([`Footing`]).
    pub row_height: f32,
    /// The shown view's selection readout, at the status bar's right end
    /// (`crate::summary::readout`): its count at once, its figures once
    /// read; none with nothing selected.
    pub readout: Option<crate::summary::readout::ReadoutView>,
    /// Share's export items and what an export's write asks and says
    /// (`crate::workbench::exporting`). Shared, compared by pointer while
    /// it's unchanged.
    pub export: std::rc::Rc<crate::export::ExportView>,
    /// A remote file's filtered page held for the press: the ask in the
    /// table's place (`crate::table::ask`); none while nothing is held.
    pub rows_ask: Option<RowsAskView>,
    /// The Engine tab's Connections section, every word the app's, and the
    /// first screen's foot once the page needs no network for a file from
    /// the device (`crate::trust`). Shared.
    pub trust: std::rc::Rc<crate::trust::TrustView>,
    /// The keep row under the views list (Views 6): its switch, size, and
    /// note (`crate::written::keep`); none with no file open.
    pub keep: Option<crate::written::keep::KeepView>,
    /// The first screen's list of kept files (Start 5).
    pub kept: crate::written::keep::ListView,
    /// The page's settings as stored, once read after the first frame,
    /// for the page to apply once; none before.
    pub settings: Option<crate::written::keep::SettingsView>,
    /// A view's link followed: the first screen's block while it waits
    /// for its file (or the view offered over the open one), or the line
    /// of one that can't be read (`crate::written::link`); none with no
    /// link. Gone once applied or dismissed, which is when the page takes
    /// the view out of its own address.
    pub link: Option<crate::written::link::LinkView>,
    /// Share's "Copy link": its line, or why the view in front has no
    /// link; none with no file open.
    pub copy_link: Option<crate::written::link::CopyLinkView>,
    /// What the kept views' live region was last told (the page's
    /// `KeptNews`, `docs/DECISIONS.md`, "Scope", 2026-12-19, "Views
    /// brought back…"): kept, forgotten, brought back, changed in another
    /// tab, opened from a link or refused, moved. The page says each new
    /// number once.
    pub kept_news: Option<ReadNews>,
}

/// The ask in the table's place (URL 16 to 19, 21, and 22): its words,
/// said once by the live region as it shows, and its presses
/// (`allow_rows`), each naming the ask and the figure on its button.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RowsAskView {
    /// The ledger's ask (`crate::consent::AskId`).
    pub ask: u64,
    pub line: String,
    /// "This screen (about 70 MB)"; none where a screen allows no less
    /// than the whole (URL 21): "Scroll freely" alone.
    pub screen: Option<String>,
    /// The bytes "This screen" and "Scroll freely" show.
    pub screen_bytes: u64,
    pub view_bytes: u64,
    pub view: String,
    /// Where the rows not read start, in px from the canvas's top: under
    /// the header, or under the rows on screen that were read. The table
    /// gives way to the ask from there.
    pub top: f32,
    /// Where the ask sits, in px from the canvas's top.
    pub at: f32,
}

/// Where the shown table's columns are, for the totals row the page draws
/// under it: from the table's layout probe, sent apart from the frame
/// (`web::footing`) as it changes, its sideways scroll alone each frame it
/// moves (`web::scrolled`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Footing {
    /// The cells' left edge, right of the row numbers, from the canvas's.
    pub left: f32,
    /// The cells area's width, less the vertical scrollbar.
    pub cells_width: f32,
    /// A cell's padding each side, and its text's size, at the density in
    /// effect (`crate::table::Density`): the page draws the row with them.
    pub pad: f32,
    pub text_size: f32,
    /// The shown columns that don't scroll, the first of `columns`.
    pub pinned: usize,
    /// Each shown column in drawn order.
    pub columns: Vec<FootingColumn>,
    /// Each character a format writes and its advance in the cells' font:
    /// what a float's fit measures (`crate::totals::Fit`), the page's no
    /// business.
    #[serde(skip)]
    pub advances: Vec<(char, f32)>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FootingColumn {
    /// Its index in the table's columns: the row's cell it draws.
    pub index: usize,
    /// Its left edge in the scrolled content, from the cells' left.
    pub x: f32,
    pub width: f32,
    /// The characters a float may take at the automatic digits.
    #[serde(skip)]
    pub budget: usize,
}

impl Footing {
    /// The table's `layout` at `density`, its hidden columns left out.
    pub fn of(layout: &seiza_tall_table::TallTableLayout, density: crate::table::Density) -> Self {
        Self {
            left: layout.left,
            cells_width: layout.cells_width,
            pad: density.cell_padding() / 2.0,
            text_size: density.text_px(),
            // The pin counts places, a hidden column's among them; the
            // page's columns are the shown ones.
            pinned: layout
                .columns
                .iter()
                .take(layout.pinned)
                .filter(|column| !column.hidden)
                .count(),
            columns: layout
                .columns
                .iter()
                .filter(|column| !column.hidden)
                .map(|column| FootingColumn {
                    index: column.index,
                    x: column.x,
                    width: column.width,
                    budget: column.budget,
                })
                .collect(),
            advances: layout.advances.clone(),
        }
    }
}

/// The Engine tab's "Restart DuckDB": what it asks, once in place, and
/// what it says while DuckDB starts again or a task goes unanswered.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RestartView {
    /// "Restart DuckDB? The sort by rating in All rows 3 starts over…".
    pub asks: String,
    /// DuckDB is starting again (or the file is read again): the button
    /// waits, saying so.
    pub starting: Option<&'static str>,
    /// The running task has had no answer for long: "The sort by rating
    /// has had no answer for 45 s…", over the button.
    pub unanswered: Option<String>,
}

/// What the shown view's haze says while DuckDB is down under the open
/// file (`web/src/frame/state.ts`, `Recovery`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RecoveryView {
    /// `starting` (it starts again by itself), `asked` (the visitor is
    /// asked: "Read it again", "Close the file"), or `reading` (a file
    /// slow to open is read again: "Close the file").
    pub state: &'static str,
    pub label: String,
    pub note: String,
    /// How far a file read again is, where it's known: the haze's bar.
    pub progress: Option<ProgressView>,
}

/// A bar and what's read: "457,000 of 1,204,566 rows".
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProgressView {
    /// 0 to 1.
    pub share: f32,
    pub read: String,
}

/// A view whose rows couldn't be built again, or whose build was stopped:
/// what it says where the task was, over "Try again".
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RestView {
    pub label: String,
    pub note: String,
}

/// What the toolbar shows of the view (`web/src/frame/state.ts`,
/// `Tools`): its filters and its sort, each with the commands a click
/// sends, and the rows in view.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tools {
    /// In the view's order.
    pub filters: Vec<FilterFacts>,
    pub sort: Option<SortFacts>,
    /// The rows in view while a filter is applied; none without one (the
    /// file's rows are all in view).
    pub shown: Option<u64>,
    /// A filter's index is being built: `filters` are the ones asked for,
    /// and `shown` still counts the rows of the ones before them.
    pub counting: bool,
    /// The rows on screen are of filters no longer asked (one removed, or
    /// all cleared) while the rows asked build, so no filter's chip
    /// waits: the Filter control carries the ring alone.
    pub rebuilding: bool,
    /// Why the file can't be sorted, if it can't: no arrow, and the
    /// editor says so.
    pub unsortable: Option<String>,
    /// A grouped view's own chips and words (Grouping 1, Duplicates 1).
    pub grouped: Option<Grouped>,
    /// The view's rows are the file's own, so `group` and `duplicates`
    /// read it: a column's menu offers them only then (a grouping's
    /// view, a pivot's, and "Show all rows"' refuse both).
    pub groupable: bool,
    /// The view's own rows or groups couldn't be made (its grouping,
    /// `duplicates`, or "Show all rows" refused at its admission, or failed
    /// in DuckDB): nothing to count, its error said in the views list.
    pub failed: bool,
    /// DuckDB is down and the view's rows aren't back: it takes no step,
    /// and its controls are disabled.
    pub waiting: bool,
    /// DuckDB is down and the rows on screen have no table: the count's
    /// place says they aren't rebuilt, never a count or "Counting rows…"
    /// (nothing counts while DuckDB is down).
    pub unbuilt: bool,
    /// The view opened with filters and has drawn no rows yet: the page
    /// draws placeholders in the table's place, and once its task is drawn,
    /// the task with its Stop (`crate::rows::Machine::rows_to_come`).
    pub to_come: bool,
    /// Its rows couldn't be built again: what it says, with "Try again".
    pub rest: Option<RestView>,
    /// Shown for the first time since DuckDB stopped, its rows being built
    /// again: what the haze says, over its task's Stop.
    pub rebuild: Option<RestView>,
}

/// A grouped view's part of the toolbar.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Grouped {
    /// Its keys, a period after its own, UTC after a zoned timestamp's:
    /// `launch_date by year · country`, `launch_time by hour, UTC`.
    pub keys: String,
    /// How many keys it has (a phone's chip says it).
    pub key_count: usize,
    /// Its values, the count first: `count · sum (mass_kg)`.
    pub values: String,
    /// A pivot's spread (`crate::group::Grouping::across_chip`): `orbit`,
    /// `vehicle · 24 of 402`, `launch_time by hour, UTC`; none for a
    /// grouping. The workbench's to say whole: a zoned column is the
    /// file's to tell.
    pub across: Option<String>,
    /// A pivot's cells are shaded by their size (the view's switch,
    /// `crate::view::Shade`); none for a grouping, and for a pivot whose
    /// values aren't read yet, which has no cells to shade.
    pub shade: Option<bool>,
    /// What it was made of: `from All rows, 1 filter` (the view while
    /// it's open, the filters it was made with); none with neither.
    pub from: Option<String>,
    /// Its groups, all of them; none counted while `reading`.
    pub groups: u64,
    /// Its table is still being made: no count of groups yet.
    pub reading: bool,
    /// "Show all rows", there while it has filters of its own (with none,
    /// its every group's rows are the rows it was made of).
    pub show_all: bool,
    /// The rows "Show all rows" opens, where they're known: under
    /// `duplicates`' own filter, every grouping's count of the rows of
    /// its groups over one row.
    pub behind: Option<u64>,
}

impl Grouped {
    /// `view`'s, a grouped view's: `from`, `reading`, and `behind` are the
    /// workbench's to fill.
    pub fn of(view: &crate::view::Controller) -> Option<Self> {
        let Some(crate::view::Of::Grouping(grouping)) = view.of() else {
            return None;
        };
        let keys = grouping
            .keys
            .iter()
            .zip(view.columns())
            .map(|(key, column)| match key.period {
                // A zoned timestamp's key is named so in its table.
                Some(period) if column.name == format!("{} ({period}, UTC)", key.column) => {
                    format!("{} by {period}, UTC", key.column)
                }
                Some(period) => format!("{} by {period}", key.column),
                None => key.column.clone(),
            })
            .collect::<Vec<_>>()
            .join(" · ");
        let values = std::iter::once("count".to_owned())
            .chain(
                grouping
                    .shown()
                    .into_iter()
                    .filter_map(|shown| match shown {
                        crate::group::Shown::Summary(summary) => Some(summary.drawn()),
                        _ => None,
                    }),
            )
            // A pivot's one value, where it isn't the count: its cells'.
            .chain(grouping.across.as_ref().and_then(|_| {
                grouping
                    .summaries
                    .iter()
                    .find(|summary| **summary != crate::group::Summary::Count)
                    .map(crate::group::Summary::drawn)
            }))
            .collect::<Vec<_>>()
            .join(" · ");
        Some(Self {
            keys,
            key_count: grouping.keys.len(),
            values,
            across: grouping.across_chip(&[]),
            // Once its values are read: the switch does nothing before
            // (`Workbench::set_shade`), so it isn't drawn until then.
            shade: view
                .spread_from()
                .map(|_| view.shade() == crate::view::Shade::Size),
            from: None,
            groups: view.rows(),
            reading: false,
            // Never in a pivot, whose condition would be its SQL again:
            // the plan refuses `rows all` there.
            show_all: grouping.across.is_none() && !view.filters().is_empty(),
            behind: None,
        })
    }

    /// What it was made of, in words: the view `from` names while it's
    /// open, and the `filters` it was made with.
    pub fn from_words(from: Option<&str>, filters: usize) -> Option<String> {
        let filters = match filters {
            0 => None,
            1 => Some("1 filter".to_owned()),
            n => Some(format!("{n} filters")),
        };
        match (from, filters) {
            (None, None) => None,
            (Some(from), None) => Some(format!("from {from}")),
            (None, Some(filters)) => Some(format!("from {filters}")),
            (Some(from), Some(filters)) => Some(format!("from {from}, {filters}")),
        }
    }
}

/// One filter of the view, as the toolbar's list reads it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FilterFacts {
    /// Its column's index in the file.
    pub column: usize,
    /// As the grammar spells it: `>=`.
    pub op: &'static str,
    /// In words, for the column's type (its period's, with one): `is at
    /// least`.
    pub words: &'static str,
    /// The period of the column it compares, if any: `year`.
    pub period: Option<&'static str>,
    /// Its values as a command writes them.
    pub values: Vec<String>,
    /// The command that adds it.
    pub line: String,
    /// The command that removes it alone: `clear filter <column>`, or
    /// with others on its column, an action that clears them and adds the
    /// others back (the grammar clears a column's filters together).
    pub remove: String,
    /// It's asked and its rows aren't in yet (its index, or its sort's
    /// copy of them, still builds): its chip carries the ring, and its
    /// row's × stops it alone (`stop_filter`), the rows on screen kept.
    pub waiting: bool,
}

/// The view's sort, as the toolbar's chip and the editor read it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SortFacts {
    /// Its column's index in the file.
    pub column: usize,
    /// `asc` or `desc`.
    pub direction: &'static str,
    /// In the column's type's words: `oldest first`.
    pub words: &'static str,
    /// It's asked and its copy still builds, the rows on screen in the
    /// order before it: its chip carries the ring, and its × stops it
    /// (`stop_chip`).
    pub waiting: bool,
}

impl SortFacts {
    /// `sort` on `view`'s columns, in its column's words; none for none.
    pub fn of(
        view: &crate::view::Controller,
        sort: Option<(usize, crate::filter::Direction)>,
        waiting: bool,
    ) -> Option<Self> {
        let (column, direction) = sort?;
        let info = view.columns().get(column)?;
        Some(Self {
            column,
            direction: direction.as_str(),
            words: crate::filter::Kind::of(info).order_words(direction),
            waiting,
        })
    }
}

/// A filter's values as a command writes each.
fn written(filter: &crate::filter::Filter) -> Vec<String> {
    use crate::filter::Values;

    let values: Vec<_> = match &filter.value {
        Values::None => Vec::new(),
        Values::One(value) => vec![value],
        Values::Many(values) => values.iter().collect(),
    };
    values
        .into_iter()
        .map(crate::command::value_written)
        .collect()
}

/// The command that adds `filter`: its row's `line` in the filters' list,
/// which names it to its row's Stop (`stop_filter`).
pub fn filter_command(filter: &crate::filter::Filter) -> String {
    format!(
        "filter {}{} {}{}",
        crate::command::quote(&filter.column),
        filter
            .period
            .map_or(String::new(), |period| format!(" by {period}")),
        filter.op,
        crate::command::values_written(filter.op, &written(filter))
    )
}

impl Tools {
    /// What `view` holds, `shown` its rows in view under the filters
    /// applied; `building` the filters the rows on screen show while the
    /// ones asked for are being built (each asked one not among them
    /// waits).
    pub fn of(
        view: &crate::view::Controller,
        shown: Option<u64>,
        building: Option<&crate::filter::Filters>,
    ) -> Self {
        use crate::filter::Kind;

        let columns = view.columns();
        let index_of = |name: &str| columns.iter().position(|column| column.name == name);
        let filters: Vec<FilterFacts> = view
            .filters()
            .iter()
            .enumerate()
            .filter_map(|(at, filter)| {
                let column = index_of(&filter.column)?;
                let kind = match filter.period {
                    Some(period) => Kind::of(&seiza_duckdb::sql::ColumnInfo::new(
                        filter.column.clone(),
                        period.result_type(),
                    )),
                    None => Kind::of(&columns[column]),
                };
                let values = written(filter);
                let shown = view.typed_named(&filter.column);
                let others: Vec<_> = view
                    .filters()
                    .iter()
                    .enumerate()
                    .filter(|&(other, kept)| other != at && kept.column == filter.column)
                    .map(|(_, kept)| serde_json::json!({ "filter": kept }))
                    .collect();
                let remove = if others.is_empty() {
                    format!("clear filter {shown}")
                } else {
                    let mut actions =
                        vec![serde_json::json!({ "clear": { "filter": filter.column } })];
                    actions.extend(others);
                    serde_json::json!({ "actions": actions }).to_string()
                };
                Some(FilterFacts {
                    column,
                    op: filter.op.as_str(),
                    words: filter.op.words(kind),
                    period: filter.period.map(|period| period.as_str()),
                    line: filter_command(filter),
                    values,
                    remove,
                    waiting: building.is_some_and(|applied| !applied.contains(filter)),
                })
            })
            .collect();
        let sort = SortFacts::of(view, view.sort(), false);
        let rebuilding = building.is_some() && !filters.iter().any(|facts| facts.waiting);
        Self {
            rebuilding,
            filters,
            sort,
            shown,
            counting: building.is_some(),
            unsortable: view.sort_refusal().map(str::to_owned),
            grouped: Grouped::of(view),
            groupable: view.of().is_none(),
            failed: false,
            waiting: false,
            unbuilt: false,
            to_come: false,
            rest: None,
            rebuild: None,
        }
    }
}

/// The table's active cell (`web/src/frame/state.ts`, `ActiveCell`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ActiveCell {
    /// 0-based.
    pub row: u64,
    /// The column's index in the file.
    pub column: usize,
}

/// A press in the table that the page answers (`web/src/frame/state.ts`,
/// `TablePress`): a column's menu, a cell's menu, or the Row tab.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Press {
    /// `icon` (a header's icon, its menu under `at`), `tap` (a press on a
    /// header: at a phone, a finger's opens its menu), `header` (a
    /// right-click or a long press on a header), `cell` (one on a cell),
    /// `double` (a double press on a cell), `enter` (Enter on a cell with
    /// no popover), or `open` (the popover's "Focus row in panel", pressed
    /// or by Enter).
    pub kind: &'static str,
    /// The rows `row` counts (`Workbench::rows_name`), which a call naming
    /// the row carries back: `keep_value`, `open_row`, `group_rows`.
    pub rows: String,
    pub column: ColumnFacts,
    /// A cell's row, 0-based; none on a header.
    pub row: Option<u64>,
    /// A cell's value, its exact text cut at `crate::row::PRESS_CHARS`
    /// characters; none for NULL, a header, or a row not loaded.
    pub value: Option<String>,
    /// The value is a nested one the page cut ([`crate::nested::page_cut`]):
    /// its menu offers no keep or leave out.
    pub cut: bool,
    /// The icon's badge (`icon`), or the pointer (`header`, `cell`: no
    /// size), in CSS px from the canvas's top left; none for a key's.
    pub at: Option<Rect>,
}

/// What a column's menu shows of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnFacts {
    /// Its index in the file.
    pub index: usize,
    pub name: String,
    /// Its name as the page draws it (`crate::view::Controller::drawn`): a
    /// summary's with a space, `sum (mass_kg)`; the name for any other.
    pub drawn: String,
    /// Its name as a command writes it, quoted where the grammar needs
    /// (`crate::command::quote`): the page's menus act with it.
    pub typed: String,
    /// `number`, `text`, `time`, `boolean`, or `nested`: its badge.
    #[serde(rename = "type")]
    pub kind: &'static str,
    /// DuckDB's type name, cut ([`crate::nested::type_shown`]).
    pub data_type: String,
    pub pinned: bool,
    pub hidden: bool,
    /// Why this column has no sort where the rest of the view may
    /// (`Tools::unsortable` is the whole view's), as a sort typed on it is
    /// refused: a nested one's "tags holds lists: there's no order to sort
    /// them by."
    pub unsortable: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl ColumnFacts {
    /// Column `index` of `view`.
    pub fn of(view: &crate::view::Controller, index: usize) -> Self {
        let info = &view.columns()[index];
        Self {
            index,
            name: info.name.clone(),
            drawn: view.drawn(index),
            typed: view.typed(index),
            kind: crate::table::type_name(info),
            data_type: crate::nested::type_shown(&info.data_type),
            pinned: view.is_pinned(index),
            hidden: view.is_hidden(index),
            unsortable: view.no_order_said(index).map(|why| format!("{why}.")),
        }
    }
}

/// Share's "Copy as SQL" answered (`web::view_sql`): `{ sql }`, or
/// `{ refused }` with the reason.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ViewSql {
    Sql(String),
    Refused(String),
}

/// "Copy context" answered (`web::context`): its text, the confirmation
/// said once the clipboard took it, and the words for a clipboard the
/// browser refused; or `{ refused }` with the reason.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ContextCopy {
    Context {
        text: String,
        confirmation: String,
        unwritten: String,
    },
    Refused(String),
}

/// What "Copy link" answers (`App.copy_link`): `{ link: { text,
/// confirmation, unwritten } }`, the link and what to say once it lands
/// or where the browser refused it; or `{ refused }` with the reason.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LinkCopy {
    Link {
        text: String,
        confirmation: String,
        unwritten: String,
    },
    Refused(String),
}

/// What the bar answered on Enter (`web/src/frame/state.ts`, `Answer`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Answer {
    /// Counts answers, so the same words twice are two.
    pub seq: u32,
    /// The command it answers, as [`command`] numbered it; 0 for an answer
    /// to no command (the way back refused). The bar shows and acts on its
    /// own command's answer alone: one to an earlier command can arrive
    /// after the next is sent.
    pub ask: u32,
    /// `done` (the steps that ran, `text` the reply), `asking` (a
    /// catalog entry's question out, its words in `steps`), `answer` (its
    /// answer, `top`'s values in `values`), `refused`, `sentence`,
    /// `later`, `open`, `undone`, `nothing` (no step to undo), `ask` (a
    /// question held for its answer: an export's "Stop it?", a remote
    /// file's fetch past the line), `url` (an address opening), or
    /// `switch` (an address on the strict page, its ask published).
    pub kind: &'static str,
    pub text: String,
    /// The steps that ran, in plain words.
    pub steps: Vec<String>,
    /// A fault, in the error color.
    pub error: bool,
    /// `top`'s values, for an `answer` to it.
    pub values: Vec<crate::catalog::TopValue>,
    /// `sentence`: its words, as the preview's.
    pub sentence: Option<crate::command::plan::Sentence>,
    /// Its reply is still out (a filter's "Counting the rows…", a
    /// question or a grouping `asking`): the kept answer's live region is
    /// busy until it lands, so it is said once, in its last words
    /// (`docs/DECISIONS.md`, "Scope", 2026-12-16, "The kept answer follows
    /// what it holds…").
    pub out: bool,
    /// The log entry whose reply a `done` answer says, followed while it's
    /// out ([`Answer::follow`]); none for any other.
    #[serde(skip)]
    pub entry: Option<u32>,
    /// The notice that says it too, by its number (`NoticeView::id`): the
    /// kept answer holds it unsaid while that notice shows. None where no
    /// notice said it (one already showing the same words says nothing
    /// again).
    pub notice: Option<u32>,
}

impl Answer {
    /// A reply still out, as the log holds one: its rows counting, or a
    /// question or a task asking.
    pub fn out_reply(reply: &crate::log::Reply) -> bool {
        matches!(
            reply,
            crate::log::Reply::Counting | crate::log::Reply::Asking(_)
        )
    }

    /// A `done` answer still out takes its entry's reply, `reply`, once it
    /// lands (a filter's count, its failure), and is followed no further:
    /// a CSV's growth, which counts again in every entry's reply, isn't
    /// said again. True where it changed.
    pub fn follow(&mut self, reply: Option<&crate::log::Reply>) -> bool {
        let Some(reply) = reply.filter(|_| self.out && self.entry.is_some()) else {
            return false;
        };
        if Self::out_reply(reply) {
            return false;
        }
        self.text = reply.text();
        self.error = matches!(reply, crate::log::Reply::Error(_));
        self.out = false;
        true
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct EngineView {
    /// `loading`, `ready`, `failed`, or `stopped`.
    pub state: &'static str,
    /// Its words in the status bar.
    pub text: String,
    /// Retry is offered: it is down, and nothing starts it by itself
    /// (never while the open file's recovery is offered or under way), or
    /// its start has gone silent, that recovery's too.
    pub retry: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FileView {
    pub name: String,
    pub sample: bool,
    /// `Parquet · 71,413 rows · 46 columns · 35 MB`.
    pub facts: String,
    /// Its rows: a CSV's so far while it reads.
    pub rows: u64,
    /// A CSV's load while it reads, or how it ended.
    pub load: Option<String>,
    /// From the file's metadata (a sample's build writes it): Tycho's
    /// sample's alone.
    pub credit: Option<String>,
    /// A file from a URL: where its rows come from, and how much of it
    /// has been read.
    pub remote: Option<RemoteView>,
    /// What the file's menu adds: a column shown as text, a load stopped.
    pub notes: Vec<Line>,
    /// How a CSV was read, the menu's "How it was read"
    /// (`crate::read::Reading::facts`); none for any other file.
    pub read: Option<crate::read::Facts>,
    /// What "Read it differently…" draws (`crate::read::Reading::editor`);
    /// none for any other file.
    pub editor: Option<crate::read::Editor>,
    /// A workbook's sheets, where it has several with cells: the control
    /// beside its name, and its list (Excel 7, 17, and 18).
    pub sheet: Option<SheetView>,
    /// What "Read it differently…" draws for a workbook's sheet
    /// (`crate::xlsx::Reading::editor`); none for any other file. Shared,
    /// compared by pointer while it's unchanged.
    #[serde(rename = "sheetEditor")]
    pub sheet_editor: Option<std::rc::Rc<crate::xlsx::Editor>>,
}

/// The open workbook's sheets, as the control beside the file's name draws
/// them.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SheetView {
    /// The sheet open.
    pub name: String,
    /// "1 of 4": its place among the sheets with cells.
    pub place: String,
    pub sheets: Vec<SheetItem>,
    /// Under the list.
    pub foot: String,
}

/// A sheet in the list, in the workbook's order.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SheetItem {
    pub name: String,
    /// "hidden in the workbook", "a chart", "3 views".
    pub note: String,
    pub open: bool,
    /// A chart, or a sheet with no cell, isn't.
    pub pressable: bool,
    /// What its press runs: `read sheet "March"`.
    pub command: String,
}

/// A file from a URL as the page shows it: its host, its address without
/// its query, what's been read of it, and the words for each (URL 2 and
/// 10; `crate::remote`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteView {
    pub host: String,
    /// Origin and path: a query (a signed link's token) is never shown.
    pub shown: String,
    /// Bytes read so far, and the file's size.
    pub read: u64,
    pub size: u64,
    /// "Read from huggingface.co · 6.2 MB · the file is 412 MB", the status bar's.
    pub status: String,
    /// The same with "so far", the file's menu's.
    pub so_far: String,
    /// The address as the page's own carries it after its `#`, query and
    /// all: written there once the file is open, so the tab's reload finds
    /// it (`docs/DECISIONS.md`, "Scope", 2026-12-11, "Back and a screen
    /// reader…").
    pub fragment: String,
    /// What the host learns, the file's menu's.
    pub learns: String,
    /// The footer's bytes allowed for this address in this tab, past the
    /// line (URL 20): kept beside the address in the tab's note, so its
    /// reload hands them back (`open_url`) and opens with no ask. None
    /// where nothing was asked.
    pub footer: Option<u64>,
}

impl RemoteView {
    pub fn of(address: &crate::remote::Address, read: u64, size: u64) -> Self {
        let host = address.host();
        Self {
            status: crate::remote::read_from(&host, read, size),
            so_far: crate::remote::read_so_far(&host, read, size),
            fragment: address.fragment(),
            learns: crate::remote::learns(&host),
            footer: None,
            shown: address.shown(),
            host,
            read,
            size,
        }
    }
}

/// A file's footer past the line, asked before the open reads it (URL
/// 20): the ledger's ask, its id and bytes what a press carries back.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FooterAskView {
    pub ask: u64,
    pub bytes: u64,
    pub title: &'static str,
    pub detail: String,
    pub allow: String,
    pub not_now: &'static str,
    pub foot: String,
}

/// The strict page's ask (URL 1, 4, 6, and 14): its words, the file it
/// asks about, and the address the reload carries after the page's `#`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AskView {
    /// `typed` (no file open), `over` (a file open or opening, which the
    /// reload closes), or `link` (an address a link carried); `open`, a
    /// link's address on the page in its remote state, which waits for
    /// one press ("Open the file") and has no heading; `replace`, an
    /// address typed or pasted over a file still shown on the page in its
    /// remote state (Context 7), "Open the file" or "Keep gcat.parquet".
    pub kind: &'static str,
    /// [`crate::remote::LINK_LEAD`] over a link's file; none otherwise.
    pub lead: Option<&'static str>,
    pub title: String,
    pub detail: String,
    pub foot: String,
    pub allow: &'static str,
    pub not_now: String,
    pub name: String,
    pub host: String,
    pub shown: String,
    pub fragment: String,
}

impl AskView {
    /// What `asked` asks, over the file it would replace.
    pub fn of(asked: &crate::opening::Asked) -> Self {
        use crate::opening::{Asks, Replaced};
        use crate::remote::{self, Ask};

        let address = &asked.address;
        let host = address.host();
        let over = asked.over.as_ref();
        let switch = |ask| Self {
            kind: match ask {
                Ask::Typed => "typed",
                Ask::OverFile(_) | Ask::OverOpening(_) => "over",
                Ask::Link => "link",
            },
            lead: (ask == Ask::Link).then_some(remote::LINK_LEAD),
            title: remote::ASK_TITLE.into(),
            detail: remote::ask_detail(ask, &host),
            foot: remote::ask_foot(&host),
            allow: remote::ALLOW,
            not_now: remote::NOT_NOW.into(),
            name: address.name(),
            host: host.clone(),
            shown: address.shown(),
            fragment: address.fragment(),
        };
        match asked.asks {
            Asks::AllowLink => switch(Ask::Link),
            Asks::Allow => switch(match over {
                Some(Replaced {
                    name,
                    views: Some(_),
                }) => Ask::OverFile(name),
                Some(Replaced { name, views: None }) => Ask::OverOpening(name),
                None => Ask::Typed,
            }),
            // Nothing is asked of its host before the press.
            Asks::OpenLink => Self {
                kind: "open",
                title: String::new(),
                detail: remote::open_detail(&host),
                foot: remote::open_foot(&host),
                allow: remote::OPEN_FILE,
                ..switch(Ask::Link)
            },
            // Nor here, and the file stays until the address reads.
            Asks::Replace => {
                let (open, views) = over.map_or(("", None), |over| (&over.name, over.views));
                let words = remote::replace_ask(open, views, &host);
                Self {
                    kind: "replace",
                    title: words.title,
                    detail: words.detail,
                    foot: String::new(),
                    allow: remote::OPEN_FILE,
                    not_now: words.keep,
                    ..switch(Ask::Typed)
                }
            }
        }
    }
}

/// A file from a URL refused (URL 12 and 15): the alert's heading, and its
/// line wide and at a phone, whose way on chooses the file where a wide
/// page drops it. A file past the size limit has its words as the heading
/// and no line.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefusedView {
    pub title: String,
    pub detail: String,
    pub detail_phone: String,
    /// "Restart DuckDB" is its way on: an open past its deadline left the
    /// worker held (`crate::remote::Refused::Stalled`).
    pub restart: bool,
}

impl RefusedView {
    /// The alert for an address's open that ended `unopened`: a limit's is
    /// its words alone, as a dropped file's; none where the one line says
    /// it (DuckDB's own failure, or a file from the device).
    pub fn of(unopened: &crate::opening::Unopened) -> Option<Self> {
        use crate::opening::Why;
        match &unopened.why {
            Why::Download(_) | Why::Words(_) => None,
            Why::TooLarge(words) => Some(Self {
                title: words.clone(),
                detail: String::new(),
                detail_phone: String::new(),
                restart: false,
            }),
            Why::Refused { host, why } => {
                let wide = crate::remote::refusal(*why, host, &unopened.name, false);
                let phone = crate::remote::refusal(*why, host, &unopened.name, true);
                Some(Self {
                    title: wide.title,
                    detail: wide.detail,
                    detail_phone: phone.detail,
                    restart: why.restarts(),
                })
            }
        }
    }
}

/// A read again's news, as the page's live region says it
/// (`web/src/frame/read.tsx`, `ReadNews`): its start ("Reading zeros.csv
/// again… The rows come back when it ends. Stop keeps the rows read so
/// far."), then its end, the read's lines or the visitor's Stop, set by the
/// workbench as each happens, so a read that begins and ends between two
/// renders is still said.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReadNews {
    /// A new number each time, the same words or not.
    pub id: u32,
    pub text: String,
}

/// The notice over the table's foot (`web/src/frame/notice.tsx`, Review 14
/// and 15): a refused step's answer, apart from a line of progress.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoticeView {
    /// A new number each time one is said, the same words or not: the page
    /// shows a dismissed refusal again when it's said again.
    pub id: u32,
    pub text: String,
    /// `error` (a refusal), `accent` (the views' ceiling), or `plain`.
    pub tone: &'static str,
    /// Its button's words where there's a way out: "What it holds", which
    /// opens the Engine tab.
    pub button: Option<String>,
    /// Nothing a view builds can be kept until DuckDB is restarted: its
    /// button, "Restart DuckDB", opens the Engine tab on that ask.
    pub restart: bool,
    /// It asks before a remote file's step fetches past the line: its
    /// button is `App.fetch_answer(ask, bytes, true)`, its ×
    /// `fetch_answer(ask, bytes, false)`, `asked` naming the ask.
    pub fetch: bool,
    pub asked: Option<crate::task::AskRef>,
    /// A remote file's host stopped answering, and is tried again by
    /// itself: its button, "Try now", is `App.try_now()`.
    pub try_now: bool,
    /// A try is out: "Try now" is drawn disabled until it lands.
    pub trying: bool,
    /// An address opened over the file shown is asked of its host first
    /// (`crate::dataset::probe`): its × is `App.cancel_open()`, which gives
    /// the address up and keeps the file.
    pub probe: bool,
    /// Kept views this file doesn't fit: its button ("Forget it") is
    /// `App.kept_forget_unopened()`.
    pub forget: bool,
    /// The view shown was changed in another tab: its button ("Show that
    /// version") is `App.kept_show_held()`.
    pub held: bool,
    /// A view's link offered over the open file: its button ("Open the
    /// view") is `App.link_take()`, its × `App.link_dismiss()`.
    pub link: bool,
    /// A sheet's rows above its header, passed over: its button ("Read it
    /// differently…") opens the sheet's editor at the header's row.
    pub read: bool,
    /// The kept views' live region says it (`kept_news`): the notice
    /// takes no role of its own, so it isn't heard twice.
    pub quiet: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Line {
    pub text: String,
    pub error: bool,
}

/// What the engine's words start with where no start can succeed: a browser
/// that lacks what DuckDB's wasm needs (`engines/duckdb/web/src/engine.ts`,
/// `NO_WASM_EXCEPTIONS`; held to it by `perf/engine.ts`'s `unable`).
const UNABLE: &str = "This browser can't run DuckDB";

/// Whether `message`, a failed start's, is one a Retry can't help.
pub fn unable(message: &str) -> bool {
    message.starts_with(UNABLE)
}

impl EngineView {
    /// The engine's state in words, with Retry where one can help.
    pub fn of(status: &seiza_duckdb::EngineStatus) -> Self {
        use seiza_duckdb::EngineStatus;
        let (state, text) = match status {
            EngineStatus::Loading => ("loading", "Loading DuckDB"),
            EngineStatus::Ready { .. } => ("ready", "DuckDB ready"),
            EngineStatus::Failed(message) if unable(message) => {
                return Self {
                    state: "failed",
                    text: message.to_string(),
                    retry: false,
                };
            }
            EngineStatus::Failed(_) => ("failed", "DuckDB didn't load"),
            EngineStatus::Stopped(_) => ("stopped", "DuckDB stopped"),
        };
        Self {
            state,
            text: text.into(),
            retry: status.is_down(),
        }
    }

    /// DuckDB loading, its wasm's `bytes` so far: "Loading DuckDB · 12
    /// MiB" from 1 MiB, so a stalled load reads as a figure that stops
    /// (`docs/DECISIONS.md`, "Scope", 2026-12-16, "Offline…"). Any other
    /// state is as it was.
    pub fn arriving(mut self, bytes: u64) -> Self {
        if self.state == "loading" && bytes >= crate::holds::MIB {
            self.text = format!("{} · {}", self.text, crate::holds::size_text(bytes));
        }
        self
    }

    /// While DuckDB starts again by itself, or reads a file again: the
    /// status bar says so, with no Retry.
    pub fn starting(text: String) -> Self {
        Self {
            state: "loading",
            text,
            retry: false,
        }
    }

    /// The engine's start has gone silent: still loading, with Retry.
    pub fn silent() -> Self {
        Self {
            state: "loading",
            text: crate::recovery::words::SILENT_START.into(),
            retry: true,
        }
    }

    /// The visitor is asked whether a file slow to open is read again.
    pub fn asked() -> Self {
        Self {
            state: "stopped",
            text: crate::recovery::words::STOPPED.into(),
            retry: false,
        }
    }
}

/// A file's format as the page lists it: "JSONL" where formats are
/// listed, never "JSON Lines" (`docs/DECISIONS.md`, "Scope", 2026-12-20).
pub fn format_word(kind: crate::view::SourceKind) -> &'static str {
    use crate::view::SourceKind;
    match kind {
        SourceKind::Sample | SourceKind::Parquet | SourceKind::Url => "Parquet",
        SourceKind::Csv => "CSV",
        SourceKind::Jsonl => "JSONL",
        SourceKind::Xlsx => "XLSX",
    }
}

/// The status bar's facts: the format (`kind`'s, [`format_word`]), rows
/// (with a filter, the rows in view of the file's: `29,118 of 71,431
/// rows`), columns, and size.
pub fn facts(kind: crate::view::SourceKind, summary: &FileSummary, shown: Option<u64>) -> String {
    let mut facts = vec![
        format_word(kind).to_owned(),
        match shown {
            Some(shown) => format!(
                "{} of {} rows",
                format_count(shown),
                format_count(summary.rows)
            ),
            None => format!("{} rows", format_count(summary.rows)),
        },
        format!(
            "{} column{}",
            format_count(summary.columns.len() as u64),
            if summary.columns.len() == 1 { "" } else { "s" }
        ),
    ];
    if let Some(bytes) = summary.bytes {
        facts.push(crate::remote::mb(bytes));
    }
    facts.join(" · ")
}

#[cfg(target_family = "wasm")]
pub use web::{Frame, connect, copy_outcome, footing, press, publish, scrolled, with_sink};

#[cfg(target_family = "wasm")]
mod web {
    use std::cell::{Cell, RefCell};

    use gpui_kit::{AnyWindowHandle, App, AsyncApp, WeakEntity, Window};
    use js_sys::Reflect;
    use wasm_bindgen::prelude::*;

    use super::FrameView;
    use crate::Workbench;
    use crate::command::Catalog;
    use crate::log::Origin;

    #[wasm_bindgen]
    extern "C" {
        /// The page's side (`web/src/frame/state.ts`, `frameSink`).
        pub type Frame;
        /// Takes the frame's state each time it changes.
        #[wasm_bindgen(method)]
        fn update(this: &Frame, state: &JsValue);
        /// Takes a press in the table the page answers.
        #[wasm_bindgen(method)]
        fn press(this: &Frame, press: &JsValue);
        /// Takes where the shown table's columns are, for the totals row
        /// (null with no table laid out).
        #[wasm_bindgen(method)]
        fn footing(this: &Frame, footing: &JsValue);
        /// Takes the shown table's sideways scroll.
        #[wasm_bindgen(method)]
        fn scrolled(this: &Frame, x: f64);
        // An export's storage, locks, save, and download
        // (`web/src/frame/export.ts`; `crate::workbench::exporting`). Each
        // caught: a call that throws before it returns is the export's
        // failure, never an unwind through its future.
        #[wasm_bindgen(method, catch, js_name = exportRoom)]
        pub fn export_room(this: &Frame) -> Result<js_sys::Promise, JsValue>;
        #[wasm_bindgen(method, catch, js_name = exportPickable)]
        pub fn export_pickable(this: &Frame) -> Result<bool, JsValue>;
        #[wasm_bindgen(method, catch, js_name = exportPick)]
        pub fn export_pick(
            this: &Frame,
            name: &str,
            format: &str,
        ) -> Result<js_sys::Promise, JsValue>;
        #[wasm_bindgen(method, catch, js_name = exportMake)]
        pub fn export_make(this: &Frame, format: &str) -> Result<js_sys::Promise, JsValue>;
        #[wasm_bindgen(method, catch, js_name = exportSize)]
        pub fn export_size(this: &Frame, name: &str) -> Result<js_sys::Promise, JsValue>;
        #[wasm_bindgen(method, catch, js_name = exportSave)]
        pub fn export_save(
            this: &Frame,
            name: &str,
            picked: &JsValue,
            save_as: &str,
            mark: bool,
        ) -> Result<js_sys::Promise, JsValue>;
        #[wasm_bindgen(method, catch, js_name = exportSaveBytes)]
        pub fn export_save_bytes(
            this: &Frame,
            bytes: &js_sys::Uint8Array,
            save_as: &str,
            mark: bool,
        ) -> Result<f64, JsValue>;
        #[wasm_bindgen(method, catch, js_name = exportSaveAgain)]
        pub fn export_save_again(
            this: &Frame,
            name: &str,
            save_as: &str,
            mark: bool,
        ) -> Result<js_sys::Promise, JsValue>;
        #[wasm_bindgen(method, catch, js_name = exportRemove)]
        pub fn export_remove(this: &Frame, name: &str) -> Result<js_sys::Promise, JsValue>;
        #[wasm_bindgen(method, catch, js_name = exportWriting)]
        pub fn export_writing(this: &Frame, on: bool) -> Result<(), JsValue>;
        // The page's storage of kept views and settings
        // (`web/src/frame/kept.ts`; `crate::workbench::keeping`), each at
        // once: `localStorage` is synchronous. A read throws where the
        // browser gives the page no storage; a write answers `ok`,
        // `full`, or `off`.
        #[wasm_bindgen(method, catch, js_name = keptRead)]
        pub fn kept_read(this: &Frame, key: &str) -> Result<Option<String>, JsValue>;
        #[wasm_bindgen(method, catch, js_name = keptWrite)]
        pub fn kept_write(this: &Frame, key: &str, text: &str) -> Result<String, JsValue>;
        #[wasm_bindgen(method, catch, js_name = keptRemove)]
        pub fn kept_remove(this: &Frame, key: &str) -> Result<(), JsValue>;
    }

    /// `call` with the page's frame, once `start` has given it.
    pub fn with_sink<R>(call: impl FnOnce(&Frame) -> R) -> Option<R> {
        SINK.with_borrow(|sink| sink.as_ref().map(call))
    }

    /// One of the page's calls, run with the window and the app: never
    /// inside the workbench's own update, since a call that sets a global
    /// the workbench observes (the engine's status, the panel's) would
    /// update it again from within ([`on_workbench`] leases it for the
    /// calls that are its).
    type Call = Box<dyn FnOnce(&WeakEntity<Workbench>, &mut Window, &mut App)>;

    /// A call on the workbench itself.
    fn on_workbench(
        call: impl FnOnce(&mut Workbench, &mut Window, &mut gpui_kit::Context<Workbench>) + 'static,
    ) -> Call {
        Box::new(move |workbench, window, cx| {
            let _ = workbench.update(cx, |workbench, cx| call(workbench, window, cx));
        })
    }

    struct Link {
        workbench: WeakEntity<Workbench>,
        window: AnyWindowHandle,
        cx: AsyncApp,
    }

    thread_local! {
        static SINK: RefCell<Option<Frame>> = const { RefCell::new(None) };
        static LINK: RefCell<Option<Link>> = const { RefCell::new(None) };
        /// The page's calls made before the workbench existed.
        static PENDING: RefCell<Vec<Call>> = const { RefCell::new(Vec::new()) };
        /// The open file's view, which [`complete`] reads: it answers at
        /// once, outside GPUI's turn, so the workbench leaves it here
        /// ([`set_catalog`]) each time it changes.
        static CATALOG: RefCell<Option<Catalog>> = const { RefCell::new(None) };
        /// Each column's count of different values where the profile has
        /// one of the rows in view ([`set_distincts`]), by name: what
        /// [`spread_words`] says while the editor's own read is out.
        static DISTINCTS: RefCell<std::collections::HashMap<String, crate::profile::Distinct>> =
            RefCell::new(std::collections::HashMap::new());
        /// The commands sent, numbering each for its answer.
        static ASKS: Cell<u32> = const { Cell::new(0) };
    }

    /// Where [`publish`] sends the frame's state: from `start`.
    pub fn set_sink(frame: Frame) {
        SINK.set(Some(frame));
    }

    /// The workbench the page's calls go to, once it exists; the calls made
    /// before it did run now.
    pub fn connect(workbench: WeakEntity<Workbench>, window: AnyWindowHandle, cx: &App) {
        LINK.set(Some(Link {
            workbench,
            window,
            cx: cx.to_async(),
        }));
        for call in PENDING.take() {
            send(call);
        }
        if seiza::url::has_param("bench") {
            install_pin_hook();
            install_pages_hook();
            install_stop_hook();
            install_grants_hook();
        }
    }

    /// `?bench` only: `globalThis.__tychoStopEngine()` stops DuckDB's
    /// worker through the engine's own call (`Engine::stop`, the one
    /// Restart will make), on GPUI's next turn, so the stop is heard as
    /// Rust hears any. A check never stops it through `__tychoBridge`: the
    /// bridge forgets a stopped engine at the refusal its caller hears, and
    /// Rust would hear nothing (`perf/engine.ts`).
    fn install_stop_hook() {
        let hook = Closure::<dyn Fn()>::new(|| {
            send(Box::new(|_, _, cx| {
                cx.global::<seiza_duckdb::Engine>().stop();
            }));
        });
        let _ = Reflect::set(
            &js_sys::global(),
            &JsValue::from_str("__tychoStopEngine"),
            hook.as_ref(),
        );
        hook.forget();
    }

    /// `?bench` only: `globalThis.__tychoEndGrants()` ends what the shown
    /// view's reads of a remote file were allowed, its loaded pages kept: a
    /// row on screen whose nested values aren't read without a press. No
    /// step a visitor takes ends a grant and leaves its page
    /// (`docs/DECISIONS.md`, "Perf tooling and budgets", 2026-12-21).
    fn install_grants_hook() {
        let hook = Closure::<dyn Fn()>::new(|| {
            send(on_workbench(|workbench, _, cx| {
                workbench.end_grants_for_bench(cx);
            }));
        });
        let _ = Reflect::set(
            &js_sys::global(),
            &JsValue::from_str("__tychoEndGrants"),
            hook.as_ref(),
        );
        hook.forget();
    }

    /// `?bench` only: `globalThis.__tychoPages()` asks for each view's
    /// loaded pages and their bytes, which the workbench leaves in
    /// `globalThis.__tychoCache` on GPUI's next turn (cleared by the ask).
    fn install_pages_hook() {
        let hook = Closure::<dyn Fn()>::new(|| {
            let _ = Reflect::set(
                &js_sys::global(),
                &JsValue::from_str("__tychoCache"),
                &JsValue::UNDEFINED,
            );
            send(on_workbench(|workbench, _, cx| {
                workbench.pages_for_bench(cx);
            }));
        });
        let _ = Reflect::set(
            &js_sys::global(),
            &JsValue::from_str("__tychoPages"),
            hook.as_ref(),
        );
        hook.forget();
    }

    /// `?bench` only: `globalThis.__tychoPin(columns)` pins the shown
    /// table's first `columns` through the table itself, so a check can pin
    /// one before the column's menu exists (a drag pins only across a run
    /// already pinned). The view takes it from the table's event, as it
    /// takes a drag's; nothing writes the view from the page
    /// (`docs/DECISIONS.md`, "Scope", 2026-11-23).
    fn install_pin_hook() {
        let hook = Closure::<dyn Fn(u32)>::new(|columns: u32| {
            send(on_workbench(move |workbench, _, cx| {
                workbench.pin_for_bench(columns as usize, cx);
            }));
        });
        let _ = Reflect::set(
            &js_sys::global(),
            &JsValue::from_str("__tychoPin"),
            hook.as_ref(),
        );
        hook.forget();
    }

    /// Runs `call` on GPUI's next turn: the page calls in outside GPUI's
    /// update cycle, so the app is never borrowed twice. The window redraws
    /// after it, as after an event of its own.
    fn send(call: Call) {
        LINK.with_borrow(|link| match link {
            None => PENDING.with_borrow_mut(|pending| pending.push(call)),
            Some(Link {
                workbench,
                window,
                cx,
            }) => {
                let (workbench, window, mut app) = (workbench.clone(), *window, cx.clone());
                cx.foreground_executor()
                    .spawn(async move {
                        let _ = window.update(&mut app, |_, window, cx| {
                            call(&workbench, window, cx);
                            window.refresh();
                        });
                    })
                    .detach();
            }
        });
    }

    /// What [`complete`] completes against: the open file's view, or none.
    pub fn set_catalog(catalog: Option<Catalog>) {
        CATALOG.set(catalog);
    }

    /// What the profile counts of each column's values in the rows in
    /// view, left with the catalog each time it changes.
    pub fn set_distincts(distincts: std::collections::HashMap<String, crate::profile::Distinct>) {
        DISTINCTS.set(distincts);
    }

    /// A page's call given a word it doesn't know for `argument`: nothing
    /// done, never a default read in its place, and said in the console
    /// for whoever wrote the call (the page's types name each word).
    fn refuse(call: &str, argument: &str, word: &str) {
        web_sys::console::error_1(&JsValue::from_str(&format!(
            "tycho: {call} refused its {argument} {word:?}: not a word it knows"
        )));
    }

    /// `value` as the page reads it: through JSON, as `globalThis.__tychoView`.
    fn json(value: &impl serde::Serialize) -> JsValue {
        serde_json::to_string(value)
            .ok()
            .and_then(|json| js_sys::JSON::parse(&json).ok())
            .unwrap_or(JsValue::NULL)
    }

    /// Sends `view` to the page.
    pub fn publish(view: &FrameView) {
        SINK.with_borrow(|sink| {
            if let Some(sink) = sink {
                sink.update(&json(view));
            }
        });
    }

    /// What became of a copy (the clipboard's writer's callback, which
    /// runs outside GPUI): to the workbench on GPUI's next turn.
    pub fn copy_outcome(outcome: tall_table_bridge::clipboard::Outcome) {
        send(on_workbench(move |workbench, _, cx| {
            workbench.copy_outcome(outcome, cx)
        }));
    }

    /// Sends where the shown table's columns are to the page.
    pub fn footing(footing: Option<&super::Footing>) {
        SINK.with_borrow(|sink| {
            if let Some(sink) = sink {
                sink.footing(&footing.map_or(JsValue::NULL, json));
            }
        });
    }

    /// Sends the shown table's sideways scroll to the page.
    pub fn scrolled(x: f32) {
        SINK.with_borrow(|sink| {
            if let Some(sink) = sink {
                sink.scrolled(f64::from(x));
            }
        });
    }

    /// Sends a press in the table to the page.
    pub fn press(press: &super::Press) {
        SINK.with_borrow(|sink| {
            if let Some(sink) = sink {
                sink.press(&json(press));
            }
        });
    }

    /// The first theme, before the first frame: from `start`.
    pub fn first_theme(dark: bool, cx: &mut App) {
        // The page decides from here on: it follows the system until the
        // visitor picks, and says so through `set_theme`.
        seiza::stop_following_system_appearance(cx);
        crate::theme::apply(dark, cx);
    }

    /// A file dropped on the page or chosen in its dialog (`from`: `drop`
    /// or `pick`), at `at` (ms from `timeOrigin`); `more` counts the other
    /// files of the same drop.
    #[wasm_bindgen]
    pub fn open_file(file: web_sys::File, at: f64, more: u32, from: String) {
        let from = match from.as_str() {
            "drop" => Origin::Drop,
            "pick" => Origin::Pick,
            _ => return refuse("open_file", "from", &from),
        };
        send(on_workbench(move |workbench, _, cx| {
            workbench.file_chosen(file, at, more, from, cx)
        }));
    }

    /// A file from a URL, the address as the page's own carries it after
    /// its `#` (`crate::remote::Address::fragment`), at `at`: a link
    /// followed, or the reload that turned the switch on, once the page has
    /// had the visitor's press. The strict page asks
    /// ([`FrameView::ask`](super::FrameView)); one in its remote state
    /// opens at once if this tab opened it before (`noted`: its reload, or
    /// the one Allow led to), and otherwise waits for "Open the file". An
    /// address that doesn't read is said on the first screen. `footer`,
    /// with `noted`, is the footer's bytes this tab allowed it
    /// ([`RemoteView::footer`](super::RemoteView)), allowed again.
    #[wasm_bindgen]
    pub fn open_url(fragment: String, at: f64, noted: bool, footer: Option<f64>) {
        let footer = footer.filter(|_| noted).map(|bytes| bytes as u64);
        send(on_workbench(move |workbench, _, cx| {
            workbench.open_link(&fragment, at, noted, footer, cx)
        }));
    }

    /// "Open the file": a link's address on the page in its remote state.
    #[wasm_bindgen]
    pub fn ask_open() {
        send(on_workbench(|workbench, _, cx| workbench.open_asked(cx)));
    }

    /// The first screen's Cancel while a file from a URL opens: the open
    /// given up, nothing of it left.
    #[wasm_bindgen]
    pub fn cancel_open() {
        send(on_workbench(|workbench, _, cx| workbench.cancel_open(cx)));
    }

    /// The footer's box pressed (URL 20) on ask `ask`, drawn with `shown`
    /// bytes: "Read about N MB" (`allow`) or "Not now". A press on an ask
    /// that's gone changes nothing.
    #[wasm_bindgen]
    pub fn footer_answer(ask: f64, shown: f64, allow: bool) {
        let (ask, shown) = (ask as u64, shown as u64);
        send(on_workbench(move |workbench, _, cx| {
            workbench.answer_footer(ask, shown, allow, cx)
        }));
    }

    /// The ask's "Not now" (or its Keep, or Escape), `turned_down`: the
    /// address let go, the page as it was, and the kept answer saying so;
    /// false where the first box's text was edited, which says nothing.
    #[wasm_bindgen]
    pub fn ask_dismiss(turned_down: bool) {
        send(on_workbench(move |workbench, _, cx| {
            workbench.dismiss_ask(turned_down, cx)
        }));
    }

    /// The command bar's Enter: `text` typed or pasted (`source`: `typed`,
    /// `pasted`, or `click`, an item of the bar's list; any other word is
    /// refused, 0 returned). Its answer comes in the frame's state,
    /// carrying the number this returns (`Answer::ask`), and its entry in
    /// the log.
    #[wasm_bindgen]
    pub fn command(text: String, source: String) -> u32 {
        let Some(origin) = Origin::named(&source)
            .filter(|origin| matches!(origin, Origin::Typed | Origin::Pasted | Origin::Click))
        else {
            refuse("command", "source", &source);
            return 0;
        };
        let ask = ASKS.get() + 1;
        ASKS.set(ask);
        send(on_workbench(move |workbench, window, cx| {
            workbench.command(&text, origin, ask, window, cx)
        }));
        ask
    }

    /// The group editor's Pivot: its command `text`, as a click's, the
    /// pivot it opens shaded or not as its switch says (`shade`): a view
    /// opened unshaded has `"shade": "none"` in its state from its first
    /// entry, whose words say so, and nothing else differs from
    /// [`command`] (`docs/DECISIONS.md`, "Scope", 2026-12-07).
    #[wasm_bindgen]
    pub fn pivot(text: String, shade: bool) -> u32 {
        let ask = ASKS.get() + 1;
        ASKS.set(ask);
        send(on_workbench(move |workbench, window, cx| {
            workbench.command_unshaded(&text, !shade, ask, window, cx)
        }));
        ask
    }

    /// The bar's completion for `text` with its caret at `caret` (UTF-16
    /// units), at once: the part being typed, what matches, and what Enter
    /// would do (`crate::command::Completion`).
    #[wasm_bindgen]
    pub fn complete(text: String, caret: u32) -> JsValue {
        CATALOG.with_borrow(|catalog| {
            json(&crate::command::complete(
                &text,
                caret as usize,
                catalog.as_ref(),
            ))
        })
    }

    /// The filter editor's command: column `column` (its index), `op` as
    /// the grammar spells it, and `values` as typed, each read as the
    /// column's type and quoted where the grammar needs
    /// (`crate::command::filter_line`); null with no file open, or no
    /// such column or operator. At once, as `complete` is.
    #[wasm_bindgen]
    pub fn filter_line(column: u32, op: String, values: Vec<String>) -> Option<String> {
        CATALOG.with_borrow(|catalog| {
            let view = &catalog.as_ref()?.view;
            crate::command::filter_line(view.columns(), column as usize, &op, &values)
        })
    }

    /// The group editor's command (`crate::command::group_editor_line`):
    /// its keys, each column `keys[i]` (its index) by `periods[i]` (empty
    /// for none), and its values beside the count, each `functions[i]` of
    /// column `of[i]`, and its Pivot field where one is set (`across`, a
    /// column's index, by `across_period`, empty or left out for none);
    /// null with no file open, no key, or what the grammar hasn't. At
    /// once, as `filter_line` is.
    #[wasm_bindgen]
    pub fn group_line(
        keys: Vec<u32>,
        periods: Vec<String>,
        functions: Vec<String>,
        of: Vec<u32>,
        across: Option<u32>,
        across_period: Option<String>,
    ) -> Option<String> {
        CATALOG.with_borrow(|catalog| {
            let view = &catalog.as_ref()?.view;
            let keys: Vec<(usize, Option<&str>)> = keys
                .iter()
                .enumerate()
                .map(|(at, &column)| {
                    let period = periods
                        .get(at)
                        .map(String::as_str)
                        .filter(|p| !p.is_empty());
                    (column as usize, period)
                })
                .collect();
            let values: Vec<(&str, usize)> = functions
                .iter()
                .zip(&of)
                .map(|(function, &column)| (function.as_str(), column as usize))
                .collect();
            let across = across.map(|column| {
                (
                    column as usize,
                    across_period.as_deref().filter(|period| !period.is_empty()),
                )
            });
            crate::command::group_editor_line(view.columns(), &keys, across, &values)
        })
    }

    /// "Read it differently…"'s command
    /// (`crate::command::read_editor_line`): what changed from `from`, the
    /// reading the editor opened on, to `to`, its fields, each the JSON of
    /// a `crate::read::Settings`; null where nothing changed or either
    /// doesn't read. At once, and pure: it reads no file.
    #[wasm_bindgen]
    pub fn read_line(from: String, to: String) -> Option<String> {
        let from: crate::read::Settings = serde_json::from_str(&from).ok()?;
        let to: crate::read::Settings = serde_json::from_str(&to).ok()?;
        crate::command::read_editor_line(&from, &to)
    }

    /// A sheet's "Read it differently…"'s command
    /// (`crate::command::sheet_editor_line`): what changed from `from`, how
    /// the sheet is read now, to `to`, the editor's fields, each the JSON of
    /// a `crate::xlsx::Settings`; null where nothing changed or either
    /// doesn't read. At once, and pure.
    #[wasm_bindgen]
    pub fn sheet_line(from: String, to: String) -> Option<String> {
        let from: crate::xlsx::Settings = serde_json::from_str(&from).ok()?;
        let to: crate::xlsx::Settings = serde_json::from_str(&to).ok()?;
        crate::command::sheet_editor_line(&from, &to)
    }

    /// The group editor's duplicates form's command
    /// (`crate::command::duplicates_editor_line`): `duplicates` of the
    /// columns `keys` (their indices); null with no file open or no
    /// column. At once, as `group_line` is.
    #[wasm_bindgen]
    pub fn duplicates_line(keys: Vec<u32>) -> Option<String> {
        CATALOG.with_borrow(|catalog| {
            let view = &catalog.as_ref()?.view;
            let keys: Vec<usize> = keys.iter().map(|&column| column as usize).collect();
            crate::command::duplicates_editor_line(view.columns(), &keys)
        })
    }

    /// What Enter would do with `text` read whole (`crate::command::verdict`):
    /// an editor's line, made whole, whose refusal is said rather than held
    /// back as the bar's is while its last name is typed. At once.
    #[wasm_bindgen]
    pub fn line_preview(text: String) -> JsValue {
        CATALOG.with_borrow(|catalog| json(&crate::command::verdict(&text, catalog.as_ref())))
    }

    /// The periods column `column` (its index) takes, as a group editor's
    /// key lists them (`crate::group_editor::PeriodWords`): the one its
    /// profiled range suggests first; empty for a column that isn't a date
    /// or a time, or none with no file open. At once.
    #[wasm_bindgen]
    pub fn group_periods(column: u32) -> JsValue {
        CATALOG.with_borrow(|catalog| {
            let Some(catalog) = catalog.as_ref() else {
                return JsValue::NULL;
            };
            let Some(info) = catalog.view.columns().get(column as usize) else {
                return JsValue::NULL;
            };
            let span = catalog.spans.get(&info.name).copied();
            json(&crate::group_editor::periods(info, span))
        })
    }

    /// The group editor's words (`crate::group_editor::EditorWords`): its
    /// count's row, its values' functions, and what it reads, `rows` the
    /// rows in view where they're counted. At once.
    #[wasm_bindgen]
    pub fn group_words(rows: Option<f64>, view: String) -> JsValue {
        json(&crate::group_editor::EditorWords::of(
            rows.filter(|rows| rows.is_finite() && *rows >= 0.0)
                .map(|rows| rows as u64),
            &view,
        ))
    }

    /// The group editor's Pivot field's line while its values are read
    /// (`crate::group_editor::spread_reading`): column `across` (its
    /// index) by `period` (empty or left out for none), with what the
    /// profile already counts of it in the rows in view, never for a
    /// period. Null with no file open or no such column or period. At
    /// once; the read itself is [`spread_values`].
    #[wasm_bindgen]
    pub fn spread_words(across: u32, period: Option<String>) -> JsValue {
        CATALOG.with_borrow(|catalog| {
            let Some(info) = catalog
                .as_ref()
                .and_then(|catalog| catalog.view.columns().get(across as usize))
            else {
                return JsValue::NULL;
            };
            let period = match period.as_deref().filter(|period| !period.is_empty()) {
                Some(period) => match crate::group::Period::read(period) {
                    Some(period) => Some(period),
                    None => return JsValue::NULL,
                },
                None => None,
            };
            let known = match period {
                Some(_) => None,
                None => DISTINCTS.with_borrow(|distincts| distincts.get(&info.name).copied()),
            };
            json(&crate::group_editor::spread_reading(
                &crate::group::spread_name(info, period),
                known,
            ))
        })
    }

    /// The group editor's read of its Pivot field's values, `line` the
    /// command its fields make: a promise of the field's line once they're
    /// read (`crate::group_editor::SpreadLine`: the columns the pivot
    /// will make), or null for a line that makes no pivot, with DuckDB
    /// down, or once another is asked or [`spread_cancel`] is called. One
    /// at a time; the press never waits for it.
    #[wasm_bindgen]
    pub fn spread_values(line: String) -> js_sys::Promise {
        let (answer, answered) = futures::channel::oneshot::channel();
        send(on_workbench(move |workbench, _, cx| {
            workbench.spread_values(&line, answer, cx)
        }));
        wasm_bindgen_futures::future_to_promise(async move {
            Ok(match answered.await {
                Ok(Some(line)) => json(&line),
                _ => JsValue::NULL,
            })
        })
    }

    /// The editor's read of the values is no longer wanted: canceled in
    /// DuckDB.
    #[wasm_bindgen]
    pub fn spread_cancel() {
        send(on_workbench(|workbench, _, _| {
            workbench.cancel_spread_values();
        }));
    }

    /// The filter editor's bars: for each of the profile's bins of column
    /// `column` (its index), 1 where the filter `op` `values` (as typed)
    /// keeps some of it, else 0 (`crate::preview::keeps`); null with no
    /// bins read of the rows in view, or nothing yet to mark. At once, as
    /// `filter_line` is: nothing is queried as the visitor types.
    #[wasm_bindgen]
    pub fn filter_bins(column: u32, op: String, values: Vec<String>) -> Option<Vec<u8>> {
        CATALOG.with_borrow(|catalog| {
            let catalog = catalog.as_ref()?;
            let info = catalog.view.columns().get(column as usize)?;
            let span = *catalog.spans.get(&info.name)?;
            let keeps = crate::preview::keeps(info, &op, &values, span)?;
            Some(keeps.into_iter().map(u8::from).collect())
        })
    }

    /// The Row tab's row no longer wanted (another selected, or the tab
    /// closed): its reads are canceled, one held for the press unread.
    #[wasm_bindgen]
    pub fn row_let_go() {
        send(on_workbench(|workbench, _, cx| workbench.let_go_row(cx)));
    }

    /// Row `row`'s values (0-based), for the Row tab: a promise of
    /// `crate::row::RowValues`, or null with no file open, no such row, or
    /// its read failed. From the page the table holds when it's loaded, else
    /// read alone. Its nested values' read is begun with it, the one before
    /// canceled (`Workbench::show_row`): [`row_nested`] answers them.
    #[wasm_bindgen]
    pub fn row(row: f64) -> js_sys::Promise {
        let (answer, answered) = futures::channel::oneshot::channel();
        // A row's number is whole and not negative; anything else is no row.
        if row.is_finite() && row >= 0.0 && row.fract() == 0.0 {
            send(on_workbench(move |workbench, _, cx| {
                workbench.show_row(row as u64, answer, cx)
            }));
        } else {
            let _ = answer.send(None);
        }
        wasm_bindgen_futures::future_to_promise(async move {
            Ok(match answered.await {
                Ok(Some(values)) => json(&values),
                _ => JsValue::NULL,
            })
        })
    }

    /// A grouped view's row `row` (0-based) of the rows named `rows` (the
    /// press's, `Press::rows`) as its cell menu's "Show rows", pressed on
    /// column `column` (its index): a promise of
    /// `crate::group::CellRows` (the command a click runs, the item's
    /// words, and for a pivot's spread cell its head and what the click
    /// opens or shows, `Workbench::say_opens`), or null in a view of
    /// rows, past its rows, on rows changed since the press, or its read
    /// failed.
    #[wasm_bindgen]
    pub fn group_rows(rows: String, row: f64, column: u32) -> js_sys::Promise {
        let (answer, answered) = futures::channel::oneshot::channel();
        if row.is_finite() && row >= 0.0 && row.fract() == 0.0 {
            send(on_workbench(move |workbench, _, cx| {
                workbench.group_rows(rows, row as u64, column as usize, answer, cx)
            }));
        } else {
            let _ = answer.send(None);
        }
        wasm_bindgen_futures::future_to_promise(async move {
            Ok(match answered.await {
                Ok(Some(rows)) => json(&rows),
                _ => JsValue::NULL,
            })
        })
    }

    /// The Row tab's nested values of row `row` of the rows named `rows`
    /// (`RowValues::rows`), read whole: a promise of
    /// `crate::nested::whole::NestedValues`, once their read is in, or null
    /// where the tab's row is another by then.
    #[wasm_bindgen]
    pub fn row_nested(rows: String, row: f64) -> js_sys::Promise {
        let (answer, answered) = futures::channel::oneshot::channel();
        send(on_workbench(move |workbench, _, _| {
            workbench.nested_values(&rows, row as u64, answer)
        }));
        json_of(answered)
    }

    /// The press under a nested value that has no tree
    /// (`crate::nested::whole::Press`), its `bytes` given back with it, or
    /// none for "Try again": a promise as [`row_nested`]'s, of the values
    /// then.
    #[wasm_bindgen]
    pub fn row_nested_read(rows: String, row: f64, bytes: Option<f64>) -> js_sys::Promise {
        let (answer, answered) = futures::channel::oneshot::channel();
        send(on_workbench(move |workbench, _, cx| {
            let bytes = bytes.map(|bytes| bytes as u64);
            workbench.read_nested(&rows, row as u64, bytes, answer, cx)
        }));
        json_of(answered)
    }

    /// A level of the Row tab's tree of column `column` (its index), at
    /// `path` (its steps as JSON, `crate::nested::tree::Step`): its first
    /// lines, or the next after the `have` the page has. A promise of
    /// `crate::nested::tree::Level`, or null with no such level.
    #[wasm_bindgen]
    pub fn nested_level(
        rows: String,
        row: f64,
        column: u32,
        path: String,
        have: u32,
    ) -> js_sys::Promise {
        let (answer, answered) = futures::channel::oneshot::channel();
        match serde_json::from_str::<Vec<crate::nested::tree::Step>>(&path) {
            Ok(path) => send(on_workbench(move |workbench, _, _| {
                let (row, column, have) = (row as u64, column as usize, have as usize);
                let _ = answer.send(workbench.nested_level(&rows, row, column, &path, have));
            })),
            Err(_) => refuse("nested_level", "path", &path),
        }
        json_of(answered)
    }

    /// A long text in the Row tab's tree of column `column` (its index), at
    /// `path` as [`nested_level`]'s: a promise of
    /// `crate::nested::whole::LongText`, or null with no such text.
    #[wasm_bindgen]
    pub fn nested_text(rows: String, row: f64, column: u32, path: String) -> js_sys::Promise {
        let (answer, answered) = futures::channel::oneshot::channel();
        match serde_json::from_str::<Vec<crate::nested::tree::Step>>(&path) {
            Ok(path) => send(on_workbench(move |workbench, _, _| {
                let (row, column) = (row as u64, column as usize);
                let _ = answer.send(workbench.nested_text(&rows, row, column, &path));
            })),
            Err(_) => refuse("nested_text", "path", &path),
        }
        json_of(answered)
    }

    /// A promise of what `answered` brings, as the page reads it; null for
    /// nothing, or where the workbench let it go.
    fn json_of<T: serde::Serialize + 'static>(
        answered: futures::channel::oneshot::Receiver<Option<T>>,
    ) -> js_sys::Promise {
        wasm_bindgen_futures::future_to_promise(async move {
            Ok(match answered.await {
                Ok(Some(value)) => json(&value),
                _ => JsValue::NULL,
            })
        })
    }

    /// What the Row tab's copy buttons write (`Workbench::copy_row`):
    /// column `column`'s whole value (its index), a nested one as JSON where
    /// the tab has its tree, waited for while it reads, or with none the whole
    /// row as a header line and a line of values, of row `row` of the rows
    /// named `rows` (the Row tab's values', `RowValues::rows`). A promise
    /// of the text, or null with no file open, no such row or column, rows
    /// changed since, or its read failed.
    /// The page opens the clipboard's write before calling, in its press's
    /// task, and hands it this promise.
    #[wasm_bindgen]
    pub fn row_text(rows: String, row: f64, column: Option<u32>) -> js_sys::Promise {
        let (answer, answered) = futures::channel::oneshot::channel();
        if row.is_finite() && row >= 0.0 && row.fract() == 0.0 {
            send(on_workbench(move |workbench, _, cx| {
                let column = column.map(|column| column as usize);
                workbench.copy_row(&rows, row as u64, column, answer, cx)
            }));
        } else {
            let _ = answer.send(None);
        }
        wasm_bindgen_futures::future_to_promise(async move {
            let text: Option<String> = answered.await.ok().flatten();
            Ok(text.map_or(JsValue::NULL, |text| JsValue::from_str(&text)))
        })
    }

    /// The Row tab's Previous row and Next row: the table's selection made
    /// cell `row` (0-based) of column `column` (its index), and scrolled
    /// into view. Focus stays on the page.
    #[wasm_bindgen]
    pub fn select(row: f64, column: u32) {
        if !(row.is_finite() && row >= 0.0 && row.fract() == 0.0) {
            return;
        }
        send(on_workbench(move |workbench, _, cx| {
            workbench.select_cell(row as u64, column as usize, cx)
        }));
    }

    /// The active cell scrolled back into view: the page opened the right
    /// panel over the table for its row, and the canvas is narrower
    /// (`Workbench::show_active`).
    #[wasm_bindgen]
    pub fn show_active() {
        send(on_workbench(|workbench, _, cx| workbench.show_active(cx)));
    }

    /// A cell's menu's "Focus row in panel": cell `row` (0-based) of column
    /// `column` (its index) selected alone, then its row opened with focus
    /// at its field (an `open` press, after the frame carrying the
    /// selection: `Workbench::open_row_at`), the row named under `rows`
    /// (the press's): refused in the notice where they changed since.
    #[wasm_bindgen]
    pub fn open_row(rows: String, row: f64, column: u32) {
        if !(row.is_finite() && row >= 0.0 && row.fract() == 0.0) {
            return;
        }
        send(on_workbench(move |workbench, _, cx| {
            workbench.open_row_at(&rows, row as u64, column as usize, cx)
        }));
    }

    /// A cell's menu's or a Row tab field's "Keep rows with this value"
    /// (`keep`) or "Leave out rows with this value": row `row`'s whole
    /// value of column `column` (its index), read from the page the table
    /// holds or one row's query, the row named under `rows` (the press's,
    /// or the Row tab's values'), its filter run as a click's command
    /// (`Workbench::keep_value`). Rows changed since are refused in the
    /// notice, and a read that fails does nothing; the command's own
    /// refusal (a value its column's type can't be filtered on) is said
    /// as any click's is.
    #[wasm_bindgen]
    pub fn keep_value(rows: String, row: f64, column: u32, keep: bool) {
        if !(row.is_finite() && row >= 0.0 && row.fract() == 0.0) {
            return;
        }
        let (answer, answered) = futures::channel::oneshot::channel();
        send(on_workbench(move |workbench, _, cx| {
            workbench.keep_value(rows, row as u64, column as usize, keep, answer, cx)
        }));
        wasm_bindgen_futures::spawn_local(async move {
            if let Ok(Some(line)) = answered.await {
                command(line, "click".into());
            }
        });
    }

    /// Runs `call` now, in the task that called: a DOM event's, never
    /// inside GPUI's own update (the page calls in only from its events,
    /// which never run inside one). For a call that must run while the
    /// browser still counts the press as a gesture: the clipboard's write
    /// opens in the task that asked (`tall_table_bridge::clipboard`).
    fn send_now(call: Call) {
        LINK.with_borrow(|link| match link {
            None => PENDING.with_borrow_mut(|pending| pending.push(call)),
            Some(Link {
                workbench,
                window,
                cx,
            }) => {
                let mut app = cx.clone();
                let _ = window.update(&mut app, |_, window, cx| {
                    call(workbench, window, cx);
                    window.refresh();
                });
            }
        });
    }

    /// A cell's menu's Copy: the table's selection copied, as Cmd/Ctrl+C
    /// copies it, run in the press's own task so the clipboard's write
    /// still counts as its gesture.
    #[wasm_bindgen]
    pub fn copy() {
        send_now(on_workbench(|workbench, window, cx| {
            workbench.copy_selection(window, cx)
        }));
    }

    /// Share's "Copy as SQL", at once, so the page writes the clipboard in
    /// the press's own task: the shown view as SQL text
    /// (`Workbench::view_sql`), `{ sql }`, or `{ refused }` with the
    /// reason; null before the first frame.
    #[wasm_bindgen]
    pub fn view_sql() -> JsValue {
        use super::ViewSql as Answer;
        LINK.with_borrow(|link| {
            let Some(Link {
                workbench,
                window,
                cx,
            }) = link
            else {
                return JsValue::NULL;
            };
            let mut app = cx.clone();
            window
                .update(&mut app, |_, _, cx| {
                    let workbench = workbench.upgrade()?;
                    Some(match workbench.read(cx).view_sql(cx) {
                        Ok(sql) => Answer::Sql(sql),
                        Err(why) => Answer::Refused(why),
                    })
                })
                .ok()
                .flatten()
                .map_or(JsValue::NULL, |answer| json(&answer))
        })
    }

    /// "Copy context", at once, so the page writes the clipboard in the
    /// press's own task (Share's two items, the sentence's answer): the view
    /// in front's context, with sample rows where `cells`, written from what
    /// the workbench holds and sending nothing (`Workbench::context`), its
    /// first line naming the instructions at the page's origin; or
    /// `{ refused }` with no file open. Null before the first frame.
    #[wasm_bindgen]
    pub fn context(cells: bool) -> JsValue {
        use super::ContextCopy as Answer;
        let instructions = format!("{}{}", page_origin(), crate::instructions::PATH);
        LINK.with_borrow(|link| {
            let Some(Link {
                workbench,
                window,
                cx,
            }) = link
            else {
                return JsValue::NULL;
            };
            let mut app = cx.clone();
            window
                .update(&mut app, |_, _, cx| {
                    let workbench = workbench.upgrade()?;
                    Some(workbench.update(cx, |workbench, cx| {
                        match workbench.context(cells, &instructions, cx) {
                            Ok(context) => Answer::Context {
                                confirmation: context.confirmation(),
                                text: context.text,
                                unwritten: crate::instructions::context::UNWRITTEN.into(),
                            },
                            Err(why) => Answer::Refused(why),
                        }
                    }))
                })
                .ok()
                .flatten()
                .map_or(JsValue::NULL, |answer| json(&answer))
        })
    }

    /// The clipboard took the context `context` last answered with: a
    /// column written as its number names the columns it listed from now
    /// (`Workbench::context_copied`), at once, so completion reads it
    /// before the next paste. Never called for a refused copy.
    #[wasm_bindgen]
    pub fn context_copied() {
        send_now(on_workbench(|workbench, _, cx| {
            workbench.context_copied(cx)
        }));
    }

    /// "Copy link" in Share: the view in front's link, for the page to
    /// copy in the press's own task, with what to say once it lands
    /// (`confirmation`) or the clipboard refuses it (`unwritten`); or
    /// `{ refused }`, why the view has none (past the link's limit). It
    /// reads no rows: it copies while a view's rows build or a CSV loads.
    /// Null before the app is up.
    #[wasm_bindgen]
    pub fn copy_link() -> JsValue {
        use super::LinkCopy as Answer;
        LINK.with_borrow(|link| {
            let Some(Link {
                workbench,
                window,
                cx,
            }) = link
            else {
                return JsValue::NULL;
            };
            let mut app = cx.clone();
            window
                .update(&mut app, |_, _, cx| {
                    let workbench = workbench.upgrade()?;
                    let workbench = workbench.read(cx);
                    Some(match workbench.copy_link() {
                        Ok(text) => Answer::Link {
                            text,
                            confirmation: workbench.link_copied().into(),
                            unwritten: crate::written::link::UNWRITTEN.into(),
                        },
                        Err(why) => Answer::Refused(why),
                    })
                })
                .ok()
                .flatten()
                .map_or(JsValue::NULL, |answer| json(&answer))
        })
    }

    /// The notice's "Open the view": a view's link offered over the open
    /// file, checked against it and opened.
    #[wasm_bindgen]
    pub fn link_take() {
        send(on_workbench(move |workbench, window, cx| {
            workbench.link_take(window, cx)
        }));
    }

    /// "Dismiss the link" on the first screen's block, Escape there, or
    /// the offer's ×: the link let go, and the first screen as ever.
    #[wasm_bindgen]
    pub fn link_dismiss() {
        send(on_workbench(|workbench, _, cx| workbench.link_dismiss(cx)));
    }

    /// The page's origin (`location.origin`), empty where there's none.
    fn page_origin() -> String {
        js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("location"))
            .and_then(|location| js_sys::Reflect::get(&location, &JsValue::from_str("origin")))
            .ok()
            .and_then(|origin| origin.as_string())
            .unwrap_or_default()
    }

    /// A column's menu's "Fit to its values": column `column` (its index)
    /// fitted as a double-click on its header's edge fits it. Its width
    /// comes back as the table's own change, an entry in the log.
    #[wasm_bindgen]
    pub fn fit(column: u32) {
        send(on_workbench(move |workbench, window, cx| {
            workbench.fit_column(column as usize, window, cx)
        }));
    }

    /// The shown pivot's shade: its cells filled by their size, or not
    /// (`Workbench::set_shade`). An entry in the log, as a drag is.
    #[wasm_bindgen]
    pub fn set_shade(on: bool) {
        send(on_workbench(move |workbench, _, cx| {
            workbench.set_shade(on, cx)
        }));
    }

    /// Find's bar's text as typed: the table's highlight, and the count of
    /// its matches; empty (find closed) is no find.
    #[wasm_bindgen]
    pub fn find(term: String) {
        send(on_workbench(move |workbench, _, cx| {
            workbench.set_find(term, cx)
        }));
    }

    /// The columns whose profiles are read, by name: the panel's open
    /// column and the filter editor's. None closes every profile.
    #[wasm_bindgen]
    pub fn profile(columns: Vec<String>) {
        send(on_workbench(move |workbench, _, cx| {
            workbench.ask_profiles(columns, cx)
        }));
    }

    /// Find's Enter and Next match (`backward`: Shift+Enter, Previous
    /// match): the table steps, and the match's cell is selected.
    #[wasm_bindgen]
    pub fn find_step(backward: bool) {
        send(on_workbench(move |workbench, _, cx| {
            workbench.find_step(backward, cx)
        }));
    }

    /// Escape in the bar while a catalog entry's question is out: it's
    /// canceled, in DuckDB and in its log entry.
    #[wasm_bindgen]
    pub fn cancel_question() {
        send(on_workbench(|workbench, _, cx| {
            workbench.cancel_question();
            cx.notify();
        }));
    }

    /// The log's way back on entry `entry`.
    #[wasm_bindgen]
    pub fn back_to(entry: u32) {
        send(on_workbench(move |workbench, window, cx| {
            workbench.back_to(entry, window, cx)
        }));
    }

    /// The views list's row: view `id` shown.
    #[wasm_bindgen]
    pub fn view_show(id: u32) {
        send(on_workbench(move |workbench, window, cx| {
            workbench.clear_click_notice();
            workbench.switch_view(id, window, cx);
        }));
    }

    /// The views list's rename, in the row: view `id` named `name`.
    #[wasm_bindgen]
    pub fn view_rename(id: u32, name: String) {
        send(on_workbench(move |workbench, _, cx| {
            workbench.rename_view(id, &name, cx)
        }));
    }

    /// The views list's duplicate of view `id`, shown.
    #[wasm_bindgen]
    pub fn view_duplicate(id: u32) {
        send(on_workbench(move |workbench, window, cx| {
            workbench.duplicate_view(id, window, cx)
        }));
    }

    /// The views list's "+": a new view of all rows, shown.
    #[wasm_bindgen]
    pub fn view_new() {
        send(on_workbench(|workbench, window, cx| {
            workbench.new_rows_view(window, cx)
        }));
    }

    /// The views list's close of view `id`.
    #[wasm_bindgen]
    pub fn view_close(id: u32) {
        send(on_workbench(move |workbench, window, cx| {
            workbench.close_view_asked(id, window, cx)
        }));
    }

    /// The views list's Close all: every view but All rows.
    #[wasm_bindgen]
    pub fn view_close_all() {
        send(on_workbench(|workbench, window, cx| {
            workbench.close_all_views(window, cx)
        }));
    }

    /// The Engine tab opened: DuckDB's memory read again
    /// (`crate::holds`), the frame carrying it once it answers.
    #[wasm_bindgen]
    pub fn holds_read() {
        send(on_workbench(|workbench, _, cx| workbench.read_holds(cx)));
    }

    /// A row's menu's Move up (`up`) or Move down of view `id`.
    #[wasm_bindgen]
    pub fn view_move(id: u32, up: bool) {
        send(on_workbench(move |workbench, _, cx| {
            workbench.move_view(id, up, cx)
        }));
    }

    /// A row of the left panel's list dragged and dropped at place `to`
    /// (All rows stays first: a place above it is the first under it).
    #[wasm_bindgen]
    pub fn view_move_to(id: u32, to: u32) {
        send(on_workbench(move |workbench, _, cx| {
            workbench.move_view_to(id, to as usize, cx)
        }));
    }

    /// A waiting chip's ×, `sort` (the one the page draws): its build
    /// stopped, the view given back what its rows show
    /// (`Workbench::stop_chip`). A chip at rest sends its own command
    /// instead. Any other word is refused.
    #[wasm_bindgen]
    pub fn stop_chip(chip: String) {
        if chip != "sort" {
            return refuse("stop_chip", "chip", &chip);
        }
        send(on_workbench(move |workbench, _, cx| {
            workbench.stop_chip(&chip, cx)
        }));
    }

    /// A waiting filter's row's Stop in the filters' list, the filter named
    /// by its `line`: that filter alone stopped, the rest's index built
    /// again (`Workbench::stop_one_filter`).
    #[wasm_bindgen]
    pub fn stop_filter(line: String) {
        send(on_workbench(move |workbench, _, cx| {
            workbench.stop_one_filter(&line, cx)
        }));
    }

    /// A task's Stop: task `id` canceled, a new view's closed with it.
    #[wasm_bindgen]
    pub fn task_stop(id: u32) {
        send(on_workbench(move |workbench, window, cx| {
            workbench.stop_task(id, window, cx)
        }));
    }

    /// The log's "Save again" on export entry `entry`: its kept copy
    /// downloaded once more. Run at once, in the press's task.
    #[wasm_bindgen]
    pub fn export_save_again(entry: u32) {
        send_now(on_workbench(move |workbench, _, cx| {
            workbench.export_save_again(entry, cx)
        }));
    }

    /// The Connections section's Remove of stored file `file` (its name in
    /// the storage's export directory): this tab's kept copy goes through
    /// its export's machine, another tab's is removed by the page.
    #[wasm_bindgen]
    pub fn remove_kept(file: String) {
        send(on_workbench(move |workbench, _, cx| {
            workbench.remove_kept(file, cx)
        }));
    }

    /// The answer to "An export is being written. Stop it?", asked before
    /// a step that would stop it (`undo` of its view's opening, a drop):
    /// `stop` stops it and takes the step; else the step is dropped.
    #[wasm_bindgen]
    pub fn export_stop_answer(stop: bool) {
        send(on_workbench(move |workbench, window, cx| {
            workbench.export_stop_answer(stop, window, cx)
        }));
    }

    /// An ask's press names it: the ledger's id, and the bytes drawn
    /// (whole numbers, as the frame published them; `u64::MAX`, past
    /// what a number holds exactly, comes back as itself).
    fn named(ask: f64, shown: f64) -> crate::task::AskRef {
        crate::task::AskRef {
            ask: ask as u64,
            bytes: shown as u64,
        }
    }

    /// A press in the ask in the table's place on ask `ask`, drawn with
    /// `shown` bytes: "Scroll freely" (`view`) or "This screen". A press
    /// on an ask that's gone, or whose figure changed, changes nothing.
    #[wasm_bindgen]
    pub fn allow_rows(ask: f64, shown: f64, view: bool) {
        let pressed = named(ask, shown);
        send(on_workbench(move |workbench, _, cx| {
            workbench.allow_rows(pressed, view, cx)
        }));
    }

    /// The answer to a remote file's step asked before it fetches past the
    /// line (the notice's "Read 318 MB") on ask `ask`, drawn with `shown`
    /// bytes: `read` runs it; else it's stopped, as its task's Stop does,
    /// or a question dropped. A press on an ask the notice no longer
    /// draws changes nothing.
    #[wasm_bindgen]
    pub fn fetch_answer(ask: f64, shown: f64, read: bool) {
        let pressed = named(ask, shown);
        send(on_workbench(move |workbench, window, cx| {
            workbench.fetch_answer(pressed, read, window, cx)
        }));
    }

    /// The profile's press on column `column`'s stage asked before it
    /// fetches of a remote file ("Read 116 MB", in its panel), on ask
    /// `ask` drawn with `shown` bytes.
    #[wasm_bindgen]
    pub fn profile_fetch(column: String, ask: f64, shown: f64) {
        let pressed = named(ask, shown);
        send(on_workbench(move |workbench, _, cx| {
            workbench.profile_allow(&column, pressed, cx)
        }));
    }

    /// The readout's press on a summary asked before it fetches of a
    /// remote file ("Read 116 MB", at the status bar's end), on ask `ask`
    /// drawn with `shown` bytes.
    #[wasm_bindgen]
    pub fn summary_fetch(ask: f64, shown: f64) {
        let pressed = named(ask, shown);
        send(on_workbench(move |workbench, _, cx| {
            workbench.summary_allow(pressed, cx)
        }));
    }

    /// A task's own press in the task list, asked before it fetches of a
    /// remote file ("Read about 74 MB"), on ask `ask` drawn with `shown`
    /// bytes: it takes its turn.
    #[wasm_bindgen]
    pub fn task_allow(id: u32, ask: f64, shown: f64) {
        let pressed = named(ask, shown);
        send(on_workbench(move |workbench, _, cx| {
            workbench.task_pressed(id, pressed, cx)
        }));
    }

    /// What the page counted of its connections (`web/src/trust.ts`'s
    /// `PageCounts`, as JSON), at most once a frame: kept for the
    /// Connections section (`crate::trust`). Counts that don't read by
    /// their keys are refused, nothing kept.
    #[wasm_bindgen]
    pub fn page_counts(json: String) {
        let counts: crate::trust::Counts = match serde_json::from_str(&json) {
            Ok(counts) => counts,
            Err(error) => {
                return web_sys::console::error_1(&JsValue::from_str(&format!(
                    "tycho: page_counts refused its counts: {error}"
                )));
            }
        };
        send(on_workbench(move |workbench, _, cx| {
            workbench.take_counts(counts, cx)
        }));
    }

    /// The page's storage under Tycho's prefix, read after the first frame
    /// (`web/src/frame/kept.ts`): `[key, text]` pairs as JSON, read whole,
    /// each entry checked by the crate's one reader
    /// (`crate::written::entry::list`). Pairs that don't read as such are
    /// refused, nothing kept.
    #[wasm_bindgen]
    pub fn kept_list(json: String) {
        let stored: Vec<(String, String)> = match serde_json::from_str(&json) {
            Ok(stored) => stored,
            Err(error) => {
                return web_sys::console::error_1(&JsValue::from_str(&format!(
                    "tycho: kept_list refused its pairs: {error}"
                )));
            }
        };
        send(on_workbench(move |workbench, _, cx| {
            workbench.kept_list(stored, cx)
        }));
    }

    /// The keep row's switch, pressed: on keeps the open file's views, off
    /// forgets them at once.
    #[wasm_bindgen]
    pub fn keep_views(on: bool) {
        send(on_workbench(move |workbench, _, cx| {
            workbench.keep_views(on, cx)
        }));
    }

    /// A kept file's Forget, by its key: only one the kept list holds.
    #[wasm_bindgen]
    pub fn kept_forget(key: String) {
        send(on_workbench(move |workbench, _, cx| {
            workbench.kept_forget(key, cx)
        }));
    }

    /// "Forget everything": every kept file, the settings, and a newer
    /// Tycho's.
    #[wasm_bindgen]
    pub fn kept_forget_all() {
        send(on_workbench(move |workbench, _, cx| {
            workbench.kept_forget_all(cx)
        }));
    }

    /// The notice's "Forget it": the kept views this file doesn't fit.
    #[wasm_bindgen]
    pub fn kept_forget_unopened() {
        send(on_workbench(move |workbench, _, cx| {
            workbench.kept_forget_unopened(cx)
        }));
    }

    /// Another tab wrote under Tycho's prefix (the page's `storage` event,
    /// `web/src/frame/kept.ts`): `text` stored under `key` now, or none
    /// where it was removed. The crate reads it as it reads any kept text.
    #[wasm_bindgen]
    pub fn kept_heard(key: String, text: Option<String>) {
        send(on_workbench(move |workbench, window, cx| {
            workbench.kept_heard(key, text, window, cx)
        }));
    }

    /// The notice's "Show that version": the view shown takes the change
    /// another tab made to it.
    #[wasm_bindgen]
    pub fn kept_show_held() {
        send(on_workbench(move |workbench, window, cx| {
            workbench.kept_show_held(window, cx)
        }));
    }

    /// The tab is hidden or left: what's due of the kept views written
    /// now, in this task, since a later one may never run.
    #[wasm_bindgen]
    pub fn kept_flush() {
        send_now(on_workbench(move |workbench, _, cx| {
            workbench.kept_flush(cx)
        }));
    }

    /// A setting the visitor changed (the theme, the density, a panel),
    /// stored with no switch: `name` and `value` refused unless the crate
    /// knows them (`crate::written::keep::setting`).
    #[wasm_bindgen]
    pub fn set_setting(name: String, value: String) {
        if crate::written::keep::setting(&mut Default::default(), &name, &value).is_none() {
            return refuse("set_setting", "setting", &format!("{name}={value}"));
        }
        send(on_workbench(move |workbench, _, _| {
            workbench.kept_setting(|settings| {
                crate::written::keep::setting(settings, &name, &value);
            })
        }));
    }

    /// Share's menu opened: the storage's room read again for its lines.
    #[wasm_bindgen]
    pub fn export_room() {
        send(on_workbench(move |workbench, _, cx| {
            workbench.read_room(cx)
        }));
    }

    /// The first screen's sample row, pressed at `at`.
    #[wasm_bindgen]
    pub fn open_sample(at: f64) {
        send(on_workbench(move |workbench, _, cx| {
            workbench.open_sample(at, cx)
        }));
    }

    /// The status bar's Retry, after the engine failed to load, stopped
    /// with no file to recover, or went silent as it started: an event of
    /// the file's recovery, which starts the engine, a silent one stopped
    /// first (`crate::recovery`).
    #[wasm_bindgen]
    pub fn retry_engine() {
        send(on_workbench(|workbench, _, cx| {
            workbench.recover(crate::recovery::Event::Retry, cx)
        }));
    }

    /// The Engine tab's "Restart DuckDB", confirmed in place.
    #[wasm_bindgen]
    pub fn restart_engine() {
        send(on_workbench(|workbench, _, cx| {
            workbench.recover(crate::recovery::Event::Restart, cx)
        }));
    }

    /// The offer's "Read it again": a file slow to open, read again.
    #[wasm_bindgen]
    pub fn read_again() {
        send(on_workbench(|workbench, _, cx| {
            workbench.recover(crate::recovery::Event::ReadAgain, cx)
        }));
    }

    /// Stop, on the haze of a correction's read: the rows read so far
    /// are kept.
    #[wasm_bindgen]
    pub fn stop_read() {
        send(on_workbench(|workbench, _, cx| workbench.stop_reading(cx)));
    }

    /// "Try now", the notice's button while a remote file's host isn't
    /// answering: the file registered again at once.
    #[wasm_bindgen]
    pub fn try_now() {
        send(on_workbench(|workbench, _window, cx| workbench.try_now(cx)));
    }

    /// "Read the whole file", the notice's button after a stopped read.
    #[wasm_bindgen]
    pub fn read_whole() {
        send(on_workbench(|workbench, window, cx| {
            workbench.read_whole(window, cx)
        }));
    }

    /// "Close the file": the offer's, and a slow file's while it's read
    /// again.
    #[wasm_bindgen]
    pub fn close_file() {
        send(on_workbench(|workbench, _, cx| workbench.close_file(cx)));
    }

    /// "Open it as it is now", for a file from a URL that closed as
    /// changed: fetched again (a file from the device is chosen again in
    /// the dialog, the page's own press).
    #[wasm_bindgen]
    pub fn open_now() {
        send(on_workbench(|workbench, _, cx| workbench.open_now(cx)));
    }

    /// "Try again", on the shown view's rows that couldn't be built again.
    #[wasm_bindgen]
    pub fn try_again() {
        send(on_workbench(|workbench, _, cx| workbench.try_again(cx)));
    }

    /// DuckDB's worker stopped (the bridge's `stopped`, told when it
    /// happens): the engine sends the one call that reports it
    /// (`seiza_duckdb::Engine::stop_heard`), so a stop at rest is heard at
    /// rest.
    #[wasm_bindgen]
    pub fn engine_stopped() {
        send(Box::new(|_, _, cx| {
            cx.global::<seiza_duckdb::Engine>().stop_heard();
        }));
    }

    /// How many of the ledger's `Read`s live now: the page's host asks it,
    /// while measuring, as a query that names the remote file is sent
    /// (`web/src/main.ts`, the probe of ungranted queries;
    /// `crate::consent::Read`). Read at once, never queued: it answers for
    /// the moment of the send.
    #[wasm_bindgen]
    pub fn live_reads() -> u32 {
        u32::try_from(crate::consent::live_reads()).unwrap_or(u32::MAX)
    }

    /// The page's theme changed (its toggle, or the system while it
    /// follows it).
    #[wasm_bindgen]
    pub fn set_theme(dark: bool) {
        send(Box::new(move |_, _, cx| crate::theme::apply(dark, cx)));
    }

    /// The table's density, `comfortable` or `compact`, for every view's
    /// table and every file's until a reload: the page sends Comfortable
    /// while it's a phone's width (`crate::table::Density`).
    #[wasm_bindgen]
    pub fn set_density(name: String) {
        let Some(density) = crate::table::Density::named(&name) else {
            return refuse("set_density", "name", &name);
        };
        send(on_workbench(move |workbench, _, cx| {
            workbench.set_density(density, cx);
        }));
    }

    /// The perf panel's key: the page takes it wherever focus is
    /// (`web/src/frame/core.ts`), so the panel's own binding never runs too.
    #[wasm_bindgen]
    pub fn toggle_perf() {
        send(Box::new(|_, _, cx| seiza::perf::toggle(cx)));
    }
}

#[cfg(target_family = "wasm")]
pub use web::{first_theme, set_catalog, set_distincts, set_sink};

#[cfg(test)]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use seiza_duckdb::sql::ColumnInfo;

    #[test]
    fn a_silent_start_is_still_loading_and_offers_retry() {
        // The page draws Retry from `retry` and never as an engine that is
        // down, which `failed` and `stopped` are.
        assert_eq!(
            EngineView::silent(),
            EngineView {
                state: "loading",
                text: "DuckDB is taking long to start".into(),
                retry: true,
            }
        );
    }

    /// A step's `done` answer, its reply `text`, still out or not.
    fn done(text: &str, out: bool) -> Answer {
        Answer {
            seq: 3,
            ask: 2,
            kind: "done",
            text: text.into(),
            steps: vec!["Filter mass_kg".into()],
            error: false,
            values: Vec::new(),
            sentence: None,
            out,
            entry: Some(7),
            notice: None,
        }
    }

    #[test]
    fn a_nested_column_says_its_own_type_and_why_it_has_no_sort() {
        use crate::view::{Controller, SourceKind, SourceView};
        let source = || SourceView {
            kind: SourceKind::Parquet,
            name: "chats.parquet".into(),
            rows: 3,
            read: None,
            sheet: None,
        };
        for (data_type, why) in [
            (
                "VARCHAR[]",
                "\"tags\" holds lists: there's no order to sort them by.",
            ),
            (
                "JSON",
                "\"tags\" is kept as JSON: there's no order to sort it by.",
            ),
        ] {
            let columns = [
                ColumnInfo::new("id", "BIGINT"),
                ColumnInfo::new("tags", data_type),
            ];
            let view = Controller::of_file(source(), &columns);
            let id = ColumnFacts::of(&view, 0);
            assert_eq!((id.kind, id.unsortable), ("number", None));
            let tags = ColumnFacts::of(&view, 1);
            assert_eq!(
                (tags.kind, tags.unsortable.as_deref()),
                ("nested", Some(why))
            );
            // The whole view's refusal is the toolbar's, apart from it.
            let view = view.unsortable("too large".into());
            assert_eq!(ColumnFacts::of(&view, 0).unsortable, None);
        }
    }

    #[test]
    fn the_kept_answer_follows_its_reply_until_it_lands() {
        use crate::log::Reply;
        let rows = Reply::Rows {
            rows: 4_076,
            of: Some(71_431),
            columns: 30,
            groups: false,
        };
        // Still counting: nothing changes, and it stays out.
        let mut answer = done("Counting the rows…", true);
        assert!(!answer.follow(Some(&Reply::Counting)));
        assert_eq!(answer, done("Counting the rows…", true));
        // Its entry gone: nothing changes.
        assert!(!answer.follow(None));
        assert!(answer.out);
        // The count lands: its words, no longer out, the same answer.
        assert!(answer.follow(Some(&rows)));
        assert_eq!(answer.text, "4,076 of 71,431 rows · 30 columns");
        assert!(!answer.out && !answer.error);
        assert_eq!((answer.seq, answer.ask, answer.kind), (3, 2, "done"));
        assert_eq!(answer.steps, ["Filter mass_kg"]);
        // Landed, it's followed no further (a CSV's growth counts again).
        let more = Reply::Rows {
            rows: 5_000,
            of: Some(80_000),
            columns: 30,
            groups: false,
        };
        assert!(!answer.follow(Some(&more)));
        assert_eq!(answer.text, "4,076 of 71,431 rows · 30 columns");
        // A failure lands as a fault.
        let mut failed = done("Counting the rows…", true);
        assert!(failed.follow(Some(&Reply::Error("Couldn't filter: it stopped.".into()))));
        assert_eq!(failed.text, "Couldn't filter: it stopped.");
        assert!(failed.error && !failed.out);
        // An answer not out, or of no entry, is never changed.
        let mut said = done("4,076 of 71,431 rows · 30 columns", false);
        assert!(!said.follow(Some(&more)));
        let mut asking = Answer {
            entry: None,
            ..done("Counting the nulls in \"end_date\"…", true)
        };
        assert!(!asking.follow(Some(&rows)));
        assert!(asking.out);
        // What is out, as the log holds it.
        assert!(Answer::out_reply(&Reply::Counting));
        assert!(Answer::out_reply(&Reply::Asking(
            "Grouping by \"orbit\"…".into()
        )));
        assert!(!Answer::out_reply(&rows));
        assert!(!Answer::out_reply(&Reply::Answer("Done.".into())));
    }

    fn summary(row_groups: Option<u64>, columns: usize) -> FileSummary {
        FileSummary {
            name: "gcat.parquet".into(),
            bytes: Some(35_456_966),
            rows: 71_413,
            row_groups,
            columns: (0..columns)
                .map(|i| ColumnInfo::new(format!("c{i}"), "VARCHAR"))
                .collect(),
            credit: None,
        }
    }

    /// GCAT's shape, in small: a number, text, and a date.
    fn view() -> crate::view::Controller {
        crate::view::Controller::of_file(
            crate::view::SourceView {
                kind: crate::view::SourceKind::Parquet,
                name: "gcat.parquet".into(),
                rows: 71_431,
                read: None,
                sheet: None,
            },
            &[
                ColumnInfo::new("mass_kg", "DOUBLE"),
                ColumnInfo::new("launch site", "VARCHAR"),
                ColumnInfo::new("launch_date", "DATE"),
            ],
        )
    }

    fn filter(
        column: &str,
        op: crate::filter::Op,
        value: serde_json::Value,
    ) -> crate::filter::Filter {
        crate::filter::Filter {
            period: None,
            column: column.into(),
            op,
            value: serde_json::from_value(value).unwrap(),
        }
    }

    /// What a command does to `view`, planned as the bar plans it.
    fn run(line: &str, view: &crate::view::Controller) -> crate::view::Controller {
        use crate::command::{Catalog, Parsed, parse, plan};
        let Parsed::Action { steps, .. } = parse(line) else {
            panic!("{line} isn't an action");
        };
        let catalog = Catalog {
            view: view.clone(),
            loading: false,
            lines: Default::default(),
            spans: Default::default(),
            building: None,
            reading: None,
            export: Default::default(),
            numbered: Default::default(),
            name: "All rows".into(),
            grouped_from: Default::default(),
        };
        plan(&steps, &catalog)
            .unwrap_or_else(|why| panic!("{line}: {why:?}"))
            .view
    }

    #[test]
    fn a_grouped_views_toolbar_says_its_keys_values_and_origin() {
        use crate::group::{Grouping, Key, Period, Summary};
        use crate::view::{Controller, Of};

        let file = view();
        let grouping = Grouping::new(
            vec![
                Key::by("launch_date", Period::Year),
                Key::column("launch site"),
            ],
            vec![Summary::Count, Summary::Sum("mass_kg".into())],
            Vec::new(),
        );
        let columns = grouping.columns(file.columns()).unwrap();
        let mut grouped = Controller::made_of(
            crate::view::SourceView {
                rows: 1_281,
                ..file.view().source
            },
            &columns,
            Of::Grouping(grouping),
        );
        let facts = Tools::of(&grouped, None, None).grouped.unwrap();
        assert_eq!(facts.keys, "launch_date by year · launch site");
        assert_eq!(facts.values, "count · sum (mass_kg)");
        assert_eq!(facts.groups, 1_281);
        // With no filters of its own its every group's rows are its rows.
        assert!(!facts.show_all);
        grouped
            .add_filter(filter("count", crate::filter::Op::Gt, serde_json::json!(1)))
            .unwrap();
        assert!(Tools::of(&grouped, None, None).grouped.unwrap().show_all);
        assert_eq!(Tools::of(&file, None, None).grouped, None);
        assert_eq!(
            Grouped::from_words(Some("All rows"), 1).as_deref(),
            Some("from All rows, 1 filter")
        );
        assert_eq!(
            Grouped::from_words(None, 2).as_deref(),
            Some("from 2 filters")
        );
        assert_eq!(
            Grouped::from_words(Some("by orbit"), 0).as_deref(),
            Some("from by orbit")
        );
        assert_eq!(Grouped::from_words(None, 0), None);
    }

    #[test]
    fn a_pivots_toolbar_says_its_spread_its_value_and_its_shade() {
        use crate::group::{Across, Grouping, Key, Period, Summary, ValuesRead};
        use crate::view::{Controller, Of, Shade};
        use seiza_duckdb::sql::ColumnInfo;

        let file = view();
        let mut source = file.columns().to_vec();
        source.push(ColumnInfo::new("seen", "TIMESTAMP WITH TIME ZONE"));
        source.push(ColumnInfo::new("heard", "TIMESTAMP WITH TIME ZONE"));
        let pivot = |keys: Vec<Key>, across: Across, summaries: Vec<Summary>, of: u64| {
            let mut grouping = Grouping::new(keys, summaries, Vec::new());
            let mut across = across;
            let column = source
                .iter()
                .find(|column| column.name == across.column)
                .unwrap();
            across.take(
                &ValuesRead {
                    values: vec![("2024-01-01".into(), 9), ("2023-01-01".into(), 4)],
                    nulls: 1,
                    of,
                    groups: 3,
                },
                column,
            );
            grouping.across = Some(across);
            let columns = grouping.columns(&source).unwrap();
            let chip = grouping.across_chip(&source);
            let view = Controller::made_of(file.view().source, &columns, Of::Grouping(grouping));
            (view, chip)
        };
        // Every value a column: the spread alone; NULL's column isn't
        // counted among the values over the cap.
        let (mut view, chip) = pivot(
            vec![Key::column("launch site")],
            Across::new("launch_date", Some(Period::Year)),
            vec![Summary::Count],
            2,
        );
        assert_eq!(chip.as_deref(), Some("launch_date by year"));
        let facts = Tools::of(&view, None, None).grouped.unwrap();
        assert_eq!(facts.keys, "launch site");
        assert_eq!(facts.values, "count");
        assert_eq!(facts.shade, Some(true));
        view.set_shade(Shade::None);
        assert_eq!(
            Tools::of(&view, None, None).grouped.unwrap().shade,
            Some(false)
        );
        // A filter of its own offers no "Show all rows": a pivot opens one
        // cell's rows, and the plan refuses `rows all`.
        view.add_filter(filter("count", crate::filter::Op::Gt, serde_json::json!(1)))
            .unwrap();
        assert!(!Tools::of(&view, None, None).grouped.unwrap().show_all);
        let (_, chip) = pivot(
            vec![Key::column("launch site")],
            Across::new("launch_date", Some(Period::Year)),
            vec![Summary::Count],
            402,
        );
        assert_eq!(chip.as_deref(), Some("launch_date by year · 2 of 402"));
        // A zoned timestamp says UTC, as a key and as the spread; a value
        // that isn't the count is said after it.
        let (view, chip) = pivot(
            vec![Key::by("heard", Period::Hour)],
            Across::new("seen", Some(Period::Year)),
            vec![Summary::Sum("mass_kg".into())],
            2,
        );
        assert_eq!(chip.as_deref(), Some("seen by year, UTC"));
        let facts = Tools::of(&view, None, None).grouped.unwrap();
        assert_eq!(facts.keys, "heard by hour, UTC");
        assert_eq!(facts.values, "count · sum (mass_kg)");
        // Its values not read yet: its spread said, no switch to draw (it
        // has no cells to shade, and `set_shade` does nothing).
        let mut unread = Grouping::new(vec![Key::column("launch site")], Vec::new(), Vec::new());
        unread.across = Some(Across::new("launch_date", Some(Period::Year)));
        let columns = unread.columns(&source).unwrap();
        let opening = Controller::made_of(file.view().source, &columns, Of::Grouping(unread));
        let facts = Tools::of(&opening, None, None).grouped.unwrap();
        assert_eq!(
            (facts.across.as_deref(), facts.shade),
            (Some("launch_date by year"), None)
        );
        // A grouping has neither.
        let grouping = Grouping::new(vec![Key::column("launch site")], Vec::new(), Vec::new());
        let columns = grouping.columns(&source).unwrap();
        let grouped = Controller::made_of(file.view().source, &columns, Of::Grouping(grouping));
        let facts = Tools::of(&grouped, None, None).grouped.unwrap();
        assert_eq!((facts.across, facts.shade), (None, None));
        // Neither is grouped again; the file's rows are.
        assert!(!Tools::of(&grouped, None, None).groupable);
        assert!(!Tools::of(&view, None, None).groupable);
        assert!(Tools::of(&file, None, None).groupable);
    }

    #[test]
    fn the_toolbar_reads_the_view() {
        use crate::filter::{Direction, Op};
        let mut view = view();
        // Nothing applied: the default, but that the file's rows group.
        assert_eq!(
            Tools::of(&view, None, None),
            Tools {
                groupable: true,
                ..Tools::default()
            }
        );
        view.add_filter(filter("mass_kg", Op::Ge, serde_json::json!(1000)))
            .unwrap();
        view.add_filter(filter(
            "launch site",
            Op::In,
            serde_json::json!(["Baikonur", "Cape, FL"]),
        ))
        .unwrap();
        view.add_filter(filter("mass_kg", Op::Le, serde_json::json!(5000)))
            .unwrap();
        view.add_filter(filter("launch_date", Op::IsNull, serde_json::Value::Null))
            .unwrap();
        view.set_sort(Some((2, Direction::Asc)));
        let tools = Tools::of(&view, Some(18_691), None);
        assert_eq!(tools.shown, Some(18_691));
        assert_eq!(
            tools.sort,
            Some(SortFacts {
                column: 2,
                direction: "asc",
                words: "oldest first",
                waiting: false,
            })
        );
        let [ge, list, le, null] = tools.filters.as_slice() else {
            panic!("four filters: {:?}", tools.filters);
        };
        assert_eq!((ge.column, ge.op, ge.words), (0, ">=", "is at least"));
        assert_eq!(ge.line, "filter mass_kg >= 1000");
        assert_eq!(list.words, "is any of");
        assert_eq!(list.values, ["Baikonur", r#""Cape, FL""#]);
        assert_eq!(list.line, r#"filter "launch site" in Baikonur, "Cape, FL""#);
        assert_eq!(list.remove, r#"clear filter "launch site""#);
        assert_eq!(null.words, "has no value");
        assert_eq!(null.line, "filter launch_date is null");
        // Each filter's line plans to itself.
        for facts in &tools.filters {
            let alone = run(&facts.line, &self::view());
            assert_eq!(alone.filters().len(), 1, "{}", facts.line);
        }
        // Two on one column: removing one keeps the other, and the rest.
        for (gone, kept) in [(ge, Op::Le), (le, Op::Ge)] {
            let after = run(&gone.remove, &view);
            let ops: Vec<_> = after
                .filters()
                .iter()
                .filter(|filter| filter.column == "mass_kg")
                .map(|filter| filter.op)
                .collect();
            assert_eq!(ops, [kept], "{}", gone.remove);
            assert_eq!(after.filters().len(), 3);
        }
    }

    #[test]
    fn the_chips_asked_while_their_rows_build_wait() {
        use crate::filter::Op;
        let mut view = view();
        view.add_filter(filter("mass_kg", Op::Ge, serde_json::json!(1000)))
            .unwrap();
        let applied = view.filters().clone();
        view.add_filter(filter("launch_date", Op::IsNull, serde_json::Value::Null))
            .unwrap();
        // The second asked while the rows show the first: it alone waits.
        let tools = Tools::of(&view, Some(18_691), Some(&applied));
        assert!(tools.counting);
        let waiting: Vec<_> = tools.filters.iter().map(|facts| facts.waiting).collect();
        assert_eq!(waiting, [false, true]);
        assert!(!tools.rebuilding);
        // Nothing building, nothing waits.
        let tools = Tools::of(&view, Some(18_691), None);
        assert!(!tools.counting);
        assert!(!tools.rebuilding);
        assert!(tools.filters.iter().all(|facts| !facts.waiting));
        // A filter removed (or all cleared) while the rows asked build:
        // no chip asked them, so the control alone waits.
        let both = view.filters().clone();
        let mut fewer = self::view();
        fewer
            .add_filter(filter("mass_kg", Op::Ge, serde_json::json!(1000)))
            .unwrap();
        let tools = Tools::of(&fewer, Some(18_691), Some(&both));
        assert!(tools.filters.iter().all(|facts| !facts.waiting));
        assert!(tools.rebuilding);
        let tools = Tools::of(&self::view(), Some(18_691), Some(&both));
        assert!(tools.filters.is_empty() && tools.rebuilding);
    }

    #[test]
    fn the_filter_editor_writes_its_command() {
        use crate::command::filter_line;
        use crate::filter::{Value, Values};
        let view = view();
        let line = |column, op, values: &[&str]| {
            let values: Vec<String> = values.iter().map(|v| (*v).to_owned()).collect();
            filter_line(view.columns(), column, op, &values)
        };
        let quoted = r#"say "hi""#;
        assert_eq!(
            line(0, ">=", &["90"]).as_deref(),
            Some("filter mass_kg >= 90")
        );
        assert_eq!(
            line(1, "contains", &["low earth"]).as_deref(),
            Some(r#"filter "launch site" contains "low earth""#)
        );
        assert_eq!(
            line(1, "=", &[quoted]).as_deref(),
            Some(r#"filter "launch site" = "say ""hi""""#)
        );
        assert_eq!(
            line(1, "in", &["a", "b, c"]).as_deref(),
            Some(r#"filter "launch site" in a, "b, c""#)
        );
        assert_eq!(
            line(2, "between", &["2020-01-01", "2026-11-22"]).as_deref(),
            Some("filter launch_date between 2020-01-01 and 2026-11-22")
        );
        assert_eq!(
            line(2, "not null", &[]).as_deref(),
            Some("filter launch_date not null")
        );
        // Nothing typed is no value; the plan refuses it.
        assert_eq!(line(0, ">=", &[]).as_deref(), Some("filter mass_kg >="));
        assert_eq!(line(3, "=", &["x"]), None);
        assert_eq!(line(0, "~", &["x"]), None);
        // Values with a quote and a comma, read back as they were typed.
        let after = run(&line(1, "=", &[quoted]).unwrap(), &view);
        assert_eq!(
            after.filters().drawn()[0].value,
            Values::One(Value::Text(quoted.into()))
        );
        let after = run(&line(1, "in", &["a", "b, c"]).unwrap(), &view);
        assert_eq!(
            after.filters().drawn()[0].value,
            Values::Many(vec![Value::Text("a".into()), Value::Text("b, c".into())])
        );
    }

    #[test]
    fn facts_line() {
        use crate::view::SourceKind;
        assert_eq!(
            facts(SourceKind::Parquet, &summary(Some(1), 46), None),
            "Parquet · 71,413 rows · 46 columns · 35 MB"
        );
        assert_eq!(
            facts(SourceKind::Csv, &summary(None, 1), None),
            "CSV · 71,413 rows · 1 column · 35 MB"
        );
        assert_eq!(
            facts(SourceKind::Jsonl, &summary(None, 1), None),
            "JSONL · 71,413 rows · 1 column · 35 MB"
        );
        assert_eq!(format_word(SourceKind::Url), "Parquet");
        assert_eq!(format_word(SourceKind::Sample), "Parquet");
        // Filtered: the rows in view of the file's.
        assert_eq!(
            facts(SourceKind::Parquet, &summary(Some(1), 46), Some(29_118)),
            "Parquet · 29,118 of 71,413 rows · 46 columns · 35 MB"
        );
    }

    #[test]
    fn engine_words() {
        use seiza_duckdb::EngineStatus;
        assert_eq!(
            EngineView::of(&EngineStatus::Loading).text,
            "Loading DuckDB"
        );
        assert_eq!(
            EngineView::of(&EngineStatus::Loading)
                .arriving(12 * 1_048_576 + 1)
                .text,
            "Loading DuckDB · 12 MiB"
        );
        // Under 1 MiB it says nothing of it yet.
        assert_eq!(
            EngineView::of(&EngineStatus::Loading)
                .arriving(900_000)
                .text,
            "Loading DuckDB"
        );
        assert_eq!(
            EngineView::of(&EngineStatus::Ready { ready_ms: 1.0 })
                .arriving(12 * 1_048_576)
                .text,
            "DuckDB ready"
        );
        assert_eq!(
            EngineView::of(&EngineStatus::Ready { ready_ms: 1.0 }).state,
            "ready"
        );
        assert_eq!(
            EngineView::of(&EngineStatus::Failed("x".into())),
            EngineView {
                state: "failed",
                text: "DuckDB didn't load".into(),
                retry: true
            }
        );
        // The engine's own words, and no Retry, where none can help.
        let unable = "This browser can't run DuckDB: it has no WebAssembly exception handling";
        assert_eq!(
            EngineView::of(&EngineStatus::Failed(unable.into())),
            EngineView {
                state: "failed",
                text: unable.into(),
                retry: false
            }
        );
    }
}
