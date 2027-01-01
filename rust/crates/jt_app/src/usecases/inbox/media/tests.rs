use super::*;

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    out.extend_from_slice(&w.to_be_bytes());
    out.extend_from_slice(&h.to_be_bytes());
    out.extend_from_slice(&[8, 6, 0, 0, 0]);
    out
}

fn jpeg(w: u16, h: u16) -> Vec<u8> {
    let mut out = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, b'J', b'F'];
    // A DHT segment before the frame, skipped by its length.
    out.extend_from_slice(&[0xFF, 0xC4, 0x00, 0x03, 0x00]);
    out.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x11, 0x08]);
    out.extend_from_slice(&h.to_be_bytes());
    out.extend_from_slice(&w.to_be_bytes());
    out.extend_from_slice(&[0x03, 0x01, 0x22, 0x00]);
    out
}

fn webp_vp8x(w: u32, h: u32) -> Vec<u8> {
    let mut out = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0".to_vec();
    out.extend_from_slice(&(w - 1).to_le_bytes()[..3]);
    out.extend_from_slice(&(h - 1).to_le_bytes()[..3]);
    out
}

fn webp_vp8(w: u16, h: u16) -> Vec<u8> {
    let mut out = b"RIFF\0\0\0\0WEBPVP8 \0\0\0\0\0\0\0\x9d\x01\x2a".to_vec();
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&h.to_le_bytes());
    out
}

fn webp_vp8l(w: u32, h: u32) -> Vec<u8> {
    let mut out = b"RIFF\0\0\0\0WEBPVP8L\0\0\0\0\x2f".to_vec();
    let bits = (w - 1) | ((h - 1) << 14);
    out.extend_from_slice(&bits.to_le_bytes());
    out
}

#[test]
fn image_sizes_are_read_from_the_header() {
    assert_eq!(image_size(&png(640, 480)), Some((640, 480)));
    assert_eq!(image_size(&jpeg(1024, 768)), Some((1024, 768)));
    assert_eq!(image_size(&webp_vp8x(4000, 3000)), Some((4000, 3000)));
    assert_eq!(image_size(&webp_vp8(320, 200)), Some((320, 200)));
    assert_eq!(image_size(&webp_vp8l(17, 9)), Some((17, 9)));
    // Cut short, zero-sized, or not an image: no size.
    assert_eq!(image_size(&png(640, 480)[..18]), None);
    assert_eq!(image_size(&png(0, 480)), None);
    assert_eq!(image_size(&jpeg(1024, 768)[..12]), None);
    assert_eq!(image_size(b"%PDF-1.7"), None);
    assert_eq!(image_size(&[0xFF, 0xD8, 0xFF, 0xD9]), None);
}

#[test]
fn an_image_is_what_its_bytes_are_never_what_it_is_called() {
    let ok = check(MediaKind::Image, "application/pdf", &png(10, 10)).unwrap();
    assert_eq!(ok.mime, "image/png");
    assert_eq!((ok.width, ok.height), (Some(10), Some(10)));
    assert_eq!(
        check(MediaKind::Image, "image/jpeg", b"%PDF-1.7 hello"),
        Err(MediaReason::NotAllowed)
    );
    assert_eq!(
        check(MediaKind::Image, "image/jpeg", b"<html><script>"),
        Err(MediaReason::NotAllowed)
    );
    // A header the size cannot be read from is refused too.
    assert_eq!(
        check(MediaKind::Image, "image/png", b"\x89PNG\r\n\x1a\n"),
        Err(MediaReason::NotAllowed)
    );
}

#[test]
fn sizes_and_pixels_are_bounded() {
    let mut big = png(10, 10);
    big.resize(MAX_CHAT_IMAGE_BYTES as usize + 1, 0);
    assert_eq!(
        check(MediaKind::Image, "image/png", &big),
        Err(MediaReason::TooLarge)
    );
    let mut at_limit = png(10, 10);
    at_limit.resize(MAX_CHAT_IMAGE_BYTES as usize, 0);
    assert!(check(MediaKind::Image, "image/png", &at_limit).is_ok());
    assert_eq!(
        check(MediaKind::Image, "image/png", &png(MAX_SIDE + 1, 10)),
        Err(MediaReason::TooManyPixels)
    );
    // Within the side, over the pixels.
    assert_eq!(
        check(MediaKind::Image, "image/png", &png(8000, 8000)),
        Err(MediaReason::TooManyPixels)
    );
    assert!(check(MediaKind::Image, "image/png", &png(8000, 5000)).is_ok());
    let mut doc = b"%PDF-1.7".to_vec();
    doc.resize(MAX_DOCUMENT_BYTES as usize + 1, b' ');
    assert_eq!(
        check(MediaKind::Document, "application/pdf", &doc),
        Err(MediaReason::TooLarge)
    );
}

#[test]
fn documents_are_pdfs_images_or_named_office_files() {
    let pdf = check(MediaKind::Document, "text/html", b"%PDF-1.4 x").unwrap();
    assert_eq!(pdf.mime, "application/pdf");
    let image = check(MediaKind::Document, "", &jpeg(20, 30)).unwrap();
    assert_eq!(image.mime, "image/jpeg");
    let office = check(MediaKind::Document, OFFICE_TYPES[0], b"PK\x03\x04rest").unwrap();
    assert_eq!(office.mime, OFFICE_TYPES[0]);
    // A ZIP not named as an Office file, HTML, an executable, markup named as text: refused.
    for (declared, data) in [
        ("application/zip", &b"PK\x03\x04rest"[..]),
        ("text/html", b"<html>"),
        ("application/pdf", b"MZ\x90\x00"),
        ("text/plain", b"<p>hello</p>"),
        ("application/pdf", b""),
    ] {
        assert_eq!(
            check(MediaKind::Document, declared, data),
            Err(MediaReason::NotAllowed),
            "{declared}"
        );
    }
}

#[test]
fn the_payload_names_the_file() {
    let image = json!({"message": {"type": "image", "image": {"id": "1500000000000001", "mime_type": "image/jpeg", "sha256": "x"}}});
    assert_eq!(
        event_files(&image),
        [InboundFile {
            kind: MediaKind::Image,
            position: 0,
            media_id: Some("1500000000000001".into()),
            declared_mime: "image/jpeg".into(),
            filename: String::new(),
        }]
    );
    let doc = json!({"message": {"type": "document", "document": {"id": "77", "mime_type": "Application/PDF", "filename": "teklif\u{0}.pdf"}}});
    let file = event_files(&doc).remove(0);
    assert_eq!(file.kind, MediaKind::Document);
    assert_eq!(file.declared_mime, "application/pdf");
    assert_eq!(file.filename, "teklif.pdf");
    // A voice message, a video, a sticker; and the business app's echo of a video.
    for (kind, expected) in [
        ("audio", MediaKind::Audio),
        ("video", MediaKind::Video),
        ("sticker", MediaKind::Image),
    ] {
        let m = json!({"message": {"type": kind, kind: {"id": "88", "mime_type": "x/y"}}});
        assert_eq!(event_files(&m)[0].kind, expected, "{kind}");
    }
    let echo = json!({"echo": {"type": "video", "video": {"id": "99", "caption": "Hazır"}}});
    assert_eq!(event_files(&echo)[0].media_id.as_deref(), Some("99"));
    // Text, an erased sender, an id that is not one: nothing.
    assert!(event_files(&json!({"message": {"type": "text", "text": {"body": "x"}}})).is_empty());
    let mut erased = image.clone();
    erased["erased_identity"] = json!(true);
    assert!(event_files(&erased).is_empty());
    let bad = json!({"message": {"type": "image", "image": {"id": "../me"}}});
    assert!(event_files(&bad).is_empty());
    let url = json!({"message": {"type": "image", "image": {"id": "https://evil.example/x"}}});
    assert!(event_files(&url).is_empty());
}

/// A story shared in the chat (`ig_story`), the business's own or a customer's, is never a
/// file to keep, whatever address it names.
#[test]
fn a_shared_story_is_never_a_file_to_keep() {
    for echo in [true, false] {
        let payload = json!({"messaging": {"message": {"mid": "m", "is_echo": echo, "attachments": [
            {"type": "ig_story", "payload": {"url": "https://lookaside.fbsbx.com/ig_messaging_cdn/?asset_id=1"}}
        ]}}});
        assert!(direct_files(&payload).is_empty(), "{echo}");
    }
}

#[test]
fn a_direct_messages_attachments_are_files_by_their_place() {
    let at = |kind: &str| json!({"type": kind, "payload": {"url": "https://lookaside.fbsbx.com/ig_messaging_cdn/?asset_id=1"}});
    let payload = json!({"messaging": {"message": {"mid": "m_1", "attachments": [
        at("image"),
        {"type": "story_mention", "payload": {"url": "https://lookaside.fbsbx.com/story"}},
        at("audio"),
        {"type": "ephemeral"},
        at("video"),
        at("file"),
        {"type": "image", "payload": {"url": "https://scontent.xx.fbcdn.net/s.png", "sticker_id": 369239263222822u64}},
        at("ig_reel"),
        {"type": "fallback", "title": "Bir sayfa", "url": "https://l.facebook.com/l.php"},
        at("share"),
        at("image"),
    ]}}});
    let files = direct_files(&payload);
    let got: Vec<(u8, MediaKind)> = files.iter().map(|f| (f.position, f.kind)).collect();
    assert_eq!(
        got,
        [
            (0, MediaKind::Image),
            (2, MediaKind::Audio),
            (4, MediaKind::Video),
            (5, MediaKind::Document),
            (6, MediaKind::Image),
            (7, MediaKind::Video),
            (9, MediaKind::Image),
        ],
        "a story mention, a view-once message and a link are no file; the eleventh is past the cap"
    );
    assert!(
        files
            .iter()
            .all(|f| f.media_id.is_none() && f.filename.is_empty())
    );
    assert_eq!(
        event_address(&payload, 2).as_deref(),
        Some("https://lookaside.fbsbx.com/ig_messaging_cdn/?asset_id=1")
    );
    assert_eq!(event_address(&payload, 3), None);
    let mut erased = payload.clone();
    erased["erased_identity"] = json!(true);
    assert!(direct_files(&erased).is_empty());
    assert_eq!(event_address(&erased, 0), None);
    // An attachment without an address keeps no file.
    let bare =
        json!({"messaging": {"message": {"attachments": [{"type": "image", "payload": {}}]}}});
    assert!(direct_files(&bare).is_empty());
}

fn ftyp_box(major: &[u8; 4], brands: &[&[u8; 4]]) -> Vec<u8> {
    let size = 16 + 4 * brands.len() as u32;
    let mut out = size.to_be_bytes().to_vec();
    out.extend_from_slice(b"ftyp");
    out.extend_from_slice(major);
    out.extend_from_slice(&[0, 0, 2, 0]);
    for b in brands {
        out.extend_from_slice(*b);
    }
    out.extend_from_slice(b"\0\0\0\x08free");
    out
}

#[test]
fn audio_and_video_are_what_their_bytes_are() {
    // Two MPEG 1 Layer III frames (128 kbit/s, 44.1 kHz: 417 bytes each), two ADTS frames.
    let mut mp3 = vec![0xFF, 0xFB, 0x90, 0x64];
    mp3.resize(417, 0);
    mp3.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x64]);
    let adts_header = [0xFF, 0xF1, 0x50, 0x80, 0x01, 0x1F, 0xFC];
    let mut adts = adts_header.to_vec();
    adts.resize(8, 0);
    adts.extend_from_slice(&adts_header);
    // One frame header alone, a frame whose next is not one, an image's `ftyp`: not audio.
    for data in [
        &[0xFF, 0xFB, 0x90, 0x64][..],
        &mp3[..419],
        &[0xFF, 0xF1, 0x50, 0x80, 0x01, 0x1F, 0xFC, 0],
        &ftyp_box(b"heic", &[b"mif1", b"heic"]),
        &ftyp_box(b"qt  ", &[b"qt  "]),
    ] {
        assert_eq!(audio_type(data), None, "{data:?}");
    }
    // An EBML header of another document type is no WebM.
    assert_eq!(
        video_type(&[0x1A, 0x45, 0xDF, 0xA3, 0x42, 0x82, 0x88, b'm', b'a', b't']),
        None
    );
    for (data, mime) in [
        (&b"OggS\0\x02rest"[..], "audio/ogg"),
        (b"#!AMR\nrest", "audio/amr"),
        (b"RIFF\0\0\0\0WAVEfmt ", "audio/wav"),
        (b"ID3\x04\0rest", "audio/mpeg"),
        (&mp3, "audio/mpeg"),
        (&adts, "audio/aac"),
    ] {
        let ok = check(MediaKind::Audio, "application/pdf", data).unwrap();
        assert_eq!(ok.mime, mime);
        assert!(bytes_are(mime, data), "{mime}");
    }
    let m4a = ftyp_box(b"M4A ", &[b"M4A ", b"isom"]);
    assert_eq!(check(MediaKind::Audio, "", &m4a).unwrap().mime, "audio/mp4");
    let mp4 = ftyp_box(b"isom", &[b"isom", b"mp42"]);
    assert_eq!(check(MediaKind::Video, "", &mp4).unwrap().mime, "video/mp4");
    let mov = ftyp_box(b"qt  ", &[b"qt  "]);
    assert_eq!(
        check(MediaKind::Video, "", &mov).unwrap().mime,
        "video/quicktime"
    );
    let three = ftyp_box(b"3gp4", &[b"3gp4", b"isom"]);
    assert_eq!(
        check(MediaKind::Video, "", &three).unwrap().mime,
        "video/3gpp"
    );
    assert!(bytes_are("video/3gpp", &three));
    let webm = [
        0x1A, 0x45, 0xDF, 0xA3, 0x9F, 0x42, 0x82, 0x84, b'w', b'e', b'b', b'm',
    ];
    assert_eq!(
        check(MediaKind::Video, "", &webm).unwrap().mime,
        "video/webm"
    );
    // A declared type is never taken for the bytes: markup, a PDF, an executable, an image.
    for kind in [MediaKind::Audio, MediaKind::Video] {
        for data in [
            &b"<html><script>"[..],
            b"%PDF-1.7",
            b"MZ\x90\0",
            &png(10, 10),
            b"",
        ] {
            assert_eq!(
                check(kind, "audio/ogg", data),
                Err(MediaReason::NotAllowed),
                "{kind:?}"
            );
        }
    }
    // An MP4 is no audio for the store unless it is named one; a WebM is no audio at all.
    assert!(!bytes_are("audio/ogg", &mp4));
    assert_eq!(
        check(MediaKind::Audio, "", &webm),
        Err(MediaReason::NotAllowed)
    );
    // The caps.
    let mut long = b"OggS".to_vec();
    long.resize(MAX_AUDIO_BYTES as usize + 1, 0);
    assert_eq!(
        check(MediaKind::Audio, "", &long),
        Err(MediaReason::TooLarge)
    );
    let mut long = mp4.clone();
    long.resize(MAX_VIDEO_BYTES as usize + 1, 0);
    assert_eq!(
        check(MediaKind::Video, "", &long),
        Err(MediaReason::TooLarge)
    );
}

#[test]
fn a_gif_is_an_image_by_its_header() {
    let mut gif = b"GIF89a".to_vec();
    gif.extend_from_slice(&320u16.to_le_bytes());
    gif.extend_from_slice(&200u16.to_le_bytes());
    gif.extend_from_slice(&[0xF7, 0, 0]);
    let ok = check(MediaKind::Image, "image/jpeg", &gif).unwrap();
    assert_eq!(
        (ok.mime.as_str(), ok.width, ok.height),
        ("image/gif", Some(320), Some(200))
    );
    assert_eq!(
        check(MediaKind::Image, "", &gif[..8]),
        Err(MediaReason::NotAllowed)
    );
}

#[test]
fn ordinary_business_files_pass_by_their_bytes_and_name() {
    let ole = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 0];
    for declared in LEGACY_OFFICE_TYPES {
        assert_eq!(
            check(MediaKind::Document, declared, &ole).unwrap().mime,
            declared
        );
    }
    let text = "Ad;Adet\r\nVazo;2\n".as_bytes();
    assert_eq!(
        check(MediaKind::Document, "text/csv", text).unwrap().mime,
        "text/csv"
    );
    assert_eq!(
        check(
            MediaKind::Document,
            "TEXT/PLAIN",
            "Merhaba, ölçü 30 cm\t✓".as_bytes()
        )
        .unwrap()
        .mime,
        "text/plain"
    );
    let card = b"\xEF\xBB\xBFBEGIN:VCARD\r\nVERSION:3.0\r\nFN:Ornek\r\nEND:VCARD\r\n";
    assert_eq!(
        check(MediaKind::Document, "text/x-vcard", card)
            .unwrap()
            .mime,
        "text/vcard"
    );
    for (declared, data) in [
        // A compound file not named as an Office one (an Outlook message, an installer).
        ("application/octet-stream", &ole[..]),
        // Markup is never text, whatever it is called.
        ("text/plain", b"<svg onload=alert(1)>"),
        ("text/csv", b"  <html><body>"),
        // Not UTF-8, a NUL, an escape.
        ("text/plain", b"\xff\xfe\x00h"),
        ("text/plain", b"a\x00b"),
        ("text/plain", b"a\x1b[31m"),
        ("text/plain", b"   \n"),
        // A vCard that does not begin as one; text that is not named text.
        ("text/vcard", b"FN:Ornek"),
        ("application/pdf", b"hello"),
        ("text/html", b"hello"),
    ] {
        assert_eq!(
            check(MediaKind::Document, declared, data),
            Err(MediaReason::NotAllowed),
            "{declared}"
        );
    }
}

#[test]
fn failures_back_off_then_give_up() {
    let now = OffsetDateTime::UNIX_EPOCH;
    assert_eq!(next_attempt(1, now), Some(now + Duration::minutes(1)));
    assert_eq!(next_attempt(2, now), Some(now + Duration::minutes(10)));
    assert_eq!(next_attempt(4, now), Some(now + Duration::minutes(360)));
    assert_eq!(next_attempt(MAX_ATTEMPTS, now), None);
    assert_eq!(
        classify(&ConnectorError::permanent("the media file is too large")),
        Ok(MediaReason::TooLarge)
    );
    assert_eq!(
        classify(&ConnectorError::permanent("HTTP 404")),
        Ok(MediaReason::Expired)
    );
    assert_eq!(classify(&ConnectorError::transient("down")), Err(()));
    assert_eq!(classify(&ConnectorError::throttle(None)), Err(()));
    assert_eq!(classify(&ConnectorError::auth("revoked")), Err(()));
}
