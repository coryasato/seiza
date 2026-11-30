//! Slow tasks, one at a time (the research's "A task under way";
//! `docs/DECISIONS.md`, "Scope", 2026-11-27): a grouping, "Show all rows"
//! (`rows all`), and `duplicates`, each reading every row in view.
//!
//! - **One runs across views,** the next waiting its turn and saying what
//!   it waits for: DuckDB-Wasm runs on one thread, so two at once would
//!   each take twice as long. Each is sent in the engine's background lane,
//!   so page reads go ahead of it.
//! - **Within a view the latest step wins:** a task asked for a view that
//!   has one already replaces it.
//! - **Stop, closing its view, or closing the file** cancels it, waiting or
//!   running; the workbench cancels a running one in DuckDB.
//!
//! [`Tasks`] is the queue alone, natively tested; what each task sends and
//! holds is the workbench's. [`TaskFacts`] is what the page draws (the
//! task component, `web/src/frame/tasks.tsx`: a view's haze, the top bar's
//! list) and the probe publishes, with every word of it; [`Tasks::head`]
//! the list's head.

use serde::Serialize;

use crate::views::ViewId;

/// A task's id: counts across the file's tasks.
pub type TaskId = u32;

/// What a task does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// A grouping's table, for its view.
    Group,
    /// "Show all rows": every group's rows, as a filter's index, for its
    /// view.
    AllRows,
    /// `duplicates`' answer and table, for the view it was asked in; its
    /// own view opens once it's known there are some.
    Duplicates,
}

/// A task in the queue.
#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub id: TaskId,
    pub kind: Kind,
    /// The view it fills (a grouping's, "Show all rows"'), or, for
    /// `duplicates`, the view it was asked in.
    pub view: ViewId,
    /// What the component and the list say: "Grouping by orbit".
    pub label: String,
    /// It as the next task's wait says it: "the grouping by orbit".
    pub noun: String,
    /// The rows it reads, where they're known.
    pub rows: Option<u64>,
    /// ms from `timeOrigin` it started; none while it waits.
    pub started: Option<f64>,
}

/// The queue: the running task first, then the waiting, in the order
/// asked.
#[derive(Debug, Clone, Default)]
pub struct Tasks {
    list: Vec<Task>,
    next: TaskId,
    revision: u64,
    /// The page's copy, as last written, and the revision it was written
    /// at (`written`).
    written: std::cell::RefCell<Option<(u64, Written)>>,
}

/// The tasks as the frame carries them: shared, so the frame's comparison
/// every render (every frame of a scroll) is a pointer's while the queue
/// is unchanged.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Written {
    pub facts: std::rc::Rc<[TaskFacts]>,
    /// The top bar's list's head ([`Tasks::head`]).
    pub head: std::rc::Rc<str>,
}

impl Tasks {
    /// Asks for a task: it waits behind any running or waiting. A task
    /// of the same kind for the same view goes (the latest step wins):
    /// its id, if one did, for the workbench to cancel. The new task's id
    /// first.
    pub fn add(
        &mut self,
        kind: Kind,
        view: ViewId,
        label: String,
        noun: String,
        rows: Option<u64>,
    ) -> (TaskId, Option<TaskId>) {
        let replaced = self
            .list
            .iter()
            .position(|task| task.view == view && task.kind == kind)
            .map(|at| self.list.remove(at).id);
        let id = self.next;
        self.next += 1;
        self.list.push(Task {
            id,
            kind,
            view,
            label,
            noun,
            rows,
            started: None,
        });
        self.revision += 1;
        (id, replaced)
    }

    /// The task to start, if none is running and one is waiting: it's
    /// running from `now`.
    pub fn start_next(&mut self, now: f64) -> Option<TaskId> {
        let first = self.list.first_mut()?;
        if first.started.is_some() {
            return None;
        }
        first.started = Some(now);
        self.revision += 1;
        Some(first.id)
    }

    /// The task running.
    pub fn running(&self) -> Option<&Task> {
        self.list.first().filter(|task| task.started.is_some())
    }

    pub fn get(&self, id: TaskId) -> Option<&Task> {
        self.list.iter().find(|task| task.id == id)
    }

    /// Task `id` is done, or stopped: it leaves the queue. Whether it was
    /// in it (a task stopped since answers into nothing).
    pub fn remove(&mut self, id: TaskId) -> Option<Task> {
        let at = self.list.iter().position(|task| task.id == id)?;
        self.revision += 1;
        Some(self.list.remove(at))
    }

    /// Every task for view `view`, which closed: they leave, the running
    /// one among them for the workbench to cancel.
    pub fn remove_view(&mut self, view: ViewId) -> Vec<Task> {
        let (gone, kept): (Vec<Task>, Vec<Task>) = std::mem::take(&mut self.list)
            .into_iter()
            .partition(|task| task.view == view);
        self.list = kept;
        if !gone.is_empty() {
            self.revision += 1;
        }
        gone
    }

    /// Every task: the file closed.
    pub fn clear(&mut self) -> Vec<Task> {
        if !self.list.is_empty() {
            self.revision += 1;
        }
        std::mem::take(&mut self.list)
    }

    /// The tasks, the running one first.
    pub fn list(&self) -> &[Task] {
        &self.list
    }

    /// Whether view `view` is waiting for a task.
    pub fn of_view(&self, view: ViewId) -> Option<&Task> {
        self.list.iter().find(|task| task.view == view)
    }

    /// Moves whenever the queue does: the frame's copy is compared by it.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The facts and the head as the frame carries them, written again
    /// only when the queue has moved.
    pub fn written(&self) -> Written {
        if let Some((revision, written)) = &*self.written.borrow()
            && *revision == self.revision
        {
            return written.clone();
        }
        let written = Written {
            facts: self.facts().into(),
            head: self.head().into(),
        };
        *self.written.borrow_mut() = Some((self.revision, written.clone()));
        written
    }

    /// Each task as the page reads it.
    pub fn facts(&self) -> Vec<TaskFacts> {
        let running = self.running().map(|task| task.noun.clone());
        self.list
            .iter()
            .map(|task| TaskFacts {
                id: task.id,
                kind: task.kind,
                view: task.view,
                label: task.label.clone(),
                rows: task.rows,
                running: task.started.is_some(),
                started: task.started,
                waiting: match (&running, task.started) {
                    (_, Some(_)) => None,
                    (Some(noun), None) => Some(format!("Waiting for {noun}.")),
                    (None, None) => Some("Waiting its turn.".into()),
                },
                reads: reads(task.kind, task.rows),
            })
            .collect()
    }

    /// The top bar's list's head: "1 running · 1 waiting, one at a time";
    /// empty with none.
    pub fn head(&self) -> String {
        let running = self
            .list
            .iter()
            .filter(|task| task.started.is_some())
            .count();
        let waiting = self.list.len() - running;
        match (running, waiting) {
            (0, 0) => String::new(),
            (running, 0) => format!("{running} running"),
            (0, waiting) => format!("{waiting} waiting, one at a time"),
            (running, waiting) => format!("{running} running · {waiting} waiting, one at a time"),
        }
    }
}

/// What a task reads, in the ring's line where how far it has read isn't
/// known (every task here: DuckDB tells nothing of a query's progress;
/// `docs/DECISIONS.md`, "Scope", 2026-11-29).
fn reads(kind: Kind, rows: Option<u64>) -> String {
    let count = |rows: u64| {
        let unit = if rows == 1 { "row" } else { "rows" };
        format!("{} {unit}", crate::dataset::format_count(rows))
    };
    match (kind, rows) {
        (Kind::Group, Some(rows)) => {
            format!("Reads the {} in view; the groups open here.", count(rows))
        }
        (Kind::Group, None) => "Reads every row in view; the groups open here.".into(),
        (Kind::AllRows, Some(rows)) => format!(
            "Reads the file's {}; every group's rows open here.",
            count(rows)
        ),
        (Kind::AllRows, None) => {
            "Reads every row of the file; every group's rows open here.".into()
        }
        (Kind::Duplicates, Some(rows)) => format!(
            "Reads the {} in view; the values that repeat open here.",
            count(rows)
        ),
        (Kind::Duplicates, None) => {
            "Reads every row in view; the values that repeat open here.".into()
        }
    }
}

/// A task as the page draws it (`web/src/frame/state.ts`, `TaskFacts`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskFacts {
    pub id: TaskId,
    pub kind: Kind,
    pub view: ViewId,
    pub label: String,
    /// The rows it reads, where they're known: "of 71,431 rows".
    pub rows: Option<u64>,
    pub running: bool,
    /// ms from `timeOrigin` it started: the component draws nothing under
    /// about 0.4 s.
    pub started: Option<f64>,
    /// What a waiting task waits for.
    pub waiting: Option<String>,
    /// What it reads, under its name: "Reads the 71,431 rows in view; the
    /// groups open here."
    pub reads: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(tasks: &mut Tasks, kind: Kind, view: ViewId, noun: &str) -> (TaskId, Option<TaskId>) {
        tasks.add(
            kind,
            view,
            format!("Grouping {noun}"),
            format!("the grouping {noun}"),
            Some(10),
        )
    }

    #[test]
    fn one_runs_and_the_next_waits() {
        let mut tasks = Tasks::default();
        let (a, _) = add(&mut tasks, Kind::Group, 1, "by orbit");
        let (b, _) = add(&mut tasks, Kind::Group, 2, "by owner");
        assert_eq!(tasks.start_next(5.0), Some(a));
        // One at a time: nothing else starts while it runs.
        assert_eq!(tasks.start_next(6.0), None);
        let facts = tasks.facts();
        assert!(facts[0].running && facts[0].started == Some(5.0));
        assert_eq!(
            facts[1].waiting.as_deref(),
            Some("Waiting for the grouping by orbit.")
        );
        assert!(!facts[1].running);
        // Done: the next starts.
        assert!(tasks.remove(a).is_some());
        assert_eq!(tasks.start_next(7.0), Some(b));
        assert_eq!(tasks.running().map(|task| task.id), Some(b));
        // A task stopped since answers into nothing.
        assert!(tasks.remove(a).is_none());
        assert!(tasks.remove(b).is_some());
        assert_eq!(tasks.start_next(8.0), None);
    }

    #[test]
    fn the_latest_step_in_a_view_wins() {
        let mut tasks = Tasks::default();
        let (a, _) = add(&mut tasks, Kind::Duplicates, 0, "of name");
        tasks.start_next(1.0);
        let (b, replaced) = add(&mut tasks, Kind::Duplicates, 0, "of owner");
        assert_eq!(replaced, Some(a));
        assert_eq!(tasks.list().len(), 1);
        // The replaced one was running: the new one starts.
        assert_eq!(tasks.start_next(2.0), Some(b));
        // Another kind in the same view waits its turn.
        let (_, replaced) = add(&mut tasks, Kind::Group, 0, "by orbit");
        assert_eq!(replaced, None);
        assert_eq!(tasks.list().len(), 2);
    }

    #[test]
    fn closing_a_view_or_the_file_stops_its_tasks() {
        let mut tasks = Tasks::default();
        let (a, _) = add(&mut tasks, Kind::Group, 1, "by orbit");
        let (b, _) = add(&mut tasks, Kind::AllRows, 2, "rows of by orbit");
        let (c, _) = add(&mut tasks, Kind::Group, 3, "by owner");
        tasks.start_next(0.0);
        let revision = tasks.revision();
        let gone = tasks.remove_view(1);
        assert_eq!(gone.iter().map(|task| task.id).collect::<Vec<_>>(), [a]);
        assert!(
            gone[0].started.is_some(),
            "the running one, for the workbench to cancel"
        );
        assert!(tasks.revision() > revision);
        assert_eq!(tasks.of_view(2).map(|task| task.id), Some(b));
        assert_eq!(tasks.start_next(1.0), Some(b));
        let gone = tasks.clear();
        assert_eq!(gone.iter().map(|task| task.id).collect::<Vec<_>>(), [b, c]);
        assert!(tasks.list().is_empty());
        assert!(tasks.remove_view(9).is_empty());
    }

    #[test]
    fn the_facts_read_as_the_page_reads_them() {
        let mut tasks = Tasks::default();
        add(&mut tasks, Kind::AllRows, 4, "x");
        let json = serde_json::to_value(tasks.facts()).unwrap();
        assert_eq!(json[0]["kind"], "allRows");
        assert_eq!(json[0]["waiting"], "Waiting its turn.");
        assert_eq!(json[0]["rows"], 10);
        assert_eq!(
            json[0]["reads"],
            "Reads the file's 10 rows; every group's rows open here."
        );
    }

    #[test]
    fn the_list_says_how_many_run_and_wait() {
        let mut tasks = Tasks::default();
        assert_eq!(tasks.head(), "");
        add(&mut tasks, Kind::Group, 1, "by orbit");
        assert_eq!(tasks.head(), "1 waiting, one at a time");
        tasks.start_next(0.0);
        assert_eq!(tasks.head(), "1 running");
        add(&mut tasks, Kind::Group, 2, "by owner");
        assert_eq!(tasks.head(), "1 running · 1 waiting, one at a time");
        // The frame's copy is the same allocation until the queue moves.
        let first = tasks.written();
        assert!(std::rc::Rc::ptr_eq(&first.facts, &tasks.written().facts));
        tasks.start_next(1.0);
        assert!(std::rc::Rc::ptr_eq(&first.facts, &tasks.written().facts));
        add(&mut tasks, Kind::Group, 3, "by country");
        assert!(!std::rc::Rc::ptr_eq(&first.facts, &tasks.written().facts));
        assert_eq!(
            &*tasks.written().head,
            "1 running · 2 waiting, one at a time"
        );
        assert_eq!(
            reads(Kind::Group, Some(71_431)),
            "Reads the 71,431 rows in view; the groups open here."
        );
        assert_eq!(
            reads(Kind::Duplicates, None),
            "Reads every row in view; the values that repeat open here."
        );
    }
}
