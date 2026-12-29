//! Pictures: the list on the exam's page, the tool that crops them from the
//! source PDF, and drawing them in questions.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;

use eframe::egui::{self, Color32, ColorImage, RichText, TextureHandle, TextureOptions};
use image::RgbImage;

use super::{ExamForgeApp, good_color};
use crate::library::ExamId;
use crate::pdf::{PdfDocument, RENDER_SCALE};
use crate::pictures::{self, PictureSlot, Selection};
use crate::state::Screen;

/// On-screen points per PDF point for a picture shown in a question, so
/// labels come out a little larger than normal text in the PDF.
const PICTURE_ZOOM: f32 = 1.4;

/// Longest description shown in the picture list, in characters.
const MAX_DESCRIPTION_CHARS: usize = 140;

/// The pictures of the opened exam. Pictures are decoded when first shown.
#[derive(Default)]
pub(super) struct Pictures {
    slots: Vec<PictureSlot>,
    data: HashMap<String, Vec<u8>>,
    /// `None` for a picture that could not be decoded.
    textures: RefCell<HashMap<String, Option<TextureHandle>>>,
}

impl std::fmt::Debug for Pictures {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pictures")
            .field("slots", &self.slots)
            .field("added", &self.data.keys())
            .finish_non_exhaustive()
    }
}

impl Pictures {
    pub(super) fn new(exam: &eff::Exam, stored: Vec<(String, Vec<u8>)>) -> Self {
        Pictures {
            slots: pictures::slots(exam),
            data: stored.into_iter().collect(),
            textures: RefCell::default(),
        }
    }

    fn has(&self, path: &str) -> bool {
        self.data.contains_key(path)
    }

    fn set(&mut self, path: &str, data: Option<Vec<u8>>) {
        self.textures.borrow_mut().remove(path);
        match data {
            Some(data) => self.data.insert(path.to_string(), data),
            None => self.data.remove(path),
        };
    }

    /// Draws a picture, at most as wide as the space there is. Returns false
    /// when it was not added or is damaged; the caller then shows the
    /// description.
    pub(super) fn show(&self, ui: &mut egui::Ui, path: &str, description: &str) -> bool {
        let Some(data) = self.data.get(path) else {
            return false;
        };
        let mut textures = self.textures.borrow_mut();
        let texture = textures.entry(path.to_string()).or_insert_with(|| {
            pictures::decode(data, max_texture_side(ui.ctx()))
                .map(|picture| load_texture(ui.ctx(), path, &picture))
        });
        let Some(texture) = texture else {
            return false;
        };
        let natural = texture.resolution_vec2() * (PICTURE_ZOOM / RENDER_SCALE);
        let scale = (ui.available_width() / natural.x).min(1.0);
        ui.add(
            egui::Image::from_texture(&*texture)
                .fit_to_exact_size(natural * scale)
                .alt_text(description),
        );
        true
    }
}

fn max_texture_side(ctx: &egui::Context) -> u32 {
    u32::try_from(ctx.input(|i| i.max_texture_side)).unwrap_or(u32::MAX)
}

fn load_texture(ctx: &egui::Context, name: &str, picture: &RgbImage) -> TextureHandle {
    let size = [picture.width() as usize, picture.height() as usize];
    let options = TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
    ctx.load_texture(name, ColorImage::from_rgb(size, picture.as_raw()), options)
}

/// The crop tool. The PDF stays open between pictures, on the same page.
#[derive(Default)]
pub(super) struct CropTool {
    document: Option<PdfDocument>,
    /// Shown page, counted from 0.
    page: usize,
    /// The drawn page, or why it could not be drawn. `None` until drawn.
    drawn: Option<Result<DrawnPage, String>>,
    selection: Option<Selection>,
    /// The picture to crop.
    target: Option<PictureSlot>,
    /// Open the PDF file dialog after this frame.
    choose_pdf: bool,
    message: Option<String>,
}

struct DrawnPage {
    image: RgbImage,
    texture: TextureHandle,
}

impl std::fmt::Debug for CropTool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CropTool")
            .field("document", &self.document)
            .field("page", &self.page)
            .field("selection", &self.selection)
            .field("target", &self.target)
            .finish_non_exhaustive()
    }
}

impl CropTool {
    fn open_pdf(&mut self, path: &Path) {
        match PdfDocument::open(path) {
            Ok(document) => {
                self.document = Some(document);
                self.go_to(0);
            }
            Err(message) => self.message = Some(message),
        }
    }

    /// Shows a page (counted from 0), or the last one if there are fewer.
    fn go_to(&mut self, page: usize) {
        let last = self.page_count().saturating_sub(1);
        self.page = page.min(last);
        self.drawn = None;
        self.selection = None;
        self.message = None;
    }

    fn page_count(&self) -> usize {
        self.document.as_ref().map_or(0, PdfDocument::page_count)
    }

    /// Draws the current page if that has not been done yet.
    fn draw_page(&mut self, ctx: &egui::Context) {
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

    fn can_save(&self) -> bool {
        match (&self.drawn, self.selection) {
            (Some(Ok(page)), Some(selection)) => selection.is_big_enough(&page.image),
            _ => false,
        }
    }
}

enum CropAction {
    Page(usize),
    ChoosePdf,
    Save,
    Cancel,
}

impl ExamForgeApp {
    /// The picture list on the exam's page. Shows nothing for an exam
    /// without pictures.
    pub(super) fn pictures_ui(&mut self, ui: &mut egui::Ui, id: ExamId) {
        let total = self.pictures.slots.len();
        if total == 0 {
            return;
        }
        let added = self
            .pictures
            .slots
            .iter()
            .filter(|s| self.pictures.has(&s.path))
            .count();

        ui.add_space(20.0);
        ui.label(RichText::new(format!("Pictures — {added} of {total} added")).strong());
        ui.add(
            egui::Label::new(
                RichText::new(
                    "Cut them out of the source PDF. Until then, questions show the text \
                     description.",
                )
                .weak(),
            )
            .wrap(),
        );
        ui.add_space(6.0);

        let mut crop = None;
        let mut remove = None;
        for slot in &self.pictures.slots {
            let has = self.pictures.has(&slot.path);
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(slot.questions_label()).strong());
                    if has {
                        ui.colored_label(good_color(ui), "Added");
                    } else {
                        ui.colored_label(ui.visuals().warn_fg_color, "Missing");
                    }
                    ui.weak(&slot.path);
                });
                ui.add(egui::Label::new(shorten(&slot.description)).wrap())
                    .on_hover_text(&slot.description);
                ui.horizontal(|ui| {
                    let label = if has { "Crop again" } else { "Add from PDF…" };
                    if ui.button(label).clicked() {
                        crop = Some(slot.clone());
                    }
                    if has && ui.button("Remove").clicked() {
                        remove = Some(slot.path.clone());
                    }
                });
            });
            ui.add_space(6.0);
        }

        if let Some(slot) = crop {
            self.start_crop(id, slot);
        }
        if let Some(path) = remove {
            self.store_picture(id, &path, None);
        }
    }

    fn start_crop(&mut self, id: ExamId, slot: PictureSlot) {
        self.crop.target = Some(slot);
        self.crop.selection = None;
        self.crop.message = None;
        self.crop.choose_pdf = self.crop.document.is_none();
        self.update_state(|state| state.open_crop(id));
    }

    /// Saves a picture (or removes it, for `None`) in the library and in the
    /// opened exam. Returns false, with a message, if that failed.
    fn store_picture(&mut self, id: ExamId, path: &str, data: Option<Vec<u8>>) -> bool {
        let Ok(library) = &mut self.library else {
            return false;
        };
        let result = match &data {
            Some(data) => library.set_picture(id, path, data),
            None => library.remove_picture(id, path),
        };
        match result {
            Ok(()) => {
                self.pictures.set(path, data);
                true
            }
            Err(err) => {
                self.status = Some(err.to_string());
                false
            }
        }
    }

    /// Crops the selection, stores it and goes back to the exam's page.
    fn save_crop(&mut self, id: ExamId) {
        let (Some(target), Some(Ok(page)), Some(selection)) =
            (&self.crop.target, &self.crop.drawn, self.crop.selection)
        else {
            return;
        };
        let path = target.path.clone();
        match pictures::crop(&page.image, selection, &path) {
            Ok(data) => {
                if self.store_picture(id, &path, Some(data)) {
                    self.crop.selection = None;
                    self.update_state(|state| state.open_exam(id));
                } else {
                    self.crop.message = self.status.take();
                }
            }
            Err(message) => self.crop.message = Some(message),
        }
    }

    pub(super) fn crop_ui(&mut self, ui: &mut egui::Ui, id: ExamId) {
        let mut action = None;
        let pages = self.crop.page_count();

        if let Some(target) = &self.crop.target {
            ui.heading(format!("Picture for {}", target.questions_label()));
            ui.add(egui::Label::new(RichText::new(shorten(&target.description)).weak()).wrap())
                .on_hover_text(&target.description);
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let save = egui::Button::new(RichText::new("Save picture").strong());
            if ui.add_enabled(self.crop.can_save(), save).clicked() {
                action = Some(CropAction::Save);
            }
            if ui.button("Cancel").clicked() {
                action = Some(CropAction::Cancel);
            }
            ui.separator();
            if pages > 0 {
                let page = self.crop.page;
                if ui.add_enabled(page > 0, egui::Button::new("‹")).clicked() {
                    action = Some(CropAction::Page(page.saturating_sub(1)));
                }
                ui.label("Page");
                let mut number = page + 1;
                let response = ui
                    .add(egui::DragValue::new(&mut number).range(1..=pages))
                    .on_hover_text("Click and type a page number.");
                if response.changed() && number != page + 1 {
                    action = Some(CropAction::Page(number.saturating_sub(1)));
                }
                ui.label(format!("of {pages}"));
                if ui
                    .add_enabled(page + 1 < pages, egui::Button::new("›"))
                    .clicked()
                {
                    action = Some(CropAction::Page(page + 1));
                }
                ui.separator();
            }
            let label = if pages > 0 {
                "Other PDF…"
            } else {
                "Open PDF…"
            };
            if ui.button(label).clicked() {
                action = Some(CropAction::ChoosePdf);
            }
        });
        if let Some(document) = &self.crop.document {
            ui.weak(format!(
                "{} — drag a rectangle around the picture, then click Save picture.",
                document.file_name()
            ));
        } else {
            ui.label("Open the PDF that the exam came from.");
        }
        if let Some(message) = &self.crop.message {
            ui.colored_label(ui.visuals().error_fg_color, message);
        }
        ui.add_space(6.0);

        self.crop.draw_page(ui.ctx());
        match &self.crop.drawn {
            Some(Ok(page)) => {
                // A new scroll position for every page.
                egui::ScrollArea::vertical()
                    .id_salt(("pdf page", self.crop.page))
                    .auto_shrink([false, false])
                    .show(ui, |ui| page_ui(ui, page, &mut self.crop.selection));
            }
            Some(Err(message)) => {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            None => {}
        }

        match action {
            Some(CropAction::Page(page)) => self.crop.go_to(page),
            Some(CropAction::ChoosePdf) => self.crop.choose_pdf = true,
            Some(CropAction::Save) => self.save_crop(id),
            Some(CropAction::Cancel) => {
                self.crop.selection = None;
                self.update_state(|state| state.open_exam(id));
            }
            None => {}
        }
    }

    /// Opens the PDF file dialog when it was asked for.
    pub(super) fn handle_pdf_dialog(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if !std::mem::take(&mut self.crop.choose_pdf)
            || !matches!(self.state.screen(), Screen::CropPicture(_))
        {
            return;
        }
        let path = rfd::FileDialog::new()
            .set_title("Open the source PDF")
            .add_filter("PDF files", &["pdf"])
            .set_parent(frame)
            .pick_file();
        if let Some(path) = path {
            self.crop.open_pdf(&path);
        }
        ctx.request_repaint();
    }
}

/// Draws the page as wide as the panel, lets the user drag a rectangle on
/// it, and shades everything outside the rectangle.
fn page_ui(ui: &mut egui::Ui, page: &DrawnPage, selection: &mut Option<Selection>) {
    let width = ui.available_width();
    let height = width * page.image.height() as f32 / page.image.width().max(1) as f32;
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click_and_drag());
    let response = response.on_hover_cursor(egui::CursorIcon::Crosshair);
    let full = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
    ui.painter()
        .image(page.texture.id(), rect, full, Color32::WHITE);

    let to_page = |pos: egui::Pos2| {
        let at = (pos - rect.min) / rect.size();
        (at.x.clamp(0.0, 1.0), at.y.clamp(0.0, 1.0))
    };
    if response.clicked() {
        *selection = None;
    }
    if response.drag_started_by(egui::PointerButton::Primary)
        && let Some(origin) = ui.input(|i| i.pointer.press_origin())
    {
        let from = to_page(origin);
        *selection = Some(Selection { from, to: from });
    }
    if response.dragged_by(egui::PointerButton::Primary)
        && let (Some(pos), Some(selection)) = (response.interact_pointer_pos(), selection.as_mut())
    {
        selection.to = to_page(pos);
    }

    if let Some(selection) = selection {
        let on_screen = |(x, y): (f32, f32)| rect.min + egui::vec2(x, y) * rect.size();
        let chosen = egui::Rect::from_two_pos(on_screen(selection.from), on_screen(selection.to));
        let shade = Color32::from_black_alpha(90);
        for part in [
            egui::Rect::from_min_max(rect.min, egui::pos2(rect.max.x, chosen.min.y)),
            egui::Rect::from_min_max(egui::pos2(rect.min.x, chosen.max.y), rect.max),
            egui::Rect::from_min_max(egui::pos2(rect.min.x, chosen.min.y), chosen.left_bottom()),
            egui::Rect::from_min_max(chosen.right_top(), egui::pos2(rect.max.x, chosen.max.y)),
        ] {
            ui.painter().rect_filled(part, 0.0, shade);
        }
        ui.painter().rect_stroke(
            chosen,
            0.0,
            egui::Stroke::new(2.0, Color32::from_rgb(0x1e, 0x88, 0xe5)),
            egui::StrokeKind::Outside,
        );
    }
}

fn shorten(text: &str) -> String {
    if text.chars().count() <= MAX_DESCRIPTION_CHARS {
        return text.to_string();
    }
    let start: String = text.chars().take(MAX_DESCRIPTION_CHARS).collect();
    format!("{}…", start.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Library;

    #[test]
    fn a_picture_is_cropped_stored_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = dir.path().join("source");
        std::fs::write(&pdf, crate::pdf::test_pdf(2)).unwrap();

        let mut app = ExamForgeApp::with_library(Ok(Library::open_in_memory().unwrap()));
        let id = app.exams[0].id;
        app.open_exam(id);
        let slot = app.pictures.slots[0].clone();
        assert!(!app.pictures.has(&slot.path));

        // Without an open PDF, the crop tool asks for one.
        app.start_crop(id, slot.clone());
        assert_eq!(app.state.screen(), Screen::CropPicture(id));
        assert!(std::mem::take(&mut app.crop.choose_pdf));
        app.crop.open_pdf(&pdf);
        app.crop.go_to(9);
        assert_eq!(app.crop.page, 1);
        app.crop.draw_page(&egui::Context::default());
        assert!(!app.crop.can_save());
        app.save_crop(id);
        assert_eq!(app.state.screen(), Screen::CropPicture(id));

        // The red rectangle on page 2.
        app.crop.selection = Some(Selection {
            from: (0.35, 0.3),
            to: (0.55, 0.5),
        });
        assert!(app.crop.can_save());
        app.save_crop(id);
        assert_eq!(app.state.screen(), Screen::ExamDetail(id));

        // Still there after opening the exam again.
        app.open_exam(id);
        let picture = pictures::decode(&app.pictures.data[&slot.path], 5000).unwrap();
        assert_eq!(picture.dimensions(), (120, 60));
        assert_eq!(*picture.get_pixel(60, 30), image::Rgb([255, 0, 0]));

        // The next picture reuses the open PDF.
        app.start_crop(id, slot.clone());
        assert!(!app.crop.choose_pdf);
        assert_eq!(app.crop.page, 1);

        app.store_picture(id, &slot.path, None);
        app.open_exam(id);
        assert!(!app.pictures.has(&slot.path));
    }

    #[test]
    fn a_bad_pdf_keeps_the_open_one() {
        let dir = tempfile::tempdir().unwrap();
        let good = dir.path().join("good");
        std::fs::write(&good, crate::pdf::test_pdf(1)).unwrap();
        let bad = dir.path().join("bad");
        std::fs::write(&bad, b"nonsense").unwrap();
        let mut crop = CropTool::default();
        crop.open_pdf(&good);
        crop.open_pdf(&bad);
        assert!(crop.message.as_ref().unwrap().contains("bad"));
        assert_eq!(crop.page_count(), 1);
    }

    #[test]
    fn long_descriptions_are_shortened() {
        assert_eq!(shorten("short"), "short");
        let long = shorten(&"é".repeat(MAX_DESCRIPTION_CHARS + 1));
        assert_eq!(long.chars().count(), MAX_DESCRIPTION_CHARS + 1);
        assert!(long.ends_with('…'));
    }
}
