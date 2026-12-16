//! An open's number, given once (the hardening audit of 2026-12-12): every
//! name an open gives DuckDB carries it (`tycho/file-<n>.parquet`, a CSV's
//! `tycho_csv.f<n>`, a view's stored tables), and an answer is held to the
//! open that asked by it (`file_open`'s guards; the recovery's "names never
//! used again").
//!
//! - **A choice is numbered as it's made** ([`Opens::chosen`]: a drop, the
//!   picker, the sample, an address), before anything is read of it, and
//!   the number goes with it through the sniff, the hold until the engine
//!   is locked, and the open. Nothing reads the counter again for it, so a
//!   file held while another is chosen keeps its own.
//! - **An open from a kept handle** ("Open it as it is now", a file opened
//!   afresh after a stop, a CSV read again) is numbered apart
//!   ([`Opens::again`], from 2³² up), so it never takes a number a choice
//!   had or will have.
//! - **[`Open`] is neither `Clone` nor `Copy`, and only [`Opens`] makes
//!   one:** what opens takes it by value, so one number opens once.

/// Where [`Opens::again`]'s numbers start: past any count of choices.
const AGAIN_FROM: u64 = 1 << 32;

/// Gives every open its number.
#[derive(Debug, Default)]
pub struct Opens {
    chosen: u64,
    again: u64,
}

/// One open's number: what names its tables and holds its answers.
#[derive(Debug, PartialEq, Eq)]
pub struct Open(u64);

impl Open {
    pub fn get(&self) -> u64 {
        self.0
    }

    /// Whether it opens a kept handle ([`Opens::again`]): the file that was
    /// open, opened again, never a file chosen.
    pub fn is_again(&self) -> bool {
        self.0 > AGAIN_FROM
    }
}

impl Opens {
    /// A file chosen: the next number.
    pub fn chosen(&mut self) -> Open {
        self.chosen += 1;
        Open(self.chosen)
    }

    /// A file opened from a kept handle: a number no choice takes.
    pub fn again(&mut self) -> Open {
        self.again += 1;
        Open(AGAIN_FROM + self.again)
    }

    /// Whether `open` is the last choice: a sniff that answers after
    /// another was chosen opens nothing.
    pub fn is_last(&self, open: &Open) -> bool {
        open.0 == self.chosen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Parquet file held before the lock, and a CSV chosen meanwhile:
    /// each opens under its own number, whichever opens first.
    #[test]
    fn a_held_file_keeps_its_number() {
        let mut opens = Opens::default();
        let held = opens.chosen();
        let csv = opens.chosen();
        assert_ne!(held, csv);
        assert!(!opens.is_last(&held));
        assert!(opens.is_last(&csv));
        assert_eq!((held.get(), csv.get()), (1, 2));
    }

    /// An open afresh takes a number no choice had, before or after.
    #[test]
    fn an_open_afresh_is_numbered_apart() {
        let mut opens = Opens::default();
        let first = opens.chosen();
        let afresh = opens.again();
        assert!(afresh.is_again() && !first.is_again());
        let next = opens.chosen();
        let again = opens.again();
        let numbers = [first.get(), afresh.get(), next.get(), again.get()];
        for (i, a) in numbers.iter().enumerate() {
            for b in &numbers[i + 1..] {
                assert_ne!(a, b);
            }
        }
        // An open afresh is no choice: the last choice is still the last.
        assert!(opens.is_last(&next));
        assert!(!opens.is_last(&again));
    }
}
