//! A PDF's text and its pages as images, both through one interpreter of its drawing
//! instructions (`hayro`): a page is drawn for the image, or only its glyphs are listened to for
//! the text ([`TextDevice`]).
use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, SoftMask, interpret_page,
};
use hayro::hayro_syntax::{DecryptionError, LoadPdfError, Pdf};
use hayro::kurbo::{BezPath, Point, Rect};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings, render};
use jt_app::ports::documents::{
    DocumentError, DocumentFormat, DocumentPage, DocumentText, MAX_PAGES, MAX_TEXT_CHARS,
};

/// The longest side of a page's image, in pixels: small print stays readable.
const PAGE_SIDE: f32 = 1_800.0;
/// The most a page is enlarged.
const MAX_SCALE: f32 = 4.0;

pub fn is_pdf(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(1024)]
        .windows(5)
        .any(|w| w == b"%PDF-")
}

fn open(bytes: Vec<u8>) -> Result<Pdf, DocumentError> {
    Pdf::new(bytes).map_err(|e| match e {
        LoadPdfError::Decryption(DecryptionError::PasswordProtected) => DocumentError::Protected,
        _ => DocumentError::Damaged,
    })
}

pub fn text(bytes: Vec<u8>) -> Result<DocumentText, DocumentError> {
    let pdf = open(bytes)?;
    let pages = pdf.pages();
    let cache = InterpreterCache::new();
    let mut out = String::new();
    let mut chars = 0usize;
    let mut scanned = !pages.is_empty();
    let mut cut = pages.len() > MAX_PAGES;
    for (i, page) in pages.iter().enumerate().take(MAX_PAGES) {
        let mut context = Context::new(
            page.initial_transform(true).to_kurbo(),
            Rect::new(0.0, 0.0, 1.0, 1.0),
            &cache,
            pdf.xref(),
            InterpreterSettings::default(),
        );
        let mut device = TextDevice::default();
        interpret_page(page, &mut context, &mut device);
        let text = device.finish();
        scanned &= text.trim().is_empty();
        let head = format!("--- page {} ---\n", i + 1);
        chars += head.chars().count() + text.chars().count();
        out.push_str(&head);
        out.push_str(&text);
        if chars > MAX_TEXT_CHARS {
            cut = true;
            if let Some((at, _)) = out.char_indices().nth(MAX_TEXT_CHARS) {
                out.truncate(at);
            }
            break;
        }
    }
    Ok(DocumentText {
        format: DocumentFormat::Pdf,
        text: out,
        pages: u32::try_from(pages.len()).ok(),
        scanned,
        cut,
    })
}

pub fn page(bytes: Vec<u8>, number: u32, max_bytes: usize) -> Result<DocumentPage, DocumentError> {
    if !is_pdf(&bytes) {
        return Err(DocumentError::Unsupported);
    }
    let pdf = open(bytes)?;
    let count = u32::try_from(pdf.pages().len()).unwrap_or(u32::MAX);
    let page = number
        .checked_sub(1)
        .and_then(|i| pdf.pages().get(i as usize))
        .ok_or(DocumentError::NoSuchPage { pages: count })?;
    let (width, height) = page.render_dimensions();
    let side = width.max(height);
    if !side.is_finite() || width < 1.0 || height < 1.0 {
        return Err(DocumentError::Damaged);
    }
    let mut scale = (PAGE_SIDE / side).min(MAX_SCALE);
    let cache = RenderCache::new();
    // A page that is one photo may be a large PNG: drawn smaller until it fits.
    for _ in 0..5 {
        let pixmap = render(
            page,
            &cache,
            &InterpreterSettings::default(),
            &RenderSettings::default(),
            &PixmapSettings {
                x_scale: scale,
                y_scale: scale,
                bg_color: WHITE,
            },
        );
        let (width, height) = (u32::from(pixmap.width()), u32::from(pixmap.height()));
        let png = pixmap.into_png().map_err(|_| DocumentError::Damaged)?;
        if png.len() <= max_bytes {
            return Ok(DocumentPage {
                png,
                width,
                height,
                pages: count,
            });
        }
        scale *= 0.7;
    }
    Err(DocumentError::Unsupported)
}

/// Collects a page's glyphs as text, in the order they are drawn: a glyph on another line starts
/// a line, one further along than the last one reaches starts a word, one much further a column.
#[derive(Default)]
struct TextDevice {
    out: String,
    /// The last glyph: where it starts, and how far along the line it reaches.
    last: Option<(Point, f64)>,
    /// How many characters were collected.
    chars: usize,
}

impl TextDevice {
    fn glyph(&mut self, text: &str, at: Point, size: f64, reach: f64) {
        if self.chars > MAX_TEXT_CHARS {
            return;
        }
        if let Some((last, reach)) = self.last {
            let size = size.max(0.1);
            if (at.y - last.y).abs() > size * 0.5 || at.x < last.x - size * 2.0 {
                self.trim_line();
                self.out.push('\n');
            } else {
                let gap = at.x - (last.x + reach);
                if gap > size * 1.5 {
                    self.trim_line();
                    self.out.push('\t');
                } else if gap > size * 0.18 && !self.out.ends_with([' ', '\t', '\n']) {
                    self.out.push(' ');
                }
            }
        }
        self.out.push_str(text);
        self.chars += text.chars().count();
        self.last = Some((at, reach));
    }

    fn trim_line(&mut self) {
        self.out.truncate(self.out.trim_end_matches(' ').len());
    }

    fn finish(mut self) -> String {
        self.trim_line();
        if !self.out.is_empty() && !self.out.ends_with('\n') {
            self.out.push('\n');
        }
        self.out
    }
}

/// The units a glyph's own space holds per font size.
const GLYPH_UNITS: f64 = 1_000.0;

impl<'a> Device<'a> for TextDevice {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        for glyph in run.glyphs() {
            let place = props.transform * glyph.transform();
            let at = place * Point::ZERO;
            let size = (place * Point::new(0.0, GLYPH_UNITS) - at).hypot();
            let width = match &**glyph {
                Glyph::Outline(g) => g.advance_width(),
                Glyph::Type3(g) => g.advance_width(),
            };
            let reach = match width {
                Some(width) => (place * Point::new(f64::from(width), 0.0) - at).hypot(),
                None => size * 0.5,
            };
            if !(at.x.is_finite() && at.y.is_finite() && size.is_finite() && reach.is_finite()) {
                continue;
            }
            match glyph.as_unicode() {
                Some(BfString::Char(c)) => {
                    let mut buffer = [0u8; 4];
                    self.glyph(printable(c).encode_utf8(&mut buffer), at, size, reach);
                }
                Some(BfString::String(text)) => {
                    let text: String = text.chars().map(printable).collect();
                    self.glyph(&text, at, size, reach);
                }
                // A glyph its font names no character for (a drawn mark, a broken font).
                None => {}
            }
        }
    }
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<SoftMask<'a>>,
        _: BlendMode,
        _: bool,
        _: bool,
    ) {
    }
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

/// `c`, or a space for a control character and a no-break space.
fn printable(c: char) -> char {
    if c.is_control() || c == '\u{a0}' {
        ' '
    } else {
        c
    }
}
