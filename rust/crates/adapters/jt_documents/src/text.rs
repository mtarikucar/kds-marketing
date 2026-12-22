//! Plain text of any kind: UTF-8, UTF-16 with its byte order mark, or else Windows-1254, the
//! Turkish code page older programs still write (it is Windows-1252 but for six letters).
use jt_app::ports::documents::{DocumentError, DocumentFormat, DocumentText};

/// The text of `data`; `Unsupported` for bytes that are not text (a control character that text
/// does not hold).
pub fn text(data: &[u8]) -> Result<DocumentText, DocumentError> {
    let text = match encoding_rs::Encoding::for_bom(data) {
        Some((encoding, _)) => encoding.decode(data).0,
        None => match std::str::from_utf8(data) {
            Ok(text) => text.into(),
            Err(_) => encoding_rs::WINDOWS_1254.decode(data).0,
        },
    };
    let binary = |c: char| {
        (c.is_control() && !matches!(c, '\t' | '\n' | '\r' | '\u{c}' | '\u{1b}')) || c == '\u{fffd}'
    };
    if text.trim().is_empty() || text.chars().any(binary) {
        return Err(DocumentError::Unsupported);
    }
    Ok(DocumentText {
        format: DocumentFormat::Text,
        text: text.into_owned(),
        pages: None,
        scanned: false,
        cut: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_read_in_the_encodings_turkish_files_come_in() {
        assert_eq!(
            text("Şişli, ığüşöç".as_bytes()).unwrap().text,
            "Şişli, ığüşöç"
        );
        // Windows-1254: Ş 0xDE, ı 0xFD, ğ 0xF0.
        assert_eq!(text(b"\xDEi\xFEli \xFD\xF0").unwrap().text, "Şişli ığ");
        let utf16: Vec<u8> = [0xFEFFu16]
            .into_iter()
            .chain("Şişli".encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(text(&utf16).unwrap().text, "Şişli");
        assert_eq!(text(b"MZ\x90\x00\x03"), Err(DocumentError::Unsupported));
        assert_eq!(text(b""), Err(DocumentError::Unsupported));
    }
}
