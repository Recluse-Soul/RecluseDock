//! Minimal Office Open XML (docx / xlsx / pptx) text extraction for content search.
//! Reads the ZIP container directly and pulls text out of the XML parts without
//! depending on Office or a full ZIP crate.

use flate2::read::DeflateDecoder;
use quick_xml::events::Event;
use quick_xml::Reader;
use std::fs;
use std::io::Read;
use std::path::Path;

const MAX_ARCHIVE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_XML_BYTES: usize = 4 * 1024 * 1024;
const MAX_TEXT_CHARS: usize = 600_000;

struct ZipEntry {
    name: String,
    method: u16,
    comp_size: u32,
    local_offset: u32,
}

fn le16(data: &[u8], off: usize) -> Option<u16> {
    data.get(off..off + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
}

fn le32(data: &[u8], off: usize) -> Option<u32> {
    data.get(off..off + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn find_eocd(data: &[u8]) -> Option<usize> {
    if data.len() < 22 {
        return None;
    }
    let start = data.len().saturating_sub(65557);
    let mut i = data.len() - 22;
    loop {
        if data.get(i..i + 4) == Some(&[0x50, 0x4b, 0x05, 0x06]) {
            return Some(i);
        }
        if i == start {
            return None;
        }
        i -= 1;
    }
}

fn parse_central_directory(data: &[u8]) -> Option<Vec<ZipEntry>> {
    let eocd = find_eocd(data)?;
    let total = le16(data, eocd + 10)? as usize;
    let cd_offset = le32(data, eocd + 16)? as usize;
    // ZIP64 archives are not produced by Office for normal documents.
    if total == 0xFFFF || cd_offset == 0xFFFF_FFFF {
        return None;
    }
    let mut entries = Vec::with_capacity(total.min(1024));
    let mut pos = cd_offset;
    for _ in 0..total {
        if data.get(pos..pos + 4) != Some(&[0x50, 0x4b, 0x01, 0x02]) {
            break;
        }
        let method = le16(data, pos + 10)?;
        let comp_size = le32(data, pos + 20)?;
        let name_len = le16(data, pos + 28)? as usize;
        let extra_len = le16(data, pos + 30)? as usize;
        let comment_len = le16(data, pos + 32)? as usize;
        let local_offset = le32(data, pos + 42)?;
        let name_bytes = data.get(pos + 46..pos + 46 + name_len)?;
        let name = String::from_utf8_lossy(name_bytes).replace('\\', "/");
        entries.push(ZipEntry {
            name,
            method,
            comp_size,
            local_offset,
        });
        pos = pos.checked_add(46 + name_len + extra_len + comment_len)?;
    }
    Some(entries)
}

fn extract_entry(data: &[u8], entry: &ZipEntry) -> Option<Vec<u8>> {
    let off = entry.local_offset as usize;
    if data.get(off..off + 4) != Some(&[0x50, 0x4b, 0x03, 0x04]) {
        return None;
    }
    let name_len = le16(data, off + 26)? as usize;
    let extra_len = le16(data, off + 28)? as usize;
    let start = off.checked_add(30 + name_len + extra_len)?;
    let end = start.checked_add(entry.comp_size as usize)?;
    let comp = data.get(start..end)?;
    match entry.method {
        0 => Some(comp[..comp.len().min(MAX_XML_BYTES)].to_vec()),
        8 => {
            let mut decoder = DeflateDecoder::new(comp);
            let mut out = Vec::with_capacity(comp.len().min(256 * 1024));
            let mut buf = [0u8; 16 * 1024];
            loop {
                let n = decoder.read(&mut buf).ok()?;
                if n == 0 {
                    break;
                }
                let remaining = MAX_XML_BYTES.saturating_sub(out.len());
                if remaining == 0 {
                    break;
                }
                out.extend_from_slice(&buf[..n.min(remaining)]);
            }
            Some(out)
        }
        _ => None,
    }
}

fn wanted_part(ext: &str, name: &str) -> bool {
    match ext {
        "docx" => {
            name == "word/document.xml"
                || ((name.starts_with("word/header") || name.starts_with("word/footer"))
                    && name.ends_with(".xml"))
                || name == "word/comments.xml"
                || name == "word/footnotes.xml"
                || name == "word/endnotes.xml"
        }
        "pptx" => name.starts_with("ppt/slides/slide") && name.ends_with(".xml"),
        "xlsx" => {
            name == "xl/sharedStrings.xml"
                || (name.starts_with("xl/worksheets/sheet") && name.ends_with(".xml"))
        }
        _ => false,
    }
}

/// Extract text from `<w:t>`, `<a:t>` and `<t>` elements, inserting line breaks at
/// paragraph / row / shared-string boundaries so snippets stay readable.
fn extract_xml_text(bytes: &[u8], out: &mut String) {
    let text = String::from_utf8_lossy(bytes);
    let mut reader = Reader::from_str(&text);
    let mut in_text = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let local = e.local_name();
                if local.as_ref() == "t" {
                    in_text = true;
                }
            }
            Ok(Event::End(e)) => {
                let local = e.local_name();
                if local.as_ref() == "t" {
                    in_text = false;
                } else if matches!(local.as_ref(), "p" | "row" | "si" | "tr") {
                    out.push('\n');
                }
            }
            Ok(Event::Text(e)) => {
                if in_text {
                    let raw = e.into_inner();
                    let decoded = quick_xml::escape::unescape(&raw)
                        .map(|c| c.into_owned())
                        .unwrap_or_else(|_| raw.into_owned());
                    out.push_str(&decoded);
                }
            }
            Ok(Event::GeneralRef(e)) => {
                if in_text {
                    let name = e.as_ref();
                    if let Some(s) = quick_xml::escape::resolve_xml_entity(name) {
                        out.push_str(s);
                    } else if let Some(rest) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
                        if let Some(ch) = u32::from_str_radix(rest, 16).ok().and_then(char::from_u32) {
                            out.push(ch);
                        }
                    } else if let Some(rest) = name.strip_prefix('#') {
                        if let Some(ch) = rest.parse::<u32>().ok().and_then(char::from_u32) {
                            out.push(ch);
                        }
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        if out.chars().count() >= MAX_TEXT_CHARS {
            break;
        }
    }
}

fn extract_office_bytes(ext: &str, data: &[u8]) -> Option<String> {
    let entries = parse_central_directory(data)?;
    let mut parts: Vec<&ZipEntry> = entries
        .iter()
        .filter(|e| wanted_part(ext, &e.name))
        .collect();
    if parts.is_empty() {
        return None;
    }
    // Slide/sheet numbers should be read in natural order (slide2 before slide10).
    parts.sort_by(|a, b| natural_cmp(&a.name, &b.name));
    let mut out = String::new();
    for entry in parts {
        if let Some(bytes) = extract_entry(data, entry) {
            extract_xml_text(&bytes, &mut out);
            out.push('\n');
        }
        if out.chars().count() >= MAX_TEXT_CHARS {
            break;
        }
    }
    let trimmed = out.trim().to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.chars().take(MAX_TEXT_CHARS).collect())
    }
}

fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(ac), Some(bc)) => {
                if ac.is_ascii_digit() && bc.is_ascii_digit() {
                    let mut an = String::new();
                    while let Some(c) = ai.peek().copied() {
                        if c.is_ascii_digit() {
                            an.push(c);
                            ai.next();
                        } else {
                            break;
                        }
                    }
                    let mut bn = String::new();
                    while let Some(c) = bi.peek().copied() {
                        if c.is_ascii_digit() {
                            bn.push(c);
                            bi.next();
                        } else {
                            break;
                        }
                    }
                    let av: u128 = an.parse().unwrap_or(0);
                    let bv: u128 = bn.parse().unwrap_or(0);
                    if av != bv {
                        return av.cmp(&bv);
                    }
                } else {
                    if ac != bc {
                        return ac.cmp(&bc);
                    }
                    ai.next();
                    bi.next();
                }
            }
        }
    }
}

/// Returns extracted text for docx/xlsx/pptx files, or `None` if unreadable.
pub fn extract_office_text(path: &Path) -> Option<String> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if !matches!(ext.as_str(), "docx" | "xlsx" | "pptx") {
        return None;
    }
    let meta = fs::metadata(path).ok()?;
    if meta.len() == 0 || meta.len() > MAX_ARCHIVE_BYTES {
        return None;
    }
    let data = fs::read(path).ok()?;
    extract_office_bytes(&ext, &data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stored_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data) in files {
            let offset = out.len() as u32;
            let name_bytes = name.as_bytes();
            out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
            out.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            out.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(data);

            central.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
            central.extend_from_slice(&[20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0]);
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name_bytes);
        }
        let cd_offset = out.len() as u32;
        let cd_size = central.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0]);
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn docx_text_extracts_runs_and_paragraphs() {
        let xml = br#"<?xml version="1.0"?><w:document><w:body><w:p><w:r><w:t>Hello &amp; </w:t></w:r><w:r><w:t>World</w:t></w:r></w:p><w:p><w:r><w:t>Second line</w:t></w:r></w:p></w:body></w:document>"#;
        let zip = stored_zip(&[("word/document.xml", xml)]);
        let text = extract_office_bytes("docx", &zip).expect("docx text");
        assert!(text.contains("Hello & World"), "text={text:?}");
        assert!(text.contains("Second line"));
        assert!(text.lines().any(|l| l.trim() == "Hello & World"));
    }

    #[test]
    fn xlsx_and_pptx_extract_text() {
        let shared = br#"<sst><si><t>Shared cell</t></si></sst>"#;
        let sheet = br#"<worksheet><sheetData><row><c><is><t>Inline cell</t></is></c></row></sheetData></worksheet>"#;
        let zip = stored_zip(&[
            ("xl/sharedStrings.xml", shared),
            ("xl/worksheets/sheet1.xml", sheet),
        ]);
        let text = extract_office_bytes("xlsx", &zip).expect("xlsx text");
        assert!(text.contains("Shared cell"));
        assert!(text.contains("Inline cell"));

        let slide = br#"<p:sld><p:cSld><a:p><a:r><a:t>Slide title</a:t></a:r></a:p></p:cSld></p:sld>"#;
        let zip = stored_zip(&[("ppt/slides/slide1.xml", slide)]);
        let text = extract_office_bytes("pptx", &zip).expect("pptx text");
        assert!(text.contains("Slide title"));
    }

    #[test]
    fn natural_order_sorts_numbers() {
        assert_eq!(natural_cmp("ppt/slides/slide2.xml", "ppt/slides/slide10.xml"), std::cmp::Ordering::Less);
        assert_eq!(natural_cmp("sheet1", "sheet2"), std::cmp::Ordering::Less);
    }
}
