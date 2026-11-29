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
//! holds is the workbench's. [`TaskFacts`] is what the page will draw (the
//! task component, the top bar's list) and the probe publishes.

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
            })
            .collect()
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
    }
}
