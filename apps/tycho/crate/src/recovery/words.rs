//! What the page says of a stopped engine, each in one place
//! (`docs/DECISIONS.md`, "Scope", 2026-12-04, "…decided at its design
//! session"; the Frame page's "When DuckDB runs out" 1 to 15). Pure: the
//! workbench gives the facts and publishes what comes back.
//!
//! The words never claim a cause: a step "was running" when DuckDB
//! stopped, and its build "stopped while it was built"; nothing says it
//! stopped DuckDB.

use super::Why;

/// What a build that was running when DuckDB stopped fails with: a
/// step's reply reads "Couldn't sort: DuckDB stopped while it was built."
pub const BLAMED: &str = "DuckDB stopped while it was built";

/// A step, an arrow, or `undo` on a view whose rows aren't back.
pub const REFUSED: &str = "DuckDB is starting again. Try that when this view's rows are back.";

/// The status bar while DuckDB starts again.
pub const STARTING: &str = "Starting DuckDB again…";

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
        Why::Unopened(why) => format!(
            "DuckDB stopped, and {file} couldn't be opened again: {}. Its views closed with it.",
            why.trim_end_matches('.')
        ),
        Why::Unstarted | Why::Stopped => return None,
    })
}

/// The first screen's line for a CSV too large to read whole (its read
/// had stopped at the memory budget, `read` percent in) when DuckDB
/// stopped: reading it again would stop at another row, so it isn't
/// offered.
pub fn closed_partial(file: &str, read: Option<u8>) -> String {
    let had = read
        .map(|read| format!(" and Tycho had read {read}% of it,"))
        .unwrap_or_default();
    format!(
        "DuckDB stopped, and {file} closed with it. It is too large to read whole,{had} so it \
         can't be read again as it was. Retry starts DuckDB again."
    )
}

/// A view whose rows couldn't be built again, or whose build was stopped:
/// what it says where the task was, over "Try again".
pub fn rest(view: &str, why: Option<&str>) -> Said {
    match why {
        Some(why) => Said {
            label: format!("{view} couldn't be built again"),
            note: format!(
                "{}. Its filter and its sort are kept.",
                why.trim_end_matches('.')
            ),
        },
        None => Said {
            label: format!("{view} wasn't built again"),
            note: "Its build was stopped. Its filter and its sort are kept.".into(),
        },
    }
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
        assert!(closed(&Why::Stopped, "a.csv", None).is_none());
    }

    #[test]
    fn a_file_too_large_to_read_whole_says_so_and_offers_no_reread() {
        assert_eq!(
            closed_partial("big.csv", Some(46)),
            "DuckDB stopped, and big.csv closed with it. It is too large to read whole, and \
             Tycho had read 46% of it, so it can't be read again as it was. Retry starts DuckDB \
             again."
        );
        assert_eq!(
            closed_partial("big.csv", None),
            "DuckDB stopped, and big.csv closed with it. It is too large to read whole, so it \
             can't be read again as it was. Retry starts DuckDB again."
        );
    }

    #[test]
    fn rows_at_rest_say_why() {
        let said = rest("long replies", Some("DuckDB's memory is full."));
        assert_eq!(said.label, "long replies couldn't be built again");
        assert_eq!(
            said.note,
            "DuckDB's memory is full. Its filter and its sort are kept."
        );
        assert_eq!(
            rest("long replies", None).label,
            "long replies wasn't built again"
        );
    }
}
