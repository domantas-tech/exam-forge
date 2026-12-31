//! Opening a PDF and drawing its pages, fully offline.
//!
//! PDFs come from anywhere, so a broken one must never take the app down:
//! failures, including a crash inside the PDF library, become messages.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, SoftMask, interpret_page,
};
use hayro::hayro_syntax::{LoadPdfError, Pdf};
use hayro::kurbo::{BezPath, Point, Rect};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings, render};
use image::RgbImage;

use crate::pdf_text::{Letter, PageText};

/// Largest PDF that is opened.
const MAX_PDF_BYTES: u64 = 300 * 1024 * 1024;

/// Pixels per PDF point (1/72 inch): 216 dots per inch, sharp enough for
/// small labels in a diagram.
pub const RENDER_SCALE: f32 = 3.0;

/// Longest side of a drawn page, in pixels. Larger pages are drawn at a
/// lower scale.
const MAX_SIDE: f32 = 5000.0;

/// An open PDF.
pub struct PdfDocument {
    pdf: Pdf,
    file_name: String,
}

impl std::fmt::Debug for PdfDocument {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PdfDocument")
            .field("file_name", &self.file_name)
            .finish_non_exhaustive()
    }
}

impl PdfDocument {
    /// Opens a PDF. `Err` is a user-facing message.
    pub fn open(path: &Path) -> Result<Self, String> {
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let cannot_read = |err: std::io::Error| format!("Could not read \"{name}\": {err}");
        let size = std::fs::metadata(path).map_err(cannot_read)?.len();
        if size > MAX_PDF_BYTES {
            return Err(format!(
                "\"{name}\" is larger than {} MB.",
                MAX_PDF_BYTES / (1024 * 1024)
            ));
        }
        let bytes = std::fs::read(path).map_err(cannot_read)?;
        Self::from_bytes(bytes, name)
    }

    /// Opens a PDF that is already in memory.
    pub fn from_bytes(bytes: Vec<u8>, file_name: String) -> Result<Self, String> {
        let pdf = catch_unwind(|| Pdf::new(bytes)).unwrap_or(Err(LoadPdfError::Invalid));
        match pdf {
            Ok(pdf) if pdf.pages().is_empty() => Err(format!("\"{file_name}\" has no pages.")),
            Ok(pdf) => Ok(PdfDocument { pdf, file_name }),
            Err(LoadPdfError::Decryption(_)) => Err(format!(
                "\"{file_name}\" is protected with a password. Save a copy without the \
                 password and open that."
            )),
            Err(LoadPdfError::Invalid) => Err(format!(
                "\"{file_name}\" could not be opened. It may be damaged or not a PDF file."
            )),
        }
    }

    pub fn file_name(&self) -> &str {
        &self.file_name
    }

    pub fn page_count(&self) -> usize {
        self.pdf.pages().len()
    }

    /// Draws one page (counted from 0) on white. `Err` is a user-facing
    /// message.
    pub fn render_page(&self, index: usize) -> Result<RgbImage, String> {
        let failed = || format!("Page {} could not be drawn.", index + 1);
        let page = self.pdf.pages().get(index).ok_or_else(failed)?;
        let (width, height) = page.render_dimensions();
        let longest = width.max(height);
        if !(longest.is_finite() && width > 0.0 && height > 0.0) {
            return Err(failed());
        }
        let scale = RENDER_SCALE.min(MAX_SIDE / longest);
        if width * scale < 1.0 || height * scale < 1.0 {
            return Err(failed());
        }
        let pixmap = catch_unwind(AssertUnwindSafe(|| {
            render(
                page,
                &RenderCache::new(),
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: scale,
                    y_scale: scale,
                    bg_color: WHITE,
                },
            )
        }))
        .map_err(|_| failed())?;

        let (width, height) = (u32::from(pixmap.width()), u32::from(pixmap.height()));
        // The background is opaque, so the alpha channel carries nothing.
        let rgb = pixmap.data().iter().flat_map(|p| [p.r, p.g, p.b]).collect();
        RgbImage::from_raw(width, height, rgb).ok_or_else(failed)
    }

    /// The letters on every page, with their positions. `Err` is a
    /// user-facing message.
    pub fn letters(&self) -> Result<Vec<PageText>, String> {
        let cache = InterpreterCache::new();
        let pages = self.pdf.pages().iter().enumerate();
        pages
            .map(|(index, page)| {
                catch_unwind(AssertUnwindSafe(|| {
                    let (width, height) = page.render_dimensions();
                    let mut context = Context::new(
                        page.initial_transform(true).to_kurbo(),
                        Rect::new(0.0, 0.0, f64::from(width), f64::from(height)),
                        &cache,
                        page.xref(),
                        InterpreterSettings::default(),
                    );
                    let mut reader = LetterReader::default();
                    interpret_page(page, &mut context, &mut reader);
                    PageText {
                        width: f64::from(width),
                        letters: reader.letters,
                    }
                }))
                .map_err(|_| format!("The text on page {} could not be read.", index + 1))
            })
            .collect()
    }
}

/// Collects the letters of a page instead of drawing them.
#[derive(Default)]
struct LetterReader {
    letters: Vec<Letter>,
}

impl<'a> Device<'a> for LetterReader {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        for glyph in run.glyphs() {
            let text = match glyph.as_unicode() {
                Some(BfString::Char(c)) => c.to_string(),
                Some(BfString::String(s)) => s,
                None => char::REPLACEMENT_CHARACTER.to_string(),
            };
            let advance = match &**glyph {
                Glyph::Outline(g) => g.advance_width(),
                Glyph::Type3(g) => g.advance_width(),
            };
            // Glyphs are 1000 units high; their advance is in those units.
            let transform = props.transform * glyph.transform();
            let start = transform * Point::ORIGIN;
            let end = transform * Point::new(f64::from(advance.unwrap_or(500.0)), 0.0);
            let top = transform * Point::new(0.0, 1000.0);
            let letter = Letter {
                text,
                x: start.x,
                y: start.y,
                width: end.x - start.x,
                size: start.distance(top),
            };
            if [letter.x, letter.y, letter.width, letter.size]
                .iter()
                .all(|v| v.is_finite())
            {
                self.letters.push(letter);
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

/// A small PDF for tests: pages of 200 × 100 points. Page `n` (from 0) has
/// one red rectangle, 40 × 20 points, with its top left corner at
/// (20 + 50 n, 30).
#[cfg(test)]
pub(crate) fn test_pdf(pages: usize) -> Vec<u8> {
    let mut objects = vec!["<< /Type /Catalog /Pages 2 0 R >>".to_string()];
    let kids: Vec<String> = (0..pages).map(|n| format!("{} 0 R", 3 + 2 * n)).collect();
    objects.push(format!(
        "<< /Type /Pages /Count {pages} /Kids [{}] >>",
        kids.join(" ")
    ));
    for n in 0..pages {
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Resources << >> \
             /Contents {} 0 R >>",
            4 + 2 * n
        ));
        let drawing = format!("1 0 0 rg {} 50 40 20 re f", 20 + 50 * n);
        objects.push(format!(
            "<< /Length {} >>\nstream\n{drawing}\nendstream",
            drawing.len()
        ));
    }
    write_pdf(&objects)
}

/// A PDF for tests with one page per text, set in 10 point Courier (6 points
/// per letter, 12 per line) from a 50 point margin on pages 595 points wide.
#[cfg(test)]
pub(crate) fn text_pdf(pages: &[&str]) -> Vec<u8> {
    let kids: Vec<String> = (0..pages.len())
        .map(|n| format!("{} 0 R", 4 + 2 * n))
        .collect();
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        format!(
            "<< /Type /Pages /Count {} /Kids [{}] >>",
            pages.len(),
            kids.join(" ")
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Courier >>".to_string(),
    ];
    for (n, text) in pages.iter().enumerate() {
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources \
             << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>",
            5 + 2 * n
        ));
        let mut content = "BT /F1 10 Tf 12 TL 50 780 Td".to_string();
        for line in text.lines() {
            let line = line
                .replace('\\', "\\\\")
                .replace('(', "\\(")
                .replace(')', "\\)");
            content.push_str(&format!("\n({line}) Tj T*"));
        }
        content.push_str("\nET");
        objects.push(format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ));
    }
    write_pdf(&objects)
}

#[cfg(test)]
fn write_pdf(objects: &[String]) -> Vec<u8> {
    let mut out = "%PDF-1.4\n".to_string();
    let mut offsets = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.push_str(&format!("{} 0 obj\n{object}\nendobj\n", i + 1));
    }
    let xref = out.len();
    let size = objects.len() + 1;
    out.push_str(&format!("xref\n0 {size}\n0000000000 65535 f \n"));
    for offset in offsets {
        out.push_str(&format!("{offset:010} 00000 n \n"));
    }
    out.push_str(&format!(
        "trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
    ));
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: image::Rgb<u8> = image::Rgb([255, 0, 0]);
    const BLANK: image::Rgb<u8> = image::Rgb([255, 255, 255]);

    #[test]
    fn pages_are_drawn_the_right_way_up_on_white() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("source");
        std::fs::write(&path, test_pdf(2)).unwrap();
        let doc = PdfDocument::open(&path).unwrap();
        assert_eq!(doc.file_name(), "source");
        assert_eq!(doc.page_count(), 2);

        let first = doc.render_page(0).unwrap();
        assert_eq!(first.dimensions(), (600, 300));
        assert_eq!(*first.get_pixel(120, 120), RED);
        assert_eq!(*first.get_pixel(30, 120), BLANK);
        assert_eq!(*first.get_pixel(120, 200), BLANK);
        let second = doc.render_page(1).unwrap();
        assert_eq!(*second.get_pixel(270, 120), RED);
        assert_eq!(*second.get_pixel(120, 120), BLANK);
        assert!(doc.render_page(2).unwrap_err().contains("Page 3"));
    }

    #[test]
    fn broken_files_are_explained() {
        for bytes in [&b""[..], b"hello", b"%PDF-1.4\n%%EOF"] {
            let err = PdfDocument::from_bytes(bytes.to_vec(), "x.pdf".into()).unwrap_err();
            assert!(err.contains("x.pdf"), "{err}");
        }
        let err = PdfDocument::open(Path::new("/does/not/exist.pdf")).unwrap_err();
        assert!(err.contains("exist.pdf"), "{err}");
    }

    #[test]
    fn damaged_files_never_crash() {
        let good = test_pdf(1);
        for cut in (0..good.len()).step_by(7) {
            let mut bytes = good.clone();
            bytes[cut] = b'9';
            for bytes in [good[..cut].to_vec(), bytes] {
                if let Ok(doc) = PdfDocument::from_bytes(bytes, "x".into()) {
                    let _ = doc.render_page(0);
                    let _ = doc.letters();
                }
            }
        }
    }
}
