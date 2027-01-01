//! A workbook opened: what its container is, whether it can be read, and its
//! sheets. Everything a refusal needs is known here, before a row is read
//! and with nothing open touched (`crate/src/opening.rs`, `Beside::Listing`).

use std::cell::Cell;
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::rc::Rc;

use calamine::{DataRef, Reader as _, SheetType, SheetVisible, Xlsx, XlsxError};
use zip::ZipArchive;

/// The most a workbook's file and its shared strings, unzipped, may come to:
/// what the module holds of it, some 1.4 times this at most
/// (`docs/research/tycho-excel.md` at the repo root, "A full sheet read").
/// The sheet's own XML is read through and never held, so its size refuses
/// nothing. A zip that says less of its strings than they are ends at the
/// module's own most (`build.rs`).
pub const MOST: u64 = 1 << 30;

/// Why a workbook isn't opened. The words are the app's (`crate/src/xlsx.rs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// Protected by a password.
    Password,
    /// An old workbook (`.xls`).
    Old,
    /// A zip that holds another kind of workbook (`.xlsb`, `.ods`).
    Other,
    /// No workbook at all.
    NotOne,
    /// A zip with its end missing.
    CutShort,
    /// Past [`MOST`].
    TooLarge,
    /// No sheet has a cell with anything in it.
    NoCells,
    /// Damaged, or written as no program should.
    Damaged,
}

impl Refused {
    /// Its word for the app.
    pub fn word(&self) -> &'static str {
        match self {
            Self::Password => "password",
            Self::Old => "old",
            Self::Other => "other",
            Self::NotOne => "not-one",
            Self::CutShort => "cut-short",
            Self::TooLarge => "too-large",
            Self::NoCells => "no-cells",
            Self::Damaged => "damaged",
        }
    }
}

/// A sheet, as the workbook lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    pub name: String,
    pub hidden: bool,
    /// A chart, or a sheet of macros or a dialog's: nothing to read.
    pub chart: bool,
    /// It has a cell with something in it. A sheet whose XML can't be read
    /// says so when it's opened, so it counts as one that has.
    pub cells: bool,
}

/// The file, held once: `calamine` reads it, and the scan of a sheet's XML
/// for what its cells don't say ([`crate::scan`]).
#[derive(Clone)]
pub(crate) struct Shared(Rc<Vec<u8>>);

impl AsRef<[u8]> for Shared {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

/// The workbook's bytes, with how far into them the last read was: a sheet's
/// progress ([`Book::share`]).
pub struct Bytes {
    inner: Cursor<Shared>,
    at: Rc<Cell<u64>>,
}

impl Read for Bytes {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(into)?;
        self.at.set(self.inner.position());
        Ok(read)
    }
}

impl Seek for Bytes {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.inner.seek(to)
    }
}

pub struct Book {
    pub(crate) book: Xlsx<Bytes>,
    at: Rc<Cell<u64>>,
    /// Where each part's bytes lie in the file.
    parts: Vec<std::ops::Range<u64>>,
    pub(crate) bytes: Shared,
}

const ZIP: &[u8] = b"PK";
/// The container an old workbook and an encrypted one share.
const OLE: &[u8] = &[0xD0, 0xCF, 0x11, 0xE0];

/// Whether the zip's list of its parts' types has a workbook's main one,
/// whatever its name: a program may give it any, which `calamine` follows.
fn typed(zip: &mut ZipArchive<Cursor<&[u8]>>) -> bool {
    /// More than any program's list takes.
    const LIST: u64 = 4 << 20;
    let Ok(part) = zip.by_name("[Content_Types].xml") else {
        return false;
    };
    let mut list = String::new();
    // A workbook kept inside a document has another type, with no `main`.
    part.take(LIST).read_to_string(&mut list).is_ok()
        && [
            "spreadsheetml.sheet.main+xml",
            "spreadsheetml.template.main+xml",
            "ms-excel.sheet.macroEnabled.main+xml",
            "ms-excel.template.macroEnabled.main+xml",
        ]
        .iter()
        .any(|kind| list.contains(kind))
}

/// What the zip's directory says: each part's place, or why it isn't read.
fn directory(bytes: &[u8], most: u64) -> Result<Vec<std::ops::Range<u64>>, Refused> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| Refused::CutShort)?;
    let typed = typed(&mut zip);
    let named = |ending: &str| {
        let mut names = zip.file_names().flatten();
        names.any(|name| name.to_ascii_lowercase().ends_with(ending))
    };
    if !named("workbook.xml") && !typed {
        let other = named("workbook.bin") || (named("mimetype") && named("content.xml"));
        return Err(if other {
            Refused::Other
        } else {
            Refused::NotOne
        });
    }
    let mut held = bytes.len() as u64;
    let mut parts = Vec::new();
    for at in 0..zip.len() {
        let part = zip.by_index_raw(at).map_err(|_| Refused::Damaged)?;
        let strings = part
            .name()
            .is_ok_and(|name| name.to_ascii_lowercase().ends_with("sharedstrings.xml"));
        if strings {
            held = held.saturating_add(part.size());
        }
        let start = part.data_start().unwrap_or_default();
        parts.push(start..start.saturating_add(part.compressed_size()));
    }
    if held > most {
        return Err(Refused::TooLarge);
    }
    Ok(parts)
}

impl Book {
    pub fn open(bytes: Vec<u8>) -> Result<Self, Refused> {
        Self::within(bytes, MOST)
    }

    /// The same under a test's own most.
    pub fn within(bytes: Vec<u8>, most: u64) -> Result<Self, Refused> {
        let ole = bytes.starts_with(OLE);
        let parts = if ole {
            Vec::new()
        } else if bytes.starts_with(ZIP) {
            directory(&bytes, most)?
        } else {
            return Err(Refused::NotOne);
        };
        let at = Rc::new(Cell::new(0));
        let bytes = Shared(Rc::new(bytes));
        let reader = Bytes {
            inner: Cursor::new(bytes.clone()),
            at: at.clone(),
        };
        let book = Xlsx::new(reader).map_err(|error| match error {
            XlsxError::Password => Refused::Password,
            _ if ole => Refused::Old,
            _ => Refused::Damaged,
        })?;
        Ok(Self {
            book,
            at,
            parts,
            bytes,
        })
    }

    /// The sheets in the workbook's order, each looked into as far as its
    /// first cell with something in it.
    pub fn sheets(&mut self) -> Vec<Sheet> {
        let listed: Vec<(String, bool, bool)> = self
            .book
            .sheets_metadata()
            .iter()
            .map(|sheet| {
                let hidden = sheet.visible != SheetVisible::Visible;
                (
                    sheet.name.clone(),
                    hidden,
                    sheet.typ != SheetType::WorkSheet,
                )
            })
            .collect();
        listed
            .into_iter()
            .map(|(name, hidden, chart)| Sheet {
                cells: !chart && self.has_cells(&name),
                name,
                hidden,
                chart,
            })
            .collect()
    }

    fn has_cells(&mut self, name: &str) -> bool {
        let Ok(mut cells) = self.book.worksheet_cells_reader(name) else {
            return true;
        };
        loop {
            match cells.next_cell() {
                Ok(Some(cell)) if *cell.get_value() == DataRef::Empty => {}
                Ok(None) => return false,
                Ok(Some(_)) | Err(_) => return true,
            }
        }
    }

    /// How far the sheet's part now read is, 0 to 1: a sheet's XML is read
    /// in order, so it's how much of its zipped bytes are behind it.
    pub(crate) fn share(&self) -> impl Fn() -> f64 + use<> {
        let (at, parts) = (self.at.clone(), self.parts.clone());
        move || {
            let at = at.get();
            let part = parts.iter().find(|part| part.start < at && at <= part.end);
            part.map_or(0.0, |part| {
                (at - part.start) as f64 / (part.end - part.start) as f64
            })
        }
    }
}

/// The sheet a workbook opens at: its first visible one with cells, else the
/// first hidden one that has some.
pub fn first(sheets: &[Sheet]) -> Option<usize> {
    let of = |hidden: bool| {
        sheets
            .iter()
            .position(|sheet| sheet.cells && sheet.hidden == hidden)
    };
    of(false).or_else(|| of(true))
}

#[cfg(test)]
mod tests;
