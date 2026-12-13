//! What a read of a remote Parquet file fetches, as one function for every
//! figure Tycho says of it: a step's ask, a page's, the view's, and a
//! running task's whole (`docs/DECISIONS.md`, "Scope", 2026-12-11, "A
//! figure Tycho says counts what DuckDB-Wasm's read-ahead fetches…"). The
//! status bar's count is the file's read counter, what was fetched, never
//! this.
//!
//! It reads the file's footer by row group and column chunk ([`Layout`],
//! [`layout_sql`]) and models DuckDB-Wasm 1.32.0's read-ahead
//! (`engines/duckdb/CLAUDE.md`, "Every page read costs at least ~1.39 MB"
//! and "A query over a URL's file reads each column it names whole"):
//!
//! - **A run** of bytes read in one go (a row group's chunks that lie side
//!   by side, or row groups whose gap is under [`WINDOW`]) costs what the
//!   read-ahead's steps reach to cover it ([`ramp`]): 16 KiB, 64 KiB, 256
//!   KiB, 1 MiB, 4 MiB, then 16 MiB at a time. A lone 1.09 MB row group,
//!   1,392,640 bytes: the measured "at least 1.39 MB".
//! - **A whole-column step** reads its columns' chunks in every row group,
//!   each run at least [`CHUNK_FLOOR`], and [`STEP_START`] more. Measured
//!   through the bridge on the 1 GB file and its ×3 (`perf/remote-cost.ts`,
//!   2026-12-10): `H` alone 116.5 MB and 16.2 MB, this 117.1 and 16.8;
//!   `class` (4 KB chunks) 49.8 MB and 9.0, this 49.3 and 9.2. A step of
//!   several queries counts each ([`crate::remote::figure`]): a pivot's
//!   values read, then its build.
//! - **A page** reads every column of the row groups that hold its rows
//!   ([`Layout::rows`]), every column until the tall table reads only the
//!   shown ones (its `PLAN.md`, "Reading the shown columns only"): a
//!   filtered page's figure within ×0.88 to ×1.37 of what was fetched.
//!
//! Each is checked against every case `remote-cost --only filtered`
//! measured, and the 2026-12-10 steps, by `just tycho figure-check`
//! (`data/figure-check.ts`, this module's `check`): the bytes fetched
//! within the figure plus [`WINDOW`] a query. The steps and the floors are
//! DuckDB-Wasm's internals: run it again at a bump
//! (`.claude/rules/toolchain.md`).

use seiza_duckdb::arrow::{QueryResult, Value};
use seiza_duckdb::sql::{column, string_literal};

/// The read-ahead's last step, and the largest gap between two row groups
/// a read of both fetches across (rows by list read the gaps between near
/// groups); also what a query may fetch past its figure, which the checks
/// allow.
pub const WINDOW: u64 = 16 << 20;

/// The read-ahead's steps, as a sequential read grows: past the last, it
/// takes [`WINDOW`] at a time.
const STEPS: [u64; 5] = [16 << 10, 64 << 10, 256 << 10, 1 << 20, 4 << 20];

/// The least a column chunk read alone fetches: two of the first step
/// (its dictionary and its data, each read apart), from the measured
/// whole-column steps (`class`, 4 KB a chunk: 33 to 35 KiB a row group).
pub const CHUNK_FLOOR: u64 = 32 << 10;

/// What a whole-column step fetches past its chunks, once a query: 3.5 to
/// 4.4 MiB measured on the 1 GB file and its ×3 alike.
pub const STEP_START: u64 = 4 << 20;

/// What a sequential read of `bytes` fetches: the read-ahead's steps
/// added up until they cover it. Saturating, as every sum here is: a
/// footer's numbers are its host's to claim.
pub fn ramp(bytes: u64) -> u64 {
    if bytes == 0 {
        return 0;
    }
    let mut fetched = 0;
    for step in STEPS {
        fetched += step;
        if fetched >= bytes {
            return fetched;
        }
    }
    fetched.saturating_add((bytes - fetched).div_ceil(WINDOW).saturating_mul(WINDOW))
}

/// What the open fetches of a footer of `length` bytes, as its last 8
/// bytes claim it (`crate::remote::footer_length`), before any figure of
/// the file's rows exists: the file's last block (at most the read-ahead's
/// first step), then the footer read through to the file's end, where the
/// read-ahead's steps stop. Measured on a 44.88 MB footer
/// (`perf/remote-cost.ts --files footer --only open`): 4,725 bytes, then
/// the footer and its 8 bytes; 44.97 MB in all with the probe's and the
/// first page's.
pub fn footer(length: u64) -> u64 {
    length.saturating_add(8).saturating_add(STEPS[0])
}

/// The footer of Parquet file `name`, a row a column chunk in file order:
/// its row group, the group's rows, its path, where it starts, and its
/// compressed bytes. Read by [`Layout::read`]; the footer is held by
/// DuckDB once the file's open, so this asks the host nothing.
pub fn layout_sql(name: &str) -> String {
    format!(
        "SELECT row_group_id AS g, row_group_num_rows AS n, path_in_schema AS path, \
         coalesce(nullif(dictionary_page_offset, 0), data_page_offset) AS start, \
         total_compressed_size AS bytes \
         FROM parquet_metadata({}) ORDER BY g, start",
        string_literal(name)
    )
}

/// A row of [`layout_sql`]'s answer.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Deserialize))]
pub struct ChunkRow {
    pub group: u64,
    pub rows: u64,
    pub path: String,
    pub at: u64,
    pub bytes: u64,
}

/// A column chunk: the top-level column it's of (by place in the file's
/// columns, none for a path that names none), where it starts, its bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Chunk {
    column: Option<usize>,
    at: u64,
    bytes: u64,
}

/// A row group: its first row, its rows, its chunks in file order.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Group {
    first: u64,
    rows: u64,
    chunks: Vec<Chunk>,
}

impl Group {
    fn start(&self) -> u64 {
        self.chunks.first().map_or(0, |chunk| chunk.at)
    }

    fn end(&self) -> u64 {
        self.chunks
            .iter()
            .map(|chunk| chunk.at.saturating_add(chunk.bytes))
            .max()
            .unwrap_or(0)
    }

    fn bytes(&self) -> u64 {
        sum(self.chunks.iter().map(|chunk| chunk.bytes))
    }
}

/// A footer's number as [`layout_sql`] answers it: none where it isn't a
/// whole number of zero or more.
fn claimed(value: Option<Value<'_>>) -> Option<u64> {
    match value {
        Some(Value::Int(n)) => u64::try_from(n).ok(),
        Some(Value::UInt(n)) => Some(n),
        _ => None,
    }
}

/// A [`ChunkRow`]'s rows where the footer can't say them: the layout's
/// rows are then [`Layout::unplaced`].
pub const UNKNOWN_ROWS: u64 = u64::MAX;

/// `numbers` added up, stopping at the largest.
fn sum(numbers: impl IntoIterator<Item = u64>) -> u64 {
    numbers.into_iter().fold(0, u64::saturating_add)
}

/// A Parquet file's row groups and their column chunks, as its footer
/// says ([`layout_sql`]), every chunk within the file's size.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Layout {
    groups: Vec<Group>,
    /// The file's top-level columns, as given.
    names: Vec<String>,
    /// Where its last chunk ends: no read fetches past it.
    end: u64,
    /// The file's size: what a chunk past it, or a row group the footer
    /// doesn't hold, costs.
    size: u64,
    /// A row group's rows the footer can't say: no row is placed, so a
    /// read by rows costs the file's size.
    unplaced: bool,
}

impl Layout {
    /// [`layout_sql`]'s answer for a file of `size` bytes, its chunks
    /// owned by the file's top-level columns `names` (a nested column's
    /// leaves by its name, as [`crate::export::owner`] reads a path).
    /// A number the footer can't say (negative, null, not a whole
    /// number) reads as where it leans high: a chunk's start or bytes past
    /// the file, so it costs the whole file ([`Layout::from_chunks`]); a
    /// group's rows [`UNKNOWN_ROWS`], so no row is placed and every read by
    /// rows costs the whole file ([`Layout::unplaced`]); a chunk with no path, owned by no column, read
    /// by every step ([`Layout::columns`]).
    pub fn read(result: &QueryResult, names: &[&str], size: u64) -> Result<Self, String> {
        let at = |name: &str| column(result, name);
        let (g, n, path, start, bytes) =
            (at("g")?, at("n")?, at("path")?, at("start")?, at("bytes")?);
        let number = |row: usize, at: usize| claimed(result.value(row, at));
        let chunks = (0..result.num_rows())
            .map(|row| ChunkRow {
                group: number(row, g).unwrap_or(0),
                rows: number(row, n).unwrap_or(UNKNOWN_ROWS),
                path: match result.value(row, path) {
                    Some(Value::Str(path)) => path.to_owned(),
                    _ => String::new(),
                },
                at: number(row, start).unwrap_or(u64::MAX),
                bytes: number(row, bytes).unwrap_or(u64::MAX),
            })
            .collect::<Vec<_>>();
        Ok(Self::from_chunks(&chunks, names, size))
    }

    /// [`layout_sql`]'s rows, read, for a file of `size` bytes: each
    /// chunk's row group, the group's rows, its path, where it starts, and
    /// its bytes. A chunk whose end passes the file's size is counted as
    /// the whole file: the footer is the host's word, and a read of it
    /// fetches no more than the file.
    pub fn from_chunks(chunks: &[ChunkRow], names: &[&str], size: u64) -> Self {
        let mut groups: Vec<(u64, Group)> = Vec::new();
        for row in chunks {
            let (at, bytes) = match row.at.checked_add(row.bytes) {
                Some(end) if end <= size => (row.at, row.bytes),
                _ => (0, size),
            };
            let chunk = Chunk {
                column: crate::export::owner(&row.path, names)
                    .and_then(|name| names.iter().position(|n| *n == name)),
                at,
                bytes,
            };
            match groups.last_mut() {
                Some((last, group)) if *last == row.group => group.chunks.push(chunk),
                _ => groups.push((
                    row.group,
                    Group {
                        first: 0,
                        rows: row.rows,
                        chunks: vec![chunk],
                    },
                )),
            }
        }
        Self::of(
            groups.into_iter().map(|(_, group)| group).collect(),
            names,
            size,
        )
    }

    fn of(mut groups: Vec<Group>, names: &[&str], size: u64) -> Self {
        let unplaced = groups.iter().any(|group| group.rows == UNKNOWN_ROWS);
        let mut first = 0;
        for group in &mut groups {
            group.first = first;
            first = first.saturating_add(group.rows);
            group.chunks.sort_by_key(|chunk| chunk.at);
        }
        let end = groups.iter().map(Group::end).max().unwrap_or(0);
        Self {
            groups,
            names: names.iter().map(|name| (*name).to_owned()).collect(),
            end,
            size: size.max(end),
            unplaced,
        }
    }

    /// What a run from `start` to `end` fetches: its [`ramp`], at least
    /// `floor`, and never past the file's last chunk (a step rounds up to
    /// a window the file may not have).
    fn run(&self, start: u64, end: u64, floor: u64) -> u64 {
        let bytes = end.saturating_sub(start);
        ramp(bytes)
            .max(floor)
            .min(self.end.saturating_sub(start))
            .max(bytes)
    }

    /// Whether a row group's rows are ones the footer can't say: then no
    /// row is placed in a group, and a read by rows costs the file.
    pub fn unplaced(&self) -> bool {
        self.unplaced
    }

    /// Its row groups.
    pub fn row_groups(&self) -> usize {
        self.groups.len()
    }

    /// Each row group's first row, in order.
    pub fn firsts(&self) -> Vec<u64> {
        self.groups.iter().map(|group| group.first).collect()
    }

    /// The rows of every row group but the last, where they are all the
    /// same and the last holds no more: a row's group is its number
    /// divided by them.
    pub fn uniform_rows(&self) -> Option<u64> {
        let (last, rest) = self.groups.split_last()?;
        let rows = rest.first().map_or(last.rows, |group| group.rows);
        (rows > 0 && rest.iter().all(|group| group.rows == rows) && last.rows <= rows)
            .then_some(rows)
    }

    /// What a step that reads `columns` (top-level names; each once,
    /// whatever its order) of every row fetches: the runs of their chunks
    /// that lie side by side (within a row group, or across one's end),
    /// each [`ramp`]ed and at least [`CHUNK_FLOOR`], and [`STEP_START`]
    /// once. A name the file
    /// doesn't have reads nothing; none at all, nothing.
    pub fn columns(&self, columns: &[&str]) -> u64 {
        self.columns_of(columns, None)
    }

    /// What a step that reads `columns` of the rows in row groups `groups`
    /// (by place, ascending) fetches, as [`Layout::columns`] reckons a
    /// step over every row: the chunks of those groups alone. A group the
    /// footer doesn't hold costs the file's size, as it does a page
    /// ([`Layout::groups`]).
    pub fn columns_in(&self, columns: &[&str], groups: &[usize]) -> u64 {
        if groups.iter().any(|&at| at >= self.groups.len()) {
            return self.size;
        }
        self.columns_of(columns, Some(groups))
    }

    fn columns_of(&self, columns: &[&str], groups: Option<&[usize]>) -> u64 {
        let wanted: Vec<usize> = columns
            .iter()
            .filter_map(|name| self.names.iter().position(|n| n == name))
            .collect();
        if wanted.is_empty() {
            return 0;
        }
        // In file order: a run goes on across a row group's end where the
        // next chunk read starts where it stopped (every column read: the
        // whole file, one sequential read).
        let mut fetched = STEP_START;
        let mut run: Option<(u64, u64)> = None;
        let read_groups = self
            .groups
            .iter()
            .enumerate()
            .filter(|(at, _)| groups.is_none_or(|groups| groups.contains(at)))
            .map(|(_, group)| group);
        for chunk in read_groups.flat_map(|group| &group.chunks) {
            // A chunk owned by no column (a path the footer didn't give)
            // could be any column's: every step reads it.
            let read = chunk.column.is_none_or(|column| wanted.contains(&column));
            match (&mut run, read) {
                (Some((_, end)), true) if *end == chunk.at => {
                    *end = chunk.at.saturating_add(chunk.bytes)
                }
                (_, true) => {
                    if let Some((start, end)) = run {
                        fetched = fetched.saturating_add(self.run(start, end, CHUNK_FLOOR));
                    }
                    run = Some((chunk.at, chunk.at.saturating_add(chunk.bytes)));
                }
                (_, false) => {
                    if let Some((start, end)) = run.take() {
                        fetched = fetched.saturating_add(self.run(start, end, CHUNK_FLOOR));
                    }
                }
            }
        }
        if let Some((start, end)) = run {
            fetched = fetched.saturating_add(self.run(start, end, CHUNK_FLOOR));
        }
        fetched
    }

    /// The row groups holding rows `rows` (ascending), each once, in
    /// order.
    pub fn groups_of(&self, rows: &[u64]) -> Vec<usize> {
        let mut held: Vec<usize> = Vec::new();
        let mut at = 0;
        for &row in rows {
            while at < self.groups.len()
                && self.groups[at].first.saturating_add(self.groups[at].rows) <= row
            {
                at += 1;
            }
            if at == self.groups.len() {
                break;
            }
            if held.last() != Some(&at) {
                held.push(at);
            }
        }
        held
    }

    /// What a read of rows `rows` (ascending, every column) fetches: the
    /// row groups that hold them ([`Layout::groups`]); a row past the
    /// footer's groups, the file's size.
    pub fn rows(&self, rows: &[u64]) -> u64 {
        if self.unplaced && !rows.is_empty() || rows.iter().any(|&row| row >= self.row_count()) {
            return self.size;
        }
        self.groups(&self.groups_of(rows))
    }

    /// The rows the footer's row groups hold.
    fn row_count(&self) -> u64 {
        self.groups
            .last()
            .map_or(0, |group| group.first.saturating_add(group.rows))
    }

    /// What a read of every column of row groups `groups` (ascending, by
    /// place) fetches: groups whose gap is under [`WINDOW`] read as one run
    /// with the gap, each run [`ramp`]ed. A group the footer doesn't hold
    /// (a count's answer past its groups) costs the file's size: a figure
    /// that can't be known leans high.
    pub fn groups(&self, groups: &[usize]) -> u64 {
        if groups.iter().any(|&at| at >= self.groups.len()) {
            return self.size;
        }
        let mut fetched = 0;
        let mut run: Option<(u64, u64)> = None;
        for group in groups.iter().filter_map(|&at| self.groups.get(at)) {
            let (start, end) = (group.start(), group.end());
            match &mut run {
                Some((_, last)) if start.saturating_sub(*last) < WINDOW => *last = end.max(*last),
                _ => {
                    if let Some((first, last)) = run {
                        fetched = sum([fetched, self.run(first, last, 0)]);
                    }
                    run = Some((start, end));
                }
            }
        }
        if let Some((first, last)) = run {
            fetched = sum([fetched, self.run(first, last, 0)]);
        }
        fetched
    }

    /// Row groups `groups` (ascending, by place) and every group between
    /// two of them whose gap is under [`WINDOW`]: what a read by rows
    /// fetches across ([`Layout::groups`] reads such a gap as one run).
    /// A group the footer doesn't hold is kept, as given.
    pub fn bridged(&self, groups: &[usize]) -> Vec<usize> {
        let mut read: Vec<usize> = Vec::new();
        for &at in groups {
            if let Some(&last) = read.last()
                && let (Some(before), Some(group)) = (self.groups.get(last), self.groups.get(at))
                && group.start().saturating_sub(before.end()) < WINDOW
            {
                read.extend(last + 1..at);
            }
            read.push(at);
        }
        read
    }

    /// What a read of rows `rows` (a range, every column) fetches: every
    /// row group between its first row's and its last's, as one run; rows
    /// past the footer's groups, the file's size.
    pub fn range(&self, rows: std::ops::Range<u64>) -> u64 {
        match self.range_groups(rows) {
            Some(groups) => self.groups(&groups),
            // Rows the footer's groups don't hold: the whole file, as a
            // group it doesn't hold costs.
            None => self.size,
        }
    }

    /// The row groups a read of rows `rows` (a range) reads: every one
    /// between its first row's and its last's. None where the footer can't
    /// place them (a group's rows it can't say, or rows past its groups):
    /// such a read costs the file.
    pub fn range_groups(&self, rows: std::ops::Range<u64>) -> Option<Vec<usize>> {
        if rows.is_empty() {
            return Some(Vec::new());
        }
        if self.unplaced || rows.end > self.row_count() {
            return None;
        }
        let ends = self.groups_of(&[rows.start, rows.end - 1]);
        Some(match (ends.first(), ends.last()) {
            (Some(&first), Some(&last)) => (first..=last).collect(),
            _ => Vec::new(),
        })
    }

    /// The footer's own compressed bytes of `columns`, every row group,
    /// as [`crate::export::Footer`] reads them: what an export of the
    /// file's rows writes, never what a read fetches.
    pub fn compressed(&self, columns: &[&str]) -> u64 {
        sum(self
            .groups
            .iter()
            .flat_map(|group| &group.chunks)
            .filter(|chunk| {
                chunk
                    .column
                    .is_some_and(|column| columns.contains(&self.names[column].as_str()))
            })
            .map(|chunk| chunk.bytes))
    }

    /// Every row group's bytes, in order: a check's.
    pub fn group_bytes(&self) -> Vec<u64> {
        self.groups.iter().map(Group::bytes).collect()
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
pub mod check;
