use seiza_duckdb::sql::ColumnInfo;

use super::*;
use crate::filter::{Filter, Op, Value, Values};
use crate::group::{Across, Grouping, Key, Period};
use crate::view::{SourceKind, SourceView};

fn file() -> Vec<ColumnInfo> {
    vec![
        ColumnInfo::new("name", "VARCHAR"),
        ColumnInfo::new("launch_date", "DATE"),
        ColumnInfo::new("mass_kg", "DOUBLE"),
        ColumnInfo::new("orbit", "VARCHAR"),
    ]
}

fn source(kind: SourceKind, name: &str) -> SourceView {
    SourceView {
        kind,
        name: name.into(),
        rows: 100,
        read: None,
        sheet: None,
    }
}

/// `read_csv` with `options`, every column as it is.
fn csv_read(options: &str) -> crate::read::Copied {
    crate::read::Copied {
        options: options.into(),
        star: None,
    }
}

fn eq(column: &str, value: &str) -> Filter {
    Filter {
        column: column.into(),
        period: None,
        op: Op::Eq,
        value: Values::One(Value::Text(value.into())),
    }
}

fn gt(column: &str, value: i64) -> Filter {
    Filter {
        column: column.into(),
        period: None,
        op: Op::Gt,
        value: Values::One(Value::Number(value.into())),
    }
}

/// A column of its table's name `sql` headed `label`, of text.
fn text_column(sql: &str, label: &str) -> Column {
    column(sql, label, "VARCHAR")
}

fn column(sql: &str, label: &str, data_type: &str) -> Column {
    Column {
        sql: sql.into(),
        label: label.into(),
        data_type: data_type.into(),
    }
}

fn rows_view() -> Controller {
    Controller::of_file(source(SourceKind::Parquet, "gcat.parquet"), &file())
}

fn grouped(grouping: Grouping) -> Controller {
    let columns = grouping.columns(&file()).unwrap();
    let labels = grouping.labels(&file()).unwrap();
    Controller::made_of(
        source(SourceKind::Parquet, "gcat.parquet"),
        &columns,
        Of::Grouping(grouping),
    )
    .labeled(labels)
}

fn pivot() -> Grouping {
    Grouping {
        across: Some(
            Across::carried(
                "orbit",
                None,
                vec![
                    Value::Text("LEO".into()),
                    Value::Text(String::new()),
                    Value::Text("name".into()),
                ],
            )
            .unwrap(),
        ),
        ..Grouping::new(vec![Key::column("name")], Vec::new(), Vec::<Filter>::new())
    }
}

#[test]
fn the_columns_are_those_drawn_in_their_order_under_their_headers() {
    let view = rows_view();
    let mut state = view.view();
    state.columns[1].hidden = true;
    let moved = state.columns.remove(3);
    state.columns.insert(0, moved);
    let view = Controller::new(&state, &file()).unwrap();
    assert_eq!(
        columns(&view),
        [
            text_column("orbit", "orbit"),
            text_column("name", "name"),
            column("mass_kg", "mass_kg", "DOUBLE"),
        ]
    );
    // A pivot's spread columns by their headers: an empty value `""`, a
    // key's name in quotes, NULL's and "Other"'s by theirs.
    let pivot = grouped(pivot());
    let labels: Vec<String> = columns(&pivot)
        .into_iter()
        .map(|column| column.label)
        .collect();
    assert_eq!(
        labels,
        ["name", "count", "LEO", "\"\"", "\"name\"", "NULL", "Other"]
    );
    let sql: Vec<String> = columns(&pivot).into_iter().map(|c| c.sql).collect();
    assert_eq!(&sql[2..], ["c0", "c1", "c2", "c3", "c4"]);
}

#[test]
fn the_copy_writes_what_the_view_built_and_never_the_row_number() {
    let columns = vec![text_column("name", "name"), text_column("c0", "LEO")];
    assert_eq!(
        copy_sql(
            "SELECT * FROM tycho_view.f1_v2",
            &columns,
            Format::Csv,
            "tycho/w1.csv",
            Target::Storage,
            None
        ),
        "COPY (SELECT \"name\", \"c0\" AS \"LEO\" FROM (SELECT * FROM tycho_view.f1_v2)) \
         TO 'tycho/w1.csv' (FORMAT csv, USE_TMP_FILE false)"
    );
    assert_eq!(
        copy_sql(
            "W",
            &columns,
            Format::Parquet,
            "tycho/w1.parquet",
            Target::Memory,
            None
        ),
        "COPY (SELECT \"name\", \"c0\" AS \"LEO\" FROM (W)) TO 'tycho/w1.parquet' \
         (FORMAT parquet, COMPRESSION zstd)"
    );
    // Rows too wide for a whole row group are written in smaller ones, a
    // Parquet file's alone.
    let cut = |format| copy_sql("W", &columns, format, "p", Target::Storage, Some(4_096));
    assert!(
        cut(Format::Parquet).ends_with(
            "(FORMAT parquet, COMPRESSION zstd, ROW_GROUP_SIZE 4096, USE_TMP_FILE false)"
        )
    );
    assert!(!cut(Format::Csv).contains("ROW_GROUP"));
    // JSONL: each row's line, one column written as it is.
    let jsonl = copy_sql(
        "W",
        &columns,
        Format::Jsonl,
        "tycho/w1.jsonl",
        Target::Memory,
        None,
    );
    assert_eq!(
        jsonl,
        format!(
            "COPY (SELECT {} AS line FROM (W)) TO 'tycho/w1.jsonl' ({})",
            jsonl::line_sql(&columns),
            jsonl::OPTIONS
        )
    );
    assert!(jsonl.contains(",\"LEO\":"), "{jsonl}");
    // A name with a quote is quoted, the path a literal.
    let odd = vec![text_column("it\"s", "it\"s")];
    assert_eq!(
        copy_sql(
            "W",
            &odd,
            Format::Csv,
            "tycho/it's.csv",
            Target::Memory,
            None
        ),
        "COPY (SELECT \"it\"\"s\" FROM (W)) TO 'tycho/it''s.csv' (FORMAT csv)"
    );
}

#[test]
fn the_name_is_the_files_stem_and_the_views_name() {
    assert_eq!(
        file_name("gcat.parquet", "All rows", &Dated::No, Format::Csv),
        "gcat-all-rows.csv"
    );
    assert_eq!(
        file_name(
            "Support Replies.csv",
            "owner by year",
            &Dated::No,
            Format::Parquet
        ),
        "support-replies-owner-by-year.parquet"
    );
    // What a file name can't hold is `-`, runs collapsed, none at the ends.
    assert_eq!(
        file_name("a/b\\c.csv", "x: \"y\" <z>|?*", &Dated::No, Format::Csv),
        "a-b-c-x-y-z.csv"
    );
    // A compressed file's, without either ending.
    assert_eq!(
        file_name("evals.jsonl.gz", "All rows", &Dated::No, Format::Csv),
        "evals-all-rows.csv"
    );
    assert_eq!(
        file_name("Q3.CSV.GZ", "b", &Dated::No, Format::Jsonl),
        "q3-b.jsonl"
    );
    assert_eq!(
        file_name("--x--.csv", " -- ", &Dated::No, Format::Csv),
        "x.csv"
    );
    // No stem but an extension, and a dot file.
    assert_eq!(
        file_name(".csv", "All rows", &Dated::No, Format::Csv),
        "csv-all-rows.csv"
    );
    assert_eq!(
        file_name("...", "..", &Dated::No, Format::Csv),
        "export.csv"
    );
    // Letters beyond ASCII kept, in lower case.
    assert_eq!(
        file_name("Éclair.csv", "Ünits", &Dated::No, Format::Csv),
        "éclair-ünits.csv"
    );
    // Cut at 120 characters, the extension among them, no `-` left at the cut.
    let long = file_name(&"a".repeat(200), "b", &Dated::No, Format::Parquet);
    assert_eq!(long.chars().count(), NAME_MOST);
    assert!(long.ends_with("a.parquet"));
    let cut = file_name(
        &format!("{}-b", "a".repeat(115)),
        "c",
        &Dated::No,
        Format::Csv,
    );
    assert_eq!(cut, format!("{}.csv", "a".repeat(115)));
    // And at a file system's bytes: 120 of a letter of three bytes would
    // be 360, past the 255 most file systems name.
    let wide = file_name(&"日".repeat(200), "b", &Dated::No, Format::Parquet);
    assert!(wide.len() <= NAME_BYTES, "{} bytes", wide.len());
    assert!(wide.ends_with("日.parquet"), "{wide}");
    assert_eq!(
        wide.chars().count(),
        (NAME_BYTES - ".parquet".len()) / 3 + ".parquet".len()
    );
}

#[test]
fn the_pages_room_is_read_by_its_keys() {
    assert_eq!(
        RoomAnswer::read(r#"{"free":5000000,"kept":1200}"#),
        Ok(Storage::Room {
            free: 5_000_000,
            kept: 1_200
        })
    );
    // A key renamed, missing, or added is no answer, never 0 bytes free.
    assert!(RoomAnswer::read(r#"{"freeBytes":5000000,"kept":1200}"#).is_err());
    assert!(RoomAnswer::read(r#"{"kept":1200}"#).is_err());
    assert!(RoomAnswer::read(r#"{"free":5,"kept":1,"quota":9}"#).is_err());
    assert!(RoomAnswer::read(r#"{"free":"5","kept":1}"#).is_err());
}

#[test]
fn sizes_are_about_to_two_figures() {
    assert_eq!(size(0), "0 B");
    assert_eq!(size(999), "999 B");
    assert_eq!(size(1_000), "1 kB");
    assert_eq!(size(8_049_000), "8 MB");
    assert_eq!(size(8_150_000), "8.2 MB");
    assert_eq!(size(20_600_000), "21 MB");
    assert_eq!(size(479_000_000), "480 MB");
    assert_eq!(size(999_600_000), "1 GB");
    assert_eq!(size(1_234_000_000), "1.2 GB");
    assert_eq!(about(8_100_000), "about 8.1 MB");
}

#[test]
fn the_spreadsheet_line_turns_at_its_rows() {
    // The header is a row of the sheet.
    assert_eq!(
        spreadsheet_line(SPREADSHEET_ROWS - 1),
        "A spreadsheet opens it"
    );
    assert_eq!(
        spreadsheet_line(SPREADSHEET_ROWS),
        "More rows than a spreadsheet opens"
    );
}

#[test]
fn a_csvs_estimate_is_its_samples_bytes_a_row() {
    let sample = Sample {
        rows: 2048,
        bytes: 204_800,
    };
    assert_eq!(sample.csv_bytes(40, 29_118), 40 + 2_911_800);
    // A view with no rows: its header alone.
    assert_eq!(Sample { rows: 0, bytes: 0 }.csv_bytes(40, 0), 40);
    // Fewer rows than the sample: those rows.
    assert_eq!(
        Sample {
            rows: 10,
            bytes: 300
        }
        .csv_bytes(5, 10),
        305
    );
}

#[test]
fn the_sample_reads_two_vectors_of_the_view_as_text() {
    let columns = vec![text_column("a", "a"), text_column("b", "B")];
    let sql = csv_sample_sql("W", &columns);
    assert!(
        sql.ends_with("FROM (SELECT * FROM (W) LIMIT 2048)"),
        "{sql}"
    );
    assert!(sql.contains("CAST(\"a\" AS VARCHAR)") && sql.contains("CAST(\"b\" AS VARCHAR)"));
    assert!(sql.contains("+ 2), 0)::BIGINT AS bytes"), "{sql}");
    // The header: names, quotes where DuckDB would, commas, a line end.
    assert_eq!(header_bytes(&columns), 1 + 1 + 2);
    let quoted = vec![text_column("x", "a,\"b\"")];
    assert_eq!(header_bytes(&quoted), 5 + 2 + 2 + 1);
}

#[test]
fn a_parquet_files_estimate_is_its_kept_columns_by_the_share_of_rows() {
    let sql = footer_sql("tycho/file-1.parquet");
    assert!(
        sql.starts_with(
            "SELECT path_in_schema AS name, sum(total_compressed_size)::BIGINT AS bytes, "
        ) && sql
            .ends_with("FROM parquet_metadata('tycho/file-1.parquet'))) GROUP BY path_in_schema"),
        "{sql}"
    );
    // Another program's chunk is cut into pages of 1 MiB; DuckDB's isn't.
    assert!(
        sql.contains(
            "LIKE 'DuckDB%' THEN greatest(total_uncompressed_size, coalesce(fixed_bytes, 0)) \
             ELSE least(total_uncompressed_size, 1048576) END)::BIGINT AS page"
        ),
        "{sql}"
    );
    let leaf = |path: &str, bytes| Leaf {
        path: path.into(),
        bytes,
        ..Leaf::default()
    };
    let footer = Footer(vec![
        leaf("name", 600),
        leaf("mass_kg", 400),
        leaf("orbit", 1000),
        leaf("pos, x", 50),
        leaf("pos, y", 50),
        leaf("position", 7),
        leaf("name.first", 30),
        leaf("pos, z", 3),
    ]);
    // `pos, z` is a column of its own, named so, beside `pos`'s leaves.
    let names = [
        "name",
        "mass_kg",
        "orbit",
        "pos",
        "position",
        "name.first",
        "pos, z",
    ];
    assert_eq!(
        footer.parquet_bytes(&["name", "mass_kg"], &names, 50, 100),
        500
    );
    // A nested column is its leaves, and never a column that starts alike.
    assert_eq!(footer.parquet_bytes(&["pos"], &names, 100, 100), 100);
    assert_eq!(footer.parquet_bytes(&["pos, z"], &names, 100, 100), 3);
    assert_eq!(footer.parquet_bytes(&["name.first"], &names, 100, 100), 30);
    assert_eq!(footer.parquet_bytes(&["name"], &names, 0, 0), 0);
}

#[test]
fn a_footers_answer_is_read_by_its_columns_names() {
    use arrow::array::{ArrayRef, Int64Array, StringArray};
    use arrow::ipc::writer::StreamWriter;
    use arrow::record_batch::RecordBatch;
    use std::sync::Arc;

    let counts = |values: [i64; 2]| Arc::new(Int64Array::from(values.to_vec())) as ArrayRef;
    // In another order than it's asked in: each is found by its name.
    let batch = RecordBatch::try_from_iter([
        ("page", counts([50, 60])),
        ("mean", counts([40, 41])),
        ("held", counts([30, 31])),
        ("items", counts([20, 21])),
        ("bytes", counts([10, 11])),
        (
            "name",
            Arc::new(StringArray::from(vec!["id", "tags, list"])) as ArrayRef,
        ),
    ])
    .unwrap();
    let mut out = Vec::new();
    let mut writer = StreamWriter::try_new(&mut out, &batch.schema()).unwrap();
    writer.write(&batch).unwrap();
    writer.finish().unwrap();
    drop(writer);
    let read = Footer::read(&seiza_duckdb::arrow::decode(out).unwrap()).unwrap();
    let leaf = |path: &str, [bytes, items, held, mean, page]: [u64; 5]| Leaf {
        path: path.into(),
        bytes,
        items,
        held,
        mean,
        page,
    };
    assert_eq!(
        read,
        Footer(vec![
            leaf("id", [10, 20, 30, 40, 50]),
            leaf("tags, list", [11, 21, 31, 41, 60]),
        ])
    );
}

#[test]
fn a_footers_row_is_its_kept_columns_values_a_lists_counted() {
    let leaf = |path: &str, items, held| Leaf {
        path: path.into(),
        bytes: 1,
        items,
        held,
        mean: held / 2,
        page: held * 10,
    };
    // `embeddings.parquet`'s: 768 floats a row, and a column left out.
    let footer = Footer(vec![
        leaf("id", 1, 8),
        leaf("embedding, list, element", 768, 3_072),
        leaf("note", 1, 450),
    ]);
    let names = ["id", "embedding", "note"];
    assert_eq!(
        footer.row(&["id", "embedding"], &names),
        crate::peak::Row {
            bytes: 3_080,
            items: 768
        }
    );
    // A sort's copy goes by the file's average, of the columns asked.
    assert_eq!(footer.mean(&["embedding", "note"], &names), 1_536 + 225);
    // A workbook's query holds the columns asked's pages, and no other's.
    assert_eq!(footer.pages(&["id", "embedding"], &names), 80 + 30_720);
}

#[test]
fn room_is_the_estimate_against_whats_free_or_the_cap() {
    let free = |free, kept| Storage::Room { free, kept };
    assert_eq!(room(Estimate::Bytes(10), free(10, 0)), Room::Fits);
    assert_eq!(
        room(Estimate::Bytes(11), free(10, 0)),
        Room::NoRoom {
            needs: 11,
            free: 10
        }
    );
    // A kept copy counts as free: the export removes it first.
    assert_eq!(room(Estimate::Bytes(11), free(10, 5)), Room::Fits);
    // A Parquet file from a CSV is judged on the CSV's estimate.
    assert_eq!(
        room(Estimate::Unknown { csv: 20 }, free(15, 0)),
        Room::NoRoom {
            needs: 20,
            free: 15
        }
    );
    // No storage: the cap, on the estimate.
    assert_eq!(room(Estimate::Bytes(MEMORY_CAP), Storage::None), Room::Fits);
    assert_eq!(
        room(Estimate::Bytes(MEMORY_CAP + 1), Storage::None),
        Room::OverCap {
            needs: MEMORY_CAP + 1
        }
    );
    assert_eq!(
        room(
            Estimate::Unknown {
                csv: MEMORY_CAP + 1
            },
            Storage::None
        ),
        Room::OverCap {
            needs: MEMORY_CAP + 1
        }
    );
    assert_eq!(
        Room::NoRoom {
            needs: 8_100_000,
            free: 2_000_000
        }
        .refusal()
        .unwrap(),
        "Needs about 8.1 MB and the browser's storage has 2 MB free"
    );
    assert_eq!(
        Room::OverCap { needs: 180_000_000 }.refusal().unwrap(),
        "A private window keeps no files, and a file built in memory is kept under 100 MB: this one is about 180 MB"
    );
    assert!(Room::Fits.refusal().is_none());
    // The bar's whole where a size isn't known, and the words.
    assert_eq!(Estimate::Unknown { csv: 50 }.bar(), 10);
    assert_eq!(Estimate::Unknown { csv: 50 }.words(), None);
    assert_eq!(
        Estimate::Bytes(8_100_000).words().as_deref(),
        Some("about 8.1 MB")
    );
}

/// A workbook of several sheets names an export after the sheet too.
#[test]
fn an_export_is_named_after_its_sheet_where_there_are_several() {
    let name = |sheet| {
        let after = named_after("Sales-2026.xlsx", sheet);
        file_name(&after, "All rows", &Dated::No, Format::Csv)
    };
    assert_eq!(name(None), "sales-2026-all-rows.csv");
    assert_eq!(name(Some("Orders")), "sales-2026-orders-all-rows.csv");
    // Its own dots, and what a file's name can't hold.
    assert_eq!(name(Some("v1.2 / Q3\n")), "sales-2026-v1.2-q3-all-rows.csv");
    assert_eq!(named_after("book", Some("A")), "book A.xlsx");
}

/// The file's columns an export's values come of: those drawn, or a
/// grouping's keys, its spread, and what it summarizes, each once.
#[test]
fn an_exports_sources_are_the_files_columns_it_holds() {
    let mut view = rows_view();
    view.hide(1).unwrap();
    assert_eq!(sources(&view), ["name", "mass_kg", "orbit"]);
    let read = |text| crate::group::Summary::read(text).unwrap();
    let mut grouping = pivot();
    assert_eq!(sources(&grouped(grouping.clone())), ["name", "orbit"]);
    grouping.across = None;
    grouping.summaries = vec![
        read("sum(mass_kg)"),
        read("max(mass_kg)"),
        crate::group::Summary::Count,
    ];
    assert_eq!(sources(&grouped(grouping)), ["name", "mass_kg"]);
}

/// A sheet's SQL is over a Parquet file the visitor exports first, which the
/// comment above it says, on lines of its own whatever the sheet is called.
#[test]
fn a_sheets_sql_reads_the_parquet_file_its_comment_says_to_export() {
    let sheet = Controller::of_file(source(SourceKind::Xlsx, "Sales 2026.xlsx"), &file());
    let read = FileRead::sheet("Sales 2026.xlsx", "Orders", false);
    assert_eq!(
        as_sql(&sheet, &file(), &read).unwrap(),
        "-- This reads a Parquet file of the sheet \"Orders\" of \"Sales 2026.xlsx\", which you export first.\n\
         -- In Tycho: New view of all rows, then Export as Parquet. Name that file sales-2026-orders.parquet.\n\
         SELECT \"name\", \"launch_date\", \"mass_kg\", \"orbit\" FROM read_parquet('sales-2026-orders.parquet')"
    );
    // A line end, or anything else, in a name never ends the comment.
    for odd in [
        "A\nSELECT 1; --",
        "A\r\nB",
        "A\u{2028}B",
        "*/ B",
        "x'); DROP",
    ] {
        let read = FileRead::sheet("b.xlsx", odd, true);
        let sql = as_sql(&sheet, &file(), &read).unwrap();
        let lines: Vec<&str> = sql.split(['\n', '\r', '\u{2028}']).collect();
        assert_eq!(lines.len(), 4, "{sql}");
        assert!(
            lines[..3].iter().all(|line| line.starts_with("-- ")),
            "{sql}"
        );
        assert_eq!(
            lines[2],
            "-- Tycho read only part of this sheet, so that file holds the rows it read."
        );
        assert!(lines[3].starts_with("SELECT \"name\""), "{sql}");
    }
}

#[test]
fn the_view_as_sql_reads_the_file_by_its_name() {
    // The file's rows, filtered and sorted, a column hidden.
    let mut view = rows_view();
    view.add_filter(eq("orbit", "LEO")).unwrap();
    view.set_sort(Some((2, crate::filter::Direction::Desc)));
    view.hide(1).unwrap();
    assert_eq!(
        as_sql(&view, &file(), &FileRead::Parquet).unwrap(),
        format!(
            "SELECT \"name\", \"mass_kg\", \"orbit\" FROM read_parquet('gcat.parquet') WHERE {} \
             ORDER BY isnan(\"mass_kg\") NULLS LAST, \"mass_kg\" DESC NULLS LAST",
            view.where_sql().unwrap().unwrap()
        )
    );
    // A CSV with its options as Tycho ended with them.
    let csv = Controller::of_file(source(SourceKind::Csv, "it's.csv"), &file());
    assert_eq!(
        as_sql(
            &csv,
            &file(),
            &FileRead::Csv {
                read: csv_read("OPTIONS"),
                unzipped: None,
            }
        )
        .unwrap(),
        "SELECT \"name\", \"launch_date\", \"mass_kg\", \"orbit\" FROM read_csv('it''s.csv', OPTIONS)"
    );
    // One whose quoted empty fields need its casts: DuckDB reads the file as
    // text, and the view reads that.
    assert_eq!(
        as_sql(
            &csv,
            &file(),
            &FileRead::Csv {
                read: crate::read::Copied {
                    options: "OPTIONS".into(),
                    star: Some("STAR".into()),
                },
                unzipped: None,
            }
        )
        .unwrap(),
        "SELECT \"name\", \"launch_date\", \"mass_kg\", \"orbit\" \
         FROM (SELECT STAR FROM read_csv('it''s.csv', OPTIONS))"
    );
    // A JSON Lines file with its columns as Tycho ended with them.
    let jsonl = Controller::of_file(source(SourceKind::Jsonl, "evals.jsonl"), &file());
    let columns = vec![crate::jsonl::Column {
        name: "mass_kg".into(),
        data_type: "DOUBLE".into(),
        read: crate::jsonl::Read::Decimal,
        words: false,
        words_alone: false,
        earlier: Vec::new(),
    }];
    assert_eq!(
        as_sql(
            &jsonl,
            &file(),
            &FileRead::Jsonl {
                columns: columns.clone(),
                marked: false,
                unzipped: None,
            }
        )
        .unwrap(),
        format!(
            "SELECT \"name\", \"launch_date\", \"mass_kg\", \"orbit\" FROM {}",
            crate::jsonl::copied_sql("evals.jsonl", &columns, "")
        )
    );
    // One that starts with a byte-order mark, which DuckDB's JSON reader
    // refuses where the load reads past it: said in a line before.
    let marked = FileRead::Jsonl {
        columns,
        marked: true,
        unzipped: None,
    };
    assert!(
        as_sql(&jsonl, &file(), &marked)
            .unwrap()
            .starts_with(&format!("{}\nSELECT ", crate::jsonl::MARK_NOTE))
    );
}

/// A file that was unzipped and kept its `.gz`, which DuckDB would try to
/// unzip: each reader told not to, a grouping's too.
#[test]
fn a_plain_file_named_gz_is_read_as_it_is() {
    let csv = FileRead::Csv {
        read: csv_read("header = true"),
        unzipped: None,
    };
    let sql = |name: &str| {
        let view = Controller::of_file(source(SourceKind::Csv, name), &file());
        as_sql(&view, &file(), &csv).unwrap()
    };
    for name in ["rows.csv.gz", "rows.csv.GZ"] {
        assert!(
            sql(name).ends_with(&format!(
                "FROM read_csv('{name}', header = true, compression = 'uncompressed')"
            )),
            "{}",
            sql(name)
        );
    }
    assert!(!sql("rows.csv").contains("compression"));
    let view = Controller::of_file(source(SourceKind::Jsonl, "evals.jsonl.gz"), &file());
    let read = FileRead::Jsonl {
        columns: vec![crate::jsonl::Column {
            name: "mass_kg".into(),
            data_type: "DOUBLE".into(),
            read: crate::jsonl::Read::Decimal,
            words: false,
            words_alone: false,
            earlier: Vec::new(),
        }],
        marked: false,
        unzipped: None,
    };
    let sql = as_sql(&view, &file(), &read).unwrap();
    assert!(sql.ends_with("}, compression = 'uncompressed'))"), "{sql}");
}

/// A compressed file's SQL names it as it is: DuckDB unzips it by a
/// lower-case `.gz`, any other name is told to it, and zeros it refuses are
/// said in a line above.
#[test]
fn a_compressed_file_is_named_as_it_is() {
    let sql = |name: &str, zeros: bool| {
        let unzipped = Some(crate::chunked::Unzipped { bytes: 9.0, zeros });
        let view = Controller::of_file(source(SourceKind::Csv, name), &file());
        let csv = FileRead::Csv {
            read: csv_read("header = true"),
            unzipped,
        };
        let csv = as_sql(&view, &file(), &csv).unwrap();
        let view = Controller::of_file(source(SourceKind::Jsonl, name), &file());
        let jsonl = FileRead::Jsonl {
            columns: Vec::new(),
            marked: false,
            unzipped,
        };
        [csv, as_sql(&view, &file(), &jsonl).unwrap()]
    };
    for sql in sql("rows.gz", false) {
        assert!(!sql.contains("compression"), "{sql}");
        assert!(sql.starts_with("SELECT "), "{sql}");
    }
    for name in ["rows.jsonl", "ROWS.GZ"] {
        for sql in sql(name, false) {
            assert!(sql.contains(", compression = 'gzip')"), "{sql}");
        }
    }
    for sql in sql("rows.gz", true) {
        assert!(sql.starts_with(&format!("{ZEROS_NOTE}\nSELECT ")), "{sql}");
    }
}

#[test]
fn a_grouped_view_as_sql_is_its_grouping_then_its_filters_and_order() {
    let grouping = Grouping::new(
        vec![Key::by("launch_date", Period::Year)],
        Vec::new(),
        vec![eq("orbit", "LEO")],
    );
    let scan = crate::profile::Scan::parquet("gcat.parquet", 100);
    let inner = grouping.sql(scan, &file()).unwrap();
    let mut view = grouped(grouping);
    // Opened sorted by its count: the stored order alone.
    assert_eq!(
        as_sql(&view, &file(), &FileRead::Parquet).unwrap(),
        format!(
            "SELECT \"launch_date (year)\", \"count\", \"share\" FROM ({inner}) \
             ORDER BY \"count\" DESC NULLS LAST, \"launch_date (year)\" NULLS LAST"
        )
    );
    // Filtered and sorted by its key: the stored order breaks the ties.
    view.add_filter(gt("count", 10)).unwrap();
    view.set_sort(Some((0, crate::filter::Direction::Asc)));
    let sql = as_sql(&view, &file(), &FileRead::Parquet).unwrap();
    assert!(
        sql.ends_with(&format!(
            "FROM ({inner}) WHERE {} ORDER BY \"launch_date (year)\" ASC NULLS LAST, \"count\" DESC",
            view.where_sql().unwrap().unwrap()
        )),
        "{sql}"
    );
}

/// Its table holds an interval's text: sorted by length, exported as text.
#[test]
fn a_grouping_by_an_interval_sorts_it_by_length() {
    use crate::filter::{Direction, Sorted};
    let file = [ColumnInfo::new("span", "INTERVAL")];
    let grouping = Grouping::new(vec![Key::column("span")], Vec::new(), Vec::<Filter>::new());
    let of = grouping.columns(&file).unwrap();
    assert_eq!(of[0].data_type, "INTERVAL");
    let source = || source(SourceKind::Parquet, "spans.parquet");
    let mut view = Controller::made_of(source(), &of, Of::Grouping(grouping));
    assert_eq!(view.sorted_as(0), Sorted::Intervals);
    assert_eq!(columns(&view)[0].data_type, "VARCHAR");
    view.set_sort(Some((0, Direction::Asc)));
    let sql = as_sql(&view, &file, &FileRead::Parquet).unwrap();
    assert!(
        sql.ends_with(
            "ORDER BY TRY_CAST(\"span\" AS INTERVAL) ASC NULLS LAST, \"count\" DESC, \
             \"span\" NULLS LAST"
        ),
        "{sql}"
    );
    // The file's own column holds intervals.
    let view = Controller::of_file(source(), &file);
    assert_eq!(view.sorted_as(0), Sorted::Plain);
}

#[test]
fn a_pivot_as_sql_names_its_cells_by_their_headers() {
    let grouping = pivot();
    let scan = crate::profile::Scan::parquet("gcat.parquet", 100);
    let inner = grouping.sql(scan, &file()).unwrap();
    let view = grouped(grouping);
    let sql = as_sql(&view, &file(), &FileRead::Parquet).unwrap();
    assert_eq!(
        sql,
        format!(
            "SELECT \"name\", \"count\", \"c0\" AS \"LEO\", \"c1\" AS \"\"\"\"\"\", \
             \"c2\" AS \"\"\"name\"\"\", \"c3\" AS \"NULL\", \"c4\" AS \"Other\" FROM ({inner}) \
             ORDER BY \"count\" DESC NULLS LAST, \"name\" NULLS LAST"
        )
    );
    assert!(
        inner.contains("FILTER"),
        "a cell an aggregate with FILTER: {inner}"
    );
}

#[test]
fn a_sort_by_a_name_another_column_is_headed_reads_through_the_relation() {
    // Spread values `c1` and `c0`: `c0` is headed "c1", so a bare
    // `ORDER BY "c1"` would bind to that alias and sort by `c0`.
    let grouping = Grouping {
        across: Some(
            Across::carried(
                "orbit",
                None,
                vec![Value::Text("c1".into()), Value::Text("c0".into())],
            )
            .unwrap(),
        ),
        ..Grouping::new(vec![Key::column("name")], Vec::new(), Vec::<Filter>::new())
    };
    let scan = crate::profile::Scan::parquet("gcat.parquet", 100);
    let inner = grouping.sql(scan, &file()).unwrap();
    let mut view = grouped(grouping);
    let headed = columns(&view);
    assert_eq!((&*headed[2].sql, &*headed[2].label), ("c0", "c1"));
    assert_eq!((&*headed[3].sql, &*headed[3].label), ("c1", "c0"));
    view.set_sort(Some((3, crate::filter::Direction::Desc)));
    let sql = as_sql(&view, &file(), &FileRead::Parquet).unwrap();
    assert!(
        sql.ends_with(&format!(
            "FROM ({inner}) AS v ORDER BY v.\"c1\" DESC NULLS LAST, v.\"count\" DESC, v.\"name\" NULLS LAST"
        )),
        "{sql}"
    );
    // A view whose names shadow nothing reads bare.
    let plain = as_sql(&grouped(pivot()), &file(), &FileRead::Parquet).unwrap();
    assert!(!plain.contains(" AS v "), "{plain}");
}

#[test]
fn every_rows_view_as_sql_keeps_its_groups_rows() {
    let grouping = Grouping::new(vec![Key::column("orbit")], Vec::new(), Vec::<Filter>::new());
    let grouped: crate::filter::Filters = vec![gt("count", 5)].into();
    let condition = grouping
        .all_rows_sql(
            crate::profile::Scan::parquet("gcat.parquet", 100),
            &file(),
            &grouped,
        )
        .unwrap();
    let mut view = Controller::made_of(
        source(SourceKind::Parquet, "gcat.parquet"),
        &file(),
        Of::AllRows {
            grouping,
            filters: grouped,
        },
    );
    assert_eq!(
        as_sql(&view, &file(), &FileRead::Parquet).unwrap(),
        format!(
            "SELECT \"name\", \"launch_date\", \"mass_kg\", \"orbit\" FROM read_parquet('gcat.parquet') \
             WHERE {condition}"
        )
    );
    view.add_filter(eq("name", "x")).unwrap();
    let own = view.where_sql().unwrap().unwrap();
    assert!(
        as_sql(&view, &file(), &FileRead::Parquet)
            .unwrap()
            .ends_with(&format!("WHERE ({own}) AND {condition}"))
    );
}

#[test]
fn duplicates_as_sql_keeps_its_repeated_groups() {
    let (grouping, repeated) =
        crate::group::duplicates(&["name".into()], crate::filter::Filters::new(), &file()).unwrap();
    let scan = crate::profile::Scan::parquet("gcat.parquet", 100);
    let inner = grouping.sql(scan, &file()).unwrap();
    let mut view = grouped(grouping);
    view.add_filter(repeated).unwrap();
    let sql = as_sql(&view, &file(), &FileRead::Parquet).unwrap();
    assert_eq!(
        sql,
        format!(
            "SELECT \"name\", \"count\" FROM ({inner}) WHERE {} \
             ORDER BY \"count\" DESC NULLS LAST, \"name\" NULLS LAST",
            view.where_sql().unwrap().unwrap()
        )
    );
}

#[test]
fn a_view_it_cant_express_is_refused_with_the_reason() {
    // A pivot whose values aren't read: nothing to write its columns of.
    let grouping = Grouping {
        across: Some(Across::new("orbit", None)),
        ..Grouping::new(vec![Key::column("name")], Vec::new(), Vec::<Filter>::new())
    };
    let columns = grouping.columns(&file()).unwrap();
    let view = Controller::made_of(
        source(SourceKind::Parquet, "gcat.parquet"),
        &columns,
        Of::Grouping(grouping),
    );
    let refused = as_sql(&view, &file(), &FileRead::Parquet).unwrap_err();
    assert!(!refused.0.is_empty());
}

#[test]
fn a_writes_words_go_in_its_wholes_unit() {
    let whole = Estimate::Bytes(8_000_000);
    assert_eq!(progress_words(3_400_000, whole), "3.4 of about 8 MB");
    assert_eq!(progress_words(0, whole), "0 of about 8 MB");
    assert_eq!(progress_words(12_345_678, whole), "12 of about 8 MB");
    assert_eq!(
        progress_words(480_000, Estimate::Bytes(1_200_000_000)),
        "0 of about 1.2 GB"
    );
    assert_eq!(
        progress_words(3_400_000, Estimate::Unknown { csv: 10 }),
        "3.4 MB so far"
    );
    assert_eq!(
        progress_words(512, Estimate::Bytes(900)),
        "512 of about 900 B"
    );
    assert_eq!(task_label("a.csv"), "Writing a.csv");
    assert_eq!(task_noun("a.csv"), "the export of a.csv");
    assert_eq!(
        task_reads("a.csv", Some(3_400_000), Some(whole)),
        "3.4 of about 8 MB"
    );
    assert_eq!(
        task_reads("a.csv", None, Some(whole)),
        "Writes a.csv in memory · about 8 MB"
    );
}

#[test]
fn an_exports_entry_says_each_turn() {
    let name = "gcat-all-rows.csv".to_owned();
    let writing = Said::Writing {
        name: name.clone(),
        done: Some(3_400_000),
        estimate: Some(Estimate::Bytes(8_000_000)),
    };
    assert_eq!(
        writing.words(),
        r#"Writing "gcat-all-rows.csv" · 3.4 of about 8 MB"#
    );
    assert_eq!(
        writing.news().as_deref(),
        Some("Writing gcat-all-rows.csv.")
    );
    let downloaded = Said::Sent {
        name: name.clone(),
        bytes: 8_100_000,
        copy: Copy::Kept,
        texts: Texts::None,
        emptied: Vec::new(),
    };
    assert_eq!(
        downloaded.words(),
        r#"Sent "gcat-all-rows.csv" to your downloads · 8.1 MB"#
    );
    let gone = Said::Sent {
        name: name.clone(),
        bytes: 8_100_000,
        copy: Copy::Gone,
        texts: Texts::None,
        emptied: Vec::new(),
    };
    assert_eq!(
        gone.words(),
        r#"Sent "gcat-all-rows.csv" to your downloads · 8.1 MB. The copy for Save again is no longer kept."#
    );
    let picked = Said::Saved {
        name,
        to: Saved::Picked("launches.csv".into()),
        bytes: 8_100_000,
        copy: Copy::None,
        texts: Texts::None,
        emptied: Vec::new(),
    };
    assert_eq!(picked.words(), r#"Saved "launches.csv" · 8.1 MB"#);
    assert_eq!(Said::Stopped.words(), "Stopped. Nothing was saved.");
    assert_eq!(
        Said::Failed {
            name: "gcat-all-rows.csv".into(),
            why: "DuckDB stopped.".into(),
        }
        .words(),
        r#"Couldn't write "gcat-all-rows.csv": DuckDB stopped. Nothing was saved."#
    );
    assert_eq!(
        Said::Waiting {
            name: "a.csv".into()
        }
        .news(),
        None
    );
}

#[test]
fn a_downloads_name_ends_in_its_time_and_is_never_given_twice() {
    let when = stamp([2026, 1, 5], [9, 3, 7]);
    assert_eq!(when, "2026-01-05-090307");
    let name = |taken: &[&str]| {
        download_name("gcat.parquet", "All rows", &when, Format::Csv, |name| {
            taken.contains(&name)
        })
    };
    let first = "gcat-all-rows-2026-01-05-090307.csv";
    let second = "gcat-all-rows-2026-01-05-090307-2.csv";
    assert_eq!(name(&[]), first);
    // Asked again within the second, twice.
    assert_eq!(name(&[first]), second);
    assert_eq!(
        name(&[first, second]),
        "gcat-all-rows-2026-01-05-090307-3.csv"
    );
    // Before the press, its time isn't known.
    assert_eq!(
        file_name("gcat.parquet", "All rows", &Dated::Later, Format::Csv),
        "gcat-all-rows-[date and time].csv"
    );
    // A long name is cut, its time never, alike before the press and at it.
    for long in ["a".repeat(200), "日".repeat(200)] {
        let at = download_name(&long, "b", &when, Format::Parquet, |_| false);
        assert!(at.chars().count() <= NAME_MOST && at.len() <= NAME_BYTES);
        let stem = at.strip_suffix(&format!("-{when}.parquet")).unwrap();
        assert_eq!(
            file_name(&long, "b", &Dated::Later, Format::Parquet),
            format!("{stem}-{WHEN}.parquet")
        );
        let again = download_name(&long, "b", &when, Format::Parquet, |name| name == at);
        assert!(again.ends_with(&format!("-{when}-2.parquet")));
        assert!(again.chars().count() <= NAME_MOST && again.len() <= NAME_BYTES);
    }
}

/// The room is read as the first export is pressed: until then the bar
/// takes a browser with a save dialog to have storage, and names no time.
#[test]
fn the_words_before_the_press_take_the_downloads_name() {
    for file in ["gcat.parquet".to_owned(), "a".repeat(200)] {
        let name = download_name(&file, "All rows", "2026-01-05-090307", Format::Csv, |_| {
            false
        });
        for dated in [Dated::Later, Dated::No] {
            let before = file_name(&file, "All rows", &dated, Format::Csv);
            assert_eq!(
                words_named(
                    &format!("Saves {before} · 21 MB"),
                    &file,
                    "All rows",
                    &name,
                    Format::Csv
                ),
                format!("Saves {name} · 21 MB")
            );
        }
        assert_eq!(
            words_named("Saves it", &file, "All rows", &name, Format::Csv),
            "Saves it"
        );
    }
}

#[test]
fn a_jsonl_file_whose_keys_differ_only_by_case_is_said_not_to_open_again() {
    let across = |values: &[&str]| {
        grouped(Grouping {
            across: Some(
                Across::carried(
                    "orbit",
                    None,
                    values
                        .iter()
                        .map(|&value| Value::Text(value.into()))
                        .collect(),
                )
                .unwrap(),
            ),
            ..Grouping::new(vec![Key::column("name")], Vec::new(), Vec::<Filter>::new())
        })
    };
    let twins = across(&["NY", "LA", "ny"]);
    let note = "Tycho can't open it again: \"NY\" and \"ny\" differ only by case. It opens the CSV and the Parquet file";
    assert_eq!(not_reopened(&twins, Format::Jsonl).as_deref(), Some(note));
    assert_eq!(not_reopened(&twins, Format::Csv), None);
    assert_eq!(not_reopened(&twins, Format::Parquet), None);
    // One of the two hidden, and names DuckDB keeps apart: nothing to say.
    let mut one = twins.clone();
    let ny = columns(&twins)
        .iter()
        .position(|column| column.label == "ny")
        .unwrap();
    one.hide(ny).unwrap();
    assert_eq!(not_reopened(&one, Format::Jsonl), None);
    assert_eq!(not_reopened(&across(&["É", "é"]), Format::Jsonl), None);
    assert_eq!(not_reopened(&rows_view(), Format::Jsonl), None);
    // Its item says it in the menu's line and among the panel's facts.
    let said = item(
        "x.jsonl".into(),
        Format::Jsonl,
        Some(3),
        None,
        None,
        Shape::default(),
        None,
    )
    .noted(not_reopened(&twins, Format::Jsonl));
    assert_eq!(
        said.line,
        format!("3 rows · One object on each line · {note}")
    );
    assert_eq!(said.facts.last().map(String::as_str), Some(note));
}

#[test]
fn a_menu_item_says_its_rows_size_and_refusal() {
    let csv = item(
        "gcat-all-rows.csv".into(),
        Format::Csv,
        Some(29_118),
        Some(Estimate::Bytes(8_000_000)),
        Some(Room::Fits),
        Shape::default(),
        None,
    );
    assert_eq!(
        csv.line,
        "29,118 rows · about 8 MB · A spreadsheet opens it"
    );
    assert_eq!(csv.refused, None);
    let parquet = item(
        "x.parquet".into(),
        Format::Parquet,
        Some(SPREADSHEET_ROWS),
        Some(Estimate::Unknown { csv: 10 }),
        Some(room(
            Estimate::Unknown {
                csv: 2 * MEMORY_CAP,
            },
            Storage::None,
        )),
        Shape::default(),
        None,
    );
    assert_eq!(parquet.line, "1,048,576 rows · smaller than the CSV");
    assert!(
        parquet
            .refused
            .is_some_and(|why| why.starts_with("A private window"))
    );
    let big = item(
        "x.csv".into(),
        Format::Csv,
        Some(SPREADSHEET_ROWS),
        None,
        None,
        Shape::default(),
        None,
    );
    assert_eq!(
        big.line,
        "1,048,576 rows · More rows than a spreadsheet opens"
    );
}

#[test]
fn a_jsonl_item_says_what_a_line_is_and_when_its_size_is_measured() {
    let shape = Shape {
        shown: 6,
        total: 6,
        sorted: false,
        cut: true,
        ..Shape::default()
    };
    let of = |format, estimate, shape| {
        item(
            "x.jsonl".into(),
            format,
            Some(29_118),
            estimate,
            None,
            shape,
            None,
        )
    };
    let known = of(
        Format::Jsonl,
        Some(Estimate::Bytes(22_000_000)),
        Shape::default(),
    );
    assert_eq!(
        known.line,
        "29,118 rows · about 22 MB · One object on each line"
    );
    assert_eq!(known.facts[3], "About 22 MB · one object on each line");
    // Rows held with a value cut: no amount, rather than one too low.
    let cut = of(Format::Jsonl, None, shape);
    assert_eq!(
        cut.line,
        "29,118 rows · its size is measured when you export · One object on each line"
    );
    assert_eq!(
        cut.facts[3],
        "Its size is measured when you export · one object on each line"
    );
    // A CSV's is measured from the text a page holds: said as ever.
    assert_eq!(
        of(Format::Csv, None, shape).line,
        "29,118 rows · A spreadsheet opens it"
    );
}

#[test]
fn a_refusal_offers_the_smallest_other_format_that_fits() {
    use machine::Estimates;
    let free = |free| Storage::Room { free, kept: 0 };
    let bytes = |n| Some(Estimate::Bytes(n));
    let of = |csv, parquet, jsonl| Estimates {
        csv,
        parquet,
        jsonl,
        ..Estimates::default()
    };
    let known = of(bytes(300), bytes(100), bytes(500));
    assert_eq!(
        smallest_other(Format::Jsonl, None, 1, known, free(400)),
        Some((Format::Parquet, Estimate::Bytes(100)))
    );
    // Never itself, and the smallest though it's listed last.
    assert_eq!(
        smallest_other(
            Format::Parquet,
            None,
            1,
            of(bytes(300), bytes(100), bytes(200)),
            free(400)
        ),
        Some((Format::Jsonl, Estimate::Bytes(200)))
    );
    assert_eq!(
        smallest_other(Format::Jsonl, None, 1, known, free(50)),
        None
    );
    // A Parquet file of a size not known is judged on the CSV's, and goes
    // before the CSV.
    let unknown = Estimate::Unknown { csv: 300 };
    let known = of(bytes(300), Some(unknown), bytes(500));
    assert_eq!(
        smallest_other(Format::Jsonl, None, 1, known, free(400)),
        Some((Format::Parquet, unknown))
    );
    // One with no figure is never offered.
    assert_eq!(
        smallest_other(Format::Csv, None, 1, of(bytes(300), None, None), free(400)),
        None
    );
}

#[test]
fn a_refused_jsonl_file_names_the_format_that_fits() {
    let body = |switch| {
        let estimate = Estimate::Bytes(570_000_000);
        let storage = Storage::Room {
            free: 310_000_000,
            kept: 0,
        };
        item(
            "x.jsonl".into(),
            Format::Jsonl,
            Some(1_204_566),
            Some(estimate),
            Some(room(estimate, storage)),
            Shape::default(),
            switch,
        )
        .refusal
        .unwrap()
        .body
    };
    // Export 14.
    assert_eq!(
        body(Some((Format::Parquet, Estimate::Bytes(160_000_000)))),
        "The file is about 570 MB, and this browser has 310 MB free for Tycho. Filter the view, hide columns, or switch to Parquet (about 160 MB). To take all of it as JSONL, copy the view as SQL and run it in your own tool."
    );
    assert!(
        body(Some((
            Format::Parquet,
            Estimate::Unknown { csv: 300_000_000 }
        )))
        .contains("or switch to Parquet (smaller than the CSV).")
    );
}

#[test]
fn a_refused_item_opens_a_panel_with_its_facts_and_the_ways_around_it() {
    let shape = Shape {
        shown: 6,
        total: 6,
        sorted: true,
        cut: false,
        ..Shape::default()
    };
    // Over a private window's cap, both formats over it (Export 2 and 3).
    let csv = item(
        "support-replies-all-rows.csv".into(),
        Format::Csv,
        Some(1_204_566),
        Some(Estimate::Bytes(480_000_000)),
        Some(room(Estimate::Bytes(480_000_000), Storage::None)),
        shape,
        None,
    );
    assert_eq!(
        csv.facts,
        [
            "1,204,566 rows, in the order they're sorted here",
            "All 6 columns",
            "Values in full, not as rounded here",
            "About 480 MB · more rows than a spreadsheet opens",
        ]
    );
    let refusal = csv.refusal.unwrap();
    assert_eq!(
        refusal.line,
        "About 480 MB, over the 100 MB a private window can save. See the ways around it."
    );
    assert_eq!(refusal.title, "Too large to save from a private window");
    assert_eq!(
        refusal.body,
        "A private window gives Tycho nowhere to write a file, so it is built in memory, up to 100 MB. Open Tycho in a regular window to save all of it, or filter the view or hide columns. To take all of it as CSV, copy the view as SQL and run it in your own tool."
    );
    // No room, Parquet offered where it fits (Export 8).
    let csv = item(
        "x.csv".into(),
        Format::Csv,
        Some(1_204_566),
        Some(Estimate::Bytes(480_000_000)),
        Some(room(
            Estimate::Bytes(480_000_000),
            Storage::Room {
                free: 310_000_000,
                kept: 0,
            },
        )),
        Shape {
            shown: 5,
            total: 6,
            ..Shape::default()
        },
        Some((Format::Parquet, Estimate::Bytes(160_000_000))),
    );
    assert_eq!(csv.facts[0], "1,204,566 rows, in the order shown here");
    assert_eq!(csv.facts[1], "5 of 6 columns");
    let refusal = csv.refusal.unwrap();
    assert_eq!(refusal.title, "Not enough room in this browser's storage");
    assert_eq!(
        refusal.body,
        "The file is about 480 MB, and this browser has 310 MB free for Tycho. Filter the view, hide columns, or switch to Parquet (about 160 MB). To take all of it as CSV, copy the view as SQL and run it in your own tool."
    );
    assert_eq!(
        refusal.line,
        "About 480 MB, more than the 310 MB free in this browser's storage. See the ways around it."
    );
    // A Parquet file from a CSV, judged on the CSV's size.
    let parquet = item(
        "x.parquet".into(),
        Format::Parquet,
        Some(10),
        Some(Estimate::Unknown {
            csv: 2 * MEMORY_CAP,
        }),
        Some(room(
            Estimate::Unknown {
                csv: 2 * MEMORY_CAP,
            },
            Storage::None,
        )),
        shape,
        None,
    );
    assert_eq!(parquet.facts[3], "Smaller than the CSV");
    let no_room = item(
        "x.parquet".into(),
        Format::Parquet,
        Some(10),
        Some(Estimate::Unknown { csv: 200_000_000 }),
        Some(room(
            Estimate::Unknown { csv: 200_000_000 },
            Storage::Room {
                free: 150_000_000,
                kept: 0,
            },
        )),
        shape,
        None,
    );
    assert!(no_room.refusal.unwrap().body.starts_with(
        "Its size isn't known until it's written, so it's judged on the CSV's, about 200 MB, and this browser has 150 MB free for Tycho. Filter the view or hide columns."
    ));
    assert!(
        parquet
            .refusal
            .unwrap()
            .line
            .starts_with("Judged on the CSV's size, about 200 MB, over")
    );
    // One that fits has no refusal.
    assert_eq!(
        item(
            "a.csv".into(),
            Format::Csv,
            Some(1),
            Some(Estimate::Bytes(10)),
            Some(Room::Fits),
            shape,
            None
        )
        .refusal,
        None
    );
}

#[test]
fn an_exports_end_is_said_in_the_notice_but_for_a_stop() {
    let saved = Said::Sent {
        name: "gcat-all-rows.csv".into(),
        bytes: 20_606_496,
        copy: Copy::Kept,
        texts: Texts::None,
        emptied: Vec::new(),
    };
    assert_eq!(
        saved.notice().as_deref(),
        Some(r#"Sent "gcat-all-rows.csv" to your downloads · 21 MB"#)
    );
    let picked = Said::Saved {
        name: "gcat-all-rows.csv".into(),
        to: Saved::Picked("launches.csv".into()),
        bytes: 1_200,
        copy: Copy::None,
        texts: Texts::None,
        emptied: Vec::new(),
    };
    assert_eq!(
        picked.notice().as_deref(),
        Some(r#"Saved "launches.csv" · 1.2 kB"#)
    );
    assert_eq!(
        Said::Failed {
            name: "gcat-all-rows.csv".into(),
            why: "DuckDB stopped.".into(),
        }
        .notice()
        .as_deref(),
        Some(r#"Couldn't write "gcat-all-rows.csv": DuckDB stopped. Nothing was saved."#)
    );
    assert_eq!(Said::Stopped.notice(), None);
    assert_eq!(
        Said::Writing {
            name: "gcat-all-rows.csv".into(),
            done: Some(0),
            estimate: None
        }
        .notice(),
        None
    );
}

#[test]
fn exports_failed_by_a_stop_are_one_notice() {
    assert_eq!(Said::stopped_notice(&[]), None);
    assert_eq!(
        Said::stopped_notice(&["a.csv".into()]).as_deref(),
        Some("Couldn't write a.csv: DuckDB stopped. Nothing was saved.")
    );
    assert_eq!(
        Said::stopped_notice(&["a.csv".into(), "a.parquet".into()]).as_deref(),
        Some("Couldn't write a.csv and 1 more: DuckDB stopped. Nothing was saved.")
    );
}

/// A page as the table holds one, by rows of cells (none for NULL).
struct Held(Vec<Vec<Option<&'static str>>>);

impl seiza_tall_table::TallTablePage for Held {
    fn value(&self, row: usize, column: usize) -> Option<seiza_tall_table::CellValue<'_>> {
        use seiza_tall_table::CellValue;
        let cell = self.0.get(row)?.get(column)?;
        Some(match cell {
            None => CellValue::Null,
            Some("1.5") => CellValue::Float(1.5),
            Some(text) => CellValue::Text(std::borrow::Cow::Borrowed(text)),
        })
    }

    fn heap_bytes(&self) -> usize {
        0
    }
}

#[test]
fn a_samples_text_is_measured_from_rows_held_as_the_sql_counts_it() {
    // Columns 0 and 2 shown, 1 hidden; each field counted as
    // `csv_sample_sql` counts it, and a comma and a line end a row.
    let first = Held(vec![
        vec![Some("Sputnik 1"), Some("hidden"), Some("1.5")],
        vec![Some("a,b"), Some("x"), None],
        vec![Some("say \"hi\""), Some("x"), Some("")],
    ]);
    let second = Held(vec![
        vec![Some("skipped"), None, None],
        vec![Some("two\nlines"), None, Some("cr\r")],
    ]);
    let sample = Sample::of_rows([(&first, 0..3), (&second, 1..2)], &[0, 2]);
    // "Sputnik 1" 9 + "1.5" 3 + 2; "a,b" 3+2 + NULL 0 + 2; `say "hi"` 8+4 +
    // "" 0+2 + 2; "two\nlines" 9+2 + "cr\r" 3+2 + 2.
    assert_eq!(
        sample,
        Sample {
            rows: 4,
            bytes: 14 + 7 + 16 + 18
        }
    );
    assert_eq!(sample.csv_bytes(10, 8), 10 + 110);
    // No column shown still counts a line end a row, as the SQL does.
    assert_eq!(
        Sample::of_rows([(&first, 0..3)], &[]),
        Sample { rows: 3, bytes: 3 }
    );
    assert_eq!(
        Sample::of_rows(std::iter::empty::<(&Held, std::ops::Range<usize>)>(), &[0]),
        Sample { rows: 0, bytes: 0 }
    );
}

#[test]
fn a_measuring_tasks_line_says_what_it_is_measured_for() {
    let measuring = |in_memory| Said::Measuring {
        name: "gcat-all-rows.csv".into(),
        in_memory,
    };
    assert_eq!(
        measuring(true).task_line(),
        "Measuring its size first: a file built in memory is kept under 100 MB"
    );
    assert_eq!(
        measuring(false).task_line(),
        "Measuring its size first: it's written only if it fits in this browser's storage"
    );
    assert_eq!(
        measuring(true).words(),
        r#"Measuring "gcat-all-rows.csv" before it's written"#
    );
    let loading = Said::Loading {
        name: "gcat-all-rows.xlsx".into(),
    };
    assert_eq!(
        loading.task_line(),
        "Loading XLSX support first: it's fetched once"
    );
    assert_eq!(Said::Stopped.task_line(), Said::Stopped.words());
}

#[test]
fn a_counting_tasks_line_says_what_it_counts_and_why() {
    let counting = Said::Counting {
        name: "gcat-all-rows.jsonl".into(),
    };
    assert_eq!(
        counting.words(),
        r#"Counting any NaN and infinity in "gcat-all-rows.jsonl" before it's written"#
    );
    assert_eq!(
        counting.task_line(),
        "Counting any NaN and infinity first: they're written as text"
    );
    assert_eq!(counting.notice(), None);
    assert_eq!(counting.news(), None);
}

#[test]
fn a_saving_tasks_line_names_its_file_bare_where_its_entry_quotes_it() {
    let saving = Said::Saving {
        name: "gcat-all-rows.csv".into(),
        bytes: Some(20_000_000),
    };
    assert_eq!(
        saving.task_line(),
        "Saving gcat-all-rows.csv · copying 20 MB to the file you picked"
    );
    assert_eq!(
        saving.words(),
        r#"Saving "gcat-all-rows.csv" · copying 20 MB to the file you picked"#
    );
}

#[test]
fn a_name_duckdb_would_read_as_a_pattern_is_bracketed_with_a_line_saying_why() {
    // `r[1].parquet` reads `r1.parquet` unbracketed, another file.
    assert_eq!(bracketed("gcat.parquet"), ("gcat.parquet".into(), None));
    assert_eq!(
        bracketed("r[1]*?.csv"),
        (
            "r[[]1][*][?].csv".into(),
            Some(
                "-- [ is written [[], * is written [*], ? is written [?] so DuckDB reads the \
                 name as itself"
                    .into()
            )
        )
    );
    // `{` and `!` are no pattern in a path.
    assert_eq!(bracketed("a{b}!.csv"), ("a{b}!.csv".into(), None));
    let named = |name: &str, of: Option<Of>| match of {
        None => Controller::of_file(source(SourceKind::Parquet, name), &file()),
        Some(of) => Controller::made_of(source(SourceKind::Parquet, name), &file(), of),
    };
    let note = "-- [ is written [[] so DuckDB reads the name as itself\n";
    assert_eq!(
        as_sql(&named("r[1].parquet", None), &file(), &FileRead::Parquet).unwrap(),
        format!(
            "{note}SELECT \"name\", \"launch_date\", \"mass_kg\", \"orbit\" \
             FROM read_parquet('r[[]1].parquet')"
        )
    );
    let csv = Controller::of_file(source(SourceKind::Csv, "s*.csv"), &file());
    assert_eq!(
        as_sql(
            &csv,
            &file(),
            &FileRead::Csv {
                read: csv_read("O"),
                unzipped: None
            }
        )
        .unwrap(),
        "-- * is written [*] so DuckDB reads the name as itself\n\
         SELECT \"name\", \"launch_date\", \"mass_kg\", \"orbit\" FROM read_csv('s[*].csv', O)"
    );
    // A grouping's scan, and "Show all rows"', name it bracketed too.
    let grouping = Grouping::new(vec![Key::column("orbit")], Vec::new(), Vec::<Filter>::new());
    let columns = grouping.columns(&file()).unwrap();
    let grouped = Controller::made_of(
        source(SourceKind::Parquet, "r[1].parquet"),
        &columns,
        Of::Grouping(grouping.clone()),
    );
    let sql = as_sql(&grouped, &file(), &FileRead::Parquet).unwrap();
    assert!(sql.starts_with(note), "{sql}");
    assert!(sql.contains("read_parquet('r[[]1].parquet')"), "{sql}");
    assert!(!sql.contains("'r[1].parquet'"), "{sql}");
    let all = named(
        "r[1].parquet",
        Some(Of::AllRows {
            grouping,
            filters: vec![gt("count", 5)].into(),
        }),
    );
    let sql = as_sql(&all, &file(), &FileRead::Parquet).unwrap();
    assert!(sql.starts_with(note), "{sql}");
    assert_eq!(sql.matches("'r[[]1].parquet'").count(), 2, "{sql}");
    assert!(!sql.contains("'r[1].parquet'"), "{sql}");
}

#[test]
fn save_again_failing_is_said_after_its_entrys_words() {
    let sent = Said::Sent {
        name: "gcat-all-rows.csv".into(),
        bytes: 8_100_000,
        copy: Copy::Kept,
        texts: Texts::None,
        emptied: Vec::new(),
    };
    assert_eq!(
        save_again_failed(&sent, "the stored file is gone."),
        r#"Sent "gcat-all-rows.csv" to your downloads · 8.1 MB. Couldn't save it again: the stored file is gone."#
    );
}
