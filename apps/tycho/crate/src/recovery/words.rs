//! What the page says of a stopped engine, each in one place
//! (`docs/DECISIONS.md`, "Scope", 2026-12-04, "…decided at its design
//! session"; the Frame page's "When DuckDB runs out" 1 to 15). Pure: the
//! workbench gives the facts and publishes what comes back.
//!
//! The words never claim a cause: a step "was running" when DuckDB
//! stopped, and its build "stopped while it was built"; nothing says it
//! stopped DuckDB. The one exception is the views' database ended
//! ([`Ended`]): DuckDB is up and said why, so its cause is said, and only
//! where it said it ([`Ended::memory`]).

use super::Why;
use crate::chunked::Early;

/// What a build that was running when DuckDB stopped fails with: a
/// step's reply reads "Couldn't sort: DuckDB stopped while it was built."
pub const BLAMED: &str = "DuckDB stopped while it was built";

/// A step, an arrow, or `undo` on a view whose rows aren't back, while
/// DuckDB starts again or the file is opened again.
pub const REFUSED: &str = "DuckDB is starting again. Try that when this view's rows are back.";

/// The same while the visitor is asked whether a slow file is read again:
/// nothing is starting until they say.
pub const REFUSED_OFFERED: &str =
    "DuckDB stopped. Read the file again first; this view takes no step until its rows are back.";

/// The same while a correction's read is under way: DuckDB is up, and the
/// file's rows aren't back.
pub const REFUSED_READING: &str =
    "The file is being read again. Try that when this view's rows are back.";

/// The same while the views' database is put back: DuckDB is up, and so is
/// the file.
pub const REFUSED_PUTTING_BACK: &str =
    "The views are being set up again. Try that when this view's rows are back.";

/// What a build is refused with while the views have no database to keep
/// its table in: "Couldn't sort: DuckDB can't keep what a view builds until
/// it's restarted." The notice that says it offers the restart.
pub const UNKEPT: &str = "DuckDB can't keep what a view builds until it's restarted";

/// The button beside it, which opens the restart's ask in the Engine tab.
pub const RESTART: &str = "Restart DuckDB";

/// What a build whose own `CREATE` ended the views' database fails with.
pub const UNSTORED: &str = "DuckDB couldn't store it";

/// What the haze says under a correction's read, over Stop (Read 4).
pub const READING_NOTE: &str = "The rows come back when it ends. Stop keeps the rows read so far.";

/// The first screen's line for a file whose last read the visitor
/// stopped part way, closed by a stop of DuckDB: it was never read whole
/// that way, so there is nothing to read again as it was.
pub fn closed_stopped(file: &str) -> String {
    format!(
        "DuckDB stopped, and {file} closed with it. Its last read was stopped part way, so it \
         can't be read again as it was. Retry starts DuckDB again."
    )
}

/// What a step refused on a view that is down says: `offered`, the
/// visitor is asked and nothing starts yet.
pub fn refused(offered: bool) -> &'static str {
    if offered { REFUSED_OFFERED } else { REFUSED }
}

/// The views list's word, where a view's size is, for a view whose rows
/// aren't built again since DuckDB stopped.
pub const NOT_REBUILT: &str = "not rebuilt";

/// The Engine tab's Restart while DuckDB starts again.
pub const RESTARTING: &str = "Starting DuckDB again…";

/// "Freeing memory"'s second half: what starting DuckDB again does.
pub const FREEING_RESTART: &str = "If that isn't enough, start DuckDB again: the file is read \
     again, and each view's filters, sort, and groups are built again as it's shown. The views \
     and the log are kept.";

/// What a view not yet rebuilt keeps, in the Engine tab: "its filter and
/// its sort are kept"; a grouping's "its groups are read again when
/// shown". None where it keeps nothing to build (All rows as the file is).
pub fn kept(filters: usize, sorted: bool, grouped: bool) -> Option<String> {
    if grouped {
        return Some("its groups are read again when shown".into());
    }
    let filters = match filters {
        0 => None,
        1 => Some("its filter".to_owned()),
        _ => Some("its filters".to_owned()),
    };
    let sort = sorted.then(|| "its sort".to_owned());
    let (one, verb) = match (filters, sort) {
        (Some(filters), Some(sort)) => (format!("{filters} and {sort}"), "are"),
        (Some(filters), None) if filters == "its filters" => (filters, "are"),
        (Some(one), None) | (None, Some(one)) => (one, "is"),
        (None, None) => return None,
    };
    Some(format!("{one} {verb} kept"))
}

/// The Engine tab's line for a view not yet rebuilt: "Not rebuilt · its
/// sort is kept".
pub fn not_rebuilt(kept: Option<&str>) -> String {
    match kept {
        Some(kept) => format!("Not rebuilt · {kept}"),
        None => "Not rebuilt".into(),
    }
}

/// What the views' rows are built again since.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Since {
    #[default]
    Stopped,
    /// The views' database ended, for want of memory where DuckDB said so.
    Ended { memory: bool },
}

impl Since {
    fn words(self) -> &'static str {
        match self {
            Since::Stopped => "DuckDB stopped",
            Since::Ended { memory: true } => "DuckDB ran out of memory",
            Since::Ended { memory: false } => "DuckDB lost the views' tables",
        }
    }
}

/// The haze over a view shown for the first time since DuckDB stopped, or
/// since the views' database ended, while its rows are built again, with its
/// Stop.
pub fn rebuilding(view: &str, filters: usize, sorted: bool, grouped: bool, since: Since) -> Said {
    let since = since.words();
    let what = if grouped {
        format!("Its groups, as they were before {since}.")
    } else {
        let filters = match filters {
            0 => None,
            1 => Some("Its filter"),
            _ => Some("Its filters"),
        };
        match (filters, sorted) {
            (Some(filters), true) => {
                format!("{filters} and its sort, as they were before {since}.")
            }
            (Some(filters), false) => format!("{filters}, as they were before {since}."),
            (None, true) => format!("Its sort, as it was before {since}."),
            (None, false) => format!("Its rows, as they were before {since}."),
        }
    };
    Said {
        label: format!("Building {view} again"),
        note: what,
    }
}

/// "457,000 of 1,204,566 rows": a CSV read again, against its rows at its
/// first read.
pub fn rows_read(read: u64, of: u64) -> String {
    use crate::dataset::format_count;
    format!("{} of {} rows", format_count(read), format_count(of))
}

/// What every restart's ask ends with: a restart asks the server for
/// DuckDB's two extensions again (`no-cache`), so with no network the lock fails
/// and the open file closes (`docs/DECISIONS.md`, "Scope", 2026-12-16,
/// "Offline…").
pub const RESTART_NEEDS_NETWORK: &str =
    "DuckDB loads again, which may need the network: with none, the open file closes.";

/// What "Restart DuckDB" asks, once, in place. `building`: what is being
/// built and in which view ("the sort by rating", "All rows 3"); `slow`:
/// the file and how long its first open took, where it was slow.
pub fn restart_ask(building: Option<(&str, &str)>, slow: Option<(&str, u32)>) -> String {
    let mut said = String::from("Restart DuckDB? ");
    match building {
        Some((what, view)) => said.push_str(&format!(
            "{} in {view} starts over, and each view is built again as it's shown.",
            capitalized(what)
        )),
        None => said.push_str("Each view is built again as it's shown."),
    }
    if let Some((file, took_ms)) = slow {
        said.push_str(&format!(
            " Reading {file} again takes {}, as it did the first time.",
            about(took_ms)
        ));
    }
    said.push(' ');
    said.push_str(RESTART_NEEDS_NETWORK);
    said
}

/// What "Restart DuckDB" asks where the file isn't read whole yet (still in
/// its first read, or stopped at the load's limit): it is opened afresh,
/// as a new open, and what was made of it goes.
pub fn restart_ask_afresh(file: &str) -> String {
    format!(
        "Restart DuckDB? {file} isn't read whole yet, so it is opened again from the start, as a \
         new open: its views and the log start over. {RESTART_NEEDS_NETWORK}"
    )
}

/// How long a task has gone unanswered: "45 s", from two minutes "2 min".
fn for_long(seconds: u32) -> String {
    if seconds < 120 {
        format!("{seconds} s")
    } else {
        format!("{} min", seconds / 60)
    }
}

/// The same on the task itself, under its name, in place of what it reads:
/// the way to Restart DuckDB, which its own Stop can't replace.
pub fn silent(seconds: u32, stopped: bool) -> String {
    let long = for_long(seconds);
    if stopped {
        format!(
            "Stopped, and DuckDB has had no answer for {long}. If it never answers, restart \
             DuckDB in the Engine tab."
        )
    } else {
        format!(
            "No answer from DuckDB for {long}. A long build can take that long; if it never \
             answers, restart DuckDB in the Engine tab."
        )
    }
}

/// A task that has had no answer for `seconds`, over Restart DuckDB: "The
/// sort by rating has had no answer for 45 s. A long build can take that
/// long; if it never answers, restart DuckDB." `stopped`: its Stop was
/// pressed and DuckDB hasn't answered that either.
pub fn unanswered(task: &str, seconds: u32, stopped: bool) -> String {
    let long = for_long(seconds);
    if stopped {
        format!(
            "{} was stopped, and DuckDB has had no answer for {long}. If it never answers, \
             restart DuckDB.",
            capitalized(task)
        )
    } else {
        format!(
            "{} has had no answer for {long}. A long build can take that long; if it never \
             answers, restart DuckDB.",
            capitalized(task)
        )
    }
}

pub fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// The status bar while DuckDB starts again.
pub const STARTING: &str = "Starting DuckDB again…";

/// The status bar once a step of DuckDB's start has gone silent
/// (`Recovery::silent`), beside Retry: true of a slow line and of a stall,
/// and it never counts, so a screen reader hears it once.
pub const SILENT_START: &str = "DuckDB is taking long to start";

/// The status bar while the visitor is asked.
pub const STOPPED: &str = "DuckDB stopped";

/// What a stop is said with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stop<'a> {
    /// The file's name.
    pub file: &'a str,
    /// Its views.
    pub views: usize,
    /// What the queue ran, as its task names it ("the sort by rating").
    pub running: Option<&'a str>,
    /// The visitor's own restart.
    pub by_visitor: bool,
}

/// What the haze says: its line, and the note under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub label: String,
    pub note: String,
}

impl Stop<'_> {
    /// "It stopped while the sort by rating was running. "; nothing for
    /// the visitor's own restart.
    fn it_stopped(&self) -> String {
        match (self.by_visitor, self.running) {
            (true, _) => String::new(),
            (false, Some(running)) => format!("It stopped while {running} was running. "),
            (false, None) => "It stopped. ".into(),
        }
    }

    fn kept(&self) -> String {
        match self.views {
            0 | 1 => "Your view and the log are kept.".into(),
            views => format!("Your {views} views and the log are kept."),
        }
    }

    /// A file quick to open, while DuckDB starts again by itself.
    pub fn starting(&self) -> Said {
        Said {
            label: "Starting DuckDB again".into(),
            note: format!(
                "{}{} is opened again and this view's rows are built again. {}",
                self.it_stopped(),
                self.file,
                self.kept()
            ),
        }
    }

    /// A file slow to open: the visitor is asked, with the estimate.
    pub fn asked(&self, took_ms: u32) -> Said {
        Said {
            label: STOPPED.into(),
            note: format!(
                "{}Reading {} again takes {}, as it did the first time. {}",
                self.it_stopped(),
                self.file,
                about(took_ms),
                self.kept()
            ),
        }
    }

    /// A slow file while it is read again.
    pub fn reading(&self) -> Said {
        Said {
            label: format!("Reading {} again", self.file),
            note: format!(
                "{} This view's rows come back when the file is read.",
                self.after()
            ),
        }
    }

    /// The notice once the rows are back.
    pub fn after(&self) -> String {
        match (self.by_visitor, self.running) {
            (true, _) => "DuckDB started again.".into(),
            (false, Some(running)) => {
                format!("DuckDB stopped while {running} was running, and was started again.")
            }
            (false, None) => "DuckDB stopped, and was started again.".into(),
        }
    }

    /// The log's entry for the stop.
    pub fn mark(&self) -> &'static str {
        if self.by_visitor {
            "Restarted DuckDB"
        } else {
            "DuckDB stopped and was started again"
        }
    }

    /// The entry's reply while the file isn't back.
    pub fn mark_opening(&self) -> String {
        format!("Opening {} again…", self.file)
    }

    /// The entry's reply where DuckDB stopped again, by the visitor's own
    /// restart, before the file was back: the next entry goes on.
    pub fn mark_overtaken(&self) -> String {
        format!("DuckDB was restarted before {} was open again", self.file)
    }

    /// The entry's reply once it is.
    pub fn mark_opened(&self) -> String {
        match self.views {
            0 | 1 => format!("{} opened again", self.file),
            views => format!(
                "{} opened again · {views} views kept, each built again as it's shown",
                self.file
            ),
        }
    }
}

/// "about 15 s", "about 2 min": how long a file's first open took.
pub fn about(took_ms: u32) -> String {
    let seconds = (f64::from(took_ms) / 1000.0).round().max(1.0) as u32;
    if seconds < 90 {
        format!("about {seconds} s")
    } else {
        format!("about {} min", (f64::from(seconds) / 60.0).round() as u32)
    }
}

/// The status bar while a slow file is read again: "Reading x.csv again ·
/// 38%".
pub fn reading_status(file: &str, read: Option<u8>) -> String {
    match read {
        Some(read) => format!("Reading {file} again · {read}%"),
        None => format!("Reading {file} again…"),
    }
}

/// The first screen's line for a file that closed. `read`: how far a
/// file's first read was, in percent. None where the engine's own line
/// says it (it failed to load, or stopped with no file open).
pub fn closed(why: &Why, file: &str, read: Option<u8>) -> Option<String> {
    Some(match why {
        Why::Twice => format!(
            "DuckDB stopped twice while {file} was open, and the file closed with it. Retry \
             starts DuckDB again; then open the file again."
        ),
        Why::FirstRead => {
            let at = read.map(|read| format!(", at {read}%")).unwrap_or_default();
            format!(
                "DuckDB stopped while {file} was being read{at}, and the file closed. It may be \
                 too large for this browser's memory. Retry starts DuckDB again."
            )
        }
        Why::Changed => format!(
            "DuckDB stopped, and {file} has changed since it was opened, so its views weren't \
             built again over it."
        ),
        Why::ChangedOpen => format!(
            "{file} has changed since it was opened, so Tycho closed it rather than read its new \
             bytes under the rows it had."
        ),
        Why::Unopened(why) => format!(
            "DuckDB stopped, and {file} couldn't be opened again: {}. Its views closed with it.",
            why.trim_end_matches('.')
        ),
        Why::Unstarted | Why::Stopped => return None,
    })
}

/// The first screen's line for a file whose read had ended before the file
/// did (`early`, `read` percent and `rows` rows in) when DuckDB stopped:
/// reading it again would stop at another row, so it isn't offered. Too
/// large only where its rows filled the memory; anything else is the row
/// its note named.
pub fn closed_early(file: &str, early: Early, read: Option<u8>, rows: u64) -> String {
    let why = match early {
        Early::Full => {
            let had = read
                .map(|read| format!(" and Tycho had read {read}% of it,"))
                .unwrap_or_default();
            format!("It is too large to read whole,{had}")
        }
        Early::Cut | Early::Unread => format!(
            "Tycho couldn't read past row {} of it,",
            crate::dataset::format_count(rows)
        ),
    };
    format!(
        "DuckDB stopped, and {file} closed with it. {why} so it can't be read again as it was. \
         Retry starts DuckDB again."
    )
}

/// A view whose rows couldn't be built again, or whose build was stopped:
/// what it says where the task was, over "Try again".
/// `kept`: what it keeps to build again ([`kept`]), said as it is.
pub fn rest(view: &str, why: Option<&str>, kept: Option<&str>) -> Said {
    let kept = kept
        .map(|kept| format!(" {}.", capitalized(kept)))
        .unwrap_or_default();
    match why {
        Some(why) => Said {
            label: format!("{view} couldn't be built again"),
            // A refusal's words follow a colon elsewhere ("Couldn't sort:
            // it needs…"); here they're a sentence of their own.
            note: format!("{}.{kept}", capitalized(why.trim_end_matches('.'))),
        },
        None => Said {
            label: format!("{view} wasn't built again"),
            note: format!("Its build was stopped.{kept}"),
        },
    }
}

/// The views' database ended, DuckDB up: what it's said with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ended<'a> {
    /// Whose table was being stored, as its task names it ("the grouping by
    /// country", "the sort by rating"). None for a dropped table's, or one an admission met.
    pub storing: Option<&'a str>,
    /// DuckDB said its memory ran out; else only that it couldn't store.
    pub memory: bool,
    /// Another view has rows to build again.
    pub others: bool,
}

impl Ended<'_> {
    /// "DuckDB ran out of memory storing the grouping by country": the haze's line over
    /// the view whose table it was, and the notice's first words.
    pub fn line(&self) -> String {
        let how = if self.memory {
            "ran out of memory storing"
        } else {
            "couldn't store"
        };
        format!(
            "DuckDB {how} {}",
            self.storing.unwrap_or("the views' tables")
        )
    }

    /// The notice once the database is put back.
    pub fn notice(&self) -> String {
        let which = match (self.others, self.storing) {
            (false, _) => "",
            (true, Some(_)) => " The other views are built again when you open them.",
            (true, None) => " The views are built again when you open them.",
        };
        format!("{}.{which}", self.line())
    }

    /// The notice where it couldn't be put back, over "Restart DuckDB".
    pub fn unkept(&self) -> String {
        format!("{}. {UNKEPT}.", self.line())
    }
}

/// The haze over a view whose table DuckDB couldn't store, `line` saying so
/// ([`Ended::line`]), over "Try again". `kept` is what it keeps ([`kept`]),
/// none for a view whose rows a task makes.
pub fn ran_out(line: &str, kept: Option<&str>) -> Said {
    let kept = kept
        .map(|kept| format!("{}. ", capitalized(kept)))
        .unwrap_or_default();
    // With nowhere to keep it, room is no help: its line says what is.
    let room = if line.contains(UNKEPT) {
        ""
    } else {
        " Closing a view may make room for this one."
    };
    Said {
        label: line.to_owned(),
        note: format!("{kept}The file is still open, with every row.{room}"),
    }
}

/// Beside either notice, the exports that went with the tables they were to
/// write, `names` in the order they were asked.
pub fn exports_lost(names: &[String]) -> Option<String> {
    let (first, rest) = names.split_first()?;
    let more = match rest.len() {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    Some(format!("Couldn't write {first}{more}. Nothing was saved."))
}

#[cfg(test)]
mod tests {
    use super::*;

    const STOP: Stop<'static> = Stop {
        file: "replies.parquet",
        views: 3,
        running: Some("the sort by rating"),
        by_visitor: false,
    };

    #[test]
    fn the_haze_says_what_was_running_and_what_is_kept() {
        assert_eq!(
            STOP.starting().note,
            "It stopped while the sort by rating was running. replies.parquet is opened again \
             and this view's rows are built again. Your 3 views and the log are kept."
        );
        assert_eq!(
            STOP.asked(15_400).note,
            "It stopped while the sort by rating was running. Reading replies.parquet again \
             takes about 15 s, as it did the first time. Your 3 views and the log are kept."
        );
        assert_eq!(STOP.asked(15_400).label, "DuckDB stopped");
        assert_eq!(
            STOP.reading().note,
            "DuckDB stopped while the sort by rating was running, and was started again. This \
             view's rows come back when the file is read."
        );
    }

    #[test]
    fn the_views_database_ended_says_whose_table_and_what_comes_back() {
        let ended = Ended {
            storing: Some("the grouping by country"),
            memory: true,
            others: true,
        };
        assert_eq!(
            ended.notice(),
            "DuckDB ran out of memory storing the grouping by country. The other views are built \
             again when you open them."
        );
        let alone = Ended {
            others: false,
            ..ended
        };
        assert_eq!(
            alone.notice(),
            "DuckDB ran out of memory storing the grouping by country."
        );
        let unnamed = Ended {
            storing: None,
            ..ended
        };
        assert_eq!(
            unnamed.notice(),
            "DuckDB ran out of memory storing the views' tables. The views are built again when \
             you open them."
        );
        assert_eq!(
            ended.unkept(),
            "DuckDB ran out of memory storing the grouping by country. DuckDB can't keep \
             what a view builds until it's restarted."
        );
        // DuckDB named no cause: none is claimed.
        let other = Ended {
            memory: false,
            ..alone
        };
        assert_eq!(
            other.notice(),
            "DuckDB couldn't store the grouping by country."
        );
    }

    #[test]
    fn a_view_whose_table_ran_out_says_what_is_left() {
        let line = "DuckDB ran out of memory storing the sort by rating";
        let said = ran_out(line, kept(1, true, false).as_deref());
        assert_eq!(said.label, line);
        assert_eq!(
            said.note,
            "Its filter and its sort are kept. The file is still open, with every row. Closing a \
             view may make room for this one."
        );
        assert!(ran_out(line, None).note.starts_with("The file is still"));
        assert_eq!(
            ran_out(UNKEPT, None).note,
            "The file is still open, with every row."
        );
        assert_eq!(exports_lost(&[]), None);
        assert_eq!(
            exports_lost(&["a.csv".into(), "b.csv".into()]).as_deref(),
            Some("Couldn't write a.csv and 1 more. Nothing was saved.")
        );
    }

    #[test]
    fn rows_built_again_say_since_when() {
        let note = |since| rebuilding("by rating", 0, true, false, since).note;
        assert_eq!(
            note(Since::Ended { memory: true }),
            "Its sort, as it was before DuckDB ran out of memory."
        );
        assert_eq!(
            note(Since::Ended { memory: false }),
            "Its sort, as it was before DuckDB lost the views' tables."
        );
    }

    #[test]
    fn a_stop_with_nothing_running_claims_nothing() {
        let stop = Stop {
            running: None,
            views: 1,
            ..STOP
        };
        assert_eq!(
            stop.starting().note,
            "It stopped. replies.parquet is opened again and this view's rows are built again. \
             Your view and the log are kept."
        );
        assert_eq!(stop.after(), "DuckDB stopped, and was started again.");
        assert_eq!(stop.mark_opened(), "replies.parquet opened again");
    }

    #[test]
    fn the_visitors_restart_says_they_did_it() {
        let stop = Stop {
            by_visitor: true,
            ..STOP
        };
        assert_eq!(stop.after(), "DuckDB started again.");
        assert_eq!(stop.mark(), "Restarted DuckDB");
        assert!(
            stop.starting()
                .note
                .starts_with("replies.parquet is opened")
        );
        assert_eq!(STOP.mark(), "DuckDB stopped and was started again");
        assert_eq!(
            STOP.mark_overtaken(),
            "DuckDB was restarted before replies.parquet was open again"
        );
        assert_eq!(
            STOP.mark_opened(),
            "replies.parquet opened again · 3 views kept, each built again as it's shown"
        );
    }

    #[test]
    fn an_estimate_is_seconds_then_minutes() {
        assert_eq!(about(400), "about 1 s");
        assert_eq!(about(15_400), "about 15 s");
        assert_eq!(about(89_000), "about 89 s");
        assert_eq!(about(95_000), "about 2 min");
    }

    #[test]
    fn the_first_screens_lines() {
        assert_eq!(
            closed(&Why::Twice, "a.csv", None).unwrap(),
            "DuckDB stopped twice while a.csv was open, and the file closed with it. Retry \
             starts DuckDB again; then open the file again."
        );
        assert_eq!(
            closed(&Why::FirstRead, "a.csv", Some(46)).unwrap(),
            "DuckDB stopped while a.csv was being read, at 46%, and the file closed. It may be \
             too large for this browser's memory. Retry starts DuckDB again."
        );
        assert_eq!(
            closed(&Why::Changed, "a.csv", None).unwrap(),
            "DuckDB stopped, and a.csv has changed since it was opened, so its views weren't \
             built again over it."
        );
        assert_eq!(
            closed(&Why::ChangedOpen, "gcat.parquet", None).unwrap(),
            "gcat.parquet has changed since it was opened, so Tycho closed it rather than read \
             its new bytes under the rows it had."
        );
        assert!(closed(&Why::Stopped, "a.csv", None).is_none());
    }

    #[test]
    fn a_file_too_large_to_read_whole_says_so_and_offers_no_reread() {
        assert_eq!(
            closed_early("big.csv", Early::Full, Some(46), 1_204),
            "DuckDB stopped, and big.csv closed with it. It is too large to read whole, and \
             Tycho had read 46% of it, so it can't be read again as it was. Retry starts DuckDB \
             again."
        );
        assert_eq!(
            closed_early("big.csv", Early::Full, None, 1_204),
            "DuckDB stopped, and big.csv closed with it. It is too large to read whole, so it \
             can't be read again as it was. Retry starts DuckDB again."
        );
    }

    #[test]
    fn a_file_with_a_line_that_cant_be_read_is_never_called_too_large() {
        assert_eq!(
            closed_early("log.jsonl", Early::Unread, Some(46), 27_953),
            "DuckDB stopped, and log.jsonl closed with it. Tycho couldn't read past row 27,953 of \
             it, so it can't be read again as it was. Retry starts DuckDB again."
        );
    }

    #[test]
    fn a_step_refused_while_the_offer_waits_says_nothing_is_starting() {
        assert_eq!(refused(false), REFUSED);
        assert!(refused(true).starts_with("DuckDB stopped. Read the file again first"));
        assert!(!refused(true).contains("starting"));
    }

    #[test]
    fn a_view_not_rebuilt_says_what_it_keeps() {
        assert_eq!(kept(0, true, false).as_deref(), Some("its sort is kept"));
        assert_eq!(
            kept(1, true, false).as_deref(),
            Some("its filter and its sort are kept")
        );
        assert_eq!(
            kept(2, false, false).as_deref(),
            Some("its filters are kept")
        );
        assert_eq!(
            kept(0, false, true).as_deref(),
            Some("its groups are read again when shown")
        );
        assert_eq!(kept(0, false, false), None);
        assert_eq!(
            not_rebuilt(kept(1, true, false).as_deref()),
            "Not rebuilt · its filter and its sort are kept"
        );
        let said = rebuilding("long replies", 1, true, false, Since::Stopped);
        assert_eq!(said.label, "Building long replies again");
        assert_eq!(
            said.note,
            "Its filter and its sort, as they were before DuckDB stopped."
        );
        assert_eq!(rows_read(457_000, 1_204_566), "457,000 of 1,204,566 rows");
    }

    #[test]
    fn restart_asks_what_starts_over_and_what_it_costs() {
        assert_eq!(
            restart_ask_afresh("big.csv"),
            "Restart DuckDB? big.csv isn't read whole yet, so it is opened again from the start, \
             as a new open: its views and the log start over. DuckDB loads again, which may need \
             the network: with none, the open file closes."
        );
        assert_eq!(
            restart_ask(Some(("the sort by rating", "All rows 3")), None),
            "Restart DuckDB? The sort by rating in All rows 3 starts over, and each view is \
             built again as it's shown. DuckDB loads again, which may need the network: with \
             none, the open file closes."
        );
        assert_eq!(
            restart_ask(None, Some(("big.csv", 15_400))),
            "Restart DuckDB? Each view is built again as it's shown. Reading big.csv again takes \
             about 15 s, as it did the first time. DuckDB loads again, which may need the \
             network: with none, the open file closes."
        );
        assert_eq!(
            unanswered("the sort by rating", 45, false),
            "The sort by rating has had no answer for 45 s. A long build can take that long; if \
             it never answers, restart DuckDB."
        );
        assert!(unanswered("x", 150, false).contains("for 2 min."));
        assert_eq!(
            unanswered("the sort by rating", 80, true),
            "The sort by rating was stopped, and DuckDB has had no answer for 80 s. If it never \
             answers, restart DuckDB."
        );
        assert_eq!(
            silent(72, false),
            "No answer from DuckDB for 72 s. A long build can take that long; if it never \
             answers, restart DuckDB in the Engine tab."
        );
        // Seconds up to two minutes, then minutes.
        assert!(silent(119, false).contains("for 119 s."));
        assert!(silent(120, false).contains("for 2 min."));
        assert_eq!(
            silent(150, true),
            "Stopped, and DuckDB has had no answer for 2 min. If it never answers, restart \
             DuckDB in the Engine tab."
        );
    }

    #[test]
    fn rows_at_rest_say_why() {
        let said = rest(
            "long replies",
            Some("DuckDB's memory is full."),
            kept(1, true, false).as_deref(),
        );
        assert_eq!(said.label, "long replies couldn't be built again");
        assert_eq!(
            said.note,
            "DuckDB's memory is full. Its filter and its sort are kept."
        );
        // The admission's refusal, worded to follow a colon.
        assert_eq!(
            rest(
                "long replies",
                Some("it needs about 1 MiB of DuckDB's memory while it builds, and none is free."),
                None,
            )
            .note,
            "It needs about 1 MiB of DuckDB's memory while it builds, and none is free."
        );
        assert_eq!(
            rest("long replies", None, None).label,
            "long replies wasn't built again"
        );
        // Only what it keeps: a sort alone is a sort alone.
        assert_eq!(
            rest("by name", None, kept(0, true, false).as_deref()).note,
            "Its build was stopped. Its sort is kept."
        );
    }
}
