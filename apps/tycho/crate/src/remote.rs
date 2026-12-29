//! A file from a URL, as far as it is words and text: the address typed or
//! pasted, read into the one form Tycho fetches, shows, and carries after
//! the page's `#` ([`Address`]); what is said of a remote file (its
//! refusals, the ask, a step's cost, where its rows come from); and the
//! first box's answer to what's typed there ([`answer`]). Natively tested.
//!
//! The decisions: `docs/DECISIONS.md`, "Scope", 2026-12-10 ("What the first
//! screen's input takes", "A remote file is told by its two ends…", "A step
//! that would read more than 32 MB…", "Where the rows come from, said", and
//! "When a remote file's host stops answering…"); the words are the design
//! canvas's "Open from a URL" boards.
//!
//! **The address is read here, not by the `url` crate,** which isn't in the
//! wasm (its WHATWG parser and IDNA tables would be) and accepts far more
//! than a visitor's paste needs. What this takes is a strict subset on
//! which a browser's parser agrees, and the request is made from the form
//! written here, so what is shown is what is fetched: a backslash, a
//! control character, a percent sign in a host, and a host a browser would
//! read as a number in another form (`2130706433`, `0x7f.1`) are refused,
//! dot segments are resolved, and an international name is shown and
//! fetched in its ASCII form (`xn--…`), so a host that imitates another
//! with lookalike letters doesn't read as that other.

use std::net::Ipv6Addr;

use crate::files::{Kind, kind_of};

/// A Parquet file's address: `https://`, or `http://` on the visitor's own
/// machine, with no user or password and no fragment. Its `Debug` writes
/// no query, so a token never reaches a console or a panic's message.
#[derive(Clone, PartialEq, Eq)]
pub struct Address {
    secure: bool,
    /// ASCII and lower case; an international label as `xn--…`, an IPv6
    /// address in brackets.
    host: String,
    /// None where it is the scheme's own.
    port: Option<u16>,
    /// Starts with `/`, its dot segments resolved, percent-encoded.
    path: String,
    /// Kept for the request (a signed link's token) and never shown.
    query: Option<String>,
}

impl std::fmt::Debug for Address {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Address")
            .field("shown", &self.shown())
            .field("query", &self.query.as_ref().map(|_| "…"))
            .finish()
    }
}

/// Why typed text isn't taken as an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotTaken {
    /// Not an `https://` address Tycho reads: no scheme, another scheme
    /// (`s3://`, `hf://`), no host, or text a browser would read another way.
    NotAnAddress,
    /// `http://` to a host that isn't the visitor's own machine.
    Insecure,
    /// `http://` to the visitor's own machine in a form the page's policy
    /// can't name (`[::1]`, or `127.x.x.x` but `127.0.0.1`): every browser
    /// would refuse it in its own words (`loopback`).
    Loopback,
    /// A user or a password before the host.
    Credentials,
}

/// The first box's answer to anything that isn't an address, with no file
/// open, a command included: the stand-in's place.
pub const FIRST_BOX: &str = "Paste a Parquet file's address, starting https://, or open a file first: choose one, drop one on the page, or open the sample.";

impl NotTaken {
    /// Its line, where the box is the first screen's (`file_open` false)
    /// or the top bar's with a file open.
    pub fn words(self, file_open: bool) -> &'static str {
        match self {
            Self::NotAnAddress if file_open => {
                "Tycho opens a Parquet file's address that starts https://."
            }
            Self::NotAnAddress => FIRST_BOX,
            Self::Insecure => {
                "Tycho opens https:// addresses: a browser blocks an http:// file from a page served over https://."
            }
            Self::Loopback => {
                "Tycho opens a file from this computer's own server at localhost or 127.0.0.1 alone: write its address with one of those."
            }
            Self::Credentials => {
                "That address holds a user name or a password. Tycho sends no sign-in to a file's host: paste a public address."
            }
        }
    }
}

/// `text` with what is often around a pasted address taken off: spaces and
/// hidden characters (a byte-order mark, a zero-width space),
/// one pair of quotes, backticks, or angle brackets, and a markdown link
/// read as its address (`[name](https://…)`, a title after it dropped).
pub fn tidy(text: &str) -> &str {
    let ends = |c: char| c.is_whitespace() || hidden(c);
    let mut text = text.trim_matches(ends);
    if text.starts_with('[')
        && text.ends_with(')')
        && let Some(at) = text.find("](")
    {
        let inside = text[at + 2..text.len() - 1].trim();
        text = inside
            .split_once(char::is_whitespace)
            .map_or(inside, |(address, _)| address);
    }
    const PAIRS: [(char, char); 6] = [
        ('"', '"'),
        ('\'', '\''),
        ('`', '`'),
        ('<', '>'),
        ('\u{201C}', '\u{201D}'),
        ('\u{2018}', '\u{2019}'),
    ];
    for (open, close) in PAIRS {
        if text.len() >= open.len_utf8() + close.len_utf8()
            && text.starts_with(open)
            && text.ends_with(close)
        {
            text = text[open.len_utf8()..text.len() - close.len_utf8()].trim_matches(ends);
            break;
        }
    }
    text
}

impl Address {
    /// What was typed or pasted, tidied ([`tidy`]) and read.
    pub fn parse(text: &str) -> Result<Self, NotTaken> {
        Self::read(tidy(text))
    }

    /// The page's own address after its `#` (with or without the `#`), as
    /// [`Address::fragment`] wrote it; None for anything else.
    pub fn from_fragment(hash: &str) -> Option<Self> {
        Self::read(hash.strip_prefix('#').unwrap_or(hash)).ok()
    }

    fn read(text: &str) -> Result<Self, NotTaken> {
        use NotTaken::*;
        if text.chars().any(|c| c.is_control() || c == '\\') {
            return Err(NotAnAddress);
        }
        let (scheme, rest) = text.split_once("://").ok_or(NotAnAddress)?;
        let secure = match scheme.to_ascii_lowercase().as_str() {
            "https" => true,
            "http" => false,
            _ => return Err(NotAnAddress),
        };
        let rest = rest.split_once('#').map_or(rest, |(before, _)| before);
        let (authority, tail) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
        if authority.contains('@') {
            return Err(Credentials);
        }
        let (path, query) = match tail.split_once('?') {
            Some((path, query)) => (path, Some(query)),
            None => (tail, None),
        };
        let (host, port) = host_port(authority, secure).ok_or(NotAnAddress)?;
        if !secure && !loopback(&host) {
            return Err(if unnamed_loopback(&host) {
                Loopback
            } else {
                Insecure
            });
        }
        Ok(Self {
            secure,
            host,
            port,
            path: path_form(path),
            query: query.map(|query| encode(query, QUERY_SET)),
        })
    }

    /// The whole address, its query with it: what the engine is given.
    pub fn href(&self) -> String {
        let query = self
            .query
            .as_ref()
            .map_or(String::new(), |query| format!("?{query}"));
        format!("{}{query}", self.shown())
    }

    /// What the page's own address carries after its `#`, read back by
    /// [`Address::from_fragment`]. It holds the query: the file's link is
    /// the whole address.
    pub fn fragment(&self) -> String {
        format!("#{}", self.href())
    }

    /// The address as the ask, the file's menu, and the log's lines show
    /// it: its origin and its path, never its query.
    pub fn shown(&self) -> String {
        format!("{}{}", self.origin(), self.path)
    }

    /// `https://host[:port]`.
    pub fn origin(&self) -> String {
        let scheme = if self.secure { "https" } else { "http" };
        format!("{scheme}://{}", self.host())
    }

    /// The host as every line names it, its port with it where the
    /// scheme's isn't.
    pub fn host(&self) -> String {
        match self.port {
            Some(port) => format!("{}:{port}", self.host),
            None => self.host.clone(),
        }
    }

    /// Whether the address has a query, which nothing shows.
    pub fn has_query(&self) -> bool {
        self.query.is_some()
    }

    /// The file's name: the path's last segment (the last that isn't empty),
    /// decoded but for a slash or a backslash (`%2F` and `%5C` stay as
    /// they are, so one segment never reads as a host and a path), its
    /// hidden and control characters taken out, cut to [`NAME_CHARS`];
    /// [`UNNAMED`] where the path names none, never the host, since a
    /// view's state holds the name. Hostile text: it goes where a dropped
    /// file's name goes, and is never trusted; the page shows it isolated
    /// from the text around it.
    pub fn name(&self) -> String {
        let segment = self
            .path
            .split('/')
            .rev()
            .find(|segment| !segment.is_empty())
            .unwrap_or_default();
        let decoded = String::from_utf8_lossy(&decode(segment, b"/\\")).into_owned();
        let name = shown_text(&decoded);
        if name.is_empty() {
            return UNNAMED.into();
        }
        cut(&name)
    }
}

/// `text` from outside as it may be shown: its hidden and control
/// characters ([`hidden`]) taken out, each run of white space one space,
/// none at either end. Never refused: what an emoji in a real file's name
/// is joined with is among the characters taken out.
pub(crate) fn shown_text(text: &str) -> String {
    shown_of(text, false)
}

/// [`shown_text`] with an emoji kept whole, for a view's name, which the
/// visitor may have written: the joiner stays between two emoji, and the
/// selector of an emoji's color after one, where neither can hide or spell
/// anything.
pub(crate) fn shown_words(text: &str) -> String {
    shown_of(text, true)
}

/// What joins emoji into one (`U+200D`).
pub(crate) const JOINER: char = '\u{200d}';

/// Whether `c` is drawn as an emoji, or may be in one joined.
fn emoji(c: char) -> bool {
    matches!(c as u32, 0x2190..=0x21ff | 0x2300..=0x23ff | 0x2600..=0x27bf | 0x2b00..=0x2bff | 0x1f000..=0x1faff)
}

fn shown_of(text: &str, joined: bool) -> String {
    const COLORED: char = '\u{fe0f}';
    let chars: Vec<char> = text.chars().collect();
    let stays = |at: usize| {
        let c = chars[at];
        let before = |back: usize| at.checked_sub(back).map(|at| chars[at]);
        let after_emoji = before(1).is_some_and(emoji)
            || (before(1) == Some(COLORED) && before(2).is_some_and(emoji));
        !hidden(c)
            || (joined
                && match c {
                    COLORED => before(1).is_some_and(emoji),
                    JOINER => after_emoji && chars.get(at + 1).copied().is_some_and(emoji),
                    _ => false,
                })
    };
    let mut shown = String::new();
    for c in (0..chars.len()).filter(|&at| stays(at)).map(|at| chars[at]) {
        if c.is_whitespace() {
            if !shown.is_empty() && !shown.ends_with(' ') {
                shown.push(' ');
            }
        } else {
            shown.push(c);
        }
    }
    shown.truncate(shown.trim_end().len());
    shown
}

/// A file's name from outside (a written view's source's,
/// `crate::written`), as an address's own is shown: [`shown_text`], cut to
/// [`NAME_CHARS`].
pub(crate) fn shown_name(name: &str) -> String {
    cut(&shown_text(name))
}

/// The name of a file whose address names none (`https://host/`).
pub const UNNAMED: &str = "unnamed.parquet";

/// The longest name shown; a longer one keeps its start and its end (the
/// extension), "…" between.
pub const NAME_CHARS: usize = 120;

fn cut(name: &str) -> String {
    let count = name.chars().count();
    if count <= NAME_CHARS {
        return name.to_owned();
    }
    const END: usize = 40;
    let start: String = name.chars().take(NAME_CHARS - END - 1).collect();
    let end: String = name.chars().skip(count - END).collect();
    format!("{start}…{end}")
}

/// A character that draws nothing or reorders the text around it: a
/// control, and Unicode's default-ignorable characters (direction marks
/// and overrides, zero-width ones, fillers, variation selectors, tags).
fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{00AD}'
                | '\u{034F}'
                | '\u{061C}'
                | '\u{115F}'
                | '\u{1160}'
                | '\u{17B4}'
                | '\u{17B5}'
                | '\u{180B}'..='\u{180F}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{3164}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{FFF0}'..='\u{FFFB}'
                | '\u{1BCA0}'..='\u{1BCA3}'
                | '\u{1D173}'..='\u{1D17A}'
                | '\u{E0000}'..='\u{E0FFF}'
        )
}

fn host_port(authority: &str, secure: bool) -> Option<(String, Option<u16>)> {
    let (host, port) = match authority.strip_prefix('[') {
        Some(rest) => {
            let (inside, after) = rest.split_once(']')?;
            let port = match after {
                "" => None,
                after => Some(after.strip_prefix(':')?),
            };
            (format!("[{}]", inside.parse::<Ipv6Addr>().ok()?), port)
        }
        None => match authority.rsplit_once(':') {
            Some((host, port)) => (domain(host)?, Some(port)),
            None => (domain(authority)?, None),
        },
    };
    let port = match port {
        None | Some("") => None,
        Some(port) => {
            if !port.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let port: u16 = port.parse().ok()?;
            (port != if secure { 443 } else { 80 }).then_some(port)
        }
    };
    Some((host, port))
}

/// A host name in its ASCII form, or None where a browser would read it
/// otherwise than as written.
fn domain(host: &str) -> Option<String> {
    // The ideographic and full-width full stops separate labels, as a
    // browser takes them.
    let host: String = host
        .chars()
        .map(|c| match c {
            '\u{3002}' | '\u{FF0E}' | '\u{FF61}' => '.',
            c => c,
        })
        .collect();
    let labels: Vec<&str> = host.split('.').collect();
    // A trailing dot is the root's, and kept.
    let (labels, trailing) = match labels.split_last() {
        Some((last, rest)) if last.is_empty() && !rest.is_empty() => (rest, true),
        _ => (&labels[..], false),
    };
    let mut ascii = Vec::with_capacity(labels.len());
    for label in labels {
        if label.is_empty() {
            return None;
        }
        ascii.push(label_ascii(label)?);
    }
    // A browser reads a host whose last label is a number as an IPv4
    // address, in forms a reader wouldn't take for one: only the dotted
    // four decimals are taken.
    if ascii.last().is_some_and(|last| ends_in_number(last)) {
        return dotted_quad(&ascii).then(|| ascii.join("."));
    }
    let dot = if trailing { "." } else { "" };
    let host = format!("{}{dot}", ascii.join("."));
    // DNS's limit, which no browser passes either.
    (host.len() <= 253).then_some(host)
}

/// The longest label DNS takes, in characters before its encoding too, so
/// the encoding's work is bounded whatever is pasted.
const LABEL_MAX: usize = 63;

fn label_ascii(label: &str) -> Option<String> {
    if label.chars().count() > LABEL_MAX {
        return None;
    }
    if label.is_ascii() {
        return label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            .then(|| label.to_ascii_lowercase());
    }
    let refused = |c: char| {
        c.is_whitespace()
            || c.is_control()
            || hidden(c)
            || (c.is_ascii() && !(c.is_ascii_alphanumeric() || c == '-'))
            // Full-width and small forms, which a browser maps to others
            // (full-width `example` to `example`): refused, not encoded.
            || ('\u{FE50}'..='\u{FE6F}').contains(&c)
            || ('\u{FF00}'..='\u{FFEF}').contains(&c)
    };
    if label.chars().any(refused) {
        return None;
    }
    let lower: String = label.chars().flat_map(char::to_lowercase).collect();
    // A sign that lowercases to a letter (the Kelvin sign to `k`) is that
    // letter, as a browser maps it, never a foreign label of one.
    if lower.is_ascii() {
        return label_ascii(&lower);
    }
    Some(format!("xn--{}", punycode(&lower)?))
}

fn ends_in_number(label: &str) -> bool {
    let hex = label
        .strip_prefix("0x")
        .or_else(|| label.strip_prefix("0X"));
    match hex {
        Some(digits) => digits.bytes().all(|b| b.is_ascii_hexdigit()),
        None => !label.is_empty() && label.bytes().all(|b| b.is_ascii_digit()),
    }
}

fn dotted_quad(labels: &[String]) -> bool {
    labels.len() == 4
        && labels.iter().all(|label| {
            !label.is_empty()
                && label.len() <= 3
                && label.bytes().all(|b| b.is_ascii_digit())
                && (label == "0" || !label.starts_with('0'))
                && label.parse::<u16>().is_ok_and(|n| n <= 255)
        })
}

/// The visitor's own machine, which every browser holds trustworthy over
/// `http://` as over `https://`, in the two forms the page's policy in its
/// remote state can name (`worker/src/policy.ts`, `REMOTE_SOURCES`): a
/// policy can't write a range or an IPv6 literal, so the rest of
/// `127.0.0.0/8` and `[::1]` are refused here, in Tycho's words, rather
/// than by the browser in its own (`docs/DECISIONS.md`, "Scope", 2026-12-16
/// and 2026-12-17).
fn loopback(host: &str) -> bool {
    // `localhost.` isn't: not every browser keeps it from DNS.
    matches!(host, "localhost" | "127.0.0.1")
}

/// Whether `host`, as [`Address::host`] writes it (its port with it), is
/// the visitor's own machine.
fn on_this_computer(host: &str) -> bool {
    loopback(host.split_once(':').map_or(host, |(name, _)| name))
}

/// The visitor's own machine in a form `loopback` refuses: `[::1]`, and the
/// rest of `127.0.0.0/8`, refused with words that name the two forms taken.
fn unnamed_loopback(host: &str) -> bool {
    let labels: Vec<String> = host.split('.').map(str::to_owned).collect();
    host == "[::1]" || (labels[0] == "127" && dotted_quad(&labels))
}

/// RFC 3492's encoding of one label (without its `xn--`).
fn punycode(input: &str) -> Option<String> {
    const BASE: u32 = 36;
    const TMIN: u32 = 1;
    const TMAX: u32 = 26;
    let digit = |d: u32| {
        char::from(if d < 26 {
            b'a' + d as u8
        } else {
            b'0' + (d - 26) as u8
        })
    };
    let points: Vec<u32> = input.chars().map(u32::from).collect();
    let mut out: String = input.chars().filter(char::is_ascii).collect();
    let basic = out.len() as u32;
    let mut handled = basic;
    if basic > 0 {
        out.push('-');
    }
    let (mut n, mut delta, mut bias) = (128u32, 0u32, 72u32);
    while (handled as usize) < points.len() {
        let next = *points.iter().filter(|&&c| c >= n).min()?;
        delta = delta.checked_add((next - n).checked_mul(handled + 1)?)?;
        n = next;
        for &c in &points {
            if c < n {
                delta = delta.checked_add(1)?;
            }
            if c == n {
                let mut q = delta;
                let mut k = BASE;
                loop {
                    let t = if k <= bias {
                        TMIN
                    } else if k >= bias + TMAX {
                        TMAX
                    } else {
                        k - bias
                    };
                    if q < t {
                        break;
                    }
                    out.push(digit(t + (q - t) % (BASE - t)));
                    q = (q - t) / (BASE - t);
                    k += BASE;
                }
                out.push(digit(q));
                bias = adapt(delta, handled + 1, handled == basic);
                delta = 0;
                handled += 1;
            }
        }
        delta = delta.checked_add(1)?;
        n += 1;
    }
    Some(out)
}

fn adapt(delta: u32, points: u32, first: bool) -> u32 {
    const BASE: u32 = 36;
    let mut delta = delta / if first { 700 } else { 2 };
    delta += delta / points;
    let mut k = 0;
    while delta > ((BASE - 1) * 26) / 2 {
        delta /= BASE - 1;
        k += BASE;
    }
    k + (BASE * delta) / (delta + 38)
}

/// The path with its dot segments resolved, as a browser resolves them
/// (`%2e` among them), and encoded.
fn path_form(path: &str) -> String {
    if path.is_empty() {
        return "/".into();
    }
    let segments: Vec<&str> = path.split('/').skip(1).collect();
    let mut out: Vec<String> = Vec::new();
    for (at, segment) in segments.iter().enumerate() {
        let last = at + 1 == segments.len();
        match segment.to_ascii_lowercase().as_str() {
            ".." | ".%2e" | "%2e." | "%2e%2e" => {
                out.pop();
                if last {
                    out.push(String::new());
                }
            }
            "." | "%2e" => {
                if last {
                    out.push(String::new());
                }
            }
            _ => out.push(encode(segment, PATH_SET)),
        }
    }
    format!("/{}", out.join("/"))
}

/// What a browser encodes in a path, beyond controls and non-ASCII.
const PATH_SET: &[u8] = b" \"#<>?^`{}";
/// The same in a query, and a backtick, which a browser encodes in a
/// fragment: the address after the page's `#` reads back as written.
const QUERY_SET: &[u8] = b" \"#<>'`";

fn encode(text: &str, set: &[u8]) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii() && !c.is_ascii_control() && !set.contains(&(c as u8)) {
            out.push(c);
        } else {
            let mut bytes = [0; 4];
            for byte in c.encode_utf8(&mut bytes).bytes() {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    out
}

/// `text` percent-decoded, but for the bytes in `keep`, left encoded.
fn decode(text: &str, keep: &[u8]) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = |b: u8| char::from(b).to_digit(16);
        if bytes[at] == b'%'
            && let (Some(high), Some(low)) = (
                bytes.get(at + 1).and_then(|&b| hex(b)),
                bytes.get(at + 2).and_then(|&b| hex(b)),
            )
            && !keep.contains(&((high * 16 + low) as u8))
        {
            out.push((high * 16 + low) as u8);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    out
}

// ---------- The page's state ----------

thread_local! {
    static SERVED_REMOTE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The page was served in its remote state (the Worker's mark, read by the
/// page and handed to `start`): a file from a URL opens, where the strict
/// page asks first. Set once, before the first frame; a page changes state
/// only by reloading.
pub fn set_served_remote(remote: bool) {
    SERVED_REMOTE.set(remote);
}

/// Whether the page was served in its remote state.
pub fn served_remote() -> bool {
    SERVED_REMOTE.get()
}

// ---------- The first box's answer ----------

/// What the box does with what was typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// An address, on the strict page: the page asks before anything is
    /// asked of its host.
    Ask(Address),
    /// An address, on the page in its remote state: it opens.
    Open(Address),
    /// One line, in place of the grammar's answer; `address` where it's
    /// an address refused (a fault), None for the first box's line.
    Refused {
        words: &'static str,
        address: Option<NotTaken>,
    },
    /// Not an address, with a file open: the command grammar's to read.
    Grammar,
}

/// The answer to `text`, typed or pasted in the first screen's box (no
/// file open) or the top bar's (a file open), on the page as it was served
/// (`remote`: in its remote state). Text shaped as an address (a scheme
/// and `://`) is an address or refused as one; with no file open,
/// anything else is refused in one line, a command among it.
pub fn answer(text: &str, file_open: bool, remote: bool) -> Answer {
    let tidied = tidy(text);
    if shaped_as_address(tidied) {
        return match Address::read(tidied) {
            Ok(address) if remote => Answer::Open(address),
            Ok(address) => Answer::Ask(address),
            Err(not) => Answer::Refused {
                words: not.words(file_open),
                address: Some(not),
            },
        };
    }
    // Blank is the grammar's (nothing); text that tidies to nothing (`""`,
    // `<>`) isn't blank, and with no file open is the one line too.
    if file_open || text.trim().is_empty() {
        Answer::Grammar
    } else {
        Answer::Refused {
            words: FIRST_BOX,
            address: None,
        }
    }
}

/// A scheme, then `://` (`https://…`, and `s3://…`, refused as one), or
/// `http:` or `https:` without both slashes, which a browser reads as an
/// address and Tycho refuses as one.
fn shaped_as_address(text: &str) -> bool {
    let lower = text.get(..6).unwrap_or(text).to_ascii_lowercase();
    if lower.starts_with("https:") || lower.starts_with("http:") {
        return true;
    }
    text.split_once("://").is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    })
}

// ---------- What is said ----------

/// How long the page waits for a host's first answer before it gives the
/// open up, and the least an open from a URL's [`Deadline`] gives DuckDB's
/// read after it.
pub const WAIT_MS: u32 = 20_000;

/// What a footer adds to the open's [`Deadline`]: 5 s a MB, its fetch on a
/// slow link (a quarter of a MB a second, about 2 Mbps) and DuckDB's parse
/// beside it (a second a MB allowed: the 44.9 MB test footer was fetched and
/// read in 4 s on the local origin; `docs/DECISIONS.md`, "Scope",
/// 2026-12-12, "The footer's ceiling is 128 MB…"). DuckDB fetches the footer in one
/// request, so no count of bytes moves until it lands, and the time is
/// the footer's length's: 30 s for 2 MB, 4 min for the test footer, 11 at
/// the ceiling. Cancel gives an open up sooner.
pub const FOOTER_BYTES_PER_MS: f64 = 200.0;

/// An open from a URL's one deadline (the hardening audit of 2026-12-12)
/// for DuckDB's read of its footer: from the probe's answer, [`WAIT_MS`]
/// and the footer's time ([`FOOTER_BYTES_PER_MS`]), the clock stopped
/// while the footer's ask waits on the visitor's press. Before the probe
/// answers, its own wait bounds the host, in its words, and the time the
/// registration queues behind DuckDB's worker is no host's. A host that
/// answers the probe and then stalls on the footer's read holds DuckDB's
/// worker in a synchronous request no cancel reaches, so past this the open
/// is over and says so ([`Refused::Stalled`]), with "Restart DuckDB" its
/// way on. Times are ms from `timeOrigin`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Deadline {
    started: f64,
    /// [`WAIT_MS`] and the footer's time.
    allowed_ms: f64,
    /// The ask's waits that ended.
    paused_ms: f64,
    /// The ask waiting now, since then.
    paused_at: Option<f64>,
}

impl Deadline {
    /// The probe answered at `at`, its tail giving the footer's `length`.
    pub fn reading(at: f64, length: u64) -> Self {
        Self {
            started: at,
            allowed_ms: f64::from(WAIT_MS) + length as f64 / FOOTER_BYTES_PER_MS,
            paused_ms: 0.0,
            paused_at: None,
        }
    }

    /// The footer's ask waits on the visitor.
    pub fn pause(&mut self, at: f64) {
        self.paused_at.get_or_insert(at);
    }

    /// The visitor answered.
    pub fn resume(&mut self, at: f64) {
        if let Some(since) = self.paused_at.take() {
            self.paused_ms += (at - since).max(0.0);
        }
    }

    /// The ms left at `now`, none while the clock is stopped; at most 0
    /// once it has passed.
    pub fn left(&self, now: f64) -> Option<f64> {
        if self.paused_at.is_some() {
            return None;
        }
        Some(self.allowed_ms - (now - self.started - self.paused_ms))
    }
}

/// A refusal, as the first screen's alert draws it: its heading and its
/// line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub title: String,
    pub detail: String,
}

/// Why a remote file doesn't open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// The host's answer to the page's probe, as the engine tells it.
    Host(crate::sources::Refusal),
    /// What the file's two ends say it is ([`told`]).
    Csv,
    /// JSON Lines or JSON, by its name: no index either, so a URL is
    /// Parquet only (`docs/DECISIONS.md`, "Scope", 2026-12-20, "Not in JSON
    /// Lines…").
    Json,
    Encrypted,
    Spreadsheet,
    Empty,
    NotParquet,
    /// Its last bytes claim a footer that can't fit in the file.
    BadFooter,
    /// Its footer, of these bytes, is past [`FOOTER_CEILING`].
    FooterTooLarge(u64),
    /// Its host answered the probe, then stopped answering while DuckDB
    /// read the footer, past the open's [`Deadline`]: DuckDB's worker is
    /// still held by the read, so the next open would wait behind it.
    Stalled,
    /// The same, the worker free: the read failed under the open (a
    /// connection cut, or WebKit's limit, `web/src/engine/remote.ts`), or
    /// the worker let go of a [`Refused::Stalled`] one.
    LetGo,
}

impl Refused {
    /// Whether the way on is "Restart DuckDB": the worker is held.
    pub fn restarts(self) -> bool {
        self == Self::Stalled
    }
}

/// What a remote file's first and last bytes (the engine's `RemoteFacts`)
/// and its name say it is: for a Parquet file, its footer's length as its
/// last 8 bytes claim it ([`footer_length`]), else why it's refused, in the
/// words a dropped file of the kind gets. A footer that can't fit in the
/// file, or past [`FOOTER_CEILING`], is refused before anything of it is
/// fetched (`docs/DECISIONS.md`, "Scope", 2026-12-12, "A footer past 32
/// MB asks…").
pub fn told(name: &str, size: u64, head: &[u8], tail: &[u8]) -> Result<u64, Refused> {
    let marker = &tail[tail.len().saturating_sub(4)..];
    match kind_of(name, "", size, &head[..head.len().min(4)], marker) {
        Kind::Parquet => match footer_length(size, tail) {
            None => Err(Refused::BadFooter),
            Some(length) if length > FOOTER_CEILING => Err(Refused::FooterTooLarge(length)),
            Some(length) => Ok(length),
        },
        Kind::EncryptedParquet => Err(Refused::Encrypted),
        Kind::Csv | Kind::Utf16Csv | Kind::Utf32Csv => Err(Refused::Csv),
        Kind::JsonLines | Kind::JsonArray | Kind::Utf16JsonLines | Kind::Utf32JsonLines => {
            Err(Refused::Json)
        }
        Kind::Spreadsheet => Err(Refused::Spreadsheet),
        Kind::Empty => Err(Refused::Empty),
        // What's inside gzip is asked of a file on the device alone
        // (`files::told`).
        Kind::Other
        | Kind::Zstd
        | Kind::ZippedParquet
        | Kind::ZippedTwice
        | Kind::Unsaid
        | Kind::CutShort
        | Kind::Damaged => Err(Refused::NotParquet),
    }
}

/// The footer's length a Parquet file's last 8 bytes claim (a 4-byte
/// little-endian length, then `PAR1`): the host's word, so none where it
/// can't fit between the file's leading `PAR1` and those 8 bytes, or is
/// nothing at all.
pub fn footer_length(size: u64, tail: &[u8]) -> Option<u64> {
    let at = tail.len().checked_sub(8)?;
    let length = u64::from(u32::from_le_bytes(tail[at..at + 4].try_into().ok()?));
    (length > 0 && length.saturating_add(12) <= size).then_some(length)
}

/// The largest footer Tycho reads, past which the open is refused whatever
/// is allowed: what DuckDB's worker can hold of it beside its budget for
/// work. A footer costs the worker's heap about 16 times its bytes (its
/// parse, then the layout's row a column chunk), measured on the test
/// files' 44.9 and 181.9 MB footers (`docs/DECISIONS.md`, "Scope",
/// 2026-12-12, "The footer's ceiling is 128 MB…").
pub const FOOTER_CEILING: u64 = 128_000_000;

/// The way on, where a file can be dropped and where it is chosen (a
/// phone's page takes no drop).
fn way_on(phone: bool) -> &'static str {
    if phone {
        "Download it, then choose it here."
    } else {
        "Download it, then drop it here."
    }
}

/// The first screen's refusal of the file at `host` named `name` (URL 12
/// and 15).
pub fn refusal(why: Refused, host: &str, name: &str, phone: bool) -> Line {
    use crate::sources::Refusal::*;
    let way = way_on(phone);
    let line = |title: String, detail: String| Line { title, detail };
    let here = on_this_computer(host);
    let give = if phone { "choose" } else { "drop" };
    match why {
        // The browser's to refuse, and a page isn't told that it did: from
        // an `https:` page Safari blocks one over `http://` as insecure
        // content, and Chrome and Firefox ask the visitor first. The words
        // name the `http://`, since one over `https://` gets them too.
        Refused::Host(Network) if here => line(
            format!("Tycho couldn't read from {host}"),
            format!(
                "Safari doesn't let this page read an http:// address on this computer, and Chrome and Firefox ask you first. If yours allowed it, no server answered there, or it doesn't let other sites read its files. You can {give} the file here instead."
            ),
        ),
        Refused::Host(TimedOut) if here => line(
            format!("{host} didn't answer in {} s", WAIT_MS / 1000),
            format!(
                "Your browser may be asking whether this page can reach this computer: allow it, then try again. Or {give} the file here."
            ),
        ),
        Refused::Host(Network) => line(
            format!("Tycho couldn't read from {host}"),
            if phone {
                "The site didn't answer, or it doesn't let other sites read its files. Download the file, then choose it here.".into()
            } else {
                "The site didn't answer, or it doesn't let other sites read its files; a browser can't tell which. If the address opens in a tab, download the file, then drop it here.".into()
            },
        ),
        Refused::Host(Status(status @ (404 | 410))) => line(
            format!("{host} has no file at that address"),
            format!("It answered {status}. Check the address, then paste it again."),
        ),
        Refused::Host(Status(status @ (401 | 403))) => line(
            format!("{host} won't send that file"),
            format!(
                "It answered {status}: the file may need a sign-in, which Tycho never sends, or its link may have expired. If it opens in a tab, {}",
                lower_first(way)
            ),
        ),
        Refused::Host(Status(200)) => line(
            format!("{host} sends the file only whole"),
            format!(
                "Tycho reads only the parts in view, and the host answered with the whole file. {way}"
            ),
        ),
        Refused::Host(Status(429)) => line(
            format!("{host} asks Tycho to slow down"),
            format!(
                "It answered 429: too many requests from this browser for now. Try again in a minute, or {}",
                lower_first(way)
            ),
        ),
        Refused::Host(Status(status @ 500..=599)) => line(
            format!("{host} answered {status}"),
            format!(
                "Its server had a problem. Try again later, or {}",
                lower_first(way)
            ),
        ),
        Refused::Host(Status(status)) => line(
            format!("{host} answered {status}"),
            format!("Tycho asked for a part of the file and didn't get it. {way}"),
        ),
        Refused::Host(Page(_)) => line(
            "That address is a web page, not a Parquet file".into(),
            "Look for its download or raw link, and paste that.".into(),
        ),
        Refused::Host(Unsized) => line(
            format!("{host} doesn't say how large the file is"),
            format!(
                "Tycho needs a file's size to read only the parts in view, and this host gives none. {way}"
            ),
        ),
        Refused::Host(TimedOut) => line(
            format!("{host} didn't answer in {} s", WAIT_MS / 1000),
            format!("It may be slow or down. Try again, or {}", lower_first(way)),
        ),
        Refused::Csv => line(
            format!("{name} is a CSV"),
            format!(
                "A CSV has no index, so Tycho can't read only the parts in view from a URL. {way}"
            ),
        ),
        Refused::Json => line(
            format!("{name} is a JSON file"),
            format!(
                "JSON has no index, so Tycho can't read only the parts in view from a URL. {way}"
            ),
        ),
        Refused::Encrypted => line(
            format!("{name} is an encrypted Parquet file"),
            "Tycho can't read those.".into(),
        ),
        Refused::Spreadsheet => line(
            format!("{name} is a spreadsheet's file"),
            format!(
                "Tycho opens Parquet files from a URL. Download it, save it as a UTF-8 CSV from your spreadsheet app, then {} that file here.",
                if phone { "choose" } else { "drop" }
            ),
        ),
        Refused::Empty => line(
            format!("{name} is empty"),
            "Check the address, then paste it again.".into(),
        ),
        Refused::NotParquet => line(
            format!("{name} isn't a Parquet file"),
            format!(
                "Its ends hold no Parquet marker (PAR1), and Tycho opens Parquet files from a URL. {way}"
            ),
        ),
        Refused::BadFooter => line(
            format!("{name} isn't a Parquet file Tycho can read"),
            "Its last bytes give its footer a length the file can't hold: it may be cut short or damaged. Check the address, then paste it again.".into(),
        ),
        Refused::Stalled => line(
            format!("{host} stopped answering while Tycho read the file's footer"),
            "DuckDB is still waiting on it: Restart DuckDB to open another file.".into(),
        ),
        Refused::LetGo => line(
            refusal(Refused::Stalled, host, name, phone).title,
            // Not the browser's to refuse here: the host has answered.
            format!("It may be slow or down. Try again, or {}", lower_first(way)),
        ),
        Refused::FooterTooLarge(length) => line(
            format!("{name}'s footer is too large to read here"),
            format!(
                "Its footer alone is {}, more than a browser tab can hold once it's read. Open it with a tool on your computer.",
                mb(length)
            ),
        ),
    }
}

fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or(String::new(), |first| {
        first.to_lowercase().chain(chars).collect()
    })
}

/// While the host's first answer is awaited, with Cancel.
pub fn waiting(host: &str) -> String {
    format!("Waiting for {host}…")
}

/// What Enter does with an address on the page in its remote state, as
/// it's typed.
pub fn enter_opens(address: &Address) -> String {
    format!("Enter opens {} from {}.", address.name(), address.host())
}

/// What Enter does with an address on the strict page, as it's typed:
/// the ask (`crate::frame::AskView`) is drawn at Enter.
pub fn enter_asks(address: &Address) -> String {
    format!(
        "Enter asks before this page reads {} from {}.",
        address.name(),
        address.host()
    )
}

/// What Enter does with an address on the page in its remote state, as
/// it's typed over a file still shown, `open`: the ask (Context 7) is
/// drawn at Enter.
pub fn enter_asks_over(address: &Address, open: &str) -> String {
    format!(
        "Enter asks before {} from {} opens in place of {open}.",
        address.name(),
        address.host()
    )
}

/// The ask over a file still shown, on the page in its remote state
/// (Context 7): an address typed or pasted while `open` is open (with its
/// views' count) or still opening (`None`).
pub struct ReplaceAsk {
    pub title: String,
    pub detail: String,
    /// The plain button's, and Escape's: "Keep gcat.parquet".
    pub keep: String,
}

/// [`ReplaceAsk`]'s words for a file from `host`.
pub fn replace_ask(open: &str, views: Option<usize>, host: &str) -> ReplaceAsk {
    let closes = match views {
        Some(1) => format!("{open}, its view, and its log close when it opens."),
        Some(views) => format!("{open}, its {views} views, and its log close when it opens."),
        None => format!("{open} stops opening when this one opens."),
    };
    ReplaceAsk {
        title: format!("Open this file in place of {open}?"),
        detail: format!(
            "{closes} {host} will see your network address and which parts of the file are read."
        ),
        keep: format!("Keep {}", cut_name(open, KEEP_NAME_MOST)),
    }
}

/// The most characters of a file's name its Keep button holds.
const KEEP_NAME_MOST: usize = 40;

/// `name` cut to `most` characters, "…" its last.
fn cut_name(name: &str, most: usize) -> String {
    if name.chars().count() <= most {
        return name.into();
    }
    let kept: String = name.chars().take(most - 1).collect();
    format!("{kept}…")
}

/// The notice while an address opened over a file still shown is asked
/// of its host first (`crate::dataset::probe`): the file stays until the
/// address reads.
pub fn probing(name: &str, host: &str, open: &str) -> String {
    format!("Asking {host} for {name}: {open} stays open until it answers.")
}

/// The same address refused at its probe, `title` and `detail` its
/// refusal's (`refusal`): one line for the notice, the file kept named
/// before the way on, so a cut line still says it.
pub fn kept_open(title: &str, detail: &str, open: &str) -> String {
    let title = title.trim_end_matches('.');
    let mut line = format!("{title}. {open} is still open.");
    if !detail.is_empty() {
        line.push(' ');
        line.push_str(detail);
    }
    line
}

/// An address typed over `open` turned down at its ask ("Keep
/// gcat.parquet", or the strict page's "Not now"): what the kept answer
/// says became of it, `opening` where `open` hadn't finished opening
/// (`docs/DECISIONS.md`, "Scope", 2026-12-16, "The kept answer follows
/// what it holds…").
pub fn kept_over(name: &str, open: &str, opening: bool) -> String {
    let still = if opening {
        "still opening"
    } else {
        "still open"
    };
    format!("{name} wasn't opened. {open} is {still}.")
}

/// A link whose address, after the page's `#`, doesn't read as one.
pub const LINK_UNREAD: &str =
    "That link's address isn't one Tycho opens. Paste the file's address, starting https://.";

/// The ask's heading (URL 1, 4, 6, 14).
pub const ASK_TITLE: &str = "Let this page read files from other sites?";
/// Its buttons.
pub const ALLOW: &str = "Allow, and open the file";
pub const NOT_NOW: &str = "Not now";
/// The first screen's box when a file's footer is past [`ASK_ABOVE`]
/// (URL 20): asked before the open reads it, `bytes` what reading it
/// fetches (`crate::fetch::footer`).
pub struct FooterAsk {
    pub title: &'static str,
    pub detail: String,
    pub allow: String,
    pub foot: String,
}

/// [`FooterAsk`]'s words for `name` from `host`.
pub fn footer_ask(name: &str, bytes: u64, host: &str) -> FooterAsk {
    let size = mb(bytes);
    FooterAsk {
        title: "This file's footer is large",
        detail: format!(
            "Opening {name} reads its footer first: about {size} from {host}. It says where each column of each row group lies; Tycho reads nothing else of the file until you scroll or take a step."
        ),
        allow: format!("Read about {size}"),
        foot: format!("Nothing more is read from {host} until you allow it"),
    }
}

/// The one press a link's file waits for on a page already in its remote
/// state.
pub const OPEN_FILE: &str = "Open the file";
/// Above the file's name and address, where a link named the file (URL 6).
pub const LINK_LEAD: &str = "A link brought you here to open";

/// Where the ask is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask<'a> {
    /// An address typed or pasted, no file open (URL 1 and 14).
    Typed,
    /// The same with a file open, named: it closes with the reload (URL 4).
    OverFile(&'a str),
    /// The same with a file still opening, named: it stops with the
    /// reload.
    OverOpening(&'a str),
    /// An address a link carried, on the strict page (URL 6).
    Link,
}

/// The ask's line under its heading.
pub fn ask_detail(ask: Ask, host: &str) -> String {
    let lead = match ask {
        Ask::Typed => format!(
            "Tycho connects to nothing but itself until you allow it. Opening this file means reading from {host}, and the page reloads to allow that."
        ),
        Ask::OverFile(_) | Ask::OverOpening(_) => "The page reloads to allow it.".into(),
        Ask::Link => "Tycho connects to nothing but itself until you allow it, and the page reloads when you do.".into(),
    };
    let closes = match ask {
        Ask::OverFile(name) => {
            format!(" {name} and its views close with the reload: open it again after.")
        }
        Ask::OverOpening(name) => {
            format!(" {name} stops opening with the reload: open it again after.")
        }
        _ => String::new(),
    };
    format!(
        "{lead} Until you turn it off, the page can read from any site you open a file from. {host} will see your network address and which parts of the file are read.{closes}"
    )
}

/// The ask's foot.
pub fn ask_foot(host: &str) -> String {
    format!("Nothing is asked of {host} until you allow it")
}

/// The same under a link's one press on the page in its remote state.
pub fn open_foot(host: &str) -> String {
    format!("Nothing is asked of {host} until you open it")
}

/// The line under a link's file on a page already in its remote state,
/// over [`OPEN_FILE`].
pub fn open_detail(host: &str) -> String {
    format!("Opening it reads from {host}. {}", learns(host))
}

/// What a screen reader hears as a remote file starts to open, before
/// its host answers (`docs/DECISIONS.md`, "Scope", 2026-12-11, "Back and
/// a screen reader…").
pub fn opening(name: &str, host: &str) -> String {
    format!("Opening {name} from {host}")
}

/// The same once it's open: its name and facts.
pub fn opened(name: &str, facts: &str) -> String {
    format!("{name} is open. {facts}")
}

/// What the file's host learns, and what it doesn't (URL 10).
pub fn learns(host: &str) -> String {
    format!(
        "{host} sees your network address and which parts of the file are read. It doesn't see what you type, filter, or select, or any other file."
    )
}

/// The status bar's words where "Local only" is on the strict page: a
/// file from the device, open on the page in its remote state (URL 7).
pub const STAYS: &str = "Stays in this tab";

/// The status bar's words with a remote file open (URL 2): "Read from
/// huggingface.co · 6.2 MB · the file is 412 MB". Two facts, each in its
/// own unit, never a share: what's fetched counts a range read twice twice,
/// so it passes the file's size (`docs/DECISIONS.md`, "Scope", 2026-12-23).
pub fn read_from(host: &str, read: u64, size: u64) -> String {
    format!("Read from {host} · {}", read_of(read, size))
}

/// What's been read of the file, and its size: "6.2 MB · the file is
/// 412 MB" (the Connections section's line, `crate::trust`).
pub fn read_of(read: u64, size: u64) -> String {
    format!("{} · the file is {}", mb(read), mb(size))
}

/// The same in the file's menu (URL 10), "so far" after what's read.
pub fn read_so_far(host: &str, read: u64, size: u64) -> String {
    format!(
        "Read from {host} · {} so far · the file is {}",
        mb(read),
        mb(size)
    )
}

/// The most a step reads of a remote file before it asks first, in what
/// it fetches as `crate::fetch` reckons it.
pub const ASK_ABOVE: u64 = 32_000_000;

/// Whether a step that reads `bytes` asks first.
pub fn asks_first(bytes: u64) -> bool {
    bytes > ASK_ABOVE
}

/// A step that reads past the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Filter,
    Grouping,
    Pivot,
    Totals,
    Export,
    /// The profile's sample stage, and its exact one.
    Sample,
    Exact,
    /// The selection's summary, in its readout.
    Summary,
    /// A sort's copy: the whole file.
    Sort,
}

/// What a step past [`ASK_ABOVE`] says before it runs (URL 8): "This
/// filter reads response whole: 318 MB from huggingface.co." `columns` are
/// the ones it reads; a sort reads the whole file, whatever it names.
pub fn cost(step: Step, columns: &[&str], bytes: u64, host: &str) -> String {
    let (subject, verb) = match step {
        Step::Filter => ("This filter", "reads"),
        Step::Grouping => ("This grouping", "reads"),
        Step::Pivot => ("This pivot", "reads"),
        Step::Totals => ("These totals", "read"),
        Step::Export => ("This export", "reads"),
        Step::Sample => ("The profile's sample", "reads"),
        Step::Exact => ("The exact profile", "reads"),
        Step::Summary => ("This summary", "reads"),
        Step::Sort => ("This sort", "reads"),
    };
    let size = format!("{}{}", about(step), mb(bytes));
    match (step, columns) {
        (Step::Sort, _) => format!("{subject} {verb} the whole file: {size} from {host}."),
        (_, []) => format!("{subject} {verb} {size} from {host}."),
        _ => format!(
            "{subject} {verb} {} whole: {size} from {host}.",
            listed(columns)
        ),
    }
}

/// A step's ask before it runs on a remote file (`crate::task::Asks`), or
/// none where it fetches [`ASK_ABOVE`] or less: its [`figure`], and its
/// words naming the columns its queries read, each once.
pub fn ask(
    step: Step,
    queries: Option<&[&[&str]]>,
    layout: Option<&crate::fetch::Layout>,
    size: u64,
    host: &str,
) -> Option<crate::task::Asks> {
    let named: Vec<&str> = queries
        .unwrap_or_default()
        .iter()
        .flat_map(|q| q.iter().copied())
        .collect();
    asks_for(step, &named, figure(step, queries, layout, size), host)
}

/// [`ask`]'s words for a step reading `columns` that fetches `bytes`, a
/// figure reckoned elsewhere (the selection's summary over its range's
/// row groups): none under the line.
pub fn asks_for(step: Step, columns: &[&str], bytes: u64, host: &str) -> Option<crate::task::Asks> {
    let columns = once(columns);
    asks_first(bytes).then(|| crate::task::Asks {
        ask: 0,
        bytes,
        line: cost(step, &columns, bytes, host),
        button: cost_button(step, bytes),
    })
}

/// What a step fetches whose `queries` each read those columns of every
/// row, as [`ask`] reckons it, past the line or not (a running task's
/// bar's whole): each query's read, added up (`crate::fetch`'s one
/// function, `Layout::columns`: a pivot's values read and its build each
/// fetch its columns), each query's at most the file's `size`; the file's
/// whole `size` for a sort (`None`), and
/// for any step where the footer wasn't read, but an export's, whose every
/// query may then read it all.
pub fn figure(
    step: Step,
    queries: Option<&[&[&str]]>,
    layout: Option<&crate::fetch::Layout>,
    size: u64,
) -> u64 {
    match (queries, layout) {
        // Never past the file: a query reads it once at most, but for an
        // export after another ([`export_queries`]).
        (Some(queries), Some(layout)) => queries
            .iter()
            .map(|columns| layout.columns(columns).min(size))
            .sum(),
        (Some(queries), None) if step == Step::Export => size.saturating_mul(queries.len() as u64),
        _ => size,
    }
}

/// The queries of an export that reads `rows`' columns of a remote file, and
/// `first`'s where it measures its size first. An export after an `earlier`
/// one of the same open counts its rows' read twice: where DuckDB-Wasm's
/// read-ahead stands after a whole read, the next may fetch each byte twice
/// (1,918 MB of the 1 GB file, then 979 the time after: `docs/DECISIONS.md`,
/// "Scope", 2026-12-27). Not where one read, `fetched` bytes, fits what the
/// read-ahead keeps, which the next is served from.
pub fn export_queries(
    rows: Vec<String>,
    first: Option<Vec<String>>,
    earlier: bool,
    fetched: u64,
) -> Vec<Vec<String>> {
    let twice = earlier && fetched > crate::peak::READ_AHEAD;
    let mut queries = vec![rows; if twice { 2 } else { 1 }];
    queries.extend(first);
    queries
}

/// Each column once, in the order first named.
fn once<'a>(reads: &[&'a str]) -> Vec<&'a str> {
    let mut columns: Vec<&str> = Vec::new();
    for column in reads {
        if !columns.contains(column) {
            columns.push(column);
        }
    }
    columns
}

/// The ask in the table's place, a filtered view's page held for the
/// press (URL 16 and 19): its words and its two presses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowsAsk {
    pub line: String,
    /// "This screen (about 70 MB)"; none where the held pages' row groups
    /// aren't known, so a screen allows no less than the whole (URL 21).
    pub screen: Option<String>,
    /// "Scroll freely (up to about 980 MB)".
    pub view: String,
}

/// What the ask in the table's place says of `asked`, a view of `rows`
/// rows (asked again, the rows not yet allowed, `asked.rest_rows`): a
/// filter's, "These rows are far apart in the file. This screen reads
/// about 70 MB; all 3,726 rows about 980 MB from huggingface.co." (URL
/// 16); an unfiltered view's, "This file's row groups are large. The next
/// screen reads about 47 MB; all 1,204,566 rows about 412 MB from
/// huggingface.co." (URL 22); past what a press allowed, "The rows below
/// are past what you allowed. The next screen reads about 38 MB; the rest
/// of the 2,140 rows about 311 MB from huggingface.co." (URL 19); and
/// where the held pages' row groups aren't known (a count that failed, a
/// footer that can't place its rows), the whole figure with one press
/// (URL 21).
pub fn rows_ask(asked: &crate::table::ask::Asked, rows: u64, host: &str) -> RowsAsk {
    let (screen, rest) = (mb(asked.screen), mb(asked.rest));
    if !asked.placed {
        let rows = crate::dataset::format_count(rows);
        return RowsAsk {
            line: format!(
                "Tycho couldn't work out where these {rows} rows lie in the file, so it can't tell what a screen reads. Reading them may read the whole file: up to {rest} from {host}."
            ),
            screen: None,
            view: format!("Scroll freely (up to {rest})"),
        };
    }
    let rows = crate::dataset::format_count(if asked.again { asked.rest_rows } else { rows });
    let line = if asked.again {
        format!(
            "The rows below are past what you allowed. The next screen reads about {screen}; the rest of the {rows} rows about {rest} from {host}."
        )
    } else if asked.filtered {
        format!(
            "These rows are far apart in the file. This screen reads about {screen}; all {rows} rows about {rest} from {host}."
        )
    } else {
        format!(
            "This file's row groups are large. The next screen reads about {screen}; all {rows} rows about {rest} from {host}."
        )
    };
    RowsAsk {
        line,
        screen: Some(format!("This screen (about {screen})")),
        view: format!("Scroll freely (up to about {rest})"),
    }
}

/// The press that runs it: "Read about 318 MB"; a sort's, the file's
/// size, "Read 113 MB".
pub fn cost_button(step: Step, bytes: u64) -> String {
    format!("Read {}{}", about(step), mb(bytes))
}

/// "about " before a figure of what the read-ahead fetches
/// (`crate::fetch`, a model: ×0.88 to ×1.37 of what was fetched, as
/// measured); none before a sort's, which is the file's size and what it
/// fetches.
fn about(step: Step) -> &'static str {
    if step == Step::Sort { "" } else { "about " }
}

/// A step's task's line as it fetches (URL 9): "38 of about 318 MB from
/// huggingface.co" (a sort's "38 of 113 MB"), and past its figure, which
/// the read-ahead passes, the bytes alone: "341 MB from huggingface.co".
pub fn fetched(step: Step, done: u64, whole: u64, host: &str) -> String {
    if done > whole {
        return format!("{} from {host}", mb(done));
    }
    let (done, _) = in_unit(done, unit_of(whole));
    format!("{done} of {}{} from {host}", about(step), mb(whole))
}

/// Find's refusal on a remote file larger than [`ASK_ABOVE`] (URL 11),
/// its figure the file's whole size; None for a smaller one, searched as
/// any file.
pub fn find_refusal(size: u64, host: &str) -> Option<String> {
    asks_first(size).then(|| {
        format!(
            "Find reads every column of every row, {} from {host}, and can't be stopped once it starts. Download the file and drop it here to search it.",
            mb(size)
        )
    })
}

/// The notice while a read that failed is tried again (URL 13), with
/// [`TRY_NOW`].
pub fn stopped_answering(host: &str, seconds: u32) -> String {
    format!(
        "{host} stopped answering. The rows already read stay; Tycho tries again in {seconds} s."
    )
}

/// The notice once the tries in a row are spent
/// (`crate::register_again::MOST_TRIES`): nothing tries again but "Try
/// now".
pub fn stopped_trying(host: &str) -> String {
    format!(
        "{host} still isn't answering. The rows already read stay; Tycho won't try again by itself."
    )
}

pub const TRY_NOW: &str = "Try now";

/// `said`, a notice above, while a try is out: what comes next is this try,
/// which a host that says nothing can hold for a while, not a wait.
pub fn trying_now(said: &str) -> String {
    const KEPT: &str = "The rows already read stay; ";
    match said.split_once(KEPT) {
        Some((before, _)) => format!("{before}{KEPT}Tycho is trying again now."),
        None => said.to_owned(),
    }
}

/// The notice while a read that failed is tried again, by what the host
/// answered: a 429 asks Tycho to slow down (the same wait, the same
/// [`TRY_NOW`]); anything else is [`stopped_answering`].
pub fn tried_again(why: Option<&crate::sources::Refusal>, host: &str, seconds: u32) -> String {
    match why {
        Some(crate::sources::Refusal::Status(429)) => format!(
            "{host} asks Tycho to slow down (429). The rows already read stay; Tycho tries again in {seconds} s."
        ),
        _ => stopped_answering(host, seconds),
    }
}

/// A read that failed, answered with a status that trying again won't
/// change (a 401 or 403, a 404 or 410): said in the notice, the rows read
/// kept, and never tried again. None for any other answer, which is tried
/// again ([`stopped_answering`]).
pub fn gone(why: &crate::sources::Refusal, host: &str) -> Option<String> {
    use crate::sources::Refusal::Status;
    match why {
        Status(status @ (401 | 403)) => Some(format!(
            "{host} now answers {status}: the link may have expired, or the file needs a sign-in, which Tycho never sends. The rows already read stay; paste a fresh link to read the rest."
        )),
        Status(status @ (404 | 410)) => Some(format!(
            "{host} now answers {status}: the file is no longer at that address. The rows already read stay; paste its new address to read the rest."
        )),
        _ => None,
    }
}

/// A remote file registered again, against its open: its size and its
/// `Last-Modified`, both readable from any origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Since {
    /// The same size and the same date.
    Same,
    /// Another size, or another date: it closes, "Open it as it is now".
    Changed,
    /// The same size, but a date missing at the open or now: read again
    /// as it is, and said ([`unchecked`]).
    Unchecked,
}

/// What a remote file's registration again says of it, `opened` and `now`
/// each its size and its `Last-Modified` as sent.
pub fn since(opened: (u64, Option<&str>), now: (u64, Option<&str>)) -> Since {
    match (opened, now) {
        ((before, _), (after, _)) if before != after => Since::Changed,
        ((_, Some(before)), (_, Some(after))) if before != after => Since::Changed,
        ((_, Some(_)), (_, Some(_))) => Since::Same,
        _ => Since::Unchecked,
    }
}

/// A remote file read again whose host gives no date: what Tycho couldn't
/// check, in the notice.
pub fn unchecked(host: &str, name: &str) -> String {
    format!(
        "{host} gives no date for {name}, so Tycho couldn't check that it hasn't changed, and read it again as it is."
    )
}

/// Columns as a step names them: "a", "a and b", "a, b, and c", past three
/// their count.
fn listed(columns: &[&str]) -> String {
    match columns {
        [one] => (*one).to_owned(),
        [a, b] => format!("{a} and {b}"),
        [a, b, c] => format!("{a}, {b}, and {c}"),
        _ => format!("{} columns", columns.len()),
    }
}

/// A file's size, or what's read of one, a remote file's or not, in decimal units: three figures at most, one
/// decimal under ten ("353 B", "4.2 kB", "6.2 MB", "318 MB", "1.4 GB").
pub fn mb(bytes: u64) -> String {
    if bytes < 1_000 {
        return format!("{bytes} B");
    }
    let (value, unit) = in_unit(bytes, unit_of(bytes));
    format!("{value} {unit}")
}

const UNITS: [(u64, &str); 4] = [
    (1_000, "kB"),
    (1_000_000, "MB"),
    (1_000_000_000, "GB"),
    (1_000_000_000_000, "TB"),
];

fn unit_of(bytes: u64) -> usize {
    UNITS
        .iter()
        .rposition(|&(size, _)| bytes as f64 / size as f64 >= 0.9995)
        .unwrap_or(0)
}

fn in_unit(bytes: u64, unit: usize) -> (String, &'static str) {
    let (size, name) = UNITS[unit];
    let value = bytes as f64 / size as f64;
    let text = if value < 9.95 {
        let text = format!("{value:.1}");
        text.strip_suffix(".0").map(str::to_owned).unwrap_or(text)
    } else {
        format!("{value:.0}")
    };
    (text, name)
}

#[cfg(test)]
mod tests;
