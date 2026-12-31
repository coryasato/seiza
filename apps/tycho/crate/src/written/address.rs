//! A written view as it rides the page's address (`docs/DECISIONS.md`,
//! "Scope", 2026-12-19, "A view's link: `#view=` and the written form,
//! deflated in the wasm, as base64url…"): after the page's `#`, so it
//! never reaches a server.
//!
//! - A view of a file from the device is `#view=<view>`; of a remote
//!   file, `#https://host/file.parquet#view=<view>`: the address as
//!   [`Address::fragment`] writes it, then a second `#`, which no address
//!   holds and where its parser already stops.
//! - `<view>` is a version's letter, then the form's JSON
//!   ([`Written::text`]), deflated as zlib writes it (`miniz_oxide`), as
//!   base64url with no padding. **Zlib's, not raw deflate, for its
//!   checksum** (Adler-32, verified as it's read): raw deflate has none,
//!   and one link in about two hundred with a single character changed
//!   read as a view with other text. It costs a link 8 characters.
//! - **The whole link is [`LINK_MOST`] characters at most** ([`link`]):
//!   what carries a link (a mail client, a chat app) is what cuts one.
//! - **Reading inflates no further than the view's cap**
//!   ([`super::VIEW_MOST`]): deflate can return a thousand times its
//!   input, so a short link can hold megabytes.
//!
//! An address alone reads as it always has ([`Carried::Address`]); no
//! view's text reads as an address (base64url holds no `:`); and a link
//! cut anywhere past its address, or with a character changed, reads as
//! unreadable, never as part of a view or as another.

use std::fmt;

use super::{From, Unread, VIEW_MOST, Why, Written};
use crate::remote::Address;

#[cfg(test)]
mod tests;

/// The most characters a link to a view holds, the page's own address
/// with it: a longer one arrives by mail, and not everywhere
/// (`docs/DECISIONS.md`, "Scope", 2026-12-26).
pub const LINK_MOST: usize = 2_000;

/// What a view follows after a `#`.
pub const MARK: &str = "view=";

/// The letter of the form this build writes after [`MARK`]: how the text
/// after it is packed (zlib, then base64url). A later letter is a newer
/// Tycho's.
const LETTER: char = 'a';

/// What the page's address holds after its `#`.
#[derive(Debug, Clone, PartialEq)]
pub enum Carried {
    /// A file's address alone, as before there were views.
    Address(Address),
    /// A view, alone (a file from the device) or after a file's address:
    /// read, or why it wasn't. An unread view beside an address leaves the
    /// address as good as it was.
    View {
        address: Option<Address>,
        view: Result<Box<Written>, Unread>,
    },
    /// Neither: text that is no address and no view.
    Neither,
}

/// The page's own address after its `#` (with or without the `#`), read;
/// none where nothing follows it.
pub fn carried(hash: &str) -> Option<Carried> {
    let text = hash.strip_prefix('#').unwrap_or(hash);
    if text.is_empty() {
        return None;
    }
    if let Some(view) = text.strip_prefix(MARK) {
        return Some(Carried::View {
            address: None,
            view: unpacked(view),
        });
    }
    let (first, rest) = match text.split_once('#') {
        Some((first, rest)) => (first, Some(rest)),
        None => (text, None),
    };
    let Some(address) = Address::from_fragment(first) else {
        return Some(Carried::Neither);
    };
    Some(match rest {
        None => Carried::Address(address),
        Some(rest) => Carried::View {
            address: Some(address),
            // Anything after the second `#` but a whole view is a link cut
            // short: no address Tycho writes holds one.
            view: match rest.strip_prefix(MARK) {
                Some(view) => unpacked(view),
                None => Err(Unread::Unreadable(Why::Address)),
            },
        },
    })
}

/// The text after [`MARK`], read: its letter, base64url, the zlib stream
/// inflated no further than a view's cap and held to its checksum, then
/// the form's own reader ([`super::read`]), as a link's.
fn unpacked(text: &str) -> Result<Box<Written>, Unread> {
    let unreadable = || Unread::Unreadable(Why::Address);
    let mut chars = text.chars();
    match chars.next() {
        Some(LETTER) => {}
        Some(letter) if letter.is_ascii_lowercase() => return Err(Unread::Newer),
        _ => return Err(unreadable()),
    }
    let packed = from_base64url(chars.as_str()).ok_or_else(unreadable)?;
    let bytes = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&packed, VIEW_MOST)
        .map_err(|why| match why.status {
            miniz_oxide::inflate::TINFLStatus::HasMoreOutput => Unread::TooLarge,
            _ => unreadable(),
        })?;
    let json = String::from_utf8(bytes).map_err(|_| unreadable())?;
    super::read(&json, From::Link).map(Box::new)
}

/// `written` as it follows the page's `#`: after `address`, a remote
/// file's, and a second `#`, or alone.
pub fn fragment(address: Option<&Address>, written: &Written) -> String {
    let packed = miniz_oxide::deflate::compress_to_vec_zlib(written.text().as_bytes(), 9);
    let view = format!("{MARK}{LETTER}{}", base64url(&packed));
    match address {
        Some(address) => format!("{}#{view}", address.fragment()),
        None => format!("#{view}"),
    }
}

/// Why a view has no link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoLink {
    /// Its link would be `chars` characters, past [`LINK_MOST`].
    TooLong { chars: usize },
    /// Its text is past a view's cap ([`VIEW_MOST`]), however short it
    /// packs: the reader would refuse it.
    TooLarge,
    /// A sheet's: nothing written names which one yet.
    Sheet,
}

impl fmt::Display for NoLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong { chars } => write!(
                f,
                "This view is too large for a link: {} characters, and a link holds {}.",
                thousands(*chars),
                thousands(LINK_MOST)
            ),
            Self::TooLarge => {
                f.write_str("This view is too large for a link: it holds more than a view can.")
            }
            Self::Sheet => f.write_str("A view of an XLSX file has no link yet."),
        }
    }
}

fn thousands(count: usize) -> String {
    let digits = count.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// The link to `written` on `page`, the page's own address with no `#`
/// (`https://tycho.seiza.io/`), or why it has none: its link past
/// [`LINK_MOST`], or its text past a view's cap, which the reader would
/// refuse however short it packs. Said before the press, never a link
/// that fails where it lands.
pub fn link(page: &str, address: Option<&Address>, written: &Written) -> Result<String, NoLink> {
    if !written.fits() {
        return Err(NoLink::TooLarge);
    }
    let link = format!("{page}{}", fragment(address, written));
    let chars = link.chars().count();
    if chars > LINK_MOST {
        return Err(NoLink::TooLong { chars });
    }
    Ok(link)
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// `bytes` as base64url (RFC 4648, section 5), no padding: every
/// character one a fragment holds as it is.
fn base64url(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let group = chunk.iter().enumerate().fold(0u32, |group, (at, byte)| {
            group | (u32::from(*byte) << (16 - 8 * at))
        });
        for at in 0..=chunk.len() {
            out.push(ALPHABET[((group >> (18 - 6 * at)) & 63) as usize] as char);
        }
    }
    out
}

/// [`base64url`] read back; none for a character outside its alphabet
/// (padding among them), a length no encoding has, or bits left over that
/// aren't zero, so one run of bytes has one text.
fn from_base64url(text: &str) -> Option<Vec<u8>> {
    let text = text.as_bytes();
    if text.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 4 * 3 + 2);
    for chunk in text.chunks(4) {
        let mut group = 0u32;
        for (at, c) in chunk.iter().enumerate() {
            let six = ALPHABET.iter().position(|a| a == c)? as u32;
            group |= six << (18 - 6 * at);
        }
        let bytes = chunk.len() - 1;
        if group & (0x00FF_FFFF >> (8 * bytes)) != 0 {
            return None;
        }
        out.extend((0..bytes).map(|at| (group >> (16 - 8 * at)) as u8));
    }
    Some(out)
}
