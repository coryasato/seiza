//! Files from the visitor's device, and the sample's download. The page
//! takes a drop or the file dialog's choice (`web/src/frame/core.ts`: GPUI
//! can't deliver a browser drop, `.claude/rules/gpui-web.md`) and hands the
//! `File`, a handle to the bytes on disk, to `crate::frame`; DuckDB then
//! reads it by range (`registerFile`). [`told`] reads the first 64 bytes
//! and the last 4, and [`kind_of`] says what they and the name make it. A
//! file that starts as gzip does is told by the first 64 bytes inside it,
//! and its name without its `.gz` (`docs/DECISIONS.md`, "Scope",
//! 2026-12-22, "A file is told as gzip by its first two bytes…"). A CSV's
//! chunks are cut by `crate::csv`, which reads it through [`read`]. What
//! touches a `File` is the web build's; the kinds, the tells, and the
//! refusals' words ([`refusal`]) are natively tested.

#[cfg(target_family = "wasm")]
use js_sys::Uint8Array;
#[cfg(target_family = "wasm")]
use wasm_bindgen::JsCast as _;
#[cfg(target_family = "wasm")]
use wasm_bindgen::prelude::*;
#[cfg(target_family = "wasm")]
use wasm_bindgen_futures::JsFuture;

use crate::gzip::{self, Damage, Ended, Inflater};

/// What a file is ([`told`]): its kind, which is the file's inside where
/// it's gzip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Told {
    pub kind: Kind,
    pub gzip: bool,
}

/// What a file's first and last bytes, and its name, say it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Parquet,
    /// `PARE` at both ends: the columns and footer are encrypted, and DuckDB
    /// needs the key.
    EncryptedParquet,
    /// Named or typed as CSV (or TSV). The name decides: CSV has no magic
    /// bytes, and DuckDB's sniffer says whether it reads as one.
    Csv,
    /// Named as a CSV, and its first bytes are UTF-16's byte-order mark:
    /// DuckDB would refuse it as not UTF-8, so it's told before the engine
    /// is asked.
    Utf16Csv,
    /// The same with UTF-32's mark, whose little-endian form starts as
    /// UTF-16's does.
    Utf32Csv,
    /// A spreadsheet's file: named `.xlsx` or `.xls`, or named as a CSV
    /// with a workbook's first bytes (a zip's, or an old workbook's).
    Spreadsheet,
    /// JSON Lines, one object on each line: named `.jsonl` or `.ndjson`, or
    /// typed as one, or a `.json` file whose first character isn't `[`
    /// (`docs/DECISIONS.md`, "Scope", 2026-12-20, "A JSON Lines file is the
    /// third kind…"). DuckDB's reader says whether its lines are objects.
    JsonLines,
    /// A `.json` file whose first character, past a byte-order mark and
    /// white space, is `[`: one JSON array, which has no line to cut a
    /// chunk at.
    JsonArray,
    /// Named as JSON Lines or JSON, and its first bytes are UTF-16's
    /// byte-order mark, either order.
    Utf16JsonLines,
    /// The same with UTF-32's mark.
    Utf32JsonLines,
    /// Compressed with `zstd`, by its first four bytes or its name: gzip
    /// is what Tycho unzips.
    Zstd,
    /// A Parquet file inside gzip: it's read by range, which gzip hasn't.
    ZippedParquet,
    /// Gzip inside gzip, as a server that compresses a `.gz` leaves it.
    ZippedTwice,
    /// Gzip whose name doesn't say what's inside (`export.gz`,
    /// `evals.log.gz`), which isn't guessed.
    Unsaid,
    /// Gzip that ends before a byte could be unzipped.
    CutShort,
    /// Gzip that no byte can be unzipped of.
    Damaged,
    /// Zero bytes, or gzip with nothing inside.
    Empty,
    Other,
}

/// The way on for a file Tycho can't read as it is, naming no one app
/// (`docs/DECISIONS.md`, "Scope", 2026-11-27).
pub const SAVE_AS_UTF8: &str =
    "Save it as a UTF-8 CSV from your spreadsheet app, then drop that file here.";

/// The way on for a JSON Lines file that isn't UTF-8: its own, since no
/// spreadsheet app writes one.
pub const SAVE_JSON_LINES_AS_UTF8: &str = "Save it as UTF-8, then drop that file here.";

/// The first screen's refusal of a CSV that isn't UTF-8: `utf16` where its
/// byte-order mark said so, else DuckDB's own refusal of its first chunk.
pub fn not_utf8_refusal(name: &str, utf16: bool) -> String {
    refusal_as(name, utf16.then_some("UTF-16"), SAVE_AS_UTF8)
}

/// The same for a CSV whose mark is UTF-32's.
pub fn utf32_refusal(name: &str) -> String {
    refusal_as(name, Some("UTF-32"), SAVE_AS_UTF8)
}

/// The first screen's refusal of a JSON Lines file that isn't UTF-8, as a
/// CSV's in its shape: `encoding` where its byte-order mark said which,
/// else DuckDB's own refusal of its first chunk.
pub fn json_lines_not_utf8_refusal(name: &str, encoding: Option<&str>) -> String {
    refusal_as(name, encoding, SAVE_JSON_LINES_AS_UTF8)
}

fn refusal_as(name: &str, encoding: Option<&str>, way_on: &str) -> String {
    let reads_as = encoding
        .map(|encoding| format!(" It reads as {encoding}."))
        .unwrap_or_default();
    format!("{name} isn't UTF-8 text.{reads_as} {way_on}")
}

/// The first screen's refusal of a spreadsheet's file (Start 3).
pub fn spreadsheet_refusal(name: &str) -> String {
    format!("{name} isn't a CSV, JSONL, or Parquet file. {SAVE_AS_UTF8}")
}

/// What a JSON Lines file is, in a sentence that explains or refuses.
pub const JSON_LINES_ARE: &str = "Tycho reads JSONL: one object on each line.";

/// The first screen's refusal of a `.json` file that is one array (JSONL
/// 3 on the design canvas).
pub fn json_array_refusal(name: &str) -> String {
    format!(
        "{name} is one JSON array. {JSON_LINES_ARE} Save it that way, then drop that file here."
    )
}

/// The first screen's refusal of a compressed file, its last words the
/// file's own kind: "the CSV", "the JSON Lines file".
pub fn compressed_refusal(name: &str, inside: &str) -> String {
    format!("{name} is compressed. Unzip it, then open {inside} inside.")
}

/// The first screen's refusal of a compressed file that ends before its
/// first row does: before a byte of it ([`told`]), or as its first chunk is
/// cut (`crate::chunked::Cut::refusal`).
pub fn cut_short_refusal(name: &str) -> String {
    format!("{name} ends early, before its first row. It may not have been downloaded whole.")
}

/// Why the file named `name`, told as `told` says, can't be opened; none
/// where it can.
pub fn refusal(name: &str, told: Told) -> Option<String> {
    let inside = inside_words(name);
    Some(match told.kind {
        Kind::Csv | Kind::JsonLines if told.gzip => compressed_refusal(name, inside),
        Kind::Parquet | Kind::Csv | Kind::JsonLines => return None,
        Kind::EncryptedParquet => {
            format!("{name} is an encrypted Parquet file. Tycho can't read those.")
        }
        Kind::Utf16Csv => not_utf8_refusal(name, true),
        Kind::Utf32Csv => utf32_refusal(name),
        Kind::Utf16JsonLines => json_lines_not_utf8_refusal(name, Some("UTF-16")),
        Kind::Utf32JsonLines => json_lines_not_utf8_refusal(name, Some("UTF-32")),
        Kind::JsonArray => json_array_refusal(name),
        Kind::Spreadsheet => spreadsheet_refusal(name),
        // Gzip 9 to 11 on the design canvas.
        Kind::Zstd => format!(
            "{name} is compressed with zstd. Tycho reads gzip only. Unzip it, then open {inside} inside."
        ),
        Kind::ZippedParquet => format!(
            "{name} is a compressed Parquet file. Unzip it, then open the Parquet file inside."
        ),
        Kind::Unsaid => {
            let stem = unsaid_stem(name).unwrap_or(name);
            format!(
                "{name} doesn't say what's inside. Name it {stem}.csv.gz or {stem}.jsonl.gz, then open it."
            )
        }
        Kind::ZippedTwice => {
            format!("{name} is compressed twice. Unzip it once, then open the file inside.")
        }
        Kind::CutShort => cut_short_refusal(name),
        Kind::Damaged => format!("{name} is damaged: nothing in it can be unzipped."),
        Kind::Empty => format!("{name} is empty."),
        Kind::Other => format!(
            "{name} isn't a Parquet, CSV, or JSONL file (no PAR1 marker at its ends, not named .csv, .tsv, .jsonl, or .ndjson). Tycho opens Parquet, CSV (.csv, .tsv), and JSONL (.jsonl, .ndjson) files."
        ),
    })
}

/// What a compressed file's name says is inside it, as a refusal ends.
fn inside_words(name: &str) -> &'static str {
    let name = [".gz", ".zst", ".zstd"]
        .iter()
        .find_map(|ending| without(name, ending))
        .unwrap_or(name);
    if csv_kind(name, "").is_some() {
        "the CSV"
    } else if json_kind(name, "", b"").is_some() {
        "the JSONL file"
    } else if without(name, ".parquet").is_some() {
        "the Parquet file"
    } else {
        "the file"
    }
}

/// `name` without `ending`, in any case; none where it doesn't end so, or
/// is nothing else.
fn without<'a>(name: &'a str, ending: &str) -> Option<&'a str> {
    let at = name.len().checked_sub(ending.len()).filter(|at| *at > 0)?;
    name.get(at..)?
        .eq_ignore_ascii_case(ending)
        .then(|| &name[..at])
}

/// A file's name without its `.gz`: what the file inside is called.
pub fn inner_name(name: &str) -> &str {
    without(name, ".gz").unwrap_or(name)
}

/// The name to put a format's ending on, where `name` doesn't say what a
/// gzip file holds: no ending past its `.gz`, or one any text may have.
/// Another ending (`.tar`, `.sql`) says it's something else.
fn unsaid_stem(name: &str) -> Option<&str> {
    let inner = inner_name(name);
    [".txt", ".log"]
        .iter()
        .find_map(|ending| without(inner, ending))
        .or_else(|| (!inner.contains('.')).then_some(inner))
}

const PARQUET: &[u8] = b"PAR1";
const ENCRYPTED: &[u8] = b"PARE";
/// A zip's first bytes (`.xlsx` is one), and an old workbook's (`.xls`).
const WORKBOOKS: [&[u8]; 2] = [b"PK\x03\x04", &[0xD0, 0xCF, 0x11, 0xE0]];
/// UTF-16's byte-order mark, either order.
const UTF16_MARKS: [&[u8]; 2] = [&[0xFF, 0xFE], &[0xFE, 0xFF]];
/// UTF-32's, read before UTF-16's: its little-endian form starts with it.
const UTF32_MARKS: [&[u8]; 2] = [&[0xFF, 0xFE, 0, 0], &[0, 0, 0xFE, 0xFF]];
/// UTF-8's own byte-order mark, which DuckDB reads past.
const UTF8_MARK: &[u8] = &[0xEF, 0xBB, 0xBF];

/// `zstd`'s first four bytes.
const ZSTD: &[u8] = &[0x28, 0xB5, 0x2F, 0xFD];

/// How many of a file's first bytes [`told`] reads: enough for a `.json`
/// file's first character past white space, which a pretty-printed file
/// may start with.
pub const HEAD_BYTES: usize = 64;

/// What a file is, from its name, its MIME type, its size, its first
/// bytes (`head`: [`HEAD_BYTES`], fewer in a shorter file; the Parquet
/// marker reads 4) and its last 4 (`tail`). The Parquet marker decides
/// first, whatever the name; a UTF-8 file's own byte-order mark (EF BB BF)
/// is read past: a CSV's by DuckDB, a JSON Lines file's by its load, whose
/// first chunk starts after it (`crate::jsonl::first_chunk_start`). A CSV's
/// or a JSON Lines file's name is read without its `.gz`: gzip is told by
/// the bytes ([`told`]), and a browser that unzips a download may leave the
/// name as it was.
pub fn kind_of(name: &str, mime: &str, size: u64, head: &[u8], tail: &[u8]) -> Kind {
    if size == 0 {
        return Kind::Empty;
    }
    // Too short to hold a Parquet header and footer (12 bytes): not Parquet.
    if size >= 12 {
        match (head.get(..4), tail) {
            (Some(PARQUET), PARQUET) => return Kind::Parquet,
            (Some(ENCRYPTED), ENCRYPTED) => return Kind::EncryptedParquet,
            _ => {}
        }
    }
    let lower = name.to_ascii_lowercase();
    if [".xlsx", ".xls"].iter().any(|ext| lower.ends_with(ext)) {
        return Kind::Spreadsheet;
    }
    match csv_kind(name, mime) {
        Some(Kind::Csv) if WORKBOOKS.iter().any(|magic| head.starts_with(magic)) => {
            Kind::Spreadsheet
        }
        Some(Kind::Csv) if UTF32_MARKS.iter().any(|mark| head.starts_with(mark)) => Kind::Utf32Csv,
        Some(Kind::Csv) if UTF16_MARKS.iter().any(|mark| head.starts_with(mark)) => Kind::Utf16Csv,
        Some(kind) => kind,
        None => json_kind(name, mime, head).unwrap_or(Kind::Other),
    }
}

/// What a gzip file holds, by its name, its MIME type, and its first bytes
/// inside (`head`: [`HEAD_BYTES`], fewer where fewer are in it). A Parquet
/// file is told by its name, or by its marker alone, its last bytes being
/// out of reach: a control byte must follow it, as one does in Parquet and
/// not in a CSV whose first column is named `PAR1`.
fn kind_inside(name: &str, mime: &str, head: &[u8]) -> Kind {
    let inner = inner_name(name);
    if head.is_empty() {
        return Kind::Empty;
    }
    if is_zstd(inner, head) {
        return Kind::Zstd;
    }
    if head.starts_with(&gzip::MAGIC) {
        return Kind::ZippedTwice;
    }
    let marked = [PARQUET, ENCRYPTED]
        .iter()
        .any(|mark| head.starts_with(mark))
        && head
            .get(4)
            .is_some_and(|byte| byte.is_ascii_control() && !byte.is_ascii_whitespace());
    if marked || without(inner, ".parquet").is_some() {
        return Kind::ZippedParquet;
    }
    match kind_of(inner, mime, head.len() as u64, head, &[]) {
        Kind::Other if unsaid_stem(name).is_some() => Kind::Unsaid,
        kind => kind,
    }
}

fn is_zstd(name: &str, head: &[u8]) -> bool {
    head.starts_with(ZSTD)
        || [".zst", ".zstd"]
            .iter()
            .any(|ending| without(name, ending).is_some())
}

/// JSON Lines by name or MIME type, or a `.json` file
/// by its first character: `[` is one array, anything else is read as
/// JSON Lines, whose reader refuses a first line that isn't one whole
/// object. A `.txt` or a file with no extension isn't guessed.
fn json_kind(name: &str, mime: &str, head: &[u8]) -> Option<Kind> {
    let name = inner_name(name).to_ascii_lowercase();
    let lines = [".jsonl", ".ndjson"].iter().any(|ext| name.ends_with(ext))
        || [
            "application/x-ndjson",
            "application/jsonl",
            "application/x-jsonlines",
        ]
        .contains(&mime);
    if !lines && !name.ends_with(".json") {
        return None;
    }
    if UTF32_MARKS.iter().any(|mark| head.starts_with(mark)) {
        return Some(Kind::Utf32JsonLines);
    }
    if UTF16_MARKS.iter().any(|mark| head.starts_with(mark)) {
        return Some(Kind::Utf16JsonLines);
    }
    if !lines && first_character(head) == Some(b'[') {
        return Some(Kind::JsonArray);
    }
    Some(Kind::JsonLines)
}

/// The first character of a file whose first bytes are `head`, past
/// UTF-8's byte-order mark and white space: `[` is one JSON array, `{` an
/// object.
pub fn first_character(head: &[u8]) -> Option<u8> {
    head.strip_prefix(UTF8_MARK)
        .unwrap_or(head)
        .iter()
        .copied()
        .find(|byte| !matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
}

/// How much of a gzip file is read for its first [`HEAD_BYTES`] inside:
/// its header can hold a name, a comment, and 64 KiB of anything before
/// them, and members with nothing in them can come first.
pub const INSIDE_MOST: u64 = 1 << 20;
/// How much of it is read at a time past the first [`HEAD_BYTES`].
const INSIDE_READ: u64 = 1 << 16;

/// What a file of `size` bytes is, by [`kind_of`] over its first
/// [`HEAD_BYTES`] and its last 4, which `read` reads; one that starts as
/// gzip does, by what's inside it. Takes well under a millisecond on any
/// size, and needs no engine, so a wrong file is answered at once, even
/// while DuckDB loads.
pub async fn told(
    name: &str,
    mime: &str,
    size: u64,
    read: impl AsyncFn(u64, u64) -> Result<Vec<u8>, String>,
) -> Result<Told, String> {
    let head = read(0, size.min(HEAD_BYTES as u64)).await?;
    if head.starts_with(&gzip::MAGIC) {
        let kind = match first_inside(size, head, read).await? {
            (head, None | Some(Ended::Whole)) => kind_inside(name, mime, &head),
            // Damage past the first bytes is the load's to say.
            (head, Some(_)) if !head.is_empty() => kind_inside(name, mime, &head),
            (_, Some(Ended::Stopped(Damage::CutShort))) => Kind::CutShort,
            (_, Some(_)) => Kind::Damaged,
        };
        return Ok(Told { kind, gzip: true });
    }
    let tail = read(size.saturating_sub(4), size).await?;
    let kind = match kind_of(inner_name(name), mime, size, &head, &tail) {
        kind @ (Kind::Parquet | Kind::EncryptedParquet | Kind::Empty) => kind,
        _ if is_zstd(name, &head) => Kind::Zstd,
        kind => kind,
    };
    Ok(Told { kind, gzip: false })
}

/// The first [`HEAD_BYTES`] inside a gzip file of `size` bytes, `head` its
/// own first; how it ended, where it had no more.
async fn first_inside(
    size: u64,
    head: Vec<u8>,
    read: impl AsyncFn(u64, u64) -> Result<Vec<u8>, String>,
) -> Result<(Vec<u8>, Option<Ended>), String> {
    let mut inflater = Inflater::new();
    let mut inside = Vec::with_capacity(HEAD_BYTES);
    let mut end = head.len() as u64;
    let mut piece = head;
    loop {
        let mut used = 0;
        loop {
            let step = inflater.step(&piece[used..]);
            if step.used == 0 && step.bytes.is_empty() {
                break;
            }
            used += step.used;
            let wanted = HEAD_BYTES - inside.len();
            inside.extend(step.bytes.iter().take(wanted));
            if inside.len() == HEAD_BYTES {
                return Ok((inside, None));
            }
        }
        if inflater.damage().is_some() || end >= size {
            return Ok((inside, Some(inflater.ended())));
        }
        if end >= INSIDE_MOST {
            return Err(format!(
                "its first 1 MiB unzips to fewer than {HEAD_BYTES} bytes."
            ));
        }
        let next = (end + INSIDE_READ).min(size).min(INSIDE_MOST);
        piece = read(end, next).await?;
        end = next;
    }
}

/// [`told`] of a file from the visitor's device.
#[cfg(target_family = "wasm")]
pub async fn sniff(file: &web_sys::File) -> Result<Told, String> {
    told(
        &file.name(),
        &file.type_(),
        file.size() as u64,
        async |start, end| read(file, start as f64, end as f64).await,
    )
    .await
}

#[cfg(target_family = "wasm")]
pub(crate) async fn read(file: &web_sys::File, start: f64, end: f64) -> Result<Vec<u8>, String> {
    let error = |error: JsValue| {
        error
            .dyn_ref::<js_sys::Error>()
            .map(|error| String::from(error.message()))
            .or_else(|| error.as_string())
            .unwrap_or_else(|| "the browser couldn't read it".into())
    };
    let slice = file.slice_with_f64_and_f64(start, end).map_err(error)?;
    let buffer = JsFuture::from(slice.array_buffer()).await.map_err(error)?;
    Ok(Uint8Array::new(&buffer).to_vec())
}

/// Why the sample's download failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unfetched {
    /// The request or its body threw a `TypeError`: the browser's words for
    /// a network that isn't there (no answer, the connection cut), which
    /// say nothing a visitor can use ("Failed to fetch", "NetworkError when
    /// attempting to fetch resource.", "Load failed").
    Network,
    /// The server answered something other than the file.
    Answered(u16),
    /// Anything else, in the browser's words.
    Other(String),
}

/// The sample with no network: in place of the browser's words
/// (`docs/DECISIONS.md`, "Scope", 2026-12-16, "Offline…").
pub const SAMPLE_NEEDS_NETWORK: &str =
    "Couldn't download the sample. It needs the network; a file from your device doesn't.";

impl Unfetched {
    pub fn is_network(&self) -> bool {
        matches!(self, Self::Network)
    }

    /// Its words: the whole line for [`Unfetched::Network`], else what
    /// follows "Couldn't open the sample: ".
    pub fn words(&self) -> String {
        match self {
            Self::Network => SAMPLE_NEEDS_NETWORK.into(),
            Self::Answered(status) => format!("the server answered {status}"),
            Self::Other(words) => words.clone(),
        }
    }
}

/// Downloads `url` whole and hands it back as a `File` named `name`, held in
/// memory, so it opens as a file from this device does: the sample is read
/// from memory, never by range over the network (`docs/DECISIONS.md`,
/// "Sample data", 2026-11-17).
#[cfg(target_family = "wasm")]
pub(crate) async fn download(url: &str, name: &str) -> Result<web_sys::File, Unfetched> {
    // A `TypeError` from the fetch or its body is the network's; anything
    // else is said in the browser's words.
    let error = |error: JsValue| {
        if error.is_instance_of::<js_sys::TypeError>() {
            return Unfetched::Network;
        }
        Unfetched::Other(
            error
                .dyn_ref::<js_sys::Error>()
                .map(|error| String::from(error.message()))
                .or_else(|| error.as_string())
                .unwrap_or_else(|| "the download failed".into()),
        )
    };
    let window = web_sys::window().ok_or_else(|| Unfetched::Other("no window".into()))?;
    let response: web_sys::Response = JsFuture::from(window.fetch_with_str(url))
        .await
        .map_err(error)?
        .dyn_into()
        .map_err(error)?;
    if !response.ok() {
        return Err(Unfetched::Answered(response.status()));
    }
    let blob = JsFuture::from(response.blob().map_err(error)?)
        .await
        .map_err(error)?;
    web_sys::File::new_with_blob_sequence(&js_sys::Array::of1(&blob), name).map_err(error)
}

/// A CSV by name or MIME type.
fn csv_kind(name: &str, mime: &str) -> Option<Kind> {
    let name = inner_name(name).to_ascii_lowercase();
    let csv = [".csv", ".tsv"].iter().any(|ext| name.ends_with(ext))
        || mime == "text/csv"
        || mime == "text/tab-separated-values";
    csv.then_some(Kind::Csv)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gzip::testing::{member, with_header};

    const UTF8_MARK: &[u8] = &[0xEF, 0xBB, 0xBF, b'i'];

    #[test]
    fn the_sample_with_no_network_says_what_needs_it() {
        assert_eq!(
            Unfetched::Network.words(),
            "Couldn't download the sample. It needs the network; a file from your device doesn't."
        );
        assert!(Unfetched::Network.is_network());
        assert_eq!(Unfetched::Answered(404).words(), "the server answered 404");
        assert!(!Unfetched::Other("x".into()).is_network());
    }

    #[test]
    fn a_files_ends_and_its_name_say_what_it_is() {
        let csv = |head: &[u8]| kind_of("contacts.csv", "text/csv", 4096, head, b"x\r\n\n");
        assert_eq!(csv(b"id,n"), Kind::Csv);
        // UTF-16's mark, either order, is told before the engine is asked.
        assert_eq!(csv(&[0xFF, 0xFE, b'i', 0]), Kind::Utf16Csv);
        assert_eq!(csv(&[0xFE, 0xFF, 0, b'i']), Kind::Utf16Csv);
        // UTF-32's mark, whose little-endian form starts as UTF-16's does.
        assert_eq!(csv(&[0xFF, 0xFE, 0, 0]), Kind::Utf32Csv);
        assert_eq!(csv(&[0, 0, 0xFE, 0xFF]), Kind::Utf32Csv);
        assert_eq!(
            utf32_refusal("contacts.csv"),
            "contacts.csv isn't UTF-8 text. It reads as UTF-32. Save it as a UTF-8 CSV from your spreadsheet app, then drop that file here."
        );
        // A UTF-8 file's own mark is read.
        assert_eq!(csv(UTF8_MARK), Kind::Csv);
        // A file of two bytes, the mark alone.
        assert_eq!(
            kind_of("a.csv", "", 2, &[0xFF, 0xFE], &[0xFF, 0xFE]),
            Kind::Utf16Csv
        );
        // A spreadsheet's file by its name, whatever its bytes, and by its
        // first bytes where it's named as a CSV.
        assert_eq!(
            kind_of("budget_2026.xlsx", "", 4096, b"PK\x03\x04", b"\0\0\0\0"),
            Kind::Spreadsheet
        );
        assert_eq!(
            kind_of("Budget.XLS", "", 4096, b"abcd", b"abcd"),
            Kind::Spreadsheet
        );
        assert_eq!(csv(b"PK\x03\x04"), Kind::Spreadsheet);
        assert_eq!(csv(&[0xD0, 0xCF, 0x11, 0xE0]), Kind::Spreadsheet);
        // Any other zip is a file Tycho doesn't open, as before.
        assert_eq!(
            kind_of(
                "photos.zip",
                "application/zip",
                4096,
                b"PK\x03\x04",
                b"abcd"
            ),
            Kind::Other
        );
        // UTF-16 in a file not named as a CSV is no CSV.
        assert_eq!(
            kind_of(
                "notes.txt",
                "text/plain",
                4096,
                &[0xFF, 0xFE, 0, 0],
                b"abcd"
            ),
            Kind::Other
        );
        // The Parquet marker decides first, whatever the name.
        assert_eq!(
            kind_of("data.csv", "text/csv", 4096, b"PAR1", b"PAR1"),
            Kind::Parquet
        );
        assert_eq!(
            kind_of("data.xlsx", "", 4096, b"PARE", b"PARE"),
            Kind::EncryptedParquet
        );
        // Too short for a Parquet file's two markers.
        assert_eq!(kind_of("a.csv", "", 8, b"PAR1", b"PAR1"), Kind::Csv);
        assert_eq!(kind_of("a.csv", "", 0, b"", b""), Kind::Empty);
    }

    #[test]
    fn a_json_lines_file_by_its_name_its_type_and_a_json_files_first_character() {
        let tail = b"}\n\n\n";
        let at = |name: &str, mime: &str, head: &[u8]| kind_of(name, mime, 4096, head, tail);
        // The name decides, whatever the first bytes: a browser gives
        // `.jsonl` no type.
        assert_eq!(at("evals.jsonl", "", b"{\"id\":1}"), Kind::JsonLines);
        assert_eq!(at("Evals.NDJSON", "", b"{\"id\":1}"), Kind::JsonLines);
        assert_eq!(at("evals.jsonl", "", b"[1, 2]\n"), Kind::JsonLines);
        // The three MIME types, under any name.
        for mime in [
            "application/x-ndjson",
            "application/jsonl",
            "application/x-jsonlines",
        ] {
            assert_eq!(
                at("download", mime, b"{\"a\":1}"),
                Kind::JsonLines,
                "{mime}"
            );
        }
        // A `.json` file by its first character past a mark and white space.
        assert_eq!(
            at("rows.json", "application/json", b"{\"a\":1}\n{\"a\":2}"),
            Kind::JsonLines
        );
        assert_eq!(
            at("rows.json", "", b"\xEF\xBB\xBF  \r\n\t{\n  \"a\": 1"),
            Kind::JsonLines
        );
        assert_eq!(
            at("export.json", "application/json", b"[{\"a\":1}]"),
            Kind::JsonArray
        );
        assert_eq!(
            at("export.json", "", b"\xEF\xBB\xBF\n\n    [\n"),
            Kind::JsonArray
        );
        // Read as JSON Lines when nothing but white space fits in the bytes
        // read: the reader says what it is.
        assert_eq!(at("blank.json", "", &[b' '; HEAD_BYTES]), Kind::JsonLines);
        // UTF-16's and UTF-32's marks under any of the names.
        for name in ["a.jsonl", "a.ndjson", "a.json"] {
            assert_eq!(at(name, "", &[0xFF, 0xFE, b'{', 0]), Kind::Utf16JsonLines);
            assert_eq!(at(name, "", &[0xFE, 0xFF, 0, b'{']), Kind::Utf16JsonLines);
            assert_eq!(
                at(name, "", &[0xFF, 0xFE, 0, 0, b'{', 0, 0, 0]),
                Kind::Utf32JsonLines
            );
            assert_eq!(
                at(name, "", &[0, 0, 0xFE, 0xFF, 0, 0, 0, b'{']),
                Kind::Utf32JsonLines
            );
        }
        // Not guessed: a `.txt`, no extension, `text/plain`, and JSON's own
        // type on a name that isn't `.json`.
        assert_eq!(at("rows.txt", "text/plain", b"{\"a\":1}"), Kind::Other);
        assert_eq!(at("rows", "", b"{\"a\":1}"), Kind::Other);
        assert_eq!(at("rows", "application/json", b"{\"a\":1}"), Kind::Other);
        // The Parquet marker still decides first, read from the first 4 of
        // the 64 bytes.
        let mut parquet = b"PAR1".to_vec();
        parquet.extend([0; 60]);
        assert_eq!(
            kind_of("a.jsonl", "", 4096, &parquet, b"PAR1"),
            Kind::Parquet
        );
        // A CSV's name still decides for a CSV, its 64 bytes read as its 4.
        let mut csv = vec![0xFF, 0xFE];
        csv.extend(b"i\0d\0");
        assert_eq!(kind_of("a.csv", "", 4096, &csv, tail), Kind::Utf16Csv);
    }

    #[test]
    fn a_refusal_says_what_to_do() {
        assert_eq!(
            not_utf8_refusal("contacts.csv", true),
            "contacts.csv isn't UTF-8 text. It reads as UTF-16. Save it as a UTF-8 CSV from your spreadsheet app, then drop that file here."
        );
        assert_eq!(
            not_utf8_refusal("contacts.csv", false),
            "contacts.csv isn't UTF-8 text. Save it as a UTF-8 CSV from your spreadsheet app, then drop that file here."
        );
        assert_eq!(
            spreadsheet_refusal("budget_2026.xlsx"),
            "budget_2026.xlsx isn't a CSV, JSONL, or Parquet file. Save it as a UTF-8 CSV from your spreadsheet app, then drop that file here."
        );
        // JSONL 3 on the design canvas.
        assert_eq!(
            json_array_refusal("export.json"),
            "export.json is one JSON array. Tycho reads JSONL: one object on each line. Save it that way, then drop that file here."
        );
        assert_eq!(
            compressed_refusal("rows.jsonl.gz", "the JSONL file"),
            "rows.jsonl.gz is compressed. Unzip it, then open the JSONL file inside."
        );
        assert_eq!(
            compressed_refusal("rows.csv.gz", "the CSV"),
            "rows.csv.gz is compressed. Unzip it, then open the CSV inside."
        );
        assert_eq!(
            json_lines_not_utf8_refusal("evals.jsonl", Some("UTF-16")),
            "evals.jsonl isn't UTF-8 text. It reads as UTF-16. Save it as UTF-8, then drop that file here."
        );
        assert_eq!(
            json_lines_not_utf8_refusal("evals.jsonl", None),
            "evals.jsonl isn't UTF-8 text. Save it as UTF-8, then drop that file here."
        );
    }

    /// `file` told as the page's sniff tells it, and the ranges read.
    fn told_reading(
        name: &str,
        mime: &str,
        file: &[u8],
    ) -> (Result<Told, String>, Vec<(u64, u64)>) {
        let reads = std::cell::RefCell::new(Vec::new());
        let told =
            futures::executor::block_on(told(name, mime, file.len() as u64, async |start, end| {
                reads.borrow_mut().push((start, end));
                Ok(file[start as usize..end as usize].to_vec())
            }));
        (told, reads.into_inner())
    }

    fn told_of(name: &str, file: &[u8]) -> Told {
        told_reading(name, "", file).0.unwrap()
    }

    fn zipped(kind: Kind) -> Told {
        Told { kind, gzip: true }
    }

    fn plain(kind: Kind) -> Told {
        Told { kind, gzip: false }
    }

    #[test]
    fn gzip_is_told_by_its_bytes_and_its_inside_by_the_name_without_gz() {
        let line =
            b"{\"id\":1,\"text\":\"a line of more than sixty-four bytes, so not all is read\"}\n";
        let gz = member(line);
        // The name says so or not.
        for name in [
            "evals.jsonl.gz",
            "Evals.NDJSON.GZ",
            "evals.jsonl",
            "rows.json.gz",
        ] {
            assert_eq!(told_of(name, &gz), zipped(Kind::JsonLines), "{name}");
        }
        for name in ["rows.csv.gz", "rows.TSV.gz", "rows.csv"] {
            assert_eq!(told_of(name, &gz), zipped(Kind::Csv), "{name}");
        }
        // A type with no name to go by.
        assert_eq!(
            told_reading("download", "application/x-ndjson", &gz).0,
            Ok(zipped(Kind::JsonLines))
        );
        // Unzipped by a browser that left the name: not gzip.
        assert_eq!(told_of("evals.jsonl.gz", line), plain(Kind::JsonLines));
        assert_eq!(told_of("rows.csv.gz", b"a,b\n1,2\n"), plain(Kind::Csv));
        assert_eq!(
            told_of("rows.json.gz", b"[{\"a\":1}]"),
            plain(Kind::JsonArray)
        );
        assert_eq!(
            told_of("rows.parquet.gz", b"PAR1\x15\0\0\0\0\0\0\0PAR1"),
            plain(Kind::Parquet)
        );
        // Told from the first 64 bytes alone where they hold enough: a file
        // that isn't gzip reads its last 4 too.
        assert_eq!(
            told_reading("a.csv", "", &[b'a'; 100]).1,
            [(0, 64), (96, 100)]
        );
        let long = member(&crate::gzip::testing::lines(400));
        assert_eq!(told_reading("a.jsonl.gz", "", &long).1.len(), 2);
    }

    #[test]
    fn a_zipped_files_inside_is_told_as_any_file_is() {
        let told = |name: &str, inside: &[u8]| {
            let told = told_of(name, &member(inside));
            assert!(told.gzip);
            told.kind
        };
        assert_eq!(told("a.json.gz", b"\xEF\xBB\xBF\n [\n"), Kind::JsonArray);
        assert_eq!(told("a.json.gz", b" {\"a\":1}\n"), Kind::JsonLines);
        for (mark, csv, lines) in [
            (
                &[0xFF, 0xFE, b'i', 0][..],
                Kind::Utf16Csv,
                Kind::Utf16JsonLines,
            ),
            (&[0xFE, 0xFF, 0, b'i'], Kind::Utf16Csv, Kind::Utf16JsonLines),
            (&[0xFF, 0xFE, 0, 0], Kind::Utf32Csv, Kind::Utf32JsonLines),
            (&[0, 0, 0xFE, 0xFF], Kind::Utf32Csv, Kind::Utf32JsonLines),
        ] {
            assert_eq!(told("a.csv.gz", mark), csv);
            assert_eq!(told("a.jsonl.gz", mark), lines);
        }
        assert_eq!(told("a.csv.gz", b"PK\x03\x04"), Kind::Spreadsheet);
        assert_eq!(told("a.xlsx.gz", b"PK\x03\x04"), Kind::Spreadsheet);
        // Nothing inside, whatever the name.
        for name in ["a.csv.gz", "a.jsonl.gz", "export.gz"] {
            assert_eq!(told(name, b""), Kind::Empty, "{name}");
        }
        // A Parquet file, by its first bytes under any name, or by its name.
        let parquet = b"PAR1\x15\x04\x15";
        for name in ["a.parquet.gz", "a.csv.gz", "export.gz"] {
            assert_eq!(told(name, parquet), Kind::ZippedParquet, "{name}");
        }
        assert_eq!(told("a.jsonl.gz", b"PARE\x15\x04\x15"), Kind::ZippedParquet);
        assert_eq!(told("a.parquet.gz", b"PA"), Kind::ZippedParquet);
        // A CSV whose first column is named so isn't one.
        assert_eq!(told("genes.csv.gz", b"PAR1,PAR2\n1,2\n"), Kind::Csv);
        // Gzip or zstd inside gzip.
        assert_eq!(told("a.jsonl.gz", &member(b"{}\n")), Kind::ZippedTwice);
        assert_eq!(told("a.jsonl.gz", b"\x28\xB5\x2F\xFD\x24"), Kind::Zstd);
        // Not guessed: no ending past `.gz`, or one any text may have.
        for name in ["export.gz", "export", "evals.log.gz", "evals.txt.gz"] {
            assert_eq!(told(name, b"{\"a\":1}\n"), Kind::Unsaid, "{name}");
        }
        // An ending that says it's something else.
        for name in ["photos.tar.gz", "photos.tgz", "dump.sql.gz"] {
            assert_eq!(told(name, b"abcd"), Kind::Other, "{name}");
        }
    }

    #[test]
    fn a_zstd_file_by_its_first_bytes_or_its_name() {
        let zstd = b"\x28\xB5\x2F\xFD\x24\0";
        for name in ["a.jsonl.zst", "a.csv", "a.zstd", "a"] {
            assert_eq!(told_of(name, zstd), plain(Kind::Zstd), "{name}");
        }
        assert_eq!(told_of("a.csv.ZST", b"a,b\n"), plain(Kind::Zstd));
        assert_eq!(told_of("zst", b"abcd"), plain(Kind::Other));
        // The Parquet marker decides first, and an empty file is one.
        assert_eq!(
            told_of("a.zst", b"PAR1\x15\0\0\0\0\0\0\0PAR1"),
            plain(Kind::Parquet)
        );
        assert_eq!(told_of("a.zst", b""), plain(Kind::Empty));
    }

    /// A header longer than the 64 bytes read first, and members with
    /// nothing in them, are read past, up to a bound.
    #[test]
    fn a_zipped_files_first_bytes_are_read_on_for() {
        let line = b"{\"id\":1}\n";
        let header = |flags: u8, fields: &[u8]| {
            [&[0x1F, 0x8B, 8, flags, 0, 0, 0, 0, 0, 3][..], fields].concat()
        };
        let extra = [&[0xFF, 0xFF][..], &[1; 0xFFFF]].concat();
        let comment = |length: usize| [vec![b'c'; length], vec![0]].concat();
        for file in [
            with_header(&header(1 << 3, &comment(300)), line),
            with_header(&header(1 << 2, &extra), line),
            with_header(&header(1 << 4, &comment(900_000)), line),
            [member(b"").repeat(1_000), member(line)].concat(),
        ] {
            assert_eq!(told_of("a.jsonl.gz", &file), zipped(Kind::JsonLines));
        }
        // Past the bound, whatever comes after, and no byte past it read.
        for file in [
            with_header(&header(1 << 4, &comment(1 << 20)), line),
            [member(b"").repeat(60_000), member(line)].concat(),
        ] {
            assert!(file.len() as u64 > INSIDE_MOST);
            let (told, reads) = told_reading("a.jsonl.gz", "", &file);
            assert_eq!(
                told.unwrap_err(),
                "its first 1 MiB unzips to fewer than 64 bytes."
            );
            assert_eq!(reads.last().unwrap().1, INSIDE_MOST);
        }
    }

    /// Damage before the first byte inside is said here; past one, the file
    /// is told by what there is.
    #[test]
    fn a_damaged_zipped_file_is_told_by_what_it_gave() {
        let gz = member(b"{\"id\":1}\n");
        let kind = |file: &[u8]| told_of("a.jsonl.gz", file).kind;
        for length in 2..11 {
            assert_eq!(kind(&gz[..length]), Kind::CutShort, "cut at {length}");
        }
        assert_eq!(kind(&gz[..gz.len() - 4]), Kind::JsonLines);
        // A method gzip hasn't, a block deflate hasn't, and an empty
        // member with a wrong checksum or other bytes after it.
        assert_eq!(kind(b"\x1f\x8b\x07"), Kind::Damaged);
        let mut broken = gz.clone();
        broken[10] = 0xFF;
        assert_eq!(kind(&broken), Kind::Damaged);
        let mut wrong = member(b"");
        *wrong.last_mut().unwrap() = 9;
        assert_eq!(kind(&wrong), Kind::Damaged);
        assert_eq!(kind(&[&member(b"")[..], b"junk"].concat()), Kind::Damaged);
        // Its bytes, then other bytes.
        assert_eq!(kind(&[&gz[..], b"junk"].concat()), Kind::JsonLines);
    }

    /// Every kind, in its words or opened. The compressed ones are Gzip 9
    /// to 11 on the design canvas.
    #[test]
    fn every_kind_opens_or_says_why_not() {
        let said = |name: &str, told: Told| refusal(name, told).unwrap_or_else(|| "opens".into());
        for kind in [Kind::Parquet, Kind::Csv, Kind::JsonLines] {
            assert_eq!(said("a", plain(kind)), "opens");
        }
        for (name, told, words) in [
            (
                "rows.csv.gz",
                zipped(Kind::Csv),
                "rows.csv.gz is compressed. Unzip it, then open the CSV inside.",
            ),
            (
                "rows.jsonl",
                zipped(Kind::JsonLines),
                "rows.jsonl is compressed. Unzip it, then open the JSONL file inside.",
            ),
            (
                "eval-run-0412.jsonl.zst",
                plain(Kind::Zstd),
                "eval-run-0412.jsonl.zst is compressed with zstd. Tycho reads gzip only. Unzip it, then open the JSONL file inside.",
            ),
            (
                "rows.csv.zstd",
                plain(Kind::Zstd),
                "rows.csv.zstd is compressed with zstd. Tycho reads gzip only. Unzip it, then open the CSV inside.",
            ),
            (
                "events.parquet.zst",
                plain(Kind::Zstd),
                "events.parquet.zst is compressed with zstd. Tycho reads gzip only. Unzip it, then open the Parquet file inside.",
            ),
            (
                "export.zst",
                plain(Kind::Zstd),
                "export.zst is compressed with zstd. Tycho reads gzip only. Unzip it, then open the file inside.",
            ),
            (
                "events.parquet.gz",
                zipped(Kind::ZippedParquet),
                "events.parquet.gz is a compressed Parquet file. Unzip it, then open the Parquet file inside.",
            ),
            (
                "export.gz",
                zipped(Kind::Unsaid),
                "export.gz doesn't say what's inside. Name it export.csv.gz or export.jsonl.gz, then open it.",
            ),
            (
                "evals.log.gz",
                zipped(Kind::Unsaid),
                "evals.log.gz doesn't say what's inside. Name it evals.csv.gz or evals.jsonl.gz, then open it.",
            ),
            (
                "evals.jsonl.gz",
                zipped(Kind::ZippedTwice),
                "evals.jsonl.gz is compressed twice. Unzip it once, then open the file inside.",
            ),
            (
                "evals.jsonl.gz",
                zipped(Kind::CutShort),
                "evals.jsonl.gz ends early, before its first row. It may not have been downloaded whole.",
            ),
            (
                "evals.jsonl.gz",
                zipped(Kind::Damaged),
                "evals.jsonl.gz is damaged: nothing in it can be unzipped.",
            ),
            (
                "evals.jsonl.gz",
                zipped(Kind::Empty),
                "evals.jsonl.gz is empty.",
            ),
            (
                "a.parquet",
                plain(Kind::EncryptedParquet),
                "a.parquet is an encrypted Parquet file. Tycho can't read those.",
            ),
            (
                "notes.txt",
                plain(Kind::Other),
                "notes.txt isn't a Parquet, CSV, or JSONL file (no PAR1 marker at its ends, not named .csv, .tsv, .jsonl, or .ndjson). Tycho opens Parquet, CSV (.csv, .tsv), and JSONL (.jsonl, .ndjson) files.",
            ),
        ] {
            assert_eq!(said(name, told), words);
        }
        // Those with a function of their own, zipped or not.
        for gzip in [false, true] {
            for (kind, words) in [
                (Kind::Utf16Csv, not_utf8_refusal("a", true)),
                (Kind::Utf32Csv, utf32_refusal("a")),
                (
                    Kind::Utf16JsonLines,
                    json_lines_not_utf8_refusal("a", Some("UTF-16")),
                ),
                (
                    Kind::Utf32JsonLines,
                    json_lines_not_utf8_refusal("a", Some("UTF-32")),
                ),
                (Kind::JsonArray, json_array_refusal("a")),
                (Kind::Spreadsheet, spreadsheet_refusal("a")),
            ] {
                assert_eq!(said("a", Told { kind, gzip }), words);
            }
        }
    }
}
