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
    Layout::of(groups, &names)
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
    // Past the file's last row: nothing more.
    assert_eq!(layout.rows(&[100 * 30_720]), 0);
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
    let figure = crate::remote::figure(Some(&[&["a"]]), Some(&layout), size);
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
        crate::remote::figure(Some(&[&["a"], &["a"]]), Some(&layout), size),
        2 * size
    );
}
