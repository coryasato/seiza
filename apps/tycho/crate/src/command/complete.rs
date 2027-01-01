//! Completion: for the bar's text and its caret, the part being typed (a
//! verb, a column, a row), what matches it, and what the line would do on
//! Enter. Synchronous, so it keeps up with typing (`docs/DECISIONS.md`,
//! "Scope", 2026-11-24, "The thread's two proposed items are taken").
//! Offsets are the page's: UTF-16 code units.

use serde::Serialize;

use super::plan::{self, Catalog};
use super::{
    FilterLine, LATER, Parsed, Token, VERBS, groups, parse, quote, split_filter, starts_summary,
    summary_written, tokenize,
};
use crate::filter::{Arity, Direction, Kind, Op};
use crate::group::{Period, Summary};

/// The most items a completion lists.
const MOST: usize = 100;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Completion {
    pub part: Part,
    /// The text an item replaces (UTF-16 offsets): the part being typed.
    pub from: usize,
    pub to: usize,
    pub items: Vec<Item>,
    pub preview: Preview,
    /// The command's parts across the top of the bar, once its verb is one
    /// the bar runs: `pin` then `column`, `hide` then `columns`, `jump`
    /// then `row`, `filter` then `column`, `operator`, and `value`, `sort`
    /// then `column` and `direction`, `clear` then `what`, `find` then
    /// `text`, `undo` alone, a catalog entry its parts (`top` then
    /// `column` and `count`).
    pub slots: Vec<Slot>,
}

/// A part of the command being typed, as the bar's row of parts shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Slot {
    /// The part's value once it's written, else its name (`column`).
    pub text: String,
    /// `done`, `now` (the caret is in it), or `next`.
    pub state: &'static str,
}

/// What the caret is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    /// Nothing to complete: JSON, `undo`'s nothing, a part past the last.
    None,
    Verb,
    Column,
    Row,
    /// A filter's operator, after its column.
    Operator,
    /// A filter's value or values, after its operator.
    Value,
    /// A sort's `asc` or `desc`, after its column.
    Direction,
    /// What `clear` removes.
    Clear,
    /// Find's text.
    Text,
    /// A catalog entry's count, after its column (`top orbit 10`).
    Count,
    /// A grouping key's period, after its `by` (`group launch_date by
    /// year`).
    Period,
    /// A grouping's summaries, after its keys (`sum(mass_kg)`), or what
    /// may follow a key (`by`, a summary).
    Summary,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// What replaces the part: a name quoted where it needs to be.
    pub text: String,
    /// What the list shows: the verb, or the column's name.
    pub label: String,
    /// A verb's hint, a column's type, or a later verb's goal.
    pub detail: String,
    /// A verb of the grammar not built yet.
    pub later: bool,
    /// A column's kind, for its badge: `number`, `text`, `time`, or
    /// `boolean`; none for a verb.
    pub kind: Option<&'static str>,
    /// A part follows it: the bar puts a space after it.
    pub space: bool,
}

impl Item {
    /// A word of the grammar: an operator, a direction, `clear`'s part.
    fn word(text: &str, detail: impl Into<String>, space: bool) -> Self {
        Self {
            text: text.into(),
            label: text.into(),
            detail: detail.into(),
            later: false,
            kind: None,
            space,
        }
    }
}

/// What Enter would do with the whole line.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    /// `empty`; `command` (a typed line) or `action` (JSON, its steps
    /// listed), each step's words in `steps`; `typing` (a part still
    /// matching what's typed, or an address); `refused`, `sentence`,
    /// `later`, or `open`, with `text`.
    pub kind: &'static str,
    pub steps: Vec<String>,
    pub text: Option<String>,
    /// `refused` by a fault, rather than answered.
    pub error: bool,
    /// `command` or `action`: the action as an agent writes it.
    pub json: Option<String>,
    /// `command` or `action`: its last step opens a view of its own,
    /// which reads the shown view: the bar's foot names it (Review 7).
    pub opens: bool,
    /// `command` or `action`: the view it runs in, where that isn't the
    /// one in front (a grouping's, for an action written for the file's
    /// rows), with the line the preview says it in (Context 6).
    pub runs_in: Option<RunsIn>,
    /// `command` or `action`: what the view it reads or is added to holds
    /// already, its filters and its sort (`Plan::holds`); none where it
    /// holds neither.
    pub holds: Option<String>,
    /// `sentence`: its words.
    pub sentence: Option<plan::Sentence>,
}

/// The view an action runs in, and the line that says so.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunsIn {
    pub view: crate::views::ViewId,
    pub line: String,
}

impl Preview {
    fn say(kind: &'static str, text: impl Into<String>, error: bool) -> Self {
        Self {
            kind,
            steps: Vec::new(),
            text: Some(text.into()),
            error,
            json: None,
            opens: false,
            runs_in: None,
            holds: None,
            sentence: None,
        }
    }
}

/// What Enter would do with `text` read whole, never as a part still being
/// typed: an editor's line (the group editor's), which is whole as made,
/// so a refusal the bar holds back while a name is typed is said. Planned
/// against the view in front alone: an editor acts on the view it was
/// opened over, never the one a grouping came from (`plan::plan_here`).
pub fn verdict(text: &str, catalog: Option<&Catalog>) -> Preview {
    preview(text, catalog, false, false, true)
}

/// The completion of `text` with its caret at `caret` (UTF-16), against
/// the open file (`None`: none is open).
pub fn complete(text: &str, caret: usize, catalog: Option<&Catalog>) -> Completion {
    let caret = byte_of(text, caret);
    // A line past the cap is refused unread, its parts too.
    let (part, span, items) = if text.trim_start().starts_with('{') || super::too_long(text) {
        (Part::None, caret..caret, Vec::new())
    } else {
        part_at(text, caret, catalog)
    };
    let after = text[span.end..].trim().is_empty();
    let typing = !items.is_empty() && after;
    // A value or a term not begun, the caret where it goes: the line isn't
    // whole yet, and what's wrong with it is said once something's typed.
    let incomplete =
        typing || (matches!(part, Part::Value | Part::Text) && after && span.is_empty());
    let preview = box_preview(text, catalog)
        .unwrap_or_else(|| preview(text, catalog, typing, incomplete, false));
    let slots = slots(text, part, &preview);
    Completion {
        part,
        from: utf16_of(text, span.start),
        to: utf16_of(text, span.end),
        items,
        preview,
        slots,
    }
}

fn part_at(
    text: &str,
    caret: usize,
    catalog: Option<&Catalog>,
) -> (Part, std::ops::Range<usize>, Vec<Item>) {
    let tokens = tokenize(text);
    // The word the caret is in or just after; else a new one at the caret.
    let at = tokens
        .iter()
        .position(|token| token.start <= caret && caret <= token.end);
    let index = at.unwrap_or_else(|| tokens.iter().filter(|token| token.end < caret).count());
    let span = at.map_or(caret..caret, |at| tokens[at].start..tokens[at].end);
    if index == 0 {
        let typed = typed_part(text, span.start, caret);
        return (Part::Verb, span, verbs(&typed));
    }
    let verb = tokens[0].text.to_lowercase();
    if tokens[0].quoted {
        return (Part::None, caret..caret, Vec::new());
    }
    let rest = &tokens[1..];
    match verb.as_str() {
        "pin" | "unpin" => {
            let Some(span) = name_span(rest, caret) else {
                return (Part::None, caret..caret, Vec::new());
            };
            let typed = typed_part(text, span.start, caret);
            let items = catalog.map_or_else(Vec::new, |catalog| {
                let pin = verb == "pin";
                let view = &catalog.view;
                // `pin` takes a shown column; `unpin` any pinned one.
                columns(&typed, catalog, false, |index| {
                    view.is_pinned(index) != pin && !(pin && view.is_hidden(index))
                })
            });
            (Part::Column, span, items)
        }
        "filter" => filter_part(text, rest, caret, catalog),
        "sort" => sort_part(text, rest, caret, catalog),
        "clear" => clear_part(text, rest, caret, catalog),
        "find" => {
            let start = rest.first().map_or(caret, |token| token.start.min(caret));
            (
                Part::Text,
                start..text.trim_end().len().max(caret),
                Vec::new(),
            )
        }
        "hide" | "show" => {
            let (span, others) = name_at(text, &tokens[1..], caret);
            let typed = typed_part(text, span.start, caret);
            let items = catalog.map_or_else(Vec::new, |catalog| {
                let hide = verb == "hide";
                let view = &catalog.view;
                let named = |index: usize| {
                    let name = view.columns()[index].name.to_lowercase();
                    others.iter().any(|other| other.to_lowercase() == name)
                };
                let mut items = Vec::new();
                // `show all` first, while it's the one name.
                if !hide
                    && others.is_empty()
                    && (0..view.columns().len()).any(|index| view.is_hidden(index))
                    && "all".starts_with(&typed.to_lowercase())
                {
                    let hidden = (0..view.columns().len())
                        .filter(|&index| view.is_hidden(index))
                        .count();
                    items.push(Item {
                        text: "all".into(),
                        label: "all".into(),
                        detail: format!(
                            "{hidden} hidden column{}",
                            if hidden == 1 { "" } else { "s" }
                        ),
                        later: false,
                        kind: None,
                        space: false,
                    });
                }
                items.extend(columns(&typed, catalog, false, |index| {
                    view.is_hidden(index) != hide && !named(index)
                }));
                items
            });
            (Part::Column, span, items)
        }
        "group" => group_part(text, rest, caret, catalog),
        "read" => read_part(text, rest, caret, catalog),
        "rows" => {
            let at = rest
                .iter()
                .position(|token| token.start <= caret && caret <= token.end);
            let span = at.map_or(caret..caret, |at| rest[at].start..rest[at].end);
            let typed = text[span.start..caret].to_lowercase();
            let first = rest.iter().all(|token| token.start >= span.start);
            let grouped = catalog.is_some_and(|catalog| {
                matches!(catalog.view.of(), Some(crate::view::Of::Grouping(_)))
            });
            let mut items = Vec::new();
            if grouped {
                if first && "all".starts_with(&typed) {
                    items.push(Item::word("all", "Every row of the groups in view", false));
                }
                if "null".starts_with(&typed) && !typed.is_empty() {
                    items.push(Item::word("null", "The group with no value", false));
                }
            }
            (Part::Value, span, items)
        }
        word if crate::catalog::entry(word)
            .is_some_and(|entry| entry.which == crate::catalog::Which::Duplicates) =>
        {
            let (span, others) = name_at(text, rest, caret);
            let typed = typed_part(text, span.start, caret);
            let items = catalog.map_or_else(Vec::new, |catalog| {
                let view = &catalog.view;
                columns(&typed, catalog, false, |index| {
                    let name = view.columns()[index].name.to_lowercase();
                    !others.iter().any(|other| other.to_lowercase() == name)
                })
            });
            (Part::Column, span, items)
        }
        word if let Some(entry) = crate::catalog::entry(word) => {
            ask_part(text, entry, rest, caret, catalog)
        }
        // `export`'s format, each said as the file it saves.
        "export" => {
            let at = rest
                .iter()
                .position(|token| token.start <= caret && caret <= token.end);
            if at.map_or(!rest.is_empty(), |at| at > 0) {
                return (Part::None, caret..caret, Vec::new());
            }
            let span = at.map_or(caret..caret, |at| rest[at].start..rest[at].end);
            let typed = text[span.start..caret].to_lowercase();
            let items = crate::export::Format::ALL
                .into_iter()
                .filter(|format| format.as_str().starts_with(&typed))
                .map(|format| {
                    let detail = catalog.map_or_else(
                        || super::export_words(format),
                        |catalog| catalog.export.saves(&catalog.view, format),
                    );
                    Item::word(format.as_str(), detail, false)
                })
                .collect();
            (Part::Value, span, items)
        }
        "jump" => {
            let start = tokens.get(1).map_or(caret, |token| token.start);
            (
                Part::Row,
                start..text.trim_end().len().max(caret),
                Vec::new(),
            )
        }
        _ => (Part::None, caret..caret, Vec::new()),
    }
}

/// A grouping's parts: its keys between commas (each a column, then `by`
/// and a period for a date or a time), a pivot's spread after `across` (a
/// column and its period, as a key's), then its summaries.
fn group_part(
    text: &str,
    rest: &[Token],
    caret: usize,
    catalog: Option<&Catalog>,
) -> (Part, std::ops::Range<usize>, Vec<Item>) {
    let start = rest
        .iter()
        .position(|token| !token.quoted && starts_summary(&token.text));
    if let Some(at) = start
        && caret >= rest[at].start
    {
        return summary_part(text, &rest[at..], caret, catalog);
    }
    let keys = &rest[..start.unwrap_or(rest.len())];
    // `across`, once the caret is past it: the spread is being typed.
    let across = keys
        .iter()
        .position(|token| !token.quoted && token.text.eq_ignore_ascii_case("across"))
        .filter(|&at| at > 0 && keys[at].end < caret);
    // The key the caret is in: the words after the last comma before it,
    // or after `across`.
    let from = across.map_or_else(
        || {
            keys.iter()
                .rposition(|token| !token.quoted && token.text.contains(',') && token.end <= caret)
                .map_or(0, |at| at + 1)
        },
        |at| at + 1,
    );
    let pivot = || Item::word("across", "Spread a column's values across the top", true);
    let current: Vec<Token> = keys[from..]
        .iter()
        .filter(|token| token.start <= caret)
        .cloned()
        .collect();
    let bare_by = |token: &Token| !token.quoted && token.text.eq_ignore_ascii_case("by");
    if let Some(catalog) = catalog {
        // `by` written: its period.
        if let Some(by) = current.iter().rposition(bare_by)
            && by > 0
            && caret > current[by].end
            && current.len() <= by + 2
            && let Some(column) = column_of(&current[..by], catalog)
        {
            let span = current
                .get(by + 1)
                .map_or(caret..caret, |period| period.start..period.end);
            let typed = text[span.start..caret].to_lowercase();
            return (Part::Period, span, periods(catalog, column, &typed));
        }
        // A whole key, a space after it: `by` for a date or a time, and the
        // summaries.
        if let Some(last) = current.last()
            && caret > last.end
            && !last.text.ends_with(',')
            && let Some(column) = column_of(&current, catalog)
        {
            let mut items = Vec::new();
            if Kind::of(&catalog.view.columns()[column]) == Kind::Time {
                items.push(Item::word("by", "Group it by a period", true));
            }
            if across.is_none() {
                items.push(pivot());
            }
            items.extend(summary_starts(""));
            return (Part::Summary, caret..caret, items);
        }
        // A whole key, then the start of `by` or of a summary being typed.
        if let Some((last, names)) = current.split_last()
            && !last.quoted
            && !names.is_empty()
            && caret >= last.start
            && let Some(column) = column_of(names, catalog)
        {
            let typed = text[last.start..caret].to_lowercase();
            let mut items = Vec::new();
            if Kind::of(&catalog.view.columns()[column]) == Kind::Time && "by".starts_with(&typed) {
                items.push(Item::word("by", "Group it by a period", true));
            }
            if across.is_none() && !typed.is_empty() && "across".starts_with(&typed) {
                items.push(pivot());
            }
            items.extend(summary_starts(&typed));
            if !items.is_empty() {
                return (Part::Summary, last.start..last.end, items);
            }
        }
    }
    // The spread's column: any but a key.
    let (span, others) = match across {
        Some(at) => {
            let (span, _) = name_at(text, &keys[at + 1..], caret);
            let (_, mut named) = name_at(text, &keys[..at], keys[at].start);
            named.extend(
                super::groups(&keys[..at])
                    .last()
                    .map(|group| {
                        group
                            .words
                            .iter()
                            .map(|(word, _)| word.as_str())
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .filter(|name| !name.is_empty()),
            );
            (span, named)
        }
        None => name_at(text, keys, caret),
    };
    let typed = typed_part(text, span.start, caret);
    let items = catalog.map_or_else(Vec::new, |catalog| {
        let view = &catalog.view;
        columns(&typed, catalog, true, |index| {
            let name = view.columns()[index].name.to_lowercase();
            !others.iter().any(|other| {
                let other = other.to_lowercase();
                other == name || other.starts_with(&format!("{name} by "))
            })
        })
    });
    (Part::Column, span, items)
}

/// The periods column `column` takes, starting with what's typed: the one
/// its range in the profile suggests first (60 years: `year`; three
/// weeks: `day`), then the rest in their order.
fn periods(catalog: &Catalog, column: usize, typed: &str) -> Vec<Item> {
    let info = &catalog.view.columns()[column];
    let mut periods: Vec<Period> = Period::ALL
        .into_iter()
        .filter(|period| period.takes(info))
        .collect();
    if let Some(first) = catalog
        .spans
        .get(&info.name)
        .and_then(|&(low, high)| first_period(high - low, info))
        && let Some(at) = periods.iter().position(|period| *period == first)
    {
        let first = periods.remove(at);
        periods.insert(0, first);
    }
    periods
        .into_iter()
        .filter(|period| period.as_str().starts_with(typed))
        .map(|period| {
            let detail = match period {
                Period::Weekday => "Monday to Sunday, 1 to 7",
                Period::Hour => "0 to 23",
                _ => "Each period's start",
            };
            Item::word(period.as_str(), detail, false)
        })
        .collect()
}

/// The period a range of `seconds` suggests: about three or more of it
/// across the range, the coarsest that has that.
pub(crate) fn first_period(seconds: f64, column: &seiza_duckdb::sql::ColumnInfo) -> Option<Period> {
    const DAY: f64 = 86_400.0;
    if !seconds.is_finite() || seconds < 0.0 {
        return None;
    }
    Some(if seconds >= 3.0 * 365.0 * DAY {
        Period::Year
    } else if seconds >= 3.0 * 30.0 * DAY {
        Period::Month
    } else if seconds >= 3.0 * 7.0 * DAY {
        Period::Week
    } else if seconds >= 3.0 * DAY || !Period::Hour.takes(column) {
        Period::Day
    } else {
        Period::Hour
    })
}

/// The words a summary starts with: `count`, then each function and its
/// parenthesis, those starting with what's typed.
fn summary_starts(typed: &str) -> Vec<Item> {
    let typed = typed.to_lowercase();
    std::iter::once(Item::word("count", "The rows in each group", true))
        .chain(Summary::FUNCTIONS.iter().map(|function| {
            let detail = match *function {
                "sum" => "The sum of a number column",
                "avg" => "The average of a number column",
                "min" => "The least value of a column",
                "max" => "The greatest value of a column",
                "count" => "A column's values that aren't null",
                "distinct" => "A column's distinct values",
                _ => "The middle value of a column",
            };
            Item::word(&format!("{function}("), detail, false)
        }))
        .filter(|item| item.text.starts_with(&typed))
        .collect()
}

/// A grouping's summary the caret is in: a function's words, or, after its
/// parenthesis, the whole summary of each column it takes (`sum(mass_kg)`,
/// the hardest part to type).
fn summary_part(
    text: &str,
    summaries: &[Token],
    caret: usize,
    catalog: Option<&Catalog>,
) -> (Part, std::ops::Range<usize>, Vec<Item>) {
    let at = summaries
        .iter()
        .position(|token| token.start <= caret && caret <= token.end);
    let span = at.map_or(caret..caret, |at| summaries[at].start..summaries[at].end);
    let typed = text[span.start..caret].trim_start_matches(',').to_owned();
    let span = if span.end > span.start && text[span.start..].starts_with(',') {
        span.start + 1..span.end
    } else {
        span
    };
    let Some((function, column)) = typed.split_once('(') else {
        return (Part::Summary, span, summary_starts(&typed));
    };
    let function = function.to_lowercase();
    let Some(summary) = Summary::read(&format!("{function}(x)")) else {
        return (Part::Summary, span, Vec::new());
    };
    let typed_column = column.trim_start_matches('"');
    let items = catalog.map_or_else(Vec::new, |catalog| {
        columns(typed_column, catalog, true, |index| {
            summary
                .takes()
                .contains(&Kind::of(&catalog.view.columns()[index]))
        })
        .into_iter()
        .map(|item| Item {
            // `item.label` is the column's name as the file has it.
            text: summary_written(&function, &item.label),
            label: format!("{function}({})", item.label),
            ..item
        })
        .collect()
    });
    (Part::Summary, span, items)
}

/// A bare count, as `parse` reads one after an entry's column.
fn is_count(token: &Token) -> bool {
    !token.quoted && token.text.chars().all(|c| c.is_ascii_digit() || c == ',')
}

/// A catalog entry's parts: its column, the columns of a type it takes;
/// then its count, if it takes one, once the column is written.
fn ask_part(
    text: &str,
    entry: &'static crate::catalog::Entry,
    rest: &[Token],
    caret: usize,
    catalog: Option<&Catalog>,
) -> (Part, std::ops::Range<usize>, Vec<Item>) {
    let counted = entry.count_part().is_some();
    if counted && let Some(catalog) = catalog {
        // The caret in or just after a number after the column.
        if let Some((last, names)) = rest.split_last()
            && is_count(last)
            && caret >= last.start
            && caret <= last.end
            && column_of(names, catalog).is_some()
        {
            return (Part::Count, last.start..last.end, Vec::new());
        }
        // The caret past a whole column, a space after it.
        if let Some(last) = rest.last()
            && caret > last.end
        {
            if is_count(last) && rest.len() > 1 {
                return (Part::None, caret..caret, Vec::new());
            }
            if column_of(rest, catalog).is_some() {
                return (Part::Count, caret..caret, Vec::new());
            }
        }
    }
    column_part(text, rest, caret, catalog, counted, |catalog, index| {
        entry.takes(Kind::of(&catalog.view.columns()[index]))
    })
}

/// The span of a command's one column, written in `names` (the words after
/// its verb, or after `clear filter`): a quoted name is one word; bare
/// words run from the first to the last (`pin launch d`), wherever the
/// caret is in them. None with the caret past a quoted name.
fn name_span(names: &[Token], caret: usize) -> Option<std::ops::Range<usize>> {
    match names.first() {
        Some(first) if first.quoted => {
            if caret > first.end {
                None
            } else if caret >= first.start {
                Some(first.start..first.end)
            } else {
                Some(caret..caret)
            }
        }
        Some(first) => {
            let last = names.last().map_or(caret, |token| token.end);
            Some(first.start.min(caret)..last.max(caret))
        }
        None => Some(caret..caret),
    }
}

/// The open file's column `names` names, as `plan` resolves it: one word,
/// or bare words as one name.
fn column_of(names: &[Token], catalog: &Catalog) -> Option<usize> {
    let text = match names {
        [] => return None,
        [one] => one.text.clone(),
        _ if names.iter().all(|token| !token.quoted) => names
            .iter()
            .map(|token| token.text.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        _ => return None,
    };
    let name = super::Name {
        text,
        spaced: names.len() > 1,
        quoted: false,
        number: None,
    };
    plan::resolve(&name, catalog.view.columns()).ok()
}

/// A column part over `names`: the file's columns matching what's typed.
fn column_part(
    text: &str,
    names: &[Token],
    caret: usize,
    catalog: Option<&Catalog>,
    space: bool,
    takes: impl Fn(&Catalog, usize) -> bool,
) -> (Part, std::ops::Range<usize>, Vec<Item>) {
    let Some(span) = name_span(names, caret) else {
        return (Part::None, caret..caret, Vec::new());
    };
    let typed = typed_part(text, span.start, caret);
    let items = catalog.map_or_else(Vec::new, |catalog| {
        columns(&typed, catalog, space, |index| takes(catalog, index))
    });
    (Part::Column, span, items)
}

/// A part after a column: the column's words then the caret past them, or
/// the caret in a last word that starts one of `words` (which `matching`
/// lists for what's typed). The column, the part's span, and what's typed.
fn after_column(
    text: &str,
    words: &[Token],
    caret: usize,
    catalog: &Catalog,
    matching: impl Fn(usize, &str) -> bool,
) -> Option<(usize, std::ops::Range<usize>, String)> {
    let last = words.last()?;
    if caret > last.end {
        let column = column_of(words, catalog)?;
        return Some((column, caret..caret, String::new()));
    }
    let (last, names) = words.split_last()?;
    if last.quoted || caret < last.start || names.is_empty() {
        return None;
    }
    let column = column_of(names, catalog)?;
    let typed = text[last.start..caret].to_owned();
    matching(column, &typed).then_some((column, last.start..last.end, typed))
}

/// The operators column `column`'s type takes, those starting with what's
/// typed, each with its words.
fn operators(catalog: &Catalog, column: usize, typed: &str) -> Vec<Item> {
    let kind = Kind::of(&catalog.view.columns()[column]);
    // Its words a space apart: `is  n` is `is n`.
    let mut words = typed.split_whitespace().collect::<Vec<_>>().join(" ");
    if typed.ends_with(char::is_whitespace) && !words.is_empty() {
        words.push(' ');
    }
    let typed = words.to_lowercase();
    kind.ops()
        .filter(|op| {
            // `not null` is read as `is not null` too.
            op.as_str().starts_with(&typed)
                || (*op == Op::NotNull && "is not null".starts_with(&typed))
        })
        .map(|op| Item::word(op.as_str(), op.words(kind), op.arity() != Arity::None))
        .collect()
}

fn filter_part(
    text: &str,
    rest: &[Token],
    caret: usize,
    catalog: Option<&Catalog>,
) -> (Part, std::ops::Range<usize>, Vec<Item>) {
    let FilterLine { column, op, values } = split_filter(rest);
    let any = |_: &Catalog, _: usize| true;
    let Some(op) = op else {
        // No operator yet: one after a whole column, or the column.
        if let Some(catalog) = catalog
            && let Some((index, span, typed)) =
                after_column(text, &column, caret, catalog, |index, typed| {
                    !operators(catalog, index, typed).is_empty()
                })
        {
            return (Part::Operator, span, operators(catalog, index, &typed));
        }
        return column_part(text, &column, caret, catalog, true, any);
    };
    if caret < op.start {
        return column_part(text, &column, caret, catalog, true, any);
    }
    let resolved = catalog.and_then(|catalog| Some((catalog, column_of(&column, catalog)?)));
    // In the operator, or after an `is` or a `not` still to be finished,
    // its next word (`is n`) the operator's too.
    let unfinished = matches!(op.text.as_str(), "is" | "not" | "is not");
    let finishing = match values.as_slice() {
        [] => true,
        [word] => !word.quoted && caret <= word.end,
        _ => false,
    };
    if caret <= op.end || (unfinished && finishing) {
        let end = values.first().map_or(op.end, |word| word.end);
        let span = op.start..end.max(caret);
        let items = resolved.map_or_else(Vec::new, |(catalog, index)| {
            operators(catalog, index, &text[op.start..caret])
        });
        return (Part::Operator, span, items);
    }
    let Some(read) = Op::read(&op.text) else {
        return (Part::None, caret..caret, Vec::new());
    };
    // The value the caret is in, or a new one at it.
    let at = values
        .iter()
        .position(|value| value.start <= caret && caret <= value.end);
    let span = at.map_or(caret..caret, |at| values[at].start..values[at].end);
    let typed = text[span.start..caret].to_lowercase();
    let mut items = Vec::new();
    if read == Op::Between {
        // `and` after the first value.
        let second = match at {
            Some(1) => true,
            None => values.len() == 1 && caret > values[0].end,
            _ => false,
        };
        if second && "and".starts_with(&typed) {
            items.push(Item::word("and", "Then the second value", true));
        }
    } else if read.arity() == Arity::One
        && let Some((catalog, index)) = resolved
        && Kind::of(&catalog.view.columns()[index]) == Kind::Boolean
    {
        items.extend(
            ["true", "false"]
                .into_iter()
                .filter(|word| word.starts_with(&typed))
                .map(|word| Item::word(word, "", false)),
        );
    }
    (Part::Value, span, items)
}

/// The directions of column `column`, its type's first first, those
/// starting with what's typed.
fn directions(catalog: &Catalog, column: usize, typed: &str) -> Vec<Item> {
    let info = &catalog.view.columns()[column];
    let kind = Kind::of(info);
    let first = crate::filter::first_direction(info);
    let other = match first {
        Direction::Asc => Direction::Desc,
        Direction::Desc => Direction::Asc,
    };
    let typed = typed.to_lowercase();
    [first, other]
        .into_iter()
        .filter(|direction| direction.as_str().starts_with(&typed))
        .map(|direction| Item::word(direction.as_str(), kind.order_words(direction), false))
        .collect()
}

fn sort_part(
    text: &str,
    rest: &[Token],
    caret: usize,
    catalog: Option<&Catalog>,
) -> (Part, std::ops::Range<usize>, Vec<Item>) {
    if let Some(catalog) = catalog
        && let Some((index, span, typed)) =
            after_column(text, rest, caret, catalog, |index, typed| {
                !directions(catalog, index, typed).is_empty()
            })
        && catalog.view.sorts_by(index)
    {
        return (Part::Direction, span, directions(catalog, index, &typed));
    }
    // A whole sort, the caret past its direction: nothing more.
    if let Some((last, names)) = rest.split_last()
        && caret > last.end
        && !last.quoted
        && ["asc", "desc"].contains(&last.text.to_lowercase().as_str())
        && catalog.is_some_and(|catalog| column_of(names, catalog).is_some())
    {
        return (Part::None, caret..caret, Vec::new());
    }
    column_part(text, rest, caret, catalog, true, |catalog, index| {
        catalog.view.sorts_by(index)
    })
}

fn clear_part(
    text: &str,
    rest: &[Token],
    caret: usize,
    catalog: Option<&Catalog>,
) -> (Part, std::ops::Range<usize>, Vec<Item>) {
    match rest.first() {
        Some(first) if caret > first.end => {
            if !first.quoted && first.text.eq_ignore_ascii_case("filter") {
                // `clear filter` takes a column with a filter on it.
                column_part(text, &rest[1..], caret, catalog, false, |catalog, index| {
                    let name = &catalog.view.columns()[index].name;
                    catalog
                        .view
                        .filters()
                        .iter()
                        .any(|filter| &filter.column == name)
                })
            } else {
                (Part::None, caret..caret, Vec::new())
            }
        }
        first => {
            // The caret in the gap before the word: from the caret.
            let span = first.map_or(caret..caret, |first| first.start.min(caret)..first.end);
            let typed = text[span.start..caret].to_lowercase();
            let items = catalog.map_or_else(Vec::new, |catalog| {
                let view = &catalog.view;
                let filters = view.filters().len();
                let sort = view.sort().map(|(index, direction)| {
                    let info = &view.columns()[index];
                    format!("{}, {}", info.name, Kind::of(info).order_words(direction))
                });
                let mut items = Vec::new();
                if filters > 0 {
                    items.push(Item::word("filter", "Every filter on a column", true));
                    items.push(Item::word(
                        "filters",
                        if filters == 1 {
                            "The one filter".to_owned()
                        } else {
                            format!("All {filters} filters")
                        },
                        false,
                    ));
                }
                if let Some(sort) = &sort {
                    items.push(Item::word("sort", sort.clone(), false));
                }
                if filters > 0 && sort.is_some() {
                    items.push(Item::word("all", "The filters and the sort", false));
                }
                items.retain(|item| item.text.starts_with(&typed));
                items
            });
            (Part::Clear, span, items)
        }
    }
}

/// `read`'s parts, each change between commas: a setting's word or one of
/// the file's columns, then the words that follow it. The settings come
/// first, then the columns (the sniffer's, which are the file's in every
/// view).
fn read_part(
    text: &str,
    rest: &[Token],
    caret: usize,
    catalog: Option<&Catalog>,
) -> (Part, std::ops::Range<usize>, Vec<Item>) {
    // The change the caret is in starts after the last comma before it.
    let mut start = rest.first().map_or(caret, |first| first.start.min(caret));
    let mut commas = 0;
    for token in rest.iter().filter(|token| !token.quoted) {
        for (at, _) in token.text.match_indices(',') {
            commas += 1;
            if token.start + at < caret {
                start = token.start + at + 1;
            }
        }
    }
    let before = tokenize(&text[start..caret]);
    let typing = before
        .last()
        .is_some_and(|last| start + last.end == caret && (last.quoted || !last.text.is_empty()));
    // A name begun in quotes is a column's, never a setting's word.
    let quoted = typing && before.last().is_some_and(|last| last.quoted);
    let (words, typed, from) = match before.split_last() {
        Some((last, words)) if typing => (words, last.text.clone(), start + last.start),
        _ => (before.as_slice(), String::new(), caret),
    };
    // To the end of the word the caret is in.
    let to = caret
        + text[caret..]
            .find(|c: char| c.is_whitespace() || c == ',')
            .unwrap_or(text.len() - caret);
    let span = from..to;
    let typed = typed.to_lowercase();
    let bare: Vec<Option<String>> = words
        .iter()
        .map(|word| (!word.quoted).then(|| word.text.to_lowercase()))
        .collect();
    let bare: Vec<Option<&str>> = bare.iter().map(Option::as_deref).collect();
    let word = |text: &str, detail: &str| Item::word(text, detail, false);
    // A workbook's sheet takes its own settings, and a column as dates.
    let sheet = catalog
        .and_then(|catalog| catalog.reading.as_ref())
        .and_then(|reading| reading.sheet.as_ref());
    let (part, mut items) = match bare.as_slice() {
        [] => {
            let mut items = match sheet {
                None => vec![
                    Item::word("dates", "Day, month, or year first", true),
                    Item::word("numbers", "1,234.56 or 1.234,56", true),
                    Item::word("delimiter", "Comma, semicolon, tab, or pipe", true),
                    Item::word("first row as", "Names or data", true),
                ],
                Some(of) => {
                    let mut items = vec![
                        Item::word("header row", "The sheet's row that names the columns", true),
                        word("header none", "Every row is data"),
                    ];
                    let others = of.sheets.iter().filter(|sheet| sheet.cells).count() > 1;
                    if others && commas == 0 {
                        items.push(Item::word("sheet", "Another sheet of the workbook", true));
                    }
                    items
                }
            };
            // Alone on its line.
            if commas == 0 {
                items.push(word("as found", "Drop every correction"));
            }
            items.retain(|item| !quoted && item.text.starts_with(&typed));
            if let Some(reading) = catalog.and_then(|catalog| catalog.reading.as_ref()) {
                let starts = reading
                    .sniffed
                    .iter()
                    .filter(|info| info.name.to_lowercase().starts_with(&typed));
                let holds = reading.sniffed.iter().filter(|info| {
                    let name = info.name.to_lowercase();
                    !name.starts_with(&typed) && name.contains(&typed)
                });
                items.extend(starts.chain(holds).take(MOST).map(|info| Item {
                    text: super::read_name(&info.name),
                    label: info.name.clone(),
                    detail: crate::nested::type_shown(&info.data_type),
                    later: false,
                    kind: Some(kind(info)),
                    space: true,
                }));
            }
            return (Part::Column, span, items);
        }
        [Some("header")] => (
            Part::Value,
            vec![
                Item::word("row", "Its number in the sheet", true),
                word("none", "Every row is data"),
            ],
        ),
        [Some("sheet")] => (
            Part::Value,
            sheet
                .map(|of| {
                    let read = of
                        .sheets
                        .iter()
                        .filter(|sheet| sheet.cells && sheet.name != of.name);
                    read.take(MOST)
                        .map(|sheet| Item {
                            text: super::quoted(&sheet.name),
                            label: sheet.name.clone(),
                            detail: if sheet.hidden {
                                "hidden in the workbook".into()
                            } else {
                                String::new()
                            },
                            later: false,
                            kind: None,
                            space: false,
                        })
                        .collect()
                })
                .unwrap_or_default(),
        ),
        [Some("dates")] => (
            Part::Value,
            vec![
                word("day first", "03/10/2026 is 3 October"),
                word("month first", "03/10/2026 is 10 March"),
                word("year first", "2026/10/03 is 3 October"),
            ],
        ),
        [Some("dates"), Some("day" | "month" | "year")] => (Part::Value, vec![word("first", "")]),
        [Some("numbers")] => (
            Part::Value,
            vec![
                word("decimal comma", "1.234,56"),
                word("decimal point", "1,234.56"),
                word("as found", "As Tycho found them"),
            ],
        ),
        [Some("numbers"), Some("decimal")] => (
            Part::Value,
            vec![word("comma", "1.234,56"), word("point", "1,234.56")],
        ),
        [Some("delimiter")] => (
            Part::Value,
            crate::read::Delimiter::ALL
                .into_iter()
                .map(|delimiter| word(delimiter.word(), ""))
                .collect(),
        ),
        [Some("first")] => (
            Part::Value,
            vec![
                word("row as data", "The columns are column0, column1, …"),
                word("row as names", "The first row names the columns"),
            ],
        ),
        [Some("first"), Some("row")] => {
            (Part::Value, vec![word("as data", ""), word("as names", "")])
        }
        [Some("first"), Some("row"), Some("as")] => {
            (Part::Value, vec![word("data", ""), word("names", "")])
        }
        [Some("as")] | [Some("numbers"), Some("as")] => (Part::Value, vec![word("found", "")]),
        // A change with all its words: nothing more, until a comma.
        [Some("dates"), Some(_), Some("first")]
        | [Some("numbers"), Some("decimal"), Some(_)]
        | [Some("numbers" | "as"), Some("found")]
        | [Some("numbers"), Some("as"), Some("found")]
        | [Some("delimiter"), Some(_)]
        | [Some("first"), Some("row"), Some("as"), Some(_)]
        | [Some("header"), Some("none")]
        | [Some("header"), Some("row"), ..]
        | [Some("sheet"), _, ..]
        | [
            _,
            ..,
            Some("as"),
            Some("text" | "numbers" | "dates" | "found"),
        ] => (Part::None, Vec::new()),
        // A column, then what it's read as.
        [.., Some("as")] if sheet.is_some() => (
            Part::Value,
            vec![
                word("text", "Every value as written, an error too"),
                word("numbers", "Its cells that aren't numbers left empty"),
                word("dates", "Its cells that aren't dates left empty"),
                word("found", "As its cells are"),
            ],
        ),
        [.., Some("as")] => (
            Part::Value,
            vec![
                word("text", "Its values as the file writes them"),
                word("numbers", "A column kept as text, as numbers"),
                word("found", "As Tycho found it"),
            ],
        ),
        _ if sheet.is_some() => (
            Part::Value,
            vec![
                word("as text", "Every value as written, an error too"),
                word("as numbers", "Its cells that aren't numbers left empty"),
                word("as dates", "Its cells that aren't dates left empty"),
                word("as found", "As its cells are"),
            ],
        ),
        _ => (
            Part::Value,
            vec![
                word("as text", "Its values as the file writes them"),
                word("as numbers", "A column kept as text, as numbers"),
                word("as found", "As Tycho found it"),
            ],
        ),
    };
    // A sheet's name is matched as it's typed, in quotes or not.
    let typed = typed.trim_start_matches('"').to_owned();
    items.retain(|item| {
        item.text.starts_with(&typed) || item.label.to_lowercase().starts_with(&typed)
    });
    (part, span, items)
}

/// What's typed of the part from `start` to the caret, a quote opening it
/// taken off.
fn typed_part(text: &str, start: usize, caret: usize) -> String {
    let typed = &text[start..caret.max(start)];
    match typed.strip_prefix('"') {
        Some(quoted) => tokenize(&format!("\"{quoted}"))
            .first()
            .map_or_else(String::new, |token: &Token| token.text.clone()),
        None => typed.to_owned(),
    }
}

fn verbs(typed: &str) -> Vec<Item> {
    let typed = typed.to_lowercase();
    let built = VERBS
        .iter()
        .filter(|(verb, _)| verb.starts_with(&typed))
        .map(|(verb, hint)| Item {
            text: (*verb).into(),
            label: (*verb).into(),
            detail: (*hint).into(),
            later: false,
            kind: None,
            // `undo` and `sql` take nothing after them.
            space: !matches!(*verb, "undo" | "sql"),
        });
    let asks = crate::catalog::ENTRIES
        .iter()
        .filter(|entry| entry.name.starts_with(&typed))
        .map(|entry| Item {
            text: entry.name.into(),
            label: entry.name.into(),
            detail: entry.hint.into(),
            later: false,
            kind: None,
            space: true,
        });
    // The later verbs only once something is typed: an empty bar lists
    // what runs.
    let later = LATER
        .iter()
        .filter(|(verb, _)| !typed.is_empty() && verb.starts_with(&typed))
        .map(|(verb, goal)| Item {
            text: (*verb).into(),
            label: (*verb).into(),
            detail: format!("Comes with {goal}"),
            later: true,
            kind: None,
            space: false,
        });
    built.chain(asks).chain(later).collect()
}

/// The name the caret is in, of a command that takes several between
/// commas: its span (from its first word to its last, or the caret alone
/// for a new one), and the other names already written.
fn name_at(text: &str, rest: &[Token], caret: usize) -> (std::ops::Range<usize>, Vec<String>) {
    let groups = groups(rest);
    // The commas outside quotes, in order: group `n` starts after the
    // `n`th.
    let mut commas = Vec::new();
    for token in rest.iter().filter(|token| !token.quoted) {
        commas.extend(
            token
                .text
                .match_indices(',')
                .map(|(at, _)| token.start + at),
        );
    }
    let at = commas.iter().filter(|&&comma| comma < caret).count();
    // The caret in a name, or in the gap before one: that name, from the
    // caret if it's before it (as `pin`'s gap is), replaced whole.
    let span = match groups.get(at).and_then(|group| group.span) {
        Some((start, end)) => start.min(caret)..end.max(caret),
        None => caret..caret,
    };
    let span = span.start.min(text.len())..span.end.min(text.len());
    let others = groups
        .iter()
        .enumerate()
        .filter(|(index, group)| *index != at && !group.words.is_empty())
        .map(|(_, group)| {
            group
                .words
                .iter()
                .map(|(word, _)| word.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    (span, others)
}

/// The columns a verb could take (`takes`), in the order drawn, those
/// starting with what's typed first, then those holding it; `space` when a
/// part follows the column.
fn columns(
    typed: &str,
    catalog: &Catalog,
    space: bool,
    takes: impl Fn(usize) -> bool,
) -> Vec<Item> {
    let typed = typed.to_lowercase();
    let view = &catalog.view;
    let side: Vec<usize> = view
        .order()
        .iter()
        .copied()
        .filter(|&index| takes(index))
        .collect();
    let name = |index: usize| view.columns()[index].name.to_lowercase();
    let starts = side
        .iter()
        .filter(|&&index| name(index).starts_with(&typed));
    let holds = side.iter().filter(|&&index| {
        let name = name(index);
        !name.starts_with(&typed) && name.contains(&typed)
    });
    starts
        .chain(holds)
        .take(MOST)
        .map(|&index| {
            let info = &view.columns()[index];
            Item {
                text: quote(&info.name),
                label: info.name.clone(),
                detail: catalog
                    .lines
                    .get(&info.name)
                    .cloned()
                    .unwrap_or_else(|| crate::nested::type_shown(&info.data_type)),
                later: false,
                kind: Some(kind(info)),
                space,
            }
        })
        .collect()
}

/// The bar's answer before the grammar's: an address, or anything with no
/// file open, on the page as it was served. As the line is typed, the first box's line and an address not yet
/// whole (`https://`) are plain answers, and only an address refused for
/// what it holds (`http://`, a password) is a fault; Enter says each
/// refused address as a fault (`Workbench::run_command`). None: the
/// grammar's to read.
fn box_preview(text: &str, catalog: Option<&Catalog>) -> Option<Preview> {
    use crate::remote::{Answer, NotTaken, answer};
    match answer(text, catalog.is_some(), crate::remote::served_remote()) {
        Answer::Grammar => None,
        Answer::Refused { words, address } => Some(Preview::say(
            "refused",
            words,
            matches!(
                address,
                Some(NotTaken::Insecure | NotTaken::Loopback | NotTaken::Credentials)
            ),
        )),
        Answer::Ask(address) => Some(Preview::say(
            "url",
            crate::remote::enter_asks(&address),
            false,
        )),
        // Over a file still shown, Enter asks first (Context 7).
        Answer::Open(address) => Some(Preview::say(
            "url",
            match catalog {
                Some(catalog) => {
                    crate::remote::enter_asks_over(&address, &catalog.view.source().name)
                }
                None => crate::remote::enter_opens(&address),
            },
            false,
        )),
    }
}

/// What Enter would do: `typing` while the part being typed has matches,
/// `incomplete` (`typing`, or a value or a term to come) hiding a line
/// that doesn't parse yet; `here`, planned against the view in front
/// alone.
fn preview(
    text: &str,
    catalog: Option<&Catalog>,
    typing: bool,
    incomplete: bool,
    here: bool,
) -> Preview {
    match parse(text) {
        Parsed::Empty => Preview {
            kind: "empty",
            steps: Vec::new(),
            text: None,
            error: false,
            json: None,
            opens: false,
            runs_in: None,
            holds: None,
            sentence: None,
        },
        Parsed::Sentence => Preview {
            sentence: Some(plan::SENTENCE),
            ..Preview::say("sentence", plan::SENTENCE.heading, false)
        },
        Parsed::Later { verb, goal, step } => {
            Preview::say("later", plan::later(verb, goal, step), false)
        }
        Parsed::Open => Preview::say("open", plan::OPEN, false),
        Parsed::Error(_) if incomplete => Preview::say("typing", "", false),
        Parsed::Error(why) => Preview::say("refused", why, true),
        Parsed::Action { steps, form } => {
            let Some(catalog) = catalog else {
                // The bar's answered before this ([`box_preview`]).
                return Preview::say("refused", crate::remote::FIRST_BOX, false);
            };
            let planned = if here {
                plan::plan_here(&steps, catalog)
            } else {
                plan::plan(&steps, catalog)
            };
            match planned {
                Ok(plan) => Preview {
                    kind: match form {
                        super::Form::Typed => "command",
                        super::Form::Json => "action",
                    },
                    json: Some(plan.json()),
                    opens: plan.opens.is_some(),
                    runs_in: plan.runs_in.as_ref().map(|runs_in| RunsIn {
                        view: runs_in.view,
                        line: runs_in.line(),
                    }),
                    holds: plan.holds,
                    steps: plan.steps.into_iter().map(|step| step.words).collect(),
                    text: None,
                    error: false,
                    sentence: None,
                },
                Err(_) if typing => Preview::say("typing", "", false),
                Err(refusal) => Preview::say("refused", refusal.to_string(), refusal.error),
            }
        }
    }
}

/// A column's kind for its badge, as the table lays it out.
fn kind(info: &seiza_duckdb::sql::ColumnInfo) -> &'static str {
    crate::table::type_name(info)
}

/// The parts of a typed command whose verb the bar runs: the verb, then
/// what it takes, each `done`, `now`, or `next`. A part is shown by its
/// name (`column`) until it's written and the caret has gone past it; a
/// whole command shows what's written of each.
fn slots(text: &str, part: Part, preview: &Preview) -> Vec<Slot> {
    let tokens = tokenize(text);
    let Some(first) = tokens.first().filter(|token| !token.quoted) else {
        return Vec::new();
    };
    let verb = first.text.to_lowercase();
    let rest = &tokens[1..];
    let span = |tokens: &[Token]| match (tokens.first(), tokens.last()) {
        (Some(first), Some(last)) => Some(text[first.start..last.end].to_owned()),
        _ => None,
    };
    let all = span(rest);
    let (names, written): (&[&str], Vec<Option<String>>) = match verb.as_str() {
        "pin" | "unpin" => (&["column"], vec![all]),
        "hide" | "show" => (&["columns"], vec![all]),
        "jump" => (&["row"], vec![all]),
        "find" => (&["text"], vec![all]),
        "undo" | "sql" => (&[], Vec::new()),
        "export" => (&["format"], vec![all]),
        "rows" => (&["values"], vec![all]),
        "read" => (&["changes"], vec![all]),
        "group" => {
            let at = rest
                .iter()
                .position(|token| !token.quoted && starts_summary(&token.text));
            match at {
                Some(at) => (
                    &["columns", "summaries"],
                    vec![span(&rest[..at]), span(&rest[at..])],
                ),
                None => (&["columns", "summaries"], vec![all, None]),
            }
        }
        word if crate::catalog::entry(word)
            .is_some_and(|entry| entry.which == crate::catalog::Which::Duplicates) =>
        {
            (&["columns"], vec![all])
        }
        word if let Some(entry) = crate::catalog::entry(word) => match rest.split_last() {
            Some((last, names))
                if entry.count_part().is_some() && !names.is_empty() && is_count(last) =>
            {
                (
                    &["column", "count"],
                    vec![span(names), Some(last.text.clone())],
                )
            }
            _ if entry.count_part().is_some() => (&["column", "count"], vec![all, None]),
            _ => (&["column"], vec![all]),
        },
        "filter" => {
            let line = split_filter(rest);
            (
                &["column", "operator", "value"],
                vec![
                    span(&line.column),
                    line.op.map(|op| text[op.start..op.end].to_owned()),
                    span(&line.values),
                ],
            )
        }
        "sort" => {
            let direction = rest.split_last().filter(|(last, names)| {
                !names.is_empty()
                    && !last.quoted
                    && ["asc", "desc"].contains(&last.text.to_lowercase().as_str())
            });
            match direction {
                Some((last, names)) => (
                    &["column", "direction"],
                    vec![span(names), Some(last.text.clone())],
                ),
                None => (&["column", "direction"], vec![all, None]),
            }
        }
        "clear" => match rest.split_first() {
            Some((what, names)) if !what.quoted && what.text.eq_ignore_ascii_case("filter") => (
                &["what", "column"],
                vec![Some(what.text.clone()), span(names)],
            ),
            _ => (&["what"], vec![all]),
        },
        _ => return Vec::new(),
    };
    let whole = preview.kind == "command";
    let now = match part {
        Part::Column | Part::Value if names == ["changes"] => Some(0),
        Part::Column => names.iter().position(|name| name.starts_with("column")),
        Part::Row | Part::Clear | Part::Text | Part::Period => Some(0),
        Part::Value if names == ["values"] || names == ["format"] => Some(0),
        Part::Summary => Some(1),
        Part::Operator | Part::Direction | Part::Count => Some(1),
        Part::Value => Some(2),
        Part::Verb | Part::None => None,
    };
    let mut slots = vec![Slot {
        text: verb,
        state: if part == Part::Verb && !whole {
            "now"
        } else {
            "done"
        },
    }];
    for (index, (name, written)) in names.iter().zip(written).enumerate() {
        let slot = match written {
            // A part a whole command may leave out (a sort's direction):
            // shown while the caret is in it, else not.
            None if now == Some(index) => Slot {
                text: (*name).into(),
                state: "now",
            },
            None if whole => continue,
            Some(written) if whole => Slot {
                text: written,
                state: "done",
            },
            _ if now == Some(index) => Slot {
                text: (*name).into(),
                state: "now",
            },
            Some(written) if now.is_some_and(|now| index < now) => Slot {
                text: written,
                state: "done",
            },
            _ => Slot {
                text: (*name).into(),
                state: "next",
            },
        };
        slots.push(slot);
    }
    slots
}

/// The byte offset of UTF-16 offset `units` in `text`, clamped to its end
/// and to a character's start.
fn byte_of(text: &str, units: usize) -> usize {
    let mut counted = 0;
    for (at, c) in text.char_indices() {
        if counted >= units {
            return at;
        }
        counted += c.len_utf16();
    }
    text.len()
}

fn utf16_of(text: &str, byte: usize) -> usize {
    text[..byte].encode_utf16().count()
}

#[cfg(test)]
mod tests {
    use seiza_duckdb::sql::ColumnInfo;

    use super::*;
    use crate::view::{Controller, SourceKind, SourceView};

    fn catalog() -> Catalog {
        let file = [
            ColumnInfo::new("id", "BIGINT"),
            ColumnInfo::new("launch date", "DATE"),
            ColumnInfo::new("mag", "DOUBLE"),
            ColumnInfo::new("magType", "VARCHAR"),
            ColumnInfo::new("日付", "DATE"),
        ];
        let mut view = Controller::of_file(
            SourceView {
                kind: SourceKind::Parquet,
                name: "quakes.parquet".into(),
                rows: 25_000,
                read: None,
                sheet: None,
            },
            &file,
        );
        view.pin(0).unwrap();
        Catalog {
            view,
            loading: false,
            lines: Default::default(),
            spans: Default::default(),
            building: None,
            reading: None,
            export: Default::default(),
            numbered: Default::default(),
            name: "All rows".into(),
            grouped_from: Default::default(),
        }
    }

    fn at_end(text: &str) -> Completion {
        complete(text, text.encode_utf16().count(), Some(&catalog()))
    }

    /// Typed or pasted, an action written for the file's rows over a
    /// grouping says before Enter that it runs in the view the grouping
    /// came from (Context 6).
    #[test]
    fn the_preview_says_where_an_action_over_a_grouping_runs() {
        let file = catalog();
        let Some(plan::Opening::Group(grouping)) = plan::plan(
            &match parse("group magType") {
                Parsed::Action { steps, .. } => steps,
                other => panic!("{other:?}"),
            },
            &file,
        )
        .unwrap()
        .opens
        else {
            panic!("no grouping");
        };
        let columns = grouping.columns(file.view.columns()).unwrap();
        let by = Catalog {
            view: Controller::made_of(
                file.view.view().source,
                &columns,
                crate::view::Of::Grouping(grouping),
            ),
            name: "By magType".into(),
            grouped_from: plan::GroupedFrom {
                columns: file.view.columns().to_vec(),
                view: Some(Box::new(plan::Source {
                    id: crate::views::ALL_ROWS,
                    name: "All rows".into(),
                    catalog: file.clone(),
                })),
            },
            ..file.clone()
        };
        let line = r#"Runs in "All rows": this view is a grouping."#;
        for text in [
            "filter mag > 4",
            r#"{"filter": {"column": "mag", "op": ">", "value": 4}}"#,
        ] {
            let preview = complete(text, text.encode_utf16().count(), Some(&by)).preview;
            assert_eq!(
                preview.runs_in,
                Some(RunsIn {
                    view: crate::views::ALL_ROWS,
                    line: line.into()
                }),
                "{text}: {preview:?}"
            );
        }
        // The grouping's own column runs in front, saying nothing more.
        let own = complete("filter count > 4", 16, Some(&by)).preview;
        assert_eq!((own.kind, own.runs_in), ("command", None));
        // An editor's verdict is the view in front's alone: the group
        // editor over a grouping is refused as before, never sent on.
        let editor = verdict("group mag", Some(&by));
        assert_eq!((editor.kind, editor.runs_in), ("refused", None));
        assert_eq!(verdict("filter count > 4", Some(&by)).kind, "command");
    }

    /// `catalog` with `text` run in its view.
    fn after(catalog: &Catalog, text: &str) -> Catalog {
        let Parsed::Action { steps, .. } = parse(text) else {
            panic!("{text} isn't an action");
        };
        Catalog {
            view: plan::plan(&steps, catalog).unwrap().view,
            ..catalog.clone()
        }
    }

    /// The preview's line of what the view holds, for `text` over
    /// `catalog`, typed and as JSON alike.
    fn holds(texts: [&str; 2], catalog: &Catalog) -> Option<String> {
        let [typed, json] = texts.map(|text| {
            let preview = complete(text, text.encode_utf16().count(), Some(catalog)).preview;
            assert!(
                matches!(preview.kind, "command" | "action"),
                "{text}: {preview:?}"
            );
            preview.holds
        });
        assert_eq!(typed, json, "{texts:?}");
        typed
    }

    #[test]
    fn the_preview_says_what_the_view_holds() {
        let top = ["top magType", r#"{"top": {"column": "magType"}}"#];
        let pin = ["pin mag", r#"{"pin": {"column": "mag"}}"#];
        let fresh = catalog();
        // Nothing held, nothing said: a fresh view, a find, hidden and
        // pinned columns.
        assert_eq!(holds(top, &fresh), None);
        assert_eq!(holds(["find quake", r#"{"find": "quake"}"#], &fresh), None);
        let hidden = after(&after(&fresh, "hide mag"), "pin magType");
        assert_eq!(holds(top, &hidden), None);
        // A filter by its column; a sort; both.
        let filtered = after(&fresh, "filter mag > 4");
        let said = r#"The view "All rows" holds a filter on "mag"."#;
        assert_eq!(holds(top, &filtered).as_deref(), Some(said));
        assert_eq!(holds(pin, &filtered).as_deref(), Some(said));
        let sorted = after(&fresh, "sort mag desc");
        assert_eq!(
            holds(top, &sorted).as_deref(),
            Some(r#"The view "All rows" holds a sort by "mag"."#)
        );
        let both = after(&filtered, r#"sort "launch date""#);
        assert_eq!(
            holds(top, &both).as_deref(),
            Some(r#"The view "All rows" holds a filter on "mag" and a sort by "launch date"."#)
        );
        // Two filters on one column are one column named; three columns
        // named; four counted.
        let twice = after(&filtered, "filter mag < 6");
        assert_eq!(
            holds(top, &twice).as_deref(),
            Some(r#"The view "All rows" holds filters on "mag"."#)
        );
        let three = after(&after(&twice, "filter id > 3"), "filter magType = ml");
        assert_eq!(
            holds(pin, &three).as_deref(),
            Some(r#"The view "All rows" holds filters on "mag", "id", and "magType"."#)
        );
        let four = after(&three, r#"filter "launch date" >= 2020-01-01"#);
        assert_eq!(
            holds(pin, &four).as_deref(),
            Some(r#"The view "All rows" holds filters on 4 columns."#)
        );
        // Opening with a clear: what's left after it.
        assert_eq!(
            holds(
                [
                    "clear all",
                    r#"{"actions": [{"clear": "all"}, {"top": {"column": "magType"}}]}"#
                ],
                &both
            ),
            None
        );
        let after_clear =
            r#"After the clear, the view "All rows" still holds a sort by "launch date"."#;
        assert_eq!(
            holds(
                [
                    "clear filters",
                    r#"{"actions": [{"clear": "filters"}, {"top": {"column": "magType"}}]}"#
                ],
                &both
            )
            .as_deref(),
            Some(after_clear)
        );
        // `clear filter mag` typed, and as JSON before a pin.
        assert_eq!(
            holds(
                [
                    "clear filter mag",
                    r#"{"actions": [{"clear": {"filter": "mag"}}, {"pin": {"column": "mag"}}]}"#
                ],
                &both
            )
            .as_deref(),
            Some(after_clear)
        );
        // Clears of everything leave nothing to say; of the sort alone,
        // the filter; of two steps, "the clears".
        assert_eq!(
            complete(
                r#"{"actions": [{"clear": "sort"}, {"clear": "filters"}, {"top": {"column": "magType"}}]}"#,
                0,
                Some(&after(&both, "filter id > 3"))
            )
            .preview
            .holds,
            None
        );
        assert_eq!(
            complete(
                r#"{"actions": [{"clear": "sort"}, {"top": {"column": "magType"}}]}"#,
                0,
                Some(&both)
            )
            .preview
            .holds
            .as_deref(),
            Some(r#"After the clear, the view "All rows" still holds a filter on "mag"."#)
        );
        assert_eq!(
            complete(
                r#"{"actions": [{"clear": "sort"}, {"clear": {"filter": "id"}}, {"pin": {"column": "mag"}}]}"#,
                0,
                Some(&after(&both, "filter id > 3"))
            )
            .preview
            .holds
            .as_deref(),
            Some(r#"After the clears, the view "All rows" still holds a filter on "mag"."#)
        );
        // `undo` neither reads the view nor adds to it.
        assert_eq!(complete("undo", 4, Some(&both)).preview.holds, None);
        // A grouping in front: its own filter said, the sort it opens with
        // not; an action for the file's rows says what the view it runs in
        // holds.
        let grouped = |from: &Catalog| {
            let Some(plan::Opening::Group(grouping)) = plan::plan(
                &match parse("group magType") {
                    Parsed::Action { steps, .. } => steps,
                    other => panic!("{other:?}"),
                },
                from,
            )
            .unwrap()
            .opens
            else {
                panic!("no grouping");
            };
            let columns = grouping.columns(from.view.columns()).unwrap();
            Catalog {
                view: Controller::made_of(
                    from.view.view().source,
                    &columns,
                    crate::view::Of::Grouping(grouping),
                ),
                name: "By magType".into(),
                grouped_from: plan::GroupedFrom {
                    columns: from.view.columns().to_vec(),
                    view: Some(Box::new(plan::Source {
                        id: crate::views::ALL_ROWS,
                        name: "All rows".into(),
                        catalog: from.clone(),
                    })),
                },
                ..from.clone()
            }
        };
        let count = ["pin count", r#"{"pin": {"column": "count"}}"#];
        assert_eq!(holds(count, &grouped(&fresh)), None);
        assert_eq!(
            holds(count, &after(&grouped(&fresh), "filter count > 3")).as_deref(),
            Some(r#"The view "By magType" holds a filter on "count"."#)
        );
        // A grouping is made of the rows its source's filters kept: said
        // with its own, and kept by a `clear`, which takes its own alone.
        let by = grouped(&filtered);
        assert_eq!(
            holds(count, &by).as_deref(),
            Some(r#"The view "By magType" holds a filter on "mag"."#)
        );
        let by_count = after(&by, "filter count > 3");
        assert_eq!(
            holds(count, &by_count).as_deref(),
            Some(r#"The view "By magType" holds filters on "mag" and "count"."#)
        );
        assert_eq!(
            complete("clear all", 9, Some(&by_count))
                .preview
                .holds
                .as_deref(),
            Some(r#"After the clear, the view "By magType" still holds a filter on "mag"."#)
        );
        let files = [
            "filter id > 3",
            r#"{"filter": {"column": "id", "op": ">", "value": 3}}"#,
        ];
        assert_eq!(holds(files, &by).as_deref(), Some(said));
        assert_eq!(holds(files, &grouped(&fresh)), None);
        // "Show all rows": every row of the groups the grouped view's
        // filters kept, of rows its source's filters kept.
        let all_rows = |by: &Catalog| {
            let Some(crate::view::Of::Grouping(grouping)) = by.view.of() else {
                panic!("no grouping");
            };
            Catalog {
                view: Controller::made_of(
                    by.view.view().source,
                    fresh.view.columns(),
                    crate::view::Of::AllRows {
                        grouping: grouping.clone(),
                        filters: by.view.filters().clone(),
                    },
                ),
                name: "All rows of By magType".into(),
                grouped_from: Default::default(),
                ..fresh.clone()
            }
        };
        let shown = all_rows(&after(&grouped(&fresh), "filter count > 3"));
        assert_eq!(
            holds(top, &shown).as_deref(),
            Some(r#"The view "All rows of By magType" holds a filter on "count"."#)
        );
        assert_eq!(
            holds(top, &all_rows(&by_count)).as_deref(),
            Some(r#"The view "All rows of By magType" holds filters on "mag" and "count"."#)
        );
        assert_eq!(holds(top, &all_rows(&grouped(&fresh))), None);
    }

    #[test]
    fn a_line_read_whole_says_what_the_bar_holds_back() {
        // `ma` could still become `mag`: the bar waits, read whole it's no
        // column the file has.
        assert_eq!(at_end("group ma").preview.kind, "typing");
        let whole = verdict("group ma", Some(&catalog()));
        assert_eq!(whole.kind, "refused");
        assert!(whole.text.is_some());
        assert_eq!(verdict("group magType", Some(&catalog())).kind, "command");
    }

    fn labels(completion: &Completion) -> Vec<&str> {
        completion
            .items
            .iter()
            .map(|item| item.label.as_str())
            .collect()
    }

    #[test]
    fn group_completes_its_keys_periods_and_summaries() {
        // Its keys: every column, the space after one.
        let keys = at_end("group ma");
        assert_eq!(keys.part, Part::Column);
        assert_eq!(labels(&keys), ["mag", "magType"]);
        assert!(keys.items.iter().all(|item| item.space));
        // A column named already isn't offered again.
        assert_eq!(labels(&at_end("group magType, ma")), ["mag"]);
        // After a date: `by`, then the summaries; after a number, the
        // summaries alone.
        let after = at_end(r#"group "launch date" "#);
        assert_eq!(after.part, Part::Summary);
        assert_eq!(labels(&after)[..3], ["by", "across", "count"]);
        assert_eq!(labels(&at_end("group mag "))[..2], ["across", "count"]);
        // `across` as it's typed, then the spread's column: any but a key,
        // its period as a key's, and no second `across`.
        assert_eq!(labels(&at_end("group mag ac")), ["across"]);
        let spread = at_end("group magType, mag across ");
        assert_eq!(spread.part, Part::Column);
        assert!(!labels(&spread).contains(&"mag") && !labels(&spread).contains(&"magType"));
        assert_eq!(labels(&spread), ["id", "launch date", "日付"]);
        assert_eq!(labels(&at_end("group mag across la")), ["launch date"]);
        let after = at_end(r#"group mag across "launch date" "#);
        assert_eq!(labels(&after)[..2], ["by", "count"]);
        let periods = at_end(r#"group mag across "launch date" by "#);
        assert_eq!(periods.part, Part::Period);
        assert!(labels(&periods).contains(&"year") && !labels(&periods).contains(&"hour"));
        assert_eq!(labels(&at_end("group mag across id "))[0], "count");
        // `by`'s periods: a date has no hour.
        let periods = at_end(r#"group "launch date" by "#);
        assert_eq!(periods.part, Part::Period);
        assert_eq!(
            labels(&periods),
            ["year", "quarter", "month", "week", "day", "weekday"]
        );
        assert_eq!(
            labels(&at_end(r#"group "launch date" by w"#)),
            ["week", "weekday"]
        );
        // The profile's range puts its period first: three weeks, `day`.
        let mut ranged = catalog();
        ranged
            .spans
            .insert("launch date".into(), (0.0, 21.0 * 86_400.0));
        let first = complete(
            r#"group "launch date" by "#,
            r#"group "launch date" by "#.len(),
            Some(&ranged),
        );
        assert_eq!(labels(&first)[0], "week");
        ranged
            .spans
            .insert("launch date".into(), (0.0, 60.0 * 365.0 * 86_400.0));
        let first = complete(
            r#"group "launch date" by "#,
            r#"group "launch date" by "#.len(),
            Some(&ranged),
        );
        assert_eq!(labels(&first)[0], "year");
        // A summary's function, then its whole form for each column it
        // takes: `sum(` of a number.
        let functions = at_end("group magType su");
        assert_eq!(labels(&functions), ["sum("]);
        assert!(!functions.items[0].space);
        let forms = at_end("group magType sum(");
        assert_eq!(forms.part, Part::Summary);
        assert_eq!(labels(&forms), ["sum(id)", "sum(mag)"]);
        assert_eq!(
            labels(&at_end(r#"group magType median(l"#)),
            ["median(launch date)"]
        );
        assert_eq!(
            at_end(r#"group magType median(l"#).items[0].text,
            r#"median("launch date")"#
        );
        // A quoted column with a space, the caret past it, is still the
        // summary's: not a new word at the space.
        assert_eq!(
            labels(&at_end(r#"group magType median("launch d"#)),
            ["median(launch date)"]
        );
        let second = at_end("group magType sum(mag) ma");
        assert_eq!(labels(&second), ["max("]);
        assert_eq!(
            at_end("group magType sum(mag) count").preview.kind,
            "command"
        );
    }

    #[test]
    fn period_follows_the_range() {
        let date = ColumnInfo::new("d", "DATE");
        let time = ColumnInfo::new("t", "TIMESTAMP");
        let day = 86_400.0;
        assert_eq!(first_period(60.0 * 365.0 * day, &date), Some(Period::Year));
        assert_eq!(first_period(200.0 * day, &date), Some(Period::Month));
        assert_eq!(first_period(21.0 * day, &date), Some(Period::Week));
        assert_eq!(first_period(5.0 * day, &date), Some(Period::Day));
        assert_eq!(first_period(day, &date), Some(Period::Day));
        assert_eq!(first_period(day, &time), Some(Period::Hour));
        assert_eq!(first_period(f64::NAN, &time), None);
    }

    #[test]
    fn rows_and_duplicates_complete() {
        // Not in a grouped view: nothing offered.
        assert!(at_end("rows ").items.is_empty());
        let mut grouped = catalog();
        let grouping = crate::group::Grouping::new(
            vec![crate::group::Key::column("magType")],
            Vec::new(),
            Vec::new(),
        );
        grouped.view = Controller::made_of(
            grouped.view.view().source,
            &grouping.columns(grouped.view.columns()).unwrap(),
            crate::view::Of::Grouping(grouping),
        );
        let rows = complete("rows ", 5, Some(&grouped));
        assert_eq!(rows.part, Part::Value);
        assert_eq!(labels(&rows), ["all"]);
        assert_eq!(labels(&complete("rows n", 6, Some(&grouped))), ["null"]);
        assert_eq!(
            complete("rows ", 5, Some(&grouped)).slots[1],
            Slot {
                text: "values".into(),
                state: "now"
            }
        );
        // `duplicates` takes columns between commas, as `hide` does.
        let columns = at_end("duplicates magType, ma");
        assert_eq!(columns.part, Part::Column);
        assert_eq!(labels(&columns), ["mag"]);
        assert_eq!(at_end("duplicates magType").preview.kind, "command");
    }

    #[test]
    fn verbs_first() {
        let empty = at_end("");
        assert_eq!(empty.part, Part::Verb);
        assert_eq!(
            labels(&empty),
            [
                "filter",
                "sort",
                "find",
                "pin",
                "unpin",
                "hide",
                "show",
                "jump",
                "clear",
                "group",
                "rows",
                "read",
                "export",
                "sql",
                "undo",
                "top",
                "nulls",
                "distinct",
                "duplicates"
            ]
        );
        // A verb takes a space after it, ready for its part; undo none.
        assert!(
            empty
                .items
                .iter()
                .all(|item| item.space == !matches!(item.label.as_str(), "undo" | "sql"))
        );
        assert_eq!(empty.preview.kind, "empty");
        let u = at_end("u");
        assert_eq!(labels(&u), ["unpin", "undo"]);
        assert_eq!((u.from, u.to), (0, 1));
        assert_eq!(u.preview.kind, "typing");
        let s = at_end("s");
        assert_eq!(labels(&s), ["sort", "show", "sql"]);
        assert!(s.items.iter().all(|item| !item.later));
        assert_eq!(s.items[2].detail, "The view as SQL, to copy");
    }

    #[test]
    fn columns_with_their_types() {
        let pin = at_end("pin ");
        assert_eq!(pin.part, Part::Column);
        assert_eq!((pin.from, pin.to), (4, 4));
        // `id` is pinned: `pin` offers the others, in the order drawn.
        assert_eq!(labels(&pin), ["launch date", "mag", "magType", "日付"]);
        assert_eq!(pin.items[0].text, "\"launch date\"");
        assert_eq!(pin.items[1].detail, "DOUBLE");
        assert_eq!(labels(&at_end("unpin ")), ["id"]);
        // Starting with it, then holding it.
        assert_eq!(labels(&at_end("pin TYPE")), ["magType"]);
        assert_eq!(labels(&at_end("pin ma")), ["mag", "magType"]);
        // A whole name: its words before Enter.
        let mag = at_end("pin mag");
        assert_eq!(mag.preview.kind, "command");
        assert_eq!(mag.preview.steps, [r#"Pin "mag""#]);
        // Bare words run to the end, replaced whole.
        let spaced = at_end("pin launch d");
        assert_eq!(labels(&spaced), ["launch date"]);
        assert_eq!((spaced.from, spaced.to), (4, 12));
        assert_eq!(spaced.preview.kind, "typing");
        // An open quote.
        let quoted = at_end("pin \"laun");
        assert_eq!(labels(&quoted), ["launch date"]);
        assert_eq!((quoted.from, quoted.to), (4, 9));
        // The caret in a name of bare words: the whole name is replaced.
        let inside = complete("pin launch date", 6, Some(&catalog()));
        assert_eq!(labels(&inside), ["launch date"]);
        assert_eq!((inside.from, inside.to), (4, 15));
        // The caret in the gap before a name: from the caret to its end.
        let gap = complete("pin  mag", 4, Some(&catalog()));
        assert_eq!((gap.from, gap.to), (4, 8));
        assert_eq!(gap.items.len(), 4);
        // The caret mid-line: the word it's in.
        let mid = complete("pin ma", 2, Some(&catalog()));
        assert_eq!(mid.part, Part::Verb);
        assert_eq!(labels(&mid), ["pin"]);
    }

    #[test]
    fn hide_offers_shown_columns_and_show_hidden_ones() {
        let mut hidden = catalog();
        hidden.view.hide(2).unwrap();
        hidden.view.hide(3).unwrap();
        let at = |text: &str, catalog: &Catalog| {
            complete(text, text.encode_utf16().count(), Some(catalog))
        };
        let hide = at("hide ", &hidden);
        assert_eq!(hide.part, Part::Column);
        assert_eq!(labels(&hide), ["id", "launch date", "日付"]);
        // A name written already isn't offered again.
        assert_eq!(labels(&at("hide id, ", &hidden)), ["launch date", "日付"]);
        // The name being typed is the one after the last comma.
        let typing = at("hide id, lau", &hidden);
        assert_eq!(labels(&typing), ["launch date"]);
        assert_eq!((typing.from, typing.to), (9, 12));
        assert_eq!(typing.preview.kind, "typing");
        // `show` offers the hidden ones, `all` first while it's the one name.
        let show = at("show ", &hidden);
        assert_eq!(labels(&show), ["all", "mag", "magType"]);
        assert_eq!(show.items[0].detail, "2 hidden columns");
        assert_eq!(labels(&at("show mag, ", &hidden)), ["magType"]);
        assert_eq!(labels(&at("show ", &catalog())), Vec::<&str>::new());
        // `pin` doesn't offer a hidden column.
        assert_eq!(labels(&at("pin ", &hidden)), ["launch date", "日付"]);
        // The caret in the gap after a comma: the next name, from the caret.
        let gap = complete("hide id, mag", 8, Some(&hidden));
        assert_eq!((gap.from, gap.to), (8, 12));
        // The caret in the first name of several: that name, whole.
        let inside = complete("hide id, mag", 6, Some(&hidden));
        assert_eq!((inside.from, inside.to), (5, 7));
        let whole = at("hide id, \"launch date\"", &hidden);
        assert_eq!(whole.preview.kind, "command");
        assert_eq!(whole.preview.steps, [r#"Hide "id" and "launch date""#]);
        assert_eq!(
            whole.preview.json.as_deref(),
            Some(r#"{"hide":["id","launch date"]}"#)
        );
    }

    #[test]
    fn filter_completes_a_part_at_a_time() {
        // Every column, a space after it: the operator follows.
        let filter = at_end("filter ");
        assert_eq!(filter.part, Part::Column);
        assert_eq!(
            labels(&filter),
            ["id", "launch date", "mag", "magType", "日付"]
        );
        assert!(filter.items.iter().all(|item| item.space));
        // A name being typed: still the column, while it matches.
        let typing = at_end("filter ma");
        assert_eq!(labels(&typing), ["mag", "magType"]);
        assert_eq!(typing.preview.kind, "typing");
        // A whole column and a space: its type's operators, in words.
        let ops = at_end("filter mag ");
        assert_eq!(ops.part, Part::Operator);
        assert_eq!(
            labels(&ops),
            [
                "=", "!=", ">", ">=", "<", "<=", "in", "not in", "between", "is null", "not null"
            ]
        );
        assert_eq!(ops.items[3].detail, "is at least");
        assert!(ops.items[3].space && !ops.items[9].space);
        assert_eq!(ops.preview.kind, "typing");
        let text = at_end("filter magType ");
        assert_eq!(
            labels(&text),
            [
                "=", "!=", "contains", "starts", "in", "not in", "is null", "not null"
            ]
        );
        let time = at_end(r#"filter "launch date" "#);
        assert_eq!(time.items[2].detail, "is after");
        // The operator being typed, a word or its symbols.
        let word = at_end("filter magType con");
        assert_eq!(
            (word.part, labels(&word)),
            (Part::Operator, vec!["contains"])
        );
        assert_eq!((word.from, word.to), (15, 18));
        let symbols = at_end("filter mag >");
        assert_eq!(
            (symbols.part, labels(&symbols)),
            (Part::Operator, vec![">", ">="])
        );
        let is = at_end("filter mag is ");
        // `is not null` is `not null`'s too.
        assert_eq!(
            (is.part, labels(&is)),
            (Part::Operator, vec!["is null", "not null"])
        );
        assert_eq!((is.from, is.to), (11, 14));
        // A name of bare words, the operator after it.
        assert_eq!(at_end("filter launch date ").part, Part::Operator);
        // The value: nothing to offer, and no refusal while it's to come.
        let value = at_end("filter mag >= ");
        assert_eq!((value.part, value.items.len()), (Part::Value, 0));
        assert_eq!(value.preview.kind, "typing");
        let whole = at_end("filter mag >= 4.5");
        assert_eq!(whole.part, Part::Value);
        assert_eq!(whole.preview.kind, "command");
        assert_eq!(
            whole.preview.steps,
            [r#"Keep rows where "mag" is at least 4.5"#]
        );
        // A value that isn't the column's type: said before Enter.
        let wrong = at_end("filter mag >= big");
        assert_eq!(wrong.preview.kind, "refused");
        assert_eq!(
            wrong.preview.text.as_deref(),
            Some(r#""big" isn't a number, and "mag" holds numbers."#)
        );
        // between's and.
        let between = at_end("filter mag between 1 ");
        assert_eq!(labels(&between), ["and"]);
        assert_eq!(labels(&at_end("filter mag between 1 a")), ["and"]);
        assert!(at_end("filter mag between 1 and ").items.is_empty());
    }

    #[test]
    fn a_booleans_values_and_sorts_directions() {
        let file = [
            ColumnInfo::new("crewed", "BOOLEAN"),
            ColumnInfo::new("name", "VARCHAR"),
            ColumnInfo::new("launched", "DATE"),
        ];
        let catalog = Catalog {
            view: Controller::of_file(
                SourceView {
                    kind: SourceKind::Parquet,
                    name: "gcat.parquet".into(),
                    rows: 10,
                    read: None,
                    sheet: None,
                },
                &file,
            ),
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
        let at = |text: &str| complete(text, text.encode_utf16().count(), Some(&catalog));
        assert_eq!(
            labels(&at("filter crewed ")),
            ["=", "!=", "is null", "not null"]
        );
        assert_eq!(labels(&at("filter crewed = ")), ["true", "false"]);
        assert_eq!(labels(&at("filter crewed = f")), ["false"]);
        assert_eq!(
            at("filter crewed = TRUE").preview.steps,
            [r#"Keep rows where "crewed" is true"#]
        );
        // A sort's directions, the type's first first, in its words.
        let sort = at("sort launched ");
        assert_eq!(sort.part, Part::Direction);
        assert_eq!(labels(&sort), ["desc", "asc"]);
        assert_eq!(sort.items[0].detail, "newest first");
        assert_eq!(labels(&at("sort name ")), ["asc", "desc"]);
        assert_eq!(at("sort name ").items[0].detail, "A to Z");
        let typed = at("sort name d");
        assert_eq!(
            (typed.part, labels(&typed)),
            (Part::Direction, vec!["desc"])
        );
        assert_eq!(at("sort name desc ").part, Part::None);
        // The sort's column: every column, a space after it.
        let column = at("sort ");
        assert_eq!(column.part, Part::Column);
        assert!(column.items.iter().all(|item| item.space));
        assert_eq!(at("sort name").preview.steps, [r#"Sort by "name", A to Z"#]);
        // A file too large to sort offers no column.
        let large = Catalog {
            view: catalog.view.clone().unsortable("too large".into()),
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
        let refused = complete("sort ", 5, Some(&large));
        assert!(refused.items.is_empty());
        assert!(complete("sort name ", 10, Some(&large)).part != Part::Direction);
    }

    #[test]
    fn a_nested_column_is_left_out_of_a_sort_and_offers_a_texts_operators() {
        let catalog = Catalog {
            view: Controller::of_file(
                catalog().view.view().source,
                &[
                    ColumnInfo::new("tag", "VARCHAR"),
                    ColumnInfo::new("tags", "VARCHAR[]"),
                    ColumnInfo::new("tagged", "JSON"),
                ],
            ),
            ..catalog()
        };
        let at = |text: &str| complete(text, text.encode_utf16().count(), Some(&catalog));
        assert_eq!(labels(&at("sort ")), ["tag"]);
        assert_eq!(labels(&at("sort ta")), ["tag"]);
        assert_eq!(at("sort tag ").part, Part::Direction);
        assert_ne!(at("sort tags ").part, Part::Direction);
        assert_ne!(at("sort tagged d").part, Part::Direction);
        // Its refusal, as it's typed.
        assert_eq!(
            at("sort tags").preview.text.as_deref(),
            Some(r#""tags" holds lists: there's no order to sort them by."#)
        );
        // Everything else takes it as a text column.
        for verb in ["filter ", "top ", "distinct ", "duplicates ", "group "] {
            assert!(labels(&at(verb)).contains(&"tags"), "{verb}");
        }
        assert_eq!(labels(&at("filter tags ")), labels(&at("filter tag ")));
    }

    #[test]
    fn clear_offers_what_there_is() {
        let mut catalog = catalog();
        let at = |text: &str, catalog: &Catalog| {
            complete(text, text.encode_utf16().count(), Some(catalog))
        };
        assert!(at("clear ", &catalog).items.is_empty());
        assert_eq!(at("clear ", &catalog).part, Part::Clear);
        catalog.view = plan::plan(
            &match parse(r#"{"actions": [{"filter": {"column": "mag", "op": ">", "value": 1}}, {"sort": {"column": "mag"}}]}"#) {
                Parsed::Action { steps, .. } => steps,
                other => panic!("{other:?}"),
            },
            &catalog,
        )
        .unwrap()
        .view;
        let clear = at("clear ", &catalog);
        assert_eq!(labels(&clear), ["filter", "filters", "sort", "all"]);
        assert_eq!(clear.items[1].detail, "The one filter");
        assert_eq!(clear.items[2].detail, "mag, largest first");
        assert_eq!(labels(&at("clear f", &catalog)), ["filter", "filters"]);
        // `clear filter`: the columns with a filter.
        let column = at("clear filter ", &catalog);
        assert_eq!((column.part, labels(&column)), (Part::Column, vec!["mag"]));
        assert_eq!(
            at("clear all", &catalog).preview.steps,
            ["Clear the filter and the sort"]
        );
    }

    #[test]
    fn review_fixes() {
        // The caret in a gap before clear's word: no slice backwards.
        let gap = complete("clear  filters", 6, Some(&catalog()));
        assert_eq!((gap.part, gap.from, gap.to), (Part::Clear, 6, 14));
        complete("clear  filter mag", 6, Some(&catalog()));
        // `is null` and `not null` while their last word is typed.
        let is = at_end("filter mag is n");
        assert_eq!(
            (is.part, labels(&is)),
            (Part::Operator, vec!["is null", "not null"])
        );
        assert_eq!((is.from, is.to), (11, 15));
        assert_eq!(is.preview.kind, "typing");
        assert_eq!(labels(&at_end("filter mag is  nu")), ["is null"]);
        assert_eq!(labels(&at_end("filter mag is no")), ["not null"]);
        assert_eq!(labels(&at_end("filter mag is not ")), ["not null"]);
        assert_eq!(labels(&at_end("filter mag is not n")), ["not null"]);
        assert_eq!(labels(&at_end("filter mag not n")), ["not null"]);
        // A value typed and wrong is said before Enter; one not begun isn't.
        let spaced = at_end("filter magType = United States");
        assert_eq!(spaced.preview.kind, "refused");
        assert!(spaced.preview.text.unwrap().contains("double quotes"));
        assert_eq!(at_end("filter magType is null x").preview.kind, "refused");
        assert_eq!(at_end("filter mag >= ").preview.kind, "typing");
        assert_eq!(at_end("filter mag between 1 and ").preview.kind, "typing");
        assert_eq!(at_end("find ").preview.kind, "typing");
    }

    #[test]
    fn the_new_verbs_slots() {
        let slots = |text: &str| -> Vec<(String, &str)> {
            at_end(text)
                .slots
                .into_iter()
                .map(|slot| (slot.text, slot.state))
                .collect()
        };
        let owned = |slots: &[(&str, &'static str)]| -> Vec<(String, &'static str)> {
            slots
                .iter()
                .map(|(text, state)| ((*text).to_owned(), *state))
                .collect()
        };
        assert_eq!(
            slots("filter ma"),
            owned(&[
                ("filter", "done"),
                ("column", "now"),
                ("operator", "next"),
                ("value", "next")
            ])
        );
        assert_eq!(
            slots("filter mag "),
            owned(&[
                ("filter", "done"),
                ("mag", "done"),
                ("operator", "now"),
                ("value", "next")
            ])
        );
        assert_eq!(
            slots("filter mag >= "),
            owned(&[
                ("filter", "done"),
                ("mag", "done"),
                (">=", "done"),
                ("value", "now")
            ])
        );
        assert_eq!(
            slots("filter mag >= 4.5"),
            owned(&[
                ("filter", "done"),
                ("mag", "done"),
                (">=", "done"),
                ("4.5", "done")
            ])
        );
        assert_eq!(
            slots("sort mag "),
            owned(&[("sort", "done"), ("mag", "done"), ("direction", "now")])
        );
        // A whole sort without its direction shows none.
        assert_eq!(
            slots("sort mag"),
            owned(&[("sort", "done"), ("mag", "done")])
        );
        assert_eq!(slots("find "), owned(&[("find", "done"), ("text", "now")]));
        assert_eq!(
            slots("clear "),
            owned(&[("clear", "done"), ("what", "now")])
        );
    }

    #[test]
    fn offsets_are_utf16() {
        // `日付` is two UTF-16 units, six bytes.
        let text = "pin 日";
        let completion = at_end(text);
        assert_eq!(labels(&completion), ["日付"]);
        assert_eq!((completion.from, completion.to), (4, 5));
        assert_eq!(byte_of(text, 5), text.len());
        assert_eq!(utf16_of(text, text.len()), 5);
    }

    #[test]
    fn what_enter_would_do() {
        let refused = at_end("pin zzzz");
        assert_eq!(refused.preview.kind, "refused");
        assert_eq!(
            refused.preview.text.as_deref(),
            Some(r#"No column "zzzz" in this file."#)
        );
        let pinned = at_end("pin id");
        // `id` is pinned: no item, so an answer, not a fault.
        assert_eq!(pinned.preview.kind, "refused");
        assert!(!pinned.preview.error);
        let action = at_end(r#"{"actions": [{"pin": {"column": "mag"}}, {"jump": {"row": 3}}]}"#);
        assert_eq!(action.part, Part::None);
        assert_eq!(action.preview.kind, "action");
        assert_eq!(action.preview.steps, [r#"Pin "mag""#, "Jump to row 3"]);
        assert_eq!(at_end("which rows are big").preview.kind, "sentence");
        assert_eq!(at_end("export csv").preview.kind, "command");
        assert_eq!(at_end("jump 12").part, Part::Row);
        assert_eq!(at_end("jump 12").preview.steps, ["Jump to row 12"]);
        // With no file open, a command is the first box's one line.
        let preview = complete("pin mag", 7, None).preview;
        assert_eq!(preview.kind, "refused");
        assert_eq!(preview.text.as_deref(), Some(crate::remote::FIRST_BOX));
        assert!(!preview.error);
        // `open` over an open file says where a file opens from: typed, and
        // in JSON alone and as a step; with none, the first box's line.
        let open = at_end("open other.csv").preview;
        assert_eq!(
            (open.kind, open.text.as_deref()),
            ("open", Some(plan::OPEN))
        );
        assert!(plan::OPEN.contains("Choose a file") && plan::OPEN.contains("address"));
        let json = at_end(r#"{"open": "other.csv"}"#).preview;
        assert_eq!(json.text.as_deref(), Some(plan::OPEN));
        let step = at_end(r#"{"actions": [{"pin": {"column": "mag"}}, {"open": "x"}]}"#).preview;
        assert_eq!(step.text, Some(format!("Step 2 of 2: {}", plan::OPEN)));
        let none = complete("open other.csv", 14, None).preview;
        assert_eq!(none.text.as_deref(), Some(crate::remote::FIRST_BOX));
        // An address not yet whole is an answer while typed; one refused
        // for what it holds, a fault; a whole one, asked about on the
        // strict page and opened on the remote one.
        let half = at_end("https://").preview;
        assert_eq!((half.kind, half.error), ("refused", false));
        let insecure = at_end("http://example.com/a.parquet").preview;
        assert_eq!((insecure.kind, insecure.error), ("refused", true));
        let whole = at_end("https://example.com/a.parquet").preview;
        assert_eq!(whole.kind, "url");
        assert_eq!(
            whole.text.as_deref(),
            Some("Enter asks before this page reads a.parquet from example.com.")
        );
        crate::remote::set_served_remote(true);
        let opens = complete("https://example.com/a.parquet?token=x", 37, None).preview;
        crate::remote::set_served_remote(false);
        assert_eq!(opens.kind, "url");
        assert_eq!(
            opens.text.as_deref(),
            Some("Enter opens a.parquet from example.com.")
        );
    }

    #[test]
    fn what_a_command_becomes() {
        let one = at_end("pin MAG");
        assert_eq!(
            one.preview.json.as_deref(),
            Some(r#"{"pin":{"column":"mag"}}"#)
        );
        let two = at_end(r#"{"actions": [{"pin": {"column": "mag"}}, {"jump": {"row": "3"}}]}"#);
        assert_eq!(
            two.preview.json.as_deref(),
            Some(r#"{"actions":[{"pin":{"column":"mag"}},{"jump":{"row":3}}]}"#)
        );
        assert_eq!(
            at_end("undo").preview.json.as_deref(),
            Some(r#"{"undo":{}}"#)
        );
        assert_eq!(at_end("pin nope").preview.json, None);
    }

    #[test]
    fn export_completes_its_formats_as_the_files_they_save() {
        let mut catalog = catalog();
        catalog.export.view = "All rows".into();
        catalog.export.rows = Some(12);
        let formats = complete("export ", 7, Some(&catalog));
        assert_eq!(formats.part, Part::Value);
        assert_eq!(labels(&formats), ["csv", "xlsx", "parquet", "jsonl"]);
        assert_eq!(
            formats.items[0].detail,
            "Saves quakes-all-rows.csv · 12 rows"
        );
        assert!(formats.items.iter().all(|item| !item.space));
        assert_eq!(
            labels(&complete("export p", 8, Some(&catalog))),
            ["parquet"]
        );
        // Nothing past the format; nothing after `sql`.
        assert!(complete("export csv ", 11, Some(&catalog)).items.is_empty());
        assert!(complete("sql ", 4, Some(&catalog)).items.is_empty());
        // The preview: what it saves, and `sql`'s words.
        let preview = complete("export csv", 10, Some(&catalog)).preview;
        assert_eq!(preview.kind, "command");
        assert_eq!(preview.steps, ["Saves quakes-all-rows.csv · 12 rows"]);
        assert_eq!(preview.json.as_deref(), Some(r#"{"export":"csv"}"#));
        assert_eq!(
            complete("sql", 3, Some(&catalog)).preview.steps,
            [super::super::SQL_WORDS]
        );
        // With no file: the format's words.
        assert_eq!(
            complete("export ", 7, None).items[2].detail,
            "Save the view as a Parquet file"
        );
    }

    #[test]
    fn slots_and_kinds() {
        let slots = |text: &str| -> Vec<(String, &str)> {
            at_end(text)
                .slots
                .into_iter()
                .map(|slot| (slot.text, slot.state))
                .collect()
        };
        assert_eq!(
            slots("pin"),
            [("pin".into(), "now"), ("column".into(), "next")]
        );
        assert_eq!(
            slots("pin ma"),
            [("pin".into(), "done"), ("column".into(), "now")]
        );
        assert_eq!(
            slots("pin mag"),
            [("pin".into(), "done"), ("mag".into(), "done")]
        );
        assert_eq!(
            slots("jump "),
            [("jump".into(), "done"), ("row".into(), "now")]
        );
        assert_eq!(slots("undo"), [("undo".into(), "done")]);
        assert_eq!(
            slots("hide nst"),
            [("hide".into(), "done"), ("columns".into(), "now")]
        );
        assert_eq!(
            slots("group mag sum(id)"),
            [
                ("group".into(), "done"),
                ("mag".into(), "done"),
                ("sum(id)".into(), "done")
            ]
        );
        assert_eq!(
            slots("export cs"),
            [("export".into(), "done"), ("format".into(), "now")]
        );
        assert_eq!(slots("sql"), [("sql".into(), "done")]);
        assert!(slots("how many").is_empty());
        let kinds: Vec<_> = at_end("pin ")
            .items
            .iter()
            .map(|item| (item.label.clone(), item.kind))
            .collect();
        assert!(kinds.contains(&("mag".into(), Some("number"))), "{kinds:?}");
        assert!(at_end("p").items.iter().all(|item| item.kind.is_none()));
    }

    #[test]
    fn the_catalogs_verbs_take_a_column_then_a_count() {
        assert!(labels(&at_end("")).contains(&"top"));
        let verbs = at_end("n");
        assert_eq!(labels(&verbs), ["nulls"]);
        assert!(verbs.items[0].space);
        assert_eq!(verbs.items[0].detail, "Count the empty cells in a column");
        let columns = at_end("top ma");
        assert_eq!(columns.part, Part::Column);
        assert_eq!(labels(&columns), ["mag", "magType"]);
        // A count follows top's column: a space after it.
        assert!(columns.items[0].space);
        assert!(!at_end("nulls ma").items[0].space);
        let count = at_end("top mag ");
        assert_eq!(count.part, Part::Count);
        assert!(count.items.is_empty());
        let slots: Vec<(&str, &str)> = count
            .slots
            .iter()
            .map(|slot| (slot.text.as_str(), slot.state))
            .collect();
        assert_eq!(slots, [("top", "done"), ("mag", "done"), ("count", "now")]);
        assert_eq!(count.preview.kind, "command");
        assert_eq!(
            count.preview.steps,
            [r#"The 5 most common values of "mag""#]
        );
        let typed = at_end("top mag 12");
        assert_eq!(typed.part, Part::Count);
        assert_eq!(
            typed.preview.steps,
            [r#"The 12 most common values of "mag""#]
        );
        assert_eq!(
            typed.preview.json.as_deref(),
            Some(r#"{"top":{"column":"mag","count":12}}"#)
        );
        // Bare words read as one name until the column is whole.
        assert_eq!(at_end(r#"nulls "launch d"#).part, Part::Column);
        assert_eq!(
            at_end("nulls mag ").preview.steps,
            [r#"Count the nulls in "mag""#]
        );
    }

    #[test]
    fn a_columns_line_is_the_profiles_where_it_knows_it_else_its_type() {
        let mut catalog = catalog();
        catalog.lines.insert("mag".into(), "-1.2 to 9.1".into());
        let items = complete("pin ma", 6, Some(&catalog)).items;
        let details: Vec<&str> = items.iter().map(|item| item.detail.as_str()).collect();
        assert_eq!(details, ["-1.2 to 9.1", "VARCHAR"]);
    }

    #[test]
    fn not_in_completes_as_in_does() {
        // Offered as one operator, typed whole or in part.
        let ops = at_end("filter magType not");
        assert!(labels(&ops).contains(&"not in"), "{:?}", labels(&ops));
        assert!(labels(&at_end("filter magType ")).contains(&"not in"));
        // After it, the list's values, as `in`'s.
        let after_in = at_end("filter magType in ");
        let after_not = at_end("filter magType not in ");
        assert_eq!(after_not.part, after_in.part);
        assert_eq!(labels(&after_not), labels(&after_in));
        assert_eq!(
            at_end("filter magType not in mb, ").part,
            at_end("filter magType in mb, ").part
        );
    }

    /// A CSV's catalog, its reading's columns the file's.
    fn csv() -> Catalog {
        let mut catalog = catalog();
        let sniffed = vec![
            ColumnInfo::new("order_id", "BIGINT"),
            ColumnInfo::new("dates", "VARCHAR"),
            ColumnInfo::new("ordered", "DATE"),
        ];
        catalog.view = Controller::of_file(
            SourceView {
                kind: SourceKind::Csv,
                name: "orders.csv".into(),
                rows: 10,
                read: None,
                sheet: None,
            },
            &sniffed,
        );
        catalog.reading = Some(plan::ReadFacts {
            sniffed,
            stopped: false,
            sheet: None,
        });
        catalog
    }

    /// A workbook's sheet takes its own settings, a column as dates, and
    /// another sheet by its name.
    #[test]
    fn read_completes_a_sheets_header_its_dates_and_the_other_sheets() {
        let mut catalog = csv();
        let listed = |name: &str, hidden: bool, cells: bool| crate::xlsx::Sheet {
            name: name.into(),
            hidden,
            chart: false,
            cells,
        };
        catalog.reading.as_mut().unwrap().sheet = Some(plan::SheetFacts {
            name: "Orders".into(),
            sheets: vec![
                listed("Orders", false, true),
                listed("Q1 sales", false, true),
                listed("Rates", true, true),
                listed("Empty", false, false),
            ],
            ..plan::SheetFacts::default()
        });
        let at = |text: &str| complete(text, text.encode_utf16().count(), Some(&catalog));
        let texts = |completion: &Completion| -> Vec<String> {
            completion
                .items
                .iter()
                .map(|item| item.text.clone())
                .collect()
        };
        assert_eq!(
            texts(&at("read ")),
            [
                "header row",
                "header none",
                "sheet",
                "as found",
                "order_id",
                "\"dates\"",
                "ordered"
            ]
        );
        // A CSV's settings aren't offered of a sheet.
        assert!(!texts(&at("read d")).contains(&"dates".to_owned()));
        assert_eq!(texts(&at("read header ")), ["row", "none"]);
        assert_eq!(texts(&at("read header n")), ["none"]);
        assert!(at("read header row ").items.is_empty());
        assert!(at("read header none ").items.is_empty());
        // The other sheets with cells, a hidden one marked, a name with a
        // space in quotes; matched as typed, in quotes or not.
        let sheets = at("read sheet ");
        assert_eq!(texts(&sheets), ["\"Q1 sales\"", "\"Rates\""]);
        assert_eq!(sheets.items[1].detail, "hidden in the workbook");
        assert_eq!(texts(&at("read sheet q")), ["\"Q1 sales\""]);
        assert_eq!(texts(&at("read sheet \"ra")), ["\"Rates\""]);
        assert!(at("read sheet Rates ").items.is_empty());
        assert_eq!(
            texts(&at("read order_id as ")),
            ["text", "numbers", "dates", "found"]
        );
        assert_eq!(
            texts(&at("read order_id ")),
            ["as text", "as numbers", "as dates", "as found"]
        );
        assert!(at("read order_id as dates ").items.is_empty());
        // After a comma, no sheet: it is written alone.
        assert!(!texts(&at("read order_id as text, ")).contains(&"sheet".to_owned()));
        // One sheet with cells: none to offer.
        let mut one = catalog.clone();
        one.reading
            .as_mut()
            .unwrap()
            .sheet
            .as_mut()
            .unwrap()
            .sheets
            .truncate(1);
        let texts_of = |text: &str| texts(&complete(text, text.len(), Some(&one)));
        assert!(!texts_of("read ").contains(&"sheet".to_owned()));
        // A CSV's own are as they were.
        let plain = csv();
        let csv_at = |text: &str| texts(&complete(text, text.len(), Some(&plain)));
        assert_eq!(csv_at("read order_id as "), ["text", "numbers", "found"]);
        assert!(csv_at("read ").contains(&"dates".to_owned()));
        assert!(!csv_at("read ").contains(&"header row".to_owned()));
    }

    #[test]
    fn read_completes_its_settings_then_the_files_columns() {
        let catalog = csv();
        let at = |text: &str| complete(text, text.encode_utf16().count(), Some(&catalog));
        let texts = |completion: &Completion| -> Vec<String> {
            completion
                .items
                .iter()
                .map(|item| item.text.clone())
                .collect()
        };
        // The verb, a space after it.
        let verb = at("rea");
        assert_eq!(labels(&verb), ["read"]);
        assert!(verb.items[0].space);
        // The settings, then the columns, a column named as a setting in
        // quotes; a part follows each but `as found`.
        let start = at("read ");
        assert_eq!(start.part, Part::Column);
        assert_eq!(
            texts(&start),
            [
                "dates",
                "numbers",
                "delimiter",
                "first row as",
                "as found",
                "order_id",
                "\"dates\"",
                "ordered"
            ]
        );
        assert!(
            start
                .items
                .iter()
                .all(|item| item.space == (item.text != "as found"))
        );
        assert_eq!(start.items[5].kind, Some("number"));
        let typed = at("read d");
        assert_eq!(
            texts(&typed),
            ["dates", "delimiter", "\"dates\"", "order_id", "ordered"]
        );
        assert_eq!((typed.from, typed.to), (5, 6));
        // Each setting's words.
        assert_eq!(
            texts(&at("read dates ")),
            ["day first", "month first", "year first"]
        );
        assert_eq!(texts(&at("read dates m")), ["month first"]);
        assert_eq!(texts(&at("read dates month ")), ["first"]);
        assert_eq!(
            texts(&at("read numbers ")),
            ["decimal comma", "decimal point", "as found"]
        );
        assert_eq!(texts(&at("read numbers decimal ")), ["comma", "point"]);
        assert_eq!(texts(&at("read numbers as ")), ["found"]);
        assert_eq!(
            texts(&at("read delimiter ")),
            ["comma", "semicolon", "tab", "pipe"]
        );
        assert_eq!(texts(&at("read first ")), ["row as data", "row as names"]);
        assert_eq!(texts(&at("read first row as ")), ["data", "names"]);
        // A column, then what it's read as.
        let after = at("read order_id ");
        assert_eq!(after.part, Part::Value);
        assert_eq!(texts(&after), ["as text", "as numbers", "as found"]);
        assert_eq!(
            texts(&at("read order_id as ")),
            ["text", "numbers", "found"]
        );
        assert_eq!(texts(&at("read order_id as n")), ["numbers"]);
        // A change with all its words takes nothing more.
        for whole in [
            "read dates day first ",
            "read numbers decimal comma ",
            "read numbers as found ",
            "read delimiter semicolon ",
            "read first row as data ",
            "read as found ",
            "read order_id as text ",
            "read launch date as numbers ",
        ] {
            assert_eq!(texts(&at(whole)), [] as [&str; 0], "{whole}");
        }
        // A name begun in quotes is a column's: no setting is offered.
        assert_eq!(texts(&at("read \"da")), ["\"dates\""]);
        // After a comma: another change, `as found` no longer offered.
        let second = at("read order_id as text, ");
        assert_eq!(
            texts(&second),
            [
                "dates",
                "numbers",
                "delimiter",
                "first row as",
                "order_id",
                "\"dates\"",
                "ordered"
            ]
        );
        assert_eq!(
            texts(&at("read order_id as text,or")),
            ["order_id", "ordered"]
        );
        assert_eq!(texts(&at("read order_id as text, dates ")).len(), 3);
        // What Enter would do.
        let whole = at("read order_id as text");
        assert_eq!(whole.preview.kind, "command");
        assert_eq!(whole.preview.steps, [r#"Read "order_id" as text"#]);
        assert_eq!(
            whole.preview.json.as_deref(),
            Some(r#"{"read":{"columns":[{"column":"order_id","as":"text"}]}}"#)
        );
        assert_eq!(
            whole
                .slots
                .iter()
                .map(|slot| (slot.text.as_str(), slot.state))
                .collect::<Vec<_>>(),
            [("read", "done"), ("order_id as text", "done")]
        );
        assert_eq!(
            at("read ")
                .slots
                .iter()
                .map(|slot| (slot.text.as_str(), slot.state))
                .collect::<Vec<_>>(),
            [("read", "done"), ("changes", "now")]
        );
        // A Parquet file: said.
        let parquet = verdict("read id as text", Some(&super::tests::catalog()));
        assert_eq!(parquet.kind, "refused");
        assert!(parquet.text.unwrap().contains("is a Parquet file"));
    }
}
