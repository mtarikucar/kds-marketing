//! The renderer on images generated here (gradients and solid colours, never photos): every role
//! and variant renders at its frame's size, texts that do not fit are refused, sources are
//! bounded, and the work runs off the async runtime.
use image::{ImageBuffer, Rgb, RgbImage};
use jt_app::ports::compose::{ComposeError, ComposeJob, Compositor, OutputFormat, SourceImage};
use jt_render::{DecodeLimits, Limits, Renderer};
use jt_studio::compose::{BrandTokens, SlotKind, Template, templates};
use std::collections::BTreeMap;
use std::io::Cursor;

/// A `w` x `h` gradient image encoded as `format`.
fn gradient(w: u32, h: u32, format: image::ImageFormat) -> Vec<u8> {
    let img: RgbImage = ImageBuffer::from_fn(w, h, |x, y| {
        Rgb([
            (x * 255 / w.max(1)) as u8,
            (y * 255 / h.max(1)) as u8,
            ((x + y) % 256) as u8,
        ])
    });
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, format).expect("encode test image");
    out.into_inner()
}

fn source(w: u32, h: u32) -> SourceImage {
    SourceImage {
        bytes: gradient(w, h, image::ImageFormat::Png),
        mime: "image/png".into(),
        focus: (0.5, 0.5),
    }
}

/// A text for `key` that fits any slot it may be in.
fn sample(kind: SlotKind, key: &str) -> String {
    match (kind, key) {
        (SlotKind::Price, _) => "₺1.490".into(),
        (_, "label") => "Öne çıkan".into(),
        (_, k) if k.starts_with("name") => "Işık Ağacı".into(),
        (_, k) if k.starts_with("step") => "Kapağı aç.".into(),
        (_, "heading") => "Güneşli öğle, ılık çay İçeride".into(),
        (_, "site") => "ornek.com.tr".into(),
        (_, "slogan") => "Görüşmek üzere.".into(),
        _ => "Özenle hazırlandı, şimdi sırada.".into(),
    }
}

fn job(t: &Template) -> ComposeJob {
    let mut texts = BTreeMap::new();
    let mut photos = BTreeMap::new();
    for s in &t.slots {
        match s.kind {
            SlotKind::Photo => {
                photos.insert(s.key.to_owned(), source(640, 480));
            }
            kind => {
                texts.insert(s.key.to_owned(), sample(kind, s.key));
            }
        }
    }
    ComposeJob {
        template: t.clone(),
        texts,
        photos,
        logo: None,
        brand: BrandTokens {
            brand_name: "Örnek Dükkân".into(),
            ..BrandTokens::default()
        },
        counter: (t.frame == jt_studio::compose::Frame::Slide).then_some((2, 7)),
        output: OutputFormat::Png,
    }
}

#[test]
fn every_role_and_variant_renders_at_its_size() {
    let renderer = Renderer::new(Limits::default());
    for t in templates() {
        let out = renderer
            .compose_blocking(&job(&t))
            .unwrap_or_else(|e| panic!("{:?} {}: {e:?}", t.role, t.variant));
        let img = image::load_from_memory(&out.bytes).expect("decodes");
        assert_eq!(
            (img.width(), img.height()),
            t.frame.size(),
            "{:?} {}",
            t.role,
            t.variant
        );
        assert_eq!((out.width, out.height), t.frame.size());
        let sticker = matches!(t.role.key(), "question" | "item");
        assert_eq!(out.sticker_area.is_some(), sticker, "{:?}", t.role);
        if let Some(area) = out.sticker_area {
            assert!(
                area.y >= 250 && area.y + area.height <= 1920 - 250,
                "{area:?}"
            );
        }
    }
}

/// Green, with a red strip at the left, a blue one at the right, a yellow one at the top and a
/// magenta one at the bottom, each a tenth of its side.
fn striped(w: u32, h: u32) -> Vec<u8> {
    let img: RgbImage = ImageBuffer::from_fn(w, h, |x, y| {
        Rgb(match (y * 10 / h, x * 10 / w) {
            (0, _) => [255, 255, 0],
            (9, _) => [255, 0, 255],
            (_, 0) => [255, 0, 0],
            (_, 9) => [0, 0, 255],
            _ => [0, 255, 0],
        })
    });
    let mut bytes = Cursor::new(Vec::new());
    img.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

/// A framed story or cover shows the photo to its very edges, whatever its shape, and draws
/// nothing in the free band under its text.
#[test]
fn a_framed_layout_crops_nothing_of_its_photo() {
    use jt_studio::compose::Role;
    let renderer = Renderer::new(Limits::default());
    for (role, free) in [(Role::Moment, 1_670..1_920), (Role::Cover, 1_282..1_350)] {
        let t = jt_studio::compose::template(role, "framed_dark").unwrap();
        for (w, h) in [(1_600, 900), (900, 900), (900, 1_200), (900, 1_600)] {
            let mut j = job(&t);
            j.photos.get_mut("photo").unwrap().bytes = striped(w, h);
            let out = renderer.compose_blocking(&j).unwrap();
            let out = image::load_from_memory(&out.bytes).unwrap().to_rgb8();
            let count = |c: [u8; 3]| out.pixels().filter(|p| p.0 == c).count() as f64;
            let parts = [
                (count([255, 255, 0]), 0.1),
                (count([255, 0, 255]), 0.1),
                (count([255, 0, 0]), 0.08),
                (count([0, 0, 255]), 0.08),
            ];
            let all = parts.iter().map(|p| p.0).sum::<f64>() + count([0, 255, 0]);
            for (part, want) in parts {
                let share = part / all;
                assert!((share - want).abs() < 0.01, "{role:?} {w}x{h}: {share}");
            }
            let edge = out.get_pixel(0, out.height() - 1).0;
            for y in free.clone() {
                assert!(
                    out.get_pixel(540, y).0 == edge,
                    "{role:?} {w}x{h}: something is drawn at {y}"
                );
            }
        }
    }
}

#[test]
fn jpeg_output_is_jpeg() {
    let renderer = Renderer::new(Limits::default());
    let t = jt_studio::compose::template(jt_studio::compose::Role::Moment, "text_bottom").unwrap();
    let mut j = job(&t);
    j.output = OutputFormat::Jpeg;
    let out = renderer.compose_blocking(&j).unwrap();
    assert_eq!(out.mime, "image/jpeg");
    assert!(out.bytes.starts_with(&[0xff, 0xd8, 0xff]));
    assert!(
        out.bytes.len() < 8_000_000,
        "a story image stays under Instagram's 8 MB"
    );
}

#[test]
fn a_heading_that_does_not_fit_is_refused_naming_its_slot() {
    let renderer = Renderer::new(Limits::default());
    let t = jt_studio::compose::template(jt_studio::compose::Role::Cover, "full_bottom").unwrap();
    let mut j = job(&t);
    // Within max_chars, but wide letters need more lines than the slot has.
    j.texts.insert(
        "heading".into(),
        "MMMMMM WWWWWW MMMMMM WWWWWW MMMMMM WWW".into(),
    );
    match renderer.compose_blocking(&j) {
        Err(ComposeError::Overflow {
            slot,
            max_lines,
            lines_needed,
            word_too_wide,
            ..
        }) => {
            assert_eq!(slot, "heading");
            assert_eq!(max_lines, 3);
            assert!(lines_needed.unwrap() > 3);
            assert_eq!(word_too_wide, None);
        }
        other => panic!("expected an overflow, got {:?}", other.map(|_| ())),
    }
    // A single word wider than the slot is never broken or shrunk: it is named.
    j.texts
        .insert("heading".into(), "Bir Çokuzunbirkelimeburadasığmaz".into());
    match renderer.compose_blocking(&j) {
        Err(ComposeError::Overflow {
            slot,
            lines_needed,
            word_too_wide,
            ..
        }) => {
            assert_eq!(slot, "heading");
            assert_eq!(lines_needed, None);
            assert_eq!(
                word_too_wide.as_deref(),
                Some("Çokuzunbirkelimeburadasığmaz")
            );
        }
        other => panic!("expected a word too wide, got {:?}", other.map(|_| ())),
    }
}

#[test]
fn the_body_font_draws_the_lira_sign_through_fallback() {
    let renderer = Renderer::new(Limits::default());
    let t = jt_studio::compose::template(jt_studio::compose::Role::Cover, "full_bottom").unwrap();
    let mut j = job(&t);
    // Figtree, the body font here, has no ₺: it is drawn from the other family.
    j.texts
        .insert("line".into(), "Şimdi ₺1.490 İstanbul'da".into());
    renderer.compose_blocking(&j).expect("₺ in a body slot");
    j.texts.insert("line".into(), "日本".into());
    assert!(matches!(
        renderer.compose_blocking(&j),
        Err(ComposeError::UnsupportedCharacter { .. })
    ));
}

#[test]
fn a_missing_required_slot_is_refused() {
    let renderer = Renderer::new(Limits::default());
    let t = jt_studio::compose::template(jt_studio::compose::Role::Cta, "photos_top").unwrap();
    let mut j = job(&t);
    j.photos.remove("photo_2");
    assert!(matches!(
        renderer.compose_blocking(&j),
        Err(ComposeError::MissingSlot { slot }) if slot == "photo_2"
    ));
}

#[test]
fn sources_are_bounded_and_typed() {
    let renderer = Renderer::new(Limits {
        decode: DecodeLimits {
            max_side: 1_000,
            max_pixels: 500_000,
            max_alloc: 64 * 1024 * 1024,
        },
        ..Limits::default()
    });
    let t = jt_studio::compose::template(jt_studio::compose::Role::Moment, "text_top").unwrap();
    let mut j = job(&t);
    j.photos.insert("photo".into(), source(1_200, 300));
    assert!(matches!(
        renderer.compose_blocking(&j),
        Err(ComposeError::Image { .. })
    ));
    j.photos.insert(
        "photo".into(),
        SourceImage {
            bytes: b"GIF89a....".to_vec(),
            mime: "image/gif".into(),
            focus: (0.5, 0.5),
        },
    );
    assert!(matches!(
        renderer.compose_blocking(&j),
        Err(ComposeError::Image { .. })
    ));
    j.photos.insert(
        "photo".into(),
        SourceImage {
            bytes: gradient(300, 200, image::ImageFormat::WebP),
            mime: "image/webp".into(),
            focus: (0.2, 0.8),
        },
    );
    renderer.compose_blocking(&j).expect("a WebP source");
}

#[tokio::test]
async fn renders_take_a_turn_and_the_queue_is_bounded() {
    let renderer = std::sync::Arc::new(Renderer::new(Limits {
        concurrency: 1,
        max_waiting: 1,
        ..Limits::default()
    }));
    let t = jt_studio::compose::template(jt_studio::compose::Role::Steps, "photo_bottom").unwrap();
    // The one turn is taken: one more render may wait, the next is refused at once.
    let held = renderer.reserve().await.unwrap();
    let waiter = {
        let r = renderer.clone();
        let j = job(&t);
        tokio::spawn(async move {
            let ticket = r.reserve().await?;
            r.compose(ticket, j).await
        })
    };
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(matches!(renderer.reserve().await, Err(ComposeError::Busy)));
    assert!(renderer.compose(held, job(&t)).await.is_ok());
    assert!(waiter.await.unwrap().is_ok());
    // Both turns are back: a new render goes through.
    let ticket = renderer.reserve().await.unwrap();
    renderer.compose(ticket, job(&t)).await.unwrap();
}

#[test]
fn the_label_and_the_brand_chip_never_meet_on_an_item_story() {
    let renderer = Renderer::new(Limits::default());
    let t = jt_studio::compose::template(jt_studio::compose::Role::Item, "card_bottom").unwrap();
    let mut j = job(&t);
    j.brand.brand_name = "Mağaza Mağaza Mağaza Mağaza MMMM".into();
    j.texts
        .insert("label".into(), "MMMMMMMMMMMMMMMMMMMMMM".into());
    assert!(matches!(
        renderer.compose_blocking(&j),
        Err(ComposeError::Collision { slot, .. }) if slot == "label"
    ));
    j.texts.insert("label".into(), "YENİ".into());
    renderer
        .compose_blocking(&j)
        .expect("a short label fits beside the chip");
}

#[test]
fn a_brand_name_no_font_draws_is_named() {
    let renderer = Renderer::new(Limits::default());
    assert_eq!(renderer.uncovered("Örnek İş ₺"), Vec::<char>::new());
    assert_eq!(renderer.uncovered("Örnek 日本日"), vec!['日', '本']);
    let t = jt_studio::compose::template(jt_studio::compose::Role::Steps, "photo_top").unwrap();
    let mut j = job(&t);
    j.brand.brand_name = "日本".into();
    assert!(matches!(
        renderer.compose_blocking(&j),
        Err(ComposeError::UnsupportedCharacter { slot, .. }) if slot == "brand_name"
    ));
}

#[test]
fn a_source_over_the_decoded_size_limit_is_refused_before_decoding() {
    let renderer = Renderer::new(Limits {
        decode: DecodeLimits {
            max_side: 8_000,
            max_pixels: 24_000_000,
            // 300 x 200 RGB takes 180 000 bytes decoded.
            max_alloc: 100_000,
        },
        ..Limits::default()
    });
    let t = jt_studio::compose::template(jt_studio::compose::Role::Moment, "text_top").unwrap();
    let mut j = job(&t);
    j.photos.insert("photo".into(), source(300, 200));
    assert!(matches!(
        renderer.compose_blocking(&j),
        Err(ComposeError::Image { .. })
    ));
}

/// A see-through PNG becomes a JPEG of the same size, drawn on white.
#[tokio::test]
async fn a_see_through_png_becomes_a_jpeg_on_white() {
    let img = image::RgbaImage::from_fn(64, 32, |x, _| {
        image::Rgba(if x < 32 {
            [200, 10, 10, 255]
        } else {
            [0, 0, 0, 0]
        })
    });
    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let r = jt_render::Renderer::new(jt_render::Limits::default());
    let ticket = r.reserve().await.unwrap();
    let jpeg = r
        .as_jpeg(ticket, png.into_inner(), "image/png")
        .await
        .unwrap();
    let out = image::load_from_memory_with_format(&jpeg, image::ImageFormat::Jpeg)
        .unwrap()
        .into_rgb8();
    assert_eq!(out.dimensions(), (64, 32));
    assert!(out.get_pixel(60, 16).0.iter().all(|c| *c > 245));
    assert!(out.get_pixel(4, 16).0[0] > 170 && out.get_pixel(4, 16).0[1] < 50);
}

/// A list's copy of a phone's photo: small, upright, white where nothing was drawn; what does not
/// read as a picture has none.
#[test]
fn a_small_copy_is_small_upright_and_on_white() {
    use jt_app::ports::files::SmallPictures;
    let maker = jt_render::Shrinker(jt_render::DecodeLimits::default());
    let encoded = |img: image::DynamicImage, format| {
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, format).unwrap();
        out.into_inner()
    };
    let read = |jpeg: Vec<u8>| image::load_from_memory(&jpeg).unwrap().into_rgb8();
    // The see-through half hides black: it must not darken the edge of the drawn one.
    let logo = image::RgbaImage::from_fn(1200, 1500, |x, _| {
        image::Rgba(if x < 600 {
            [255, 0, 0, 255]
        } else {
            [0, 0, 0, 0]
        })
    });
    let logo = encoded(logo.into(), image::ImageFormat::Png);
    let small = read(maker.shrink(&logo, "image/png").unwrap());
    assert_eq!(small.dimensions(), (512, 640));
    assert!(small.rows().nth(300).unwrap().all(|p| p.0[0] > 235));

    let mut photo = encoded(
        image::RgbImage::new(300, 200).into(),
        image::ImageFormat::Jpeg,
    );
    // EXIF with one entry, orientation 6: turn a quarter clockwise.
    let exif = b"\xff\xe1\x00\x22Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
    photo.splice(2..2, exif.iter().copied());
    let small = read(maker.shrink(&photo, "image/jpeg").unwrap());
    assert_eq!(small.dimensions(), (200, 300));

    assert!(maker.shrink(&photo[..60], "image/jpeg").is_none());
    assert!(maker.shrink(b"GIF89a", "image/gif").is_none());
}
