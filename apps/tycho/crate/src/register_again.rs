//! Registering the open Parquet file again after a failed read, as one
//! small machine (the hardening audit of 2026-12-12; the workbench carries
//! it out, `Workbench::register_again`). After a failed HTTP range read
//! DuckDB-Wasm reads those bytes wrong under that name for good, so a
//! table whose reads failed is pointed at the file registered under a new
//! name (`<name>-r<n>.parquet`); a remote file's host is asked again each
//! time (`.claude/rules/tycho/recovery.md`).
//!
//! - **Idle:** nothing is due. A table with failed reads makes a try due.
//! - **Waiting:** the next try waits for its window (5 s, doubling to a
//!   minute, from the last try's start or failure), or, for a file from a
//!   URL once [`MOST_TRIES`] in a row went unanswered, for "Try now" alone:
//!   a host that stays down isn't asked once a minute for as long as the
//!   tab is open. Spent is kept whatever else happens (nothing failed for a
//!   while, the engine down), until "Try now" or the file's close, and a
//!   failed read meanwhile answers [`Do::Spent`]: the notice that holds
//!   "Try now" is owed. A dropped file has no host to wait on and no
//!   notice: it tries on.
//! - **Out:** a registration is out; nothing else starts until it answers.
//! - **Gone:** the host answered a status trying again won't change
//!   (`crate::remote::gone`): nothing tries again, "Try now" included.
//!
//! Every registration carries the epoch it started in; the file's close and
//! its reopen after a stop start a new one ([`Again::reset`]), so a late
//! answer touches nothing. No GPUI, no engine: the workbench keeps the
//! timer a wait asks for.

/// Tries in a row the host may leave unanswered before the next waits for
/// "Try now": 5 + 10 + 20 + 40 + 60 s between the six, about 2 min 15 s.
pub const MOST_TRIES: u32 = 6;

/// How long after the `done`th registration the next may start: 5 s,
/// doubling to a minute.
pub fn window_ms(done: u32) -> f64 {
    (5_000.0 * 2f64.powi(done.saturating_sub(1).min(4) as i32)).min(60_000.0)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum State {
    Idle,
    /// Until `at` (ms from `timeOrigin`), or with none, until "Try now".
    Waiting {
        at: Option<f64>,
    },
    Out,
    Gone,
}

/// What the workbench does next.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Do {
    Nothing,
    /// Register the file again as `-r<name>`, its answer carrying `epoch`.
    Register {
        name: u32,
        epoch: u32,
    },
    /// Come back at `at` (ms from `timeOrigin`).
    WakeAt(f64),
    /// A try is due but the tries are spent: "Try now" is the way on.
    Spent,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Again {
    state: State,
    /// Names registered since the open (`-r1` …): each is dropped at the
    /// close, and the windows grow with them.
    names: u32,
    /// Tries in a row the host left unanswered.
    unanswered: u32,
    /// When the last try started, or failed.
    last: Option<f64>,
    epoch: u32,
    /// The tries are counted: a file from a URL ([`Again::limit`]).
    limited: bool,
}

impl Default for Again {
    fn default() -> Self {
        Self {
            state: State::Idle,
            names: 0,
            unanswered: 0,
            last: None,
            epoch: 0,
            limited: false,
        }
    }
}

impl Again {
    pub fn state(&self) -> State {
        self.state
    }

    /// Names registered since the open.
    pub fn names(&self) -> u32 {
        self.names
    }

    pub fn is_out(&self) -> bool {
        self.state == State::Out
    }

    pub fn is_gone(&self) -> bool {
        self.state == State::Gone
    }

    /// The open file is from a URL: its tries are counted. Set after each
    /// [`Again::reset`].
    pub fn limit(&mut self) {
        self.limited = true;
    }

    /// The tries in a row are spent: "Try now" alone.
    pub fn spent(&self) -> bool {
        self.limited && self.unanswered >= MOST_TRIES
    }

    /// The next try's wait in ms, as the notice says it; none once the
    /// tries are spent ("Try now" alone).
    pub fn next_wait_ms(&self) -> Option<f64> {
        (!self.spent()).then(|| window_ms(self.names))
    }

    /// Whether `failed` (a table of the file's rows has failed reads) makes
    /// a try due at `now`, and what to do.
    pub fn due(&mut self, now: f64, failed: bool) -> Do {
        match self.state {
            State::Out | State::Gone => return Do::Nothing,
            _ if self.spent() => {
                self.state = State::Waiting { at: None };
                return if failed { Do::Spent } else { Do::Nothing };
            }
            _ if !failed => {
                self.state = State::Idle;
                return Do::Nothing;
            }
            State::Idle | State::Waiting { .. } => {}
        }
        if let Some(last) = self.last {
            let at = last + window_ms(self.names);
            if now < at {
                self.state = State::Waiting { at: Some(at) };
                return Do::WakeAt(at);
            }
        }
        self.names += 1;
        self.last = Some(now);
        self.state = State::Out;
        Do::Register {
            name: self.names,
            epoch: self.epoch,
        }
    }

    /// "Try now": its wait passed over, spent tries too (the count starts
    /// over); nothing while a try is out or the host is gone.
    pub fn try_now(&mut self, now: f64, failed: bool) -> Do {
        if matches!(self.state, State::Out | State::Gone) {
            return Do::Nothing;
        }
        self.last = None;
        self.unanswered = 0;
        self.state = State::Idle;
        self.due(now, failed)
    }

    /// The registration that started in `epoch` answered at `now`, or
    /// failed (`ok` false): whether it's this file's. A failure counts
    /// toward [`MOST_TRIES`] and the next waits from it; the workbench asks
    /// [`Again::due`] again after.
    pub fn answered(&mut self, epoch: u32, ok: bool, now: f64) -> bool {
        if epoch != self.epoch || self.state != State::Out {
            return false;
        }
        if ok {
            self.unanswered = 0;
            self.state = State::Idle;
        } else {
            self.unanswered += 1;
            self.last = Some(now);
            self.state = if self.spent() {
                State::Waiting { at: None }
            } else {
                State::Idle
            };
        }
        true
    }

    /// The host answered a status trying again won't change.
    pub fn gone(&mut self) {
        self.state = State::Gone;
    }

    /// The file closed, or opened again after a stop: everything starts
    /// over, and a registration still out is no longer the file's.
    pub fn reset(&mut self) {
        *self = Self {
            epoch: self.epoch.wrapping_add(1),
            ..Self::default()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fails `tries` registrations in a row, each at its window's end.
    fn fail_in_a_row(again: &mut Again, tries: u32, mut now: f64) -> f64 {
        for _ in 0..tries {
            let Do::Register { epoch, .. } = again.due(now, true) else {
                panic!("a try due at {now}: {again:?}");
            };
            again.answered(epoch, false, now);
            now += window_ms(again.names());
        }
        now
    }

    #[test]
    fn a_failed_read_tries_at_once_then_waits_its_window() {
        let mut again = Again::default();
        assert_eq!(again.due(0.0, true), Do::Register { name: 1, epoch: 0 });
        // One out: nothing else starts.
        assert_eq!(again.due(100.0, true), Do::Nothing);
        assert!(again.answered(0, false, 1_000.0));
        assert_eq!(again.due(2_000.0, true), Do::WakeAt(6_000.0));
        assert_eq!(again.state(), State::Waiting { at: Some(6_000.0) });
        assert_eq!(again.due(6_000.0, true), Do::Register { name: 2, epoch: 0 });
        assert!(again.answered(0, true, 6_500.0));
        assert_eq!(again.state(), State::Idle);
    }

    fn limited() -> Again {
        let mut again = Again::default();
        again.limit();
        again
    }

    /// A host that stays down is tried MOST_TRIES times in a row, then
    /// waits for "Try now" alone.
    #[test]
    fn a_count_then_try_now_alone() {
        let mut again = limited();
        let now = fail_in_a_row(&mut again, MOST_TRIES, 0.0);
        assert_eq!(again.state(), State::Waiting { at: None });
        assert_eq!(again.next_wait_ms(), None);
        assert_eq!(again.due(now + 3_600_000.0, true), Do::Spent);
        // "Try now" passes over it, and an answer starts the count over.
        let Do::Register { name, epoch } = again.try_now(now, true) else {
            panic!("Try now registers: {again:?}");
        };
        assert_eq!(name, MOST_TRIES + 1);
        assert!(again.answered(epoch, true, now));
        assert_eq!(again.next_wait_ms(), Some(60_000.0));
        let next = now + window_ms(again.names());
        fail_in_a_row(&mut again, MOST_TRIES - 1, next);
        assert!(matches!(again.state(), State::Idle));
    }

    #[test]
    fn try_now_passes_over_the_wait_but_never_one_out() {
        let mut again = Again::default();
        again.due(0.0, true);
        assert_eq!(again.try_now(10.0, true), Do::Nothing);
        again.answered(0, false, 10.0);
        assert_eq!(again.due(20.0, true), Do::WakeAt(5_010.0));
        assert_eq!(
            again.try_now(30.0, true),
            Do::Register { name: 2, epoch: 0 }
        );
    }

    #[test]
    fn a_host_gone_is_never_tried_again() {
        let mut again = Again::default();
        again.due(0.0, true);
        again.gone();
        assert_eq!(again.due(120_000.0, true), Do::Nothing);
        assert_eq!(again.try_now(120_000.0, true), Do::Nothing);
    }

    /// Nothing failed (a success fixed it, the view closed): no try is due,
    /// and a wait is given up.
    #[test]
    fn nothing_failed_is_nothing_due() {
        let mut again = Again::default();
        again.due(0.0, true);
        again.answered(0, false, 0.0);
        again.due(10.0, true);
        assert_eq!(again.due(20.0, false), Do::Nothing);
        assert_eq!(again.state(), State::Idle);
    }

    /// The close or a reopen starts a new epoch: an answer that lands after
    /// touches nothing, and the names start over.
    #[test]
    fn a_late_answer_under_another_epoch_touches_nothing() {
        let mut again = Again::default();
        let Do::Register { epoch, .. } = again.due(0.0, true) else {
            panic!();
        };
        again.reset();
        assert!(!again.answered(epoch, true, 10.0));
        assert_eq!(again.names(), 0);
        assert_eq!(again.due(20.0, true), Do::Register { name: 1, epoch: 1 });
    }

    /// Spent stays spent whatever comes between (nothing failed for a
    /// while: a view closed, the engine down), until "Try now".
    #[test]
    fn spent_stays_spent_till_try_now() {
        let mut again = limited();
        let now = fail_in_a_row(&mut again, MOST_TRIES, 0.0);
        assert_eq!(again.due(now, false), Do::Nothing);
        assert_eq!(again.state(), State::Waiting { at: None });
        assert_eq!(again.due(now + 120_000.0, true), Do::Spent);
        assert!(matches!(again.try_now(now, true), Do::Register { .. }));
    }

    /// A dropped file has no host and no notice: its tries aren't counted.
    #[test]
    fn a_dropped_file_tries_on() {
        let mut again = Again::default();
        let now = fail_in_a_row(&mut again, MOST_TRIES + 2, 0.0);
        assert!(!again.spent());
        assert!(matches!(again.due(now, true), Do::Register { .. }));
    }
}
