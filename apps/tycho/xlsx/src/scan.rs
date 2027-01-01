//! What a sheet's cells don't say, read from its XML in a pass of its own:
//! the rows and columns the workbook hides, the blocks it merges, and the
//! formulas saved with no result (`docs/DECISIONS.md`, "Scope", 2026-12-30,
//! "What a workbook hides or merges is shown as stored, and each is said").
//! `calamine`'s cell reader gives a cell's value and style and none of these,
//! and its formula reader is a pass of 6 to 7 s on a full sheet
//! (`docs/research/tycho-excel.md` at the repo root), so this reads the tags
//! alone, after the rows are handed over: nothing shown waits on it.
//!
//! - **A tag is read from its `<` to its `>`, a quoted value passed over
//!   whole:** text between tags may hold a `>`, never a `<`. Only a tag's own
//!   name counts, whatever prefix a program gives it.
//! - **A formula has no saved result where its cell has an `<f>`, no text
//!   in a `<v>`, and isn't typed as a formula's text** (`t="str"`): an empty
//!   text is a result, which Numbers saves with no `<v>` at all and the
//!   others with an empty one. A writer that saves `0` for a formula it never
//!   computed (some do) can't be told from one that computed 0.
//! - **Nothing here fails a read:** a part it can't find or follow leaves
//!   these facts unsaid ([`scan`] answers none).

use std::io::{Cursor, Read};

use zip::ZipArchive;

/// What the pass found, by the sheet's own rows (from 1) and columns (from 0).
#[derive(Debug, Default, PartialEq)]
pub struct Found {
    /// Hidden rows that hold a value.
    pub hidden_rows: Vec<u32>,
    /// Each run of hidden columns, its first and its last.
    pub hidden_columns: Vec<(u32, u32)>,
    /// Each merged block's first cell, a row and a column.
    pub merged: Vec<(u32, u32)>,
    /// Each formula saved with no result, a row and a column.
    pub uncomputed: Vec<(u32, u32)>,
}

/// A part's tags, in order: each from after its `<` to before its `>`, with
/// whether any text came before it since the last.
struct Tags<R> {
    from: R,
    buffer: Vec<u8>,
    at: usize,
    tag: Vec<u8>,
}

impl<R: Read> Tags<R> {
    fn new(from: R) -> Self {
        Self {
            from,
            buffer: Vec::new(),
            at: 0,
            tag: Vec::new(),
        }
    }

    fn fill(&mut self) -> bool {
        self.buffer.resize(64 << 10, 0);
        self.at = 0;
        loop {
            match self.from.read(&mut self.buffer) {
                Ok(read) => {
                    self.buffer.truncate(read);
                    return read > 0;
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => {
                    self.buffer.clear();
                    return false;
                }
            }
        }
    }

    /// Reads on to the next of `byte`, what was passed kept in `self.tag`
    /// where `keep`. Whether it was met, and whether anything was passed.
    fn until(&mut self, byte: u8, keep: bool) -> (bool, bool) {
        let mut passed = false;
        loop {
            if self.at == self.buffer.len() && !self.fill() {
                return (false, passed);
            }
            let rest = &self.buffer[self.at..];
            let met = rest.iter().position(|b| *b == byte);
            let end = met.unwrap_or(rest.len());
            passed |= end > 0;
            if keep {
                self.tag.extend_from_slice(&rest[..end]);
            }
            self.at += end + usize::from(met.is_some());
            if met.is_some() {
                return (true, passed);
            }
        }
    }

    /// The next tag, and whether text came before it.
    fn next(&mut self) -> Option<(&[u8], bool)> {
        let (met, text) = self.until(b'<', false);
        if !met {
            return None;
        }
        self.tag.clear();
        loop {
            if !self.until(b'>', true).0 {
                return None;
            }
            // A comment, or text kept as it is, ends at its own mark, and a
            // quote left open holds this `>`.
            let ends = if self.tag.starts_with(b"!--") {
                self.tag.len() >= 5 && self.tag.ends_with(b"--")
            } else if self.tag.starts_with(b"![CDATA[") {
                self.tag.ends_with(b"]]")
            } else {
                self.tag.starts_with(b"?") || !quote_open(&self.tag)
            };
            if ends {
                return Some((&self.tag, text));
            }
            self.tag.push(b'>');
        }
    }
}

/// Whether `tag` ends inside a quoted value: one quote holds the other.
fn quote_open(tag: &[u8]) -> bool {
    let mut open = None;
    for byte in tag {
        match (open, byte) {
            (None, b'"' | b'\'') => open = Some(*byte),
            (Some(quote), byte) if quote == *byte => open = None,
            _ => {}
        }
    }
    open.is_some()
}

/// A tag's own name, and whether it opens, closes, or is whole (`<c/>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    Opens,
    Closes,
    Whole,
}

fn named(tag: &[u8]) -> (&[u8], Shape) {
    let (tag, shape) = match (tag.strip_prefix(b"/"), tag.strip_suffix(b"/")) {
        (Some(tag), _) => (tag, Shape::Closes),
        (None, Some(tag)) => (tag, Shape::Whole),
        (None, None) => (tag, Shape::Opens),
    };
    let end = tag
        .iter()
        .position(|b| b.is_ascii_whitespace())
        .unwrap_or(tag.len());
    let name = &tag[..end];
    let local = name.iter().rposition(|b| *b == b':').map_or(0, |at| at + 1);
    (&name[local..], shape)
}

/// The value of `tag`'s attribute `name`, whatever its prefix when `any`, as
/// the file writes it.
fn attribute<'a>(tag: &'a [u8], name: &[u8], any: bool) -> Option<&'a [u8]> {
    let mut rest = tag;
    while let Some(equals) = rest.iter().position(|b| *b == b'=') {
        let key_from = rest[..equals]
            .iter()
            .rposition(|b| b.is_ascii_whitespace())
            .map_or(0, |at| at + 1);
        let key = &rest[key_from..equals];
        let after = &rest[equals + 1..];
        let quote = *after.first()?;
        let end = after[1..].iter().position(|b| *b == quote)?;
        let value = &after[1..=end];
        let own = match key.iter().rposition(|b| *b == b':') {
            Some(colon) if any => &key[colon + 1..],
            _ => key,
        };
        if own == name {
            return Some(value);
        }
        rest = &after[end + 2..];
    }
    None
}

fn number(text: &[u8]) -> Option<u32> {
    std::str::from_utf8(text).ok()?.trim().parse().ok()
}

fn yes(text: Option<&[u8]>) -> bool {
    matches!(text, Some(b"1" | b"true"))
}

/// A cell's reference (`AB12`) as its row, from 1, and its column, from 0;
/// a row alone where `text` has no letters.
pub fn cell(text: &[u8]) -> Option<(u32, u32)> {
    let letters = text.iter().take_while(|b| b.is_ascii_alphabetic()).count();
    let mut column: u32 = 0;
    for letter in &text[..letters] {
        column = column
            .checked_mul(26)?
            .checked_add(u32::from(letter.to_ascii_uppercase() - b'A') + 1)?;
    }
    Some((number(&text[letters..])?, column.checked_sub(1)?))
}

/// Column `column`, from 0, in letters: 0 is A, 26 is AA.
pub fn letters(column: u32) -> String {
    let mut out = Vec::new();
    let mut left = column + 1;
    while left > 0 {
        out.push(b'A' + ((left - 1) % 26) as u8);
        left = (left - 1) / 26;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// A sheet's XML read for what its cells don't say.
fn sheet(xml: impl Read) -> Found {
    let mut found = Found::default();
    let mut tags = Tags::new(xml);
    // The row and the cell being read: a row's number, whether it is hidden,
    // whether it holds a value; a cell's column, its formula, its value.
    let (mut row, mut hidden, mut valued) = (0u32, false, false);
    let (mut column, mut next, mut formula, mut value) = (0u32, 0u32, false, false);
    // The cell's result is a text's, empty or not.
    let mut text_result = false;
    while let Some((tag, text)) = tags.next() {
        let (name, shape) = named(tag);
        match (name, shape) {
            (b"row", Shape::Opens | Shape::Whole) => {
                row = attribute(tag, b"r", false)
                    .and_then(number)
                    .unwrap_or(row + 1);
                hidden = yes(attribute(tag, b"hidden", false));
                (valued, next) = (false, 0);
            }
            (b"row", Shape::Closes) => {
                if hidden && valued {
                    found.hidden_rows.push(row);
                }
            }
            (b"c", Shape::Opens | Shape::Whole) => {
                column = attribute(tag, b"r", false)
                    .and_then(cell)
                    .map_or(next, |(_, column)| column);
                next = column + 1;
                (formula, value) = (false, false);
                text_result = attribute(tag, b"t", false) == Some(b"str");
            }
            (b"f", Shape::Opens | Shape::Whole) => formula = true,
            // An inline text is a value, whatever it holds.
            (b"is", Shape::Opens) => value = true,
            (b"v", Shape::Closes) => value |= text,
            (b"c", Shape::Closes) => {
                valued |= value;
                if formula && !value && !text_result {
                    found.uncomputed.push((row, column));
                }
            }
            (b"col", Shape::Opens | Shape::Whole) => {
                let at = |name: &[u8]| attribute(tag, name, false).and_then(number);
                if let (true, Some(min), Some(max)) = (
                    yes(attribute(tag, b"hidden", false)),
                    at(b"min"),
                    at(b"max"),
                ) && min >= 1
                    && max >= min
                {
                    found.hidden_columns.push((min - 1, max - 1));
                }
            }
            (b"mergeCell", Shape::Opens | Shape::Whole) => {
                let first = attribute(tag, b"ref", false)
                    .and_then(|range| range.split(|b| *b == b':').next())
                    .and_then(cell);
                found.merged.extend(first);
            }
            _ => {}
        }
    }
    found
}

/// `text`, an attribute's value, with what XML wrote otherwise put back.
fn unescaped(text: &[u8]) -> String {
    let text = String::from_utf8_lossy(text);
    let mut out = String::with_capacity(text.len());
    let mut rest = &*text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find(';') else { break };
        let code = &rest[1..end];
        let read = match code {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => code
                .strip_prefix("#x")
                .map(|hex| u32::from_str_radix(hex, 16))
                .or_else(|| code.strip_prefix('#').map(str::parse))
                .and_then(Result::ok)
                .and_then(char::from_u32),
        };
        match read {
            Some(c) => out.push(c),
            None => out.push_str(&rest[..=end]),
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

type Zip<'a> = ZipArchive<Cursor<&'a [u8]>>;

/// The part named `path`, as a zip names it or in another case.
fn part<'z, 'a>(zip: &'z mut Zip<'a>, path: &str) -> Option<impl Read + use<'z, 'a>> {
    let at = zip.index_for_name(path).or_else(|| {
        let wanted = path.replace('\\', "/").to_ascii_lowercase();
        let mut names = zip.file_names().flatten();
        let named = names.find(|name| name.replace('\\', "/").to_ascii_lowercase() == wanted)?;
        let named = named.into_owned();
        zip.index_for_name(&named)
    })?;
    zip.by_index(at).ok()
}

/// A part's relationships: each one's id, type, and target.
fn relationships(zip: &mut Zip<'_>, path: &str) -> Vec<(String, String, String)> {
    let Some(xml) = part(zip, path) else {
        return Vec::new();
    };
    let mut tags = Tags::new(xml);
    let mut all = Vec::new();
    while let Some((tag, _)) = tags.next() {
        if named(tag).0 != b"Relationship" {
            continue;
        }
        let of = |name: &[u8]| attribute(tag, name, false).map(unescaped);
        if let (Some(id), Some(target)) = (of(b"Id"), of(b"Target")) {
            all.push((id, of(b"Type").unwrap_or_default(), target));
        }
    }
    all
}

/// `target` of a part in `folder`, as the zip names it.
fn within(folder: &str, target: &str) -> String {
    match target.strip_prefix('/') {
        Some(whole) => whole.to_owned(),
        None => format!("{folder}{target}"),
    }
}

/// Where the sheet `name` is in the zip `bytes`: the workbook's main part,
/// by the package's relationships, then that part's own.
fn path_of(zip: &mut Zip<'_>, name: &str) -> Option<String> {
    let main = relationships(zip, "_rels/.rels")
        .into_iter()
        .find(|(_, kind, _)| kind.ends_with("/officeDocument"))
        .map_or_else(
            || "xl/workbook.xml".to_owned(),
            |(.., target)| within("", &target),
        );
    let (folder, file) = main
        .rsplit_once('/')
        .map_or(("", &*main), |(folder, file)| {
            (&main[..=folder.len()], file)
        });
    let related = relationships(zip, &format!("{folder}_rels/{file}.rels"));
    let mut tags = Tags::new(part(zip, &main)?);
    let mut id = None;
    while let Some((tag, _)) = tags.next() {
        if named(tag).0 == b"sheet"
            && attribute(tag, b"name", false).map(unescaped).as_deref() == Some(name)
        {
            id = attribute(tag, b"id", true).map(unescaped);
            break;
        }
    }
    let id = id?;
    let (.., target) = related.into_iter().find(|(own, ..)| *own == id)?;
    Some(within(folder, &target))
}

/// The sheet `name` of the workbook `bytes`, read for what its cells don't
/// say; none where its part can't be found.
pub fn scan(bytes: &[u8], name: &str) -> Option<Found> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).ok()?;
    let path = path_of(&mut zip, name)?;
    let xml = part(&mut zip, &path)?;
    Some(sheet(xml))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{END, bytes, sheet_of};

    fn of(rows: &str, after: &str) -> Found {
        scan(&sheet_of(rows, after), "S").unwrap()
    }

    #[test]
    fn a_tag_ends_at_its_own_mark() {
        let xml = r#"<a x="1>2's" y='<"'>t > u</a><!-- <b> -- > --><![CDATA[<c>]]><d/>"#;
        let mut tags = Tags::new(xml.as_bytes());
        let mut all = Vec::new();
        while let Some((tag, text)) = tags.next() {
            all.push((String::from_utf8_lossy(tag).into_owned(), text));
        }
        assert_eq!(
            all,
            [
                (r#"a x="1>2's" y='<"'"#.to_owned(), false),
                ("/a".to_owned(), true),
                ("!-- <b> -- > --".to_owned(), false),
                ("![CDATA[<c>]]".to_owned(), false),
                ("d/".to_owned(), false),
            ]
        );
    }

    /// A tag cut by the end of what is read at once is still one tag.
    #[test]
    fn a_tag_across_two_reads_is_whole() {
        struct Slow<'a>(&'a [u8]);
        impl Read for Slow<'_> {
            fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
                let some = self.0.len().min(3).min(into.len());
                into[..some].copy_from_slice(&self.0[..some]);
                self.0 = &self.0[some..];
                Ok(some)
            }
        }
        let found = sheet(Slow(
            br#"<sheetData><row r="7" hidden="1"><c r="B7"><v>1</v></c></row></sheetData><mergeCells><mergeCell ref="C2:D4"/></mergeCells>"#,
        ));
        assert_eq!(found.hidden_rows, [7]);
        assert_eq!(found.merged, [(2, 2)]);
    }

    /// A read interrupted is asked again; any other failure ends the part.
    #[test]
    fn a_read_interrupted_goes_on_and_one_that_fails_ends() {
        struct Once<'a>(&'a [u8], Option<std::io::ErrorKind>);
        impl Read for Once<'_> {
            fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
                if let Some(kind) = self.1.take() {
                    return Err(kind.into());
                }
                let some = self.0.len().min(into.len());
                into[..some].copy_from_slice(&self.0[..some]);
                self.0 = &self.0[some..];
                Ok(some)
            }
        }
        let xml = br#"<row r="4" hidden="1"><c><v>1</v></c></row>"#;
        let interrupted = sheet(Once(xml, Some(std::io::ErrorKind::Interrupted)));
        assert_eq!(interrupted.hidden_rows, [4]);
        let broken = sheet(Once(xml, Some(std::io::ErrorKind::Other)));
        assert_eq!(broken, Found::default());
    }

    /// A part is found by its name in another case, or with the other slash.
    #[test]
    fn a_part_is_found_whatever_its_names_case() {
        let bytes = crate::testing::zipped(&[("XL\\Worksheets/Sheet1.XML", "<a/>")]);
        let mut zip = ZipArchive::new(Cursor::new(&bytes[..])).unwrap();
        assert!(part(&mut zip, "xl/worksheets/sheet1.xml").is_some());
        assert!(part(&mut zip, "xl/worksheets/sheet2.xml").is_none());
    }

    #[test]
    fn a_name_is_its_own_whatever_its_prefix() {
        assert_eq!(named(b"x:row r=\"1\""), (&b"row"[..], Shape::Opens));
        assert_eq!(named(b"/x:row"), (&b"row"[..], Shape::Closes));
        assert_eq!(named(b"c r=\"A1\"/"), (&b"c"[..], Shape::Whole));
        assert_eq!(named(b"c/"), (&b"c"[..], Shape::Whole));
        let tag = br#"sheet name="A &amp; B" r:id="rId3" id="no""#;
        assert_eq!(attribute(tag, b"name", false), Some(&b"A &amp; B"[..]));
        assert_eq!(attribute(tag, b"id", false), Some(&b"no"[..]));
        assert_eq!(attribute(tag, b"id", true), Some(&b"rId3"[..]));
        assert_eq!(attribute(tag, b"state", false), None);
        assert_eq!(attribute(b"c r = 'A1'", b"r", false), None);
    }

    #[test]
    fn a_reference_is_a_row_and_a_column() {
        assert_eq!(cell(b"A1"), Some((1, 0)));
        assert_eq!(cell(b"Z9"), Some((9, 25)));
        assert_eq!(cell(b"AA10"), Some((10, 26)));
        assert_eq!(cell(b"$F$8"), None);
        assert_eq!(cell(b"XFD1048576"), Some((1_048_576, 16_383)));
        assert_eq!(cell(b"12"), None);
        assert_eq!(cell(b"A"), None);
        for (column, text) in [(0, "A"), (25, "Z"), (26, "AA"), (701, "ZZ"), (702, "AAA")] {
            assert_eq!(letters(column), text);
            assert_eq!(cell(format!("{text}3").as_bytes()), Some((3, column)));
        }
        assert_eq!(letters(16_383), "XFD");
    }

    #[test]
    fn what_xml_wrote_otherwise_is_put_back() {
        assert_eq!(unescaped(b"Q1 &amp; Q2&apos;s"), "Q1 & Q2's");
        assert_eq!(unescaped(b"&lt;a&gt; &quot;b&quot;"), "<a> \"b\"");
        assert_eq!(unescaped(b"&#233;&#xE9;"), "éé");
        assert_eq!(unescaped(b"a &b; &"), "a &b; &");
    }

    #[test]
    fn a_hidden_row_counts_where_it_holds_a_value() {
        let rows = r#"<row r="1"><c r="A1"><v>1</v></c></row><row r="2" hidden="1"><c r="A2"><v>2</v></c></row><row r="3" hidden="true"><c r="A3" t="inlineStr"><is><t>x</t></is></c></row><row r="4" hidden="1"><c r="A4" s="1"/></row><row r="5" hidden="1"/><row r="6" hidden="0"><c r="A6"><v>6</v></c></row><row hidden="1"><c><v>7</v></c></row>"#;
        assert_eq!(of(rows, END).hidden_rows, [2, 3, 7]);
    }

    #[test]
    fn a_formula_with_no_text_in_its_value_has_no_result() {
        let rows = r#"<row r="2"><c r="A2"><f>B2*2</f></c><c r="B2"><f>1+1</f><v>2</v></c><c r="C2"><f t="shared" si="0"/></c><c r="D2" t="str"><f>""</f><v></v></c><c r="G2" t="str"><f>""</f></c><c r="E2"><f>1</f><v/></c><c r="F2"><v>3</v></c></row><row r="3"><c><f>1</f></c><c><v>1</v></c><c><f>1</f></c></row>"#;
        assert_eq!(
            of(rows, END).uncomputed,
            [(2, 0), (2, 2), (2, 4), (3, 0), (3, 2)]
        );
    }

    #[test]
    fn hidden_columns_and_merged_blocks() {
        let found = scan(
            &crate::testing::zipped_as(
                "xl/workbook.xml",
                None,
                "",
                r#"</sheetData><mergeCells count="2"><mergeCell ref="B3:B5"/><mergeCell ref="A1:C1"/></mergeCells></worksheet>"#,
            ),
            "S",
        )
        .unwrap();
        assert_eq!(found.merged, [(3, 1), (1, 0)]);
        let cols = sheet(
            &br#"<cols><col min="2" max="3" hidden="1"/><col min="5" max="5" width="9"/><col min="7" max="16384" hidden="true"></col><col min="0" max="1" hidden="1"/></cols>"#[..],
        );
        assert_eq!(cols.hidden_columns, [(1, 2), (6, 16_383)]);
    }

    /// The workbooks made for these: what each hides, merges, and saved with
    /// no result.
    #[test]
    fn the_workbooks_own() {
        let hidden = scan(&bytes("hidden.xlsx"), "Sheet1").unwrap();
        assert!(!hidden.hidden_rows.is_empty(), "{hidden:?}");
        assert!(!hidden.hidden_columns.is_empty(), "{hidden:?}");
        let merged = scan(&bytes("merged.xlsx"), "Sheet1").unwrap();
        assert!(!merged.merged.is_empty(), "{merged:?}");
        let none = scan(&bytes("no-result.xlsx"), "Sheet1").unwrap();
        assert!(!none.uncomputed.is_empty(), "{none:?}");
        let plain = scan(&bytes("types.xlsx"), "Orders").unwrap();
        assert_eq!(plain, Found::default());
        // A sheet named with what XML writes otherwise, and one in letters
        // of another script.
        for name in ["Q1 & Q2's", "売上"] {
            assert!(scan(&bytes("sheets.xlsx"), name).is_some(), "{name}");
        }
        assert_eq!(scan(&bytes("sheets.xlsx"), "Nowhere"), None);
    }

    /// A main part under another name is followed by the package's own
    /// relationships.
    #[test]
    fn a_main_part_by_another_name_is_found() {
        let book = crate::testing::zipped_as(
            "xl/book.xml",
            Some("openxmlformats-officedocument.spreadsheetml.sheet.main+xml"),
            r#"<row r="1" hidden="1"><c r="A1"><v>1</v></c></row>"#,
            END,
        );
        assert_eq!(scan(&book, "S").unwrap().hidden_rows, [1]);
    }
}
