//! The host's one view: the table filling the window, with the padding the
//! observatory's GPUI contender gives it.

use std::time::Duration;

use gpui_kit::*;
#[cfg(all(feature = "copy", target_family = "wasm"))]
use seiza_tall_table::TallTableCopy;
#[cfg(feature = "copy")]
use seiza_tall_table::TallTableEvent;
use seiza_tall_table::{Paging, TallTable, TallTableState};
use tall_table_bridge::Publish;

#[cfg(feature = "custom-cells")]
use crate::rows::Cells;
use crate::rows::{MemoryRows, Shape};

/// The window's title.
#[cfg_attr(
    not(target_family = "wasm"),
    expect(dead_code, reason = "only the web build opens a window")
)]
pub const TITLE: &str = "Tall table: bare host";

/// Set right after each frame in which the viewport became filled.
pub const FILLED_MARK: &str = "tall-table:filled";

/// Set right after each frame that first draws a re-read page (`live`),
/// with the highest generation drawn so far in [`REFRESHED_GLOBAL`].
pub const REFRESHED_MARK: &str = "tall-table:refreshed";
pub const REFRESHED_GLOBAL: &str = "__tallTableRefreshed";

/// Set once each batch of the feed's updates is invalidated (`live`), at
/// the time its rows were picked, so the mark's time covers the source's
/// bumps, the invalidation, and any read it landed at once, but not the
/// feed's own picking; its last generation in [`INVALIDATED_GLOBAL`],
/// set first.
#[cfg(all(feature = "live", target_family = "wasm"))]
pub const INVALIDATED_MARK: &str = "tall-table:invalidated";
#[cfg(all(feature = "live", target_family = "wasm"))]
pub const INVALIDATED_GLOBAL: &str = "__tallTableInvalidated";

/// Set right after each frame whose drawn tail grew while following
/// (`follow`), the end of the tail it drew in [`TAIL_GLOBAL`]; and
/// whether the table follows in [`FOLLOWING_GLOBAL`].
#[cfg(feature = "follow")]
pub const TAIL_MARK: &str = "tall-table:tail";
#[cfg(feature = "follow")]
pub const TAIL_GLOBAL: &str = "__tallTableTail";
#[cfg(feature = "follow")]
pub const FOLLOWING_GLOBAL: &str = "__tallTableFollowing";

/// Each column's set width, CSS px or `null` for a kind's, replaced at each
/// release or fit that changed one (`resize`'s `ColumnWidthsChanged`).
#[cfg(feature = "resize")]
pub const WIDTHS_GLOBAL: &str = "__tallTableWidths";

/// What's selected, `{kind, anchor, head}` or `null`, replaced at each
/// change (`select`'s `Selected`).
#[cfg(feature = "select")]
pub const SELECTION_GLOBAL: &str = "__tallTableSelection";

/// The order, `{column, direction}` or `null`, replaced at each change,
/// and the mark set as it changes (`sort`'s `Sorted`).
#[cfg(feature = "sort")]
pub const SORTED_GLOBAL: &str = "__tallTableSorted";
#[cfg(feature = "sort")]
pub const SORTED_MARK: &str = "tall-table:sorted";

/// The columns pinned in effect, replaced as the run changes (`pin`'s
/// `Pinned`).
#[cfg(feature = "pin")]
pub const PINNED_GLOBAL: &str = "__tallTablePinned";

/// Every column's hidden flag, `[bool]` by index, replaced at each change
/// (`hide`'s `ColumnsHidden`); unset until the first.
#[cfg(feature = "hide")]
pub const HIDDEN_GLOBAL: &str = "__tallTableHidden";

/// The last step's state, `{outcome, cell, wrapped, message, count}`,
/// replaced at each `FindStarted` and `Found` (`find`); unset until the
/// first.
#[cfg(feature = "find")]
pub const FOUND_GLOBAL: &str = "__tallTableFound";

/// The last press of the popover's button (or Enter on it),
/// `{row, column, count}`, replaced at each (`popover`'s
/// `PopoverButton`); unset until the first.
#[cfg(feature = "popover")]
pub const POPOVER_BUTTON_GLOBAL: &str = "__tallTablePopoverButton";

/// The last press of a header's icon, `{column, bounds, modifiers,
/// count}`, replaced at each (`header-icon`'s `HeaderIconPressed`); unset
/// until the first.
#[cfg(feature = "header-icon")]
pub const ICON_PRESS_GLOBAL: &str = "__tallTableIconPress";

/// The group cells drawn, `[{level, label, start, end, pinned, left,
/// width, labelX}]`, replaced as they change (`group-headers`' `Groups`),
/// with `?perf`.
#[cfg(feature = "group-headers")]
pub const GROUPS_GLOBAL: &str = "__tallTableGroups";

/// The columns' order, `[index]` drawn at each place, replaced at each
/// change (`reorder`'s `ColumnsMoved`); unset until the first.
#[cfg(feature = "reorder")]
pub const COLUMN_ORDER_GLOBAL: &str = "__tallTableColumnOrder";

/// The last press, `{kind, target, row, column, x, y, modifiers, count}`
/// (`tall-table-bridge`'s `js::click`), replaced at each, with `?perf`
/// (`clicks`' `Clicked`).
#[cfg(feature = "clicks")]
pub const CLICK_GLOBAL: &str = "__tallTableClick";

/// What became of the last copy (`copy`), as `tall-table-bridge`'s
/// `clipboard::Outcome::to_js` writes it, replaced at each step.
#[cfg(feature = "copy")]
pub const COPY_GLOBAL: &str = "__tallTableCopy";

/// Set as a copy starts (`Started`, in the key's task), as its text is all
/// in (`Copied`), and as the browser says it wrote it (`copy`).
#[cfg(all(feature = "copy", target_family = "wasm"))]
pub const COPY_STARTED_MARK: &str = "tall-table:copy-started";
#[cfg(all(feature = "copy", target_family = "wasm"))]
pub const COPIED_MARK: &str = "tall-table:copied";
#[cfg(all(feature = "copy", target_family = "wasm"))]
pub const COPY_WRITTEN_MARK: &str = "tall-table:copy-written";

/// The scripts' hooks with `?perf` (`copy`, `sort`, `pin`, `density`,
/// `follow`, `reorder`, or `clicks`). With `copy`, `sort`, or `reorder`:
/// `__tallTableExact(row, column)`, a value's exact text (`null` for NULL)
/// at a row of the order read now, `column` the column's index. With
/// `copy`: `__tallTableSelect(kind, anchorRow, anchorColumn, headRow,
/// headColumn)`, the table's `select` (`kind` `rows`, `columns`, `cells`,
/// or anything else for none), the table focused as a press would;
/// `__tallTableClose()`, the table's `close`, told to the clipboard's writer; and `__tallTableHeap()`, the
/// wasm heap's bytes (its memory, which never shrinks). With `sort`:
/// `__tallTableSort(column, direction)`, the table's `set_sort`
/// (`direction` `ascending` or `descending`, anything else for none;
/// `false`, and nothing sent, for a column that isn't one), and
/// `__tallTableSourceRow(row)`, the source's own row at a row of the order
/// read now; and `__tallTableDrained()`, the reads cancelled in flight so
/// far. With `pin`: `__tallTablePin(columns)`, the table's `set_pinned`
/// (`false`, and nothing sent, for anything but a whole count). With
/// `density`: `__tallTableDensity(row, text)`, the table's `set_density` at
/// a row height and a text size in px (`false`, and nothing sent, for
/// anything but two positive numbers). With `follow`: `__tallTableLetGo()`,
/// the table's `let_go`. With `reorder`: `__tallTableMove(start, end, to)`,
/// the table's `move_columns` of the places `start..end` to `to`, and
/// `__tallTableOrder(order)`, its `set_order` (an array, `order[place]` the
/// column's index drawn there); each `false`, and nothing sent, for numbers
/// that aren't whole, a block past the columns or a `to` past what fits, or
/// an order that isn't one of the columns. With `clicks`:
/// `__tallTableCtrlContext(on)`, the table's `set_ctrl_press_is_context`,
/// `__tallTableCtrlContextOn` set to `on` once the table has it. With
/// `hide`: `__tallTableHide(indices)`, the table's `set_hidden` with the
/// columns at `indices` hidden and the rest shown (`false`, and nothing
/// sent, for an index that isn't a whole one of the columns). With
/// `find`: `__tallTableFind(term)`, the table's `set_find` (a string, or
/// null or `""` for none; `false`, and nothing sent, for anything else),
/// and `__tallTableFindNext()` and `__tallTableFindPrevious()`, its
/// `find_next` and `find_previous`. With `popover`:
/// `__tallTablePopoverOpen(row, column)`, the table's `open_popover` on the
/// column's index (`false`, and nothing sent, for numbers that aren't
/// whole; a refusal shows as no popover on the probe);
/// `__tallTablePopoverClose()`, its `close_popover`; and
/// `__tallTablePopoverEnter()`, Enter dispatched to the table, focused
/// first: on an open popover its button's press (or its close with none).
/// With `header-icon`: `__tallTableIcon(column, name)`, the table's
/// `set_column_icon` on a column's index: `text`, `number`, or `time`
/// (the host's three, each with its fill), or `null` to clear it; `false`,
/// sending nothing, for a column out of range or another name. With
/// `footer`: `__tallTableFooter(values)`, the table's `set_footer`: an
/// array of a value a column by index (a string a text, a number a float,
/// `null` a NULL), or `null` to take the row away; `false`, sending
/// nothing, for anything else.
#[cfg(all(
    any(feature = "copy", feature = "sort", feature = "reorder"),
    target_family = "wasm"
))]
const EXACT_HOOK: &str = "__tallTableExact";
#[cfg(all(feature = "copy", target_family = "wasm"))]
const HEAP_HOOK: &str = "__tallTableHeap";
#[cfg(all(feature = "copy", target_family = "wasm"))]
const SELECT_HOOK: &str = "__tallTableSelect";
#[cfg(all(feature = "copy", target_family = "wasm"))]
const CLOSE_HOOK: &str = "__tallTableClose";
#[cfg(all(feature = "sort", target_family = "wasm"))]
const SORT_HOOK: &str = "__tallTableSort";
#[cfg(all(feature = "sort", target_family = "wasm"))]
const SOURCE_ROW_HOOK: &str = "__tallTableSourceRow";
#[cfg(all(feature = "sort", target_family = "wasm"))]
const DRAINED_HOOK: &str = "__tallTableDrained";
#[cfg(all(feature = "pin", target_family = "wasm"))]
const PIN_HOOK: &str = "__tallTablePin";
#[cfg(all(feature = "density", target_family = "wasm"))]
const DENSITY_HOOK: &str = "__tallTableDensity";
#[cfg(all(feature = "follow", target_family = "wasm"))]
const LET_GO_HOOK: &str = "__tallTableLetGo";
#[cfg(all(feature = "reorder", target_family = "wasm"))]
const MOVE_HOOK: &str = "__tallTableMove";
#[cfg(all(feature = "reorder", target_family = "wasm"))]
const ORDER_HOOK: &str = "__tallTableOrder";
#[cfg(all(feature = "clicks", target_family = "wasm"))]
const CTRL_CONTEXT_HOOK: &str = "__tallTableCtrlContext";
#[cfg(all(feature = "hide", target_family = "wasm"))]
const HIDE_HOOK: &str = "__tallTableHide";
#[cfg(all(feature = "find", target_family = "wasm"))]
const FIND_HOOK: &str = "__tallTableFind";
#[cfg(all(feature = "find", target_family = "wasm"))]
const FIND_NEXT_HOOK: &str = "__tallTableFindNext";
#[cfg(all(feature = "find", target_family = "wasm"))]
const FIND_PREVIOUS_HOOK: &str = "__tallTableFindPrevious";
#[cfg(all(feature = "header-icon", target_family = "wasm"))]
const ICON_HOOK: &str = "__tallTableIcon";
#[cfg(all(feature = "footer", target_family = "wasm"))]
const FOOTER_HOOK: &str = "__tallTableFooter";
#[cfg(all(feature = "popover", target_family = "wasm"))]
const POPOVER_OPEN_HOOK: &str = "__tallTablePopoverOpen";
#[cfg(all(feature = "popover", target_family = "wasm"))]
const POPOVER_CLOSE_HOOK: &str = "__tallTablePopoverClose";
#[cfg(all(feature = "popover", target_family = "wasm"))]
const POPOVER_ENTER_HOOK: &str = "__tallTablePopoverEnter";
/// `__tallTableReplace(stride, at, pageRows?, prefetch?)`, in every build
/// with `?perf`: the source swapped for every `stride`-th row of its rows
/// (1: all of them; of the order, with `sort`) and the table's
/// `replace_rows` called with the new count, in one update, the view at
/// `at` (`"top"`, `"end"`, or a row). With `pageRows` and `prefetch`,
/// `replace_rows_with` at the paging in effect with those two, and the
/// source keeps the rows of every read sent from then on
/// ([`PAGED_READS_HOOK`]). `false`, and nothing sent, for a stride that
/// isn't a whole number from 1, an `at` that isn't one of those, or a
/// page size that isn't a whole number from 1 or a prefetch from 0 (one
/// given without the other). [`replace_hook`].
#[cfg(target_family = "wasm")]
const REPLACE_HOOK: &str = "__tallTableReplace";
/// `__tallTablePagedReads()`: the rows of every read the source was sent
/// since the last replace with paging, each its start and end, flat, in
/// order (none before one).
#[cfg(target_family = "wasm")]
const PAGED_READS_HOOK: &str = "__tallTablePagedReads";
/// The setting [`CTRL_CONTEXT_HOOK`] last set, once the table has it.
#[cfg(all(feature = "clicks", target_family = "wasm"))]
const CTRL_CONTEXT_GLOBAL: &str = "__tallTableCtrlContextOn";

// gpui-kit's icons the host draws, embedded in the wasm
// (`seiza::Bootstrap`'s `assets`): `sort`'s three for `?sort-icons`,
// `header-icon`'s three, a kind each, and `popover`'s two for
// `?popover-icons`. Bundled whichever the page draws, so a build holds its
// icons' code either way.
#[cfg(feature = "sort")]
gpui_kit::assets::icon_assets!(SortAssets, [SortAscending, SortDescending, ChevronsUpDown]);
#[cfg(feature = "header-icon")]
gpui_kit::assets::icon_assets!(HeaderAssets, [ALargeSmall, Hash, Clock]);
#[cfg(feature = "popover")]
gpui_kit::assets::icon_assets!(PopoverAssets, [ChevronDown, ChevronUp]);

/// Every icon the build's features draw: each feature's set asked in turn.
#[cfg(any(feature = "sort", feature = "header-icon", feature = "popover"))]
#[derive(Clone, Copy, Debug, Default)]
#[cfg_attr(not(target_family = "wasm"), expect(dead_code))]
pub struct IconAssets;

#[cfg(any(feature = "sort", feature = "header-icon", feature = "popover"))]
impl gpui_kit::AssetSource for IconAssets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        #[cfg(feature = "sort")]
        if let Some(icon) = SortAssets.load(path)? {
            return Ok(Some(icon));
        }
        #[cfg(feature = "header-icon")]
        if let Some(icon) = HeaderAssets.load(path)? {
            return Ok(Some(icon));
        }
        #[cfg(feature = "popover")]
        if let Some(icon) = PopoverAssets.load(path)? {
            return Ok(Some(icon));
        }
        Ok(None)
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<gpui_kit::SharedString>> {
        let mut paths = Vec::new();
        #[cfg(feature = "sort")]
        paths.extend(SortAssets.list(path)?);
        #[cfg(feature = "header-icon")]
        paths.extend(HeaderAssets.list(path)?);
        #[cfg(feature = "popover")]
        paths.extend(PopoverAssets.list(path)?);
        Ok(paths)
    }
}

/// One of the host's three header icons (`header-icon`), by its name
/// (`text`, `number`, `time`): gpui-kit's icon in the header's muted
/// color, on a fill.
#[cfg(feature = "header-icon")]
fn header_icon(name: &str) -> Option<seiza_tall_table::HeaderIcon> {
    use gpui_kit::assets::IconName;
    use gpui_kit::component::Theme;
    let icon = match name {
        "text" => IconName::ALargeSmall,
        "number" => IconName::Hash,
        "time" => IconName::Clock,
        _ => return None,
    };
    Some(
        seiza_tall_table::HeaderIcon::new(icon.path(), |theme: &Theme| theme.muted_foreground)
            .fill(|theme: &Theme| theme.muted),
    )
}

/// `columns`, each with its kind's icon (`header-icon`).
#[cfg(feature = "header-icon")]
fn with_icons(
    columns: Vec<seiza_tall_table::TallTableColumn>,
) -> Vec<seiza_tall_table::TallTableColumn> {
    use seiza_tall_table::ColumnKind;
    columns
        .into_iter()
        .map(|column| {
            let name = match column.kind() {
                ColumnKind::Integer { .. } | ColumnKind::Float | ColumnKind::Decimal => "number",
                ColumnKind::Date | ColumnKind::Timestamp => "time",
                _ => "text",
            };
            match header_icon(name) {
                Some(icon) => column.icon(icon),
                None => column,
            }
        })
        .collect()
}

/// gpui-kit's three sort icons' paths (`sort`, `?sort-icons`).
#[cfg(all(feature = "sort", target_family = "wasm"))]
fn sort_icons() -> seiza_tall_table::SortIcons {
    use gpui_kit::assets::IconName;
    seiza_tall_table::SortIcons::new(
        IconName::SortAscending.path(),
        IconName::SortDescending.path(),
        IconName::ChevronsUpDown.path(),
    )
}

/// The host's key context (`copy`), for its own keys.
#[cfg(feature = "copy")]
const HOST_CONTEXT: &str = "TallTableHost";

#[cfg(feature = "copy")]
actions!(
    tall_table_host,
    [
        /// Cmd+Shift+C and Ctrl+Shift+C: the host's `copy`, as a host's
        /// confirming click would call it after a `Declined` (no key limit;
        /// the cap still holds). A key, so it's a gesture the clipboard
        /// takes.
        CopyConfirmed
    ]
);

/// Binds the host's keys (`copy`).
#[cfg(feature = "copy")]
#[cfg_attr(
    not(target_family = "wasm"),
    expect(dead_code, reason = "only the web build opens a window")
)]
pub fn init(cx: &mut App) {
    let context = Some(HOST_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("cmd-shift-c", CopyConfirmed, context),
        KeyBinding::new("ctrl-shift-c", CopyConfirmed, context),
    ]);
}

/// Set as each batch of the tail feed's rows is appended (`follow`), at
/// the time it's sent, the rows the source holds then in
/// [`APPENDED_GLOBAL`], set first: the first tail mark whose
/// [`TAIL_GLOBAL`] is at or past it draws them.
#[cfg(all(feature = "follow", target_family = "wasm"))]
pub const APPENDED_MARK: &str = "tall-table:appended";
#[cfg(all(feature = "follow", target_family = "wasm"))]
pub const APPENDED_GLOBAL: &str = "__tallTableAppended";

/// How often the feed sends a batch: about a frame.
#[cfg(feature = "live")]
const FEED_EVERY: Duration = Duration::from_millis(16);

/// The most time one batch catches up on.
#[cfg(feature = "live")]
const FEED_CATCH_UP: Duration = Duration::from_millis(100);

/// The feed's seed, so every run updates the same rows.
#[cfg(feature = "live")]
const FEED_SEED: u64 = 0x5EED_7A11_5EED_7A11;

pub type Table = TallTableState<MemoryRows>;

pub struct Host {
    table: Entity<Table>,
    _events: Subscription,
    /// The clipboard's writer for the table's copies (`copy`).
    #[cfg(feature = "copy")]
    clipboard: tall_table_bridge::clipboard::Clipboard,
    /// The feed's timer (`live`, `?live=`).
    #[cfg(feature = "live")]
    _feed: Option<Task<()>>,
    /// The tail feed's timer (`follow`, `?append=`).
    #[cfg(feature = "follow")]
    _appends: Option<Task<()>>,
}

impl Host {
    /// A table over `shape`'s rows, each page read held `delay`, its float
    /// columns painted `cells`' way (`custom-cells`). With
    /// `probing`, the table reports its probes and the host publishes them
    /// (`__tallTable`, `__tallTableLayout`, and with `custom-cells`,
    /// `sort`, `format`, `reorder`, `find`, or `footer` and `?probe-cells` the drawn cells,
    /// `__tallTableCells`). With `live`,
    /// `live`'s feed and flash, and with `follow` the tail feed ([`Live`]).
    pub fn new(
        shape: Shape,
        delay: Option<Duration>,
        #[cfg(feature = "custom-cells")] cells: Cells,
        #[cfg(feature = "live")] live: Live,
        probing: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let rows = MemoryRows::new(shape, delay);
        // The drawn cells and their paint, for the smoke check
        // (`?probe-cells`), never in a perf run: building them costs every
        // frame. Only with the feature, so the base host is unchanged.
        // With `sort` too, whose smoke check reads the drawn order,
        // `format`, whose smoke check reads the drawn text, `reorder`,
        // whose smoke check reads each place's column, `find`, its marks,
        // and `footer`, its values.
        #[cfg(not(all(
            any(
                feature = "custom-cells",
                feature = "sort",
                feature = "format",
                feature = "reorder",
                feature = "find",
                feature = "footer"
            ),
            target_family = "wasm"
        )))]
        let probe_cells = false;
        #[cfg(all(
            any(
                feature = "custom-cells",
                feature = "sort",
                feature = "format",
                feature = "reorder",
                feature = "find",
                feature = "footer"
            ),
            target_family = "wasm"
        ))]
        let probe_cells = probing && seiza::url::has_param("probe-cells");
        #[cfg(not(feature = "custom-cells"))]
        let columns = shape.columns();
        #[cfg(feature = "custom-cells")]
        let (rows, columns) = (rows.with_cells(cells), cells.columns(shape));
        #[cfg(all(feature = "live", feature = "custom-cells"))]
        let columns = if live.flash {
            crate::rows::with_flash(columns, shape)
        } else {
            columns
        };
        #[cfg(not(feature = "follow"))]
        let count = shape.rows();
        #[cfg(feature = "follow")]
        let count = live.tail.rows.unwrap_or(shape.rows());
        // The density (`?density=<row>,<text>[,<width>]`, by default the
        // dense setting), the width set on every float column.
        #[cfg(feature = "density")]
        let (density, columns) = {
            #[cfg(target_family = "wasm")]
            let setting = seiza::url::param("density")
                .and_then(|setting| Density::parse(&setting))
                .unwrap_or_default();
            #[cfg(not(target_family = "wasm"))]
            let setting = Density::default();
            (setting.density(), setting.columns(columns))
        };
        // Every float column and the narrow shape's `spkid` formatted
        // (`format`); `?format=off` builds the feature with none (the
        // control).
        #[cfg(feature = "format")]
        let columns = {
            #[cfg(target_family = "wasm")]
            let off = seiza::url::param("format").as_deref() == Some("off");
            #[cfg(not(target_family = "wasm"))]
            let off = false;
            if off {
                columns
            } else {
                crate::rows::with_format(columns)
            }
        };
        // The columns in groups (`group-headers`, `?groups=<outer>,<inner>`,
        // by default the shape's); `?groups=0` builds the feature with none.
        #[cfg(feature = "group-headers")]
        let columns = {
            #[cfg(target_family = "wasm")]
            let (outer, inner) = seiza::url::param("groups")
                .and_then(|groups| parse_groups(&groups))
                .unwrap_or(shape.groups());
            #[cfg(not(target_family = "wasm"))]
            let (outer, inner) = shape.groups();
            crate::rows::with_groups(columns, outer, inner)
        };
        // A long text in a third column, the shape's after it one place on
        // (`popover`, `?popover-long=<chars>`): the cap's frame. Its
        // indices aren't the source's (`exact`, a sort, a find): the
        // popover's runs use none of them.
        #[cfg(feature = "popover")]
        let (rows, columns) = {
            #[cfg(target_family = "wasm")]
            let long = seiza::url::param("popover-long")
                .and_then(|chars| chars.parse::<usize>().ok())
                .filter(|chars| *chars > 0);
            #[cfg(not(target_family = "wasm"))]
            let long: Option<usize> = None;
            match long {
                Some(chars) => {
                    let note = seiza_tall_table::TallTableColumn::new(
                        "note",
                        seiza_tall_table::ColumnKind::Text,
                    );
                    // Under `?cells=heat`, filled as the floats are: a
                    // text over a fill, for the faded cue's check.
                    #[cfg(feature = "custom-cells")]
                    let note = if cells == Cells::Heat {
                        note.fill(seiza_tall_table::Ramp::new(&[
                            |theme| theme.background,
                            |theme| theme.chart_1,
                        ]))
                    } else {
                        note
                    };
                    let mut columns = columns;
                    columns.insert(crate::rows::LONG_AT.min(columns.len()), note);
                    (rows.with_long(chars), columns)
                }
                None => (rows, columns),
            }
        };
        // An icon on every column, by its kind (`header-icon`);
        // `?icons=off` builds the feature with none.
        #[cfg(feature = "header-icon")]
        let columns = {
            #[cfg(target_family = "wasm")]
            let off = seiza::url::param("icons").as_deref() == Some("off");
            #[cfg(not(target_family = "wasm"))]
            let off = false;
            if off { columns } else { with_icons(columns) }
        };
        // The rows a find searches (`find`).
        #[cfg(feature = "find")]
        rows.hold(count);
        let table = cx.new(|cx| {
            #[cfg_attr(not(feature = "density"), expect(unused_mut))]
            let mut table = Table::new(rows, columns, count, Paging::default(), cx)
                .probe_frames(probing)
                .probe_cells(probe_cells);
            // Before the first frame, which lays the columns out by it.
            #[cfg(feature = "density")]
            table.set_density(density, cx);
            table
        });
        // The rest defaulted: built alone, none is left, but a workspace-wide
        // build (an IDE's) turns on the bridge features another host asks
        // for, and their fields with them.
        #[allow(clippy::needless_update)]
        let publish = Publish {
            filled_mark: Some(FILLED_MARK),
            scrollbar: true,
            probe: probing.then_some("__tallTable"),
            layout: probing.then_some("__tallTableLayout"),
            cells: probe_cells.then_some("__tallTableCells"),
            refreshed_mark: cfg!(feature = "live").then_some(REFRESHED_MARK),
            refreshed: cfg!(feature = "live").then_some(REFRESHED_GLOBAL),
            #[cfg(feature = "follow")]
            following: Some(FOLLOWING_GLOBAL),
            #[cfg(feature = "follow")]
            tail_mark: Some(TAIL_MARK),
            #[cfg(feature = "follow")]
            tail: Some(TAIL_GLOBAL),
            #[cfg(feature = "resize")]
            widths: Some(WIDTHS_GLOBAL),
            #[cfg(feature = "select")]
            selection: Some(SELECTION_GLOBAL),
            #[cfg(feature = "sort")]
            sort: Some(SORTED_GLOBAL),
            #[cfg(feature = "sort")]
            sorted_mark: Some(SORTED_MARK),
            #[cfg(feature = "pin")]
            pinned: Some(PINNED_GLOBAL),
            #[cfg(feature = "hide")]
            hidden: Some(HIDDEN_GLOBAL),
            #[cfg(feature = "find")]
            found: Some(FOUND_GLOBAL),
            #[cfg(feature = "popover")]
            popover_button: Some(POPOVER_BUTTON_GLOBAL),
            #[cfg(feature = "header-icon")]
            icon_press: Some(ICON_PRESS_GLOBAL),
            #[cfg(feature = "reorder")]
            column_order: Some(COLUMN_ORDER_GLOBAL),
            #[cfg(feature = "clicks")]
            click: probing.then_some(CLICK_GLOBAL),
            #[cfg(feature = "group-headers")]
            groups: probing.then_some(GROUPS_GLOBAL),
            ..Publish::default()
        };
        // The table emits while its frame renders, so GPUI runs this in the
        // task that presents it, and the mark lands right after the frame.
        #[cfg(not(feature = "copy"))]
        let events = cx.subscribe(&table, move |_, _, event, _| publish.event(event));
        // A copy's events reach the writer in the task that emitted them:
        // `Started` in the key's, so its write opens inside the gesture.
        #[cfg(feature = "copy")]
        let events = cx.subscribe(&table, move |host: &mut Self, table, event, cx| {
            publish.event(event);
            host.copy_event(&table, event, cx);
        });
        #[cfg(feature = "copy")]
        {
            #[cfg(target_family = "wasm")]
            let options = {
                let number = |name| seiza::url::param(name).and_then(|value| value.parse().ok());
                let mut options = seiza_tall_table::CopyOptions::default();
                if let Some(bytes) = number("copy-max-bytes") {
                    options = options.max_bytes(bytes as usize);
                }
                if let Some(cells) = number("copy-key-cells") {
                    options = options.key_max_cells(cells);
                }
                options
            };
            #[cfg(not(target_family = "wasm"))]
            let options = seiza_tall_table::CopyOptions::default();
            table.update(cx, |table, _| table.set_copy_options(options));
        }
        #[cfg(all(
            any(
                feature = "copy",
                feature = "sort",
                feature = "pin",
                feature = "density",
                feature = "follow",
                feature = "reorder",
                feature = "clicks",
                feature = "hide",
                feature = "find",
                feature = "popover",
                feature = "header-icon",
                feature = "footer"
            ),
            target_family = "wasm"
        ))]
        if probing {
            #[cfg(any(feature = "copy", feature = "sort", feature = "reorder"))]
            let rows = table.read(cx).delegate();
            let source = Source {
                #[cfg(any(feature = "copy", feature = "sort", feature = "reorder"))]
                exact: Box::new(rows.exact()),
                #[cfg(feature = "sort")]
                source_row: Box::new(rows.source_row()),
                #[cfg(any(
                    feature = "sort",
                    feature = "reorder",
                    feature = "hide",
                    feature = "header-icon"
                ))]
                columns: table.read(cx).columns().len(),
                #[cfg(feature = "sort")]
                drained: Box::new(rows.drained_reads()),
            };
            script_hooks(source, window, cx);
        }
        #[cfg(target_family = "wasm")]
        if probing {
            let recorded = table.read(cx).delegate().recorded_reads();
            replace_hook(recorded, window, cx);
        }
        // A jump's highlight over painted cells, for its screenshot.
        #[cfg(all(feature = "custom-cells", target_family = "wasm"))]
        if let Some(row) = seiza::url::param("jump").and_then(|row| row.parse().ok()) {
            table.update(cx, |table, cx| table.jump_to(row, cx));
        }
        // gpui-kit's icons in place of the glyphs (`sort`).
        #[cfg(all(feature = "sort", target_family = "wasm"))]
        if seiza::url::has_param("sort-icons") {
            table.update(cx, |table, cx| table.set_sort_icons(Some(sort_icons()), cx));
        }
        // Sorted from the start, before the first frame: the order computed
        // first (`sort`, `?sort=<column>,<asc|desc>`).
        #[cfg(all(feature = "sort", target_family = "wasm"))]
        if let Some(sort) = seiza::url::param("sort")
            .and_then(|sort| parse_sort(&sort, table.read(cx).columns().len()))
        {
            // Every column sortable and the column in range: the table
            // refuses nothing, and the source's refusal leaves its order,
            // which the scripts read.
            table.update(cx, |table, cx| drop(table.set_sort(vec![sort], cx)));
        }
        // The first columns pinned (`pin`, `?pin=<n>`, by default the
        // shape's): set before the first frame, which pins them. `?pin=0`
        // builds the feature with nothing pinned.
        #[cfg(feature = "pin")]
        {
            #[cfg(target_family = "wasm")]
            let pinned = seiza::url::param("pin")
                .and_then(|count| count.parse().ok())
                .unwrap_or(shape.pinned());
            #[cfg(not(target_family = "wasm"))]
            let pinned = shape.pinned();
            table.update(cx, |table, cx| table.set_pinned(pinned, cx));
        }
        // The columns reversed before the first frame (`reorder`,
        // `?order=reverse`); `?order=` alone or absent, the list's own (the
        // control).
        #[cfg(all(feature = "reorder", target_family = "wasm"))]
        if seiza::url::param("order").as_deref() == Some("reverse") {
            table.update(cx, |table, cx| {
                let order = (0..table.columns().len()).rev().collect();
                table.set_order(order, cx);
            });
        }
        // A finger's tap on a header's arrow or band its header's press
        // (`clicks`, `?header-tap`), from the first frame.
        #[cfg(all(feature = "clicks", target_family = "wasm"))]
        if seiza::url::has_param("header-tap") {
            table.update(cx, |table, _| table.set_header_tap_is_press(true));
        }
        // The footer row (`footer`, `?footer`) from the first frame: the
        // shape's totals, a label, a long text cut (`rows::footer_values`).
        #[cfg(feature = "footer")]
        {
            #[cfg(target_family = "wasm")]
            let footer = seiza::url::has_param("footer");
            #[cfg(not(target_family = "wasm"))]
            let footer = true;
            if footer {
                table.update(cx, |table, cx| {
                    let values = crate::rows::footer_values(table.columns());
                    table.set_footer(Some(values), cx);
                });
            }
        }
        // A term set before the first frame (`find`, `?find=<term>`): its
        // matches drawn; a step is a script's.
        #[cfg(all(feature = "find", target_family = "wasm"))]
        if let Some(term) = seiza::url::param("find").filter(|term| !term.is_empty()) {
            table.update(cx, |table, cx| table.set_find(Some(term.into()), cx));
        }
        // The popover's button, labeled (`popover`, `?popover=<label>`;
        // `?popover` alone: none) and with `?popover-fill` laid out the
        // popover's width; its cue opted out with `?popover-cue=off`, else
        // with `?popover-icons` gpui-kit's chevrons (down, and up on the
        // open popover's cell) and with `?popover-fade` fading its cell's
        // text; and with `?popover-cells=cut` the cue and Enter on a cut
        // text alone.
        #[cfg(all(feature = "popover", target_family = "wasm"))]
        {
            use gpui_kit::assets::IconName;
            use seiza_tall_table::{PopoverButton, PopoverCells, PopoverCue};
            if let Some(label) = seiza::url::param("popover").filter(|label| !label.is_empty()) {
                let button = PopoverButton::label(label);
                let button = if seiza::url::has_param("popover-fill") {
                    button.fill()
                } else {
                    button
                };
                table.update(cx, |table, cx| table.set_popover_button(Some(button), cx));
            }
            let (icons, fade) = (
                seiza::url::has_param("popover-icons"),
                seiza::url::has_param("popover-fade"),
            );
            if seiza::url::param("popover-cue").as_deref() == Some("off") {
                table.update(cx, |table, cx| table.set_popover_cue(None, cx));
            } else if icons || fade {
                let cue = if icons {
                    PopoverCue::icon(IconName::ChevronDown.path())
                        .open_icon(IconName::ChevronUp.path())
                } else {
                    PopoverCue::expand()
                };
                let cue = if fade { cue.fade() } else { cue };
                table.update(cx, |table, cx| table.set_popover_cue(Some(cue), cx));
            }
            if seiza::url::param("popover-cells").as_deref() == Some("cut") {
                table.update(cx, |table, cx| {
                    table.set_popover_cells(PopoverCells::CutText, cx)
                });
            }
        }
        // Every `n`th column hidden before the first frame (`hide`,
        // `?hidden=<n>`: 2 hides every other one); absent or 0, none (the
        // control).
        #[cfg(all(feature = "hide", target_family = "wasm"))]
        if let Some(every) = seiza::url::param("hidden")
            .and_then(|every| every.parse::<usize>().ok())
            .filter(|every| *every > 0)
        {
            table.update(cx, |table, cx| {
                let hidden = (0..table.columns().len())
                    .map(|index| (index + 1) % every == 0)
                    .collect();
                table.set_hidden(hidden, cx);
            });
        }
        // Following from the start, before the first frame (a log view).
        #[cfg(feature = "follow")]
        if live.tail.follow {
            table.update(cx, |table, cx| table.follow(cx));
        }
        let focus = table.read(cx).focus_handle().clone();
        window.focus(&focus, cx);
        Self {
            #[cfg(feature = "follow")]
            _appends: live
                .tail
                .append
                .map(|rate| Appends::new(rate).start(table.clone(), cx)),
            #[cfg(feature = "live")]
            _feed: live
                .feed
                .map(|rate| Feed::new(rate).start(table.clone(), cx)),
            table,
            _events: events,
            #[cfg(feature = "copy")]
            clipboard: tall_table_bridge::clipboard::Clipboard::new(
                Some(COPY_GLOBAL),
                #[cfg(target_family = "wasm")]
                Some(Box::new(|outcome| {
                    if let tall_table_bridge::clipboard::Outcome::Written { .. } = outcome {
                        let _ = seiza::marks::mark(COPY_WRITTEN_MARK);
                    }
                })),
                #[cfg(not(target_family = "wasm"))]
                None,
            ),
        }
    }

    /// Hands a copy's event to the clipboard's writer, and cancels the copy
    /// when its text can't be written (no clipboard, or the browser
    /// refused).
    #[cfg(feature = "copy")]
    fn copy_event(
        &mut self,
        table: &Entity<Table>,
        event: &TallTableEvent,
        cx: &mut Context<Self>,
    ) {
        let TallTableEvent::Copy(copy) = event else {
            return;
        };
        #[cfg(target_family = "wasm")]
        match copy {
            TallTableCopy::Started { .. } => {
                let _ = seiza::marks::mark(COPY_STARTED_MARK);
            }
            TallTableCopy::Copied { .. } => {
                let _ = seiza::marks::mark(COPIED_MARK);
            }
            _ => {}
        }
        if let Some(id) = self.clipboard.event(copy) {
            table.update(cx, |table, cx| {
                if table
                    .copy_progress()
                    .is_some_and(|copying| copying.id == id)
                {
                    table.cancel_copy(cx);
                }
            });
        }
    }

    /// Closes the table, and tells the clipboard's writer (`copy`): a write
    /// still open is rejected. A script's hook (`?perf`).
    #[cfg(all(feature = "copy", target_family = "wasm"))]
    fn close(&mut self, cx: &mut Context<Self>) {
        self.table.update(cx, |table, cx| table.close(cx));
        self.clipboard.closed();
        cx.notify();
    }
}

/// `?groups=`'s `<outer>[,<inner>]` (`group-headers`): `None` for
/// anything else, which leaves the shape's.
#[cfg(all(feature = "group-headers", any(test, target_family = "wasm")))]
fn parse_groups(groups: &str) -> Option<(usize, usize)> {
    let mut parts = groups.split(',');
    let outer = parts.next()?.trim().parse().ok()?;
    let inner = match parts.next() {
        Some(inner) => inner.trim().parse().ok()?,
        None => 0,
    };
    parts.next().is_none().then_some((outer, inner))
}

/// `?sort=`'s `<column>,<asc|desc>` (`sort`), for a column of the
/// `columns`: `None` for anything else, which the table's own refusal
/// would meet with a debug assertion.
#[cfg(all(feature = "sort", target_family = "wasm"))]
fn parse_sort(sort: &str, columns: usize) -> Option<seiza_tall_table::Sort> {
    use seiza_tall_table::{Sort, SortDirection};
    let (column, direction) = sort.split_once(',')?;
    let direction = match direction {
        "asc" => SortDirection::Ascending,
        "desc" => SortDirection::Descending,
        _ => return None,
    };
    let column = column.parse().ok().filter(|column| *column < columns)?;
    Some(Sort::new(column, direction))
}

/// The host's density (`density`): a row height and a text size in px, and
/// a width for every float column, or none (their kind's, scaled).
#[cfg(feature = "density")]
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Density {
    row: f32,
    text: f32,
    width: Option<f32>,
}

/// The dense setting: 18 px rows, 11 px text, 56 px floats.
#[cfg(feature = "density")]
impl Default for Density {
    fn default() -> Self {
        Self {
            row: 18.0,
            text: 11.0,
            width: Some(56.0),
        }
    }
}

/// A number of px the host's density takes: finite and positive.
#[cfg(all(feature = "density", any(test, target_family = "wasm")))]
fn px_ok(number: f32) -> bool {
    number.is_finite() && number > 0.0
}

#[cfg(feature = "density")]
impl Density {
    /// `<row>,<text>[,<width>]`, each a positive number of px: `None` for
    /// anything else.
    #[cfg(any(test, target_family = "wasm"))]
    fn parse(setting: &str) -> Option<Self> {
        let mut numbers = setting
            .split(',')
            .map(|number| number.trim().parse::<f32>().ok().filter(|n| px_ok(*n)));
        let (row, text) = (numbers.next()??, numbers.next()??);
        let width = match numbers.next() {
            Some(width) => Some(width?),
            None => None,
        };
        numbers
            .next()
            .is_none()
            .then_some(Self { row, text, width })
    }

    /// A row height and a text size, no width (the hook's): `None` unless
    /// each is a positive number of px, as `parse` takes them.
    #[cfg(target_family = "wasm")]
    fn new(row: f32, text: f32) -> Option<Self> {
        (px_ok(row) && px_ok(text)).then_some(Self {
            row,
            text,
            width: None,
        })
    }

    /// The table's.
    fn density(self) -> seiza_tall_table::Density {
        seiza_tall_table::Density::new(px(self.row), px(self.text))
    }

    /// `columns` with the width set on every float column.
    fn columns(
        self,
        columns: Vec<seiza_tall_table::TallTableColumn>,
    ) -> Vec<seiza_tall_table::TallTableColumn> {
        let Some(width) = self.width else {
            return columns;
        };
        columns
            .into_iter()
            .map(|column| match column.kind() {
                seiza_tall_table::ColumnKind::Float => column.width(px(width)),
                _ => column,
            })
            .collect()
    }
}

/// Publishes [`REPLACE_HOOK`]: in the base, so its `size` measures
/// `replace_rows`. The source's rows are the table's count at a call while
/// it's unstrided (the tail feed's grown ones among them), kept through a
/// strided source (rows the feed adds to one aren't counted). It enters
/// GPUI through its foreground executor, so it's happened by the next
/// turn.
#[cfg(target_family = "wasm")]
fn replace_hook(
    recorded: impl Fn() -> Vec<u64> + 'static,
    window: &mut Window,
    cx: &mut Context<Host>,
) {
    use seiza_tall_table::ViewAt;
    use wasm_bindgen::JsValue;
    use wasm_bindgen::closure::Closure;

    let (app, host, handle) = (cx.to_async(), cx.weak_entity(), window.window_handle());
    // The source's own rows, taken while it's unstrided: a strided count
    // times its stride would overshoot by up to the stride.
    let unstrided = std::rc::Rc::new(std::cell::Cell::new(0u64));
    type Hook = dyn Fn(f64, JsValue, JsValue, JsValue) -> bool;
    let hook = Closure::<Hook>::new(
        move |stride: f64, at: JsValue, page_rows: JsValue, prefetch: JsValue| {
            let whole = |number: f64| number.fract() == 0.0 && (0.0..=9e15).contains(&number);
            if !whole(stride) || stride < 1.0 {
                return false;
            }
            let at = match (at.as_string().as_deref(), at.as_f64()) {
                (Some("top"), _) => ViewAt::Top,
                (Some("end"), _) => ViewAt::End,
                (None, Some(row)) if whole(row) => ViewAt::Row(row as u64),
                _ => return false,
            };
            let paging = match (page_rows.as_f64(), prefetch.as_f64()) {
                (Some(page_rows), Some(prefetch))
                    if whole(page_rows) && page_rows >= 1.0 && whole(prefetch) =>
                {
                    Some((page_rows as u64, prefetch as u64))
                }
                _ if page_rows.is_undefined() && prefetch.is_undefined() => None,
                _ => return false,
            };
            let stride = stride as u64;
            let (mut cx, host, unstrided) = (app.clone(), host.clone(), unstrided.clone());
            app.foreground_executor()
                .spawn(async move {
                    let _ = cx.update_window(handle, |_, _, cx| {
                        host.update(cx, |host, cx| {
                            host.table.update(cx, |table, cx| {
                                if table.delegate().stride() == 1 {
                                    unstrided.set(table.rows());
                                }
                                let rows = unstrided.get();
                                table.delegate_mut().set_stride(stride);
                                #[cfg(feature = "find")]
                                table.delegate().hold(rows.div_ceil(stride));
                                let rows = rows.div_ceil(stride);
                                match paging {
                                    Some((page_rows, prefetch)) => {
                                        let mut paging = table.paging();
                                        paging.page_rows = page_rows;
                                        paging.prefetch = prefetch;
                                        table.delegate().record_reads();
                                        table.replace_rows_with(rows, at, paging, cx);
                                    }
                                    None => table.replace_rows(rows, at, cx),
                                }
                            })
                        })
                    });
                })
                .detach();
            true
        },
    );
    tall_table_bridge::js::set_global(REPLACE_HOOK, &hook.into_js_value());
    let reads = Closure::<dyn Fn() -> Vec<f64>>::new(move || {
        recorded().into_iter().map(|row| row as f64).collect()
    });
    tall_table_bridge::js::set_global(PAGED_READS_HOOK, &reads.into_js_value());
}

/// What the scripts' hooks read of the source (with `copy` or `sort`
/// `MemoryRows::exact`, with `sort` `MemoryRows::source_row`).
#[cfg(all(
    any(
        feature = "copy",
        feature = "sort",
        feature = "pin",
        feature = "density",
        feature = "follow",
        feature = "reorder",
        feature = "clicks",
        feature = "hide",
        feature = "find",
        feature = "popover",
        feature = "header-icon",
        feature = "footer"
    ),
    target_family = "wasm"
))]
struct Source {
    #[cfg(any(feature = "copy", feature = "sort", feature = "reorder"))]
    exact: Box<dyn Fn(u64, usize) -> Option<String>>,
    #[cfg(feature = "sort")]
    source_row: Box<dyn Fn(u64) -> u64>,
    /// The table's columns (`sort`: every one sortable; `reorder`; `hide`;
    /// `header-icon`).
    #[cfg(any(
        feature = "sort",
        feature = "reorder",
        feature = "hide",
        feature = "header-icon"
    ))]
    columns: usize,
    #[cfg(feature = "sort")]
    drained: Box<dyn Fn() -> u64>,
}

/// Publishes the scripts' hooks (`?perf`, `copy`, `sort`, `pin`,
/// `density`, `follow`, `reorder`, or `clicks`): with
/// `copy`, `sort`, or `reorder` [`EXACT_HOOK`], with `copy` [`HEAP_HOOK`],
/// [`SELECT_HOOK`], and [`CLOSE_HOOK`], with `sort` [`SORT_HOOK`],
/// [`SOURCE_ROW_HOOK`], and [`DRAINED_HOOK`], with `pin` [`PIN_HOOK`], with
/// `density` [`DENSITY_HOOK`], with `follow` [`LET_GO_HOOK`], with
/// `reorder` [`MOVE_HOOK`] and [`ORDER_HOOK`], with `clicks`
/// [`CTRL_CONTEXT_HOOK`], with `hide` [`HIDE_HOOK`], with `find`
/// [`FIND_HOOK`], [`FIND_NEXT_HOOK`], and [`FIND_PREVIOUS_HOOK`], with
/// `header-icon` [`ICON_HOOK`], with `footer` [`FOOTER_HOOK`].
/// Those that change the table enter GPUI through its foreground executor,
/// so they've happened by the next turn.
#[cfg(all(
    any(
        feature = "copy",
        feature = "sort",
        feature = "pin",
        feature = "density",
        feature = "follow",
        feature = "reorder",
        feature = "clicks",
        feature = "hide",
        feature = "find",
        feature = "popover",
        feature = "header-icon",
        feature = "footer"
    ),
    target_family = "wasm"
))]
fn script_hooks(source: Source, window: &mut Window, cx: &mut Context<Host>) {
    use wasm_bindgen::closure::Closure;

    let set = |name, hook: wasm_bindgen::JsValue| tall_table_bridge::js::set_global(name, &hook);
    let Source {
        #[cfg(any(feature = "copy", feature = "sort", feature = "reorder"))]
        exact,
        #[cfg(feature = "sort")]
        source_row,
        #[cfg(any(
            feature = "sort",
            feature = "reorder",
            feature = "hide",
            feature = "header-icon"
        ))]
        columns,
        #[cfg(feature = "sort")]
        drained,
    } = source;
    #[cfg(any(feature = "copy", feature = "sort", feature = "reorder"))]
    set(
        EXACT_HOOK,
        // `null` for NULL: wasm-bindgen would answer `None` as `undefined`.
        Closure::<dyn Fn(f64, f64) -> wasm_bindgen::JsValue>::new(move |row: f64, column: f64| {
            exact(row as u64, column as usize)
                .map_or(wasm_bindgen::JsValue::NULL, |text| text.as_str().into())
        })
        .into_js_value(),
    );
    #[cfg(feature = "sort")]
    {
        set(
            SOURCE_ROW_HOOK,
            Closure::<dyn Fn(f64) -> f64>::new(move |row: f64| source_row(row as u64) as f64)
                .into_js_value(),
        );
        set(
            DRAINED_HOOK,
            Closure::<dyn Fn() -> f64>::new(move || drained() as f64).into_js_value(),
        );
    }
    type Update = Box<dyn FnOnce(&mut Host, &mut Window, &mut Context<Host>)>;
    let (app, host, handle) = (cx.to_async(), cx.weak_entity(), window.window_handle());
    let enter = move |update: Update| {
        let (mut cx, host) = (app.clone(), host.clone());
        app.foreground_executor()
            .spawn(async move {
                let _ = cx.update_window(handle, |_, window, cx| {
                    host.update(cx, |host, cx| update(host, window, cx))
                });
            })
            .detach();
    };
    #[cfg(feature = "sort")]
    {
        let on_sort = enter.clone();
        set(
            SORT_HOOK,
            Closure::<dyn Fn(f64, String) -> bool>::new(move |column: f64, direction: String| {
                use seiza_tall_table::{Sort, SortDirection};
                let direction = match direction.as_str() {
                    "ascending" => Some(SortDirection::Ascending),
                    "descending" => Some(SortDirection::Descending),
                    _ => None,
                };
                // A whole column in range, or nothing is sent: the table's
                // own refusal is a debug assertion.
                let sort = match direction {
                    None => None,
                    Some(direction) => {
                        if column.fract() != 0.0 || !(0.0..columns as f64).contains(&column) {
                            return false;
                        }
                        Some(Sort::new(column as usize, direction))
                    }
                };
                on_sort(Box::new(move |host, _, cx| {
                    // Every column sortable: only the source can refuse,
                    // and its refusal leaves the order, which the scripts
                    // read.
                    host.table.update(cx, |table, cx| {
                        drop(table.set_sort(Vec::from_iter(sort), cx))
                    });
                }));
                true
            })
            .into_js_value(),
        );
    }
    #[cfg(feature = "pin")]
    {
        let on_pin = enter.clone();
        set(
            PIN_HOOK,
            Closure::<dyn Fn(f64) -> bool>::new(move |columns: f64| {
                if columns.fract() != 0.0 || !(0.0..=f64::from(u32::MAX)).contains(&columns) {
                    return false;
                }
                on_pin(Box::new(move |host, _, cx| {
                    host.table
                        .update(cx, |table, cx| table.set_pinned(columns as usize, cx));
                }));
                true
            })
            .into_js_value(),
        );
    }
    #[cfg(feature = "density")]
    {
        let on_density = enter.clone();
        set(
            DENSITY_HOOK,
            Closure::<dyn Fn(f64, f64) -> bool>::new(move |row: f64, text: f64| {
                let Some(density) = Density::new(row as f32, text as f32) else {
                    return false;
                };
                on_density(Box::new(move |host, _, cx| {
                    host.table
                        .update(cx, |table, cx| table.set_density(density.density(), cx));
                }));
                true
            })
            .into_js_value(),
        );
    }
    #[cfg(feature = "clicks")]
    {
        let on_ctrl = enter.clone();
        set(
            CTRL_CONTEXT_HOOK,
            Closure::<dyn Fn(bool)>::new(move |on: bool| {
                on_ctrl(Box::new(move |host, _, cx| {
                    host.table
                        .update(cx, |table, _| table.set_ctrl_press_is_context(on));
                    tall_table_bridge::js::set_global(
                        CTRL_CONTEXT_GLOBAL,
                        &wasm_bindgen::JsValue::from_bool(on),
                    );
                }));
            })
            .into_js_value(),
        );
    }
    #[cfg(feature = "follow")]
    {
        let on_let_go = enter.clone();
        set(
            LET_GO_HOOK,
            Closure::<dyn Fn()>::new(move || {
                on_let_go(Box::new(|host, _, cx| {
                    host.table.update(cx, |table, cx| table.let_go(cx));
                }));
            })
            .into_js_value(),
        );
    }
    #[cfg(feature = "reorder")]
    {
        let on_move = enter.clone();
        set(
            MOVE_HOOK,
            Closure::<dyn Fn(f64, f64, f64) -> bool>::new(move |start: f64, end: f64, to: f64| {
                let whole =
                    |value: f64| value.fract() == 0.0 && (0.0..=columns as f64).contains(&value);
                if !(whole(start) && whole(end) && whole(to)) {
                    return false;
                }
                let (start, end, to) = (start as usize, end as usize, to as usize);
                if start >= end || to > columns - (end - start) {
                    return false;
                }
                on_move(Box::new(move |host, _, cx| {
                    host.table
                        .update(cx, |table, cx| table.move_columns(start..end, to, cx));
                }));
                true
            })
            .into_js_value(),
        );
        let on_order = enter.clone();
        set(
            ORDER_HOOK,
            Closure::<dyn Fn(Vec<f64>) -> bool>::new(move |order: Vec<f64>| {
                let mut seen = vec![false; columns];
                let whole = order.len() == columns
                    && order.iter().all(|&index| {
                        index.fract() == 0.0
                            && (0.0..columns as f64).contains(&index)
                            && !std::mem::replace(&mut seen[index as usize], true)
                    });
                if !whole {
                    return false;
                }
                let order: Vec<usize> = order.into_iter().map(|index| index as usize).collect();
                on_order(Box::new(move |host, _, cx| {
                    host.table
                        .update(cx, |table, cx| table.set_order(order, cx));
                }));
                true
            })
            .into_js_value(),
        );
    }
    #[cfg(feature = "hide")]
    {
        let on_hide = enter.clone();
        set(
            HIDE_HOOK,
            // The bare host never changes its columns, so their count at
            // the hooks' start is theirs for good (as the moves' hooks).
            Closure::<dyn Fn(Vec<f64>) -> bool>::new(move |indices: Vec<f64>| {
                let mut hidden = vec![false; columns];
                for index in indices {
                    if index.fract() != 0.0 || !(0.0..columns as f64).contains(&index) {
                        return false;
                    }
                    hidden[index as usize] = true;
                }
                on_hide(Box::new(move |host, _, cx| {
                    host.table
                        .update(cx, |table, cx| table.set_hidden(hidden, cx));
                }));
                true
            })
            .into_js_value(),
        );
    }
    #[cfg(feature = "find")]
    {
        let on_find = enter.clone();
        set(
            FIND_HOOK,
            Closure::<dyn Fn(wasm_bindgen::JsValue) -> bool>::new(
                move |term: wasm_bindgen::JsValue| {
                    let term = match term.as_string() {
                        Some(term) => Some(term),
                        None if term.is_null() || term.is_undefined() => None,
                        None => return false,
                    };
                    on_find(Box::new(move |host, _, cx| {
                        host.table
                            .update(cx, |table, cx| table.set_find(term.map(Into::into), cx));
                    }));
                    true
                },
            )
            .into_js_value(),
        );
        for (name, backward) in [(FIND_NEXT_HOOK, false), (FIND_PREVIOUS_HOOK, true)] {
            let on_step = enter.clone();
            set(
                name,
                Closure::<dyn Fn()>::new(move || {
                    on_step(Box::new(move |host, _, cx| {
                        host.table.update(cx, |table, cx| {
                            if backward {
                                table.find_previous(cx)
                            } else {
                                table.find_next(cx)
                            }
                        });
                    }));
                })
                .into_js_value(),
            );
        }
    }
    #[cfg(feature = "footer")]
    {
        let on_footer = enter.clone();
        set(
            FOOTER_HOOK,
            Closure::<dyn Fn(wasm_bindgen::JsValue) -> bool>::new(
                move |values: wasm_bindgen::JsValue| {
                    use seiza_tall_table::CellValue;
                    // An array or `null`: anything else (`undefined`, a
                    // string, an object) is refused, not reshaped.
                    let values = if values.is_null() {
                        None
                    } else if js_sys::Array::is_array(&values) {
                        let mut cells = Vec::new();
                        for value in js_sys::Array::from(&values).iter() {
                            cells.push(if let Some(text) = value.as_string() {
                                CellValue::Text(text.into())
                            } else if let Some(number) = value.as_f64() {
                                CellValue::Float(number)
                            } else if value.is_null() {
                                CellValue::Null
                            } else {
                                return false;
                            });
                        }
                        Some(cells)
                    } else {
                        return false;
                    };
                    on_footer(Box::new(move |host, _, cx| {
                        host.table
                            .update(cx, |table, cx| table.set_footer(values, cx));
                    }));
                    true
                },
            )
            .into_js_value(),
        );
    }
    #[cfg(feature = "popover")]
    {
        let on_open = enter.clone();
        set(
            POPOVER_OPEN_HOOK,
            Closure::<dyn Fn(f64, f64) -> bool>::new(move |row: f64, column: f64| {
                let whole = |value: f64| value >= 0.0 && value.fract() == 0.0;
                if !whole(row) || !whole(column) {
                    return false;
                }
                let cell = seiza_tall_table::PopoverCell::new(row as u64, column as usize);
                on_open(Box::new(move |host, _, cx| {
                    host.table.update(cx, |table, cx| {
                        table.open_popover(cell, cx);
                    });
                }));
                true
            })
            .into_js_value(),
        );
        let on_close = enter.clone();
        set(
            POPOVER_CLOSE_HOOK,
            Closure::<dyn Fn()>::new(move || {
                on_close(Box::new(|host, _, cx| {
                    host.table.update(cx, |table, cx| table.close_popover(cx));
                }));
            })
            .into_js_value(),
        );
        let on_enter = enter.clone();
        set(
            POPOVER_ENTER_HOOK,
            Closure::<dyn Fn()>::new(move || {
                on_enter(Box::new(|host, window, cx| {
                    let focus = host.table.read(cx).focus_handle().clone();
                    window.focus(&focus, cx);
                    if let Ok(enter) = Keystroke::parse("enter") {
                        window.dispatch_keystroke(enter, cx);
                    }
                }));
            })
            .into_js_value(),
        );
    }
    #[cfg(feature = "header-icon")]
    {
        let on_icon = enter.clone();
        set(
            ICON_HOOK,
            Closure::<dyn Fn(f64, wasm_bindgen::JsValue) -> bool>::new(
                move |column: f64, name: wasm_bindgen::JsValue| {
                    if column.fract() != 0.0 || !(0.0..columns as f64).contains(&column) {
                        return false;
                    }
                    let icon = match name.as_string() {
                        Some(name) => match header_icon(&name) {
                            Some(icon) => Some(icon),
                            None => return false,
                        },
                        None if name.is_null() || name.is_undefined() => None,
                        None => return false,
                    };
                    on_icon(Box::new(move |host, _, cx| {
                        host.table.update(cx, |table, cx| {
                            table.set_column_icon(column as usize, icon, cx)
                        });
                    }));
                    true
                },
            )
            .into_js_value(),
        );
    }
    #[cfg(feature = "copy")]
    copy_hooks(set, enter);
}

/// `copy`'s hooks: [`HEAP_HOOK`], [`SELECT_HOOK`], [`CLOSE_HOOK`].
#[cfg(all(feature = "copy", target_family = "wasm"))]
fn copy_hooks(
    set: impl Fn(&'static str, wasm_bindgen::JsValue),
    enter: impl Fn(Box<dyn FnOnce(&mut Host, &mut Window, &mut Context<Host>)>) + Clone + 'static,
) {
    use seiza_tall_table::TallTableSelection;
    use wasm_bindgen::closure::Closure;

    set(
        HEAP_HOOK,
        Closure::<dyn Fn() -> f64>::new(|| {
            core::arch::wasm32::memory_size::<0>() as f64 * 65_536.0
        })
        .into_js_value(),
    );
    let on_select = enter.clone();
    set(
        SELECT_HOOK,
        Closure::<dyn Fn(String, f64, f64, f64, f64)>::new(
            move |kind: String,
                  anchor_row: f64,
                  anchor_column: f64,
                  head_row: f64,
                  head_column: f64| {
                let (anchor, head) = (
                    (anchor_row as u64, anchor_column as usize),
                    (head_row as u64, head_column as usize),
                );
                let selection = match kind.as_str() {
                    "rows" => Some(TallTableSelection::Rows { anchor, head }),
                    "columns" => Some(TallTableSelection::Columns { anchor, head }),
                    "cells" => Some(TallTableSelection::Cells { anchor, head }),
                    _ => None,
                };
                // Focused as a press would: a script's paste elsewhere took
                // the focus.
                on_select(Box::new(move |host, window, cx| {
                    let focus = host.table.read(cx).focus_handle().clone();
                    window.focus(&focus, cx);
                    host.table
                        .update(cx, |table, cx| table.set_selection(selection, cx));
                }));
            },
        )
        .into_js_value(),
    );
    set(
        CLOSE_HOOK,
        Closure::<dyn Fn()>::new(move || enter(Box::new(|host, _, cx| host.close(cx))))
            .into_js_value(),
    );
}

/// What the host does with `live`, and with `follow`, which turns it on.
#[cfg(feature = "live")]
#[derive(Debug, Clone, Copy, Default)]
pub struct Live {
    /// The tail feed (`follow`).
    #[cfg(feature = "follow")]
    pub tail: Tail,
    /// `?live=<updates/s>`: that many visible rows a second change ([`Feed`]).
    pub feed: Option<f64>,
    /// `?flash` (with `custom-cells`): every float column flashes a change
    /// (`rows::with_flash`).
    #[cfg(feature = "custom-cells")]
    pub flash: bool,
}

/// What the host does with `follow`: the tail feed.
#[cfg(feature = "follow")]
#[derive(Debug, Clone, Copy, Default)]
pub struct Tail {
    /// `?rows=<n>`: the rows at open (the shape's without it).
    pub rows: Option<u64>,
    /// `?append=<rows/s>`: that many rows appended a second ([`Appends`]).
    pub append: Option<f64>,
    /// `?follow`: `follow()` at open.
    pub follow: bool,
}

/// Events at `rate` a second, counted out over the time that passes: a
/// fraction of one carried over (both feeds').
#[cfg(feature = "live")]
struct Rate {
    rate: f64,
    /// Due but not sent: a fraction of one.
    owed: f64,
}

#[cfg(feature = "live")]
impl Rate {
    fn new(rate: f64) -> Self {
        Self { rate, owed: 0.0 }
    }

    /// How many are due after `elapsed`. A gap past `FEED_CATCH_UP` (a
    /// hidden tab's throttled timers) sends that much, not a backlog.
    fn due(&mut self, elapsed: Duration) -> u64 {
        self.owed += self.rate * elapsed.min(FEED_CATCH_UP).as_secs_f64();
        let count = self.owed.floor();
        self.owed -= count;
        count as u64
    }
}

/// Runs `tick` with the time since the last tick about every frame
/// ([`FEED_EVERY`]), until the task drops (both feeds').
#[cfg(feature = "live")]
fn every_frame(
    cx: &mut Context<Host>,
    mut tick: impl FnMut(Duration, &mut AsyncApp) + 'static,
) -> Task<()> {
    cx.spawn(async move |_, cx| {
        let mut last = cx.background_executor().now();
        loop {
            cx.background_executor().timer(FEED_EVERY).await;
            let now = cx.background_executor().now();
            tick(now - last, cx);
            last = now;
        }
    })
}

/// The bare host's tail feed (`follow`): `rate` rows a second appended to
/// the source, a batch about every frame, one `set_rows` each. The rows are
/// a function of their index already, so the source needs only its count.
#[cfg(feature = "follow")]
pub struct Appends {
    rate: Rate,
}

#[cfg(feature = "follow")]
impl Appends {
    pub fn new(rate: f64) -> Self {
        Self {
            rate: Rate::new(rate),
        }
    }

    /// How many rows `elapsed` appends.
    pub fn batch(&mut self, elapsed: Duration) -> u64 {
        self.rate.due(elapsed)
    }

    /// Appends a batch to `table` about every frame, until the task drops.
    fn start(mut self, table: Entity<Table>, cx: &mut Context<Host>) -> Task<()> {
        every_frame(cx, move |elapsed, cx| {
            let count = self.batch(elapsed);
            if count == 0 {
                return;
            }
            #[cfg(target_family = "wasm")]
            let start = seiza::marks::now();
            let rows = table.update(cx, |table, cx| {
                let rows = table.rows() + count;
                #[cfg(feature = "find")]
                table.delegate().hold(rows);
                table.set_rows(rows, cx);
                rows
            });
            #[cfg(target_family = "wasm")]
            {
                tall_table_bridge::js::set_global(APPENDED_GLOBAL, &(rows as f64).into());
                seiza::marks::mark_at(APPENDED_MARK, start);
            }
            #[cfg(not(target_family = "wasm"))]
            let _ = rows;
        })
    }
}

/// The bare host's feed (`live`): `rate` updates a second to random visible
/// rows, seeded, sent in a batch about every frame. Each update bumps its
/// row's version in the source and invalidates the row (each row once a
/// batch), so a re-read answers new floats.
#[cfg(feature = "live")]
pub struct Feed {
    rate: Rate,
    rng: u64,
}

#[cfg(feature = "live")]
impl Feed {
    pub fn new(rate: f64) -> Self {
        Self {
            rate: Rate::new(rate),
            rng: FEED_SEED,
        }
    }

    /// splitmix64.
    fn next(&mut self) -> u64 {
        self.rng = self.rng.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// The rows `elapsed`'s updates change, among `visible`, each once, in
    /// the order first picked.
    pub fn batch(&mut self, elapsed: Duration, visible: std::ops::Range<u64>) -> Vec<u64> {
        let count = self.rate.due(elapsed);
        let span = visible.end.saturating_sub(visible.start);
        let mut rows: Vec<u64> = Vec::new();
        if span == 0 {
            return rows;
        }
        for _ in 0..count {
            let row = visible.start + self.next() % span;
            if !rows.contains(&row) {
                rows.push(row);
            }
        }
        rows
    }

    /// Sends a batch to `table` about every frame, until the task drops.
    fn start(mut self, table: Entity<Table>, cx: &mut Context<Host>) -> Task<()> {
        every_frame(cx, move |elapsed, cx| {
            let sent = table.update(cx, |table, cx| {
                let rows = self.batch(elapsed, table.visible_rows());
                // After the feed's own picking: from here on, the
                // source's and the table's work.
                #[cfg(target_family = "wasm")]
                let start = seiza::marks::now();
                #[cfg(not(target_family = "wasm"))]
                let start = 0.0;
                let mut generation = None;
                for row in rows {
                    table.delegate_mut().bump(row);
                    generation = Some(table.invalidate_rows(row..row + 1, cx));
                }
                generation.map(|generation| (generation, start))
            });
            #[cfg(target_family = "wasm")]
            if let Some((generation, start)) = sent {
                tall_table_bridge::js::set_global(INVALIDATED_GLOBAL, &(generation as f64).into());
                seiza::marks::mark_at(INVALIDATED_MARK, start);
            }
            #[cfg(not(target_family = "wasm"))]
            let _ = sent;
        })
    }
}

impl Render for Host {
    #[cfg(not(feature = "copy"))]
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().p_4().child(TallTable::new(&self.table))
    }

    /// With `copy`, the host's confirmed copy on Cmd+Shift+C.
    #[cfg(feature = "copy")]
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p_4()
            .key_context(HOST_CONTEXT)
            .on_action(cx.listener(|host, _: &CopyConfirmed, _, cx| {
                host.table.update(cx, |table, cx| {
                    let _ = table.copy(cx);
                });
            }))
            .child(TallTable::new(&self.table))
    }
}

#[cfg(all(test, feature = "live"))]
mod tests {
    use std::time::Duration;

    use super::Feed;

    #[cfg(feature = "follow")]
    #[test]
    fn the_tail_feed_appends_its_rate() {
        use super::Appends;
        let mut feed = Appends::new(10_000.0);
        let sent: u64 = (0..100)
            .map(|_| feed.batch(Duration::from_millis(16)))
            .sum();
        // 16 ms of 10k rows a second is 160 rows, every batch.
        assert_eq!(sent, 16_000);
        // A fraction is carried, not lost.
        let mut slow = Appends::new(10.0);
        assert_eq!(slow.batch(Duration::from_millis(50)), 0);
        assert_eq!(slow.batch(Duration::from_millis(50)), 1);
        // A long gap catches up on 100 ms.
        assert_eq!(Appends::new(1000.0).batch(Duration::from_secs(600)), 100);
    }

    #[test]
    fn the_feed_sends_its_rate_over_the_visible_rows() {
        let mut feed = Feed::new(1000.0);
        let mut sent = 0;
        for _ in 0..100 {
            let rows = feed.batch(Duration::from_millis(16), 200..228);
            assert!(rows.iter().all(|row| (200..228).contains(row)));
            let mut distinct = rows.clone();
            distinct.sort_unstable();
            distinct.dedup();
            assert_eq!(distinct.len(), rows.len(), "each row once a batch");
            sent += rows.len();
        }
        // 1,600 updates over 28 rows: about 15 distinct rows a batch.
        assert!((1200..=1600).contains(&sent), "{sent} rows");
        // Seeded: the same rows every run.
        let (mut a, mut b) = (Feed::new(50.0), Feed::new(50.0));
        assert_eq!(
            a.batch(Duration::from_millis(100), 0..28),
            b.batch(Duration::from_millis(100), 0..28)
        );
        // A fraction of an update is carried, not lost.
        let mut slow = Feed::new(10.0);
        assert!(slow.batch(Duration::from_millis(50), 0..28).is_empty());
        assert_eq!(slow.batch(Duration::from_millis(50), 0..28).len(), 1);
        assert!(
            Feed::new(1000.0)
                .batch(Duration::from_secs(1), 5..5)
                .is_empty()
        );
        // A long gap catches up on 100 ms, not on all of it.
        let rows = Feed::new(1000.0).batch(Duration::from_secs(600), 0..1_000_000);
        assert!((90..=100).contains(&rows.len()), "{} rows", rows.len());
    }
}

#[cfg(all(test, feature = "density"))]
mod density_tests {
    use super::Density;

    #[test]
    fn the_density_param_parses() {
        let parse = Density::parse;
        assert_eq!(
            parse("18,11,56"),
            Some(Density {
                row: 18.0,
                text: 11.0,
                width: Some(56.0)
            })
        );
        assert_eq!(
            parse("30,14"),
            Some(Density {
                row: 30.0,
                text: 14.0,
                width: None
            })
        );
        assert_eq!(parse(" 24 , 12.5 "), parse("24,12.5"));
        for bad in [
            "",
            "18",
            "18,",
            "18,x",
            "0,11",
            "18,11,-1",
            "18,11,56,1",
            "18,11,",
        ] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
        assert_eq!(Density::default(), parse("18,11,56").unwrap());
    }
}

#[cfg(all(test, feature = "group-headers"))]
mod group_tests {
    use super::parse_groups;
    use crate::rows::{Shape, with_groups};

    #[test]
    fn groups_parse_their_sizes() {
        assert_eq!(parse_groups("50,10"), Some((50, 10)));
        assert_eq!(parse_groups("6"), Some((6, 0)));
        assert_eq!(parse_groups("0"), Some((0, 0)));
        assert_eq!(parse_groups("6,3,1"), None);
        assert_eq!(parse_groups("six"), None);
    }

    /// The default groups: two levels in both shapes, every column under
    /// a group; `?groups=0` none.
    #[test]
    fn the_shapes_are_grouped() {
        for shape in [Shape::Narrow, Shape::Wide] {
            let (outer, inner) = shape.groups();
            let columns = with_groups(shape.columns(), outer, inner);
            assert!(columns.iter().all(|column| column.group_path().len() == 2));
            assert_eq!(columns[outer].group_path()[0].as_ref(), "g2");
            assert_eq!(columns[inner].group_path()[1].as_ref(), "g1.2");
            let none = with_groups(shape.columns(), 0, 0);
            assert!(none.iter().all(|column| column.group_path().is_empty()));
        }
    }
}
