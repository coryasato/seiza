//! Tycho's reader of an `.xlsx`: a wasm module of its own, fetched only when
//! a workbook is opened, run in a worker of its own (`web/src/xlsx/`), and
//! nothing of it in the app's wasm or DuckDB's worker (`docs/DECISIONS.md`,
//! "Scope", 2026-12-30, "A workbook is read and written by one Rust module of
//! Tycho's own…"). The app's half, which makes its rows DuckDB's tables, is
//! `crate/src/xlsx.rs`; what crosses between them is [`Said`], and nothing
//! here knows DuckDB.
//!
//! - `book.rs`: the container, why it isn't opened, and the sheets.
//! - `header.rs`: which row names the columns, and the names.
//! - `cells.rs`: a cell as its kind and its value.
//! - `sheet.rs`: a sheet's rows in pieces of CSV.

pub mod book;
pub mod cells;
pub mod header;
#[cfg(test)]
mod memory_cap;
pub mod sheet;
#[cfg(test)]
mod testing;

pub use book::{Book, Refused, Sheet, first};
pub use sheet::{PIECE, Piece, Said, Start};

#[cfg(target_family = "wasm")]
mod web {
    use js_sys::{Array, Function, Object, Reflect, Uint8Array};
    use wasm_bindgen::prelude::*;

    use super::{PIECE, Said};

    fn object(fields: &[(&str, JsValue)]) -> Object {
        let object = Object::new();
        for (name, value) in fields {
            let _ = Reflect::set(&object, &JsValue::from_str(name), value);
        }
        object
    }

    fn strings(texts: &[String]) -> JsValue {
        texts
            .iter()
            .map(|text| JsValue::from_str(text))
            .collect::<Array>()
            .into()
    }

    /// A workbook in the module's worker: its bytes given in parts, so the
    /// worker never holds the file twice, then its sheets listed, then one
    /// read.
    #[wasm_bindgen]
    pub struct Workbook {
        bytes: Vec<u8>,
        book: Option<super::Book>,
    }

    #[wasm_bindgen]
    impl Workbook {
        #[wasm_bindgen(constructor)]
        pub fn new(size: usize) -> Self {
            Self {
                bytes: Vec::with_capacity(size),
                book: None,
            }
        }

        /// The file's next bytes.
        pub fn push(&mut self, part: &[u8]) {
            self.bytes.extend_from_slice(part);
        }

        /// Opens it: its sheets (`{ sheets, first }`), or why it isn't
        /// opened (`{ refused }`, `book::Refused::word`).
        pub fn open(&mut self) -> Object {
            let refused = |why: super::Refused| object(&[("refused", why.word().into())]);
            let mut book = match super::Book::open(std::mem::take(&mut self.bytes)) {
                Ok(book) => book,
                Err(why) => return refused(why),
            };
            let sheets = book.sheets();
            let Some(first) = super::first(&sheets) else {
                return refused(super::Refused::NoCells);
            };
            self.book = Some(book);
            let listed: Array = sheets
                .iter()
                .map(|sheet| {
                    object(&[
                        ("name", sheet.name.as_str().into()),
                        ("hidden", sheet.hidden.into()),
                        ("chart", sheet.chart.into()),
                        ("cells", sheet.cells.into()),
                    ])
                })
                .collect();
            object(&[("sheets", listed.into()), ("first", (first as u32).into())])
        }

        /// Reads the sheet `name`, `out` handed its start, then each piece.
        /// Answers why it ended before its end, if it did.
        pub fn read(&mut self, name: &str, out: &Function) -> Option<String> {
            let hand = |said: Object| {
                let _ = out.call1(&JsValue::NULL, &said);
            };
            let Some(book) = &mut self.book else {
                return Some(super::sheet::DAMAGED.into());
            };
            let ended = book.read(name, PIECE, |said| match said {
                Said::Start(start) => hand(object(&[
                    ("header", start.header.map_or(JsValue::NULL, JsValue::from)),
                    ("names", strings(&start.names)),
                ])),
                Said::Piece(piece) => hand(object(&[
                    ("csv", Uint8Array::from(piece.csv.as_bytes()).into()),
                    ("rows", piece.rows.into()),
                    ("kinds", strings(piece.kinds)),
                    ("found", strings(piece.found)),
                    ("longest", (piece.longest as u32).into()),
                    ("share", piece.share.into()),
                ])),
            });
            ended.err().map(str::to_owned)
        }
    }
}
