//! What a view's link says, every word the app's (`docs/DECISIONS.md`,
//! "Scope", 2026-12-19, "A view's link…", "A link is input from
//! outside…", "A link's view is said on the first screen before the file
//! is chosen…", and "A view's link in the workbench as built…"):
//!
//! - **Share's "Copy link"** ([`CopyLinkView`]): its line, or why the view
//!   has no link ([`super::address::NoLink`]), said before the press; what
//!   the copy says once it lands ([`COPIED`]) or the clipboard refuses it
//!   ([`UNWRITTEN`]).
//! - **A link followed** ([`LinkView`]): the first screen's block (Link 1;
//!   a remote file's ask names the view, Link 4), the view in plain words
//!   ([`what`]), the file's name as a hint, and its two presses; or the one
//!   line of a link that can't be read (Link 2).
//! - **What is said as the link's view opens, or doesn't:** the log's
//!   entry ([`opened`]), a file it doesn't fit ([`unfit`]), the offer over
//!   an open file ([`offer`]), and its corrections not taken there
//!   ([`not_read`]).
//!
//! Every name here is text from outside: said as a reply says one, in
//! quotes, cut, its hidden characters escaped ([`crate::command::said`]),
//! or drawn as data by the page apart from Tycho's words.
//!
//! Pure: natively tested.

use serde::Serialize;

use super::address::NoLink;
use super::{Misfit, OPEN_AS_ALL_ROWS, Written, WrittenOf};
use crate::command::said;
use crate::read::Corrections;
use crate::view::SourceKind;

#[cfg(test)]
mod tests;

/// "Copy link"'s line, before a press.
pub const COPY_LINE: &str = "This view's filters and sort as a URL. The file isn't in it.";

/// What the copy says once the clipboard took it.
pub const COPIED: &str = "Link copied. It holds this view's name, filters, and sort, and the file's name. Never the file.";

/// The same of a view of a workbook's sheet.
pub const COPIED_SHEET: &str = "Link copied. It holds this view's name, filters, and sort, and the file's and the sheet's names. Never the file.";

/// What it says where the browser refused the clipboard.
pub const UNWRITTEN: &str = "The browser refused the clipboard. The link wasn't copied.";

/// The block's lead (Link 1).
pub const LEAD: &str = "A link brought you here with a view, to open over your own file";

/// A remote file's ask, before the view's name (Link 4).
pub const REMOTE_LEAD: &str = "With a view of it:";

/// The block's primary press, Enter's: the file dialog.
pub const CHOOSE: &str = "Choose the file…";

/// The sample's: its download.
pub const OPEN_SAMPLE: &str = "Open the sample";

/// The block's other press, Escape's.
pub const DISMISS: &str = "Dismiss the link";

/// The block's foot.
pub const FOOT: &str = "The link holds no file: yours stays in this tab";

/// A view with no name of its own, as the block names it.
const UNNAMED: &str = "A view";

/// The offer's button over an open file.
pub const OPEN_THE_VIEW: &str = "Open the view";

/// The offer's button where the view is of another sheet of the open
/// workbook (Excel 9).
pub const OPEN_IT_THERE: &str = "Open it there";

/// The offer pressed while a CSV is still read: kept.
pub fn loading() -> String {
    crate::table::still_loading("open the link's view")
}

/// Before the file's name, in the block's hint.
pub const MADE_OVER: &str = "It was made over";

/// Share's "Copy link" (`web/src/frame/state.ts`, `CopyLink`): its line,
/// and whether the view has no link.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyLinkView {
    pub line: String,
    /// The view has no link: its line says why, and the item takes no
    /// press.
    pub refused: bool,
}

impl CopyLinkView {
    /// The item for a view whose link is `link`: written, or why not.
    pub fn of(link: &Result<String, NoLink>) -> Self {
        match link {
            Ok(_) => Self {
                line: COPY_LINE.into(),
                refused: false,
            },
            Err(why) => Self {
                line: why.to_string(),
                refused: true,
            },
        }
    }
}

/// A link followed, as the page draws it (`web/src/frame/state.ts`,
/// `LinkView`): the first screen's block where its view was read, or the
/// one line where it wasn't.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkView {
    /// The page's address after its `#` as the link brought it, whole:
    /// the page takes the view out of its own address once this is gone.
    pub fragment: String,
    /// The view, read; none for one that can't be.
    pub block: Option<LinkBlock>,
    /// Why the view can't be read, in one line under the first screen's
    /// group (Link 2); none where it was.
    pub refused: Option<&'static str>,
}

/// The block's words (Link 1; Link 4's line in the ask).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkBlock {
    pub lead: &'static str,
    /// The view's name, the link writer's text: drawn as data.
    pub name: String,
    /// Its filters, grouping, and sort in words ([`what`]).
    pub what: String,
    /// The file it was made over, after [`MADE_OVER`]: the link writer's
    /// text, cut and its hidden characters taken out, drawn as data apart
    /// from Tycho's words. None for the sample's and a remote file's.
    pub file: Option<String>,
    /// [`MADE_OVER`] where `file` is drawn.
    pub over: Option<&'static str>,
    /// What to do, after the file's name where one is drawn; none for a
    /// remote file's, which the ask opens.
    pub hint: Option<String>,
    /// Where the file comes from: `device`, `sample` (its download on the
    /// primary press), or `url` (the ask's).
    pub from: &'static str,
    /// The primary press, Enter's; none for a remote file's.
    pub choose: Option<&'static str>,
    pub dismiss: &'static str,
    pub foot: &'static str,
}

impl LinkView {
    /// A link whose view was read: the block.
    pub fn read(fragment: &str, written: &Written) -> Self {
        let kind = written.source.kind;
        let file = crate::remote::shown_name(&written.source.name);
        let (from, file, hint, choose) = match kind {
            SourceKind::Sample => (
                "sample",
                None,
                Some(
                    "It was made over Tycho's sample: open it, or drop a file with the same \
                     columns."
                        .to_owned(),
                ),
                Some(OPEN_SAMPLE),
            ),
            SourceKind::Url => ("url", None, None, None),
            SourceKind::Parquet | SourceKind::Csv | SourceKind::Jsonl | SourceKind::Xlsx => (
                "device",
                Some(file),
                Some(format!(
                    "{}: choose that file or drop it here, or one with the same columns.",
                    match &written.source.sheet {
                        Some(sheet) => format!(", its sheet {}", said(sheet)),
                        None => String::new(),
                    }
                )),
                Some(CHOOSE),
            ),
        };
        Self {
            fragment: fragment.to_owned(),
            block: Some(LinkBlock {
                lead: if from == "url" { REMOTE_LEAD } else { LEAD },
                name: name(written),
                what: what(written),
                over: file.as_ref().map(|_| MADE_OVER),
                file,
                hint,
                from,
                choose,
                dismiss: DISMISS,
                foot: FOOT,
            }),
            refused: None,
        }
    }

    /// A link whose view couldn't be read: its one line.
    pub fn unread(fragment: &str, line: &'static str) -> Self {
        Self {
            fragment: fragment.to_owned(),
            block: None,
            refused: Some(line),
        }
    }
}

/// The view's name as the block draws it: its own, or "A view".
pub fn name(written: &Written) -> String {
    written
        .name
        .clone()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| UNNAMED.into())
}

/// The view in plain words, each column the link names said as a reply
/// says one: `Filters on "orbit" and "launch_date", sorted by
/// "launch_date".` What it is made of first, then its filters, then its
/// sort; a view of plain rows "All of the file's rows, as it has them."
pub fn what(written: &Written) -> String {
    let mut parts: Vec<String> = Vec::new();
    let keys_of = |grouping: &super::WrittenGrouping| {
        let keys: Vec<String> = grouping.keys.iter().map(|key| said(&key.column)).collect();
        crate::command::list(keys.iter().map(String::as_str), "and")
    };
    match &written.of {
        Some(WrittenOf::Grouping(grouping)) => {
            let mut part = format!("grouped by {}", keys_of(grouping));
            if let Some(across) = &grouping.across {
                part.push_str(&format!(" across {}", said(&across.column)));
            }
            parts.push(part);
        }
        Some(WrittenOf::AllRows { grouping, .. }) => {
            parts.push(format!("the rows of a grouping by {}", keys_of(grouping)));
        }
        None => {}
    }
    let mut columns: Vec<&str> = Vec::new();
    for filter in written.filters.drawn() {
        if !columns.contains(&filter.column.as_str()) {
            columns.push(&filter.column);
        }
    }
    if !columns.is_empty() {
        let names: Vec<String> = columns.iter().map(|column| said(column)).collect();
        let list = crate::command::list(names.iter().map(String::as_str), "and");
        parts.push(format!("filters on {list}"));
    }
    if let Some(sort) = &written.sort {
        parts.push(format!("sorted by {}", said(&sort.column)));
    }
    if parts.is_empty() {
        let of = match written.source.sheet {
            Some(_) => "sheet",
            None => "file",
        };
        return format!("All of the {of}'s rows, as it has them.");
    }
    let mut line = parts.join(", ");
    if let Some(first) = line.get(..1) {
        line = format!("{}{}", first.to_uppercase(), &line[1..]);
    }
    line.push('.');
    line
}

/// The log's entry as the link's view opens.
pub fn opened(name: &str) -> String {
    format!("Opened the link's view {}.", said(name))
}

/// The notice where the file doesn't fit the link's view: it's open as
/// All rows, the columns named.
pub fn unfit(why: &Misfit) -> String {
    format!("{why} {OPEN_AS_ALL_ROWS}")
}

/// The notice offering a link's view over the open file, `file`
/// (a link pasted into the address bar): with [`OPEN_THE_VIEW`].
pub fn offer(name: &str, file: &str) -> String {
    format!(
        "A link brought the view {}. Open it over {}?",
        said(name),
        crate::remote::shown_name(file)
    )
}

/// Where a link's view of a workbook's sheet opens over an open workbook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnSheet {
    /// The sheet shown; or the view or the file is no workbook's, and the
    /// view is checked by its columns alone.
    Here,
    /// Another sheet of it.
    There,
    /// A sheet it doesn't have, or one with no cells.
    Nowhere,
}

/// Where `written` opens over the open workbook's `sheets`, `shown` the one
/// shown; no sheets, for a file that isn't a workbook.
pub fn on_sheet(written: &Written, sheets: &[crate::xlsx::Sheet], shown: &str) -> OnSheet {
    match &written.source.sheet {
        Some(sheet) if !sheets.is_empty() && sheet != shown => {
            if sheets.iter().any(|has| has.name == *sheet && has.cells) {
                OnSheet::There
            } else {
                OnSheet::Nowhere
            }
        }
        _ => OnSheet::Here,
    }
}

/// The notice offering a link's view of `sheet` over another sheet of the
/// same workbook (Excel 9): with [`OPEN_IT_THERE`].
pub fn offer_there(name: &str, sheet: &str) -> String {
    format!(
        "The link's view {} is of the sheet {}.",
        said(name),
        said(sheet)
    )
}

/// What is said where the workbook `file` has no `sheet` with cells for the
/// link's view `name`: it isn't opened.
pub fn no_sheet(name: &str, sheet: &str, file: &str) -> String {
    format!(
        "The link's view {} is of the sheet {}, and {} has no cells on a sheet of that name.",
        said(name),
        said(sheet),
        crate::remote::shown_name(file)
    )
}

/// What is said where a link's view of a CSV or a sheet reads the open file
/// otherwise than it's read now: not taken, and said; none where it reads it
/// the same way.
pub fn not_read(link: &Corrections, file: &Corrections) -> Option<String> {
    let only = |link: &[String], file: &[String]| -> Vec<String> {
        let asked = link.iter().filter(|name| !file.contains(name));
        asked.cloned().collect()
    };
    let (as_text, as_numbers, as_dates) = (
        only(&link.as_text, &file.as_text),
        only(&link.as_numbers, &file.as_numbers),
        only(&link.as_dates, &file.as_dates),
    );
    let differs = !(as_text.is_empty() && as_numbers.is_empty() && as_dates.is_empty())
        || (link.header.is_some() && link.header != file.header)
        || (link.delimiter.is_some() && link.delimiter != file.delimiter)
        || (link.first_row.is_some() && link.first_row != file.first_row)
        || (link.dates.is_some() && link.dates != file.dates)
        || (link.numbers.is_some() && link.numbers != file.numbers);
    if !differs {
        return None;
    }
    // Only what the link asks that the file isn't read with: a setting it
    // leaves as found, or a column the file reads so already, is no
    // difference.
    let before = Corrections {
        as_text: Vec::new(),
        as_numbers: Vec::new(),
        as_dates: Vec::new(),
        ..file.clone()
    };
    let wanted = Corrections {
        as_text,
        as_numbers,
        as_dates,
        delimiter: link.delimiter.or(file.delimiter),
        first_row: link.first_row.or(file.first_row),
        dates: link.dates.or(file.dates),
        numbers: link.numbers.or(file.numbers),
        header: link.header.or(file.header),
    };
    Some(format!(
        "The link's view reads {}. This file stays as it's read now.",
        wanted.said_since(&before)
    ))
}
