//! Office files: Word and PowerPoint (their XML parts, read for their text) and spreadsheets
//! (Excel, old and new, and OpenDocument, each cell as it is shown, tab separated).
//!
//! A ZIP names how large each part unpacks to, and may lie: before anything is read every part is
//! counted against [`MAX_UNPACKED`], and a part is read no further than that.
use std::io::{Cursor, Read};

use calamine::Reader as _;
use jt_app::ports::documents::{DocumentError, DocumentFormat, DocumentText, MAX_TEXT_CHARS};
use quick_xml::events::Event;
use zip::ZipArchive;

/// The most bytes a compressed document may unpack to in all.
const MAX_UNPACKED: u64 = 200 * 1024 * 1024;
/// The most parts a compressed document may hold.
const MAX_PARTS: usize = 10_000;
/// The first bytes of an old Office file (a compound file).
const COMPOUND: &[u8] = &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

type Archive = ZipArchive<Cursor<Vec<u8>>>;

/// Whether `bytes` are a ZIP or an old Office file.
pub fn is_container(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(COMPOUND)
}

pub fn text(bytes: Vec<u8>) -> Result<DocumentText, DocumentError> {
    if bytes.starts_with(COMPOUND) {
        // An encrypted new Office file is a compound file holding its encrypted package.
        let name: Vec<u8> = "EncryptedPackage"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        if bytes.windows(name.len()).any(|w| w == name) {
            return Err(DocumentError::Protected);
        }
        return sheets(bytes);
    }
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|_| DocumentError::Damaged)?;
    let names = check(&mut archive)?;
    let has = |name: &str| names.iter().any(|n| n == name);
    if has("word/document.xml") {
        return word(&mut archive, &names);
    }
    if has("ppt/presentation.xml") {
        return slides(&mut archive, &names);
    }
    let sheet = has("xl/workbook.xml")
        || has("xl/workbook.bin")
        || part(&mut archive, "mimetype")
            .is_ok_and(|m| m.starts_with("application/vnd.oasis.opendocument.spreadsheet"));
    if sheet {
        return sheets(archive.into_inner().into_inner());
    }
    if has("content.xml") {
        let text = xml_text(&part(&mut archive, "content.xml")?)?;
        return Ok(document(DocumentFormat::Word, text, None));
    }
    Err(DocumentError::Unsupported)
}

fn document(format: DocumentFormat, text: String, pages: Option<u32>) -> DocumentText {
    DocumentText {
        format,
        text,
        pages,
        scanned: false,
        cut: false,
    }
}

/// The names of the archive's parts, once its real unpacked size is known to be within bounds.
fn check(archive: &mut Archive) -> Result<Vec<String>, DocumentError> {
    if archive.len() > MAX_PARTS {
        return Err(DocumentError::Unsupported);
    }
    let mut left = MAX_UNPACKED;
    let mut names = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).map_err(|_| DocumentError::Damaged)?;
        names.push(
            file.name()
                .map_err(|_| DocumentError::Damaged)?
                .into_owned(),
        );
        let read = std::io::copy(&mut (&mut file).take(left + 1), &mut std::io::sink())
            .map_err(|_| DocumentError::Damaged)?;
        left = left.checked_sub(read).ok_or(DocumentError::Unsupported)?;
    }
    Ok(names)
}

fn part(archive: &mut Archive, name: &str) -> Result<String, DocumentError> {
    let mut data = Vec::new();
    archive
        .by_name(name)
        .map_err(|_| DocumentError::Damaged)?
        .take(MAX_UNPACKED)
        .read_to_end(&mut data)
        .map_err(|_| DocumentError::Damaged)?;
    Ok(String::from_utf8_lossy(&data).into_owned())
}

/// A Word file: its headers, its body, then its footers, notes and comments.
fn word(archive: &mut Archive, names: &[String]) -> Result<DocumentText, DocumentError> {
    let of = |start: &str| {
        let mut found: Vec<_> = names
            .iter()
            .filter(|n| n.starts_with(start) && n.ends_with(".xml"))
            .cloned()
            .collect();
        found.sort();
        found
    };
    let mut order = of("word/header");
    order.push("word/document.xml".to_owned());
    for start in [
        "word/footer",
        "word/footnotes",
        "word/endnotes",
        "word/comments.",
    ] {
        order.extend(of(start));
    }
    let mut out = String::new();
    for name in order {
        let text = xml_text(&part(archive, &name)?)?;
        if !text.trim().is_empty() {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(text.trim_end());
            out.push('\n');
        }
    }
    Ok(document(DocumentFormat::Word, out, None))
}

/// The number in a part's name (`ppt/slides/slide12.xml`).
fn number(name: &str) -> u32 {
    let digits: String = name.chars().filter(char::is_ascii_digit).collect();
    digits.parse().unwrap_or(u32::MAX)
}

/// A PowerPoint file: each slide's text, with its speaker's notes.
fn slides(archive: &mut Archive, names: &[String]) -> Result<DocumentText, DocumentError> {
    let mut found: Vec<_> = names
        .iter()
        .filter(|n| n.starts_with("ppt/slides/slide") && n.ends_with(".xml"))
        .cloned()
        .collect();
    found.sort_by_key(|n| number(n));
    let mut out = String::new();
    for (i, name) in found.iter().enumerate() {
        out.push_str(&format!("--- slide {} ---\n", i + 1));
        out.push_str(xml_text(&part(archive, name)?)?.trim());
        out.push('\n');
        let notes = format!("ppt/notesSlides/notesSlide{}.xml", number(name));
        if names.contains(&notes) {
            let text = xml_text(&part(archive, &notes)?)?;
            if !text.trim().is_empty() {
                out.push_str(&format!("[notes]\n{}\n", text.trim()));
            }
        }
    }
    let pages = u32::try_from(found.len()).ok();
    Ok(document(DocumentFormat::Presentation, out, pages))
}

/// The text of an Office XML part: a paragraph and a table's row a line each, cells tab separated.
fn xml_text(xml: &str) -> Result<String, DocumentError> {
    let mut reader = quick_xml::Reader::from_str(xml);
    let config = reader.config_mut();
    config.check_end_names = false;
    let mut out = String::new();
    // Word (`w:t`) and PowerPoint (`a:t`) keep words in text runs; OpenDocument in paragraphs.
    let (mut run, mut paragraph) = (0usize, 0usize);
    // Paragraphs inside a table's cell are joined by a space, never a line.
    let mut cell = 0usize;
    loop {
        match reader.read_event().map_err(|_| DocumentError::Damaged)? {
            Event::Start(tag) => match tag.name().as_ref() {
                "w:t" | "a:t" => run += 1,
                "text:p" | "text:h" => paragraph += 1,
                "w:tc" | "a:tc" | "table:table-cell" => cell += 1,
                "w:tab" => out.push('\t'),
                "w:br" | "a:br" | "w:cr" => out.push('\n'),
                _ => {}
            },
            Event::Empty(tag) => match tag.name().as_ref() {
                "w:tab" | "text:tab" => out.push('\t'),
                "w:br" | "a:br" | "w:cr" | "text:line-break" => out.push('\n'),
                "text:s" => out.push(' '),
                _ => {}
            },
            Event::End(tag) => match tag.name().as_ref() {
                "w:t" | "a:t" => run = run.saturating_sub(1),
                name @ ("w:p" | "a:p" | "text:p" | "text:h") => {
                    if name.starts_with("text:") {
                        paragraph = paragraph.saturating_sub(1);
                    }
                    out.push(if cell > 0 { ' ' } else { '\n' });
                }
                "w:tc" | "a:tc" | "table:table-cell" => {
                    cell = cell.saturating_sub(1);
                    out.truncate(out.trim_end_matches(' ').len());
                    out.push('\t');
                }
                "w:tr" | "a:tr" | "table:table-row" => {
                    out.truncate(out.trim_end_matches(['\t', ' ']).len());
                    out.push('\n');
                }
                _ => {}
            },
            Event::Text(text) if run > 0 || paragraph > 0 => out.push_str(&text),
            Event::CData(text) if run > 0 || paragraph > 0 => out.push_str(&text),
            Event::GeneralRef(entity) if run > 0 || paragraph > 0 => {
                match quick_xml::escape::unescape(&format!("&{};", &*entity)) {
                    Ok(text) => out.push_str(&text),
                    Err(_) => out.push('\u{fffd}'),
                }
            }
            Event::Eof => return Ok(out),
            _ => {}
        }
        if out.len() > MAX_TEXT_CHARS * 4 {
            return Ok(out);
        }
    }
}

/// A workbook: each sheet under its name, each row a line, its cells tab separated.
fn sheets(bytes: Vec<u8>) -> Result<DocumentText, DocumentError> {
    let mut book = calamine::open_workbook_auto_from_rs(Cursor::new(bytes))
        .map_err(|_| DocumentError::Unsupported)?;
    let names = book.sheet_names();
    let mut out = String::new();
    let mut cut = false;
    'sheets: for (i, name) in names.iter().enumerate() {
        out.push_str(&format!("--- sheet {}: {name} ---\n", i + 1));
        // A chart or a macro sheet has no cells.
        let Ok(range) = book.worksheet_range(name) else {
            continue;
        };
        for row in range.rows() {
            let line = row
                .iter()
                .map(|cell| cell.to_string().replace(['\n', '\r', '\t'], " "))
                .collect::<Vec<_>>()
                .join("\t");
            let line = line.trim_end();
            if !line.is_empty() {
                out.push_str(line);
                out.push('\n');
            }
            if out.len() > MAX_TEXT_CHARS * 4 {
                cut = true;
                break 'sheets;
            }
        }
    }
    let mut read = document(
        DocumentFormat::Spreadsheet,
        out,
        u32::try_from(names.len()).ok(),
    );
    read.cut = cut;
    Ok(read)
}
