//! A query's answer, which cancels its query when it's dropped unanswered
//! (`docs/DECISIONS.md`, "Engine and bridge", 2026-12-11).
//!
//! Every future a query hands back is an [`Answer`]: a task replaced or a
//! read given up drops it, and its query stops in DuckDB rather than
//! running on in the background with nobody to hear it (Tycho's export
//! estimate did: a sample of 530 MB fetched from a remote file for a view
//! already left). A statement that has to run whatever happens to its
//! answer (a `DROP`, a `CHECKPOINT`, a cleanup awaited inside a future
//! that may itself be dropped) is sent [`Answer::keep`]: it still answers
//! whoever awaits it, and dropped, it cancels nothing.

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use crate::EngineError;
use crate::arrow::QueryResult;

/// What a query answers.
pub type Answered = Result<QueryResult, EngineError>;

/// A query's answer: a future that, dropped before it's in, cancels its
/// query (once), unless it was [kept](Answer::keep).
#[must_use = "an answer dropped at once cancels its query: await it, or keep it"]
pub struct Answer {
    answer: Pin<Box<dyn Future<Output = Answered>>>,
    /// Run if the answer is dropped before it's in; taken once it's in or
    /// kept.
    cancel: Option<Box<dyn FnOnce()>>,
}

impl Answer {
    /// `answer`, whose query `cancel` stops if it's dropped before it's in.
    pub fn new(
        answer: impl Future<Output = Answered> + 'static,
        cancel: impl FnOnce() + 'static,
    ) -> Self {
        Self {
            answer: Box::pin(answer),
            cancel: Some(Box::new(cancel)),
        }
    }

    /// An answer with no query to cancel: one already known, or a test's.
    pub fn uncancelable(answer: impl Future<Output = Answered> + 'static) -> Self {
        Self {
            answer: Box::pin(answer),
            cancel: None,
        }
    }

    /// Lets the query run however its answer goes: dropped, it cancels
    /// nothing. For a statement that must run (a `DROP`, a `CHECKPOINT`),
    /// sent and dropped on purpose or awaited where the awaiting future
    /// may itself be dropped.
    pub fn keep(mut self) -> Self {
        self.cancel = None;
        self
    }
}

impl Future for Answer {
    type Output = Answered;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Answered> {
        let answered = self.answer.as_mut().poll(cx);
        if answered.is_ready() {
            self.cancel = None;
        }
        answered
    }
}

impl Drop for Answer {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use futures::channel::oneshot;
    use futures::executor::block_on;

    use super::*;

    fn counted() -> (Rc<Cell<u32>>, impl FnOnce() + 'static) {
        let cancels = Rc::new(Cell::new(0));
        let counter = cancels.clone();
        (cancels, move || counter.set(counter.get() + 1))
    }

    fn nothing() -> Answered {
        Err(EngineError::Cancelled)
    }

    #[test]
    fn a_dropped_answer_cancels_its_query_once() {
        let (cancels, cancel) = counted();
        let (_sender, receiver) = oneshot::channel::<Answered>();
        let answer = Answer::new(
            async move { receiver.await.unwrap_or_else(|_| nothing()) },
            cancel,
        );
        assert_eq!(cancels.get(), 0, "nothing canceled while it's held");
        drop(answer);
        assert_eq!(cancels.get(), 1);
    }

    #[test]
    fn a_kept_answer_cancels_nothing_dropped() {
        let (cancels, cancel) = counted();
        let (_sender, receiver) = oneshot::channel::<Answered>();
        let answer = Answer::new(
            async move { receiver.await.unwrap_or_else(|_| nothing()) },
            cancel,
        )
        .keep();
        drop(answer);
        assert_eq!(cancels.get(), 0);
    }

    #[test]
    fn an_answer_in_cancels_nothing_after() {
        let (cancels, cancel) = counted();
        let answer = Answer::new(async { Err(EngineError::Engine("in".into())) }, cancel);
        let mut answer = answer;
        let answered = block_on(&mut answer);
        assert!(matches!(answered, Err(EngineError::Engine(_))));
        drop(answer);
        assert_eq!(
            cancels.get(),
            0,
            "an answer that's in has no query left to stop"
        );
    }

    #[test]
    fn a_kept_answer_still_answers() {
        let (cancels, cancel) = counted();
        let (sender, receiver) = oneshot::channel::<Answered>();
        let answer = Answer::new(
            async move { receiver.await.unwrap_or_else(|_| nothing()) },
            cancel,
        )
        .keep();
        sender
            .send(Err(EngineError::Engine("done".into())))
            .unwrap();
        assert!(matches!(block_on(answer), Err(EngineError::Engine(message)) if message == "done"));
        assert_eq!(cancels.get(), 0);
    }
}
