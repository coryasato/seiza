//! A host of the tests' own for the chunked load: the file's bytes, and
//! DuckDB's answers by the statement sent, every one ready at once.

use std::cell::{Cell, RefCell};
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use arrow::array::{ArrayRef, Int64Array};
use seiza_duckdb::EngineError;
use seiza_duckdb::arrow::QueryResult;

use super::Host;
use crate::read::testing::{result, strings};

/// What DuckDB answers to a statement: the test's own.
pub type Answers = Box<dyn FnMut(&str) -> Result<QueryResult, EngineError>>;

/// A file of `bytes` and an engine answering as `answers` says, each
/// statement taking 10 ms of the clock.
pub struct Fake {
    pub bytes: Vec<u8>,
    answers: RefCell<Answers>,
    /// Every statement sent, in order.
    pub sent: RefCell<Vec<String>>,
    /// Every registration: its name and its bytes.
    pub registered: RefCell<Vec<(String, f64, f64)>>,
    clock: Cell<f64>,
    pub stopped: Cell<bool>,
}

impl Fake {
    pub fn new(bytes: impl Into<Vec<u8>>, answers: Answers) -> Self {
        Self {
            bytes: bytes.into(),
            answers: RefCell::new(answers),
            sent: RefCell::default(),
            registered: RefCell::default(),
            clock: Cell::new(0.0),
            stopped: Cell::new(false),
        }
    }

    /// The statements sent that start with `start`.
    pub fn sent_starting(&self, start: &str) -> Vec<String> {
        self.sent
            .borrow()
            .iter()
            .filter(|sql| sql.starts_with(start))
            .cloned()
            .collect()
    }
}

impl Host for Fake {
    fn size(&self) -> f64 {
        self.bytes.len() as f64
    }

    fn now(&self) -> f64 {
        self.clock.get()
    }

    fn stopped(&self) -> bool {
        self.stopped.get()
    }

    async fn read(&self, start: f64, end: f64) -> Result<Vec<u8>, EngineError> {
        if self.stopped.get() {
            return Err(EngineError::Cancelled);
        }
        Ok(self.bytes[start as usize..end as usize].to_vec())
    }

    async fn register(&self, name: &str, start: f64, end: f64) -> Result<(), EngineError> {
        if self.stopped.get() {
            return Err(EngineError::Cancelled);
        }
        self.registered
            .borrow_mut()
            .push((name.to_owned(), start, end));
        Ok(())
    }

    async fn query(&self, sql: &str) -> Result<QueryResult, EngineError> {
        if self.stopped.get() {
            return Err(EngineError::Cancelled);
        }
        self.sent.borrow_mut().push(sql.to_owned());
        self.clock.set(self.clock.get() + 10.0);
        (self.answers.borrow_mut())(sql)
    }
}

impl Host for &Fake {
    fn size(&self) -> f64 {
        (*self).size()
    }

    fn now(&self) -> f64 {
        Host::now(*self)
    }

    fn stopped(&self) -> bool {
        Host::stopped(*self)
    }

    async fn read(&self, start: f64, end: f64) -> Result<Vec<u8>, EngineError> {
        (*self).read(start, end).await
    }

    async fn register(&self, name: &str, start: f64, end: f64) -> Result<(), EngineError> {
        (*self).register(name, start, end).await
    }

    async fn query(&self, sql: &str) -> Result<QueryResult, EngineError> {
        (*self).query(sql).await
    }
}

/// Polls `future` once: each answer here is ready at once.
pub fn now<F: Future>(future: F) -> F::Output {
    let mut context = Context::from_waker(Waker::noop());
    match pin!(future).poll(&mut context) {
        Poll::Ready(output) => output,
        Poll::Pending => panic!("not ready"),
    }
}

pub fn ints(values: &[i64]) -> ArrayRef {
    Arc::new(Int64Array::from(values.to_vec()))
}

/// A `CREATE TABLE … AS`'s answer.
pub fn created(rows: i64) -> QueryResult {
    result(vec![("Count", ints(&[rows]))])
}

/// `MEMORY_SQL`'s answer.
pub fn memory(bytes: i64) -> QueryResult {
    result(vec![("bytes", ints(&[bytes]))])
}

/// An answer of no rows, a statement's that returns none (a schema, a
/// checkpoint).
pub fn nothing() -> QueryResult {
    result(vec![("Success", strings(&[]))])
}
