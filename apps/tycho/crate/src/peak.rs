//! A build's peak in DuckDB's memory, estimated before it starts, and
//! whether it may start (`docs/DECISIONS.md`, "Scope", 2026-11-30, "A build
//! starts only when its peak fits"). Every build in `tycho_view` (a sort's
//! copy, a filter's index, a grouping, `duplicates`, "Show all rows") is
//! admitted at its turn in the one queue (`crate::task`): what DuckDB holds
//! then, plus the build's estimated peak, must fit under [`PEAK_LINE`], or
//! it's refused in these words. It is the one line a build meets, and the
//! meter counts to it: what views build has no cap of its own, and a file's
//! rows have theirs as they load (`crate::chunked::LOAD_LIMIT`). What a build
//! takes past its estimate goes to the spill (`crate::engine::SPILL_SQL`),
//! which counts as held (`crate::holds`).
//!
//! Each estimate is measured (`perf/peaks.ts`, polled every 250 ms): a
//! sort's copy peaks at about 2.1–2.3 times its rows' width as read here
//! (the sort's buffers, then the copy written uncompressed until it
//! commits; ~11 times what it keeps), an index at about 17 bytes a row it
//! reads, a grouping by its groups and the columns it reads, not its rows
//! (up to 286 MiB over 1.57 M groups, on ×3 and ×27 alike), never more
//! than its rows could need, and each of its medians by the rows. A view whose rows are kept by a
//! grouping's condition ("Show all rows") costs every build over it that
//! grouping's groups again ([`CONDITION`]). Each
//! carries a margin over the largest measured.

use seiza_duckdb::sql::ColumnInfo;

use crate::dataset::format_count;

const MIB: u64 = 1 << 20;

/// DuckDB-Wasm's memory limit, its default: past it, what a query holds is
/// spilled, up to [`SPILL_CAP`]. DuckDB says it to a tenth of a GiB alone
/// ("3.1 GiB"), so it's written here as that, and `perf/lockdown.ts` holds it
/// to what DuckDB says.
pub const DUCKDB_LIMIT: u64 = 3174 * MIB;

/// Held plus a build's estimated peak must fit under it: DuckDB's limit
/// less room for the page reads, finds, and profiles that run beside a
/// build.
pub const PEAK_LINE: u64 = DUCKDB_LIMIT - 256 * MIB;

/// The most the spill's buffers may take of the tab's memory: with DuckDB's
/// heap, at most about 6 GiB (`docs/DECISIONS.md`, "Scope", 2026-12-29).
pub const SPILL_CAP: u64 = 1792 * MIB;

/// The line a build is admitted under: [`PEAK_LINE`], or with `?bench` a
/// `?peak_line_mib=` from the URL, which a check lowers to see a build
/// refused (`perf/group.ts`; [`line_under`]).
#[cfg(target_family = "wasm")]
pub fn line() -> u64 {
    line_under(
        seiza::url::has_param("bench")
            .then(|| seiza::url::param("peak_line_mib"))
            .flatten()
            .as_deref(),
    )
}

/// The line under a check's `?peak_line_mib=` (`mib`): it only lowers
/// [`PEAK_LINE`], never raises it, so no page admits a build past DuckDB's
/// own limit. A value that isn't a number keeps the line.
pub fn line_under(mib: Option<&str>) -> u64 {
    mib.and_then(|value| value.parse::<u64>().ok())
        .map_or(PEAK_LINE, |mib| mib.saturating_mul(MIB).min(PEAK_LINE))
}

/// A sort's peak over its rows' width, in tenths: measured 2.1–2.3 (×3's
/// 4.7 M rows sorted by a number and by text, filtered to 4.2 M and 1.9 M,
/// and the 1 GB CSV filtered to 3.7 M), so 2.5. By what a row holds in
/// memory ([`copied_row`]): 2.05 for lists of numbers and for texts of 4 kB,
/// less for lists of short texts and of objects (0.9 to 1.5).
const SORT_TENTHS: u64 = 25;

/// An index's peak a row it reads: measured 13–17.6 bytes (×27's 42 M
/// rows, by a number, a text, and every group's rows).
const INDEX_ROW: u64 = 20;

/// What a grouping's condition ("Show all rows": the grouping again in an
/// `EXISTS`, `crate::group::Grouping::all_rows_sql`) adds to a build's peak:
/// its groups, held once more, whatever the rows. Measured for an index of
/// ×3 (4.7 M rows) at 120 MiB over 1.57 M groups and 39 over 13, and for an
/// export of it at 100 and 19; a sort's copy, and an index of ×27's 42 M
/// rows, stay under their own estimates with it (from DuckDB 2.0 on: before,
/// it followed the rows; `docs/DECISIONS.md`, "Scope", 2026-12-29).
const CONDITION: u64 = 128 * MIB;

/// A grouping's peak, fixed and for each column it reads: its groups drive
/// it, not the rows it reads, and aren't known before it's built.
/// Measured over 1.57 M groups, the same on ×3 (4.7 M rows) and ×27 (42
/// M): one column 93 MiB, two 178–224, six 251–286;
/// a few groups 2 MiB. A sum of floats counts as two columns
/// (`Grouping::columns_held`): five of them 443. So 192 MiB and 32 a column; past that many groups,
/// DuckDB's own error is said on its view. Long keys (an embedding's text,
/// a long `VARCHAR`) peak far past it, at 3.5 to 4 times their text, and
/// are left to that error too (`docs/DECISIONS.md`, "Scope", 2026-12-21).
const GROUP_FIXED: u64 = 192 * MIB;
const GROUP_COLUMN: u64 = 32 * MIB;

/// A grouping's peak a row it reads, fixed and for each column, which
/// caps the reserve above: it has no more groups than rows, each measured
/// at 62 bytes for one column, 150 for two, 191 for six.
const GROUP_ROW: u64 = 64;
const GROUP_ROW_COLUMN: u64 = 56;

/// A median's part of a grouping's peak, a row it reads: from DuckDB 2.0 on
/// its state holds every value (before, a median cost what an average did).
/// Measured with the columns' reserve, in DuckDB's count: over ×3's 4.7 M
/// rows, one median 294 MiB and three 523; over ×27's 42 M, one 389 (13
/// groups) and 642 (1.57 M), three 1,125 and 1,558; a pivot's 400. So 20,
/// the closest three over ×3, at 589. DuckDB's worker's heap grows by more
/// than its count (three over ×27's 13 groups, 2,640), under it still
/// (`docs/DECISIONS.md`, "Scope", 2026-12-27).
const GROUP_MEDIAN_ROW: u64 = 20;

/// A pivot's peak a cell, over its grouping's: the peak follows the row
/// keys by the columns, measured at 19 to 21 bytes a cell over 1.57 M row
/// keys on ×3, ×27, and the 1 GB CSV (683 MiB at 20 columns, 1,499 at 50,
/// 2,962 at 100, against 93 for the grouping with no spread). The row
/// keys are counted exactly, so its margin over 21 covers the cell's own
/// measured spread alone (`docs/DECISIONS.md`, "Scope", 2026-12-06).
const PIVOT_CELL: u64 = 24;

/// The totals read from the rows (`crate::totals`), a key the semi join
/// keeps (the stored table's groups, an upper bound on those a filter
/// keeps): measured at 45 MiB over 783,762 kept keys on ×27
/// (`perf/totals.ts`) and 7 to 25 MiB over 83,826 and more
/// (`perf/peaks.ts`, DuckDB's own count), so 64 bytes.
const TOTALS_KEY: u64 = 64;

/// A median's state over every row it reads, which DuckDB's count
/// doesn't see: measured as the growth of DuckDB's worker's heap over its
/// read alone (`perf/peaks.ts`' `heap`, a floor), 25.3 bytes a row over
/// ×27's 42 M rows (1,011 MiB), 26.5 over ×3's 4.7 M, 21.6 over the 1 GB
/// CSV's 9.4 M, 26.7 a median with three over ×27 (3,231 MiB), and 22 a
/// pivot's (886 MiB), so 32. Three over ×27 are refused at their turn.
const TOTALS_MEDIAN_ROW: u64 = 32;

/// A distinct count's state, fixed a count and a distinct value it holds:
/// its values are bounded by its groups' distinct counts added up (the
/// stored table's, `crate::group::Folded::distinct`). Measured with
/// DuckDB's count, its heap alike: 1.57 M short texts at 80 to 81 MiB on
/// ×3 and ×27, 10 M and 30 M integers at 282 and 945 MiB (heap 1,009) on
/// `groupings.parquet`, so 64 MiB and 64 bytes a value; on the 1 GB CSV,
/// whose text is cast from its chunks' tables, 1.57 M at 254 and 316 MiB,
/// so 256 bytes a value there. A long text's (past 12 characters, held
/// apart) is more than is reserved, and is let spill (`docs/DECISIONS.md`,
/// "Scope", 2026-12-29): 30 M of 64 characters at 2,992 MiB, some 105
/// bytes a value.
const TOTALS_DISTINCT_FIXED: u64 = 64 * MIB;
const TOTALS_DISTINCT_VALUE: u64 = 64;
const TOTALS_DISTINCT_CSV_VALUE: u64 = 256;

/// An export's reserve: what a `COPY` of a view's rows took beside its
/// writer (`perf/peaks.ts`' `export-` cases: a CSV's 3 to 13 MiB over
/// what was held, from 4.7 M to 42 M rows; a Parquet file's 4 to 23).
const EXPORT_FIXED: u64 = 32 * MIB;

/// The rows of a row group DuckDB's Parquet writer holds before it writes
/// it out (its `ROW_GROUP_SIZE`'s default).
const PARQUET_ROW_GROUP: u64 = 122_880;

/// The rows of DuckDB's vector, which a row group is whole ones of.
const VECTOR: u64 = 2048;

/// The most a row group may hold as it's written: one of wider rows is cut
/// to the rows that fit ([`Group::size`]), so no view is refused for how
/// wide it is. Cut so, 200,000 rows of 768 floats take 964 MiB in place of
/// 2,096, and 150,000 of 8 kB of text 849 in place of 2,217, their files no
/// larger and as fast. Much under it the estimate is passed, since a group
/// begins before the last is let go: 610 MiB for groups of 507.
const PARQUET_GROUP_HELD: u64 = 1024 * MIB;

/// What a Parquet export holds of a row group at its peak: this many times
/// its rows' bytes, in tenths, and this many bytes a value of their lists,
/// which the writer keeps a place and a level for ([`Row`]). DuckDB's own
/// count misses most of it, so it's read as its heap's growth
/// (`perf/peaks.ts`' `export-` cases, and lists made for it): 25 bytes a
/// value for lists of floats (616 MiB for 40,000 rows of 768, 1,809 for
/// 100,000, 2,055 for 200,000, whose first full row group is the peak), 27
/// to 29 for lists of 8 bytes, 41 for lists of short texts, and 3 times a
/// text that doesn't repeat (887 MiB for 20,000 rows of 15 kB).
const PARQUET_TENTHS: u64 = 35;
const PARQUET_ITEM: u64 = 14;

/// The most lines a JSONL export makes at a time (DuckDB's vector), and
/// how many times over their text is held as it does: DuckDB's own count
/// misses it, so it's read as its heap's growth (`perf/peaks.ts`'
/// `export-…-jsonl` cases). Texts are the most, their writer reserving for
/// every character escaped: 348 MiB for lines of 16.7 kB of text (10.7
/// times), 82 for 8 kB of numbers, 117 for 12.5 kB of messages, 716 for
/// 65 kB of numbers, whose read takes 326 of it.
const JSONL_LINES: u64 = 2048;
const JSONL_HELD: u64 = 12;

/// What a workbook's query holds of its batches, 2,048 rows each
/// ([`VECTOR`]), past the pages it reads: up to this many of them, by what
/// DuckDB hands over, and at most [`SHEET_MOST`], or two where a batch is
/// larger. Measured (`perf/peaks.ts`' `export-…-xlsx` cases, and files made
/// for it): 9 batches of 17 MiB, 11 of 9, 3 of 14, and less than one of 119
/// and of 183.
const SHEET_BATCHES: u64 = 12;
const SHEET_MOST: u64 = 256 * MIB;

/// What a refusal for memory ends with where a view holds something.
const FREE_SOME: &str = "Close a view to free some memory.";

/// The words every refusal for memory has, and no other, which the notice's
/// "What it holds" goes with.
pub const WHILE_IT_BUILDS: &str = "of DuckDB's memory while it builds";

/// What a row holds in DuckDB's memory, on average: its bytes, and how many
/// values its lists hold (`crate::export::width`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub bytes: u64,
    pub items: u64,
}

impl Row {
    /// A row of `rows` that hold `bytes` and `items` together, each rounded
    /// up; none of no rows.
    pub fn of(bytes: u64, items: u64, rows: u64) -> Option<Self> {
        (rows > 0).then(|| Self {
            bytes: bytes.div_ceil(rows),
            items: items.div_ceil(rows),
        })
    }

    /// The wider of two readings of the same rows.
    pub fn most(self, other: Self) -> Self {
        Self {
            bytes: self.bytes.max(other.bytes),
            items: self.items.max(other.items),
        }
    }
}

/// A Parquet file's rows: how many, and what one holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Group {
    pub rows: u64,
    pub row: Row,
}

impl Group {
    /// What its writer holds of a row.
    fn row_held(self) -> u64 {
        (self.row.bytes.saturating_mul(PARQUET_TENTHS) / 10)
            .saturating_add(self.row.items.saturating_mul(PARQUET_ITEM))
    }

    /// The rows of each of its row groups: DuckDB's default, or as many
    /// whole vectors as [`PARQUET_GROUP_HELD`] takes, one at least.
    fn size(self) -> u64 {
        let fit = PARQUET_GROUP_HELD / self.row_held().max(1);
        (fit / VECTOR * VECTOR).clamp(VECTOR, PARQUET_ROW_GROUP)
    }

    /// [`Self::size`] where it isn't DuckDB's default: what the `COPY`
    /// says (`crate::export::copy_sql`).
    pub fn cut(self) -> Option<u64> {
        Some(self.size()).filter(|size| *size < PARQUET_ROW_GROUP)
    }

    /// What its writer holds: one row group's rows, or all of them where
    /// there are fewer. A cut group can pass its size by up to a vector,
    /// where a filter leaves the vectors it's gathered from part full.
    fn held(self) -> u64 {
        let most = self.cut().map_or(PARQUET_ROW_GROUP, |size| size + VECTOR);
        self.row_held().saturating_mul(self.rows.min(most))
    }
}

/// A JSONL file's lines: how many, and one's bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lines {
    pub rows: u64,
    pub bytes: u64,
}

/// A workbook's rows, as DuckDB hands them to what writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sheet {
    pub rows: u64,
    /// One's bytes as they're handed over.
    pub bytes: u64,
    /// The pages it reads of a Parquet file, unzipped
    /// (`crate::export::Footer::pages`): held as long as the query is open,
    /// which is as long as the workbook takes, whatever a filter leaves of
    /// their rows. None where a table is read. Measured at 582 MiB for a row
    /// group of 600 numbers by 122,880 rows, and 1,629 for one of 201 by
    /// 1,000,000, for pages of 563 and 1,533.
    pub pages: u64,
}

impl Sheet {
    fn held(self) -> u64 {
        let batch = self.bytes.saturating_mul(self.rows.min(VECTOR));
        let batches = (batch.saturating_mul(SHEET_BATCHES))
            .min(SHEET_MOST)
            .max(batch.saturating_mul(2));
        // A tenth over the pages, which the readings were at most.
        batches.saturating_add(self.pages / 10 * 11)
    }
}

/// What DuckDB hands over of a workbook's row, and the pages its query reads
/// (`Sheet`): none where the footer wasn't read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Handed {
    pub bytes: u64,
    pub pages: Option<u64>,
}

/// The pages a query reads at once of a Parquet file whose footer wasn't
/// read: a row group, as DuckDB writes one, of the columns of `types` that
/// are all of one width, of a file of `rows` rows.
pub fn unread_pages<'a>(types: impl IntoIterator<Item = &'a str>, rows: u64) -> u64 {
    let row: u64 = types.into_iter().filter_map(fixed_bytes).sum();
    row.saturating_mul(rows.min(PARQUET_ROW_GROUP))
}

/// What a build is, for its estimate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Build {
    /// A sort's copy of `rows` rows of `row_bytes` each ([`row_bytes`] as
    /// it's queued, [`copied_row`] at its turn), read through a grouping's
    /// condition where its view has one.
    Sort {
        rows: u64,
        row_bytes: u64,
        condition: bool,
    },
    /// A filter's index (or "Show all rows"'), reading `rows` rows,
    /// through a grouping's condition where its view has one (and
    /// "Show all rows"' own always).
    Index { rows: u64, condition: bool },
    /// A grouping or `duplicates`, holding `columns` columns
    /// (`crate::group::Grouping::columns_held`) of `rows` rows, `medians`
    /// medians among its summaries (`crate::group::Grouping::medians`); a
    /// pivot with them, of `cells` cells (its row keys by its spread
    /// columns, `crate::group::Grouping::cells`; 0 for any other).
    Group {
        rows: u64,
        columns: u64,
        medians: u64,
        cells: u64,
    },
    /// A grouped view's totals read from `rows` rows: through a semi join
    /// to `kept` groups where a filter keeps some (0 with none), with
    /// `distinct` distinct counts holding at most `values` distinct
    /// values (of a CSV's tables where `csv`), and `medians` medians.
    Totals {
        rows: u64,
        kept: u64,
        distinct: u64,
        values: u64,
        csv: bool,
        medians: u64,
    },
    /// An export (`crate::export::copy_sql`): the `COPY` of the view's
    /// rows as they're read, a Parquet file's writer holding a row group
    /// of its rows (`parquet`; none for the others), read through a
    /// grouping's condition where its view has one ("Show all rows") and no
    /// sort's copy. `jsonl`: a JSONL file's lines, and `sheet` an XLSX
    /// file's rows, no `COPY` but a streamed query; none for the others.
    Export {
        parquet: Option<Group>,
        jsonl: Option<Lines>,
        sheet: Option<Sheet>,
        condition: bool,
    },
}

/// A condition's part of a build's peak, where it reads through one.
fn held_again(condition: bool) -> u64 {
    if condition { CONDITION } else { 0 }
}

impl Build {
    /// Its estimated peak, in bytes.
    pub fn estimate(self) -> u64 {
        match self {
            Build::Sort {
                rows,
                row_bytes,
                condition,
            } => (rows.saturating_mul(row_bytes) / 10 * SORT_TENTHS)
                .saturating_add(held_again(condition)),
            Build::Index { rows, condition } => rows
                .saturating_mul(INDEX_ROW)
                .saturating_add(held_again(condition)),
            Build::Group {
                rows,
                columns,
                medians,
                cells,
            } => {
                let columns = columns.max(1);
                let reserve = GROUP_FIXED.saturating_add(columns.saturating_mul(GROUP_COLUMN));
                let groups = rows.saturating_mul(
                    GROUP_ROW.saturating_add(columns.saturating_mul(GROUP_ROW_COLUMN)),
                );
                reserve
                    .min(groups)
                    .saturating_add(
                        rows.saturating_mul(medians)
                            .saturating_mul(GROUP_MEDIAN_ROW),
                    )
                    .saturating_add(cells.saturating_mul(PIVOT_CELL))
            }
            Build::Totals {
                rows,
                kept,
                distinct,
                values,
                csv,
                medians,
            } => {
                let value = if csv {
                    TOTALS_DISTINCT_CSV_VALUE
                } else {
                    TOTALS_DISTINCT_VALUE
                };
                kept.saturating_mul(TOTALS_KEY)
                    .saturating_add(distinct.saturating_mul(TOTALS_DISTINCT_FIXED))
                    .saturating_add(values.saturating_mul(value))
                    .saturating_add(medians.saturating_mul(rows.saturating_mul(TOTALS_MEDIAN_ROW)))
            }
            Build::Export {
                parquet,
                jsonl,
                sheet,
                condition,
            } => EXPORT_FIXED
                .saturating_add(jsonl.map_or(0, |lines| {
                    lines
                        .bytes
                        .saturating_mul(lines.rows.min(JSONL_LINES))
                        .saturating_mul(JSONL_HELD)
                }))
                .saturating_add(parquet.map_or(0, Group::held))
                .saturating_add(sheet.map_or(0, Sheet::held))
                .saturating_add(held_again(condition)),
        }
    }
}

/// A text's (or a list's) own bytes, before what it holds.
pub const HEADER: u64 = 16;

/// A value of DuckDB type `data_type` as a sort holds it, in bytes: a text
/// (or anything nested) its 16-byte header, its characters past 12 being
/// the source's ([`row_bytes`]'s `text`).
pub fn type_bytes(data_type: &str) -> u64 {
    fixed_bytes(data_type).unwrap_or(HEADER)
}

/// [`type_bytes`] of a type whose values are all as wide; none for one
/// whose values each hold their own (a text, anything nested).
pub fn fixed_bytes(data_type: &str) -> Option<u64> {
    let upper = data_type.trim().to_ascii_uppercase();
    if let Some(precision) = upper
        .strip_prefix("DECIMAL(")
        .and_then(|rest| rest.split(',').next())
        .and_then(|precision| precision.trim().parse::<u32>().ok())
    {
        return Some(match precision {
            0..=4 => 2,
            5..=9 => 4,
            10..=18 => 8,
            _ => 16,
        });
    }
    Some(match upper.as_str() {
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
        _ => return None,
    })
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

/// A row of `columns` as a sort's copy holds it, where its texts and nested
/// values were measured to hold `varying` bytes together, headers and all
/// (`crate::export::width`): the source's own bytes a row (`text`) can be
/// far fewer, since lists and texts that repeat compress to almost nothing.
/// Never less than [`row_bytes`].
pub fn copied_row(columns: &[ColumnInfo], text: u64, varying: u64) -> u64 {
    let fixed: u64 = columns
        .iter()
        .filter_map(|column| fixed_bytes(&column.data_type))
        .sum();
    row_bytes(columns, text).max((8 + fixed).saturating_add(varying))
}

/// Why a build whose peak is `estimate` can't start with `held` counted,
/// or none if it fits under [`PEAK_LINE`]. Said after "Couldn't sort:"
/// and its kin.
#[cfg(test)]
pub fn refusal(held: u64, estimate: u64) -> Option<String> {
    refusal_under(PEAK_LINE, held, estimate, true)
}

/// Why a build that needs `estimate` beside `held` doesn't start under
/// `line`, or none if it does. `closing` some view would free some of it:
/// one holds something.
pub fn refusal_under(line: u64, held: u64, estimate: u64, closing: bool) -> Option<String> {
    if held.saturating_add(estimate) <= line {
        return None;
    }
    let free = line.saturating_sub(held);
    let free = if free < MIB {
        "none is free".to_owned()
    } else {
        format!("{} is free", mib(free))
    };
    let why = format!(
        "it needs about {} {WHILE_IT_BUILDS}, and {free}",
        mib(estimate)
    );
    Some(if closing {
        format!("{why}. {FREE_SOME}")
    } else {
        why
    })
}

/// Why a build that needs `estimate` doesn't start where what DuckDB holds
/// couldn't be read: nothing else would stop one that doesn't fit.
pub fn unread(estimate: u64) -> String {
    format!(
        "it needs about {} {WHILE_IT_BUILDS}, and what is free couldn't be read",
        mib(estimate)
    )
}

/// What DuckDB-Wasm's read-ahead holds once its worker has registered a
/// remote file: ten buffers of up to 16 MB, shared by every remote file
/// and kept for the worker's life, which `duckdb_memory()` never counts
/// (`docs/DECISIONS.md`, "Scope", 2026-12-10, "What a remote read
/// holds…"). Counted whole, its cap, from the first registration.
pub const READ_AHEAD: u64 = 160 * MIB;

/// What a build is admitted beside: DuckDB's `counted`, plus
/// [`READ_AHEAD`] once the worker has registered a remote file
/// (`remote`).
pub fn held(counted: u64, remote: bool) -> u64 {
    if remote {
        counted.saturating_add(READ_AHEAD)
    } else {
        counted
    }
}

/// "2,040 MiB".
fn mib(bytes: u64) -> String {
    format!("{} MiB", format_count((bytes + MIB / 2) / MIB))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_figures_are_the_ones_decided() {
        assert_eq!(PEAK_LINE, 2918 * MIB);
        assert_eq!(SPILL_CAP, 1792 * MIB);
        // A file at its limit leaves a filter's index of 40 M rows its room.
        assert_eq!(refusal(crate::chunked::LOAD_LIMIT, 870 * MIB), None);
    }

    #[test]
    fn a_checks_line_only_lowers_the_peaks_line() {
        assert_eq!(line_under(None), PEAK_LINE);
        assert_eq!(line_under(Some("96")), 96 * MIB);
        assert_eq!(line_under(Some("0")), 0);
        // Raised past it, it stays the line: whether its bytes saturate
        // (u64::MAX MiB) or it's too large to read as a number at all.
        assert_eq!(line_under(Some("100000")), PEAK_LINE);
        assert_eq!(line_under(Some(&u64::MAX.to_string())), PEAK_LINE);
        assert_eq!(line_under(Some("99999999999999999999999")), PEAK_LINE);
        assert_eq!(line_under(Some("lots")), PEAK_LINE);
    }

    #[test]
    fn a_remote_files_read_ahead_counts_as_held_once_registered() {
        assert_eq!(held(500 * MIB, false), 500 * MIB);
        assert_eq!(held(500 * MIB, true), 660 * MIB);
        assert_eq!(held(u64::MAX, true), u64::MAX);
        // A build that fits beside a dropped file's holds is refused
        // beside a remote one's, 160 MiB sooner.
        let estimate = PEAK_LINE - 600 * MIB;
        assert_eq!(refusal(held(500 * MIB, false), estimate), None);
        let refused = refusal(held(500 * MIB, true), estimate).unwrap();
        // What's free is the line less the read-ahead too.
        let free = mib(PEAK_LINE - 660 * MIB);
        assert!(
            refused.contains(&format!("and {free} is free")),
            "{refused}"
        );
    }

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
    fn a_sorts_estimate_follows_what_its_rows_hold() {
        let peak = |rows, types: &[&str], text, varying, all: bool| {
            let columns: Vec<ColumnInfo> = types
                .iter()
                .map(|data_type| ColumnInfo::new("c", *data_type))
                .collect();
            let row_bytes = copied_row(&columns, text, varying);
            let build = Build::Sort {
                rows,
                row_bytes,
                condition: all,
            };
            build.estimate() / MIB
        };
        // Lists and texts that compress to 2 to 4 bytes a row of the file,
        // measured by DuckDB's count or its heap's growth, the larger.
        for (rows, types, varying, all, measured) in [
            // 768 small integers, of 8 bytes and of 4 (taken as 8).
            (50_000, ["BIGINT", "BIGINT[]"], 6_160, false, 607),
            (50_000, ["BIGINT", "INTEGER[]"], 6_160, false, 308),
            (50_000, ["BIGINT", "BOOLEAN[]"], 784, false, 88),
            // 200 short texts, held in their headers.
            (50_000, ["BIGINT", "VARCHAR[]"], 3_216, false, 179),
            // Texts of 4.9 kB, 50 of them repeated.
            (100_000, ["BIGINT", "VARCHAR"], 4_776, false, 948),
            // Through a grouping's condition ("Show all rows").
            (50_000, ["BIGINT", "BIGINT[]"], 6_160, true, 696),
        ] {
            let reserved = peak(rows, &types, 4, varying, all);
            assert!(
                reserved >= measured,
                "{types:?}: {reserved} MiB for {measured}"
            );
        }
        // Rows the source's own bytes say enough of keep their estimate,
        // however little was measured of them.
        let x3 = asteroids();
        assert_eq!(copied_row(&x3, 24, 0), row_bytes(&x3, 24));
        assert_eq!(copied_row(&x3, 24, 4 * 16 + 11), row_bytes(&x3, 24));
    }

    #[test]
    fn an_exports_estimate_is_over_its_measured_peak() {
        let peak = |build: Build| build.estimate() / MIB;
        let x3 = row_bytes(&asteroids(), 24);
        // A CSV: measured 3 MiB over ×3's 4.7 M rows, 13 over ×27's 42 M.
        let csv = Build::Export {
            parquet: None,
            jsonl: None,
            sheet: None,
            condition: false,
        };
        assert_eq!(peak(csv), 32);
        // Parquet: measured 23 over ×3's rows, filtered, or sorted.
        let flat = |rows| {
            Some(Group {
                rows,
                row: Row {
                    bytes: x3,
                    items: 0,
                },
            })
        };
        let parquet = Build::Export {
            parquet: flat(4_702_569),
            jsonl: None,
            sheet: None,
            condition: false,
        };
        assert_eq!(peak(parquet), 106);
        // "Show all rows" of ×3: measured 19, over 13 groups.
        assert_eq!(
            peak(Build::Export {
                parquet: flat(4_702_569),
                jsonl: None,
                sheet: None,
                condition: true,
            }),
            234
        );
        // A small file's as a CSV: measured 36, over the fixed part alone.
        assert!(
            peak(Build::Export {
                parquet: None,
                jsonl: None,
                sheet: None,
                condition: true,
            }) > 36
        );
        // JSONL: by its line's width, over DuckDB's heap's growth.
        for (line, measured) in [
            (280, 15),
            (4_170, 80),
            (8_000, 82),
            (12_500, 117),
            (16_700, 348),
            (65_000, 716),
        ] {
            let jsonl = Build::Export {
                parquet: None,
                jsonl: Some(Lines {
                    rows: 20_000,
                    bytes: line,
                }),
                sheet: None,
                condition: false,
            };
            assert!(peak(jsonl) >= measured, "{line}: {} MiB", peak(jsonl));
        }
        // A few wide lines hold their own text alone: 5 of 200 kB.
        let few = Build::Export {
            parquet: None,
            jsonl: Some(Lines {
                rows: 5,
                bytes: 200_000,
            }),
            sheet: None,
            condition: false,
        };
        assert_eq!(peak(few), 43);
    }

    #[test]
    fn a_workbooks_reserve_is_over_its_measured_peak() {
        let peak = |rows, bytes, pages| {
            Build::Export {
                parquet: None,
                jsonl: None,
                sheet: Some(Sheet {
                    rows,
                    bytes,
                    pages: pages * MIB,
                }),
                condition: false,
            }
            .estimate()
                / MIB
        };
        for (rows, bytes, pages, measured) in [
            // Texts of 15 kB, 16, and 12; lists as their text, of 1,536
            // numbers that repeat and of 1,536 and 768 that don't.
            (20_000, 15_100, 288, 256),
            (40_000, 16_040, 313, 256),
            (60_000, 12_450, 243, 129),
            (20_000, 8_780, 59, 209),
            (25_000, 17_500, 121, 193),
            (20_000, 9_360, 12, 57),
            // 600 numbers a row, every row and 2,000 of 250,000, and 201 of
            // a row group of a million.
            (40_000, 4_900, 183, 288),
            (2_000, 4_900, 563, 582),
            (2_000, 1_650, 1_533, 1_629),
            // The same as pyarrow writes it, in pages of its own.
            (2_000, 1_650, 201, 51),
            // Rows of 61 kB and of 91.
            (8_000, 60_900, 238, 320),
            (8_000, 91_300, 357, 480),
            // Five rows of a megabyte.
            (5, 1_079_700, 5, 27),
            // A full sheet of fifty short columns, from its chunks' tables.
            (1_048_575, 540, 0, 0),
        ] {
            let reserved = peak(rows, bytes, pages);
            assert!(
                reserved >= measured,
                "{rows} rows of {bytes}: {reserved} MiB for {measured}"
            );
            assert!(refusal(0, reserved * MIB).is_none(), "{rows} rows");
        }
        // By hand: 32 and 12 batches of 2,048 rows of 1 kB, 24; with 100 MiB
        // of pages, 110 more.
        assert_eq!(peak(1_000_000, 1_024, 0), 32 + 24);
        assert_eq!(peak(1_000_000, 1_024, 100), 32 + 24 + 110);
        // No more rows than it has.
        assert_eq!(peak(1_024, 1_024, 0), 32 + 12);
        // Past 21 MiB a batch, 256; past 128, two of them.
        assert_eq!(peak(1_000_000, 50 * 1_024, 0), 32 + 256);
        assert_eq!(peak(1_000_000, 200 * 1_024, 0), 32 + 800);
    }

    #[test]
    fn pages_unread_are_a_row_group_of_the_columns_of_one_width() {
        let types = ["BIGINT", "VARCHAR", "INTEGER", "FLOAT[]"];
        assert_eq!(unread_pages(types, 1_000), 12_000);
        assert_eq!(unread_pages(types, 1_000_000), 12 * 122_880);
    }

    #[test]
    fn a_parquet_exports_reserve_follows_what_its_rows_hold() {
        let peak = |rows, bytes, items| {
            Build::Export {
                parquet: Some(Group {
                    rows,
                    row: Row { bytes, items },
                }),
                jsonl: None,
                sheet: None,
                condition: false,
            }
            .estimate()
                / MIB
        };
        // A list's values, by the heap's growth: 768 floats a row (random),
        // 8-byte numbers, and 200 short texts.
        for (rows, bytes, items, measured) in [
            (20_000, 3_100, 768, 357),
            (40_000, 3_100, 768, 616),
            // In row groups of 49,152 rows.
            (200_000, 3_100, 768, 964),
            (30_000, 6_180, 768, 644),
            (50_000, 6_180, 768, 1_035),
            (100_000, 3_440, 200, 775),
            // Long texts: a Parquet file's, a JSON Lines file's lists, and
            // ones that repeat, read from a sort's copy.
            (20_000, 8_030, 0, 232),
            (20_000, 15_120, 0, 887),
            (60_000, 8_030, 0, 476),
            // 36,864 rows a group.
            (150_000, 8_030, 0, 849),
        ] {
            let reserved = peak(rows, bytes, items);
            assert!(
                reserved >= measured,
                "{rows} rows: {reserved} MiB for {measured}"
            );
            assert!(refusal(0, reserved * MIB).is_none(), "{rows} rows");
        }
    }

    #[test]
    fn a_row_group_is_cut_to_what_may_be_held() {
        let group = |rows, bytes, items| Group {
            rows,
            row: Row { bytes, items },
        };
        // The asteroids' rows, and any far under a group's worth, are
        // written as DuckDB writes them.
        assert_eq!(group(4_702_569, 160, 0).cut(), None);
        assert_eq!(group(1, 0, 0).cut(), None);
        assert_eq!(group(200_000, 3_100, 768).cut(), Some(49_152));
        assert_eq!(group(150_000, 8_030, 0).cut(), Some(36_864));
        // Whole vectors, one at least.
        assert_eq!(group(1_000_000, 10_000_000, 0).cut(), Some(2_048));
        // However wide its rows, up to a vector of them, a view's export
        // has room with nothing else held.
        for bytes in [100, 8_030, 65_000, 140_000] {
            let build = Build::Export {
                parquet: Some(group(10_000_000, bytes, 0)),
                jsonl: None,
                sheet: None,
                condition: false,
            };
            assert!(refusal(0, build.estimate()).is_none(), "{bytes}");
        }
    }

    #[test]
    fn a_small_files_export_reserves_its_own_rows_alone() {
        // Four rows whose tables are whole blocks of 256 KiB: a JSON Lines
        // file's read as 65 kB a row and more, refused as 15,398 MiB.
        for table in [3 * MIB, 64 * MIB] {
            let few = Build::Export {
                parquet: Some(Group {
                    rows: 4,
                    row: Row {
                        bytes: row_bytes(&asteroids(), table / 4),
                        items: 0,
                    },
                }),
                jsonl: None,
                sheet: None,
                condition: false,
            };
            assert!(few.estimate() <= 32 * MIB + 4 * table, "{table}");
        }
        assert_eq!(Row::of(10, 3, 4), Some(Row { bytes: 3, items: 1 }));
        assert_eq!(Row::of(10, 3, 0), None);
    }

    #[test]
    fn each_estimate_is_over_its_measured_peak() {
        let peak = |build: Build| build.estimate() / MIB;
        // ×3 sorted: measured 1,588 by H, 1,704 by full_name.
        let x3 = row_bytes(&asteroids(), 24);
        assert_eq!(
            peak(Build::Sort {
                rows: 4_702_569,
                row_bytes: x3,
                condition: false,
            }),
            2040
        );
        // Filtered to 1,859,703: measured 650.
        assert!(
            peak(Build::Sort {
                rows: 1_859_703,
                row_bytes: x3,
                condition: false,
            }) > 650
        );
        // The CSV's tables, 318 MiB over 9,405,186 rows; 3,719,418 sorted
        // peaked at 1,429.
        let csv = row_bytes(&asteroids(), 35);
        assert!(
            peak(Build::Sort {
                rows: 3_719_418,
                row_bytes: csv,
                condition: false,
            }) > 1429
        );
        // ×27's index: measured 711 at most.
        assert_eq!(
            peak(Build::Index {
                rows: 42_323_121,
                condition: false
            }),
            807
        );
    }

    #[test]
    fn a_builds_estimate_counts_its_views_condition() {
        let peak = |build: Build| build.estimate() / MIB;
        let x3 = row_bytes(&asteroids(), 24);
        let sort = |rows, condition| {
            peak(Build::Sort {
                rows,
                row_bytes: x3,
                condition,
            })
        };
        // ×3's "Show all rows" sorted: measured 1,621 by pdes (13 groups)
        // and 1,583 by H (1.57 M), where All rows sorted peaks at 1,590.
        let sorted = sort(4_702_569, true);
        assert_eq!(sorted, sort(4_702_569, false) + 128);
        assert!(sorted > 1621, "{sorted}");
        // Filtered to 1,859,703 first: measured 524.
        assert!(sort(1_859_703, true) > 524);
        let index = |rows, condition| peak(Build::Index { rows, condition });
        // An index of it, and its own: measured 118 and 120 over 1.57 M
        // groups, past what an index alone is given.
        assert!(index(4_702_569, false) < 118);
        assert!(index(4_702_569, true) > 120);
        // ×27's own: measured 665 (13 groups) and 629 (1.57 M).
        assert_eq!(index(42_323_121, true), 935);
        // Beside another view's copy of ×3 (151 MiB), the sort starts.
        assert!(refusal(161 * MIB, sorted * MIB).is_none());
    }

    #[test]
    fn a_groupings_estimate_follows_its_groups_not_its_rows() {
        let peak = |rows: u64, columns: u64| {
            Build::Group {
                rows,
                columns,
                medians: 0,
                cells: 0,
            }
            .estimate()
                / MIB
        };
        // Over 1.57 M groups, ×3 (4.7 M rows) and ×27 (42 M) alike:
        // `duplicates pdes` (one column) 93 on both; `group pdes count
        // avg(H)` (two) 224 and 178; six columns 286 and 251.
        for rows in [4_702_569, 42_323_121] {
            assert!(peak(rows, 1) > 93, "{rows}");
            assert!(peak(rows, 2) > 224, "{rows}");
            assert!(peak(rows, 6) > 286, "{rows}");
            // Five sums of floats beside the key: six read, eleven held.
            assert!(peak(rows, 11) > 443, "{rows}");
        }
        // The file's rows don't move it: ×27 is estimated as ×3 is.
        assert_eq!(peak(4_702_569, 2), peak(42_323_121, 2));
        assert_eq!(peak(42_323_121, 2), 256);
        // A small file can't have more groups than rows: GCAT's 71,431
        // grouped by two columns.
        assert!(peak(71_431, 2) < 16);
    }

    #[test]
    fn a_groupings_medians_are_estimated_by_its_rows() {
        let peak = |rows: u64, columns: u64, medians: u64| {
            Build::Group {
                rows,
                columns,
                medians,
                cells: 0,
            }
            .estimate()
                / MIB
        };
        let (x3, x27) = (4_702_569, 42_323_121);
        // Measured, over 1.57 M groups: one median, then three.
        assert_eq!(peak(x3, 2, 1), 345);
        assert!(peak(x3, 4, 3) > 523, "{}", peak(x3, 4, 3));
        assert!(peak(x27, 2, 1) > 642, "{}", peak(x27, 2, 1));
        assert!(peak(x27, 4, 3) > 1558, "{}", peak(x27, 4, 3));
        // Three over ×27 still start, with other views' tables held.
        assert!(refusal(170 * MIB, peak(x27, 4, 3) * MIB).is_none());
        assert!(refusal(180 * MIB, peak(x27, 4, 3) * MIB).is_some());
    }

    #[test]
    fn a_pivots_estimate_counts_its_cells() {
        let peak = |cells: u64| {
            Build::Group {
                rows: 4_702_569,
                columns: 2,
                medians: 0,
                cells,
            }
            .estimate()
                / MIB
        };
        // 1.57 M row keys, a count spread: measured 683 MiB at 20 columns,
        // 1,499 at 50, and 2,962 at 100, which no line admits.
        let keys = 1_570_000;
        assert!(peak(keys * 20) > 683, "{}", peak(keys * 20));
        assert!(peak(keys * 50) > 1499, "{}", peak(keys * 50));
        assert!(peak(keys * 100) > 2962, "{}", peak(keys * 100));
        assert!(refusal(0, peak(keys * 100) * MIB).is_some());
        // The cap's 24 columns, NULL's, and "Other" over them fit.
        assert!(refusal(0, peak(keys * 26) * MIB).is_none());
        // A few row keys cost a grouping's reserve; no cells, a grouping's.
        assert_eq!(peak(13 * 26), peak(0));
    }

    #[test]
    fn a_totals_estimate_is_over_its_measured_peak() {
        let peak = |rows: u64, kept: u64, medians: u64| {
            Build::Totals {
                rows,
                kept,
                distinct: 0,
                values: 0,
                csv: false,
                medians,
            }
            .estimate()
                / MIB
        };
        let distinct = |rows: u64, values: u64, csv: bool| {
            Build::Totals {
                rows,
                kept: 0,
                distinct: 1,
                values,
                csv,
                medians: 0,
            }
            .estimate()
                / MIB
        };
        // Measured (`perf/peaks.ts`): a median's heap over ×3, ×27, and
        // the CSV; three over ×27.
        assert!(peak(4_702_569, 0, 1) > 119);
        assert!(peak(42_323_121, 0, 1) > 1011);
        assert!(peak(9_405_186, 0, 1) > 194);
        assert!(peak(42_323_121, 0, 3) > 3231);
        // A distinct count by its values: 1.57 M over ×27 and the CSV, 10 M
        // and 30 M integers.
        assert!(distinct(42_323_121, 1_567_523, false) > 81);
        assert!(distinct(9_405_186, 1_567_523, true) > 316);
        assert!(distinct(30_000_000, 10_000_000, false) > 282);
        assert!(distinct(30_000_000, 30_000_000, false) > 1009);
        // Thirty million fit at their turn; its rows alone don't decide it.
        assert!(refusal(0, distinct(30_000_000, 30_000_000, false) * MIB).is_none());
        assert_eq!(distinct(42_323_121, 0, false), distinct(100, 0, false));
        // The semi join's keys: 45 MiB over 783,762 kept.
        assert!(peak(42_323_121, 783_762, 0) > 45);
        // One median over ×27 fits; three are refused at their turn.
        assert!(refusal(0, peak(42_323_121, 1_567_523, 1) * MIB).is_none());
        assert!(refusal(0, peak(42_323_121, 0, 3) * MIB).is_some());
    }

    #[test]
    fn a_build_starts_only_when_its_peak_fits() {
        let sort = Build::Sort {
            rows: 4_702_569,
            row_bytes: 182,
            condition: false,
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
                "it needs about 2,041 MiB of DuckDB's memory while it builds, and 2,012 MiB is free. Close a view to free some memory."
            )
        );
        // No view holds anything: closing one would free nothing.
        assert_eq!(
            refusal_under(PEAK_LINE, 906 * MIB, sort, false).as_deref(),
            Some(
                "it needs about 2,041 MiB of DuckDB's memory while it builds, and 2,012 MiB is free"
            )
        );
        assert_eq!(
            unread(sort),
            "it needs about 2,041 MiB of DuckDB's memory while it builds, and what is free couldn't be read"
        );
        assert_eq!(
            refusal(PEAK_LINE, sort).as_deref(),
            Some(
                "it needs about 2,041 MiB of DuckDB's memory while it builds, and none is free. Close a view to free some memory."
            )
        );
        // The 1 GB CSV filtered to 8.3 M rows, which ran DuckDB out:
        // refused with nothing held but its own tables.
        assert!(
            refusal(
                318 * MIB,
                Build::Sort {
                    rows: 8_318_832,
                    row_bytes: row_bytes(&asteroids(), 35),
                    condition: false,
                }
                .estimate()
            )
            .is_some()
        );
    }
}
