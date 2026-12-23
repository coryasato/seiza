//! A compressed file as the chunked load reads any other: a [`Host`] over
//! another's, inflating forward (`crate::gzip`) as the load asks for bytes
//! further on (`docs/DECISIONS.md`, "Files and CSV", 2026-12-22, "A
//! compressed file is inflated in Tycho's own wasm…").
//!
//! - **What's unzipped is held from where the load last let go**
//!   ([`Host::let_go`]: the start of the chunk being made) to a little past
//!   what was asked for, so a scan that failed, a CSV's first chunk cut
//!   again, and a reader's look back at its chunk all read it again.
//! - **Two bounds,** each met as the bytes come: how far past a chunk's
//!   start its end is looked for ([`Host::most`]), and how much the file may
//!   unzip to, where it ends as a damaged one does ([`Cut::TooLarge`]).
//! - **It's the page's thread that inflates and scans,** so no more than
//!   [`STRETCH`] of either is done before the browser may draw a frame
//!   ([`Holder::pause`]), over bytes held already too.
//! - **An unzipped chunk is the page's to hold** for as long as DuckDB has
//!   its name, so every name is dropped once it's done with, and any still
//!   there when the load goes away with it.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use super::{Cut, Ended, Ending, Host, MOST_HELD, Unzipped};
use crate::gzip::{self, Inflater};
use seiza_duckdb::EngineError;
use seiza_duckdb::arrow::QueryResult;

/// How much of the compressed file is read at a time.
const READ: u64 = 256 << 10;

/// How much is inflated, or handed out to be scanned, between two waits: a
/// step more at most ([`gzip::RING`]). A read of the file can't stand for
/// one, since 256 KiB of it may hold 64 MiB.
const STRETCH: u64 = 512 << 10;

/// How far apart the marks of how much was read are: a load's progress is
/// said to about this many unzipped bytes.
const APART: u64 = 64 << 10;

/// The room for unzipped bytes kept from one chunk to the next: two of the
/// longest chunks, and some. A longer line's is given back.
const KEPT: usize = 24 << 20;

/// A host whose file is read as it is, which can also hand DuckDB bytes
/// that aren't a part of it.
pub trait Holder: Host {
    /// Bytes ready to be registered, copied from the load's own.
    type Piece;

    fn piece(&self, name: &str, bytes: &[u8]) -> Result<Self::Piece, EngineError>;
    /// `piece` registered with DuckDB as `name`.
    fn register_piece(
        &self,
        name: &str,
        piece: Self::Piece,
    ) -> impl Future<Output = Result<(), EngineError>>;
    /// Waits until the browser has had its chance to draw a frame and take
    /// what the visitor did.
    fn pause(&self) -> impl Future<Output = ()>;
    /// Drops `name`, and the bytes under it: sent as it's called, stopped or
    /// not, whether or not its answer is waited for.
    fn drop_name(&self, name: &str) -> impl Future<Output = ()>;
}

/// `H`'s file, unzipped ([the module](self)).
pub struct Zipped<H: Holder>(Rc<Shared<H>>);

struct Shared<H: Holder> {
    inner: H,
    most: u64,
    state: RefCell<State>,
}

impl<H: Holder> Clone for Zipped<H> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

/// A load given up mid-chunk (its task dropped) drops no name itself.
impl<H: Holder> Drop for Shared<H> {
    fn drop(&mut self) {
        for name in std::mem::take(&mut self.state.get_mut().names) {
            drop(self.inner.drop_name(&name));
        }
    }
}

struct State {
    inflater: Inflater,
    /// The compressed file's size, how much of it is read, and what's read
    /// and not yet used, from `used` on.
    size: u64,
    read: u64,
    input: Vec<u8>,
    used: usize,
    /// What's unzipped and still held, from `from` on.
    held: Vec<u8>,
    from: u64,
    /// The most it may unzip to.
    limit: u64,
    marks: VecDeque<Mark>,
    ending: Option<Ending>,
    /// How much was inflated or handed out since the last wait.
    worked: u64,
    /// Every name registered and not yet dropped.
    names: Vec<String>,
}

/// Why [`State::unzip`] came back.
enum Unzip {
    /// It's unzipped as far as asked, or the file ended.
    Done,
    /// It wants more of the file.
    More,
    /// A [`STRETCH`] is done: a wait is due first.
    Pause,
}

/// The unzipped bytes `from..to` took the compressed file's first `spent`.
struct Mark {
    from: u64,
    to: u64,
    spent: u64,
}

impl State {
    /// How much is unzipped so far.
    fn length(&self) -> u64 {
        self.from + self.held.len() as u64
    }

    /// How much of the compressed file that took.
    fn spent(&self) -> u64 {
        self.read - (self.input.len() - self.used) as u64
    }

    /// Unzips what's read of the file until a byte past `to` is, or it ends,
    /// or a wait is due, which is asked even where nothing is left to unzip:
    /// what's handed out is scanned.
    fn unzip(&mut self, to: u64) -> Unzip {
        loop {
            if self.worked >= STRETCH {
                return Unzip::Pause;
            }
            if self.ending.is_some() || self.length() > to {
                return Unzip::Done;
            }
            let from = self.length();
            let step = self.inflater.step(&self.input[self.used..]);
            if step.used == 0 && step.bytes.is_empty() {
                if self.inflater.damage().is_none() && self.read < self.size {
                    return Unzip::More;
                }
                let how = match self.inflater.ended() {
                    gzip::Ended::Whole => Ended::Whole,
                    gzip::Ended::WrongChecksum => Ended::WrongChecksum,
                    gzip::Ended::Stopped(damage) => Ended::Cut(Cut::Damaged(damage)),
                };
                self.end(how);
                return Unzip::Done;
            }
            self.used += step.used;
            self.worked += step.bytes.len() as u64;
            self.held.extend_from_slice(step.bytes);
            if self.length() > self.limit {
                self.held.truncate((self.limit - self.from) as usize);
                self.end(Ended::Cut(Cut::TooLarge));
            }
            self.mark(from);
        }
    }

    fn end(&mut self, how: Ended) {
        self.ending = Some(Ending {
            at: self.length() as f64,
            how,
        });
    }

    /// What was unzipped from `from` on, marked with what it took.
    fn mark(&mut self, from: u64) {
        let (to, spent) = (self.length(), self.spent());
        match self.marks.back_mut() {
            Some(mark) if to - mark.from <= APART => {
                mark.to = to;
                mark.spent = spent;
            }
            _ => self.marks.push_back(Mark { from, to, spent }),
        }
    }

    /// The next part of the file, read.
    fn take(&mut self, part: &[u8]) {
        self.input.drain(..self.used);
        self.used = 0;
        self.input.extend_from_slice(part);
        self.read += part.len() as u64;
    }

    /// Bytes `start..end`, fewer where the file ends before `end`.
    fn bytes(&self, start: f64, end: f64) -> Result<&[u8], EngineError> {
        let end = (end as u64).min(self.length());
        (start as u64)
            .checked_sub(self.from)
            .and_then(|start| self.held.get(start as usize..(end - self.from) as usize))
            .ok_or_else(|| EngineError::Engine("a part of it was read after it was let go".into()))
    }
}

impl<H: Holder> Zipped<H> {
    pub fn new(inner: H) -> Self {
        Self::within(inner, MOST_HELD, crate::limits::MAX_COPIED_BYTES)
    }

    /// The same with a test's own bounds: how far past a chunk's start its
    /// end is looked for, and how much the file may unzip to.
    pub(super) fn within(inner: H, most: u64, limit: u64) -> Self {
        let state = State {
            inflater: Inflater::new(),
            size: inner.size() as u64,
            read: 0,
            input: Vec::new(),
            used: 0,
            held: Vec::new(),
            from: 0,
            limit,
            marks: VecDeque::new(),
            ending: None,
            worked: 0,
            names: Vec::new(),
        };
        Self(Rc::new(Shared {
            inner,
            most,
            state: RefCell::new(state),
        }))
    }

    /// The host of the compressed file itself.
    pub fn inner(&self) -> &H {
        &self.0.inner
    }

    fn check(&self) -> Result<(), EngineError> {
        if self.stopped() {
            Err(EngineError::Cancelled)
        } else {
            Ok(())
        }
    }
}

impl<H: Holder> Host for Zipped<H> {
    fn size(&self) -> f64 {
        self.inner().size()
    }

    fn spent(&self, at: f64) -> f64 {
        let state = self.0.state.borrow();
        match state.ending {
            // What follows its last member (its trailer, zeros) is read too.
            Some(Ending {
                at: end,
                how: Ended::Whole | Ended::WrongChecksum,
            }) if at >= end => state.size as f64,
            _ => state
                .marks
                .iter()
                .find(|mark| mark.to as f64 >= at)
                .map_or(state.spent(), |mark| mark.spent) as f64,
        }
    }

    fn ending(&self) -> Option<Ending> {
        self.0.state.borrow().ending
    }

    fn now(&self) -> f64 {
        self.inner().now()
    }

    fn stopped(&self) -> bool {
        self.inner().stopped()
    }

    fn most(&self) -> f64 {
        self.0.most as f64
    }

    async fn reach(&self, to: f64) -> Result<Option<Ending>, EngineError> {
        self.check()?;
        loop {
            let next = {
                let mut state = self.0.state.borrow_mut();
                match state.unzip(to as u64) {
                    Unzip::Done => return Ok(state.ending.filter(|ending| ending.at <= to)),
                    Unzip::More => Some((state.read, (state.read + READ).min(state.size))),
                    Unzip::Pause => None,
                }
            };
            let Some((start, end)) = next else {
                self.inner().pause().await;
                self.0.state.borrow_mut().worked = 0;
                self.check()?;
                continue;
            };
            let part = self.inner().read(start as f64, end as f64).await?;
            if part.is_empty() {
                return Err(EngineError::Engine("the browser couldn't read it".into()));
            }
            let mut state = self.0.state.borrow_mut();
            state.worked = 0;
            // Unless another read brought it meanwhile.
            if state.read == start {
                state.take(&part);
            }
        }
    }

    async fn read(&self, start: f64, end: f64) -> Result<Vec<u8>, EngineError> {
        self.reach(end).await?;
        let mut state = self.0.state.borrow_mut();
        let bytes = state.bytes(start, end)?.to_vec();
        state.worked += bytes.len() as u64;
        Ok(bytes)
    }

    async fn register(&self, name: &str, start: f64, end: f64) -> Result<(), EngineError> {
        self.reach(end).await?;
        let piece = {
            let mut state = self.0.state.borrow_mut();
            let piece = self.inner().piece(name, state.bytes(start, end)?)?;
            state.names.push(name.to_owned());
            piece
        };
        let registered = self.inner().register_piece(name, piece).await;
        if registered.is_err() {
            self.unregister(name).await;
        }
        registered
    }

    async fn unregister(&self, name: &str) {
        self.0
            .state
            .borrow_mut()
            .names
            .retain(|registered| registered != name);
        self.inner().drop_name(name).await;
    }

    fn let_go(&self, at: f64) {
        let mut state = self.0.state.borrow_mut();
        let state = &mut *state;
        let gone = (at as u64).min(state.length()).saturating_sub(state.from);
        state.held.drain(..gone as usize);
        state.held.shrink_to(KEPT);
        state.from += gone;
        let from = state.from;
        state.marks.retain(|mark| mark.to >= from);
    }

    fn unzipped(&self) -> Option<Unzipped> {
        let state = self.0.state.borrow();
        Some(Unzipped {
            bytes: state.length() as f64,
            zeros: state.inflater.zeros(),
        })
    }

    /// Sent now, as the file's own host sends it.
    fn query(&self, sql: &str) -> impl Future<Output = Result<QueryResult, EngineError>> {
        self.inner().query(sql)
    }
}

#[cfg(test)]
mod tests;
