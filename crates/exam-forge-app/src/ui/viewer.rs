//! The PDF viewer shared by the crop tool and the compare screen. The PDF
//! stays open, on the same page, while the user moves between them.

use std::path::Path;

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use image::RgbImage;

use super::ExamForgeApp;
use crate::pdf::PdfDocument;
use crate::pictures;
use crate::state::Screen;

#[derive(Default)]
pub(super) struct PdfViewer {
    document: Option<PdfDocument>,
    /// Shown page, counted from 0.
    page: usize,
    /// The drawn page, or why it could not be drawn. `None` until drawn.
    drawn: Option<Result<DrawnPage, String>>,
    /// Open the PDF file dialog after this frame.
    pub(super) choose_pdf: bool,
    /// Something went wrong, for the user.
    pub(super) message: Option<String>,
}

pub(super) struct DrawnPage {
    pub(super) image: RgbImage,
    pub(super) texture: TextureHandle,
}

impl std::fmt::Debug for PdfViewer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PdfViewer")
            .field("document", &self.document)
            .field("page", &self.page)
            .finish_non_exhaustive()
    }
}

impl PdfViewer {
    pub(super) fn open_pdf(&mut self, path: &Path) {
        match PdfDocument::open(path) {
            Ok(document) => {
                self.document = Some(document);
                self.go_to(0);
            }
            Err(message) => self.message = Some(message),
        }
    }

    /// Shows a page (counted from 0), or the last one if there are fewer.
    pub(super) fn go_to(&mut self, page: usize) {
        let last = self.page_count().saturating_sub(1);
        self.page = page.min(last);
        self.drawn = None;
        self.message = None;
    }

    pub(super) fn page(&self) -> usize {
        self.page
    }

    pub(super) fn page_count(&self) -> usize {
        self.document.as_ref().map_or(0, PdfDocument::page_count)
    }

    pub(super) fn file_name(&self) -> Option<&str> {
        self.document.as_ref().map(PdfDocument::file_name)
    }

    pub(super) fn drawn(&self) -> Option<&Result<DrawnPage, String>> {
        self.drawn.as_ref()
    }

    /// Draws the current page if that has not been done yet.
    pub(super) fn draw_page(&mut self, ctx: &egui::Context) {
        if self.drawn.is_some() {
            return;
        }
        let Some(document) = &self.document else {
            return;
        };
        self.drawn = Some(document.render_page(self.page).map(|image| {
            let side = max_texture_side(ctx);
            let texture = if image.width().max(image.height()) > side {
                load_texture(ctx, "pdf page", &pictures::fit(image.clone(), side))
            } else {
                load_texture(ctx, "pdf page", &image)
            };
            DrawnPage { image, texture }
        }));
    }

    /// The page buttons and "Open PDF". Returns the page to go to, if one
    /// was asked for.
    pub(super) fn controls(&mut self, ui: &mut egui::Ui) -> Option<usize> {
        let mut target = None;
        let pages = self.page_count();
        if pages > 0 {
            let page = self.page;
            if ui.add_enabled(page > 0, egui::Button::new("‹")).clicked() {
                target = Some(page.saturating_sub(1));
            }
            ui.label("Page");
            let mut number = page + 1;
            let response = ui
                .add(egui::DragValue::new(&mut number).range(1..=pages))
                .on_hover_text("Click and type a page number.");
            if response.changed() && number != page + 1 {
                target = Some(number.saturating_sub(1));
            }
            ui.label(format!("of {pages}"));
            if ui
                .add_enabled(page + 1 < pages, egui::Button::new("›"))
                .clicked()
            {
                target = Some(page + 1);
            }
            ui.separator();
        }
        let label = if pages > 0 {
            "Other PDF…"
        } else {
            "Open PDF…"
        };
        if ui.button(label).clicked() {
            self.choose_pdf = true;
        }
        target
    }
}

pub(super) fn max_texture_side(ctx: &egui::Context) -> u32 {
    u32::try_from(ctx.input(|i| i.max_texture_side)).unwrap_or(u32::MAX)
}

pub(super) fn load_texture(ctx: &egui::Context, name: &str, picture: &RgbImage) -> TextureHandle {
    let size = [picture.width() as usize, picture.height() as usize];
    let options = TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
    ctx.load_texture(name, ColorImage::from_rgb(size, picture.as_raw()), options)
}

impl ExamForgeApp {
    /// Opens the PDF file dialog when it was asked for.
    pub(super) fn handle_pdf_dialog(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let uses_pdf = matches!(
            self.state.screen(),
            Screen::CropPicture(_) | Screen::Compare(_)
        );
        if !std::mem::take(&mut self.viewer.choose_pdf) || !uses_pdf {
            return;
        }
        let path = rfd::FileDialog::new()
            .set_title("Open the source PDF")
            .add_filter("PDF files", &["pdf"])
            .set_parent(frame)
            .pick_file();
        if let Some(path) = path {
            self.pdf_chosen(&path);
        }
        ctx.request_repaint();
    }

    pub(super) fn pdf_chosen(&mut self, path: &Path) {
        self.viewer.open_pdf(path);
        self.crop.selection = None;
        if matches!(self.state.screen(), Screen::Compare(_)) {
            self.show_remembered_page();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bad_pdf_keeps_the_open_one() {
        let dir = tempfile::tempdir().unwrap();
        let good = dir.path().join("good");
        std::fs::write(&good, crate::pdf::test_pdf(1)).unwrap();
        let bad = dir.path().join("bad");
        std::fs::write(&bad, b"nonsense").unwrap();
        let mut viewer = PdfViewer::default();
        viewer.open_pdf(&good);
        viewer.open_pdf(&bad);
        assert!(viewer.message.as_ref().unwrap().contains("bad"));
        assert_eq!(viewer.page_count(), 1);
        assert_eq!(viewer.file_name(), Some("good"));
    }
}
