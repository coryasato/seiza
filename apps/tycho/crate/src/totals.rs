//! A grouped or pivoted view's totals row (`docs/DECISIONS.md`, "Scope",
//! 2026-12-07, "How the totals row is read, and when" and "What the totals
//! row draws"), as one pure, natively tested type: the workbench sends it
//! events and carries out its effects, as it does a view's rows'.
//!
//! - **Folded where a summary allows it** (`crate::group::Grouping::folding`):
//!   with no filter typed in the view, from the stored read every grouping's
//!   task makes already (`Event::Made`); under one, by one read of the
//!   stored table under it ([`Effect::ReadFolded`]), sent as the filter
//!   settles (the table takes its rows, `Event::Takes`), never a task.
//! - **The rest from the rows** (an average's, a median's, a distinct
//!   count's): a task of its own ([`Effect::ReadRows`], `task::Kind::Totals`),
//!   asked as the rows land and again as a filter settles, the latest
//!   replacing the one before.
//! - **The row is there at once,** its key's cell and every folded cell
//!   drawn, the rest empty until their read lands, so nothing shifts; a read
//!   stopped or refused leaves "Stopped" or "Not read" in each total it
//!   would have read, read again at the next filter or once the rows are
//!   made again (after the engine stops), never by a switch back.
//! - **Held here, in the view's slot,** and on its table (`set_footer`),
//!   which keeps it across a sort, a move, a hide, a resize, and a park.
//!   Nothing of it is stored in DuckDB.

use std::borrow::Cow;

use seiza_tall_table::CellValue;

use crate::filter::Filters;
use crate::group::{Folded, Grouping};

/// What a total not read from the rows says: its read was stopped.
pub const STOPPED: &str = "Stopped";
/// Its read was refused (its peak didn't fit); the reason is the notice's.
pub const NOT_READ: &str = "Not read";

/// A view's totals row.
#[derive(Debug, Clone)]
pub struct Totals {
    grouping: Grouping,
    /// Whether each column past the keys folds.
    folding: Vec<bool>,
    /// `duplicates`' own filter on its groups (`count > 1`), which is its
    /// rows and not a filter typed in it, while the view keeps it; none
    /// for any other.
    own: Filters,
    /// What its rows are made of, none until they are, and again after
    /// the engine stops.
    made: Option<Made>,
    /// The view's filters the row is of, as last taken.
    filters: Option<Filters>,
    /// Each read's number: an answer to an earlier one is dropped.
    ask: u32,
    /// The folded totals for `filters`; none while their read is out.
    folded: Option<Folded>,
    /// The folded read for `filters` failed: none of the groups shown is
    /// known.
    failed: bool,
    rows: FromRows,
    /// Its row is on the view's table: a take of the same filters draws
    /// nothing.
    drawn: bool,
}

/// A view's rows made from a stored table.
#[derive(Debug, Clone, PartialEq)]
pub struct Made {
    /// Its name: every read is of it, and an answer of another table's
    /// (an earlier file's, whose views were numbered alike) is dropped.
    pub table: String,
    /// Its totals folded with no filter at all.
    pub base: Folded,
    /// With its own filter alone (`duplicates`' from its `repeated`).
    pub own_base: Option<Folded>,
    /// The rows it grouped: what a read from the rows reads.
    pub rows: u64,
}

/// A read asked: of which stored table, and its number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub table: String,
    pub ask: u32,
}

/// The totals read from the rows.
#[derive(Debug, Clone, PartialEq)]
pub enum FromRows {
    /// Every total folds: none is read from the rows.
    None,
    /// The latest read is out.
    Reading,
    /// A value a column past the keys.
    Read(Vec<CellValue<'static>>),
    Stopped,
    /// Refused at its turn, or it failed.
    NotRead,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The view's rows are made: first, or again after the engine
    /// stopped.
    Made(Made),
    /// The view's table took its rows under `filters`, all of the view's
    /// (`duplicates`' own among them while it keeps it): a filter
    /// settled, a sort, a land after a switch.
    Takes {
        filters: Filters,
    },
    FoldedRead {
        asked: Asked,
        folded: Folded,
    },
    /// The folded read failed, or couldn't be sent: each folded total says
    /// it wasn't read.
    FoldedFailed {
        asked: Asked,
    },
    RowsRead {
        asked: Asked,
        values: Vec<CellValue<'static>>,
    },
    RowsStopped {
        asked: Asked,
    },
    /// Refused at its turn, or it failed, or couldn't be sent.
    RowsRefused {
        asked: Asked,
    },
    /// The engine is gone, and its stored table with it: nothing is read
    /// until the rows are made again.
    Forgotten,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Read the folded totals from the stored table under `own` and
    /// `typed` (`Grouping::folded_totals_sql`).
    ReadFolded {
        asked: Asked,
        own: Filters,
        typed: Filters,
    },
    /// Queue the totals' task from `rows` rows, of the groups `kept` keeps
    /// of the stored table (`Grouping::totals_sql`; none with no filter);
    /// one asked before for the view is replaced, and canceled.
    ReadRows {
        asked: Asked,
        kept: Filters,
        rows: u64,
    },
    /// Set the table's footer.
    Footer(Vec<CellValue<'static>>),
}

impl Totals {
    /// The totals row of a view of `grouping`, `own` its own filter
    /// (`duplicates`'), before its rows are made.
    pub fn new(grouping: Grouping, own: Filters) -> Self {
        Self {
            folding: grouping.folding(),
            grouping,
            own,
            made: None,
            filters: None,
            ask: 0,
            folded: None,
            failed: false,
            rows: FromRows::None,
            drawn: false,
        }
    }

    /// A duplicate view's: the same totals of the same table, drawn on its
    /// own table as it first takes its rows. A read still out is the
    /// original view's, so the copy reads its own.
    pub fn copied(&self) -> Self {
        let mut copy = self.clone();
        if copy.reading() || copy.folded.is_none() {
            copy.filters = None;
            copy.folded = None;
            copy.rows = FromRows::None;
        }
        copy.drawn = false;
        copy
    }

    pub fn grouping(&self) -> &Grouping {
        &self.grouping
    }

    /// The latest read asked, once the rows are made: a stop is of it.
    pub fn asked(&self) -> Option<Asked> {
        self.made.as_ref().map(|made| Asked {
            table: made.table.clone(),
            ask: self.ask,
        })
    }

    /// The view's groups with no filter at all, once its rows are made:
    /// what a filter's semi join keeps at most.
    pub fn groups(&self) -> u64 {
        self.made.as_ref().map_or(0, |made| made.base.of)
    }

    /// Its distinct counts' groups' counts added up with no filter: a
    /// bound on the distinct values any read of its rows holds
    /// (`Folded::distinct`; a filter keeps fewer).
    pub fn distinct(&self) -> u64 {
        self.made.as_ref().map_or(0, |made| made.base.distinct)
    }

    pub fn rows(&self) -> &FromRows {
        &self.rows
    }

    /// Whether a read from the rows is out (its task queued or running).
    pub fn reading(&self) -> bool {
        self.rows == FromRows::Reading
    }

    /// `filters` as its own and the rest, typed in the view: its own those
    /// of `duplicates`' the view still keeps (its chip can be taken away).
    fn split(&self, filters: &Filters) -> (Filters, Filters) {
        filters
            .iter()
            .cloned()
            .partition(|filter| self.own.contains(filter))
    }

    /// Whether `asked` is the latest read, of the table the rows are made
    /// of now.
    fn current(&self, asked: &Asked) -> bool {
        asked.ask == self.ask
            && self
                .made
                .as_ref()
                .is_some_and(|made| made.table == asked.table)
    }

    pub fn event(&mut self, event: Event) -> Vec<Effect> {
        let mut effects = Vec::new();
        match event {
            Event::Made(made) => {
                self.made = Some(made);
                // Read again, whatever the filters: its table is new.
                self.filters = None;
                self.folded = None;
                self.rows = FromRows::None;
            }
            Event::Takes { filters } => {
                let Some(made) = &self.made else {
                    return effects;
                };
                if self.filters.as_ref() == Some(&filters) {
                    // A duplicate's first take: the row it was given.
                    if !self.drawn
                        && let Some(footer) = self.footer()
                    {
                        self.drawn = true;
                        effects.push(Effect::Footer(footer));
                    }
                    return effects;
                }
                let (own, typed) = self.split(&filters);
                self.ask += 1;
                let asked = Asked {
                    table: made.table.clone(),
                    ask: self.ask,
                };
                let rows = made.rows;
                self.folded = match (own.is_empty(), typed.is_empty(), &made.own_base) {
                    (true, true, _) => Some(made.base.clone()),
                    (false, true, Some(own_base)) if own == self.own => Some(own_base.clone()),
                    _ => {
                        effects.push(Effect::ReadFolded {
                            asked: asked.clone(),
                            own: own.clone(),
                            typed: typed.clone(),
                        });
                        None
                    }
                };
                self.filters = Some(filters);
                self.failed = false;
                self.rows = if self.folding.iter().all(|folds| *folds) {
                    FromRows::None
                } else {
                    let mut kept = own;
                    kept.extend(typed);
                    effects.push(Effect::ReadRows { asked, kept, rows });
                    FromRows::Reading
                };
            }
            Event::FoldedRead { asked, folded } if self.current(&asked) => {
                self.folded = Some(folded);
            }
            Event::FoldedFailed { asked } if self.current(&asked) => {
                self.failed = true;
                let base = self.made.as_ref().map(|made| made.base.clone());
                self.folded = base.map(|base| Folded {
                    values: base
                        .values
                        .iter()
                        .map(|value| value.as_ref().map(|_| text(NOT_READ)))
                        .collect(),
                    ..base
                });
            }
            Event::RowsRead { asked, values } if self.current(&asked) => {
                self.rows = FromRows::Read(values);
            }
            Event::RowsStopped { asked } if self.current(&asked) && self.reading() => {
                self.rows = FromRows::Stopped;
            }
            Event::RowsRefused { asked } if self.current(&asked) && self.reading() => {
                self.rows = FromRows::NotRead;
            }
            Event::Forgotten => {
                self.made = None;
                self.filters = None;
                // A read out is given up with the engine.
                if self.reading() {
                    self.rows = FromRows::None;
                }
            }
            // An answer to a read since replaced, or of another table.
            _ => return effects,
        }
        if let Some(footer) = self.footer() {
            self.drawn = true;
            effects.push(Effect::Footer(footer));
        }
        effects
    }

    /// The row as the table draws it, a value a column of the grouped
    /// table: the first key's cell its words, the other keys' empty, each
    /// folded total, then each read from the rows or what became of its
    /// read. None while its folded totals aren't in (the row drawn before
    /// stays).
    pub fn footer(&self) -> Option<Vec<CellValue<'static>>> {
        let folded = self.folded.as_ref()?;
        let filters = self.filters.as_ref()?;
        let filtered = !self.split(filters).1.is_empty();
        let keys = self.grouping.keys.len();
        let mut row = vec![if self.failed {
            text(NOT_READ)
        } else {
            text(&self.grouping.totals_words(folded, filtered))
        }];
        row.extend((1..keys).map(|_| text("")));
        for (at, folds) in self.folding.iter().enumerate() {
            let value = match (folds, &self.rows) {
                (true, _) => folded.values.get(at).cloned().flatten(),
                (false, FromRows::Read(values)) => values.get(at).cloned(),
                (false, FromRows::Stopped) => Some(text(STOPPED)),
                (false, FromRows::NotRead) => Some(text(NOT_READ)),
                (false, FromRows::None | FromRows::Reading) => None,
            };
            row.push(value.unwrap_or_else(|| text("")));
        }
        Some(row)
    }
}

fn text(words: &str) -> CellValue<'static> {
    CellValue::Text(Cow::Owned(words.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filter::{Filter, Op, Value, Values};
    use crate::group::{Key, Summary};

    fn folded(of: u64, shown: u64, values: Vec<Option<&str>>) -> Folded {
        Folded {
            of,
            shown,
            null_of: false,
            null_shown: false,
            values: values.into_iter().map(|value| value.map(text)).collect(),
            distinct: 0,
        }
    }

    fn over(n: i64) -> Filters {
        vec![Filter {
            column: "count".into(),
            period: None,
            op: Op::Gt,
            value: Values::One(Value::Number(n.into())),
        }]
        .into()
    }

    fn asked(table: &str, ask: u32) -> Asked {
        Asked {
            table: table.into(),
            ask,
        }
    }

    fn made(table: &str, base: Folded) -> Event {
        Event::Made(Made {
            table: table.into(),
            base,
            own_base: None,
            rows: 71_431,
        })
    }

    fn words(effects: &[Effect]) -> Vec<String> {
        match effects.last() {
            Some(Effect::Footer(row)) => row.iter().map(ToString::to_string).collect(),
            _ => Vec::new(),
        }
    }

    fn values(texts: &[&str]) -> Vec<CellValue<'static>> {
        texts.iter().map(|value| text(value)).collect()
    }

    fn takes(filters: Filters) -> Event {
        Event::Takes { filters }
    }

    /// `group country count, median(mass_kg)`: the count and share fold,
    /// the median doesn't.
    fn medians() -> Totals {
        Totals::new(
            Grouping::new(
                vec![Key::column("country")],
                vec![Summary::Median("mass_kg".into())],
                Vec::new(),
            ),
            Filters::new(),
        )
    }

    fn base() -> Folded {
        folded(122, 122, vec![Some("71431"), Some("100.0"), None])
    }

    #[test]
    fn the_row_is_there_at_once_and_its_rows_totals_land_in_it() {
        let mut totals = medians();
        // Nothing before its rows are made.
        assert!(totals.event(takes(Filters::new())).is_empty());
        assert!(totals.footer().is_none());
        let effects = totals.event(made("g1", base()));
        assert!(effects.is_empty(), "no row until the table takes its rows");
        let effects = totals.event(takes(Filters::new()));
        assert_eq!(
            effects[0],
            Effect::ReadRows {
                asked: asked("g1", 1),
                kept: Filters::new(),
                rows: 71_431
            }
        );
        assert_eq!(words(&effects), ["All 122 groups", "71431", "100.0", ""]);
        assert!(totals.reading());
        let effects = totals.event(Event::RowsRead {
            asked: asked("g1", 1),
            values: values(&["1", "2", "950"]),
        });
        assert_eq!(words(&effects), ["All 122 groups", "71431", "100.0", "950"]);
        // A sort, or a switch back, takes the same filters: nothing read.
        assert!(totals.event(takes(Filters::new())).is_empty());
    }

    #[test]
    fn a_filter_reads_its_folded_totals_then_its_rows() {
        let mut totals = medians();
        totals.event(made("g1", base()));
        totals.event(takes(Filters::new()));
        totals.event(Event::RowsRead {
            asked: asked("g1", 1),
            values: values(&["1", "2", "950"]),
        });
        let effects = totals.event(takes(over(20)));
        assert_eq!(
            effects,
            [
                Effect::ReadFolded {
                    asked: asked("g1", 2),
                    own: Filters::new(),
                    typed: over(20)
                },
                Effect::ReadRows {
                    asked: asked("g1", 2),
                    kept: over(20),
                    rows: 71_431
                },
            ],
            "the row drawn before stays until the folded read lands"
        );
        // The first read's answer, late, is dropped.
        let late = Event::RowsRead {
            asked: asked("g1", 1),
            values: values(&["9"]),
        };
        assert!(totals.event(late).is_empty());
        let effects = totals.event(Event::FoldedRead {
            asked: asked("g1", 2),
            folded: folded(122, 35, vec![Some("70912"), Some("99.3"), None]),
        });
        assert_eq!(words(&effects), ["35 of 122 groups", "70912", "99.3", ""]);
        let effects = totals.event(Event::RowsRead {
            asked: asked("g1", 2),
            values: values(&["1", "2", "960"]),
        });
        assert_eq!(
            words(&effects),
            ["35 of 122 groups", "70912", "99.3", "960"]
        );
    }

    #[test]
    fn a_stop_or_a_refusal_leaves_the_folded_totals_until_the_next_filter() {
        let mut totals = medians();
        totals.event(made("g1", base()));
        totals.event(takes(Filters::new()));
        assert_eq!(totals.asked(), Some(asked("g1", 1)));
        let effects = totals.event(Event::RowsStopped {
            asked: asked("g1", 1),
        });
        assert_eq!(
            words(&effects),
            ["All 122 groups", "71431", "100.0", STOPPED]
        );
        // Never read again by a switch back.
        assert!(totals.event(takes(Filters::new())).is_empty());
        // The next filter reads it again.
        let effects = totals.event(takes(over(20)));
        assert!(
            effects
                .iter()
                .any(|effect| matches!(effect, Effect::ReadRows { asked, .. } if asked.ask == 2))
        );
        totals.event(Event::FoldedRead {
            asked: asked("g1", 2),
            folded: folded(122, 35, vec![Some("70912"), Some("99.3"), None]),
        });
        let effects = totals.event(Event::RowsRefused {
            asked: asked("g1", 2),
        });
        assert_eq!(
            words(&effects),
            ["35 of 122 groups", "70912", "99.3", NOT_READ]
        );
        // A stop's answer after its read landed changes nothing.
        totals.event(takes(Filters::new()));
        totals.event(Event::RowsRead {
            asked: asked("g1", 3),
            values: values(&["1", "2", "950"]),
        });
        let stopped = Event::RowsStopped {
            asked: asked("g1", 3),
        };
        assert!(totals.event(stopped).is_empty());
        assert_eq!(*totals.rows(), FromRows::Read(values(&["1", "2", "950"])));
    }

    #[test]
    fn after_the_engine_stops_the_totals_are_read_again_with_the_rows() {
        let mut totals = medians();
        totals.event(made("g1", base()));
        totals.event(takes(over(20)));
        totals.event(Event::RowsStopped {
            asked: asked("g1", 1),
        });
        totals.event(Event::Forgotten);
        // Nothing is read until the rows are made again.
        assert!(totals.event(takes(over(20))).is_empty());
        totals.event(made("g2", base()));
        let effects = totals.event(takes(over(20)));
        assert!(effects.iter().any(
            |effect| matches!(effect, Effect::ReadFolded { asked, .. } if asked.table == "g2")
        ));
        assert!(
            effects.iter().any(
                |effect| matches!(effect, Effect::ReadRows { asked, .. } if asked.table == "g2")
            )
        );
        // An answer of the table before, numbered alike, is dropped.
        let gone = Event::FoldedFailed {
            asked: asked("g1", 2),
        };
        assert!(totals.event(gone).is_empty());
    }

    #[test]
    fn where_every_total_folds_none_is_read_from_the_rows() {
        let mut totals = Totals::new(
            Grouping::new(
                vec![Key::column("country")],
                vec![Summary::Sum("mass_kg".into())],
                Vec::new(),
            ),
            Filters::new(),
        );
        totals.event(made(
            "g1",
            folded(122, 122, vec![Some("71431"), Some("100.0"), Some("5e6")]),
        ));
        let effects = totals.event(takes(Filters::new()));
        assert_eq!(words(&effects), ["All 122 groups", "71431", "100.0", "5e6"]);
        assert_eq!(*totals.rows(), FromRows::None);
        let effects = totals.event(takes(over(20)));
        assert!(matches!(&effects[..], [Effect::ReadFolded { .. }]));
        // A failed folded read says each folded total wasn't read.
        let effects = totals.event(Event::FoldedFailed {
            asked: asked("g1", 2),
        });
        assert_eq!(words(&effects), [NOT_READ, NOT_READ, NOT_READ, NOT_READ]);
    }

    #[test]
    fn duplicates_own_filter_is_its_rows_while_it_keeps_it() {
        let (grouping, repeated) = crate::group::duplicates(
            &["name".into()],
            Filters::new(),
            &[seiza_duckdb::sql::ColumnInfo::new("name", "VARCHAR")],
        )
        .unwrap();
        let own: Filters = vec![repeated].into();
        let mut totals = Totals::new(grouping, own.clone());
        totals.event(Event::Made(Made {
            table: "g1".into(),
            base: folded(5_000, 5_000, vec![Some("71431")]),
            own_base: Some(Folded::repeated(crate::group::Repeated {
                keys: 87,
                rows: 300,
            })),
            rows: 71_431,
        }));
        let effects = totals.event(takes(own.clone()));
        assert_eq!(words(&effects), ["All 87 groups", "300"]);
        let mut both = own.clone();
        both.extend(over(3).iter().cloned());
        let effects = totals.event(takes(both));
        assert_eq!(
            effects,
            [Effect::ReadFolded {
                asked: asked("g1", 2),
                own: own.clone(),
                typed: over(3)
            }]
        );
        let effects = totals.event(Event::FoldedRead {
            asked: asked("g1", 2),
            folded: folded(87, 40, vec![Some("250")]),
        });
        assert_eq!(words(&effects), ["40 of 87 groups", "250"]);
        // Its chip taken away: every group, the stored read's.
        let effects = totals.event(takes(Filters::new()));
        assert_eq!(words(&effects), ["All 5,000 groups", "71431"]);
        // And a filter typed with it gone is read without it.
        let effects = totals.event(takes(over(3)));
        assert_eq!(
            effects,
            [Effect::ReadFolded {
                asked: asked("g1", 4),
                own: Filters::new(),
                typed: over(3)
            }]
        );
    }

    #[test]
    fn a_duplicate_view_draws_the_totals_it_was_given() {
        let mut totals = medians();
        totals.event(made("g1", base()));
        totals.event(takes(over(20)));
        totals.event(Event::FoldedRead {
            asked: asked("g1", 1),
            folded: folded(122, 35, vec![Some("70912"), Some("99.3"), None]),
        });
        totals.event(Event::RowsRead {
            asked: asked("g1", 1),
            values: values(&["1", "2", "960"]),
        });
        // Its copy's first take draws them on its own table, reading
        // nothing; its next, nothing at all.
        let mut copy = totals.copied();
        let effects = copy.event(takes(over(20)));
        assert_eq!(
            words(&effects),
            ["35 of 122 groups", "70912", "99.3", "960"]
        );
        assert_eq!(effects.len(), 1);
        assert!(copy.event(takes(over(20))).is_empty());
        // One copied while the original's read is out reads its own.
        totals.event(takes(over(30)));
        let mut copy = totals.copied();
        let effects = copy.event(takes(over(30)));
        assert!(
            effects
                .iter()
                .any(|effect| matches!(effect, Effect::ReadRows { .. }))
        );
    }

    #[test]
    fn several_keys_say_the_first_keys_cell_and_leave_the_others_empty() {
        let mut totals = Totals::new(
            Grouping::new(
                vec![Key::column("object_type"), Key::column("status")],
                Vec::new(),
                Vec::new(),
            ),
            Filters::new(),
        );
        totals.event(made(
            "g1",
            folded(40, 40, vec![Some("71431"), Some("100.0")]),
        ));
        let effects = totals.event(takes(Filters::new()));
        assert_eq!(words(&effects), ["All 40 groups", "", "71431", "100.0"]);
    }
}
