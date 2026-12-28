//! What `just tycho figure-check` runs (`data/figure-check.ts`): each
//! measured case's figure, as the crate reckons it ([`super::Layout`]),
//! for the script to hold the bytes the host served to. The script reads
//! each file's footer on native DuckDB with [`super::layout_sql`] (which
//! `print_figure_sql` prints), rebuilds each case's rows, and hands both
//! over (`TYCHO_FIGURE_CASES`, a JSON file); this prints a JSON line a
//! case, its figure and the footer's bytes beside it, and judges nothing.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::json;

use super::{ChunkRow, Layout, layout_sql};

#[derive(Deserialize)]
struct File {
    names: Vec<String>,
    chunks: Vec<ChunkRow>,
    /// Its size, which no query's figure passes.
    size: u64,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Read {
    /// A page's rows, by list.
    Rows { rows: Vec<u64> },
    /// A page's rows, one range from its first to its last.
    Range { from: u64, to: u64 },
    /// A step whose queries each read these columns whole.
    Columns { queries: Vec<Vec<String>> },
}

#[derive(Deserialize)]
struct Case {
    file: String,
    #[serde(flatten)]
    read: Read,
}

#[derive(Deserialize)]
struct Cases {
    files: BTreeMap<String, File>,
    cases: Vec<Case>,
}

#[test]
#[ignore]
fn print_figure_sql() {
    let paths: BTreeMap<String, String> =
        serde_json::from_str(&std::env::var("TYCHO_FIGURE_FILES").expect("TYCHO_FIGURE_FILES"))
            .unwrap();
    let sql: BTreeMap<&String, String> = paths
        .iter()
        .map(|(key, path)| (key, layout_sql(path)))
        .collect();
    println!("{}", json!(sql));
}

#[test]
#[ignore]
fn print_figures() {
    let cases: Cases = serde_json::from_str(
        &std::fs::read_to_string(std::env::var("TYCHO_FIGURE_CASES").expect("TYCHO_FIGURE_CASES"))
            .unwrap(),
    )
    .unwrap();
    let layouts: BTreeMap<&String, Layout> = cases
        .files
        .iter()
        .map(|(key, file)| {
            let names: Vec<&str> = file.names.iter().map(String::as_str).collect();
            (key, Layout::from_chunks(&file.chunks, &names, file.size))
        })
        .collect();
    for (at, case) in cases.cases.iter().enumerate() {
        let layout = &layouts[&case.file];
        let size = cases.files[&case.file].size;
        let (figure, footer) = match &case.read {
            Read::Rows { rows } => {
                let bytes = layout.group_bytes();
                let held = layout.groups_of(rows);
                (
                    layout.rows(rows),
                    held.iter().map(|&group| bytes[group]).sum(),
                )
            }
            Read::Range { from, to } => (layout.range(*from..*to), 0),
            Read::Columns { queries } => {
                let queries: Vec<Vec<&str>> = queries
                    .iter()
                    .map(|query| query.iter().map(String::as_str).collect())
                    .collect();
                let queries: Vec<&[&str]> = queries.iter().map(Vec::as_slice).collect();
                (
                    crate::remote::figure(
                        crate::remote::Step::Grouping,
                        Some(&queries),
                        Some(layout),
                        size,
                    ),
                    queries.iter().map(|query| layout.compressed(query)).sum(),
                )
            }
        };
        println!(
            "{}",
            json!({ "at": at, "figure": figure, "footer": footer })
        );
    }
    println!("{}", json!({ "cases": cases.cases.len() }));
}
