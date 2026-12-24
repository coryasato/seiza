//! A file's views: the list the left panel draws (Views 1 to 5 on the
//! design canvas), each a table of its own with its own filters, sort,
//! scroll, and columns (`docs/DECISIONS.md`, "Scope", 2026-11-20 and
//! 2026-11-21).
//!
//! - **"All rows"** is the first view, fixed: never renamed or closed, so
//!   the file's rows are always one press away.
//! - **No cap is shown:** what a view costs is what DuckDB builds for it,
//!   so memory is the limit a visitor meets. Behind it a ceiling of 100
//!   ([`MOST`]), said only when it's reached ([`FULL`]): a plain view
//!   builds nothing in DuckDB but holds a table in the app's own memory,
//!   and Tycho can be driven by a loop (`docs/DECISIONS.md`, "Scope",
//!   2026-11-29).
//! - **A name is automatic until it's renamed:** a grouping's is "by " and
//!   its keys (`by orbit`, `by launch_date (year), country`), a group's
//!   rows' its keys' values (`orbit = Geosynchronous`, `orbit is null`),
//!   every group's rows' "rows of " and its grouping's name, `duplicates`'
//!   "duplicates of " and its columns. A name met before takes a number
//!   (`by orbit 2`), and so does a duplicate of a view. A name is 40
//!   characters at most ([`NAME_MOST`]), the number and its space counted:
//!   the name is cut with an ellipsis, its number never is.
//!
//! What a view shows (its controller and its table) is the workbench's:
//! [`Views`] holds each view's payload `P` beside its name, so the list's
//! rules are tested natively over any payload.

use serde::Serialize;

use crate::command::value_written;
use crate::filter::{Filter, Op, Values};

/// A view's id: counts across the file's views, never reused while the
/// file is open, so a press on a view closed since finds nothing.
pub type ViewId = u32;

/// "All rows": the file's rows, the first view.
pub const ALL_ROWS: ViewId = 0;

/// The most views a file has: the ceiling, never shown until it's reached
/// (`docs/DECISIONS.md`, "Scope", 2026-11-29).
pub const MOST: usize = 100;

/// The most characters a view's name has, its number and its space
/// counted.
pub const NAME_MOST: usize = 40;

/// What a view that can't be made at the ceiling says.
pub const FULL: &str = "100 views. You found the ceiling: it's there for your browser's memory. Close one to make another.";

/// What a view is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// The file's rows (All rows, a duplicate, a group's rows, every
    /// group's rows).
    Rows,
    /// A grouping's groups.
    Group,
}

/// A view's name: its automatic text or the visitor's, and its number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    base: String,
    /// A name met before's number (`by orbit 2`); never cut.
    number: Option<u32>,
    renamed: bool,
    /// Made of the file's values (a group's rows', [`rows_name`]): cell
    /// text, which the plain context leaves out. A duplicate keeps it; a
    /// rename ends it.
    of_values: bool,
}

impl Name {
    fn automatic(base: impl Into<String>, number: Option<u32>) -> Self {
        Self {
            base: base.into(),
            number,
            renamed: false,
            of_values: false,
        }
    }

    /// A name as a written view holds it (`crate::written`): `text` as
    /// the list drew it, its number part of the text, so one met again
    /// takes the list's next number as any does. Text from outside: its
    /// hidden characters taken out but what joins an emoji
    /// (`crate::remote::shown_words`), trimmed, and cut at [`NAME_MOST`]; none with no letter or digit, where the
    /// view takes its automatic name.
    pub fn written(text: &str, renamed: bool, of_values: bool) -> Option<Self> {
        let text = crate::remote::shown_words(text);
        if !text.chars().any(char::is_alphanumeric) {
            return None;
        }
        Some(Self {
            base: text
                .chars()
                .take(NAME_MOST)
                .collect::<String>()
                .trim_end_matches(|c: char| c.is_whitespace() || c == crate::remote::JOINER)
                .to_owned(),
            number: None,
            renamed,
            of_values,
        })
    }

    /// As the list draws it: the base cut with an ellipsis so the whole
    /// is [`NAME_MOST`] characters at most, then its number.
    pub fn text(&self) -> String {
        let number = self.number.map_or(String::new(), |n| format!(" {n}"));
        let room = NAME_MOST - number.chars().count();
        let base = if self.base.chars().count() > room {
            let cut: String = self.base.chars().take(room - 1).collect();
            format!("{}…", cut.trim_end())
        } else {
            self.base.clone()
        };
        format!("{base}{number}")
    }

    /// A name met before's number, which [`Name::text`] ends with.
    pub fn number(&self) -> Option<u32> {
        self.number
    }

    /// Whether the visitor named it.
    pub fn renamed(&self) -> bool {
        self.renamed
    }

    /// Whether it's made of the file's values ([`Views::mark_of_values`]).
    pub fn of_values(&self) -> bool {
        self.of_values
    }
}

/// One view of the list.
#[derive(Debug, Clone)]
pub struct View<P> {
    pub id: ViewId,
    pub name: Name,
    pub kind: Kind,
    /// The view it was made from, where closing it goes back to while
    /// it's open; none for All rows.
    pub from: Option<ViewId>,
    /// The workbench's: what the view shows.
    pub payload: P,
}

/// Why a view's name can't be what was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// All rows is fixed.
    Fixed,
    /// No view of that id (closed since).
    NoView,
    /// A name with nothing in it.
    Empty,
    /// The list is at its ceiling ([`FULL`]).
    Full,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Fixed => "All rows is the file's own view: it's never renamed or closed.",
            Self::NoView => "That view is closed.",
            Self::Empty => "A view's name needs a letter or a number.",
            Self::Full => FULL,
        })
    }
}

/// A file's views, the shown one among them.
#[derive(Debug, Clone)]
pub struct Views<P> {
    list: Vec<View<P>>,
    current: ViewId,
    next: ViewId,
}

impl<P> Views<P> {
    /// A file's views when it opens: All rows alone, shown.
    pub fn new(payload: P) -> Self {
        Self {
            list: vec![View {
                id: ALL_ROWS,
                name: Name::automatic("All rows", None),
                kind: Kind::Rows,
                from: None,
                payload,
            }],
            current: ALL_ROWS,
            next: ALL_ROWS + 1,
        }
    }

    /// The views, in the list's order.
    pub fn list(&self) -> &[View<P>] {
        &self.list
    }

    /// The views, given up: the file is closing.
    pub fn into_list(self) -> Vec<View<P>> {
        self.list
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut View<P>> {
        self.list.iter_mut()
    }

    /// The shown view's id.
    pub fn current(&self) -> ViewId {
        self.current
    }

    pub fn get(&self, id: ViewId) -> Option<&View<P>> {
        self.list.iter().find(|view| view.id == id)
    }

    pub fn get_mut(&mut self, id: ViewId) -> Option<&mut View<P>> {
        self.list.iter_mut().find(|view| view.id == id)
    }

    pub fn shown(&self) -> &View<P> {
        self.get(self.current)
            .expect("the shown view is in the list")
    }

    pub fn shown_mut(&mut self) -> &mut View<P> {
        let current = self.current;
        self.get_mut(current)
            .expect("the shown view is in the list")
    }

    /// Whether another view can be made, or why not.
    pub fn room(&self) -> Result<(), Refused> {
        if self.list.len() >= MOST {
            Err(Refused::Full)
        } else {
            Ok(())
        }
    }

    /// The number a new view named `base` takes: none if no view has that
    /// name, else the least from 2 no view of that name has.
    fn number_for(&self, base: &str) -> Option<u32> {
        if !self.taken(base, None) {
            return None;
        }
        Some(self.free_number(base))
    }

    /// Whether a view is drawn as one named `base` with `number` would
    /// be: by the text, so a name read back with its number in it
    /// ([`Name::written`]: `by orbit 2`) keeps that number taken, and two
    /// names cut alike don't draw alike.
    fn taken(&self, base: &str, number: Option<u32>) -> bool {
        let text = Name::automatic(base, number).text();
        self.list.iter().any(|view| view.name.text() == text)
    }

    /// The least number from 2 no view named `base` has.
    fn free_number(&self, base: &str) -> u32 {
        (2..)
            .find(|&n| !self.taken(base, Some(n)))
            .unwrap_or(u32::MAX)
    }

    /// Adds a view named `base` (numbered if the name is met before), made
    /// from `from`, after the last: its id. Not shown until
    /// [`Views::switch`].
    pub fn add(
        &mut self,
        base: impl Into<String>,
        kind: Kind,
        from: ViewId,
        payload: P,
    ) -> Result<ViewId, Refused> {
        self.room()?;
        let base = base.into();
        let number = self.number_for(&base);
        let id = self.next;
        self.next += 1;
        self.list.push(View {
            id,
            name: Name::automatic(base, number),
            kind,
            from: Some(from),
            payload,
        });
        Ok(id)
    }

    /// A duplicate of view `id`: its name with the next number (a renamed
    /// view's name too), its kind, made from it, right after it in the
    /// list. Its id.
    pub fn duplicate(&mut self, id: ViewId, payload: P) -> Result<ViewId, Refused> {
        self.room()?;
        let at = self
            .list
            .iter()
            .position(|view| view.id == id)
            .ok_or(Refused::NoView)?;
        let base = self.list[at].name.base.clone();
        let of_values = self.list[at].name.of_values;
        let kind = self.list[at].kind;
        // Always numbered, the least number no view of its base has: the
        // unnumbered one may be closed while "<base> 2" is open.
        let number = Some(self.free_number(&base));
        let new = self.next;
        self.next += 1;
        self.list.insert(
            at + 1,
            View {
                id: new,
                name: Name {
                    of_values,
                    ..Name::automatic(base, number)
                },
                kind,
                from: Some(id),
                payload,
            },
        );
        Ok(new)
    }

    /// Renames view `id` to `text`, trimmed and cut at [`NAME_MOST`]
    /// characters: the visitor's name has no number.
    pub fn rename(&mut self, id: ViewId, text: &str) -> Result<(), Refused> {
        if id == ALL_ROWS {
            return Err(Refused::Fixed);
        }
        let text = text.trim();
        if !text.chars().any(char::is_alphanumeric) {
            return Err(Refused::Empty);
        }
        let view = self.get_mut(id).ok_or(Refused::NoView)?;
        view.name = Name {
            base: text
                .chars()
                .take(NAME_MOST)
                .collect::<String>()
                .trim_end()
                .to_owned(),
            number: None,
            renamed: true,
            of_values: false,
        };
        Ok(())
    }

    /// Gives view `id` the name a kept view was written with
    /// ([`Name::written`]), its number part of its text. All rows keeps
    /// its own.
    pub fn set_name(&mut self, id: ViewId, name: Name) {
        if id == ALL_ROWS {
            return;
        }
        if let Some(view) = self.get_mut(id) {
            view.name = name;
        }
    }

    /// Marks view `id`'s automatic name as made of the file's values (a
    /// group's rows', [`rows_name`]).
    pub fn mark_of_values(&mut self, id: ViewId) {
        if let Some(view) = self.get_mut(id) {
            view.name.of_values = true;
        }
    }

    /// Shows view `id`: whether it's in the list.
    pub fn switch(&mut self, id: ViewId) -> bool {
        if self.get(id).is_some() {
            self.current = id;
            true
        } else {
            false
        }
    }

    /// Closes view `id`, giving its payload back. If it was shown, the
    /// view it was made from is, if it's still open, else the one before
    /// it in the list.
    pub fn close(&mut self, id: ViewId) -> Result<P, Refused> {
        if id == ALL_ROWS {
            return Err(Refused::Fixed);
        }
        let at = self
            .list
            .iter()
            .position(|view| view.id == id)
            .ok_or(Refused::NoView)?;
        let view = self.list.remove(at);
        if self.current == id {
            self.current = view
                .from
                .filter(|from| self.get(*from).is_some())
                .unwrap_or(self.list[at - 1].id);
        }
        Ok(view.payload)
    }

    /// Moves view `id` a place up or down the list (the row's menu's
    /// Move up and Move down): whether it moved. All rows stays first, and
    /// nothing moves above it; the first view under it doesn't move up, nor
    /// the last down.
    pub fn move_by(&mut self, id: ViewId, up: bool) -> Result<bool, Refused> {
        if id == ALL_ROWS {
            return Err(Refused::Fixed);
        }
        let at = self
            .list
            .iter()
            .position(|view| view.id == id)
            .ok_or(Refused::NoView)?;
        let to = if up { at - 1 } else { at + 1 };
        if to == 0 || to >= self.list.len() {
            return Ok(false);
        }
        self.list.swap(at, to);
        Ok(true)
    }

    /// Moves view `id` to place `to` of the list (a row dropped there):
    /// whether it moved. All rows stays first, so a place above the first
    /// under it, or past the last, is the nearest a view can take.
    pub fn move_to(&mut self, id: ViewId, to: usize) -> Result<bool, Refused> {
        if id == ALL_ROWS {
            return Err(Refused::Fixed);
        }
        let at = self
            .list
            .iter()
            .position(|view| view.id == id)
            .ok_or(Refused::NoView)?;
        let to = to.clamp(1, self.list.len() - 1);
        if to == at {
            return Ok(false);
        }
        let view = self.list.remove(at);
        self.list.insert(to, view);
        Ok(true)
    }

    /// The views' ids but the shown one's.
    pub fn others(&self) -> Vec<ViewId> {
        self.list
            .iter()
            .map(|view| view.id)
            .filter(|&id| id != self.current)
            .collect()
    }

    /// Whether view `id` is open.
    pub fn is_open(&self, id: ViewId) -> bool {
        self.get(id).is_some()
    }
}

/// A grouping's view's name: "by " and its keys as the grouped table
/// names them (`by launch_date (year), country`); a pivot's, its spread
/// after them (`by country across orbit`,
/// `crate::group::Grouping::across_name`).
pub fn group_name(keys: &[String], across: Option<&str>) -> String {
    match across {
        Some(across) => format!("by {} across {across}", keys.join(", ")),
        None => format!("by {}", keys.join(", ")),
    }
}

/// `duplicates`' view's name: "duplicates of " and its columns.
pub fn duplicates_name(columns: &[String]) -> String {
    format!(
        "duplicates of {}",
        crate::command::list(columns.iter().map(String::as_str), "and")
    )
}

/// "Show all rows"' view's name: "rows of " and its grouping's view's.
pub fn all_rows_name(grouped: &str) -> String {
    format!("rows of {grouped}")
}

/// A group's rows' view's name: each key's filter as its chip reads it
/// (`orbit = Geosynchronous`, `launch_date (year) = 1999-01-01`,
/// `orbit is null`), between commas.
pub fn rows_name(keys: &[Filter]) -> String {
    keys.iter()
        .map(|filter| {
            let column = match filter.period {
                Some(period) => format!("{} ({period})", filter.column),
                None => filter.column.clone(),
            };
            match (&filter.op, &filter.value) {
                (Op::IsNull, _) => format!("{column} is null"),
                (op, Values::One(value)) => format!("{column} {op} {}", value_written(value)),
                // A list past three values by its count; its `null` last.
                (op, Values::Many(_)) if op.arity() == crate::filter::Arity::List => format!(
                    "{column} {op}{}",
                    crate::filter::list_words(*op, &filter.values(), value_written)
                ),
                (op, Values::Many(values)) => format!(
                    "{column} {op}{}",
                    crate::command::values_written(
                        *op,
                        &values.iter().map(value_written).collect::<Vec<_>>()
                    )
                ),
                (op, Values::None) => format!("{column} {op}"),
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// What a view's row says under its name where the list has room (the
/// top bar's list, Views 2 and at a phone): a view of rows its count, of
/// the file's when it's fewer (`29,118 of 71,431 rows`), and how many
/// filters it has; "Show all rows"' view where its rows come from; a
/// grouped view its groups, its own filters, and the filters it was made
/// of (`10 groups · from object_type = Payload`); `renamed` after any. A
/// count not made yet (a view's filters not applied to its rows until
/// it's shown) is said as such, never the count before them. A view whose
/// rows are being made, or couldn't be, says so instead.
pub fn view_line(of: &LineOf<'_>, renamed: bool) -> String {
    use crate::dataset::format_count;
    let plural = |count: u64, one: &str| {
        format!(
            "{} {one}{}",
            format_count(count),
            if count == 1 { "" } else { "s" }
        )
    };
    let rows = |rows: Option<u64>, file: u64| match rows {
        None => "not counted yet".to_owned(),
        Some(rows) if rows < file => format!("{} of {}", format_count(rows), plural(file, "row")),
        Some(rows) => plural(rows, "row"),
    };
    let filters = |count: usize| match count {
        0 => "no filters".to_owned(),
        count => plural(count as u64, "filter"),
    };
    let mut parts = match of {
        LineOf::Reading => vec!["reading its rows…".to_owned()],
        LineOf::Failed => vec!["its rows couldn't be made".to_owned()],
        LineOf::Rows {
            rows: count,
            file,
            filters: count_of,
        } => vec![rows(*count, *file), filters(*count_of)],
        LineOf::AllRows {
            rows: count,
            file,
            filters: own,
            groups_kept,
        } => {
            let mut parts = vec![rows(*count, *file)];
            if *own > 0 {
                parts.push(filters(*own));
            }
            parts.push(if groups_kept.is_empty() {
                "every group's rows".to_owned()
            } else {
                format!("the rows of the groups {}", filters_text(groups_kept))
            });
            parts
        }
        LineOf::Groups {
            groups,
            columns,
            own,
            made_with,
        } => {
            let mut parts = vec![match groups {
                None => "groups not counted yet".to_owned(),
                Some(groups) => plural(*groups, "group"),
            }];
            // A pivot's spread columns, NULL's and "Other" among them.
            if let Some(columns) = columns {
                parts.push(plural(*columns as u64, "column"));
            }
            if *own > 0 {
                parts.push(filters(*own));
            }
            parts.push(if made_with.is_empty() {
                "no filters".to_owned()
            } else {
                format!("from {}", filters_text(made_with))
            });
            parts
        }
    };
    if renamed {
        parts.push("renamed".to_owned());
    }
    parts.join(" · ")
}

/// Filters in words, `and` between them; `;` where one has several values,
/// whose own words may hold `and` (`between 1 and 2`) or commas.
fn filters_text(filters: &[Filter]) -> String {
    let several = filters
        .iter()
        .any(|filter| matches!(filter.value, Values::Many(_)));
    filters
        .iter()
        .map(|filter| rows_name(std::slice::from_ref(filter)))
        .collect::<Vec<_>>()
        .join(if several { "; " } else { " and " })
}

/// What a view's line is written from ([`view_line`]); a count of `None`
/// isn't made yet.
pub enum LineOf<'a> {
    /// A task is making its rows.
    Reading,
    /// Its rows couldn't be made.
    Failed,
    /// The file's rows: `rows` of the file's `file`, under `filters`.
    Rows {
        rows: Option<u64>,
        file: u64,
        filters: usize,
    },
    /// "Show all rows": every row of the groups `groups_kept` keep, under
    /// `filters` of its own.
    AllRows {
        rows: Option<u64>,
        file: u64,
        filters: usize,
        groups_kept: &'a [Filter],
    },
    /// A grouping's `groups`, under `own` filters of its own, made of the
    /// rows `made_with` kept.
    Groups {
        groups: Option<u64>,
        /// A pivot's spread columns, once its values are read.
        columns: Option<usize>,
        own: usize,
        made_with: &'a [Filter],
    },
}

/// The list as the page will draw it and the probe publishes it
/// (`globalThis.__tychoViews`, while measuring).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewFacts {
    pub id: ViewId,
    /// Its name as the list draws it.
    pub name: String,
    /// The number `name` ends with, never cut where the list is narrow.
    pub number: Option<u32>,
    pub kind: Kind,
    /// A grouping's with a spread: drawn with the pivot's icon, never the
    /// grouping's (`docs/DECISIONS.md`, "Scope", 2026-12-07).
    pub pivot: bool,
    /// All rows: never renamed or closed.
    pub fixed: bool,
    pub renamed: bool,
    /// It's shown.
    pub current: bool,
    /// The view it was made from, while that's open.
    pub from: Option<ViewId>,
    /// Why its rows couldn't be made (a grouping out of memory), said on
    /// it.
    pub error: Option<String>,
    /// A task is reading its rows (`crate::task`): its row shows a ring.
    pub reading: bool,
    /// Under its name where the list has room ([`view_line`]).
    pub line: String,
    /// What a view made from it reads, the line's first part: "1,364
    /// rows", "10 groups" ("+"'s menu's head, Review 5).
    pub rows: String,
    /// What DuckDB built for it, where it holds something: "948 MiB",
    /// "under 1 MiB" (Review 1 and 10).
    pub size: Option<String>,
    /// A view that stays with nothing to show (`duplicates` with nothing
    /// repeating, Review 9): its answer, in the task's place.
    pub answer: Option<ViewAnswer>,
    /// DuckDB stopped and its rows aren't built again yet (it hasn't been
    /// shown since, or DuckDB isn't back).
    pub waiting: bool,
    /// It waits and nothing is building it yet: a clock for its icon, and
    /// "not rebuilt" where its size was (the shown view's rows being built
    /// again carry the haze instead).
    pub clock: bool,
}

/// What a view with nothing to show says under its haze: "No duplicates",
/// and the line the log has ("jcat is unique in the 29,118 rows in view.").
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ViewAnswer {
    pub head: String,
    /// What `text` starts with that's a name as typed (a column), drawn in
    /// the bar's face; empty where it starts in words.
    pub code: String,
    pub text: String,
}

impl<P> Views<P> {
    /// Each view as the page reads it.
    pub fn facts(&self) -> Vec<ViewFacts> {
        self.list
            .iter()
            .map(|view| ViewFacts {
                id: view.id,
                name: view.name.text(),
                number: view.name.number(),
                kind: view.kind,
                pivot: false,
                fixed: view.id == ALL_ROWS,
                renamed: view.name.renamed,
                current: view.id == self.current,
                from: view.from.filter(|from| self.is_open(*from)),
                error: None,
                reading: false,
                line: String::new(),
                rows: String::new(),
                size: None,
                answer: None,
                waiting: false,
                clock: false,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filter::Value;

    fn names(views: &Views<()>) -> Vec<String> {
        views.list().iter().map(|view| view.name.text()).collect()
    }

    #[test]
    fn a_duplicate_never_takes_a_name_open_after_its_original_closes() {
        let mut views = Views::new(());
        let a = views.add("by orbit", Kind::Group, ALL_ROWS, ()).unwrap();
        let b = views.duplicate(a, ()).unwrap();
        views.close(a).unwrap();
        views.duplicate(b, ()).unwrap();
        assert_eq!(names(&views), ["All rows", "by orbit 2", "by orbit 3"]);
    }

    #[test]
    fn a_name_of_values_stays_so_in_a_duplicate_until_renamed() {
        let mut views = Views::new(());
        let rows = views
            .add("orbit = Geosynchronous", Kind::Rows, ALL_ROWS, ())
            .unwrap();
        let other = views.add("by orbit", Kind::Group, ALL_ROWS, ()).unwrap();
        views.mark_of_values(rows);
        let copy = views.duplicate(rows, ()).unwrap();
        let of_values = |views: &Views<()>, id| views.get(id).unwrap().name.of_values();
        assert!(of_values(&views, rows));
        assert!(of_values(&views, copy));
        assert!(!of_values(&views, other));
        assert!(!of_values(&views, ALL_ROWS));
        views.rename(copy, "the high ones").unwrap();
        assert!(!of_values(&views, copy));
    }

    #[test]
    fn a_views_line() {
        let filter = |column: &str, value: &str| Filter {
            column: column.to_owned(),
            period: None,
            op: Op::Eq,
            value: Values::One(Value::Text(value.to_owned())),
        };
        let rows = |rows, filters| LineOf::Rows {
            rows,
            file: 71_431,
            filters,
        };
        assert_eq!(
            view_line(&rows(Some(29_118), 1), false),
            "29,118 of 71,431 rows · 1 filter"
        );
        assert_eq!(
            view_line(&rows(Some(71_431), 0), false),
            "71,431 rows · no filters"
        );
        assert_eq!(
            view_line(&rows(Some(1_364), 2), true),
            "1,364 of 71,431 rows · 2 filters · renamed"
        );
        assert_eq!(
            view_line(&rows(None, 2), false),
            "not counted yet · 2 filters"
        );
        let made_with = [filter("object_type", "Payload"), filter("country", "China")];
        let groups = |groups, own, made_with| LineOf::Groups {
            groups,
            columns: None,
            own,
            made_with,
        };
        assert_eq!(
            view_line(
                &LineOf::Groups {
                    groups: Some(122),
                    columns: Some(10),
                    own: 0,
                    made_with: &made_with[..1],
                },
                false
            ),
            "122 groups · 10 columns · from object_type = Payload"
        );
        assert_eq!(
            view_line(&groups(Some(8), 0, &made_with), false),
            "8 groups · from object_type = Payload and country = China"
        );
        assert_eq!(
            view_line(&groups(Some(1), 0, &[]), false),
            "1 group · no filters"
        );
        assert_eq!(
            view_line(&groups(None, 1, &made_with[..1]), false),
            "groups not counted yet · 1 filter · from object_type = Payload"
        );
        // A filter of several values: `;` between filters, since its words
        // hold `and`.
        let between = Filter {
            column: "mass_kg".to_owned(),
            period: None,
            op: Op::Between,
            value: Values::Many(vec![Value::Number(1.into()), Value::Number(2.into())]),
        };
        assert_eq!(
            view_line(&groups(Some(3), 0, &[between, made_with[0].clone()]), false),
            "3 groups · from mass_kg between 1 and 2; object_type = Payload"
        );
        let count = Filter {
            column: "count".to_owned(),
            period: None,
            op: Op::Gt,
            value: Values::One(Value::Number(1000.into())),
        };
        assert_eq!(
            view_line(
                &LineOf::AllRows {
                    rows: Some(70_699),
                    file: 71_431,
                    filters: 0,
                    groups_kept: std::slice::from_ref(&count),
                },
                false
            ),
            "70,699 of 71,431 rows · the rows of the groups count > 1000"
        );
        assert_eq!(view_line(&LineOf::Reading, false), "reading its rows…");
    }

    #[test]
    fn all_rows_is_fixed_and_first() {
        let mut views = Views::new(());
        assert_eq!(names(&views), ["All rows"]);
        assert_eq!(views.current(), ALL_ROWS);
        assert_eq!(views.rename(ALL_ROWS, "mine"), Err(Refused::Fixed));
        assert!(matches!(views.close(ALL_ROWS), Err(Refused::Fixed)));
    }

    #[test]
    fn a_name_met_before_takes_a_number() {
        let mut views = Views::new(());
        let a = views.add("by orbit", Kind::Group, ALL_ROWS, ()).unwrap();
        let b = views.add("by orbit", Kind::Group, ALL_ROWS, ()).unwrap();
        views.add("by owner", Kind::Group, ALL_ROWS, ()).unwrap();
        assert_eq!(
            names(&views),
            ["All rows", "by orbit", "by orbit 2", "by owner"]
        );
        // A duplicate takes the next free number, right after its view.
        views.duplicate(a, ()).unwrap();
        assert_eq!(
            names(&views),
            [
                "All rows",
                "by orbit",
                "by orbit 3",
                "by orbit 2",
                "by owner"
            ]
        );
        // A number freed is taken again; a duplicate of All rows too.
        views.close(b).unwrap();
        views.add("by orbit", Kind::Group, ALL_ROWS, ()).unwrap();
        assert!(names(&views).contains(&"by orbit 2".to_owned()));
        let all = views.duplicate(ALL_ROWS, ()).unwrap();
        assert_eq!(views.get(all).unwrap().name.text(), "All rows 2");
        assert_eq!(views.get(all).unwrap().kind, Kind::Rows);
    }

    #[test]
    fn a_name_is_cut_and_its_number_never_is() {
        let mut views = Views::new(());
        let long = "orbit = Geosynchronous, owner = \"Intelsat Corporation\"";
        let a = views.add(long, Kind::Rows, ALL_ROWS, ()).unwrap();
        let b = views.add(long, Kind::Rows, ALL_ROWS, ()).unwrap();
        let first = views.get(a).unwrap().name.text();
        let second = views.get(b).unwrap().name.text();
        assert_eq!(first.chars().count(), NAME_MOST);
        assert!(first.ends_with('…'), "{first}");
        assert_eq!(second.chars().count(), NAME_MOST);
        assert!(second.ends_with("… 2"), "{second}");
    }

    #[test]
    fn renaming_takes_forty_characters_and_drops_the_number() {
        let mut views = Views::new(());
        views.add("by orbit", Kind::Group, ALL_ROWS, ()).unwrap();
        let b = views.add("by orbit", Kind::Group, ALL_ROWS, ()).unwrap();
        views.rename(b, "  Geostationary pioneers  ").unwrap();
        assert_eq!(views.get(b).unwrap().name.text(), "Geostationary pioneers");
        assert!(views.get(b).unwrap().name.renamed());
        views.rename(b, &"x".repeat(60)).unwrap();
        assert_eq!(views.get(b).unwrap().name.text(), "x".repeat(NAME_MOST));
        assert_eq!(views.rename(b, "  "), Err(Refused::Empty));
        assert_eq!(views.rename(99, "a"), Err(Refused::NoView));
        // A renamed view's duplicate takes its name and a number.
        let c = views.duplicate(b, ()).unwrap();
        assert_eq!(views.get(c).unwrap().name.text().chars().count(), NAME_MOST);
        assert!(views.get(c).unwrap().name.text().ends_with(" 2"));
    }

    #[test]
    fn a_view_moves_to_a_place_and_never_above_all_rows() {
        let mut views = Views::new(());
        let a = views.add("a", Kind::Rows, ALL_ROWS, ()).unwrap();
        let b = views.add("b", Kind::Rows, ALL_ROWS, ()).unwrap();
        let c = views.add("c", Kind::Rows, ALL_ROWS, ()).unwrap();
        let d = views.add("d", Kind::Rows, ALL_ROWS, ()).unwrap();
        // Down past two, and up past two: the others keep their order.
        assert_eq!(views.move_to(a, 3), Ok(true));
        assert_eq!(names(&views), ["All rows", "b", "c", "a", "d"]);
        assert_eq!(views.move_to(d, 2), Ok(true));
        assert_eq!(names(&views), ["All rows", "b", "d", "c", "a"]);
        // Where it is already is no move.
        assert_eq!(views.move_to(d, 2), Ok(false));
        // All rows' place and any past the last are the nearest it can take.
        assert_eq!(views.move_to(c, 0), Ok(true));
        assert_eq!(names(&views), ["All rows", "c", "b", "d", "a"]);
        assert_eq!(views.move_to(c, 0), Ok(false));
        assert_eq!(views.move_to(b, 99), Ok(true));
        assert_eq!(names(&views), ["All rows", "c", "d", "a", "b"]);
        assert_eq!(views.move_to(b, usize::MAX), Ok(false));
        assert_eq!(views.move_to(ALL_ROWS, 2), Err(Refused::Fixed));
        assert_eq!(views.move_to(99, 1), Err(Refused::NoView));
        // The shown view stays the shown view wherever it's dropped.
        views.switch(d);
        views.move_to(d, 4).unwrap();
        assert_eq!(views.current(), d);
        // A file's one view can't be asked to move, and nothing breaks.
        let mut alone = Views::new(());
        assert_eq!(alone.move_to(ALL_ROWS, 1), Err(Refused::Fixed));
        assert_eq!(alone.move_to(1, 1), Err(Refused::NoView));
    }

    #[test]
    fn a_kept_name_is_given_with_its_number_and_keeps_it_taken() {
        let mut views = Views::new(());
        let a = views.add("by orbit", Kind::Group, ALL_ROWS, ()).unwrap();
        views.set_name(a, Name::written("by orbit 2", false, false).unwrap());
        assert_eq!(names(&views), ["All rows", "by orbit 2"]);
        // A view met again takes the first number the text leaves free.
        views.add("by orbit", Kind::Group, ALL_ROWS, ()).unwrap();
        let b = views.add("by orbit", Kind::Group, ALL_ROWS, ()).unwrap();
        assert_eq!(
            names(&views),
            ["All rows", "by orbit 2", "by orbit", "by orbit 3"]
        );
        // What it says of itself comes with it; All rows keeps its own.
        views.set_name(b, Name::written("mine", true, false).unwrap());
        assert!(views.get(b).unwrap().name.renamed());
        views.set_name(ALL_ROWS, Name::written("mine", true, false).unwrap());
        assert_eq!(views.get(ALL_ROWS).unwrap().name.text(), "All rows");
    }

    #[test]
    fn a_view_moves_a_place_and_never_above_all_rows() {
        let mut views = Views::new(());
        let a = views.add("a", Kind::Rows, ALL_ROWS, ()).unwrap();
        let b = views.add("b", Kind::Rows, ALL_ROWS, ()).unwrap();
        let c = views.add("c", Kind::Rows, ALL_ROWS, ()).unwrap();
        assert_eq!(views.move_by(c, true), Ok(true));
        assert_eq!(names(&views), ["All rows", "a", "c", "b"]);
        assert_eq!(views.move_by(a, false), Ok(true));
        assert_eq!(names(&views), ["All rows", "c", "a", "b"]);
        // The ends hold: nothing above All rows, nothing past the last.
        assert_eq!(views.move_by(c, true), Ok(false));
        assert_eq!(views.move_by(b, false), Ok(false));
        assert_eq!(names(&views), ["All rows", "c", "a", "b"]);
        assert_eq!(views.move_by(ALL_ROWS, false), Err(Refused::Fixed));
        assert_eq!(views.move_by(99, true), Err(Refused::NoView));
        // The shown view stays the shown view wherever it's moved.
        views.switch(a);
        views.move_by(a, true).unwrap();
        assert_eq!(views.current(), a);
    }

    #[test]
    fn the_ceiling_is_a_hundred() {
        let mut views = Views::new(());
        for n in 1..MOST {
            views
                .add(format!("view {n}"), Kind::Rows, ALL_ROWS, ())
                .unwrap();
        }
        assert_eq!(views.list().len(), MOST);
        assert_eq!(
            views.add("one more", Kind::Rows, ALL_ROWS, ()),
            Err(Refused::Full)
        );
        assert_eq!(views.duplicate(ALL_ROWS, ()), Err(Refused::Full));
        assert_eq!(Refused::Full.to_string(), FULL);
        assert!(FULL.starts_with(&format!("{MOST} views.")));
    }

    #[test]
    fn closing_goes_back_to_the_view_it_came_from() {
        let mut views = Views::new(());
        let group = views.add("by orbit", Kind::Group, ALL_ROWS, ()).unwrap();
        let rows = views
            .add("orbit = Geosynchronous", Kind::Rows, group, ())
            .unwrap();
        let other = views.add("by owner", Kind::Group, ALL_ROWS, ()).unwrap();
        assert!(views.switch(rows));
        views.close(rows).unwrap();
        assert_eq!(views.current(), group);
        // Its view closed since: the one before it in the list.
        let rows = views
            .add("orbit = Geosynchronous", Kind::Rows, group, ())
            .unwrap();
        views.close(group).unwrap();
        views.switch(rows);
        views.close(rows).unwrap();
        assert_eq!(views.current(), other);
        // A view not shown closes with nothing switched.
        views.close(other).unwrap();
        assert_eq!(views.current(), ALL_ROWS);
        assert!(!views.switch(rows));
        assert!(matches!(views.close(rows), Err(Refused::NoView)));
    }

    #[test]
    fn names_of_groupings_and_their_rows() {
        assert_eq!(
            group_name(&["launch_date (year)".into(), "country".into()], None),
            "by launch_date (year), country"
        );
        assert_eq!(duplicates_name(&["name".into()]), "duplicates of name");
        assert_eq!(
            all_rows_name("duplicates of name"),
            "rows of duplicates of name"
        );
        let key = |column: &str, value: Option<&str>| Filter {
            column: column.into(),
            period: None,
            op: if value.is_some() { Op::Eq } else { Op::IsNull },
            value: value.map_or(Values::None, |value| Values::One(Value::Text(value.into()))),
        };
        assert_eq!(
            rows_name(&[key("orbit", Some("Geosynchronous"))]),
            "orbit = Geosynchronous"
        );
        assert_eq!(rows_name(&[key("orbit", None)]), "orbit is null");
        let year = Filter {
            period: Some(crate::group::Period::Year),
            ..key("launch_date", Some("1999-01-01"))
        };
        assert_eq!(
            rows_name(&[year, key("owner", Some("Intelsat Corp"))]),
            "launch_date (year) = 1999-01-01, owner = \"Intelsat Corp\""
        );
    }

    #[test]
    fn the_facts_say_what_the_list_draws() {
        let mut views = Views::new(());
        let group = views.add("by orbit", Kind::Group, ALL_ROWS, ()).unwrap();
        views.switch(group);
        let facts = views.facts();
        assert_eq!(facts.len(), 2);
        assert!(facts[0].fixed && !facts[0].current);
        assert!(facts[1].current && facts[1].kind == Kind::Group);
        assert_eq!(facts[1].from, Some(ALL_ROWS));
        let json = serde_json::to_value(&facts[1]).unwrap();
        assert_eq!(json["kind"], "group");
        assert_eq!(json["name"], "by orbit");
    }
}
