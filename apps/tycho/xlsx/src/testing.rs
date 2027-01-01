//! The tests' workbooks: those of `data/fixtures-src/xlsx/`, and ones made
//! here from a sheet's own XML.

use std::collections::BTreeMap;
use std::io::{Cursor, Read as _, Write as _};
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

pub fn bytes(name: &str) -> Vec<u8> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/fixtures-src/xlsx");
    std::fs::read(folder.join(name)).unwrap()
}

/// `files` as a zip.
pub fn zipped(files: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, text) in files {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// Each part of a zip, unzipped.
pub fn entries(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..zip.len())
        .map(|at| {
            let mut part = zip.by_index(at).unwrap();
            let name = part.name().unwrap().into_owned();
            let mut bytes = Vec::new();
            part.read_to_end(&mut bytes).unwrap();
            (name, bytes)
        })
        .collect()
}

/// A workbook of one sheet, `S`, whose `<sheetData>` holds `rows`, and
/// whatever `after` says of its end.
pub fn sheet_of(rows: &str, after: &str) -> Vec<u8> {
    zipped_as("xl/workbook.xml", None, rows, after)
}

/// The same, `before` the sheet's XML from its start: its columns, then its
/// `<sheetData>`, opened.
pub fn sheet_with(before: &str, after: &str) -> Vec<u8> {
    let (columns, rows) = before.split_once("<sheetData>").expect("its data");
    workbook_of("xl/workbook.xml", None, columns, rows, after)
}

/// The same, its main part named `main` and typed `kind` in the zip's list of
/// types.
pub fn zipped_as(main: &str, kind: Option<&str>, rows: &str, after: &str) -> Vec<u8> {
    workbook_of(main, kind, "", rows, after)
}

fn workbook_of(main: &str, kind: Option<&str>, columns: &str, rows: &str, after: &str) -> Vec<u8> {
    const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
    zipped(&[
        (
            "_rels/.rels",
            &format!(
                r#"<Relationships xmlns="{PACKAGE}"><Relationship Id="r1" Type="{OFFICE}/officeDocument" Target="{main}"/></Relationships>"#
            ),
        ),
        (
            main,
            &format!(
                r#"<workbook xmlns="{MAIN}" xmlns:r="{OFFICE}"><sheets><sheet name="S" sheetId="1" r:id="r1"/></sheets></workbook>"#
            ),
        ),
        (
            &main
                .replace("xl/", "xl/_rels/")
                .replace(".xml", ".xml.rels"),
            &format!(
                r#"<Relationships xmlns="{PACKAGE}"><Relationship Id="r1" Type="{OFFICE}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="r2" Type="{OFFICE}/styles" Target="styles.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/worksheets/sheet1.xml",
            &format!(r#"<worksheet xmlns="{MAIN}">{columns}<sheetData>{rows}{after}"#),
        ),
        // Style 1 is Japanese Excel's own date (`yyyy年m月d日`), 2 its time, 3 digits
        // with marks among them (`000-00-0000`).
        (
            "xl/styles.xml",
            &format!(
                r#"<styleSheet xmlns="{MAIN}"><numFmts count="1"><numFmt numFmtId="164" formatCode="000\-00\-0000"/></numFmts><cellXfs count="4"><xf numFmtId="0"/><xf numFmtId="31" applyNumberFormat="1"/><xf numFmtId="32" applyNumberFormat="1"/><xf numFmtId="164" applyNumberFormat="1"/></cellXfs></styleSheet>"#
            ),
        ),
        (
            "[Content_Types].xml",
            &format!(
                r#"<Types xmlns="{PACKAGE}/content-types"><Override PartName="/{main}" ContentType="application/vnd.{}"/></Types>"#,
                kind.unwrap_or("nothing")
            ),
        ),
    ])
}

/// The end of a sheet as it should be.
pub const END: &str = "</sheetData></worksheet>";
