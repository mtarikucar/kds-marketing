//! What a file is by its own first bytes, whatever it is called.

use super::*;

/// What [`check`] found a file to be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    /// The type its bytes are.
    pub mime: String,
    /// An image's size in pixels.
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// The type `data` is, for a file of `kind` the provider named `declared` (see `media`'s docs
/// for what each kind may be): never what it is called, always what its bytes are, within
/// [`max_bytes`] of its kind. What does not pass answers why.
pub fn check(kind: MediaKind, declared: &str, data: &[u8]) -> Result<Checked, MediaReason> {
    if data.len() as u64 > max_bytes(kind) {
        return Err(MediaReason::TooLarge);
    }
    let found = |mime: &str| Checked {
        mime: mime.to_owned(),
        width: None,
        height: None,
    };
    match kind {
        MediaKind::Audio => return audio_type(data).map(found).ok_or(MediaReason::NotAllowed),
        MediaKind::Video => return video_type(data).map(found).ok_or(MediaReason::NotAllowed),
        MediaKind::Image | MediaKind::Document => {}
    }
    if let Some(image) = ImageType::sniff(data) {
        let (width, height) = image_size(data).ok_or(MediaReason::NotAllowed)?;
        if width > MAX_SIDE
            || height > MAX_SIDE
            || u64::from(width) * u64::from(height) > MAX_PIXELS
        {
            return Err(MediaReason::TooManyPixels);
        }
        return Ok(Checked {
            mime: image.mime().to_owned(),
            width: Some(width),
            height: Some(height),
        });
    }
    if kind == MediaKind::Image {
        return Err(MediaReason::NotAllowed);
    }
    if data.starts_with(b"%PDF-") {
        return Ok(found("application/pdf"));
    }
    let declared = declared.trim().to_ascii_lowercase();
    if data.starts_with(b"PK\x03\x04") && OFFICE_TYPES.contains(&declared.as_str()) {
        return Ok(found(&declared));
    }
    if data.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1])
        && LEGACY_OFFICE_TYPES.contains(&declared.as_str())
    {
        return Ok(found(&declared));
    }
    if TEXT_TYPES.contains(&declared.as_str()) && plain_text(data) {
        let vcard = declared.ends_with("vcard");
        if !vcard {
            return Ok(found(&declared));
        }
        let start = String::from_utf8_lossy(&data[..data.len().min(32)]).to_ascii_uppercase();
        if start
            .trim_start_matches('\u{feff}')
            .trim_start()
            .starts_with("BEGIN:VCARD")
        {
            return Ok(found("text/vcard"));
        }
    }
    Err(MediaReason::NotAllowed)
}

/// What an email's file is by its bytes, when it is one the inbox shows or plays: an image, an
/// audio or a video exactly as [`check`] takes a chat file of that kind (the same types, the same
/// bounds of bytes and pixels; the name and the declared type count for nothing). `None` for
/// every other file, which stays a download (an HTML page, an SVG drawing, a PDF among them).
pub fn shown_type(data: &[u8]) -> Option<Checked> {
    let kind = if ImageType::sniff(data).is_some() {
        MediaKind::Image
    } else if audio_type(data).is_some() {
        MediaKind::Audio
    } else if video_type(data).is_some() {
        MediaKind::Video
    } else {
        return None;
    };
    check(kind, "", data).ok()
}

/// Whether `data` is plain text: UTF-8 (a byte order mark allowed), not empty, with no control
/// character but a tab, a line's end or a page break, and not markup (its first character that
/// is not a space is not `<`), so neither HTML nor SVG nor XML passes as text.
pub(super) fn plain_text(data: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(data) else {
        return false;
    };
    let text = text.trim_start_matches('\u{feff}');
    !text.trim().is_empty()
        && !text.trim_start().starts_with('<')
        && text
            .chars()
            .all(|c| !c.is_control() || matches!(c, '\t' | '\n' | '\r' | '\u{c}'))
}

/// The major brand of `data`'s `ftyp` box (an ISO base media file: MP4, M4A, QuickTime, 3GP),
/// and every brand it names; `None` for a file that does not start with one.
pub(super) fn ftyp(data: &[u8]) -> Option<([u8; 4], Vec<[u8; 4]>)> {
    if data.get(4..8)? != b"ftyp" {
        return None;
    }
    let size = u32::from_be_bytes(data.get(..4)?.try_into().ok()?) as usize;
    let end = if size >= 16 { size.min(data.len()) } else { 16 };
    let payload = data.get(8..end)?;
    let major: [u8; 4] = payload.get(..4)?.try_into().ok()?;
    let brands = std::iter::once(major)
        .chain(
            payload
                .get(8..)
                .unwrap_or_default()
                .chunks_exact(4)
                .filter_map(|b| b.try_into().ok()),
        )
        .collect();
    Some((major, brands))
}

/// The brands an `ftyp` box of an audio file names (its major brand or a compatible one): M4A and
/// M4B, and the ISO and MP4 brands Messenger's voice clips (an MP4 holding sound alone) and
/// WhatsApp's audio carry. An image's (HEIC, AVIF) or QuickTime's never makes it an audio.
pub const AUDIO_BRANDS: [&[u8; 4]; 10] = [
    b"M4A ", b"M4B ", b"M4P ", b"isom", b"iso2", b"mp41", b"mp42", b"dash", b"3gp4", b"3gp5",
];

/// The length of the MPEG audio frame (Layer III, MPEG 1, 2 or 2.5) whose header starts `b`;
/// `None` for a header that is not one (a reserved version, layer, bit rate or sample rate).
pub(super) fn mp3_frame(b: &[u8]) -> Option<usize> {
    const MPEG1: [u32; 15] = [
        0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
    ];
    const MPEG2: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
    let (h1, h2) = (*b.get(1)?, *b.get(2)?);
    if *b.first()? != 0xFF || h1 & 0xE0 != 0xE0 || (h1 >> 1) & 0x03 != 0x01 {
        return None;
    }
    let version = (h1 >> 3) & 0x03;
    let rate = usize::from(h2 >> 4);
    let sample = usize::from((h2 >> 2) & 0x03);
    if version == 1 || rate == 0 || rate == 15 || sample == 3 {
        return None;
    }
    let base = [44_100u32, 48_000, 32_000][sample];
    let (kbps, hz, factor) = match version {
        3 => (MPEG1[rate], base, 144),
        2 => (MPEG2[rate], base / 2, 72),
        _ => (MPEG2[rate], base / 4, 72),
    };
    let padding = u32::from((h2 >> 1) & 0x01);
    usize::try_from(factor * kbps * 1000 / hz + padding).ok()
}

/// The length of the ADTS frame (an AAC stream's) whose header starts `b`; `None` for a header
/// that is not one.
pub(super) fn adts_frame(b: &[u8]) -> Option<usize> {
    if *b.first()? != 0xFF || *b.get(1)? & 0xF6 != 0xF0 {
        return None;
    }
    let len = (usize::from(*b.get(3)? & 0x03) << 11)
        | (usize::from(*b.get(4)?) << 3)
        | (usize::from(*b.get(5)?) >> 5);
    (len >= 7).then_some(len)
}

/// Whether `data` starts with two frames of a stream `frame` reads, the second right after the
/// first: one frame header alone is two bytes any file may hold.
pub(super) fn two_frames(data: &[u8], frame: fn(&[u8]) -> Option<usize>) -> bool {
    frame(data).is_some_and(|len| data.get(len..).and_then(frame).is_some())
}

/// The audio type `data` is by its first bytes: Ogg (Opus or Vorbis, WhatsApp's voice
/// messages), AMR, WAV, MP3 (with its ID3 tag, or two Layer III frames one after the other), AAC
/// (two ADTS frames), or MP4/M4A (an `ftyp` box naming one of [`AUDIO_BRANDS`]: Messenger's voice
/// clips are MP4); `None` for anything else.
pub fn audio_type(data: &[u8]) -> Option<&'static str> {
    let b = data;
    if b.starts_with(b"OggS") {
        Some("audio/ogg")
    } else if b.starts_with(b"#!AMR") {
        Some("audio/amr")
    } else if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WAVE") {
        Some("audio/wav")
    } else if b.starts_with(b"ID3") || two_frames(b, mp3_frame) {
        Some("audio/mpeg")
    } else if two_frames(b, adts_frame) {
        Some("audio/aac")
    } else if mp4_audio(b) {
        Some("audio/mp4")
    } else {
        None
    }
}

/// Whether `data` starts with an `ftyp` box naming one of [`AUDIO_BRANDS`].
pub(super) fn mp4_audio(data: &[u8]) -> bool {
    ftyp(data).is_some_and(|(_, brands)| brands.iter().any(|b| AUDIO_BRANDS.contains(&b)))
}

/// Whether `data` starts with an EBML header whose document type is WebM (`webm`, within its
/// first bytes).
pub(super) fn webm(data: &[u8]) -> bool {
    data.starts_with(&[0x1A, 0x45, 0xDF, 0xA3])
        && data[..data.len().min(64)].windows(4).any(|w| w == b"webm")
}

/// The video type `data` is by its first bytes: QuickTime (an `ftyp` box whose major brand is
/// `qt  `), 3GP (one whose major brand is a 3GPP one), MP4 (one the file store takes as an MP4:
/// studio's own check, `materials::files::validate_head`), or WebM (an EBML header of the `webm`
/// document type); `None` for anything else.
pub fn video_type(data: &[u8]) -> Option<&'static str> {
    use crate::usecases::materials::files::{QUICKTIME, validate_head};
    if webm(data) {
        return Some("video/webm");
    }
    let (major, brands) = ftyp(data)?;
    let size = data.len() as u64;
    if &major == b"qt  " {
        return validate_head(QUICKTIME, "video.mov", size, data)
            .is_ok()
            .then_some(QUICKTIME);
    }
    if major.starts_with(b"3g") {
        return Some("video/3gpp");
    }
    if validate_head("video/mp4", "video.mp4", size, data).is_ok() {
        return Some("video/mp4");
    }
    (brands.iter().any(|b| b == b"qt  ")
        && validate_head(QUICKTIME, "video.mov", size, data).is_ok())
    .then_some(QUICKTIME)
}

/// Whether `data` is of the chat type `mime` (one of `usecases::files::CHAT_TYPES`) by its
/// first bytes, as [`audio_type`] and [`video_type`] find it: what the file store checks a chat
/// file it is given by.
pub fn bytes_are(mime: &str, data: &[u8]) -> bool {
    match mime {
        "video/3gpp" | "video/webm" => video_type(data) == Some(mime),
        "audio/mp4" => mp4_audio(data),
        _ => audio_type(data) == Some(mime),
    }
}

/// The width and height a JPEG, PNG, WebP or GIF image declares in its header (nothing is
/// decoded); `None` for another type, a header that is cut short, or a side of zero.
pub fn image_size(data: &[u8]) -> Option<(u32, u32)> {
    let be16 = |at: usize| -> Option<u32> {
        Some(u32::from(u16::from_be_bytes(
            data.get(at..at + 2)?.try_into().ok()?,
        )))
    };
    let le16 = |at: usize| -> Option<u32> {
        Some(u32::from(u16::from_le_bytes(
            data.get(at..at + 2)?.try_into().ok()?,
        )))
    };
    let le24 = |at: usize| -> Option<u32> {
        let b = data.get(at..at + 3)?;
        Some(u32::from(b[0]) | (u32::from(b[1]) << 8) | (u32::from(b[2]) << 16))
    };
    let size = match ImageType::sniff(data)? {
        // A GIF's logical screen: its width, then its height.
        ImageType::Gif => (le16(6)?, le16(8)?),
        ImageType::Png => {
            if data.get(12..16)? != b"IHDR" {
                return None;
            }
            let w = u32::from_be_bytes(data.get(16..20)?.try_into().ok()?);
            let h = u32::from_be_bytes(data.get(20..24)?.try_into().ok()?);
            (w, h)
        }
        ImageType::Webp => match data.get(12..16)? {
            b"VP8 " => {
                if data.get(23..26)? != [0x9d, 0x01, 0x2a] {
                    return None;
                }
                (le16(26)? & 0x3fff, le16(28)? & 0x3fff)
            }
            b"VP8L" => {
                if *data.get(20)? != 0x2f {
                    return None;
                }
                let bits = u32::from_le_bytes(data.get(21..25)?.try_into().ok()?);
                ((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1)
            }
            b"VP8X" => (le24(24)? + 1, le24(27)? + 1),
            _ => return None,
        },
        ImageType::Jpeg => {
            let mut at = 2;
            loop {
                // A marker: one or more 0xFF, then its code.
                if *data.get(at)? != 0xFF {
                    return None;
                }
                while *data.get(at)? == 0xFF {
                    at += 1;
                }
                let marker = *data.get(at)?;
                at += 1;
                match marker {
                    // Markers without a length.
                    0x01 | 0xD0..=0xD8 => continue,
                    // The start of the scan or the image's end before any frame: no size.
                    0xD9 | 0xDA => return None,
                    // A start of frame (not DHT, JPG or DAC): precision, height, width.
                    0xC0..=0xCF if !matches!(marker, 0xC4 | 0xC8 | 0xCC) => {
                        break (be16(at + 5)?, be16(at + 3)?);
                    }
                    _ => {
                        let len = be16(at)? as usize;
                        if len < 2 {
                            return None;
                        }
                        at += len;
                    }
                }
            }
        }
    };
    (size.0 > 0 && size.1 > 0).then_some(size)
}
