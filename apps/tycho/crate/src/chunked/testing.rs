//! A host of the tests' own for the chunked load: the file's bytes, and
//! DuckDB's answers by the statement sent, every one ready at once.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use arrow::array::{ArrayRef, Int64Array};
use seiza_duckdb::EngineError;
use seiza_duckdb::arrow::QueryResult;

use super::{Holder, Host};
use crate::read::testing::{result, strings};

/// What DuckDB answers to a statement: the test's own.
pub type Answers = Box<dyn FnMut(&str) -> Result<QueryResult, EngineError>>;

/// What DuckDB answers to a statement over the bytes registered under the
/// name it reads (none, where it reads no file).
pub type Oracle = fn(&str, &[u8]) -> Result<QueryResult, EngineError>;

/// A file of `bytes` and an engine answering as `answers` says, each
/// statement taking 10 ms of the clock.
pub struct Fake {
    pub bytes: Vec<u8>,
    answers: RefCell<Answers>,
    /// Every statement sent, in order.
    pub sent: RefCell<Vec<String>>,
    /// Every registration of a part of the file: its name and its bytes.
    pub registered: RefCell<Vec<(String, f64, f64)>>,
    /// The bytes DuckDB was given, a name at a time, in order.
    pub given: RefCell<Vec<(String, Vec<u8>)>>,
    /// The names it still has.
    pub names: RefCell<BTreeMap<String, Vec<u8>>>,
    clock: Cell<f64>,
    pub stopped: Cell<bool>,
    /// Whether a compressed file's pauses wait, once each, for the next
    /// poll: every other answer is ready at once.
    pub pauses: Cell<bool>,
}

impl Fake {
    pub fn new(bytes: impl Into<Vec<u8>>, answers: Answers) -> Self {
        Self {
            bytes: bytes.into(),
            answers: RefCell::new(answers),
            sent: RefCell::default(),
            registered: RefCell::default(),
            given: RefCell::default(),
            names: RefCell::default(),
            clock: Cell::new(0.0),
            stopped: Cell::new(false),
            pauses: Cell::new(false),
        }
    }

    /// The same, each answer read from the bytes the statement names. One
    /// that names bytes DuckDB no longer has is the test's failure.
    pub fn reading(bytes: impl Into<Vec<u8>>, oracle: Oracle) -> std::rc::Rc<Self> {
        std::rc::Rc::new_cyclic(|fake: &std::rc::Weak<Self>| {
            let fake = fake.clone();
            Self::new(
                bytes,
                Box::new(move |sql| {
                    let fake = fake.upgrade().unwrap();
                    let names = fake.names.borrow();
                    let read = sql
                        .split('\'')
                        .find(|word| word.starts_with("tycho/file-"))
                        .map(|name| &names.get(name).expect("a name DuckDB has")[..]);
                    oracle(sql, read.unwrap_or_default())
                }),
            )
        })
    }

    fn give(&self, name: &str, bytes: Vec<u8>) {
        self.given
            .borrow_mut()
            .push((name.to_owned(), bytes.clone()));
        self.names.borrow_mut().insert(name.to_owned(), bytes);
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
        self.give(name, self.bytes[start as usize..end as usize].to_vec());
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

impl crate::xlsx::Parts for &Fake {
    type Part = Vec<u8>;

    async fn register_parts(&self, name: &str, parts: &[Vec<u8>]) -> Result<(), EngineError> {
        self.register_piece(name, parts.concat()).await
    }

    fn drop_parts(&self, name: &str) -> impl Future<Output = ()> {
        self.drop_name(name)
    }
}

impl Holder for &Fake {
    type Piece = Vec<u8>;

    fn piece(&self, _name: &str, bytes: &[u8]) -> Result<Vec<u8>, EngineError> {
        Ok(bytes.to_vec())
    }

    async fn register_piece(&self, name: &str, piece: Vec<u8>) -> Result<(), EngineError> {
        if self.stopped.get() {
            return Err(EngineError::Cancelled);
        }
        self.give(name, piece);
        Ok(())
    }

    async fn pause(&self) {
        let mut waits = self.pauses.get();
        std::future::poll_fn(|_| {
            if std::mem::take(&mut waits) {
                Poll::Pending
            } else {
                Poll::Ready(())
            }
        })
        .await;
    }

    fn drop_name(&self, name: &str) -> impl Future<Output = ()> {
        self.names.borrow_mut().remove(name);
        async {}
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

/// `HELD_SQL`'s answer.
pub fn memory(bytes: i64) -> QueryResult {
    result(vec![("bytes", ints(&[bytes]))])
}

/// An answer of no rows, a statement's that returns none (a schema, a
/// checkpoint).
pub fn nothing() -> QueryResult {
    result(vec![("Success", strings(&[]))])
}
