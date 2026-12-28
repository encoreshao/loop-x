//! Turns an attached file into what a Bot can read: text, or an image that is not too
//! large. macOS does the reading, each time in a process of its own with a time limit.

use crate::proc;
use calamine::{Data, DataRef, Reader, Xlsx};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// How much of a file's text is kept.
pub const MAX_CHARS: usize = 1_000_000;
const MAX_PIXELS: usize = 2000;
/// A larger PNG becomes a JPEG: the AI services refuse images over a few MB.
const MAX_PNG_BYTES: u64 = 3_500_000;
/// What a Word or Excel file, which is an archive, may hold unpacked.
const MAX_UNPACKED: u64 = 500 * 1024 * 1024;

pub const OTHER_KIND: &str =
    "This kind of file cannot be read here. Attach an image, a PDF, a text file, a Word file or an .xlsx file.";
pub const BROKEN: &str =
    "The file could not be read. It may be damaged or protected with a password.";
pub const LOCKED: &str =
    "The file is protected with a password. Remove the password, then attach it again.";
pub const NO_TEXT: &str =
    "The file has no text. If it is a scan, attach a screenshot of it instead.";
pub const SLOW: &str = "Reading the file took too long.";
pub const TOO_MUCH: &str = "The file is too large once it is unpacked.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Text,
    Image,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Converted {
    pub kind: Kind,
    /// The text was longer than [`MAX_CHARS`].
    pub cut: bool,
}

/// The programs that read files.
#[derive(Debug, Clone)]
pub struct Tools {
    pub osascript: PathBuf,
    pub textutil: PathBuf,
    /// This program, for `_sheet-text`.
    pub loopx: PathBuf,
    /// For each file.
    pub timeout: Duration,
}

impl Tools {
    pub fn live() -> Tools {
        Tools {
            osascript: "/usr/bin/osascript".into(),
            textutil: "/usr/bin/textutil".into(),
            loopx: std::env::current_exe().unwrap_or_else(|_| "loopx".into()),
            timeout: Duration::from_secs(30),
        }
    }

    /// Runs `program` in the folder `within`, and gives what it printed.
    fn run(&self, program: &Path, args: &[&str], within: &Path) -> Result<String, String> {
        let mut command = Command::new(program);
        command.args(args).current_dir(within);
        let out = proc::run_group(&mut command, None, Some(self.timeout))
            .map_err(|e| format!("could not start {}: {e}", program.display()))?;
        match out.timed_out {
            true => Err(SLOW.into()),
            false => Ok(out.stdout.trim().into()),
        }
    }

    fn script(&self, script: &str, args: &[&str], within: &Path) -> Result<(), String> {
        let args = [&["-l", "JavaScript", "-e", script], args].concat();
        match self.run(&self.osascript, &args, within)?.as_str() {
            "OK" => Ok(()),
            "LOCKED" => Err(LOCKED.into()),
            _ => Err(BROKEN.into()),
        }
    }
}

enum Format {
    Text,
    Pdf,
    /// With its name for `textutil`.
    Word(&'static str),
    Sheet,
    Png,
    Photo,
}

fn holds(bytes: &[u8], what: &[u8]) -> bool {
    bytes.windows(what.len()).any(|w| w == what)
}

/// What the file is by its content; its name can be wrong.
fn format(bytes: &[u8]) -> Result<Format, String> {
    let start = |magic: &[u8]| bytes.starts_with(magic);
    let brand = bytes.get(8..12).unwrap_or_default();
    if start(b"%PDF-") {
        return Ok(Format::Pdf);
    }
    if start(b"\x89PNG") || start(b"GIF8") {
        return Ok(Format::Png);
    }
    let heic = bytes.get(4..8) == Some(b"ftyp")
        && [b"heic", b"heix", b"hevc", b"mif1", b"msf1"]
            .iter()
            .any(|b| *b == brand);
    if start(b"\xff\xd8\xff") || heic || (start(b"RIFF") && brand == b"WEBP") {
        return Ok(Format::Photo);
    }
    if start(b"{\\rtf") {
        return Ok(Format::Word("rtf"));
    }
    if start(b"\xd0\xcf\x11\xe0") {
        // An old Office file, or the envelope of a new one with a password.
        let part = |name: &str| {
            let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            holds(bytes, &name)
        };
        return match (part("EncryptedPackage"), part("WordDocument")) {
            (true, _) => Err(LOCKED.into()),
            (_, true) => Ok(Format::Word("doc")),
            _ => Err(OTHER_KIND.into()),
        };
    }
    if start(b"PK\x03\x04") {
        let (names, unpacked) = archive(bytes).ok_or(BROKEN)?;
        let found = match names {
            _ if names.iter().any(|n| n == b"word/document.xml") => Format::Word("docx"),
            _ if names.iter().any(|n| n == b"xl/workbook.xml") => Format::Sheet,
            _ => return Err(OTHER_KIND.into()),
        };
        return match unpacked > MAX_UNPACKED {
            true => Err(TOO_MUCH.into()),
            false => Ok(found),
        };
    }
    match std::str::from_utf8(bytes) {
        Ok(text) if !text.contains('\0') => Ok(Format::Text),
        _ => Err(OTHER_KIND.into()),
    }
}

/// The names in a zip archive and how large they are together when unpacked.
fn archive(bytes: &[u8]) -> Option<(Vec<Vec<u8>>, u64)> {
    let number = |at: usize, len: usize| {
        let field = bytes.get(at..at + len)?;
        Some(
            field
                .iter()
                .rev()
                .fold(0, |n, b| (n << 8) | usize::from(*b)),
        )
    };
    let end = bytes.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let (count, mut at) = (number(end + 10, 2)?, number(end + 16, 4)?);
    let (mut names, mut unpacked) = (Vec::new(), 0);
    for _ in 0..count {
        if bytes.get(at..at + 4)? != b"PK\x01\x02" {
            return None;
        }
        unpacked += number(at + 24, 4)? as u64;
        let name = number(at + 28, 2)?;
        names.push(bytes.get(at + 46..at + 46 + name)?.to_vec());
        at += 46 + name + number(at + 30, 2)? + number(at + 32, 2)?;
    }
    Some((names, unpacked))
}

/// Reads `source` into the empty folder `into`, as `text.txt`, `image.png` or `image.jpg`.
pub fn convert(tools: &Tools, source: &Path, into: &Path) -> Result<Converted, String> {
    let bytes = std::fs::read(source).map_err(|e| e.to_string())?;
    let format = format(&bytes)?;
    let from = source.display().to_string();
    let to = |name: &str| into.join(name).display().to_string();
    let image = |name: &str, kind: &str| {
        let args = [&from, &to(name), kind, &MAX_PIXELS.to_string()];
        tools.script(include_str!("image.js"), &args, into)
    };
    let text = to("text.txt");
    match format {
        Format::Text => {
            let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
            std::fs::write(&text, bytes).map_err(|e| e.to_string())?;
        }
        Format::Pdf => {
            let most = MAX_CHARS.to_string();
            tools.script(include_str!("pdf_text.js"), &[&from, &text, &most], into)?;
        }
        Format::Word(kind) => {
            // `-noload`: nothing the document names is fetched. It also succeeds when it fails.
            let args = [
                "-noload", "-format", kind, "-convert", "txt", "-output", &text, &from,
            ];
            tools.run(&tools.textutil, &args, into)?;
        }
        Format::Sheet => {
            tools.run(&tools.loopx, &["_sheet-text", &from, &text], into)?;
        }
        Format::Png | Format::Photo => {
            if matches!(format, Format::Png) {
                image("image.png", "public.png")?;
            }
            let png = into.join("image.png");
            if std::fs::metadata(&png).map_or(u64::MAX, |m| m.len()) > MAX_PNG_BYTES {
                let _ = std::fs::remove_file(&png);
                image("image.jpg", "public.jpeg")?;
            }
            return Ok(Converted {
                kind: Kind::Image,
                cut: false,
            });
        }
    }
    let cut = shorten(Path::new(&text))?;
    Ok(Converted {
        kind: Kind::Text,
        cut,
    })
}

/// Keeps [`MAX_CHARS`] of the text at `path` and says whether there was more.
fn shorten(path: &Path) -> Result<bool, String> {
    let mut bytes = Vec::new();
    // No character is longer than 4 bytes.
    let most = MAX_CHARS as u64 * 4 + 4;
    std::fs::File::open(path)
        .and_then(|f| f.take(most).read_to_end(&mut bytes))
        .map_err(|_| BROKEN)?;
    let text = String::from_utf8_lossy(&bytes);
    if text.trim().is_empty() {
        return Err(NO_TEXT.into());
    }
    let Some((end, _)) = text.char_indices().nth(MAX_CHARS) else {
        return Ok(false);
    };
    std::fs::write(path, &text[..end]).map_err(|e| e.to_string())?;
    Ok(true)
}

/// `loopx _sheet-text`: the cells of the workbook `source` as text in `target`, a line
/// for each row with a tab between cells. It stops after [`MAX_CHARS`].
pub fn sheet_text(source: &Path, target: &Path) -> Result<(), String> {
    let mut book: Xlsx<_> =
        calamine::open_workbook(source).map_err(|e: calamine::XlsxError| e.to_string())?;
    let mut out = String::new();
    for name in book.sheet_names() {
        let Ok(mut cells) = book.worksheet_cells_reader(&name) else {
            continue; // a chart
        };
        if !out.is_empty() {
            out.push('\n');
        }
        out += &format!("[Sheet: {name}]\n");
        let mut last: Option<(u32, u32)> = None;
        while let Some(cell) = cells.next_cell().map_err(|e| e.to_string())? {
            let value = shown(cell.get_value());
            if value.is_empty() {
                continue;
            }
            let (row, column) = cell.get_position();
            let gap = match last {
                Some((r, c)) if r == row => column.saturating_sub(c),
                Some(_) => {
                    out.push('\n');
                    column
                }
                None => column,
            };
            out.extend(std::iter::repeat_n('\t', gap as usize));
            out += &value;
            last = Some((row, column));
            // In bytes, so at least as many characters as are kept.
            if out.len() > MAX_CHARS * 4 {
                break;
            }
        }
        if last.is_some() {
            out.push('\n');
        }
    }
    std::fs::File::create(target)
        .and_then(|mut f| f.write_all(out.as_bytes()))
        .map_err(|e| e.to_string())
}

fn shown(value: &DataRef) -> String {
    let text = match Data::from(value.clone()) {
        Data::DateTime(at) => match at.as_datetime() {
            Some(at) if at.time() == chrono::NaiveTime::MIN => at.date().to_string(),
            Some(at) => at.format("%Y-%m-%d %H:%M:%S").to_string(),
            None => at.to_string(),
        },
        Data::Bool(true) => "TRUE".into(),
        Data::Bool(false) => "FALSE".into(),
        other => other.to_string(),
    };
    text.replace(['\n', '\r', '\t'], " ")
}

/// Makes the files in `folder` readable for the user alone.
pub(super) fn protect(folder: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(folder)? {
        std::fs::set_permissions(entry?.path(), std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "extract_tests.rs"]
mod tests;
