//! A build's peak in DuckDB's memory, estimated before it starts, and
//! whether it may start (`docs/DECISIONS.md`, "Scope", 2026-11-30, "A build
//! starts only when its peak fits"). Every build in `tycho_view` (a sort's
//! copy, a filter's index, a grouping, `duplicates`, "Show all rows") is
//! admitted at its turn in the one queue (`crate::task`): what DuckDB holds
//! then, plus the build's estimated peak, must fit under [`PEAK_LINE`], or
//! it's refused in these words. Two lines, decided with the owner: Tycho's
//! budget (`crate::csv::MEMORY_BUDGET`, 1,536 MiB) caps what's kept, the
//! meter's figure; the peak's line is DuckDB's own limit less room for page
//! reads, since a build's peak passes once it commits.
//!
//! Each estimate is measured (`perf/peaks.ts`, polled every 250 ms): a
//! sort's copy peaks at about 2.1–2.3 times its rows' width as read here
//! (the sort's buffers, then the copy written uncompressed until it
//! commits; ~11 times what it keeps), an index at about 17 bytes a row it
//! reads, a grouping at up to 2.2 bytes a row for each column it reads on
//! the ×27 file's 1.57 M groups. Each carries a margin over the largest
//! measured.

use seiza_duckdb::sql::ColumnInfo;

use crate::dataset::format_count;

const MIB: u64 = 1 << 20;

/// DuckDB-Wasm's memory limit, as it says it ("3.1 GiB", its default: past
/// it a query fails with "Out of Memory Error").
pub const DUCKDB_LIMIT: u64 = 3174 * MIB;

/// Held plus a build's estimated peak must fit under it: DuckDB's limit
/// less room for the page reads, finds, and profiles that run beside a
/// build.
pub const PEAK_LINE: u64 = DUCKDB_LIMIT - 256 * MIB;

/// A sort's peak over its rows' width, in tenths: measured 2.1–2.3 (×3's
/// 4.7 M rows sorted by a number and by text, filtered to 4.2 M and 1.9 M,
/// and the 1 GB CSV filtered to 3.7 M), so 2.5.
const SORT_TENTHS: u64 = 25;

/// An index's peak a row it reads: measured 13–17.6 bytes (×27's 42 M
/// rows, by a number, a text, and every group's rows).
const INDEX_ROW: u64 = 20;

/// A grouping's peak a row it reads, for each column it reads: measured
/// up to 2.2 (×27, two columns over 1.57 M groups, 159–178 MiB; six,
/// 277). Its groups, which drive it, aren't known before it's built: past
/// this, DuckDB's own error is said on its view.
const GROUP_ROW_COLUMN: u64 = 3;

/// The words a refusal for memory ends with, which the notice's "What it
/// holds" goes with.
pub const FREE_SOME: &str = "Close a view to free some.";

/// What a build is, for its estimate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Build {
    /// A sort's copy of `rows` rows of `row_bytes` each ([`row_bytes`]).
    Sort { rows: u64, row_bytes: u64 },
    /// A filter's index (or "Show all rows"'), reading `rows` rows.
    Index { rows: u64 },
    /// A grouping or `duplicates`, reading `columns` columns of `rows`
    /// rows.
    Group { rows: u64, columns: u64 },
}

impl Build {
    /// Its estimated peak, in bytes.
    pub fn estimate(self) -> u64 {
        match self {
            Build::Sort { rows, row_bytes } => rows.saturating_mul(row_bytes) / 10 * SORT_TENTHS,
            Build::Index { rows } => rows.saturating_mul(INDEX_ROW),
            Build::Group { rows, columns } => rows
                .saturating_mul(columns.max(1))
                .saturating_mul(GROUP_ROW_COLUMN),
        }
    }
}

/// A value of DuckDB type `data_type` as a sort holds it, in bytes: a text
/// (or anything nested) its 16-byte header, its characters past 12 being
/// the source's ([`row_bytes`]'s `text`).
fn type_bytes(data_type: &str) -> u64 {
    let upper = data_type.trim().to_ascii_uppercase();
    if let Some(precision) = upper
        .strip_prefix("DECIMAL(")
        .and_then(|rest| rest.split(',').next())
        .and_then(|precision| precision.trim().parse::<u32>().ok())
    {
        return match precision {
            0..=4 => 2,
            5..=9 => 4,
            10..=18 => 8,
            _ => 16,
        };
    }
    match upper.as_str() {
        "BOOLEAN" | "TINYINT" | "UTINYINT" => 1,
        "SMALLINT" | "USMALLINT" => 2,
        "INTEGER" | "UINTEGER" | "DATE" | "FLOAT" | "REAL" => 4,
        "BIGINT"
        | "UBIGINT"
        | "DOUBLE"
        | "TIME"
        | "TIMESTAMP"
        | "TIMESTAMP_S"
        | "TIMESTAMP_MS"
        | "TIMESTAMP_NS"
        | "TIMESTAMP WITH TIME ZONE"
        | "TIMESTAMPTZ"
        | "TIME WITH TIME ZONE" => 8,
        "HUGEINT" | "UHUGEINT" | "UUID" | "INTERVAL" => 16,
        // VARCHAR, BLOB, BIT, a list, a struct, a map, an enum.
        _ => 16,
    }
}

/// A row of `columns` as a sort's copy reads it, in bytes: its row number,
/// each column's width, and `text`, the source's own bytes a row (a
/// Parquet file's, a CSV's tables'), which stand for what its texts hold
/// past their headers.
pub fn row_bytes(columns: &[ColumnInfo], text: u64) -> u64 {
    8 + columns
        .iter()
        .map(|column| type_bytes(&column.data_type))
        .sum::<u64>()
        + text
}

/// Why a build whose peak is `estimate` can't start with `held` counted,
/// or none if it fits under [`PEAK_LINE`]. Said after "Couldn't sort:"
/// and its kin.
pub fn refusal(held: u64, estimate: u64) -> Option<String> {
    if held.saturating_add(estimate) <= PEAK_LINE {
        return None;
    }
    let free = PEAK_LINE.saturating_sub(held);
    let free = if free < MIB {
        "none is free".to_owned()
    } else {
        format!("{} is free", mib(free))
    };
    Some(format!(
        "it needs about {} of DuckDB's memory while it builds, and {free}. {FREE_SOME}",
        mib(estimate)
    ))
}

/// "2,040 MiB".
fn mib(bytes: u64) -> String {
    format!("{} MiB", format_count((bytes + MIB / 2) / MIB))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The asteroids' columns, as `asteroids-x3.parquet` has them.
    fn asteroids() -> Vec<ColumnInfo> {
        [
            ("spkid", "BIGINT"),
            ("full_name", "VARCHAR"),
            ("pdes", "VARCHAR"),
            ("name", "VARCHAR"),
            ("neo", "BOOLEAN"),
            ("pha", "BOOLEAN"),
            ("class", "VARCHAR"),
            ("H", "DOUBLE"),
            ("diameter", "DOUBLE"),
            ("albedo", "DOUBLE"),
            ("a", "DOUBLE"),
            ("e", "DOUBLE"),
            ("i", "DOUBLE"),
            ("q", "DOUBLE"),
            ("per_y", "DOUBLE"),
            ("first_obs", "DATE"),
            ("last_obs", "DATE"),
            ("n_obs_used", "INTEGER"),
        ]
        .into_iter()
        .map(|(name, data_type)| ColumnInfo::new(name, data_type))
        .collect()
    }

    #[test]
    fn a_rows_width_is_its_types_and_its_texts() {
        assert_eq!(type_bytes("DECIMAL(18,3)"), 8);
        assert_eq!(type_bytes("decimal(38, 2)"), 16);
        assert_eq!(type_bytes("TIMESTAMP WITH TIME ZONE"), 8);
        assert_eq!(type_bytes("VARCHAR[]"), 16);
        // ×3: 113,067,110 bytes over 4,702,569 rows.
        assert_eq!(row_bytes(&asteroids(), 24), 182);
    }

    #[test]
    fn each_estimate_is_over_its_measured_peak() {
        let peak = |build: Build| build.estimate() / MIB;
        // ×3 sorted: measured 1,588 by H, 1,704 by full_name.
        let x3 = row_bytes(&asteroids(), 24);
        assert_eq!(
            peak(Build::Sort {
                rows: 4_702_569,
                row_bytes: x3
            }),
            2040
        );
        // Filtered to 1,859,703: measured 650.
        assert!(
            peak(Build::Sort {
                rows: 1_859_703,
                row_bytes: x3
            }) > 650
        );
        // The CSV's tables, 318 MiB over 9,405,186 rows; 3,719,418 sorted
        // peaked at 1,429.
        let csv = row_bytes(&asteroids(), 35);
        assert!(
            peak(Build::Sort {
                rows: 3_719_418,
                row_bytes: csv
            }) > 1429
        );
        // ×27's index: measured 711 at most.
        assert_eq!(peak(Build::Index { rows: 42_323_121 }), 807);
        // ×27 grouped by two columns: 159–178; `duplicates` of six: 277.
        assert_eq!(
            peak(Build::Group {
                rows: 42_323_121,
                columns: 2
            }),
            242
        );
        assert!(
            peak(Build::Group {
                rows: 42_323_121,
                columns: 6
            }) > 277
        );
    }

    #[test]
    fn a_build_starts_only_when_its_peak_fits() {
        let sort = Build::Sort {
            rows: 4_702_569,
            row_bytes: 182,
        }
        .estimate();
        // About six copies of ×3 (151 MiB each) fit, where ten started.
        let copies = (0..12)
            .take_while(|copies| refusal(copies * 151 * MIB, sort).is_none())
            .count();
        assert_eq!(copies, 6);
        assert_eq!(
            refusal(906 * MIB, sort).as_deref(),
            Some(
                "it needs about 2,041 MiB of DuckDB's memory while it builds, and 2,012 MiB is free. Close a view to free some."
            )
        );
        assert_eq!(
            refusal(PEAK_LINE, sort).as_deref(),
            Some(
                "it needs about 2,041 MiB of DuckDB's memory while it builds, and none is free. Close a view to free some."
            )
        );
        // The 1 GB CSV filtered to 8.3 M rows, which ran DuckDB out:
        // refused with nothing held but its own tables.
        assert!(
            refusal(
                318 * MIB,
                Build::Sort {
                    rows: 8_318_832,
                    row_bytes: row_bytes(&asteroids(), 35)
                }
                .estimate()
            )
            .is_some()
        );
    }
}
