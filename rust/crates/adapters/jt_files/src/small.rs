//! A stored picture small enough for a list ([`FileStore::small_picture`]): made the first time
//! somebody looks, kept beside the file as `{id}.small`, and gone with it. What it is made from is
//! a file of the workspace, so its size once decoded is bounded before a pixel is read.
use std::io::Cursor;
use std::sync::Arc;

use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbImage};
use jt_app::error::AppError;
use jt_app::ports::files::SMALL_PICTURE_TYPES;
use tokio::sync::Semaphore;

/// The longest side of a small picture, in pixels: a list's tile at twice its size on the screen.
pub const SMALL_SIDE: u32 = 640;
/// The largest small picture read back; one is a few tens of kilobytes.
pub(crate) const SMALL_MAX_BYTES: u64 = 2 * 1024 * 1024;
/// How many are made at once, process-wide.
const MAKERS: usize = 2;
/// The most pixels a picture may have: a progressive JPEG takes about nine bytes of memory for
/// each while it is read. A larger one has no small copy and is shown as it is.
const MAX_PIXELS: u64 = 50_000_000;
/// The most memory a decoder may ask for.
const MAX_DECODED: u64 = 256 * 1024 * 1024;
const QUALITY: u8 = 78;

/// The turns of making a small picture.
pub(crate) fn makers() -> Arc<Semaphore> {
    Arc::new(Semaphore::new(MAKERS))
}

fn unreadable() -> AppError {
    AppError::not_found("small picture")
}

/// `bytes` of type `mime` as a JPEG of at most [`SMALL_SIDE`] on a side: upright, what is
/// see-through drawn on white. `NOT_FOUND` for a type or a picture it cannot read.
pub(crate) fn shrink(bytes: &[u8], mime: &str) -> Result<Vec<u8>, AppError> {
    let format = SMALL_PICTURE_TYPES
        .contains(&mime)
        .then(|| ImageFormat::from_mime_type(mime))
        .flatten()
        .ok_or_else(unreadable)?;
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MAX_DECODED);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|_| unreadable())?;
    // `into_decoder` hands the limits over without checking the decoded size itself.
    let (w, h) = decoder.dimensions();
    if u64::from(w) * u64::from(h) > MAX_PIXELS || decoder.total_bytes() > MAX_DECODED {
        return Err(unreadable());
    }
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    // On white before it is shrunk, or the hidden colour of see-through pixels bleeds in.
    let picture = on_white(DynamicImage::from_decoder(decoder).map_err(|_| unreadable())?);
    let mut picture = DynamicImage::ImageRgb8(picture);
    if picture.width() > SMALL_SIDE || picture.height() > SMALL_SIDE {
        picture = picture.thumbnail(SMALL_SIDE, SMALL_SIDE);
    }
    picture.apply_orientation(orientation);
    let mut out = Vec::new();
    picture
        .write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(
            &mut out, QUALITY,
        ))
        .map_err(|_| unreadable())?;
    Ok(out)
}

fn on_white(picture: DynamicImage) -> RgbImage {
    if !picture.color().has_alpha() {
        return picture.into_rgb8();
    }
    let from = picture.into_rgba8();
    let mut out = RgbImage::new(from.width(), from.height());
    for (to, from) in out.pixels_mut().zip(from.pixels()) {
        let [r, g, b, a] = from.0.map(u16::from);
        let mix = |c: u16| ((c * a + 255 * (255 - a) + 127) / 255) as u8;
        to.0 = [mix(r), mix(g), mix(b)];
    }
    out
}
