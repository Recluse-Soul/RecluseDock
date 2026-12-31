//! PDF text extraction for content search.

use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

const MAX_PDF_BYTES: u64 = 32 * 1024 * 1024;
const MAX_TEXT_CHARS: usize = 600_000;

/// Returns extracted text for a PDF file, or `None` if unreadable/empty.
pub fn extract_pdf_text(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() == 0 || meta.len() > MAX_PDF_BYTES {
        return None;
    }
    // pdf-extract can panic on malformed files; never let that kill a search worker.
    let result = catch_unwind(AssertUnwindSafe(|| pdf_extract::extract_text(path).ok()));
    let text = result.ok()??;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.chars().take(MAX_TEXT_CHARS).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_pdf(text: &str) -> Vec<u8> {
        let content = format!("BT /F1 16 Tf 20 100 Td ({text}) Tj ET");
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 400 200] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_string(),
            format!(
                "<< /Length {} >>\nstream\n{}\nendstream",
                content.len(),
                content
            ),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        ];
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = vec![0usize];
        for (i, obj) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend_from_slice(format!("{} 0 obj\n{}\nendobj\n", i + 1, obj).as_bytes());
        }
        let xref = pdf.len();
        pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
        for off in offsets.iter().skip(1) {
            pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
                objects.len() + 1,
                xref
            )
            .as_bytes(),
        );
        pdf
    }

    #[test]
    fn extracts_text_from_minimal_pdf() {
        let dir = std::env::temp_dir().join("reclusedock-pdf-test");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sample.pdf");
        fs::write(&path, sample_pdf("harmony-pdf-probe-123")).unwrap();
        let result = extract_pdf_text(&path);
        let _ = fs::remove_file(&path);
        let _ = fs::remove_dir(&dir);
        let text = result.expect("pdf text");
        assert!(text.contains("harmony-pdf-probe-123"), "text={text:?}");
    }
}
