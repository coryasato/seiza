//! The readout's machine, event by event: the settle, the latest ask
//! winning, a CSV's wait, a view parked and shown again, DuckDB down; and
//! its words, as Selection 1 to 4 draw them.

use seiza_duckdb::arrow::Value;
use seiza_duckdb::sql::ColumnInfo;
use seiza_tall_table::{CellValue, TallTableSelection};

use super::{Effect, Event, Kind, NOT_READ, Readout, Shape, WAITS_FOR_LOAD};
use crate::summary::{Extreme, Figures, Numbers, Selected, Sum, Summary};
use crate::view::Format;

fn block(rows: std::ops::Range<u64>, columns: &[usize]) -> Option<Shape> {
    Some(Shape {
        selected: Selected {
            rows,
            columns: columns.to_vec(),
        },
        kind: Kind::Block,
    })
}

fn summary(cells: u64) -> Summary {
    Summary {
        rows: cells,
        cells,
        nulls: 0,
        nonfinite: 0,
        numbers: 0,
        times: 0,
        figures: Figures::Count,
    }
}

/// A readout with `shape` selected and its figures read.
fn read(shape: Option<Shape>) -> Readout {
    let mut readout = Readout::default();
    let Effect::Settle(ask) = readout.event(Event::Selected(shape))[0] else {
        panic!("not settling");
    };
    readout.event(Event::Settled(ask));
    readout.event(Event::Read {
        ask,
        summary: summary(8),
    });
    assert!(readout.summary().is_some());
    readout
}

#[test]
fn a_range_is_asked_once_it_settles() {
    let mut readout = Readout::default();
    let effects = readout.event(Event::Selected(block(0..4, &[0, 1])));
    assert_eq!(effects, [Effect::Settle(1)]);
    // Nothing is sent until it settles.
    assert_eq!(readout.out(), None);
    let effects = readout.event(Event::Settled(1));
    assert_eq!(
        effects,
        [Effect::Read {
            ask: 1,
            selected: block(0..4, &[0, 1]).unwrap().selected,
            allowed: false,
        }]
    );
    assert_eq!(readout.out(), Some(1));
    readout.event(Event::Read {
        ask: 1,
        summary: summary(8),
    });
    assert_eq!(readout.summary(), Some(&summary(8)));
}

#[test]
fn a_drag_sends_one_query_when_it_pauses() {
    let mut readout = Readout::default();
    // A drag's cells, each replacing the one before: each restarts the
    // settle, and an earlier settle sends nothing.
    for end in 2..6 {
        readout.event(Event::Selected(block(0..end, &[0])));
    }
    for ask in 1..4 {
        assert_eq!(readout.event(Event::Settled(ask)), []);
    }
    assert!(matches!(
        readout.event(Event::Settled(4))[..],
        [Effect::Read { ask: 4, .. }]
    ));
}

#[test]
fn the_latest_ask_cancels_the_one_out_and_its_answer_is_dropped() {
    let mut readout = Readout::default();
    readout.event(Event::Selected(block(0..4, &[0])));
    readout.event(Event::Settled(1));
    assert_eq!(readout.out(), Some(1));
    let effects = readout.event(Event::Selected(block(0..8, &[0])));
    assert_eq!(effects, [Effect::Cancel, Effect::Settle(2)]);
    // The canceled query's answer, landing late, changes nothing.
    readout.event(Event::Read {
        ask: 1,
        summary: summary(4),
    });
    assert_eq!(readout.summary(), None);
    readout.event(Event::Settled(2));
    readout.event(Event::Read {
        ask: 2,
        summary: summary(8),
    });
    assert_eq!(readout.summary(), Some(&summary(8)));
}

#[test]
fn the_same_selection_again_asks_nothing() {
    let mut readout = read(block(0..4, &[0, 1]));
    assert_eq!(readout.event(Event::Selected(block(0..4, &[0, 1]))), []);
    assert!(readout.summary().is_some());
}

#[test]
fn a_column_moved_inside_the_range_asks_nothing() {
    // The same cells in another order: its figures stand.
    let mut readout = read(block(0..4, &[0, 1, 2]));
    assert_eq!(readout.event(Event::Selected(block(0..4, &[2, 0, 1]))), []);
    assert!(readout.summary().is_some());
    // Shown again after the move, parked: nothing read either.
    readout.event(Event::Parked);
    assert_eq!(readout.event(Event::Shown(block(0..4, &[1, 2, 0]))), []);
    assert!(readout.summary().is_some());
    // A move that changes the range's columns reads it again.
    assert_eq!(
        readout.event(Event::Selected(block(0..4, &[1, 2, 3]))),
        [Effect::Settle(2)]
    );
}

#[test]
fn one_cell_and_nothing_ask_nothing() {
    let mut readout = Readout::default();
    let cell = Some(Shape {
        selected: Selected {
            rows: 5..6,
            columns: vec![2],
        },
        kind: Kind::Cell { row: 5, column: 2 },
    });
    assert_eq!(readout.event(Event::Selected(cell)), []);
    let mut readout = read(block(0..4, &[0]));
    assert_eq!(readout.event(Event::Selected(None)), []);
    assert_eq!(readout.summary(), None);
}

#[test]
fn rows_landing_read_the_same_range_again() {
    let mut readout = read(block(0..4, &[0]));
    let effects = readout.event(Event::RowsChanged(block(0..4, &[0])));
    assert_eq!(effects, [Effect::Settle(2)]);
    assert_eq!(readout.summary(), None);
    // A land that cleared the range clears the readout.
    let mut readout = read(block(0..4, &[0]));
    assert_eq!(readout.event(Event::RowsChanged(None)), []);
    assert!(readout.shape().is_none());
}

#[test]
fn a_csv_counts_at_once_and_reads_its_figures_when_its_load_ends() {
    let mut readout = Readout::default();
    readout.event(Event::Loading(true));
    let column = |rows| {
        Some(Shape {
            selected: Selected {
                rows: 0..rows,
                columns: vec![1],
            },
            kind: Kind::Columns { every: false },
        })
    };
    assert_eq!(readout.event(Event::Selected(column(100))), []);
    let words = readout.view(&columns(), |_| None).unwrap();
    assert_eq!(words.head, "b · 100 cells");
    assert_eq!(words.wait, Some(WAITS_FOR_LOAD));
    // A screen reader is told the range, not each chunk's count.
    assert_eq!(words.steady, "b");
    // Each chunk grows the column's count, and sends nothing.
    assert_eq!(readout.event(Event::Loading(true)), []);
    assert_eq!(readout.event(Event::Selected(column(250))), []);
    let words = readout.view(&columns(), |_| None).unwrap();
    assert_eq!(words.head, "b · 250 cells");
    assert_eq!(words.steady, "b");
    // The load's end asks for the figures, and the count is spoken again.
    assert_eq!(readout.event(Event::Loading(false)), [Effect::Settle(3)]);
    assert_eq!(
        readout.view(&columns(), |_| None).unwrap().steady,
        "b · 250 cells"
    );
    assert!(matches!(
        readout.event(Event::Settled(3))[..],
        [Effect::Read { ask: 3, .. }]
    ));
}

#[test]
fn a_parked_view_keeps_its_figures_and_is_read_again_only_if_needed() {
    // Kept as it was: shown again with the same selection, nothing asked.
    let mut readout = read(block(0..4, &[0]));
    assert_eq!(readout.event(Event::Parked), []);
    assert_eq!(readout.event(Event::Shown(block(0..4, &[0]))), []);
    assert!(readout.summary().is_some());

    // Its rows landed while parked: read once it's shown, not before.
    let mut readout = read(block(0..4, &[0]));
    readout.event(Event::Parked);
    assert_eq!(readout.event(Event::RowsChanged(block(0..4, &[0]))), []);
    assert_eq!(
        readout.event(Event::Shown(block(0..4, &[0]))),
        [Effect::Settle(3)]
    );

    // A read out when it's parked is canceled, and asked again on its
    // return.
    let mut readout = Readout::default();
    readout.event(Event::Selected(block(0..4, &[0])));
    readout.event(Event::Settled(1));
    assert_eq!(readout.event(Event::Parked), [Effect::Cancel]);
    readout.event(Event::Read {
        ask: 1,
        summary: summary(4),
    });
    assert_eq!(readout.summary(), None);
    assert_eq!(
        readout.event(Event::Shown(block(0..4, &[0]))),
        [Effect::Settle(3)]
    );

    // A settle that ends while it's parked sends nothing.
    let mut readout = Readout::default();
    readout.event(Event::Selected(block(0..4, &[0])));
    readout.event(Event::Parked);
    assert_eq!(readout.event(Event::Settled(1)), []);
}

#[test]
fn duckdb_down_keeps_the_count_and_reads_again_once_the_rows_are_back() {
    let mut readout = Readout::default();
    readout.event(Event::Selected(block(0..4, &[0, 1])));
    readout.event(Event::Settled(1));
    assert_eq!(readout.event(Event::Down), [Effect::Cancel]);
    let words = readout.view(&columns(), |_| None).unwrap();
    assert_eq!(words.head, "8 cells");
    assert_eq!(words.steady, words.head);
    assert!(!words.reading);
    assert!(words.figures.is_empty());
    // A selection meanwhile asks nothing.
    assert_eq!(readout.event(Event::Selected(block(0..2, &[0, 1]))), []);
    assert_eq!(
        readout.event(Event::RowsChanged(block(0..2, &[0, 1]))),
        [Effect::Settle(4)]
    );
}

#[test]
fn a_range_not_addressable_yet_is_read_when_the_rows_land() {
    let mut readout = Readout::default();
    readout.event(Event::Selected(block(0..4, &[0])));
    readout.event(Event::Settled(1));
    readout.event(Event::Unready(1));
    assert!(!readout.view(&columns(), |_| None).unwrap().reading);
    assert_eq!(
        readout.event(Event::RowsChanged(block(0..4, &[0]))),
        [Effect::Settle(2)]
    );
}

#[test]
fn a_failed_read_says_so() {
    let mut readout = Readout::default();
    readout.event(Event::Selected(block(0..4, &[0])));
    readout.event(Event::Settled(1));
    readout.event(Event::Failed(1));
    assert_eq!(
        readout.view(&columns(), |_| None).unwrap().wait,
        Some(NOT_READ)
    );
}

fn columns() -> Vec<ColumnInfo> {
    ["a", "b", "c", "d"]
        .iter()
        .zip(["BIGINT", "DOUBLE", "VARCHAR", "DECIMAL(10,2)"])
        .map(|(name, data_type)| ColumnInfo::new(*name, data_type))
        .collect()
}

#[test]
fn each_kind_of_range_is_named() {
    let selection = |selection| {
        let order = [0, 1, 2, 3];
        let shape = Shape::of(&selection, 29_118, &order, |index| index != 3);
        let mut readout = Readout::default();
        readout.event(Event::Selected(shape));
        readout.view(&columns(), |_| None).unwrap().head
    };
    assert_eq!(
        selection(TallTableSelection::Cells {
            anchor: (5, 2),
            head: (5, 2),
        }),
        "Selected: row 6, c"
    );
    assert_eq!(
        selection(TallTableSelection::Cells {
            anchor: (0, 0),
            head: (3, 1),
        }),
        "8 cells"
    );
    // The hidden column is skipped.
    assert_eq!(
        selection(TallTableSelection::Rows {
            anchor: (2, 0),
            head: (0, 0),
        }),
        "3 rows · 9 cells"
    );
    assert_eq!(
        selection(TallTableSelection::Columns {
            anchor: (0, 1),
            head: (0, 1),
        }),
        "b · 29,118 cells"
    );
    assert_eq!(
        selection(TallTableSelection::Columns {
            anchor: (0, 0),
            head: (0, 2),
        }),
        "3 columns · 87,354 cells"
    );
    // Every place, the hidden one's too: Cmd+A.
    assert_eq!(
        selection(TallTableSelection::Columns {
            anchor: (0, 0),
            head: (0, 3),
        }),
        "Every cell · 87,354 cells"
    );
}

#[test]
fn the_figures_are_written_as_their_cells_are() {
    let mut readout = Readout::default();
    let shape = block(0..8, &[0, 1, 2]);
    readout.event(Event::Selected(shape));
    readout.event(Event::Settled(1));
    let numbers = Summary {
        rows: 8,
        cells: 24,
        nulls: 1,
        nonfinite: 2,
        numbers: 13,
        times: 0,
        figures: Figures::Numbers(Numbers {
            sum: Sum::Float(1_770_180.080_000_006_6),
            avg: 136_167.698_461_538_9,
            min: Extreme {
                column: 0,
                value: Value::Int(-3),
            },
            max: Extreme {
                column: 1,
                value: Value::Float(1_000_000.5),
            },
            columns: vec![0, 1],
        }),
    };
    readout.event(Event::Read {
        ask: 1,
        summary: numbers,
    });
    let grouped = Format {
        grouping: true,
        ..Format::default()
    };
    let view = readout
        .view(&columns(), |index| (index == 1).then_some(&grouped))
        .unwrap();
    assert_eq!(view.head, "24 cells");
    assert_eq!(view.counts, ["13 numbers", "1 null", "2 infinite or NaN"]);
    let figures: Vec<(&str, &str)> = view
        .figures
        .iter()
        .map(|figure| (figure.name, figure.text.as_str()))
        .collect();
    // Unlike formats: the sum and the average plain, grouped, fitted.
    assert_eq!(
        figures,
        [
            ("Sum", "1,770,180.08"),
            ("Avg", "136,167.698"),
            ("Min", "-3"),
            ("Max", "1,000,000.5"),
        ]
    );
    assert!(view.figures[0].exact.is_some());

    // An exact sum of decimals in their shared format.
    let mut readout = Readout::default();
    readout.event(Event::Selected(block(0..2, &[3])));
    readout.event(Event::Settled(1));
    readout.event(Event::Read {
        ask: 1,
        summary: Summary {
            rows: 2,
            cells: 2,
            nulls: 0,
            nonfinite: 0,
            numbers: 2,
            times: 0,
            figures: Figures::Numbers(Numbers {
                sum: Sum::Exact {
                    value: 123_456_789,
                    scale: 2,
                },
                avg: 617_283.945,
                min: Extreme {
                    column: 3,
                    value: Value::Decimal {
                        value: 100,
                        scale: 2,
                    },
                },
                max: Extreme {
                    column: 3,
                    value: Value::Decimal {
                        value: 123_456_689,
                        scale: 2,
                    },
                },
                columns: vec![3],
            }),
        },
    });
    let view = readout
        .view(&columns(), |index| (index == 3).then_some(&grouped))
        .unwrap();
    // One column: no count of numbers.
    assert!(view.counts.is_empty());
    assert_eq!(view.figures[0].text, "1,234,567.89");
    assert_eq!(view.figures[3].text, "1,234,566.89");
}

#[test]
fn a_number_column_with_no_finite_value_isnt_another_kind() {
    // Two number columns, the double's every value NULL: no count of
    // numbers, as no other kind shares the range.
    let mut readout = Readout::default();
    readout.event(Event::Selected(block(0..4, &[0, 1])));
    readout.event(Event::Settled(1));
    let extreme = Extreme {
        column: 0,
        value: Value::Int(1),
    };
    readout.event(Event::Read {
        ask: 1,
        summary: Summary {
            rows: 4,
            cells: 8,
            nulls: 4,
            nonfinite: 0,
            numbers: 4,
            times: 0,
            figures: Figures::Numbers(Numbers {
                sum: Sum::Exact { value: 4, scale: 0 },
                avg: 1.0,
                min: extreme,
                max: extreme,
                columns: vec![0],
            }),
        },
    });
    let view = readout.view(&columns(), |_| None).unwrap();
    assert_eq!(view.counts, ["4 nulls"]);
}

#[test]
fn a_float_too_wide_goes_scientific_with_its_exact_text() {
    let mut readout = Readout::default();
    readout.event(Event::Selected(block(0..2, &[1])));
    readout.event(Event::Settled(1));
    let extreme = Extreme {
        column: 1,
        value: Value::Float(1.0),
    };
    readout.event(Event::Read {
        ask: 1,
        summary: Summary {
            rows: 2,
            cells: 2,
            nulls: 0,
            nonfinite: 0,
            numbers: 2,
            times: 0,
            figures: Figures::Numbers(Numbers {
                sum: Sum::Float(1.234_567_890_123_456_7e20),
                avg: 6.172_839_450_617_284e19,
                min: extreme,
                // A FLOAT's (f32) greatest, fitted as a DOUBLE's is.
                max: Extreme {
                    column: 1,
                    value: Value::Float32(1.234_567_9e30),
                },
                columns: vec![1],
            }),
        },
    });
    let view = readout.view(&columns(), |_| None).unwrap();
    let sum = &view.figures[0];
    assert!(sum.text.contains('e'), "{}", sum.text);
    assert!(sum.text.len() <= super::FIGURE_CHARS, "{}", sum.text);
    assert_eq!(sum.exact.as_deref(), Some("1.2345678901234567e20"));
    let max = &view.figures[3];
    assert!(max.text.len() <= super::FIGURE_CHARS, "{}", max.text);
    assert_eq!(
        max.exact.as_deref(),
        Some(CellValue::Float32(1.234_567_9e30).to_string().as_str())
    );
}

#[test]
fn an_unsigned_128_bit_columns_least_and_greatest_are_written_as_its_cells() {
    // A UHUGEINT's least and greatest are read as doubles (`Part::Wide`):
    // one that holds its integer exactly is written as the column's cells
    // are, in its format; a larger one is fitted as a double's.
    let columns = [ColumnInfo::new("u", "UHUGEINT")];
    let mut readout = Readout::default();
    readout.event(Event::Selected(block(0..2, &[0])));
    readout.event(Event::Settled(1));
    readout.event(Event::Read {
        ask: 1,
        summary: Summary {
            rows: 2,
            cells: 2,
            nulls: 0,
            nonfinite: 0,
            numbers: 2,
            times: 0,
            figures: Figures::Numbers(Numbers {
                sum: Sum::Float(3.402_823_669_209_385e38),
                avg: 1.701_411_834_604_692_5e38,
                min: Extreme {
                    column: 0,
                    value: Value::Float(12_345.0),
                },
                max: Extreme {
                    column: 0,
                    value: Value::Float(3.402_823_669_209_385e38),
                },
                columns: vec![0],
            }),
        },
    });
    let grouped = Format {
        grouping: true,
        ..Format::default()
    };
    let view = readout.view(&columns, |_| Some(&grouped)).unwrap();
    assert_eq!(view.figures[2].text, "12,345");
    assert_eq!(view.figures[2].exact, None);
    let max = &view.figures[3];
    assert!(max.text.contains('e'), "{}", max.text);
    assert!(
        max.text.chars().count() <= super::FIGURE_CHARS,
        "{}",
        max.text
    );
    assert!(max.exact.is_some());
}

#[test]
fn a_remote_read_past_the_line_waits_for_its_press() {
    use crate::task::Asks;
    let asks = Asks {
        ask: 0,
        bytes: 116_000_000,
        line: "This summary reads H whole: 116 MB from example.com.".into(),
        button: "Read 116 MB".into(),
    };
    let column = Some(Shape {
        selected: Selected {
            rows: 0..42_000_000,
            columns: vec![0],
        },
        kind: Kind::Columns { every: false },
    });
    let columns = [ColumnInfo::new("H", "DOUBLE")];
    let mut readout = Readout::default();
    readout.event(Event::Selected(column.clone()));
    readout.event(Event::Settled(1));
    // The workbench, which knows the file, holds it.
    readout.event(Event::Asks {
        ask: 1,
        asks: asks.clone(),
    });
    assert_eq!(readout.out(), None);
    let view = readout.view(&columns, |_| None).unwrap();
    assert_eq!(view.ask.as_ref(), Some(&asks));
    assert!(!view.reading && view.wait.is_none());
    // Parked and shown again, it still asks; nothing is sent.
    assert_eq!(readout.event(Event::Parked), []);
    assert_eq!(readout.event(Event::Shown(column.clone())), []);
    // The press sends it, allowed.
    assert_eq!(
        readout.event(Event::Allow),
        [Effect::Read {
            ask: 1,
            selected: column.clone().unwrap().selected,
            allowed: true,
        }]
    );
    assert_eq!(readout.out(), Some(1));
    assert_eq!(readout.view(&columns, |_| None).unwrap().ask, None);
    // A second press sends nothing more.
    assert_eq!(readout.event(Event::Allow), []);
    // An ask for an answer no longer out changes nothing.
    readout.event(Event::Asks {
        ask: 0,
        asks: asks.clone(),
    });
    assert_eq!(readout.out(), Some(1));
    // Another selection asks anew.
    readout.event(Event::Selected(block(0..4, &[0])));
    assert_eq!(readout.view(&columns, |_| None).unwrap().ask, None);
}

#[test]
fn a_sum_is_grouped_where_its_cells_are_not() {
    let mut readout = Readout::default();
    readout.event(Event::Selected(block(0..2, &[1])));
    readout.event(Event::Settled(1));
    let end = |value| Extreme {
        column: 1,
        value: Value::Float(value),
    };
    readout.event(Event::Read {
        ask: 1,
        summary: Summary {
            rows: 2,
            cells: 2,
            nulls: 0,
            nonfinite: 0,
            numbers: 2,
            times: 0,
            figures: Figures::Numbers(Numbers {
                sum: Sum::Float(1_770_180.08),
                avg: 885_090.04,
                min: end(1_000.5),
                max: end(1_769_179.58),
                columns: vec![1],
            }),
        },
    });
    let view = readout.view(&columns(), |_| None).unwrap();
    let texts: Vec<&str> = view.figures.iter().map(|f| f.text.as_str()).collect();
    assert_eq!(texts, ["1,770,180.08", "885090.04", "1000.5", "1769179.58"]);
}
