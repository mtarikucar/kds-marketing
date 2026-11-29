//! What a stored medium's head says (design 2026-11-29 "İçerik üretim stüdyosu" §5.4, §14.1):
//! an MP4's size as it shows (a 90° or 270° rotation swapping it), its length (fragmented too)
//! and whether its `moov` comes first; a JPEG's (EXIF before its frame, its orientation
//! applied), a PNG's and a WebP's size; a truncated head reads as unknown.
use jt_studio::media_head::{self, MediaHead};

fn mp4_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = ((payload.len() + 8) as u32).to_be_bytes().to_vec();
    out.extend_from_slice(kind);
    out.extend_from_slice(payload);
    out
}

/// `mvhd` version 0: timescale 1000 and `duration` milliseconds.
fn mvhd(duration: u32) -> Vec<u8> {
    let mut p = vec![0u8; 100];
    p[12..16].copy_from_slice(&1000u32.to_be_bytes());
    p[16..20].copy_from_slice(&duration.to_be_bytes());
    mp4_box(b"mvhd", &p)
}

const IDENTITY: [i32; 4] = [0x10000, 0, 0, 0x10000];
const TURN_90: [i32; 4] = [0, 0x10000, -0x10000, 0];
const TURN_270: [i32; 4] = [0, -0x10000, 0x10000, 0];

/// `tkhd` of `version` 0 or 1: `w` × `h` with the matrix's `a b c d`.
fn tkhd(version: u8, w: u32, h: u32, abcd: [i32; 4]) -> Vec<u8> {
    let matrix = if version == 0 { 40 } else { 52 };
    let mut p = vec![0u8; matrix + 44];
    p[0] = version;
    for (n, at) in [0usize, 4, 12, 16].iter().enumerate() {
        p[matrix + at..matrix + at + 4].copy_from_slice(&abcd[n].to_be_bytes());
    }
    p[matrix + 32..matrix + 36].copy_from_slice(&0x4000_0000u32.to_be_bytes());
    p[matrix + 36..matrix + 40].copy_from_slice(&(w << 16).to_be_bytes());
    p[matrix + 40..matrix + 44].copy_from_slice(&(h << 16).to_be_bytes());
    mp4_box(b"tkhd", &p)
}

fn trak(tkhd: Vec<u8>, handler: &[u8; 4]) -> Vec<u8> {
    let mut hdlr = vec![0u8; 24];
    hdlr[8..12].copy_from_slice(handler);
    let mdia = mp4_box(b"mdia", &mp4_box(b"hdlr", &hdlr));
    mp4_box(b"trak", &[tkhd, mdia].concat())
}

fn moov(parts: &[Vec<u8>]) -> Vec<u8> {
    mp4_box(b"moov", &parts.concat())
}

fn ftyp() -> Vec<u8> {
    mp4_box(b"ftyp", b"isom\0\0\x02\0isomiso2avc1mp41")
}

fn mdat(len: usize) -> Vec<u8> {
    mp4_box(b"mdat", &vec![0u8; len])
}

/// A fast-start 1920 × 1080 video of 15 s with the given video track.
fn video(track: Vec<u8>) -> Vec<u8> {
    [
        ftyp(),
        moov(&[mvhd(15_000), trak(track, b"vide")]),
        mdat(64),
    ]
    .concat()
}

#[test]
fn an_mp4_s_size_length_and_fast_start() {
    let plain = video(tkhd(0, 1920, 1080, IDENTITY));
    assert_eq!(
        media_head::read("video/mp4", &plain),
        MediaHead {
            width: Some(1920),
            height: Some(1080),
            duration_ms: Some(15_000),
            fast_start: Some(true),
        }
    );
    // A phone's portrait video: landscape pixels turned a quarter by the matrix.
    for turn in [TURN_90, TURN_270] {
        let head = media_head::mp4(&video(tkhd(0, 1920, 1080, turn)));
        assert_eq!((head.width, head.height), (Some(1080), Some(1920)));
    }
    // Upside down (180°) keeps the sides; a version 1 header reads the same.
    let head = media_head::mp4(&video(tkhd(0, 1920, 1080, [-0x10000, 0, 0, -0x10000])));
    assert_eq!((head.width, head.height), (Some(1920), Some(1080)));
    let head = media_head::mp4(&video(tkhd(1, 1080, 1350, IDENTITY)));
    assert_eq!((head.width, head.height), (Some(1080), Some(1350)));
    // The audio track (no sides) before the video one is passed over.
    let both = [
        ftyp(),
        moov(&[
            mvhd(15_000),
            trak(tkhd(0, 0, 0, IDENTITY), b"soun"),
            trak(tkhd(0, 720, 1280, IDENTITY), b"vide"),
        ]),
        mdat(8),
    ]
    .concat();
    let head = media_head::mp4(&both);
    assert_eq!((head.width, head.height), (Some(720), Some(1280)));
    // The same from the `moov` payload alone, as a reader walking the file a header at a time
    // calls it; it cannot tell fast start.
    let payload = [mvhd(15_000), trak(tkhd(0, 1920, 1080, TURN_90), b"vide")].concat();
    assert_eq!(
        media_head::mp4_moov(&payload),
        MediaHead {
            width: Some(1080),
            height: Some(1920),
            duration_ms: Some(15_000),
            fast_start: None,
        }
    );
    // A QuickTime source reads as an MP4.
    assert_eq!(
        media_head::read("video/quicktime", &plain).width,
        Some(1920)
    );
}

#[test]
fn a_fragmented_mp4_and_one_whose_moov_comes_last() {
    // Fragmented: `mvhd` names no duration; `mvex/mehd` names the whole.
    let mut mehd = vec![0u8; 8];
    mehd[4..8].copy_from_slice(&42_000u32.to_be_bytes());
    let fragmented = [
        ftyp(),
        moov(&[
            mvhd(0),
            trak(tkhd(0, 1080, 1920, IDENTITY), b"vide"),
            mp4_box(b"mvex", &mp4_box(b"mehd", &mehd)),
        ]),
        mp4_box(b"moof", &[0u8; 16]),
        mdat(32),
    ]
    .concat();
    assert_eq!(
        media_head::mp4(&fragmented),
        MediaHead {
            width: Some(1080),
            height: Some(1920),
            duration_ms: Some(42_000),
            fast_start: Some(true),
        }
    );
    // `moov` after `mdat`: not fast start, whether the bytes hold the `moov` or stop in `mdat`.
    let last = [
        ftyp(),
        mdat(4096),
        moov(&[mvhd(9_000), trak(tkhd(0, 1280, 720, IDENTITY), b"vide")]),
    ]
    .concat();
    let head = media_head::mp4(&last);
    assert_eq!(head.fast_start, Some(false));
    assert_eq!(head.duration_ms, Some(9_000));
    let head = media_head::mp4(&last[..ftyp().len() + 100]);
    assert_eq!(
        head,
        MediaHead {
            fast_start: Some(false),
            ..MediaHead::default()
        }
    );
}

/// A box of 64-bit size (`1`, then the size after the type), one of size `0` (it runs to the end
/// of its parent) and one whose size is under its own header (8 bytes), at the top of the file.
#[test]
fn every_form_of_a_box_size_is_walked() {
    let large = |kind: &[u8; 4], payload: &[u8]| {
        let mut out = 1u32.to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(&((payload.len() + 16) as u64).to_be_bytes());
        out.extend_from_slice(payload);
        out
    };
    let to_end = |kind: &[u8; 4], payload: &[u8]| {
        let mut out = 0u32.to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(payload);
        out
    };
    let track = || moov(&[mvhd(15_000), trak(tkhd(0, 1920, 1080, IDENTITY), b"vide")]);
    // A 64-bit box before `moov` is stepped over by its 64-bit size.
    let file = [ftyp(), large(b"free", &[0u8; 40]), track(), mdat(8)].concat();
    let head = media_head::mp4(&file);
    assert_eq!(
        (head.width, head.duration_ms, head.fast_start),
        (Some(1920), Some(15_000), Some(true))
    );
    // A 64-bit `mdat` first: the video is not fast start, and its `moov` after it still reads.
    let file = [ftyp(), large(b"mdat", &[0u8; 40]), track()].concat();
    let head = media_head::mp4(&file);
    assert_eq!((head.width, head.fast_start), (Some(1920), Some(false)));
    // An `mdat` of size 0 runs to the end: after `moov` it is fast start; first, it hides
    // everything after it.
    let file = [ftyp(), track(), to_end(b"mdat", &[0u8; 32])].concat();
    let head = media_head::mp4(&file);
    assert_eq!((head.width, head.fast_start), (Some(1920), Some(true)));
    let file = [ftyp(), to_end(b"mdat", &[0u8; 32]), track()].concat();
    let head = media_head::mp4(&file);
    assert_eq!((head.width, head.fast_start), (None, Some(false)));
    // A size under the header's 8 bytes ends the walk: nothing after it is read.
    let mut short = 4u32.to_be_bytes().to_vec();
    short.extend_from_slice(b"free");
    let file = [ftyp(), short, track(), mdat(8)].concat();
    assert_eq!(media_head::mp4(&file), MediaHead::default());
}

#[test]
fn a_truncated_head_reads_as_unknown() {
    let plain = video(tkhd(0, 1920, 1080, IDENTITY));
    // Cut inside `moov`: its header shows it comes first, nothing inside it is read.
    let cut = &plain[..ftyp().len() + 60];
    assert_eq!(
        media_head::mp4(cut),
        MediaHead {
            fast_start: Some(true),
            ..MediaHead::default()
        }
    );
    // A box shorter than its header, an empty file, a short `tkhd`, a zero side.
    assert_eq!(
        media_head::mp4(&[0, 0, 0, 4, b'f', b't']),
        MediaHead::default()
    );
    assert_eq!(media_head::mp4(&[]), MediaHead::default());
    let short = moov(&[mvhd(1000), trak(mp4_box(b"tkhd", &[0u8; 50]), b"vide")]);
    assert_eq!(media_head::mp4(&short).width, None);
    let zero = video(tkhd(0, 0, 1080, IDENTITY));
    assert_eq!(media_head::mp4(&zero).height, None);
    for (mime, bytes) in [
        ("image/jpeg", &jpeg(false, 0xC0)[..30]),
        ("image/png", &png(1080, 1350)[..20]),
        ("image/webp", &webp_vp8x(1080, 1080)[..26]),
        ("image/jpeg", b"not a jpeg".as_slice()),
    ] {
        assert_eq!(media_head::image_size(mime, bytes), None, "{mime}");
    }
    // Another type says nothing.
    assert_eq!(
        media_head::read("application/pdf", &plain),
        MediaHead::default()
    );
}

/// A JPEG of 1920 × 1080 pixels with a JFIF segment, an EXIF segment (orientation 6, a quarter
/// turn, when `turned`), a huffman table and its frame of marker `sof`.
fn jpeg(turned: bool, sof: u8) -> Vec<u8> {
    let segment = |marker: u8, payload: &[u8]| {
        let mut out = vec![0xFF, marker];
        out.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
        out.extend_from_slice(payload);
        out
    };
    // TIFF, little-endian: IFD0 at 8 with one entry, Orientation (SHORT).
    let mut tiff = b"II".to_vec();
    tiff.extend_from_slice(&42u16.to_le_bytes());
    tiff.extend_from_slice(&8u32.to_le_bytes());
    tiff.extend_from_slice(&1u16.to_le_bytes());
    tiff.extend_from_slice(&0x0112u16.to_le_bytes());
    tiff.extend_from_slice(&3u16.to_le_bytes());
    tiff.extend_from_slice(&1u32.to_le_bytes());
    tiff.extend_from_slice(&(if turned { 6u16 } else { 1 }).to_le_bytes());
    tiff.extend_from_slice(&[0, 0]);
    tiff.extend_from_slice(&0u32.to_le_bytes());
    let mut exif = b"Exif\0\0".to_vec();
    exif.extend_from_slice(&tiff);
    let mut sof_payload = vec![8u8];
    sof_payload.extend_from_slice(&1080u16.to_be_bytes());
    sof_payload.extend_from_slice(&1920u16.to_be_bytes());
    sof_payload.extend_from_slice(&[3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
    [
        vec![0xFF, 0xD8],
        segment(0xE0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0"),
        segment(0xE1, &exif),
        segment(0xC4, &[0u8; 20]),
        segment(sof, &sof_payload),
        segment(0xDA, &[0u8; 8]),
        vec![0xFF, 0xD9],
    ]
    .concat()
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    out.extend_from_slice(&13u32.to_be_bytes());
    out.extend_from_slice(b"IHDR");
    out.extend_from_slice(&w.to_be_bytes());
    out.extend_from_slice(&h.to_be_bytes());
    out.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    out
}

fn riff(chunk: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&((data.len() + 12) as u32).to_le_bytes());
    out.extend_from_slice(b"WEBP");
    out.extend_from_slice(chunk);
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    out
}

fn webp_vp8x(w: u32, h: u32) -> Vec<u8> {
    let mut data = vec![0u8; 10];
    data[4..7].copy_from_slice(&(w - 1).to_le_bytes()[..3]);
    data[7..10].copy_from_slice(&(h - 1).to_le_bytes()[..3]);
    riff(b"VP8X", &data)
}

#[test]
fn an_image_s_size() {
    // A JPEG with EXIF before its frame; a quarter-turn orientation swaps its sides.
    assert_eq!(
        media_head::image_size("image/jpeg", &jpeg(false, 0xC0)),
        Some((1920, 1080))
    );
    assert_eq!(
        media_head::image_size("image/jpeg", &jpeg(true, 0xC0)),
        Some((1080, 1920))
    );
    // A progressive frame reads the same.
    assert_eq!(
        media_head::image_size("image/jpeg", &jpeg(false, 0xC2)),
        Some((1920, 1080))
    );
    assert_eq!(
        media_head::image_size("image/png", &png(1080, 1350)),
        Some((1080, 1350))
    );
    assert_eq!(
        media_head::image_size(" IMAGE/PNG ", &png(1, 1)),
        Some((1, 1))
    );
    assert_eq!(
        media_head::image_size("image/webp", &webp_vp8x(1080, 1920)),
        Some((1080, 1920))
    );
    // Lossless: the signature, then width − 1 and height − 1 in 14 bits each.
    let bits: u32 = (1350 - 1) | ((1080 - 1) << 14);
    let mut vp8l = vec![0x2F];
    vp8l.extend_from_slice(&bits.to_le_bytes());
    assert_eq!(
        media_head::image_size("image/webp", &riff(b"VP8L", &vp8l)),
        Some((1350, 1080))
    );
    // Lossy: a key frame's tag, the start code, then 14-bit sides.
    let mut vp8 = vec![0x10, 0x02, 0x00, 0x9D, 0x01, 0x2A];
    vp8.extend_from_slice(&1080u16.to_le_bytes());
    vp8.extend_from_slice(&1080u16.to_le_bytes());
    assert_eq!(
        media_head::image_size("image/webp", &riff(b"VP8 ", &vp8)),
        Some((1080, 1080))
    );
    let head = media_head::read("image/jpeg", &jpeg(true, 0xC0));
    assert_eq!(
        head,
        MediaHead {
            width: Some(1080),
            height: Some(1920),
            ..MediaHead::default()
        }
    );
    assert!(jpeg(true, 0xC0).len() < media_head::IMAGE_HEAD);
}
