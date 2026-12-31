//! How big a file Tycho opens (`perf/results/2026-10-08-m7-hardening.md`).
//!
//! A Parquet file is read where it lies, so its size barely touches memory:
//! DuckDB held 2.8 MiB for a 4.6 GB file (1,659 row groups). What grows is
//! time, per row group: every page read sets up every group (CLAUDE.md,
//! DuckDB-Wasm gotchas). A CSV or a JSON Lines file is copied into DuckDB's
//! memory, about 0.28 bytes per byte of the asteroid CSV, and a load stops at
//! [`crate::chunked::LOAD_LIMIT`] whatever the file's size. The limits here
//! answer the obvious cases before anything is read.

const GB: u64 = 1_000_000_000;

/// The largest Parquet file Tycho opens.
pub const MAX_PARQUET_BYTES: u64 = 10 * GB;

/// The largest CSV or JSON Lines file Tycho starts loading: what the
/// load's limit held at the asteroid CSV's compression when it was 1.5 GiB
/// (5.4 GB), rounded up, and kept as that rose to 2 (`docs/DECISIONS.md`,
/// "Scope", 2026-12-29). A file that compresses worse stops at the limit
/// instead; a JSON Lines file of flat keys takes less memory a byte than a
/// CSV, one of long text more (`docs/DECISIONS.md`, "Files and CSV",
/// 2026-12-20, "A JSON Lines file loads as a CSV does…").
pub const MAX_COPIED_BYTES: u64 = 6 * GB;

/// [`MAX_COPIED_BYTES`], said: a compressed file's load stops there too,
/// by its unzipped bytes as they're met.
pub fn max_copied() -> String {
    gb(MAX_COPIED_BYTES)
}

fn gb(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / GB as f64)
}

/// How a file's bytes reach DuckDB, for its limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Read where it lies.
    Parquet,
    /// Copied into DuckDB's memory, as each of these.
    Csv,
    JsonLines,
    /// Read whole by a module of its own (`crate::xlsx`), its rows copied.
    Workbook,
}

impl Format {
    /// The format's files, as a sentence names them.
    fn files(self) -> &'static str {
        match self {
            Self::Parquet => "Parquet files",
            Self::Csv => "CSV files",
            Self::JsonLines => "JSONL files",
            Self::Workbook => "XLSX files",
        }
    }
}

/// Why a file of `bytes` in `format` is too large to open, or None.
pub fn too_large(name: &str, bytes: u64, format: Format) -> Option<String> {
    match format {
        Format::Csv | Format::JsonLines if bytes > MAX_COPIED_BYTES => Some(format!(
            "{name} is {}, too large: Tycho loads {} up to {}, because it copies them into memory, \
             and a browser tab's engine holds about 2 GB. Parquet files are read in place, up to {}.",
            gb(bytes),
            format.files(),
            gb(MAX_COPIED_BYTES),
            gb(MAX_PARQUET_BYTES)
        )),
        Format::Workbook if bytes > crate::xlsx::MOST_BYTES => Some(crate::xlsx::too_large(name)),
        Format::Parquet if bytes > MAX_PARQUET_BYTES => Some(format!(
            "{name} is {}, too large: Tycho opens Parquet files up to {}, the largest it's measured with.",
            gb(bytes),
            gb(MAX_PARQUET_BYTES)
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_by_format() {
        assert_eq!(too_large("a.csv", MAX_COPIED_BYTES, Format::Csv), None);
        assert!(
            too_large("a.csv", MAX_COPIED_BYTES + 1, Format::Csv)
                .unwrap()
                .contains("CSV files up to 6.0 GB")
        );
        assert_eq!(
            too_large("a.jsonl", MAX_COPIED_BYTES, Format::JsonLines),
            None
        );
        assert_eq!(
            too_large("evals.jsonl", 7_250_000_000, Format::JsonLines).unwrap(),
            "evals.jsonl is 7.2 GB, too large: Tycho loads JSONL files up to 6.0 GB, because it copies them into memory, \
             and a browser tab's engine holds about 2 GB. Parquet files are read in place, up to 10.0 GB."
        );
        assert_eq!(too_large("a.xlsx", 1 << 30, Format::Workbook), None);
        assert_eq!(
            too_large("a.xlsx", (1 << 30) + 1, Format::Workbook).unwrap(),
            "a.xlsx is too large: Tycho reads a workbook whose file and text come to 1.1 GB at most. Save the sheet as a UTF-8 CSV from your spreadsheet app, then drop that file here."
        );
        assert_eq!(
            too_large("a.parquet", MAX_COPIED_BYTES + 1, Format::Parquet),
            None
        );
        assert!(
            too_large("a.parquet", MAX_PARQUET_BYTES + 1, Format::Parquet)
                .unwrap()
                .contains("too large")
        );
    }
}
