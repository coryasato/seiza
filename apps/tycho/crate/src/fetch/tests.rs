use super::*;

/// A file of `groups` row groups of 30,720 rows, each its columns' chunks
/// side by side in `bytes`' order, the groups back to back.
fn file(groups: usize, bytes: &[u64]) -> Layout {
    let names = ["a", "b", "c"];
    let mut at = 4;
    let groups = (0..groups)
        .map(|_| Group {
            first: 0,
            rows: 30_720,
            chunks: bytes
                .iter()
                .enumerate()
                .map(|(column, &bytes)| {
                    let chunk = Chunk {
                        column: Some(column),
                        at,
                        bytes,
                    };
                    at += bytes;
                    chunk
                })
                .collect(),
        })
        .collect();
    let end = at;
    Layout::of(groups, &names, end)
}

#[test]
fn a_run_costs_the_read_aheads_steps_that_cover_it() {
    assert_eq!(ramp(0), 0);
    assert_eq!(ramp(1), 16 << 10);
    assert_eq!(ramp(16 << 10), 16 << 10);
    assert_eq!(ramp(41_257), 80 << 10);
    // A lone row group of the 1 GB file: the measured "1.39 MB at least".
    assert_eq!(ramp(1_089_488), 1_392_640);
    assert_eq!(
        ramp(5 << 20),
        (16 << 10) + (64 << 10) + (256 << 10) + (1 << 20) + (4 << 20)
    );
    // Past the steps, a window at a time.
    let steps: u64 = STEPS.iter().sum();
    assert_eq!(ramp(steps + 1), steps + WINDOW);
    assert_eq!(ramp(steps + WINDOW + 1), steps + 2 * WINDOW);
}

/// The open's read of a footer: the file's last block, then the footer
/// and its 8 bytes to the file's end, never wrapping on a length a host
/// claims. The measured 44.88 MB footer's reads: 4,725 bytes, then
/// 44,876,465 (`perf/remote-cost.ts --files footer --only open`).
#[test]
fn a_footers_read_is_its_length_to_the_files_end() {
    assert_eq!(footer(44_876_457), 44_876_465 + (16 << 10));
    assert!(footer(44_876_457) >= 44_876_465 + 4_725);
    assert_eq!(footer(u64::MAX), u64::MAX);
}

#[test]
fn a_whole_column_step_reads_its_chunks_in_every_group() {
    let layout = file(10, &[4_000, 41_000, 1_000_000]);
    // A small chunk at its floor, a larger one ramped, once a group.
    assert_eq!(layout.columns(&["a"]), STEP_START + 10 * CHUNK_FLOOR);
    assert_eq!(layout.columns(&["b"]), STEP_START + 10 * (80 << 10));
    // Two columns side by side are one run: a and b, 45 KB a group.
    assert_eq!(layout.columns(&["a", "b"]), STEP_START + 10 * (80 << 10));
    assert_eq!(
        layout.columns(&["b", "a", "b"]),
        layout.columns(&["a", "b"])
    );
    // Two apart in a group are two runs, but a group's last chunk and the
    // next group's first touch: a alone, then each c with the next a; the
    // last c ends the file, so no step reads past it.
    assert_eq!(
        layout.columns(&["a", "c"]),
        STEP_START + CHUNK_FLOOR + 9 * ramp(1_004_000) + 1_000_000
    );
    assert_eq!(layout.columns(&["b"]), STEP_START + 10 * ramp(41_000));
    // Every column: one read of the whole file, its groups back to back,
    // and nothing past its end.
    let whole = 10 * 1_045_000;
    assert_eq!(layout.columns(&["a", "b", "c"]), STEP_START + whole);
    // A column the file hasn't: nothing.
    assert_eq!(layout.columns(&["z"]), 0);
    assert_eq!(layout.columns(&[]), 0);
}

#[test]
fn a_pages_rows_read_their_groups_and_the_near_gaps() {
    // Groups of about 1.09 MB, as the 1 GB file's.
    let layout = file(100, &[89_488, 1_000_000]);
    let group = 1_089_488;
    let rows = |groups: &[u64]| -> Vec<u64> { groups.iter().map(|g| g * 30_720 + 7).collect() };
    assert_eq!(layout.groups_of(&rows(&[0, 0, 3])), [0, 3]);
    // A lone group.
    assert_eq!(layout.rows(&rows(&[50])), 1_392_640);
    // Two groups with a gap under the window: one run, the gap read.
    assert_eq!(layout.rows(&rows(&[10, 12])), ramp(3 * group));
    // A gap of 20 groups (21.8 MB) is past it: two runs.
    assert_eq!(layout.rows(&rows(&[10, 31])), 2 * ramp(group));
    // A range reads every group between its ends.
    assert_eq!(layout.range(10 * 30_720..12 * 30_720 + 1), ramp(3 * group));
    assert_eq!(layout.range(0..0), 0);
    // Past the footer's last row: the file, as a figure that can't be
    // known leans high.
    let size = 4 + 100 * group;
    assert_eq!(layout.rows(&[100 * 30_720]), size);
    assert_eq!(layout.range(99 * 30_720..100 * 30_720 + 1), size);
}

#[test]
fn the_footers_bytes_are_kept_apart_from_what_is_fetched() {
    let layout = file(3, &[4_000, 41_000]);
    assert_eq!(layout.compressed(&["a"]), 12_000);
    assert_eq!(layout.compressed(&["a", "b"]), 135_000);
    assert_eq!(layout.group_bytes(), [45_000; 3]);
    assert_eq!(layout.row_groups(), 3);
}

#[test]
fn no_read_fetches_past_the_files_end() {
    // Three groups of 45 KB: every column is one run of 135 KB, which the
    // steps would round to 336 KiB.
    let layout = file(3, &[4_000, 41_000]);
    assert_eq!(layout.columns(&["a", "b"]), STEP_START + 135_000);
    // A page of the last group: its bytes, not the step past them.
    assert_eq!(layout.rows(&[2 * 30_720]), 45_000);
    // Read whole, a run starting inside the file still ends at its end.
    assert_eq!(layout.range(0..3 * 30_720), 135_000);
}

#[test]
fn a_figure_is_never_past_the_files_size() {
    // A 23 MB file read whole: the steps would say about 43 MB.
    let layout = file(23, &[1_000_000]);
    let size = 23_000_000;
    let figure = crate::remote::figure(
        crate::remote::Step::Export,
        Some(&[&["a"]]),
        Some(&layout),
        size,
    );
    assert_eq!(figure, size);
    // So an export of it asks nothing: it's under the line.
    assert_eq!(
        crate::remote::ask(
            crate::remote::Step::Export,
            Some(&[&["a"]]),
            Some(&layout),
            size,
            "h"
        ),
        None
    );
    // Two queries may each read it.
    assert_eq!(
        crate::remote::figure(
            crate::remote::Step::Export,
            Some(&[&["a"], &["a"]]),
            Some(&layout),
            size
        ),
        2 * size
    );
}

/// A footer that claims chunks of nearly 2^63 bytes beside a real 1 GB
/// one, in a file of 1 GB: a host's file says what it likes.
const HOSTILE_SIZE: u64 = 1_000_000_100;

fn hostile() -> Vec<ChunkRow> {
    let claim = |group, at, bytes| ChunkRow {
        group,
        rows: 1_000,
        path: "a".into(),
        at,
        bytes,
    };
    vec![
        claim(0, 4, 1_000_000_000),
        claim(1, 1 << 62, (1 << 63) - 1),
        claim(2, (1 << 62) + (1 << 61), (1 << 63) - 1),
    ]
}

#[test]
fn a_hostile_footers_figures_never_wrap() {
    assert_eq!(ramp(u64::MAX), u64::MAX);
    let layout = Layout::from_chunks(&hostile(), &["a"], HOSTILE_SIZE);
    // Every column: at least the real gigabyte, never a wrapped few MiB.
    assert!(layout.columns(&["a"]) >= 1_000_000_000);
    assert!(layout.rows(&[1_500]) >= 1_000_000_000);
    assert!(layout.range(0..3_000) >= 1_000_000_000);
    assert!(layout.compressed(&["a"]) >= 1_000_000_000);
    // So a step over it asks.
    let figure = crate::remote::figure(
        crate::remote::Step::Export,
        Some(&[&["a"]]),
        Some(&layout),
        HOSTILE_SIZE,
    );
    assert_eq!(figure, HOSTILE_SIZE);
    assert!(
        crate::remote::ask(
            crate::remote::Step::Export,
            Some(&[&["a"]]),
            Some(&layout),
            HOSTILE_SIZE,
            "h"
        )
        .is_some()
    );
}

#[test]
fn a_chunk_past_the_files_end_counts_as_the_whole_file() {
    // Two small groups, the second claiming to end past the file.
    let chunk = |group, at, bytes| ChunkRow {
        group,
        rows: 1_000,
        path: "a".into(),
        at,
        bytes,
    };
    let size = 500_000_000;
    let layout = Layout::from_chunks(&[chunk(0, 4, 40_000), chunk(1, 40_004, size)], &["a"], size);
    // The first group's page: its own bytes, ramped.
    assert_eq!(layout.rows(&[10]), ramp(40_000));
    // The second's: the whole file.
    assert_eq!(layout.rows(&[1_010]), size);
    assert_eq!(layout.group_bytes(), [40_000, size]);
    // A chunk that starts past the end, or whose end wraps, too.
    for (at, bytes) in [(size + 1, 0), (u64::MAX, 2)] {
        let layout = Layout::from_chunks(&[chunk(0, at, bytes)], &["a"], size);
        assert_eq!(layout.rows(&[0]), size);
    }
    // A real file's chunks, which end before its footer, are as claimed.
    let real = Layout::from_chunks(&[chunk(0, 4, 40_000)], &["a"], 40_100);
    assert_eq!(real.group_bytes(), [40_000]);
}

#[test]
fn a_hostile_footers_rows_never_wrap() {
    let rows = |group, rows| ChunkRow {
        group,
        rows,
        path: "a".into(),
        at: 4 + group * 100,
        bytes: 100,
    };
    let layout = Layout::from_chunks(
        &[rows(0, u64::MAX), rows(1, u64::MAX), rows(2, 7)],
        &["a"],
        400,
    );
    assert_eq!(layout.groups_of(&[u64::MAX - 1]), [0]);
    assert_eq!(layout.firsts(), [0, u64::MAX, u64::MAX]);
}

#[test]
fn a_row_group_the_footer_doesnt_hold_costs_the_whole_file() {
    let layout = file(3, &[4_000, 41_000]);
    let size = 3 * 45_000 + 4;
    // A group it holds: its bytes, ramped.
    assert_eq!(layout.groups(&[0]), ramp(45_000));
    // A count's answer past the footer's groups: the file, whatever else.
    assert_eq!(layout.groups(&[3]), size);
    assert_eq!(layout.groups(&[0, usize::MAX]), size);
}

#[test]
fn a_footers_number_it_cant_say_leans_high() {
    use seiza_duckdb::arrow::Value;
    assert_eq!(claimed(Some(Value::Int(7))), Some(7));
    assert_eq!(claimed(Some(Value::UInt(7))), Some(7));
    // Negative, null, or not a whole number: unknown, never 0.
    assert_eq!(claimed(Some(Value::Int(-1))), None);
    assert_eq!(claimed(Some(Value::Null)), None);
    assert_eq!(claimed(Some(Value::Float(1.5))), None);
    assert_eq!(claimed(None), None);
    // As `Layout::read` takes them: an unknown start or size is past the
    // file, so the whole file.
    let size = 50_000_000;
    let chunk = |at, bytes, path: &str| ChunkRow {
        group: 0,
        rows: 1_000,
        path: path.into(),
        at,
        bytes,
    };
    let layout = Layout::from_chunks(&[chunk(4, u64::MAX, "a")], &["a"], size);
    assert_eq!(layout.rows(&[0]), size);
    assert_eq!(layout.columns(&["a"]), STEP_START + size);
    // A chunk with no path is owned by no column: every step reads it.
    let layout = Layout::from_chunks(
        &[chunk(4, 40_000, "a"), chunk(40_004, 900_000, "")],
        &["a", "b"],
        1_000_000,
    );
    // (a run never reads past the file's last chunk: its bytes alone)
    assert_eq!(layout.columns(&["b"]), STEP_START + 900_000);
    assert_eq!(layout.columns(&["a"]), STEP_START + 940_000);
}

#[test]
fn rows_past_the_footers_groups_cost_the_whole_file() {
    // Its groups hold 3,000 rows; the file says more.
    let layout = file(3, &[4_000, 41_000]);
    let size = 4 + 3 * 45_000;
    let rows = 3 * 30_720;
    assert_eq!(layout.rows(&[rows - 1]), ramp(45_000).min(45_000));
    assert_eq!(layout.rows(&[rows]), size);
    assert_eq!(layout.range(rows..rows + 10), size);
    assert_eq!(layout.range(0..rows + 1), size);
}

#[test]
fn rows_of_a_group_whose_rows_the_footer_cant_say_cost_the_whole_file() {
    // Group 0's rows unknown (`Layout::read`'s null or negative `n`):
    // its rows could be anywhere, so no row is placed.
    let chunk = |group, rows, at| ChunkRow {
        group,
        rows,
        path: "a".into(),
        at,
        bytes: 40_000,
    };
    let size = 4 + 3 * 40_000;
    let layout = Layout::from_chunks(
        &[
            chunk(0, u64::MAX, 4),
            chunk(1, 1_000, 40_004),
            chunk(2, 1_000, 80_004),
        ],
        &["a"],
        size,
    );
    assert_eq!(layout.rows(&[500]), size);
    assert_eq!(layout.rows(&[1_500]), size);
    assert_eq!(layout.range(0..10), size);
    assert!(layout.unplaced());
    // Groups by place still cost as they are.
    assert!(layout.groups(&[1]) < size);
}

/// A step over a range of row groups reads their chunks alone: a group's
/// column a run of its own, the step's start once; every group, as a
/// whole column's step; a group the footer doesn't hold, the file.
#[test]
fn a_step_over_some_row_groups_reads_their_chunks_alone() {
    let layout = file(10, &[1 << 20, 2 << 20, 4 << 20]);
    let every: Vec<usize> = (0..10).collect();
    assert_eq!(layout.columns_in(&["b"], &every), layout.columns(&["b"]));
    // Two groups' `b` chunks, apart: each a run.
    assert_eq!(
        layout.columns_in(&["b"], &[3, 7]),
        STEP_START + 2 * ramp(2 << 20)
    );
    assert!(layout.columns_in(&["b"], &[3, 7]) < layout.columns(&["b"]));
    // Every column of the two: a run a group, never one across the groups
    // between them; the second stops at the file's end.
    assert_eq!(
        layout.columns_in(&["a", "b", "c"], &[3, 7]),
        STEP_START + ramp(7 << 20) + (21 << 20)
    );
    assert_eq!(layout.columns_in(&["b"], &[]), STEP_START);
    assert_eq!(layout.columns_in(&["b"], &[10]), layout.size);
}

/// A read by rows reads across a gap under the read-ahead's window: the
/// groups between two near ones count, a far pair's don't.
#[test]
fn a_read_by_rows_bridges_near_gaps() {
    // 1 MB a group: groups 2 and 6 are 3 MB apart, under the window.
    let near = file(40, &[1 << 20]);
    assert_eq!(near.bridged(&[2, 6]), vec![2, 3, 4, 5, 6]);
    // 32 MB a group: two apart is past it.
    let far = file(10, &[32 << 20]);
    assert_eq!(far.bridged(&[2, 4]), vec![2, 4]);
    assert_eq!(far.bridged(&[2, 3]), vec![2, 3]);
}

/// The measured constants, in bytes: every other case here counts in the
/// constants' own names, so one of them wrong would agree with itself.
#[test]
fn a_whole_column_steps_bytes_are_those_measured() {
    // `class` on the 1 GB file's shape: 4 KB a chunk, 32 KiB fetched for
    // each, and 4 MiB once.
    let layout = file(10, &[4_000, 41_000]);
    assert_eq!(layout.columns(&["a"]), 4_194_304 + 10 * 32_768);
    assert_eq!(WINDOW, 16_777_216);
}

/// The footer's question names the file as SQL text, and answers under
/// the names `Layout::read` looks for.
#[test]
fn the_footers_question_answers_what_the_layout_reads() {
    let sql = layout_sql("tycho/it's.parquet");
    assert!(sql.contains("FROM parquet_metadata('tycho/it''s.parquet')"));
    for named in [
        "row_group_id AS g,",
        "row_group_num_rows AS n,",
        "path_in_schema AS path,",
        // A chunk starts at its dictionary where it has one (0: none).
        "coalesce(nullif(dictionary_page_offset, 0), data_page_offset) AS start,",
        "total_compressed_size AS bytes ",
    ] {
        assert!(sql.contains(named), "{named} in {sql}");
    }
    assert!(sql.ends_with(" ORDER BY g, start"));
}

/// A row of `layout_sql`'s answer, in its order: group, rows, path, start,
/// bytes.
type Answered<'a> = (i64, Option<i64>, Option<&'a str>, Option<i64>, i64);

/// `layout_sql`'s answer as DuckDB sends it, a null where the footer
/// can't say.
fn answered(rows: &[Answered<'_>]) -> QueryResult {
    use crate::read::testing::{result, strings};
    use arrow::array::{ArrayRef, Int64Array};
    use std::sync::Arc;

    let ints = |values: Vec<Option<i64>>| -> ArrayRef { Arc::new(Int64Array::from(values)) };
    result(vec![
        ("g", ints(rows.iter().map(|row| Some(row.0)).collect())),
        ("n", ints(rows.iter().map(|row| row.1).collect())),
        (
            "path",
            strings(&rows.iter().map(|row| row.2).collect::<Vec<_>>()),
        ),
        ("start", ints(rows.iter().map(|row| row.3).collect())),
        ("bytes", ints(rows.iter().map(|row| Some(row.4)).collect())),
    ])
}

#[test]
fn a_footers_answer_is_read_into_its_groups_and_columns() {
    let names = ["a", "b"];
    let size = 1_000_000;
    let read = |rows: &[_]| Layout::read(&answered(rows), &names, size).unwrap();
    let layout = read(&[
        (0, Some(1_000), Some("a"), Some(4), 40_000),
        (0, Some(1_000), Some("b, list, element"), Some(40_004), 500),
        (1, Some(700), Some("a"), Some(40_504), 30_000),
        (1, Some(700), Some("b, list, element"), Some(70_504), 600),
    ]);
    assert_eq!(layout.firsts(), [0, 1_000]);
    assert_eq!(layout.group_bytes(), [40_500, 30_600]);
    // Each path by the column it's of, a nested one's leaf by its name.
    assert_eq!(layout.compressed(&["a"]), 70_000);
    assert_eq!(layout.compressed(&["b"]), 1_100);
    assert!(!layout.unplaced());
    // A null path is no column's, a null start the whole file, and null
    // rows place no row.
    let layout = read(&[
        (0, Some(1_000), None, Some(4), 40_000),
        (1, Some(1_000), Some("a"), None, 30_000),
    ]);
    assert_eq!(layout.compressed(&["a", "b"]), size);
    assert_eq!(layout.group_bytes(), [40_000, size]);
    assert!(read(&[(0, None, Some("a"), Some(4), 40_000)]).unplaced());
    // An answer without one of its columns is no layout.
    let other =
        crate::read::testing::result(vec![("g", crate::read::testing::strings(&[Some("0")]))]);
    assert!(Layout::read(&other, &names, size).is_err());
}

/// Row groups of `rows`, a chunk of 100 bytes each, back to back.
fn grouped(rows: &[u64]) -> Layout {
    let chunks: Vec<ChunkRow> = (0..)
        .zip(rows)
        .map(|(group, &rows)| ChunkRow {
            group,
            rows,
            path: "a".into(),
            at: 4 + group * 100,
            bytes: 100,
        })
        .collect();
    Layout::from_chunks(&chunks, &["a"], 1_000_000)
}

/// A filter's kept rows are told by row group as their number divided by
/// these rows, so they're said only where that division is right.
#[test]
fn the_rows_a_group_are_said_only_where_every_group_agrees() {
    assert_eq!(grouped(&[1_000, 1_000, 400]).uniform_rows(), Some(1_000));
    assert_eq!(grouped(&[1_000, 1_000]).uniform_rows(), Some(1_000));
    assert_eq!(grouped(&[7]).uniform_rows(), Some(7));
    // A short group before the last, or a last one longer than the rest.
    assert_eq!(grouped(&[1_000, 400, 1_000]).uniform_rows(), None);
    assert_eq!(grouped(&[1_000, 1_001]).uniform_rows(), None);
    // No rows, or no groups: nothing to divide by.
    assert_eq!(grouped(&[0, 0]).uniform_rows(), None);
    assert_eq!(grouped(&[]).uniform_rows(), None);
}

#[test]
fn rows_past_the_last_group_are_in_none() {
    let layout = grouped(&[1_000, 1_000]);
    assert_eq!(layout.groups_of(&[1_999, 2_000, 5_000]), [1]);
    assert_eq!(layout.groups_of(&[2_000]), [0; 0]);
}

/// A gap of the read-ahead's window exactly is read as two runs, a byte
/// less as one, and the figure and the groups counted agree on which.
#[test]
fn a_gap_of_the_whole_window_is_not_bridged() {
    let apart = |gap: u64| {
        let chunk = |group, at, bytes| ChunkRow {
            group,
            rows: 1_000,
            path: "a".into(),
            at,
            bytes,
        };
        let chunks = [
            chunk(0, 4, 1_000),
            chunk(1, 1_004, gap),
            chunk(2, 1_004 + gap, 1_000),
        ];
        Layout::from_chunks(&chunks, &["a"], 1 << 30)
    };
    let far = apart(WINDOW);
    assert_eq!(far.bridged(&[0, 2]), [0, 2]);
    // The first ramped, the last ending the file.
    assert_eq!(far.groups(&[0, 2]), (16 << 10) + 1_000);
    let near = apart(WINDOW - 1);
    assert_eq!(near.bridged(&[0, 2]), [0, 1, 2]);
    assert_eq!(near.groups(&[0, 2]), 1_000 + WINDOW - 1 + 1_000);
}
