//! A GPUI table that reads every row of a source a page at a time from a
//! [`TallTableDelegate`] and draws only where the viewport is, smooth from a
//! hundred rows to tens of millions.
//!
//! Not gpui-kit's `DataTable`: its `uniform_list` positions rows in f32
//! pixels, which loses precision past ~16 M px (see `scroll.rs`). This one
//! keeps the scroll position in rows, draws the visible rows and columns
//! itself, and owns its scrollbars. Rows whose page isn't loaded yet draw as
//! placeholders; a frame never waits on data.
//!
//! [`TallTableState`] is the entity (scroll position, page cache, hover), and
//! [`TallTable`] the element that draws it with its keys and focus. It knows
//! no app: what it shows to a host (first rows, failed reads, probes for
//! scripts) goes out as [`TallTableEvent`]s.

// Every public item says what it is, and `pub` means public: an item or a
// field only the crate uses is `pub(crate)` (`unreachable_pub` checks the
// items; a private struct's fields are by hand).
#![warn(missing_docs, unreachable_pub)]

mod activity;
mod cells_text;
#[cfg(feature = "clicks")]
mod click;
mod column;
#[cfg(feature = "copy")]
mod copy;
mod delegate;
#[cfg(feature = "density")]
mod density;
#[cfg(feature = "find")]
mod find;
#[cfg(all(feature = "live", feature = "custom-cells"))]
mod flash;
mod format;
#[cfg(feature = "group-headers")]
mod groups;
#[cfg(feature = "header-icon")]
mod header_icon;
mod pages;
#[cfg(feature = "custom-cells")]
mod paint;
#[cfg(feature = "pin")]
mod pin;
#[cfg(feature = "popover")]
mod popover;
mod probe;
#[cfg(feature = "reorder")]
mod reorder;
mod scroll;
#[cfg(feature = "select")]
mod selection;
#[cfg(feature = "sort")]
mod sort;
mod state;
mod tall_table;

pub use activity::ActivityStats;
#[cfg(feature = "clicks")]
pub use click::{ClickKind, ClickTarget, TallTableClick};
pub use column::{ColumnKind, TallTableColumn};
#[cfg(feature = "copy")]
pub use copy::{CopyFailure, CopyId, CopyOptions, CopyProgress, TallTableCopy};
pub use delegate::{CellValue, PageError, PageLoad, TallTableDelegate, TallTablePage};
#[cfg(feature = "density")]
pub use density::Density;
#[cfg(feature = "find")]
pub use find::{FindLoad, FindOutcome, FindQuery, FoundCell};
#[cfg(feature = "format")]
pub use format::{DateFormat, NumberFormat, Sign};
#[cfg(feature = "header-icon")]
pub use header_icon::{HeaderIcon, HeaderIconPress};
#[cfg(feature = "custom-cells")]
pub use paint::{Bar, CellPaint, Domain, Ramp};
#[cfg(feature = "popover")]
pub use popover::{PopoverButton, PopoverCell, PopoverCells, PopoverCue};
#[cfg(feature = "footer")]
pub use probe::FooterProbe;
#[cfg(feature = "group-headers")]
pub use probe::GroupProbe;
#[cfg(feature = "custom-cells")]
pub use probe::PaintProbe;
pub use probe::{CellProbe, ColumnProbe, TallTableLayout, TallTableProbe};
#[cfg(feature = "popover")]
pub use probe::{CueProbe, PopoverProbe};
#[cfg(feature = "find")]
pub use probe::{FindProbe, FoundProbe};
#[cfg(feature = "select")]
pub use selection::{Cell, Selectable, TallTableSelection};
#[cfg(feature = "sort")]
pub use sort::{Sort, SortColors, SortDirection, SortIcons, SortRefused};
pub use state::{
    ActivityOptions, Paging, TallTableEvent, TallTableState, TallTableStats, ViewAt, init,
};
pub use tall_table::TallTable;

/// A theme color, resolved each frame, so a theme change follows (a fixed
/// color is `|_| hsla(…)`): `custom-cells`' ramps and bars, `header-icon`'s
/// glyph and fill, and `sort`'s arrows.
#[cfg(any(feature = "custom-cells", feature = "header-icon", feature = "sort"))]
pub type Stop = fn(&gpui_kit::component::Theme) -> gpui_kit::Hsla;
