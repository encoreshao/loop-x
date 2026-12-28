use super::*;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

struct Fx {
    dir: tempfile::TempDir,
    tools: Tools,
}

fn fx() -> Fx {
    let dir = tempfile::tempdir().unwrap();
    let mut tools = Tools::live();
    // The test binary has no `_sheet-text`; its own tests read the sheets.
    tools.loopx = PathBuf::from("/usr/bin/false");
    Fx { dir, tools }
}

impl Fx {
    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }
    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        std::fs::write(self.path(name), bytes).unwrap();
        self.path(name)
    }
    fn into(&self) -> PathBuf {
        let into = self.path("into");
        let _ = std::fs::remove_dir_all(&into);
        std::fs::create_dir(&into).unwrap();
        into
    }
    fn convert(&self, source: &Path) -> Result<Converted, String> {
        convert(&self.tools, source, &self.into())
    }
    fn text(&self, source: &Path) -> String {
        let done = self.convert(source).unwrap();
        assert_eq!(done.kind, Kind::Text);
        std::fs::read_to_string(self.path("into/text.txt")).unwrap()
    }
    fn script(&self, body: &str) -> PathBuf {
        let path = self.write("fake", format!("#!/bin/sh\n{body}\n").as_bytes());
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }
    /// `text` in the format `kind`, made by macOS.
    fn office(&self, kind: &str, text: &str) -> PathBuf {
        let plain = self.write("plain.txt", text.as_bytes());
        let to = self.path(&format!("made.{kind}"));
        ran(Command::new("/usr/bin/textutil")
            .args(["-convert", kind])
            .arg(&plain)
            .arg("-output")
            .arg(&to));
        to
    }
    fn sheet(&self) -> PathBuf {
        let folder = self.path("book");
        for (name, text) in BOOK {
            let path = folder.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let to = self.path("book.xlsx");
        ran(Command::new("/usr/bin/zip")
            .current_dir(&folder)
            .args(["-qr"])
            .arg(&to)
            .arg("."));
        to
    }
}

fn ran(command: &mut Command) {
    let out = command.output().unwrap();
    assert!(out.status.success(), "{command:?}: {out:?}");
}

const BOOK: [(&str, &str); 6] = [
    (
        "[Content_Types].xml",
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/></Types>"#,
    ),
    (
        "xl/workbook.xml",
        r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Plan" sheetId="1" r:id="rId1"/><sheet name="Costs" sheetId="2" r:id="rId2"/></sheets></workbook>"#,
    ),
    (
        "xl/_rels/workbook.xml.rels",
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#,
    ),
    (
        "xl/styles.xml",
        r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><cellXfs count="2"><xf numFmtId="0"/><xf numFmtId="14"/></cellXfs></styleSheet>"#,
    ),
    (
        "xl/worksheets/sheet1.xml",
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Ship</t></is></c><c r="C1" s="1"><v>46019</v></c></row><row r="3"><c r="A3" t="b"><v>1</v></c><c r="B3"><v>2.5</v></c></row></sheetData></worksheet>"#,
    ),
    (
        "xl/worksheets/sheet2.xml",
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1"><v>42</v></c></row></sheetData></worksheet>"#,
    ),
];

/// A PDF of one page that says `text`.
fn pdf(text: &str) -> Vec<u8> {
    let stream = match text {
        "" => String::new(),
        text => format!("BT /F1 24 Tf 72 700 Td ({text}) Tj ET"),
    };
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>".to_string(),
        "<</Type/Pages/Kids[3 0 R]/Count 1>>".to_string(),
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Contents 4 0 R/Resources<</Font<</F1 5 0 R>>>>>>".to_string(),
        format!("<</Length {}>>stream\n{stream}\nendstream", stream.len()),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".to_string(),
    ];
    let mut out = String::from("%PDF-1.4\n");
    let mut at = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        at.push(out.len());
        out += &format!("{} 0 obj{object}endobj\n", i + 1);
    }
    let xref = out.len();
    out += "xref\n0 6\n0000000000 65535 f \n";
    for at in at {
        out += &format!("{at:010} 00000 n \n");
    }
    out += &format!("trailer<</Size 6/Root 1 0 R>>\nstartxref\n{xref}\n%%EOF");
    out.into_bytes()
}

const PIXEL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

fn pixel() -> Vec<u8> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(PIXEL)
        .unwrap()
}

fn sips(args: &[&str], from: &Path, to: &Path) {
    ran(Command::new("/usr/bin/sips")
        .args(args)
        .arg(from)
        .arg("--out")
        .arg(to));
}

fn size(image: &Path) -> (u32, u32) {
    let out = Command::new("/usr/bin/sips")
        .args(["-g", "pixelWidth", "-g", "pixelHeight"])
        .arg(image)
        .output()
        .unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    let side = |name: &str| {
        let value = text.split(name).nth(1).unwrap().split_whitespace().next();
        value.unwrap().parse().unwrap()
    };
    (side("pixelWidth:"), side("pixelHeight:"))
}

#[test]
fn text_is_kept_as_it_is() {
    let f = fx();
    for (name, text) in [
        ("a.md", "# Title\n\nL'été"),
        ("a.csv", "a,b\n1,2\n"),
        ("a.json", "{\"a\": 1}"),
        ("a.rs", "fn main() {}"),
    ] {
        assert_eq!(f.text(&f.write(name, text.as_bytes())), text, "{name}");
    }
    let bom = f.write("bom.txt", "\u{feff}hello".as_bytes());
    assert_eq!(f.text(&bom), "hello");
}

#[test]
fn a_pdf_and_word_files_become_text() {
    let f = fx();
    let text = f.text(&f.write("a.pdf", &pdf("Launch in May")));
    assert_eq!(text.trim(), "[Page 1]\nLaunch in May");
    for kind in ["docx", "doc", "rtf"] {
        let text = f.text(&f.office(kind, "Launch in May"));
        assert_eq!(text.trim(), "Launch in May", "{kind}");
    }
}

#[test]
fn a_workbook_becomes_its_cells() {
    let f = fx();
    let to = f.path("sheet.txt");
    sheet_text(&f.sheet(), &to).unwrap();
    assert_eq!(
        std::fs::read_to_string(&to).unwrap(),
        "[Sheet: Plan]\nShip\t\t2025-12-28\nTRUE\t2.5\n\n[Sheet: Costs]\n42\n"
    );
    assert!(sheet_text(&f.write("no.xlsx", b"PK\x03\x04junk"), &to).is_err());
}

#[test]
fn a_workbook_goes_through_the_loopx_child() {
    let mut f = fx();
    f.tools.loopx = f.script("[ \"$1\" = _sheet-text ] && [ -f \"$2\" ] && echo cells > \"$3\"");
    let book = f.sheet();
    assert_eq!(f.text(&book), "cells\n");
}

#[test]
fn an_image_becomes_a_smaller_one_without_its_metadata() {
    let f = fx();
    let small = f.write("small.png", &pixel());
    let big = f.path("big.jpg");
    sips(
        &["-s", "format", "jpeg", "-z", "1500", "3000"],
        &small,
        &big,
    );
    // 0x0112 is the orientation: the picture was taken with the camera turned.
    let turned = f.path("turned.jpg");
    std::fs::write(&turned, with_exif(&std::fs::read(&big).unwrap())).unwrap();

    let done = f.convert(&turned).unwrap();
    assert_eq!((done.kind, done.cut), (Kind::Image, false));
    let made = f.path("into/image.jpg");
    assert_eq!(size(&made), (1000, 2000), "at most 2,000 px, and upright");
    let bytes = std::fs::read(&made).unwrap();
    assert!(!bytes.windows(6).any(|w| w == b"SECRET"));

    assert_eq!(f.convert(&small).unwrap().kind, Kind::Image);
    assert_eq!(size(&f.path("into/image.png")), (1, 1), "never made larger");
}

/// `jpeg` with an Exif block: turned by 90 degrees, and a maker named SECRET.
fn with_exif(jpeg: &[u8]) -> Vec<u8> {
    let mut tiff = b"MM\0*\0\0\0\x08\0\x02".to_vec();
    tiff.extend(b"\x01\x0f\0\x02\0\0\0\x07\0\0\0\x26");
    tiff.extend(b"\x01\x12\0\x03\0\0\0\x01\0\x06\0\0");
    tiff.extend(b"\0\0\0\0SECRET\0\0");
    let mut out = jpeg[..2].to_vec();
    out.extend(b"\xff\xe1");
    out.extend(u16::try_from(tiff.len() + 8).unwrap().to_be_bytes());
    out.extend(b"Exif\0\0");
    out.extend(tiff);
    out.extend(&jpeg[2..]);
    out
}

#[test]
fn a_wrong_ending_does_not_fool_it() {
    let f = fx();
    let picture = f.write("notes.txt", &pixel());
    assert_eq!(f.convert(&picture).unwrap().kind, Kind::Image);
    let words = f.write("picture.png", b"just words");
    assert_eq!(f.text(&words), "just words");
}

#[test]
fn a_file_of_another_kind_is_refused() {
    let f = fx();
    let mut old_sheet = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1".to_vec();
    old_sheet.extend(utf16("Workbook"));
    let zip = f.path("a.zip");
    let words = f.write("w.txt", b"words");
    ran(Command::new("/usr/bin/zip").arg("-qj").arg(&zip).arg(words));
    let zip = std::fs::read(zip).unwrap();
    for bytes in [&b"\x00\x01\x02\x03"[..], b"caf\xe9", &old_sheet, &zip] {
        let file = f.write("some.docx", bytes);
        assert_eq!(f.convert(&file), Err(OTHER_KIND.into()));
    }
}

#[test]
fn a_scan_a_password_and_an_empty_or_broken_document_each_say_why() {
    let f = fx();
    let scan = f.write("scan.pdf", &pdf(""));
    assert_eq!(f.convert(&scan), Err(NO_TEXT.into()));
    let empty = f.write("empty.txt", b" \n");
    assert_eq!(f.convert(&empty), Err(NO_TEXT.into()));
    assert_eq!(f.convert(&f.office("docx", " ")), Err(NO_TEXT.into()));

    let open = f.write("open.pdf", &pdf("Launch in May"));
    let locked = f.path("locked.pdf");
    ran(Command::new("/usr/bin/osascript")
        .args(["-l", "JavaScript", "-e"])
        .arg("ObjC.import('Quartz');function run(a){return $.PDFDocument.alloc.initWithURL($.NSURL.fileURLWithPath(a[0])).writeToFileWithOptions(a[1],$({PDFDocumentUserPasswordOption:'x',PDFDocumentOwnerPasswordOption:'y'}))}")
        .arg(&open)
        .arg(&locked));
    assert_eq!(f.convert(&locked), Err(LOCKED.into()));
    let mut office = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1".to_vec();
    office.extend(utf16("EncryptedPackage"));
    assert_eq!(
        f.convert(&f.write("locked.xlsx", &office)),
        Err(LOCKED.into())
    );

    for broken in [&b"%PDF-1.4 and no more"[..], &pixel()[..40]] {
        let broken = f.write("broken", broken);
        assert_eq!(f.convert(&broken), Err(BROKEN.into()));
    }
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

#[test]
fn a_slow_converter_is_stopped() {
    let mut f = fx();
    f.tools.osascript = f.script("sleep 30");
    f.tools.timeout = Duration::from_millis(300);
    let start = Instant::now();
    let file = f.write("a.pdf", &pdf("x"));
    assert_eq!(f.convert(&file), Err(SLOW.into()));
    assert!(start.elapsed() < Duration::from_secs(10));
}

#[test]
fn an_archive_that_opens_into_too_much_is_refused_unopened() {
    let f = fx();
    let folder = f.path("bomb");
    std::fs::create_dir_all(folder.join("xl")).unwrap();
    let zeros = std::fs::File::create(folder.join("xl/workbook.xml")).unwrap();
    zeros.set_len(MAX_UNPACKED + 1).unwrap();
    let bomb = f.path("bomb.xlsx");
    ran(Command::new("/usr/bin/zip")
        .current_dir(&folder)
        .args(["-1qr"])
        .arg(&bomb)
        .arg("."));
    assert_eq!(f.convert(&bomb), Err(TOO_MUCH.into()));
}

#[test]
fn an_archive_that_lies_about_its_size_is_refused() {
    let f = fx();
    f.sheet();
    let folder = f.path("book");
    let zeros = std::fs::File::create(folder.join("xl/sharedStrings.xml")).unwrap();
    zeros.set_len(MAX_UNPACKED + 1).unwrap();
    let to = f.path("liar.xlsx");
    ran(Command::new("/usr/bin/zip")
        .current_dir(&folder)
        .args(["-1qr"])
        .arg(&to)
        .arg("."));
    let mut bytes = std::fs::read(&to).unwrap();
    for (magic, size) in [(b"PK\x01\x02", 24), (b"PK\x03\x04", 22)] {
        let found = |w: &[u8]| w == magic;
        let at: Vec<usize> = (0..bytes.len() - 4)
            .filter(|i| found(&bytes[*i..i + 4]))
            .collect();
        for i in at {
            bytes[i + size..i + size + 4].copy_from_slice(&1000u32.to_le_bytes());
        }
    }
    std::fs::write(&to, bytes).unwrap();
    assert_eq!(f.convert(&to), Err(TOO_MUCH.into()));
}

#[test]
fn a_workbook_without_cells_has_no_text() {
    let f = fx();
    f.sheet();
    let empty = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/></worksheet>"#;
    let sheet = |n: u8, text: &str| {
        let path = f.path(&format!("book/xl/worksheets/sheet{n}.xml"));
        std::fs::write(path, text).unwrap();
    };
    let zipped = |name: &str| {
        let to = f.path(name);
        ran(Command::new("/usr/bin/zip")
            .current_dir(f.path("book"))
            .args(["-qr"])
            .arg(&to)
            .arg("."));
        to
    };
    let out = f.path("cells.txt");
    sheet(1, empty);
    sheet_text(&zipped("one.xlsx"), &out).unwrap();
    let text = std::fs::read_to_string(&out).unwrap();
    assert_eq!(text, "[Sheet: Costs]\n42\n");
    sheet(2, empty);
    sheet_text(&zipped("none.xlsx"), &out).unwrap();
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "");
    std::fs::remove_file(f.path("book/xl/worksheets/sheet2.xml")).unwrap();
    assert!(sheet_text(&zipped("damaged.xlsx"), &out).is_err());
}

#[test]
fn long_text_is_cut_and_says_so() {
    let f = fx();
    let exact = f.write("exact.txt", "é".repeat(MAX_CHARS).as_bytes());
    assert!(!f.convert(&exact).unwrap().cut);
    let long = f.write("long.txt", "é".repeat(MAX_CHARS + 1).as_bytes());
    assert!(f.convert(&long).unwrap().cut);
    let kept = std::fs::read_to_string(f.path("into/text.txt")).unwrap();
    assert_eq!(kept.chars().count(), MAX_CHARS);
}
