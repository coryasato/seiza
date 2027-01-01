//! A view saved as a new workbook of one sheet (`docs/DECISIONS.md`, "Scope",
//! 2026-12-30 and 2026-12-31): what its rows leave DuckDB as, whether a sheet
//! holds them, its size from its own first rows, and what its cells couldn't
//! hold, said. Written by Tycho's module in a worker of its own
//! (`apps/tycho/xlsx/src/writer.rs`), to which DuckDB's worker hands each
//! batch of the query's rows (`web/src/engine/stream.ts`); [`Writer`] is the
//! page's half. Everything but that is pure.

use seiza_duckdb::sql::quote_identifier;

use super::{Column, Estimate, Room};
use crate::dataset::format_count;

/// The rows a sheet holds under its header, and its columns.
pub const ROWS: u64 = 1_048_575;
pub const COLUMNS: usize = 16_384;
/// The characters a cell holds.
const CHARACTERS: &str = "32,767 characters";

/// Why the module didn't come.
pub const UNFETCHED: &str =
    "XLSX support couldn't be loaded, and it needs the network the first time it's used";

/// How a column of type `data_type` is written: the letter the module reads
/// its kind by (`writer::Kind`). Any other type is its text.
fn kind(data_type: &str) -> char {
    match data_type {
        "TINYINT" | "SMALLINT" | "INTEGER" | "BIGINT" | "HUGEINT" | "UTINYINT" | "USMALLINT"
        | "UINTEGER" | "UBIGINT" | "UHUGEINT" | "BIGNUM" => 'n',
        "FLOAT" | "DOUBLE" => 'f',
        "BOOLEAN" => 'b',
        "DATE" => 'd',
        "TIMESTAMP"
        | "TIMESTAMP_S"
        | "TIMESTAMP_MS"
        | "TIMESTAMP_NS"
        | "TIMESTAMP WITH TIME ZONE" => 's',
        "TIME" => 'h',
        _ if data_type.starts_with("DECIMAL(") && data_type.ends_with(')') => 'n',
        _ => 't',
    }
}

/// Each column's letter.
pub fn kinds(columns: &[Column]) -> String {
    columns
        .iter()
        .map(|column| kind(&column.data_type))
        .collect()
}

/// The `SELECT` of the rows a sheet is written of: `whole`'s, in its order, a
/// value with no cell of its kind as DuckDB's text, and a whole number of more
/// bits than Arrow has as its digits.
pub fn rows_sql(whole: &str, columns: &[Column]) -> String {
    let fields: Vec<String> = columns
        .iter()
        .map(|Column { sql, data_type, .. }| {
            let name = quote_identifier(sql);
            let text = match kind(data_type) {
                't' => data_type != "VARCHAR",
                'n' => matches!(&**data_type, "HUGEINT" | "UHUGEINT" | "BIGNUM"),
                _ => false,
            };
            if text {
                format!("CAST({name} AS VARCHAR)")
            } else {
                name
            }
        })
        .collect();
    format!("SELECT {} FROM ({whole})", fields.join(", "))
}

/// Whether a sheet holds `rows` rows, where they're counted, of `columns`
/// columns.
pub fn fits(rows: Option<u64>, columns: usize) -> Room {
    match rows {
        Some(rows) if rows > ROWS => Room::OverRows { rows },
        _ if columns > COLUMNS => Room::OverColumns { columns },
        _ => Room::Fits,
    }
}

/// The most cells a workbook written for its size has.
const SAMPLE_CELLS: u64 = 200_000;

/// The rows a workbook of `columns` columns is written of for its size: a
/// page's sample, fewer where they're wide.
pub fn sample_rows(columns: usize) -> u64 {
    (SAMPLE_CELLS / columns.max(1) as u64).clamp(1, super::SAMPLE_ROWS)
}

/// What a workbook of a view's first rows came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sized {
    pub rows: u64,
    /// Its bytes, and those of one with no rows.
    pub bytes: u64,
    pub empty: u64,
    /// Its sheet's XML.
    pub sheet: u64,
    /// Its rows as DuckDB handed them over.
    pub handed: u64,
}

impl Sized {
    /// The workbook of `rows` rows: the same bytes a row past the ones it has
    /// without any.
    pub fn estimate(self, rows: u64) -> Estimate {
        let held = self.bytes.saturating_sub(self.empty);
        Estimate::Bytes(self.empty + scaled(held, self.rows, rows))
    }

    /// Its sheet's XML, of `rows` rows.
    pub fn sheet_of(self, rows: u64) -> u64 {
        scaled(self.sheet, self.rows, rows)
    }

    /// What DuckDB hands over of a row, rounded up (`crate::peak::Sheet`).
    pub fn handed_a_row(self) -> u64 {
        self.handed.div_ceil(self.rows.max(1))
    }
}

fn scaled(bytes: u64, of: u64, rows: u64) -> u64 {
    if of == 0 {
        return 0;
    }
    (bytes as f64 / of as f64 * rows as f64).round() as u64
}

/// Whether the zip says from its start that a part may pass 4 GiB, by the
/// `sheet`'s XML as its first rows have it: from 2.5 GiB, since the later rows
/// may be wider. Only then, since Google Sheets refuses a workbook that does.
pub fn large(sheet: u64) -> bool {
    sheet > 5 << 29
}

/// What a column's cells couldn't hold as it was, counted
/// (`writer::Held`, its order this one's).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Cells {
    /// Its header.
    pub column: String,
    pub cut: u64,
    pub digits: u64,
    pub early: u64,
    pub late: u64,
    pub nan: u64,
    pub infinity: u64,
    pub negative: u64,
    pub midnight: u64,
    pub finer: u64,
    pub zone: u64,
    pub empty: u64,
}

/// The counts a column has in the module's list.
const COUNTS: usize = 11;

/// The module's counts of `columns`, those with something to say, as they're
/// said: cut texts first, then values written as text, then the rest, each in
/// the view's order. None for a list that isn't those columns'.
pub fn read(counts: &[u32], columns: &[Column]) -> Option<Vec<Cells>> {
    if counts.len() != columns.len() * COUNTS {
        return None;
    }
    let mut cells: Vec<Cells> = counts
        .as_chunks::<COUNTS>()
        .0
        .iter()
        .zip(columns)
        .filter(|(counts, _)| counts.iter().any(|count| *count > 0))
        .map(|(counts, column)| {
            let at = |index: usize| u64::from(counts[index]);
            Cells {
                column: column.label.clone(),
                cut: at(0),
                digits: at(1),
                early: at(2),
                late: at(3),
                nan: at(4),
                infinity: at(5),
                negative: at(6),
                midnight: at(7),
                finer: at(8),
                zone: at(9),
                empty: at(10),
            }
        })
        .collect();
    cells.sort_by_key(|cells| match cells {
        _ if cells.cut > 0 => 0,
        _ if cells.texts() > 0 => 1,
        _ => 2,
    });
    Some(cells)
}

/// `count` of `one`, or of `many`.
fn counted(count: u64, one: &str, many: &str) -> String {
    format!(
        "{} {}",
        format_count(count),
        if count == 1 { one } else { many }
    )
}

impl Cells {
    /// Its values written as text.
    fn texts(&self) -> u64 {
        self.digits
            + self.early
            + self.late
            + self.nan
            + self.infinity
            + self.negative
            + self.midnight
    }

    /// `"note": 2 texts cut to 32,767 characters, the most a cell holds`
    /// (Excel 15).
    pub fn said(&self) -> String {
        let mut said = Vec::new();
        let mut say = |count: u64, one: &str, many: &str, what: &str| {
            if count > 0 {
                said.push(format!("{} {what}", counted(count, one, many)));
            }
        };
        say(
            self.cut,
            "text",
            "texts",
            &format!("cut to {CHARACTERS}, the most a cell holds"),
        );
        say(
            self.digits,
            "number",
            "numbers",
            "of more than 15 digits written as text",
        );
        say(
            self.early,
            "date",
            "dates",
            "before March 1900 written as text",
        );
        say(
            self.late,
            "date",
            "dates",
            "past 9999 or infinite written as text",
        );
        let words: Vec<&str> = [
            (self.nan, "nan"),
            (self.infinity, "inf"),
            (self.negative, "-inf"),
        ]
        .into_iter()
        .filter_map(|(count, word)| (count > 0).then_some(word))
        .collect();
        say(
            self.nan + self.infinity + self.negative,
            "value",
            "values",
            &format!("written as text ({})", words.join(", ")),
        );
        say(self.midnight, "time", "times", "of 24:00 written as text");
        say(
            self.finer,
            "time",
            "times",
            "finer than the millisecond a sheet shows",
        );
        say(self.zone, "time", "times", "written in UTC, without a zone");
        say(
            self.empty,
            "empty text",
            "empty texts",
            "left as nothing, which a cell can't tell apart",
        );
        format!(
            "{}: {}",
            crate::command::said(&self.column),
            said.join("; ")
        )
    }
}

/// The notice's sentence (Excel 15): the texts cut, the one loss, and how
/// many columns have values written as text. What a sheet only shows
/// otherwise is the log's alone.
pub fn notice(cells: &[Cells]) -> Option<String> {
    use crate::command::said;

    let cut: Vec<&Cells> = cells.iter().filter(|cells| cells.cut > 0).collect();
    let texts: Vec<&Cells> = cells.iter().filter(|cells| cells.texts() > 0).collect();
    let lost = match &cut[..] {
        [] => None,
        [first, rest @ ..] => {
            let count: u64 = cut.iter().map(|cells| cells.cut).sum();
            let place = if rest.is_empty() {
                said(&first.column)
            } else {
                format!("{} columns", cut.len())
            };
            let were = if count == 1 { "was" } else { "were" };
            Some(format!(
                "{} in {place} {were} cut to the {CHARACTERS} a cell holds",
                counted(count, "text", "texts")
            ))
        }
    };
    Some(match (lost, &texts[..]) {
        (None, []) => return None,
        (None, [one]) if cells.len() == 1 => format!("{}.", one.said()),
        (None, [one]) => format!("{} has values written as text.", said(&one.column)),
        (None, [first, rest @ ..]) => format!(
            "{} and {} have values written as text.",
            said(&first.column),
            super::texts::more(rest.len()).unwrap_or_default()
        ),
        (Some(lost), []) => format!("{lost}."),
        (Some(lost), [one]) => format!(
            "{lost}, and {} has values written as text: the log has them.",
            said(&one.column)
        ),
        (Some(lost), many) => format!(
            "{lost}, and {} columns have values written as text: the log has them.",
            many.len()
        ),
    })
}

#[cfg(target_family = "wasm")]
pub use web::{Writer, Written, support};

#[cfg(target_family = "wasm")]
mod web {
    use js_sys::{Promise, Uint8Array, Uint32Array};
    use wasm_bindgen::prelude::*;
    use wasm_bindgen_futures::JsFuture;

    use super::{Sized, UNFETCHED, kinds};
    use crate::export::Column;

    #[wasm_bindgen]
    extern "C" {
        /// A workbook being written (`web/src/main.ts`, `openWriter`).
        type JsWriter;

        #[wasm_bindgen(method, getter)]
        fn mark(this: &JsWriter) -> String;
        #[wasm_bindgen(method, getter)]
        fn done(this: &JsWriter) -> Promise;
        #[wasm_bindgen(method)]
        fn end(this: &JsWriter);

        /// What it came to (`web/src/xlsx/writer.ts`, `Written`).
        type JsWritten;

        #[wasm_bindgen(method, getter)]
        fn size(this: &JsWritten) -> f64;
        #[wasm_bindgen(method, getter)]
        fn rows(this: &JsWritten) -> f64;
        #[wasm_bindgen(method, getter)]
        fn held(this: &JsWritten) -> Uint32Array;
        #[wasm_bindgen(method, getter)]
        fn bytes(this: &JsWritten) -> Option<Uint8Array>;
        #[wasm_bindgen(method, getter)]
        fn empty(this: &JsWritten) -> f64;
        #[wasm_bindgen(method, getter)]
        fn sheet(this: &JsWritten) -> f64;
        #[wasm_bindgen(method, getter)]
        fn handed(this: &JsWritten) -> f64;
    }

    fn why(error: JsValue) -> String {
        let words = error
            .dyn_ref::<js_sys::Error>()
            .map(|error| String::from(error.message()))
            .or_else(|| error.as_string())
            .unwrap_or_else(|| "the browser refused it".into());
        if words == "unfetched" {
            UNFETCHED.into()
        } else {
            words
        }
    }

    /// The module fetched, where it isn't in.
    pub async fn support() -> Result<(), String> {
        let fetched = JsFuture::from(crate::sources::fetch_xlsx()).await;
        fetched.map(drop).map_err(|_| UNFETCHED.to_owned())
    }

    /// What a workbook written came to.
    pub struct Written {
        pub size: u64,
        /// What its cells couldn't hold ([`super::read`]).
        pub held: Vec<u32>,
        /// Its bytes, where no stored file took them.
        pub bytes: Option<Uint8Array>,
        /// Of one written for its size.
        pub sized: Sized,
    }

    /// A workbook being written in a worker of its own, which ends with it:
    /// the rows of the one query sent with its [`Self::mark`].
    pub struct Writer(JsWriter);

    impl Writer {
        /// Of `columns`, to the stored file at `path`, or held; `sizes`, for
        /// its size alone. Given up as its future is dropped: the worker goes
        /// with it.
        pub async fn open(
            path: Option<&str>,
            columns: &[Column],
            large: bool,
            sizes: bool,
        ) -> Result<Self, String> {
            let names = columns.iter().map(|column| column.label.clone()).collect();
            let giving_up = crate::sources::GiveUp::on_drop();
            let opened = crate::sources::open_writer(
                path,
                names,
                &kinds(columns),
                (large, sizes),
                giving_up.signal(),
            );
            let writer = JsFuture::from(opened).await;
            giving_up.keep();
            let writer = writer.map_err(why)?;
            Ok(Self(writer.unchecked_into()))
        }

        /// What its query's SQL starts with: DuckDB's worker hands that
        /// query's rows to this writer.
        pub fn mark(&self) -> String {
            self.0.mark()
        }

        /// What it came to, once every row is in; or why it ended before.
        pub fn done(&self) -> impl Future<Output = Result<Written, String>> + use<> {
            let done = JsFuture::from(self.0.done());
            async move {
                let written: JsWritten = done.await.map_err(why)?.unchecked_into();
                Ok(Written {
                    size: written.size() as u64,
                    held: written.held().to_vec(),
                    bytes: written.bytes(),
                    sized: Sized {
                        rows: written.rows() as u64,
                        bytes: written.size() as u64,
                        empty: written.empty() as u64,
                        sheet: written.sheet() as u64,
                        handed: written.handed() as u64,
                    },
                })
            }
        }

        /// Ends its worker and lets its file go; [`Self::done`] fails, where
        /// it hadn't answered.
        pub fn end(&self) {
            self.0.end();
        }
    }

    impl Drop for Writer {
        fn drop(&mut self) {
            self.end();
        }
    }
}

#[cfg(test)]
mod tests;
