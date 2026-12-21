//! Files from the visitor's device, and the sample's download. The page
//! takes a drop or the file dialog's choice (`web/src/frame/core.ts`: GPUI
//! can't deliver a browser drop, `.claude/rules/gpui-web.md`) and hands the
//! `File`, a handle to the bytes on disk, to `crate::frame`; DuckDB then
//! reads it by range (`registerFile`). [`sniff`] reads the first 64 bytes
//! and the last 4, and [`kind_of`] says what they and the name make it; a
//! CSV's chunks are cut by `crate::csv`, which reads it through [`read`]. What touches a `File`
//! is the web build's; the kinds, the tells, and the refusals' words are
//! natively tested.

#[cfg(target_family = "wasm")]
use js_sys::Uint8Array;
#[cfg(target_family = "wasm")]
use wasm_bindgen::JsCast as _;
#[cfg(target_family = "wasm")]
use wasm_bindgen::prelude::*;
#[cfg(target_family = "wasm")]
use wasm_bindgen_futures::JsFuture;

/// What a file's first and last bytes, and its name, say it is.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Parquet,
    /// `PARE` at both ends: the columns and footer are encrypted, and DuckDB
    /// needs the key.
    EncryptedParquet,
    /// Named or typed as CSV (or TSV). The name decides: CSV has no magic
    /// bytes, and DuckDB's sniffer says whether it reads as one.
    Csv,
    /// A gzipped CSV. Chunks are cut at record boundaries in the raw bytes,
    /// which a compressed file doesn't have.
    CompressedCsv,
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
    /// A gzipped JSON Lines or JSON file, refused as a compressed CSV is.
    CompressedJsonLines,
    /// Named as JSON Lines or JSON, and its first bytes are UTF-16's
    /// byte-order mark, either order.
    Utf16JsonLines,
    /// The same with UTF-32's mark.
    Utf32JsonLines,
    /// Zero bytes.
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
    format!("{name} isn't a CSV, JSON Lines, or Parquet file. {SAVE_AS_UTF8}")
}

/// What a JSON Lines file is, in a sentence that explains or refuses.
pub const JSON_LINES_ARE: &str = "Tycho reads JSON Lines: one object on each line.";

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

/// How many of a file's first bytes [`sniff`] reads: enough for a `.json`
/// file's first character past white space, which a pretty-printed file
/// may start with.
pub const HEAD_BYTES: usize = 64;

/// What a file is, from its name, its MIME type, its size, its first
/// bytes (`head`: [`HEAD_BYTES`], fewer in a shorter file; the Parquet
/// marker reads 4) and its last 4 (`tail`). The Parquet marker decides
/// first, whatever the name; a UTF-8 file's own byte-order mark (EF BB BF)
/// is read past: a CSV's by DuckDB, a JSON Lines file's by its load, whose
/// first chunk starts after it (`crate::jsonl::first_chunk_start`).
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

/// JSON Lines by name or MIME type, compressed or not, or a `.json` file
/// by its first character: `[` is one array, anything else is read as
/// JSON Lines, whose reader refuses a first line that isn't one whole
/// object. A `.txt` or a file with no extension isn't guessed.
fn json_kind(name: &str, mime: &str, head: &[u8]) -> Option<Kind> {
    let name = name.to_ascii_lowercase();
    if [".jsonl.gz", ".ndjson.gz", ".json.gz"]
        .iter()
        .any(|ext| name.ends_with(ext))
    {
        return Some(Kind::CompressedJsonLines);
    }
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

/// Reads the first [`HEAD_BYTES`] and the last 4 of `file` ([`kind_of`]):
/// a Parquet file starts and ends with `PAR1`, a `.json` file is told by
/// its first character. Takes well under a millisecond on any size,
/// and needs no engine, so a wrong file is answered at once, even while
/// DuckDB loads.
#[cfg(target_family = "wasm")]
pub async fn sniff(file: &web_sys::File) -> Result<Kind, String> {
    let size = file.size();
    if size == 0.0 {
        return Ok(Kind::Empty);
    }
    let head = read(file, 0.0, size.min(HEAD_BYTES as f64)).await?;
    let tail = read(file, (size - 4.0).max(0.0), size).await?;
    Ok(kind_of(
        &file.name(),
        &file.type_(),
        size as u64,
        &head,
        &tail,
    ))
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

/// A CSV by name or MIME type, compressed or not.
pub fn csv_kind(name: &str, mime: &str) -> Option<Kind> {
    let name = name.to_ascii_lowercase();
    if [".csv.gz", ".tsv.gz"].iter().any(|ext| name.ends_with(ext)) {
        return Some(Kind::CompressedCsv);
    }
    let csv = [".csv", ".tsv"].iter().any(|ext| name.ends_with(ext))
        || mime == "text/csv"
        || mime == "text/tab-separated-values";
    csv.then_some(Kind::Csv)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(
            kind_of("rows.csv.gz", "", 4096, &[0x1F, 0x8B, 8, 0], b"abcd"),
            Kind::CompressedCsv
        );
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
        // Compressed, refused as a compressed CSV is.
        for name in ["a.jsonl.gz", "a.ndjson.gz", "a.json.gz"] {
            assert_eq!(
                at(name, "application/x-gzip", &[0x1F, 0x8B, 8, 0]),
                Kind::CompressedJsonLines
            );
        }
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
            "budget_2026.xlsx isn't a CSV, JSON Lines, or Parquet file. Save it as a UTF-8 CSV from your spreadsheet app, then drop that file here."
        );
        // JSONL 3 on the design canvas.
        assert_eq!(
            json_array_refusal("export.json"),
            "export.json is one JSON array. Tycho reads JSON Lines: one object on each line. Save it that way, then drop that file here."
        );
        assert_eq!(
            compressed_refusal("rows.jsonl.gz", "the JSON Lines file"),
            "rows.jsonl.gz is compressed. Unzip it, then open the JSON Lines file inside."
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
}
