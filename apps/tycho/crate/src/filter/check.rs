//! What Tycho does with every kind of value, as SQL for native DuckDB
//! (`just tycho values-check`, `data/values-check.ts`): the messy file's
//! columns, each with what it must show by hand (`data/messy-expected.ts`,
//! handed in as JSON), through the commands a visitor's press writes.

use seiza_duckdb::sql::{ColumnInfo, quote_identifier, string_literal};
use serde::Deserialize;

use super::{Filter, Kind, Op, Sorted, Value, Values, floating, order_sql, typed_in, typed_value};
use crate::command::plan::{Catalog, plan};
use crate::command::{Parsed, filter_line, parse_pressed};
use crate::group::{Grouping, Key, Summary};
use crate::profile::Scan;
use crate::view::{Controller, SourceKind, SourceView};

/// A column as `data/messy-expected.ts` writes it, the parts read here.
#[derive(Deserialize)]
struct Shown {
    name: String,
    #[serde(rename = "type")]
    data_type: String,
    mean: Option<String>,
    cells: std::collections::BTreeMap<u32, Option<String>>,
    groups: Vec<(Option<String>, u64)>,
    asc: Vec<u32>,
    desc: Vec<u32>,
    filters: Vec<(String, Given, u64)>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Given {
    None,
    One(String),
    Many(Vec<String>),
}

impl Given {
    fn list(&self) -> Vec<String> {
        match self {
            Self::None => Vec::new(),
            Self::One(value) => vec![value.clone()],
            Self::Many(values) => values.clone(),
        }
    }
}

/// One JSON line a case, `{"case", "expected", "actual"}`: `expected` a
/// value by hand, or a query for it written here that shares nothing with
/// the crate's; then `{"cases": n}`.
#[test]
#[ignore]
fn print_value_checks() {
    let shown: Vec<Shown> = serde_json::from_str(
        &std::fs::read_to_string(std::env::var("TYCHO_MESSY_EXPECTED").unwrap()).unwrap(),
    )
    .unwrap();
    let file = std::env::var("TYCHO_MESSY_FILE").unwrap();
    let from = format!("read_parquet({})", string_literal(&file));
    let columns: Vec<ColumnInfo> = shown
        .iter()
        .map(|column| ColumnInfo::new(column.name.clone(), column.data_type.clone()))
        .collect();
    let source = SourceView {
        kind: SourceKind::Parquet,
        name: "messy.parquet".into(),
        rows: 6000,
        read: None,
        sheet: None,
    };
    let catalog = Catalog {
        view: Controller::of_file(source, &columns),
        loading: false,
        lines: Default::default(),
        spans: Default::default(),
        building: None,
        reading: None,
        export: Default::default(),
        numbered: Default::default(),
        name: "All rows".into(),
        grouped_from: Default::default(),
    };
    let printed = std::cell::Cell::new(0);
    let line = |case: String, expected: serde_json::Value, actual: String| {
        printed.set(printed.get() + 1);
        println!(
            "{}",
            serde_json::json!({ "case": case, "expected": expected, "actual": actual })
        );
    };
    // The rows a press's command keeps; a refusal is a query that fails
    // with its words.
    let kept = |index: usize, op: &str, values: &[String]| -> String {
        let condition = filter_line(&columns, index, op, values)
            .ok_or_else(|| "no line".to_owned())
            .and_then(|line| match parse_pressed(&line) {
                Parsed::Action { steps, .. } => {
                    plan(&steps, &catalog).map_err(|refusal| refusal.why)
                }
                other => Err(format!("{other:?}")),
            })
            .and_then(|plan| plan.view.where_sql().map_err(|why| why.to_string()));
        match condition {
            Ok(condition) => format!(
                "SELECT count(*) FROM ({})",
                Scan::parquet(&file, 6000).filtered(condition).kept("1")
            ),
            Err(why) => format!("SELECT error({})", string_literal(&why)),
        }
    };
    for (index, column) in shown.iter().enumerate() {
        let info = &columns[index];
        let name = quote_identifier(&column.name);
        let short: String = column.name.chars().take(20).collect();
        for (op, given, rows) in &column.filters {
            let values = given.list();
            line(
                format!("{short:?} {op} {values:?}"),
                (*rows).into(),
                kept(index, op, &values),
            );
        }
        // Keep and Leave out on each cell, against the rows whose value is
        // that row's: an interval's by its text, as a cell is read.
        let own = if column.data_type == "INTERVAL" {
            format!("CAST({name} AS VARCHAR)")
        } else {
            name.clone()
        };
        for (id, text) in &column.cells {
            let (keep, leave, values) = match text {
                None => ("is null", "not null", Vec::new()),
                Some(text) => ("=", "!=", vec![text.clone()]),
            };
            for (op, is) in [(keep, "IS NOT DISTINCT FROM"), (leave, "IS DISTINCT FROM")] {
                line(
                    format!("{short:?} row {id}'s cell, {op}"),
                    format!(
                        "SELECT count(*) FROM {from} WHERE {own} {is} (SELECT {own} FROM {from} WHERE id = {id})"
                    )
                    .into(),
                    kept(index, op, &values),
                );
            }
        }
        // Each group's count, and its "Show rows".
        let grouping = |summaries| {
            Grouping::new(
                vec![Key::column(column.name.clone())],
                summaries,
                Vec::new(),
            )
        };
        let by = grouping(Vec::new());
        let grouped = by.sql(Scan::parquet(&file, 6000), &columns).unwrap();
        let count = quote_identifier(&by.count_column(&columns).unwrap());
        line(
            format!("{short:?} its groups"),
            format!("SELECT count(*) FROM (SELECT DISTINCT {own} FROM {from})").into(),
            format!("SELECT count(*) FROM ({grouped})"),
        );
        for (text, rows) in &column.groups {
            let value: Option<Value> = text.as_ref().map(|text| typed_value(info, text));
            let condition = by
                .group_rows(std::slice::from_ref(&value))
                .map(|filters| super::where_sql(&filters, &columns));
            line(
                format!(
                    "{short:?} group {:?}, its rows",
                    text.as_ref()
                        .map(|t| t.chars().take(20).collect::<String>())
                ),
                (*rows).into(),
                match condition {
                    Some(Ok(condition)) => format!(
                        "SELECT count(*) FROM ({})",
                        Scan::parquet(&file, 6000).filtered(condition).kept("1")
                    ),
                    refused => format!("SELECT error({})", string_literal(&format!("{refused:?}"))),
                },
            );
        }
        line(
            format!("{short:?} its groups' counts"),
            column
                .groups
                .iter()
                .map(|(_, rows)| rows.to_string())
                .collect::<Vec<_>>()
                .join(",")
                .into(),
            format!(
                "SELECT string_agg({count}, ',') FROM (SELECT {count} FROM ({grouped}) LIMIT {})",
                column.groups.len()
            ),
        );
        // A sort each way, as the view and the copied SQL order it.
        for (descending, ids) in [(false, &column.asc), (true, &column.desc)] {
            line(
                format!(
                    "{short:?} sorted, {}",
                    if descending { "desc" } else { "asc" }
                ),
                ids.iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
                    .into(),
                format!(
                    "SELECT string_agg(id, ',') FROM (SELECT id FROM {from} ORDER BY {}, id LIMIT {})",
                    order_sql(
                        &name,
                        descending,
                        if floating(info) {
                            Sorted::Floats
                        } else {
                            Sorted::Plain
                        },
                    ),
                    ids.len()
                ),
            );
        }
        // Its mean, to the 15 digits a double holds: by hand from the file's
        // script, or the values added as decimals, which lose nothing.
        if Kind::of(info) == Kind::Number {
            let digits = |mean: &str| format!("format('{{:.15g}}', CAST({mean} AS DOUBLE))");
            let hand = match &column.mean {
                Some(mean) => digits(&string_literal(mean)),
                None => digits(&format!(
                    "CAST(sum(CAST({name} AS DECIMAL(38, 4))) AS DOUBLE) / count({name})"
                )),
            };
            let profile = crate::profile::exact_sql(&Scan::parquet(&file, 6000), info);
            line(
                format!("{short:?} mean"),
                format!("SELECT {hand} FROM {from}").into(),
                format!("SELECT {} FROM ({profile})", digits("mean")),
            );
        }
        // Each summary by category: its type the one its column is read
        // as, and its value DuckDB's own of the values but NaN.
        for function in Summary::FUNCTIONS {
            let summary = Summary::of(function, &column.name).unwrap();
            if !summary.takes().contains(&Kind::of(info)) || column.name == "category" {
                continue;
            }
            let by = Grouping::new(vec![Key::column("category")], vec![summary], Vec::new());
            let typed = by.columns(&columns).unwrap();
            let summed = typed.last().unwrap();
            let read = quote_identifier(&summed.name);
            let sql = by.sql(Scan::parquet(&file, 6000), &columns).unwrap();
            line(
                format!("{short:?} {function}, its type"),
                summed.data_type.clone().into(),
                format!("SELECT any_value(typeof({read})) FROM ({sql})"),
            );
            let numbers = if floating(info) && function != "count" {
                format!("CASE WHEN isnan({name}) THEN NULL ELSE {name} END")
            } else {
                own.clone()
            };
            let hand = match function {
                "distinct" => format!("count(DISTINCT {numbers})"),
                // A float's sum depends on the order it's added in.
                "sum" | "avg" if floating(info) => format!("round({function}({numbers}), 6)"),
                function => format!("{function}({numbers})"),
            };
            let ours = if hand.starts_with("round") {
                format!("round({read}, 6)")
            } else {
                read
            };
            let list = |value: &str, from: &str, tail: &str| {
                format!(
                    "SELECT string_agg(coalesce(category, '-') || ' ' || coalesce(CAST(s AS VARCHAR), 'NULL'), ', ' ORDER BY category) FROM (SELECT category, {value} AS s FROM {from}{tail})"
                )
            };
            line(
                format!("{short:?} {function}"),
                list(&hand, &from, " GROUP BY category").into(),
                list(&ours, &format!("({sql})"), ""),
            );
        }
        let distinct =
            crate::catalog::entry("distinct")
                .unwrap()
                .sql(&Scan::parquet(&file, 6000), info, 0);
        let but_nan = if floating(info) {
            format!(" WHERE NOT isnan({name})")
        } else {
            String::new()
        };
        line(
            format!("{short:?} distinct, asked"),
            format!("SELECT count(DISTINCT {own}) FROM {from}{but_nan}").into(),
            format!("SELECT distinct_values FROM ({distinct})"),
        );
    }
    // A sum of doubles is the decimals' own, whatever order it adds in:
    // `746.9999999999999` and `747.0000000000001` were 747.
    let sums = Grouping::new(
        vec![Key::column("category")],
        vec![Summary::Sum("score".into())],
        Vec::new(),
    );
    let sql = sums.sql(Scan::parquet(&file, 6000), &columns).unwrap();
    let listed = |sum: &str, from: &str| {
        format!(
            "SELECT string_agg(CAST(s AS VARCHAR), ', ' ORDER BY category) FROM (SELECT category, {sum} AS s FROM {from})"
        )
    };
    line(
        "score sum, every digit".into(),
        listed(
            "CAST(sum(CAST(nullif(score, 'nan'::DOUBLE) AS DECIMAL(18, 2))) AS DOUBLE)",
            &format!("{from} GROUP BY category"),
        )
        .into(),
        listed("\"sum(score)\"", &format!("({sql})")),
    );
    // What a comparison and a list keep of NaN, written by hand.
    let score = shown
        .iter()
        .position(|column| column.name == "score")
        .unwrap();
    for (op, values, rows) in [
        (Op::Gt, vec!["0.94"], 300),
        (Op::Ne, vec!["0.1"], 5700),
        (Op::In, vec!["NaN", "0.1"], 600),
        (Op::NotIn, vec!["NaN", "0.1"], 5400),
    ] {
        let values: Vec<String> = values.into_iter().map(str::to_owned).collect();
        line(
            format!("score {op} {values:?}"),
            rows.into(),
            kept(score, op.as_str(), &values),
        );
    }
    // The ends of what a `TIMESTAMP_NS` holds, which the file doesn't reach.
    let nanos = ColumnInfo::new("t", "TIMESTAMP_NS");
    let moments = [
        "1677-09-22 00:00:00",
        "1677-12-31 10:00:00",
        "1678-01-01 00:00:00",
        "2261-12-31 23:00:00",
        "2262-01-01 00:00:00",
        "2262-02-01 00:00:00",
        "2262-04-11 23:47:16.854775806",
    ];
    let rows: Vec<String> = moments
        .iter()
        .map(|moment| format!("(TIMESTAMP_NS '{moment}')"))
        .collect();
    let edges = [
        (Op::Le, "2261-12-31", 4),
        (Op::Gt, "2261-12-31", 3),
        (Op::Ge, "2262-01-01", 3),
        (Op::Lt, "1678-01-01", 2),
        (Op::Ge, "1600-01-01", 7),
        (Op::Lt, "1600-01-01", 0),
        (Op::Le, "2262-04-11", 7),
        (Op::Le, "2300-01-01", 7),
        (Op::Gt, "2300-01-01", 0),
    ];
    for (op, value, count) in moments
        .map(|moment| (Op::Eq, moment, 1))
        .into_iter()
        .chain(edges)
    {
        let mut filter = Filter {
            column: "t".into(),
            op,
            value: Values::One(typed_in(&nanos, op, 0, value)),
            period: None,
        };
        filter.normalize(&nanos);
        line(
            format!("nanoseconds {op} {value}"),
            count.into(),
            format!(
                "SELECT count(*) FROM (VALUES {}) AS held(t) WHERE {}",
                rows.join(", "),
                filter.sql(&nanos).unwrap()
            ),
        );
    }
    // A grouping's intervals, held as text, by their lengths.
    for (descending, order) in [
        (
            false,
            "-1 day,2 days,10 days,1 month,1 year 2 months 3 days,NULL",
        ),
        (
            true,
            "1 year 2 months 3 days,1 month,10 days,2 days,-1 day,NULL",
        ),
    ] {
        line(
            format!("intervals' texts sorted, descending {descending}"),
            order.into(),
            format!(
                "SELECT string_agg(coalesce(s, 'NULL'), ',') FROM (SELECT s FROM (VALUES \
                 ('10 days'), ('1 month'), (NULL), ('2 days'), ('1 year 2 months 3 days'), \
                 ('-1 day')) AS held(s) ORDER BY {})",
                order_sql("s", descending, Sorted::Intervals)
            ),
        );
    }
    println!("{}", serde_json::json!({ "cases": printed.get() }));
}
