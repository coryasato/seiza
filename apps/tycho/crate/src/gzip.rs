//! Gzip read a step at a time, in Tycho's own wasm: a `.jsonl.gz` or a
//! `.csv.gz` is opened as the file inside it, with nothing unzipped first
//! (`docs/DECISIONS.md`, "Files and CSV", 2026-12-22, "A compressed file is
//! inflated in Tycho's own wasm…"; what was tried,
//! `docs/research/tycho-gzip.md` at the repo root). `miniz_oxide` inflates;
//! what is around its deflate is read here:
//!
//! - **A file is members, one after another** (joined shards, `bgzip`, a log
//!   appended to), each a header with optional fields, a deflate stream, and
//!   a trailer with the CRC-32 and the size (modulo 4 GiB) of what it held.
//!   Both are held against what was inflated.
//! - **Damage stops the reading where it's met** ([`Damage`]), every byte
//!   before it given. A checksum is known only once its member is read, so a
//!   wrong one at the file's end is a file read whole
//!   ([`Ended::WrongChecksum`]), and one with more after it is a stop.
//! - **Zeros after a member are skipped** (a tape's or a block device's
//!   padding), and a member after them is read, as Python does.
//!
//! The caller gives the zipped bytes and takes what each [`Inflater::step`]
//! unzipped; a step gives at most [`RING`] bytes, so a caller on the page's
//! thread can let a frame draw between two.

use crc32fast::Hasher;
use miniz_oxide::inflate::TINFLStatus;
use miniz_oxide::inflate::core::{DecompressorOxide, decompress, inflate_flags};

#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;

/// Gzip's first two bytes, which say a file is one whatever its name.
pub const MAGIC: [u8; 2] = [0x1F, 0x8B];

/// The most bytes a step gives, and the output kept behind it: a power of
/// two, as `miniz_oxide` asks of a buffer it wraps around in, and at least
/// the 32 KiB deflate looks back.
pub const RING: usize = 1 << 18;

/// Deflate, the one method gzip has.
const DEFLATE: u8 = 8;
/// The header's flags: a checksum of its own, then its optional fields.
const HAS_CHECKSUM: u8 = 1 << 1;
const HAS_EXTRA: u8 = 1 << 2;
const HAS_NAME: u8 = 1 << 3;
const HAS_COMMENT: u8 = 1 << 4;
/// Flags no version of gzip uses: what follows them can't be known.
const RESERVED: u8 = 0b1110_0000;

/// What stopped the reading before the file's end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Damage {
    /// The file ends inside a member, its trailer included.
    CutShort,
    /// A member that can't be inflated.
    Broken,
    /// A member's checksum or size isn't what was inflated, and the file
    /// goes on after it.
    Checksum,
    /// Bytes that don't start a member: something left over, or a member
    /// whose start is damaged, which look the same.
    NotGzip,
}

/// How a file ended ([`Inflater::ended`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    Whole,
    /// Every byte was read, and the last member's checksum or size isn't
    /// what was inflated.
    WrongChecksum,
    Stopped(Damage),
}

/// What a step did.
#[derive(Debug, PartialEq, Eq)]
pub struct Step<'a> {
    /// How many of the bytes given it's done with.
    pub used: usize,
    /// What it unzipped, in place until the next step.
    pub bytes: &'a [u8],
}

/// Where in a member the reading is.
enum Place {
    Header(Header),
    Deflate,
    /// The trailer's bytes so far.
    Trailer([u8; 8], usize),
    /// Past a member: zeros, another member, or the file's end.
    After,
    Stopped(Damage),
}

/// Reads a gzip file's bytes in order ([the module](self)).
pub struct Inflater {
    place: Place,
    deflate: Box<DecompressorOxide>,
    ring: Box<[u8]>,
    /// Where in `ring` the next byte goes.
    at: usize,
    /// This member's bytes so far: their checksum and their count, modulo
    /// 4 GiB as its trailer has it.
    sum: Hasher,
    size: u32,
    /// The member just read, or its header, isn't what its checksum says.
    wrong: bool,
    zeros: bool,
}

impl Default for Inflater {
    fn default() -> Self {
        Self::new()
    }
}

impl Inflater {
    pub fn new() -> Self {
        Self {
            place: Place::Header(Header::new()),
            deflate: Box::default(),
            ring: vec![0; RING].into_boxed_slice(),
            at: 0,
            sum: Hasher::new(),
            size: 0,
            wrong: false,
            zeros: false,
        }
    }

    /// Reads on in `input`, the file's bytes from the first one no step has
    /// used, until something is unzipped, `input` is used up, or damage is
    /// met. **A step that uses nothing and gives nothing** wants the file's
    /// next bytes, or has stopped at damage ([`Self::damage`]): only after
    /// one has everything given been unzipped.
    pub fn step(&mut self, input: &[u8]) -> Step<'_> {
        let mut used = 0;
        loop {
            if matches!(self.place, Place::Deflate) {
                let from = self.at;
                let (taken, given) = self.inflate(&input[used..]);
                used += taken;
                if given > 0 {
                    return Step {
                        used,
                        bytes: &self.ring[from..from + given],
                    };
                }
                if matches!(self.place, Place::Deflate) {
                    break;
                }
                continue;
            }
            if matches!(self.place, Place::Stopped(_)) {
                break;
            }
            let Some(&byte) = input.get(used) else { break };
            self.around(byte);
            // The byte that shows the damage isn't used: it's no part of
            // what was read.
            if matches!(self.place, Place::Stopped(_)) {
                break;
            }
            used += 1;
        }
        Step { used, bytes: &[] }
    }

    /// The damage the reading stopped at. A file cut short isn't known
    /// here, only once it has no more bytes ([`Self::ended`]).
    pub fn damage(&self) -> Option<Damage> {
        match self.place {
            Place::Stopped(damage) => Some(damage),
            _ => None,
        }
    }

    /// How the file ended, asked once every byte of it was given and a step
    /// gave nothing more.
    pub fn ended(&self) -> Ended {
        match self.place {
            Place::Stopped(damage) => Ended::Stopped(damage),
            Place::After if self.wrong => Ended::WrongChecksum,
            Place::After => Ended::Whole,
            Place::Header(_) | Place::Deflate | Place::Trailer(..) => {
                Ended::Stopped(Damage::CutShort)
            }
        }
    }

    /// Whether zeros followed a member: DuckDB's own reader refuses such a
    /// file, so its SQL says so.
    pub fn zeros(&self) -> bool {
        self.zeros
    }

    /// Inflates `input` into the ring, no further than its end: how many
    /// bytes were used, and how many given.
    fn inflate(&mut self, input: &[u8]) -> (usize, usize) {
        let (status, used, given) = decompress(
            &mut self.deflate,
            input,
            &mut self.ring,
            self.at,
            inflate_flags::TINFL_FLAG_HAS_MORE_INPUT,
        );
        self.sum.update(&self.ring[self.at..self.at + given]);
        self.size = self.size.wrapping_add(given as u32);
        self.at = (self.at + given) % RING;
        match status {
            TINFLStatus::Done => self.place = Place::Trailer([0; 8], 0),
            TINFLStatus::NeedsMoreInput | TINFLStatus::HasMoreOutput => {}
            _ => self.place = Place::Stopped(Damage::Broken),
        }
        (used, given)
    }

    /// Reads a byte outside a deflate stream.
    fn around(&mut self, byte: u8) {
        match &mut self.place {
            Place::Header(header) => match header.read(byte) {
                Read::More => {}
                Read::Done { wrong } => {
                    self.wrong = wrong;
                    self.deflate.init();
                    self.sum.reset();
                    self.size = 0;
                    self.place = Place::Deflate;
                }
                Read::Damaged(damage) => self.stop(damage),
            },
            Place::Trailer(trailer, at) => {
                trailer[*at] = byte;
                *at += 1;
                if *at == trailer.len() {
                    let [a, b, c, d, e, f, g, h] = *trailer;
                    self.wrong |= u32::from_le_bytes([a, b, c, d]) != self.sum.clone().finalize()
                        || u32::from_le_bytes([e, f, g, h]) != self.size;
                    self.place = Place::After;
                }
            }
            Place::After if byte == 0 => self.zeros = true,
            // More of the file after a member that was wrong.
            Place::After if self.wrong => self.stop(Damage::Checksum),
            Place::After => {
                self.place = Place::Header(Header::new());
                self.around(byte);
            }
            Place::Deflate | Place::Stopped(_) => {}
        }
    }

    fn stop(&mut self, damage: Damage) {
        self.place = Place::Stopped(damage);
    }
}

/// A member's header, read a byte at a time: 10 bytes, then the fields its
/// flags name, in this order.
struct Header {
    field: Field,
    flags: u8,
    /// Everything before the header's own checksum, which is its low half.
    sum: Hasher,
}

#[derive(Clone, Copy)]
enum Field {
    /// The magic, the method, the flags, then a time, a level, and a
    /// system, which say nothing Tycho needs.
    Fixed(usize),
    /// The extra field's length, its first byte then its second.
    ExtraLength(Option<u8>),
    Extra(u16),
    Name,
    Comment,
    /// The same of the header's checksum.
    Checksum(Option<u8>),
    Done,
}

enum Read {
    More,
    Done { wrong: bool },
    Damaged(Damage),
}

impl Header {
    fn new() -> Self {
        Self {
            field: Field::Fixed(0),
            flags: 0,
            sum: Hasher::new(),
        }
    }

    fn read(&mut self, byte: u8) -> Read {
        let mut wrong = false;
        let next = match self.field {
            Field::Fixed(at @ (0 | 1)) if byte != MAGIC[at] => {
                return Read::Damaged(Damage::NotGzip);
            }
            Field::Fixed(2) if byte != DEFLATE => return Read::Damaged(Damage::Broken),
            Field::Fixed(3) if byte & RESERVED != 0 => return Read::Damaged(Damage::Broken),
            Field::Fixed(at) => {
                if at == 3 {
                    self.flags = byte;
                }
                if at < 9 {
                    Field::Fixed(at + 1)
                } else {
                    self.after(0)
                }
            }
            Field::ExtraLength(None) => Field::ExtraLength(Some(byte)),
            Field::ExtraLength(Some(low)) => match u16::from_le_bytes([low, byte]) {
                0 => self.after(HAS_EXTRA),
                length => Field::Extra(length),
            },
            Field::Extra(1) => self.after(HAS_EXTRA),
            Field::Extra(left) => Field::Extra(left - 1),
            Field::Name if byte == 0 => self.after(HAS_NAME),
            Field::Comment if byte == 0 => self.after(HAS_COMMENT),
            field @ (Field::Name | Field::Comment) => field,
            Field::Checksum(None) => Field::Checksum(Some(byte)),
            Field::Checksum(Some(low)) => {
                let sum = self.sum.clone().finalize() as u16;
                wrong = u16::from_le_bytes([low, byte]) != sum;
                Field::Done
            }
            Field::Done => Field::Done,
        };
        if !matches!(self.field, Field::Checksum(_)) {
            self.sum.update(&[byte]);
        }
        self.field = next;
        match next {
            Field::Done => Read::Done { wrong },
            _ => Read::More,
        }
    }

    /// The field that follows the one `read` flags: the next one the header
    /// says it has. Their order is the flags' own, but for the checksum's.
    fn after(&self, read: u8) -> Field {
        let has = |flag: u8| flag > read && self.flags & flag != 0;
        if has(HAS_EXTRA) {
            Field::ExtraLength(None)
        } else if has(HAS_NAME) {
            Field::Name
        } else if has(HAS_COMMENT) {
            Field::Comment
        } else if self.flags & HAS_CHECKSUM != 0 {
            Field::Checksum(None)
        } else {
            Field::Done
        }
    }
}
