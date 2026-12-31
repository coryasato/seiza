//! What DuckDB holds, as the views list and the Engine tab show it (Review 1,
//! 10, and 12 on the design canvas; `docs/DECISIONS.md`, "Scope",
//! 2026-11-29): the memory counted against the peak's line, what was built for
//! each view (a filter's index, a sort's copy, a grouping's groups) and its
//! size, and the rest. Every word of it is written here.
//!
//! **A view's size is measured, not read.** DuckDB gives no size per table,
//! so a table's size is what DuckDB's in-memory tables gained over its
//! build, read in its turn ([`Sizes`]): builds take turns in one queue
//! (`crate::task`), and DuckDB is read as each starts (its admission,
//! `crate::peak`) and once nothing builds, so between two readings one
//! table at most is new. The gain is the tables' own figure
//! (`duckdb_memory()`'s `IN_MEMORY_TABLE`), not the whole counted memory,
//! which carries a query's buffers for a while after it ends. What DuckDB
//! has spilled of a table counts as held, wherever it lies: a block is never
//! in both counts, and a build canceled gives its spill back
//! (`docs/research/tycho-memory.md`). Measured in
//! DuckDB-Wasm, an index of 42 million rows gained 12.8 MiB both times it
//! was built and a sort's copy of 4.7 million rows 150.3 MiB both times,
//! each back to where it was once dropped (`perf/sizes.ts`). A reading is
//! never sent while something builds but the running build's own, every
//! half second, for what it has taken so far: a query sent during a build
//! waits for one of its slices.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::dataset::format_count;
use crate::views::{Kind, ViewId};

/// What DuckDB holds, in bytes (one row, `bytes`), as Tycho counts it: all of
/// it but the file's bytes DuckDB keeps, which it lets go when it needs the
/// room, and what it has spilled to the tab's memory beside it
/// ([`crate::engine::SPILL_SQL`]), which the engine's own count
/// (`seiza_duckdb::sql::MEMORY_SQL`) leaves out. A load asks it after each
/// chunk; the checks in `perf/` read it from here.
pub const HELD_SQL: &str = "SELECT coalesce(sum(memory_usage_bytes + temporary_storage_bytes), 0)::BIGINT AS bytes FROM duckdb_memory() WHERE tag <> 'EXTERNAL_FILE_CACHE'";

/// The reading's query: what's held, as [`HELD_SQL`] counts it, the in-memory
/// tables among it, the file's bytes DuckDB keeps, which aren't, and what of
/// it all is spilled.
pub const READ_SQL: &str = "SELECT \
     coalesce(sum(memory_usage_bytes + temporary_storage_bytes) FILTER (WHERE tag <> 'EXTERNAL_FILE_CACHE'), 0)::BIGINT AS counted, \
     coalesce(sum(memory_usage_bytes + temporary_storage_bytes) FILTER (WHERE tag = 'IN_MEMORY_TABLE'), 0)::BIGINT AS tables, \
     coalesce(sum(memory_usage_bytes) FILTER (WHERE tag = 'EXTERNAL_FILE_CACHE'), 0)::BIGINT AS cache, \
     coalesce(sum(temporary_storage_bytes), 0)::BIGINT AS spilled \
     FROM duckdb_memory()";

pub const MIB: u64 = 1 << 20;

/// One reading of DuckDB's memory, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Reading {
    /// What DuckDB holds, spilled or not.
    pub counted: u64,
    /// The in-memory tables among it, spilled or not.
    pub tables: u64,
    /// The file's bytes DuckDB keeps to read faster: not counted.
    pub cache: u64,
    /// What of what's counted is spilled to the tab's memory.
    pub spilled: u64,
}

impl Reading {
    /// What its answer's four figures, in [`READ_SQL`]'s order, say; none
    /// where one is missing.
    pub fn of(figure: impl Fn(usize) -> Option<u64>) -> Option<Self> {
        Some(Self {
            counted: figure(0)?,
            tables: figure(1)?,
            cache: figure(2)?,
            spilled: figure(3)?,
        })
    }

    /// What queries under way hold: what's counted but the tables. A table's
    /// own spill is in both, so a kept table that is spilled whole reads as
    /// no query's.
    pub fn under_way(&self) -> u64 {
        self.counted.saturating_sub(self.tables)
    }
}

/// What one view has built in DuckDB, by its tables' names: a name is
/// never used twice, so an index or a copy replaced reads as a change.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Stamp {
    pub index: Option<String>,
    pub copy: Option<String>,
    /// A grouping's table (a duplicate of its view reads the same one).
    pub groups: Option<String>,
    /// A parked view's filter's index, built and not given to its table
    /// until it's shown: in DuckDB already, so measured as it's built.
    pub finished: Option<String>,
}

impl Stamp {
    pub fn is_empty(&self) -> bool {
        self.index.is_none()
            && self.copy.is_none()
            && self.groups.is_none()
            && self.finished.is_none()
    }

    /// Its tables' names.
    fn tables(&self) -> impl Iterator<Item = &str> {
        [&self.index, &self.copy, &self.groups, &self.finished]
            .into_iter()
            .filter_map(|name| name.as_deref())
    }
}

/// Each view's size, from each of its tables' gain over its build.
#[derive(Debug, Clone, Default)]
pub struct Sizes {
    /// What each view had built at the last reading.
    seen: BTreeMap<ViewId, Stamp>,
    /// The in-memory tables' bytes, and the tables named, at the last
    /// reading.
    last: Option<(u64, BTreeSet<String>)>,
    /// Each table's bytes; none where it can't be told apart (two new
    /// between readings, or one beside a table dropped unmeasured).
    tables: BTreeMap<String, Option<u64>>,
}

impl Sizes {
    /// Whether what's built differs from the last reading's.
    pub fn changed(&self, now: &BTreeMap<ViewId, Stamp>) -> bool {
        self.seen != *now
    }

    /// A reading of `bytes` in DuckDB's tables with `now` built. The one
    /// table new since the last reading gained what the tables gained, and
    /// what each table dropped meanwhile gave back; with two new, or a
    /// table dropped whose size isn't known, the new ones have none. A
    /// grouping's table is counted once, for the first view reading it.
    pub fn read(&mut self, now: BTreeMap<ViewId, Stamp>, bytes: u64) {
        let names: BTreeSet<String> = now
            .values()
            .flat_map(Stamp::tables)
            .map(str::to_owned)
            .collect();
        if let Some((before, was)) = &self.last {
            let new: Vec<&String> = names.difference(was).collect();
            let given_back: Option<u64> = was
                .difference(&names)
                .map(|gone| self.tables.get(gone).copied().flatten())
                .sum();
            match (new.as_slice(), given_back) {
                ([one], Some(given_back)) => {
                    let gain = bytes as i128 - *before as i128 + given_back as i128;
                    self.tables.insert((*one).clone(), Some(gain.max(0) as u64));
                }
                (new, _) => {
                    for name in new {
                        self.tables.insert((*name).clone(), None);
                    }
                }
            }
        } else {
            // The first reading: whatever is there was built unseen.
            for name in &names {
                self.tables.insert(name.clone(), None);
            }
        }
        self.tables.retain(|name, _| names.contains(name));
        self.seen = now;
        self.last = Some((bytes, names));
    }

    /// View `id`'s bytes, where it built something and they're known.
    pub fn of(&self, id: ViewId) -> Option<u64> {
        let stamp = self.seen.get(&id)?;
        if stamp.is_empty() {
            return None;
        }
        stamp
            .tables()
            .map(|name| self.tables.get(name).copied().flatten())
            .sum()
    }

    /// Forgets everything: the file closed.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// A size as the list and the tab say it: "948 MiB", "under 1 MiB".
pub fn size_text(bytes: u64) -> String {
    if bytes < MIB {
        "under 1 MiB".to_owned()
    } else {
        format!("{} MiB", format_count((bytes + MIB / 2) / MIB))
    }
}

/// What one view has built, for [`facts`]: every open view has one, as
/// the views list has them, whether it holds anything or not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuiltView {
    pub id: ViewId,
    pub name: String,
    pub kind: Kind,
    pub index: bool,
    pub copy: bool,
    pub groups: bool,
    /// Its sort's copy is being built (or waits its turn to be).
    pub sorting: bool,
    /// Its filter's index is being built ("Show all rows"' task's too).
    pub filtering: bool,
    /// A task is making its groups (a grouping, `duplicates`).
    pub grouping: bool,
    /// Its table's rows, where they're counted.
    pub rows: Option<u64>,
    pub size: Option<u64>,
    /// What DuckDB's memory has grown by since its build started, while
    /// the running build is its.
    pub so_far: Option<u64>,
    /// What it reads that another view holds, or holds that others read.
    pub shares: Shares,
}

/// A table views share (a sort's copy, a grouping's groups), said once: on
/// the first view in the list reading it, with the others that read it,
/// and on each of those, whose it is (`docs/DECISIONS.md`, "Scope",
/// 2026-11-30, "Shared copies").
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Shares {
    /// The other views reading its sort's copy.
    pub copy_with: Vec<String>,
    /// The other views reading its groups.
    pub groups_with: Vec<String>,
    /// The view holding the sort's copy it reads.
    pub copy_of: Option<String>,
    /// The view holding the groups it reads.
    pub groups_of: Option<String>,
}

/// Names as a sentence lists them: "a", "a and b", "a, b, and c".
fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [one, two] => format!("{one} and {two}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    }
}

/// The Engine tab and the list's foot, as the page draws them
/// (`web/src/frame/state.ts`, `Holds`).
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct HoldsFacts {
    pub memory: Option<MemoryFacts>,
    pub built: Vec<BuiltFacts>,
    pub built_total: Option<String>,
    pub rows: Vec<RowFacts>,
    pub freeing: &'static str,
    /// What starting DuckDB again does, after `freeing`, with a file open.
    pub freeing_restart: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MemoryFacts {
    /// "1,204".
    pub used: String,
    /// "of 2,918 MiB": the peak's line.
    pub of: String,
    /// "1,204 of 2,918 MiB".
    pub text: String,
    /// Its share of the line, 0 to 1.
    pub share: f32,
    /// At the line or past it: nothing more is built.
    pub full: bool,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BuiltFacts {
    pub id: ViewId,
    pub name: String,
    pub kind: Kind,
    /// A pivot's: the pivot's icon, as the views list draws it.
    pub pivot: bool,
    /// "a filter's index, a sort's copy · 212,340 rows".
    pub what: String,
    pub size: Option<String>,
    /// All rows: no Close, its line says how to free it.
    pub fixed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RowFacts {
    pub label: &'static str,
    pub value: String,
    pub note: Option<&'static str>,
}

/// "Freeing memory"'s words. Starting DuckDB again comes with "When DuckDB
/// runs out".
pub const FREEING: &str =
    "Close a view, or clear its sort or filter, and what it built is freed at once.";

impl BuiltView {
    /// Whether DuckDB holds a table for it.
    fn holds(&self) -> bool {
        self.index || self.copy || self.groups
    }
}

/// What one view built, in words: its tables, its rows, and for All rows
/// (which has no Close) how to free them; "Nothing built" where it holds
/// nothing.
fn what(view: &BuiltView) -> String {
    let shares = &view.shares;
    // A shared table, on the view it's said on: the others reading it.
    let with = |item: &str, others: &[String]| {
        if others.is_empty() {
            item.to_owned()
        } else {
            format!("{item} read by {} too", listed(others))
        }
    };
    let mut built = Vec::new();
    if view.filtering {
        built.push("a filter's index, building…".to_owned());
    } else if view.index {
        built.push("a filter's index".to_owned());
    }
    if view.sorting {
        built.push(format!(
            "{}, building…",
            with("a sort's copy", &shares.copy_with)
        ));
    } else if view.copy {
        built.push(with("a sort's copy", &shares.copy_with));
    }
    if view.grouping {
        built.push(format!(
            "{}, building…",
            with("its groups", &shares.groups_with)
        ));
    } else if view.groups {
        built.push(with("its groups", &shares.groups_with));
    }
    // What another view holds for it, said apart from its own.
    let reads = [
        shares
            .groups_of
            .as_ref()
            .map(|of| format!("reads the groups of {of}")),
        shares
            .copy_of
            .as_ref()
            .map(|of| format!("reads the sort's copy of {of}")),
    ];
    let reads = reads.into_iter().flatten();
    if built.is_empty() && shares.groups_of.is_none() && shares.copy_of.is_none() {
        return "Nothing built".to_owned();
    }
    let mut parts: Vec<String> = (!built.is_empty())
        .then(|| built.join(", "))
        .into_iter()
        .chain(reads)
        .collect();
    if let Some(so_far) = view.so_far {
        parts.push(format!("{} so far", size_text(so_far)));
    }
    if !view.holds() {
        return parts.join(" · ");
    }
    if let Some(rows) = view.rows {
        parts.push(format!(
            "{} row{}",
            format_count(rows),
            if rows == 1 { "" } else { "s" }
        ));
    }
    if view.id == crate::views::ALL_ROWS {
        // A copy another view reads too isn't freed by clearing this sort.
        let copy = view.copy && view.shares.copy_with.is_empty();
        let free = match (view.index, copy) {
            (true, true) => Some("clear its sort and filters to free them"),
            (true, false) => Some("clear its filters to free it"),
            (false, true) => Some("clear the sort to free it"),
            (false, false) => None,
        };
        parts.extend(free.map(str::to_owned));
    }
    parts.join(" · ")
}

/// A file whose rows are DuckDB's own tables, copied in: it has no index
/// to read by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copied {
    Csv,
    Lines,
    Sheet,
}

/// What the meter says of `held`, what a build is admitted beside
/// (`crate::peak::held`), under `line`.
fn meter(held: u64, line: u64) -> MemoryFacts {
    let used = format_count((held + MIB / 2) / MIB);
    let of = format!("of {} MiB", format_count(line / MIB));
    MemoryFacts {
        text: format!("{used} {of}"),
        used,
        of,
        share: (held as f64 / line.max(1) as f64).clamp(0.0, 1.0) as f32,
        full: held >= line,
        note: METER_NOTE.into(),
    }
}

/// What the line means, under the Engine tab's meter.
const METER_NOTE: &str = "A filter, sort, or grouping starts only if it fits in what's left while it builds. Closing a view frees what it holds.";

/// The whole of it, counted against `line` (`crate::peak::line`). `reading`
/// none until DuckDB is first read; `remote` once its worker has registered a
/// file from a URL, whose read-ahead admission counts; `copied`
/// for a file whose rows are DuckDB's own tables; `loaded` the shown
/// table's loaded rows and their bytes.
pub fn facts(
    reading: Option<Reading>,
    line: u64,
    remote: bool,
    built: &[BuiltView],
    copied: Option<Copied>,
    loaded: Option<(u64, u64)>,
) -> HoldsFacts {
    let memory = reading.map(|reading| meter(crate::peak::held(reading.counted, remote), line));
    let measured: u64 = built
        .iter()
        .filter(|view| view.holds())
        .filter_map(|view| view.size)
        .sum();
    let holding = built.iter().filter(|view| view.holds());
    let all_measured = holding.clone().all(|view| view.size.is_some());
    let any = holding.count() > 0;
    let mut rows = Vec::new();
    if let Some(reading) = reading {
        // The tables no view's size accounts for: a CSV's or a JSON Lines
        // file's own rows, or what was built where a reading couldn't tell
        // views apart.
        let rest = reading.tables.saturating_sub(measured);
        if let Some(copied) = copied {
            let (label, note) = match copied {
                Copied::Csv => (
                    "The file's rows, as DuckDB keeps a CSV",
                    "A CSV has no index to read by, so its rows are copied in.",
                ),
                Copied::Lines => (
                    "The file's rows, as DuckDB keeps JSONL",
                    "A JSONL file has no index to read by, so its rows are copied in.",
                ),
                Copied::Sheet => (
                    "The sheet's rows, as DuckDB keeps XLSX",
                    "A workbook is one compressed file, so its sheet's rows are copied in.",
                ),
            };
            rows.push(RowFacts {
                label,
                value: size_text(rest),
                note: Some(note),
            });
        } else if rest >= MIB && !all_measured {
            rows.push(RowFacts {
                label: "Built, not yet measured",
                value: size_text(rest),
                note: None,
            });
        }
        rows.push(RowFacts {
            label: "Queries under way",
            value: size_text(reading.under_way()),
            note: None,
        });
        if remote {
            rows.push(RowFacts {
                label: "Read ahead of a file from a URL",
                value: size_text(crate::peak::READ_AHEAD),
                note: Some("The most DuckDB keeps of it until it restarts, counted whole."),
            });
        }
    }
    if let Some((loaded_rows, bytes)) = loaded {
        rows.push(RowFacts {
            label: "The shown table's loaded rows",
            value: format!(
                "{} row{} · {}",
                format_count(loaded_rows),
                if loaded_rows == 1 { "" } else { "s" },
                size_text(bytes)
            ),
            note: Some("Not DuckDB's: what this tab has read to draw, at the last reading."),
        });
    }
    if let Some(reading) = reading {
        rows.push(RowFacts {
            label: "The file's bytes, kept to read faster",
            value: size_text(reading.cache),
            note: Some("Not counted: DuckDB lets them go when it needs the room."),
        });
    }
    HoldsFacts {
        memory,
        built_total: (any && all_measured).then(|| size_text(measured)),
        built: built
            .iter()
            .map(|view| BuiltFacts {
                id: view.id,
                name: view.name.clone(),
                kind: view.kind,
                pivot: false,
                what: what(view),
                size: view.size.filter(|_| view.holds()).map(size_text),
                fixed: view.id == crate::views::ALL_ROWS,
            })
            .collect(),
        rows,
        freeing: FREEING,
        freeing_restart: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: u64 = crate::peak::PEAK_LINE;

    fn stamp(index: Option<&str>, copy: Option<&str>) -> Stamp {
        Stamp {
            index: index.map(str::to_owned),
            copy: copy.map(str::to_owned),
            groups: None,
            finished: None,
        }
    }

    fn built(list: &[(ViewId, Stamp)]) -> BTreeMap<ViewId, Stamp> {
        list.iter().cloned().collect()
    }

    #[test]
    fn a_size_is_the_tables_gain_over_its_build() {
        let mut sizes = Sizes::default();
        let none = built(&[(0, Stamp::default())]);
        assert!(sizes.changed(&none));
        sizes.read(none.clone(), 0);
        assert!(!sizes.changed(&none));
        assert_eq!(sizes.of(0), None);
        // An index built.
        let index = built(&[(0, stamp(Some("v0"), None))]);
        assert!(sizes.changed(&index));
        sizes.read(index, 13 * MIB);
        assert_eq!(sizes.of(0), Some(13 * MIB));
        // A sort's copy on top of it.
        sizes.read(built(&[(0, stamp(Some("v0"), Some("v1")))]), 163 * MIB);
        assert_eq!(sizes.of(0), Some(163 * MIB));
        // The index replaced by a smaller one: the old one's bytes given
        // back, the new one's its own.
        sizes.read(built(&[(0, stamp(Some("v2"), Some("v1")))]), 158 * MIB);
        assert_eq!(sizes.of(0), Some(158 * MIB));
        // Everything cleared: it holds nothing.
        sizes.read(built(&[(0, Stamp::default())]), 0);
        assert_eq!(sizes.of(0), None);
    }

    #[test]
    fn a_second_views_gain_is_its_own() {
        let mut sizes = Sizes::default();
        sizes.read(built(&[(0, Stamp::default())]), 0);
        sizes.read(built(&[(0, stamp(Some("a"), None))]), 100 * MIB);
        sizes.read(
            built(&[(0, stamp(Some("a"), None)), (1, stamp(Some("b"), None))]),
            130 * MIB,
        );
        assert_eq!(sizes.of(0), Some(100 * MIB));
        assert_eq!(sizes.of(1), Some(30 * MIB));
        // The second closed: the first keeps its size.
        sizes.read(built(&[(0, stamp(Some("a"), None))]), 100 * MIB);
        assert_eq!(sizes.of(0), Some(100 * MIB));
        assert_eq!(sizes.of(1), None);
    }

    #[test]
    fn a_build_beside_a_close_is_measured_still() {
        // The owner's steps: view 1 re-sorted while view 2 closes, each
        // build in its turn. Every copy has a size, however many views
        // change between readings.
        let mut sizes = Sizes::default();
        sizes.read(built(&[(0, Stamp::default())]), 0);
        sizes.read(built(&[(0, stamp(None, Some("a")))]), 150 * MIB);
        sizes.read(
            built(&[(0, stamp(None, Some("a"))), (2, stamp(None, Some("b")))]),
            301 * MIB,
        );
        sizes.read(
            built(&[
                (0, stamp(None, Some("a"))),
                (1, stamp(None, Some("c"))),
                (2, stamp(None, Some("b"))),
            ]),
            450 * MIB,
        );
        // View 2 closed and view 1 re-sorted, its old copy dropped, before
        // the next reading: the new copy is what's left.
        sizes.read(
            built(&[(0, stamp(None, Some("a"))), (1, stamp(None, Some("d")))]),
            305 * MIB,
        );
        assert_eq!(sizes.of(0), Some(150 * MIB));
        assert_eq!(sizes.of(1), Some(155 * MIB));
    }

    #[test]
    fn two_tables_new_in_one_reading_have_no_size() {
        let mut sizes = Sizes::default();
        sizes.read(built(&[(0, Stamp::default())]), 0);
        sizes.read(
            built(&[(0, stamp(Some("a"), None)), (1, stamp(Some("b"), None))]),
            50 * MIB,
        );
        assert_eq!(sizes.of(0), None);
        assert_eq!(sizes.of(1), None);
        // A copy built alone later is measured, but its view, holding an
        // index of no known size, has none.
        sizes.read(
            built(&[
                (0, stamp(Some("a"), Some("c"))),
                (1, stamp(Some("b"), None)),
            ]),
            90 * MIB,
        );
        assert_eq!(sizes.of(0), None);
        // Cleared, then built alone: the cleared tables' bytes aren't
        // known, so the next build beside them isn't; one after that is.
        sizes.read(
            built(&[(0, stamp(Some("d"), None)), (1, stamp(Some("b"), None))]),
            45 * MIB,
        );
        assert_eq!(sizes.of(0), None);
        sizes.read(
            built(&[
                (0, stamp(Some("d"), Some("e"))),
                (1, stamp(Some("b"), None)),
            ]),
            60 * MIB,
        );
        assert_eq!(
            (sizes.tables.get("e").copied().flatten(), sizes.of(0)),
            (Some(15 * MIB), None)
        );
    }

    #[test]
    fn a_parked_views_index_is_measured_as_its_built() {
        // View 1's index finishes while it's parked: named from then, so
        // its gain is its own, and shown, it keeps it.
        let mut sizes = Sizes::default();
        sizes.read(built(&[(0, Stamp::default()), (1, Stamp::default())]), 0);
        let finished = Stamp {
            finished: Some("i".into()),
            ..Stamp::default()
        };
        sizes.read(built(&[(0, Stamp::default()), (1, finished)]), 12 * MIB);
        assert_eq!(sizes.of(1), Some(12 * MIB));
        // A sort's copy in view 0 meanwhile, then view 1 shown.
        sizes.read(
            built(&[(0, stamp(None, Some("c"))), (1, stamp(Some("i"), None))]),
            162 * MIB,
        );
        assert_eq!(sizes.of(0), Some(150 * MIB));
        assert_eq!(sizes.of(1), Some(12 * MIB));
    }

    #[test]
    fn whats_there_at_the_first_reading_has_no_size() {
        let mut sizes = Sizes::default();
        sizes.read(built(&[(0, stamp(Some("a"), None))]), 30 * MIB);
        assert_eq!(sizes.of(0), None);
    }

    /// Both count a block wherever it lies, by one sum: the load's, the
    /// checks', and an admission's figures are one.
    #[test]
    fn what_is_held_counts_what_is_spilled() {
        const BLOCKS: &str = "sum(memory_usage_bytes + temporary_storage_bytes)";
        assert!(HELD_SQL.contains(BLOCKS) && HELD_SQL.ends_with("tag <> 'EXTERNAL_FILE_CACHE'"));
        for (filter, name) in [
            ("<> 'EXTERNAL_FILE_CACHE'", "counted"),
            ("= 'IN_MEMORY_TABLE'", "tables"),
        ] {
            let column =
                format!("coalesce({BLOCKS} FILTER (WHERE tag {filter}), 0)::BIGINT AS {name}");
            assert!(READ_SQL.contains(&column), "{name}");
        }
        assert!(READ_SQL.contains("coalesce(sum(temporary_storage_bytes), 0)::BIGINT AS spilled"));
        // In the order they're read.
        assert_eq!(
            Reading::of(|at| Some([4, 3, 2, 1][at])),
            Some(Reading {
                counted: 4,
                tables: 3,
                cache: 2,
                spilled: 1,
            })
        );
        assert_eq!(Reading::of(|at| (at < 3).then_some(0)), None);
    }

    /// Measured: 12 kept tables, a sort canceled, every one of them in the
    /// spill. No query runs, and each table is as large as it was.
    #[test]
    fn kept_tables_spilled_whole_are_no_query_under_way() {
        let spilled = Reading {
            counted: 809 * MIB,
            tables: 809 * MIB,
            cache: 0,
            spilled: 809 * MIB,
        };
        assert_eq!(spilled.under_way(), 0);
        let sorting = Reading {
            counted: 1460 * MIB,
            spilled: 1055 * MIB,
            ..spilled
        };
        assert_eq!(sorting.under_way(), 651 * MIB);
    }

    /// A file from a URL: its read-ahead is in the meter, as admission has
    /// it, and in a row that says what it is.
    #[test]
    fn the_meter_counts_what_admission_does() {
        let reading = Reading {
            counted: 1204 * MIB,
            tables: 1180 * MIB,
            cache: 0,
            spilled: 0,
        };
        let facts = facts(Some(reading), LINE, true, &[], None, None);
        let memory = facts.memory.unwrap();
        assert_eq!(memory.text, "1,364 of 2,918 MiB");
        assert!(facts.rows.iter().any(|row| {
            (row.label, row.value.as_str()) == ("Read ahead of a file from a URL", "160 MiB")
        }));
        // Full at the line, and a MiB under it not.
        assert!(meter(LINE, LINE).full);
        let under = meter(LINE - MIB, LINE);
        assert!(!under.full && under.share < 1.0);
        // To the nearest MiB.
        assert_eq!(meter(1203 * MIB + MIB / 2, LINE).used, "1,204");
        assert_eq!(meter(1203 * MIB + MIB / 2 - 1, LINE).used, "1,203");
    }

    #[test]
    fn sizes_in_words() {
        assert_eq!(size_text(0), "under 1 MiB");
        assert_eq!(size_text(MIB - 1), "under 1 MiB");
        assert_eq!(size_text(MIB), "1 MiB");
        assert_eq!(size_text(948 * MIB + 3), "948 MiB");
        assert_eq!(size_text(1204 * MIB), "1,204 MiB");
    }

    #[test]
    fn the_tab_in_words() {
        let views = [
            BuiltView {
                id: 0,
                name: "All rows".into(),
                kind: Kind::Rows,
                index: false,
                copy: true,
                groups: false,
                sorting: false,
                filtering: false,
                grouping: false,
                rows: Some(1_204_566),
                size: Some(948 * MIB),
                so_far: None,
                shares: Shares::default(),
            },
            BuiltView {
                id: 3,
                name: "long replies".into(),
                kind: Kind::Rows,
                index: true,
                copy: true,
                groups: false,
                sorting: false,
                filtering: false,
                grouping: false,
                rows: Some(212_340),
                size: Some(231 * MIB),
                so_far: None,
                shares: Shares::default(),
            },
            BuiltView {
                id: 4,
                name: "by model".into(),
                kind: Kind::Group,
                index: false,
                copy: false,
                groups: true,
                sorting: false,
                filtering: false,
                grouping: false,
                rows: Some(14),
                size: Some(1000),
                so_far: None,
                shares: Shares::default(),
            },
        ];
        let reading = Reading {
            counted: 1204 * MIB,
            tables: 1180 * MIB,
            cache: 160 * MIB,
            spilled: 0,
        };
        let facts = facts(
            Some(reading),
            LINE,
            false,
            &views,
            None,
            Some((3072, 5 * MIB)),
        );
        let memory = facts.memory.unwrap();
        assert_eq!(memory.text, "1,204 of 2,918 MiB");
        assert!(!memory.full);
        assert!((memory.share - 0.413).abs() < 0.001);
        assert_eq!(
            memory.note,
            "A filter, sort, or grouping starts only if it fits in what's left while it builds. Closing a view frees what it holds."
        );
        assert_eq!(facts.built_total.as_deref(), Some("1,179 MiB"));
        assert_eq!(
            facts.built[0].what,
            "a sort's copy · 1,204,566 rows · clear the sort to free it"
        );
        assert!(facts.built[0].fixed);
        assert_eq!(
            facts.built[1].what,
            "a filter's index, a sort's copy · 212,340 rows"
        );
        assert_eq!(facts.built[1].size.as_deref(), Some("231 MiB"));
        assert_eq!(facts.built[2].what, "its groups · 14 rows");
        assert_eq!(facts.built[2].size.as_deref(), Some("under 1 MiB"));
        let labels: Vec<_> = facts
            .rows
            .iter()
            .map(|row| (row.label, row.value.as_str()))
            .collect();
        assert_eq!(
            labels,
            [
                ("Queries under way", "24 MiB"),
                ("The shown table's loaded rows", "3,072 rows · 5 MiB"),
                ("The file's bytes, kept to read faster", "160 MiB"),
            ]
        );
    }

    #[test]
    fn every_view_is_listed_built_or_not() {
        let view = |id, copy, sorting, size| BuiltView {
            id,
            name: format!("All rows {}", id + 1),
            kind: Kind::Rows,
            index: false,
            copy,
            groups: false,
            sorting,
            filtering: false,
            grouping: false,
            rows: Some(4_702_569),
            size,
            so_far: None,
            shares: Shares::default(),
        };
        let views = [
            view(0, false, false, None),
            view(1, true, false, Some(155 * MIB)),
            view(2, false, true, None),
            view(3, false, false, None),
        ];
        let reading = Reading {
            counted: 160 * MIB,
            tables: 155 * MIB,
            cache: 0,
            spilled: 0,
        };
        let facts = facts(Some(reading), LINE, false, &views, None, None);
        let what: Vec<_> = facts.built.iter().map(|view| view.what.as_str()).collect();
        assert_eq!(
            what,
            [
                "Nothing built",
                "a sort's copy · 4,702,569 rows",
                "a sort's copy, building…",
                "Nothing built",
            ]
        );
        assert!(facts.built[0].fixed);
        // Measured where something is held: a view holding nothing counts
        // as measured, and shows no size.
        assert_eq!(facts.built_total.as_deref(), Some("155 MiB"));
        assert_eq!(facts.built[3].size, None);
        // What's being built is said for every kind; a view that cleared
        // what it held isn't in the total, though its size lingers until
        // the next reading.
        let building = |filtering, grouping| BuiltView {
            filtering,
            grouping,
            ..view(5, false, false, None)
        };
        let words = |view: BuiltView| {
            super::facts(None, LINE, false, &[view], None, None).built[0]
                .what
                .clone()
        };
        assert_eq!(words(building(true, false)), "a filter's index, building…");
        assert_eq!(words(building(false, true)), "its groups, building…");
        // The running build says what it has taken so far.
        let running = BuiltView {
            sorting: true,
            so_far: Some(812 * MIB),
            ..view(6, false, false, None)
        };
        assert_eq!(words(running), "a sort's copy, building… · 812 MiB so far");
        let cleared = [
            view(1, true, false, Some(155 * MIB)),
            view(2, false, false, Some(20 * MIB)),
        ];
        let total = super::facts(Some(reading), LINE, false, &cleared, None, None);
        assert_eq!(total.built_total.as_deref(), Some("155 MiB"));
        // Nothing held anywhere: no total.
        let none = super::facts(Some(reading), LINE, false, &views[..1], None, None);
        assert_eq!(none.built_total, None);
        assert_eq!(none.built.len(), 1);
    }

    #[test]
    fn a_shared_table_is_said_once_with_its_readers() {
        let view = |id: ViewId, name: &str, copy, shares| BuiltView {
            id,
            name: name.into(),
            kind: Kind::Rows,
            index: false,
            copy,
            groups: false,
            sorting: false,
            filtering: false,
            grouping: false,
            rows: Some(4_702_569),
            size: copy.then_some(150 * MIB),
            so_far: None,
            shares,
        };
        let views = [
            view(
                0,
                "All rows",
                true,
                Shares {
                    copy_with: vec!["All rows 2".into(), "by H".into()],
                    ..Shares::default()
                },
            ),
            view(
                1,
                "All rows 2",
                false,
                Shares {
                    copy_of: Some("All rows".into()),
                    ..Shares::default()
                },
            ),
        ];
        let reading = Reading {
            counted: 160 * MIB,
            tables: 150 * MIB,
            cache: 0,
            spilled: 0,
        };
        let facts = facts(Some(reading), LINE, false, &views, None, None);
        // Said once, with its size, on the first; All rows' sort cleared
        // wouldn't free it.
        assert_eq!(
            facts.built[0].what,
            "a sort's copy read by All rows 2 and by H too · 4,702,569 rows"
        );
        assert_eq!(facts.built[0].size.as_deref(), Some("150 MiB"));
        assert_eq!(facts.built[1].what, "reads the sort's copy of All rows");
        assert_eq!(facts.built[1].size, None);
        assert_eq!(facts.built_total.as_deref(), Some("150 MiB"));
        // Being built, and a grouping's groups the same way.
        let building = BuiltView {
            sorting: true,
            ..view(
                2,
                "by H",
                false,
                Shares {
                    copy_with: vec!["by H 2".into()],
                    groups_of: Some("by class".into()),
                    ..Shares::default()
                },
            )
        };
        let words = super::facts(None, LINE, false, &[building], None, None);
        assert_eq!(
            words.built[0].what,
            "a sort's copy read by by H 2 too, building… · reads the groups of by class"
        );
        assert_eq!(listed(&["a".into(), "b".into(), "c".into()]), "a, b, and c");
    }

    #[test]
    fn full_and_unmeasured() {
        let views = [BuiltView {
            id: 2,
            name: "by class".into(),
            kind: Kind::Group,
            index: false,
            copy: false,
            groups: true,
            sorting: false,
            filtering: false,
            grouping: false,
            rows: None,
            size: None,
            so_far: None,
            shares: Shares::default(),
        }];
        let reading = Reading {
            counted: 2923 * MIB,
            tables: 1500 * MIB,
            cache: 0,
            spilled: 0,
        };
        let facts = facts(Some(reading), LINE, false, &views, None, None);
        let memory = facts.memory.unwrap();
        assert!(memory.full);
        assert_eq!(memory.share, 1.0);
        assert_eq!(memory.text, "2,923 of 2,918 MiB");
        assert_eq!(facts.built_total, None);
        assert_eq!(facts.built[0].size, None);
        assert_eq!(facts.built[0].what, "its groups");
        assert_eq!(facts.rows[0].label, "Built, not yet measured");
        // A CSV's own rows are tables too.
        let csv = super::facts(
            Some(reading),
            LINE,
            false,
            &[],
            Some(super::Copied::Csv),
            None,
        );
        assert_eq!(csv.rows[0].label, "The file's rows, as DuckDB keeps a CSV");
        assert_eq!(csv.rows[0].value, "1,500 MiB");
        assert_eq!(csv.built_total, None);
        let lines = super::facts(
            Some(reading),
            LINE,
            false,
            &[],
            Some(super::Copied::Lines),
            None,
        );
        assert_eq!(
            lines.rows[0].label,
            "The file's rows, as DuckDB keeps JSONL"
        );
        assert_eq!(
            lines.rows[0].note,
            Some("A JSONL file has no index to read by, so its rows are copied in.")
        );
        // Nothing read yet.
        let none = super::facts(None, LINE, false, &[], None, None);
        assert_eq!(none.memory, None);
        assert!(none.rows.is_empty());
    }
}
