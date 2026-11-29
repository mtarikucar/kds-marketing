//! What a stored medium says of itself in its first bytes (design 2026-11-29 "İçerik üretim
//! stüdyosu" §5.4): an MP4's size as it shows, its length and whether it starts fast; a JPEG's,
//! PNG's or WebP's size. The server reads these to check an agent's render against the edit it
//! claims to be (`CONFLICT render_mismatch`) and to learn a source's duration once
//! (`EditDocument::sources`), through `FileStore::read_range`: the head only, never the media
//! (spec 2026-11-03 M-D41). Pure, no dependency.
//!
//! An MP4 is read from its `moov` box (`moov/mvhd` or `mvex/mehd` the duration, `trak/tkhd` the
//! size, its matrix's quarter turn swapping the sides) and its top-level box headers (whether
//! `moov` comes before `mdat`); a JPEG from its start-of-frame segment, its EXIF orientation
//! swapping the sides when it turns the image by a quarter; a PNG from its `IHDR`; a WebP from
//! its `VP8 `, `VP8L` or `VP8X` chunk. Nothing is trusted: a segment, box or chunk that runs past
//! the bytes read, or names a zero side, reads as unknown (`None`), never as a value.

/// The bytes of an image read for its size: a JPEG's start of frame follows its `APPn` segments
/// (an EXIF segment is at most 64 KiB), a PNG's `IHDR` and a WebP's first chunk come at once.
pub const IMAGE_HEAD: usize = 256 * 1024;

/// What a medium's head said. Each field is `None` when the head does not say it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MediaHead {
    /// The width and height it shows at, rotation applied.
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// A video's length, in milliseconds.
    pub duration_ms: Option<u64>,
    /// A video's `moov` comes before its `mdat`.
    pub fast_start: Option<bool>,
}

impl MediaHead {
    fn sized(size: Option<(u32, u32)>) -> MediaHead {
        MediaHead {
            width: size.map(|(w, _)| w),
            height: size.map(|(_, h)| h),
            ..MediaHead::default()
        }
    }
}

/// The head of a stored medium of type `mime` from `bytes`, its first bytes (a video's whole
/// file, or as much of it as holds its `moov`): [`mp4`] for `video/mp4` and `video/quicktime`,
/// [`image_size`] for an image; nothing for any other type.
pub fn read(mime: &str, bytes: &[u8]) -> MediaHead {
    match mime.trim().to_ascii_lowercase().as_str() {
        "video/mp4" | "video/quicktime" => mp4(bytes),
        m @ ("image/jpeg" | "image/png" | "image/webp") => MediaHead::sized(image_size(m, bytes)),
        _ => MediaHead::default(),
    }
}

/// An MP4's head from its first bytes: whether its `moov` comes before its `mdat` from the
/// top-level box headers, and, when the bytes hold its whole `moov`, what [`mp4_moov`] reads.
pub fn mp4(bytes: &[u8]) -> MediaHead {
    let fast_start = crate::mp4::moov_first(bytes);
    let moov = crate::mp4::find(bytes, b"moov").map(mp4_moov);
    MediaHead {
        fast_start,
        ..moov.unwrap_or_default()
    }
}

/// What an MP4's `moov` box's payload (its header left out) says: its length (`mvhd`, or a
/// fragmented video's `mvex/mehd`) and its video track's size as it shows. A reader that walks
/// the file a box header at a time reads the payload alone and calls this; `fast_start` is the
/// walk's to tell.
pub fn mp4_moov(moov: &[u8]) -> MediaHead {
    MediaHead {
        duration_ms: crate::mp4::moov_duration_ms(moov),
        ..MediaHead::sized(crate::mp4::moov_video_size(moov))
    }
}

/// An image's width and height as it shows, from its first bytes ([`IMAGE_HEAD`] suffice):
/// `image/jpeg`, `image/png` or `image/webp`; `None` for another type or a head that does not
/// say.
pub fn image_size(mime: &str, head: &[u8]) -> Option<(u32, u32)> {
    let size = match mime.trim().to_ascii_lowercase().as_str() {
        "image/jpeg" => jpeg_size(head),
        "image/png" => png_size(head),
        "image/webp" => webp_size(head),
        _ => None,
    }?;
    (size.0 > 0 && size.1 > 0).then_some(size)
}

/// The EXIF tag of an image's orientation in IFD0.
const ORIENTATION: u16 = 0x0112;

/// A JPEG's start-of-frame size, its sides swapped when its EXIF orientation (5–8) turns it by
/// a quarter.
fn jpeg_size(b: &[u8]) -> Option<(u32, u32)> {
    if !b.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut quarter = false;
    let mut i = 2;
    while i + 4 <= b.len() {
        if b[i] != 0xFF {
            return None;
        }
        let marker = b[i + 1];
        match marker {
            // A fill byte before a marker.
            0xFF => {
                i += 1;
                continue;
            }
            // The scan or the end before any frame: no size.
            0xDA | 0xD9 => return None,
            // Markers without a length.
            0x01 | 0xD0..=0xD7 => {
                i += 2;
                continue;
            }
            _ => {}
        }
        let len = usize::from(u16::from_be_bytes([b[i + 2], b[i + 3]]));
        if len < 2 {
            return None;
        }
        let segment = b.get(i + 4..i + 2 + len)?;
        match marker {
            // Start of frame, every coding but the huffman table (C4), JPG (C8) and arithmetic
            // conditioning (CC) markers: precision, height, width.
            0xC0..=0xCF if !matches!(marker, 0xC4 | 0xC8 | 0xCC) => {
                let h = u32::from(u16::from_be_bytes([*segment.get(1)?, *segment.get(2)?]));
                let w = u32::from(u16::from_be_bytes([*segment.get(3)?, *segment.get(4)?]));
                return Some(if quarter { (h, w) } else { (w, h) });
            }
            0xE1 if segment.starts_with(b"Exif\0\0") => {
                quarter = matches!(exif_orientation(&segment[6..]), Some(5..=8));
            }
            _ => {}
        }
        i += 2 + len;
    }
    None
}

/// The orientation an EXIF TIFF structure's IFD0 names.
fn exif_orientation(tiff: &[u8]) -> Option<u16> {
    let little = match tiff.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16_at = |at: usize| -> Option<u16> {
        let b: [u8; 2] = tiff.get(at..at + 2)?.try_into().ok()?;
        Some(if little {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    };
    let u32_at = |at: usize| -> Option<u32> {
        let b: [u8; 4] = tiff.get(at..at + 4)?.try_into().ok()?;
        Some(if little {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    };
    let ifd = usize::try_from(u32_at(4)?).ok()?;
    let count = usize::from(u16_at(ifd)?).min(512);
    (0..count).find_map(|n| {
        let entry = ifd + 2 + n * 12;
        (u16_at(entry)? == ORIENTATION).then(|| u16_at(entry + 8))?
    })
}

/// A PNG's `IHDR` size.
fn png_size(b: &[u8]) -> Option<(u32, u32)> {
    if !b.starts_with(b"\x89PNG\r\n\x1a\n") || b.get(12..16)? != b"IHDR" {
        return None;
    }
    let be = |at: usize| -> Option<u32> {
        Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
    };
    Some((be(16)?, be(20)?))
}

/// A WebP's size from its first chunk: a lossy `VP8 ` frame header, a lossless `VP8L` header or
/// an extended `VP8X` canvas.
fn webp_size(b: &[u8]) -> Option<(u32, u32)> {
    if b.get(..4)? != b"RIFF" || b.get(8..12)? != b"WEBP" {
        return None;
    }
    let data = b.get(20..)?;
    let le16 = |at: usize| -> Option<u32> {
        Some(u32::from(u16::from_le_bytes(
            data.get(at..at + 2)?.try_into().ok()?,
        )))
    };
    let le24 = |at: usize| -> Option<u32> {
        let p = data.get(at..at + 3)?;
        Some(u32::from(p[0]) | u32::from(p[1]) << 8 | u32::from(p[2]) << 16)
    };
    match b.get(12..16)? {
        // A key frame: its tag (3 bytes), the start code, then 14-bit width and height.
        b"VP8 " => {
            if data.get(3..6)? != [0x9D, 0x01, 0x2A] {
                return None;
            }
            Some((le16(6)? & 0x3FFF, le16(8)? & 0x3FFF))
        }
        // The signature, then width − 1 and height − 1 in 14 bits each.
        b"VP8L" => {
            if *data.first()? != 0x2F {
                return None;
            }
            let bits = u32::from_le_bytes(data.get(1..5)?.try_into().ok()?);
            Some(((bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1))
        }
        // Flags and reserved (4 bytes), then the canvas's width − 1 and height − 1 in 24 bits.
        b"VP8X" => Some((le24(4)? + 1, le24(7)? + 1)),
        _ => None,
    }
}
