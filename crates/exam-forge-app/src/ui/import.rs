//! The import screen: paste an AI reply or open an exam file, see what is
//! wrong with it, and add it to the library.

use eframe::egui::{self, RichText};

use super::{ExamForgeApp, good_color, plural, stats_line, storage_error_ui};
use crate::import::{Problem, Review};
use crate::state::Screen;

/// Height of the text box.
const TEXT_HEIGHT: f32 = 220.0;

/// Most problems listed, so a badly broken paste stays readable.
const MAX_PROBLEMS_SHOWN: usize = 50;

impl ExamForgeApp {
    pub(super) fn import_ui(&mut self, ui: &mut egui::Ui) {
        if let Err(message) = &self.library {
            storage_error_ui(ui, message);
            return;
        }

        ui.heading("Import");
        ui.add(
            egui::Label::new(
                RichText::new(
                    "Copy the AI's whole reply and paste it here. Text around the exam is \
                     ignored. If the reply came in parts, paste them one after another.",
                )
                .weak(),
            )
            .wrap(),
        );
        ui.add_space(8.0);

        let edited = egui::ScrollArea::vertical()
            .id_salt("import_text")
            .max_height(TEXT_HEIGHT)
            .show(ui, |ui| {
                ui.add_sized(
                    [ui.available_width(), TEXT_HEIGHT],
                    egui::TextEdit::multiline(&mut self.import.text)
                        .code_editor()
                        .hint_text("Click here and press Ctrl+V (Cmd+V on a Mac)"),
                )
                .changed()
            })
            .inner;
        if edited {
            self.import.text_changed();
        }
        ui.add_space(6.0);

        let has_text = !self.import.text.trim().is_empty();
        let has_anything =
            has_text || self.import.review().is_some() || self.import.message().is_some();
        ui.horizontal(|ui| {
            let check = egui::Button::new(RichText::new("Check exam").size(16.0));
            if ui.add_enabled(has_text, check).clicked() {
                self.import.check_text();
            }
            if ui
                .button("Open file…")
                .on_hover_text(
                    "Open an exam saved as a .md, .zip or .pdf file. You can also drop it here.",
                )
                .clicked()
            {
                self.choose_file = true;
            }
            if ui
                .add_enabled(has_anything, egui::Button::new("Clear"))
                .clicked()
            {
                self.import.clear();
            }
        });
        ui.add_space(12.0);

        if let Some(message) = self.import.message() {
            ui.add(
                egui::Label::new(RichText::new(message).color(ui.visuals().error_fg_color)).wrap(),
            );
        }
        let mut add = false;
        if let Some(review) = self.import.review() {
            let same_title = review
                .ready
                .as_ref()
                .is_some_and(|r| self.exams.iter().any(|e| e.title == r.exam.title));
            add = review_ui(ui, review, same_title);
        }
        if add {
            self.add_imported();
        }
    }

    /// Saves the checked exam and shows it.
    pub(super) fn add_imported(&mut self) {
        let Some(ready) = self.import.review().and_then(|r| r.ready.as_ref()) else {
            return;
        };
        let Ok(library) = &mut self.library else {
            return;
        };
        match library.insert_with_pictures(&ready.eff_text, &ready.pictures) {
            Ok(id) => {
                self.import.clear();
                self.refresh();
                self.open_exam(id);
            }
            Err(err) => self.import.set_message(err.to_string()),
        }
    }

    /// Opens the file dialog when asked for, and accepts dropped files while
    /// the import screen is shown.
    pub(super) fn handle_import_files(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let choose = std::mem::take(&mut self.choose_file);
        if self.state.screen() != Screen::Import || self.library.is_err() {
            return;
        }
        let dropped = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
        let path = dropped.or_else(|| {
            choose.then(|| {
                rfd::FileDialog::new()
                    .set_title("Open an exam")
                    .add_filter("Exam files", &["md", "txt", "zip", "pdf"])
                    .add_filter("All files", &["*"])
                    .set_parent(frame)
                    .pick_file()
            })?
        });
        if let Some(path) = path {
            self.import.open_file(&path);
            ctx.request_repaint();
        }
    }
}

/// Shows the result of a check. Returns true when "Add to library" was
/// clicked.
fn review_ui(ui: &mut egui::Ui, review: &Review, same_title: bool) -> bool {
    if let Some(name) = &review.file_name {
        ui.weak(format!("File: {name}"));
        ui.add_space(4.0);
    }

    let mut add = false;
    if let Some(ready) = &review.ready {
        let exam = &ready.exam;
        ui.label(
            RichText::new("This exam is ready to add")
                .strong()
                .size(16.0)
                .color(good_color(ui)),
        );
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(&exam.title).strong()).wrap());
        ui.label(stats_line(
            exam.question_count,
            exam.time_limit_minutes,
            exam.pass_percent,
        ));
        let total = crate::pictures::slots(exam).len();
        let included = ready.pictures.len();
        if included > 0 {
            ui.label(format!(
                "{included} of {total} {} included.",
                plural(total, "picture")
            ));
        }
        let missing = total.saturating_sub(included);
        if missing > 0 {
            ui.label(format!(
                "{missing} {} missing: you can add {} from the source PDF after adding the exam.",
                plural(missing, "picture"),
                if missing == 1 { "it" } else { "them" }
            ));
        }
        if same_title {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "Your library already has an exam with this title. Adding this one keeps both.",
            );
        }
        ui.add_space(6.0);
        add = ui
            .button(RichText::new("Add to library").size(16.0))
            .clicked();
    } else {
        let n = review.errors.len();
        ui.label(
            RichText::new(format!(
                "This exam has {n} {} and cannot be added yet",
                plural(n, "error")
            ))
            .strong()
            .size(16.0)
            .color(ui.visuals().error_fg_color),
        );
        ui.add(
            egui::Label::new("Fix the text and check it again, or ask the AI to correct it.")
                .wrap(),
        );
        if review.from_pdf {
            ui.add(
                egui::Label::new(
                    "Reading text from a PDF can go wrong. Pasting the AI's reply works better.",
                )
                .wrap(),
            );
        }
        problems_ui(ui, &review.errors);
    }

    if !review.warnings.is_empty() {
        let n = review.warnings.len();
        ui.add_space(12.0);
        ui.label(
            RichText::new(format!("{n} {}", plural(n, "warning")))
                .strong()
                .color(ui.visuals().warn_fg_color),
        );
        problems_ui(ui, &review.warnings);
    }
    add
}

fn problems_ui(ui: &mut egui::Ui, problems: &[Problem]) {
    for problem in problems.iter().take(MAX_PROBLEMS_SHOWN) {
        ui.add_space(6.0);
        ui.add(egui::Label::new(&problem.message).wrap());
        if let Some(excerpt) = &problem.excerpt {
            ui.add(egui::Label::new(RichText::new(excerpt).monospace().weak()).wrap());
        }
    }
    if let Some(more) = problems
        .len()
        .checked_sub(MAX_PROBLEMS_SHOWN)
        .filter(|n| *n > 0)
    {
        ui.add_space(6.0);
        ui.weak(format!("… and {more} more"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Library;
    use crate::state::NavItem;

    #[test]
    fn a_checked_exam_is_added_and_opened() {
        let mut app = ExamForgeApp::with_library(Ok(Library::open_in_memory().unwrap()));
        app.update_state(|state| state.request_navigate(NavItem::Import));
        app.import.text =
            include_str!("../../../../tests/fixtures/valid-pasted-cut-off.md").to_string();

        // Nothing is saved before the user adds it.
        app.add_imported();
        app.import.check_text();
        assert_eq!(app.exams.len(), 1);

        app.add_imported();
        assert_eq!(app.exams.len(), 2);
        let opened = app.opened.as_ref().unwrap();
        assert_eq!(opened.summary.title, "Pasted exam");
        assert_eq!(app.state.screen(), Screen::ExamDetail(opened.summary.id));
        assert!(app.import.text.is_empty() && app.import.review().is_none());
    }

    #[test]
    fn an_exam_with_errors_is_not_added() {
        let mut app = ExamForgeApp::with_library(Ok(Library::open_in_memory().unwrap()));
        app.import.text =
            include_str!("../../../../tests/fixtures/invalid-pasted-duplicate.md").to_string();
        app.import.check_text();
        app.add_imported();
        assert_eq!(app.exams.len(), 1);
        assert!(!app.import.review().unwrap().errors.is_empty());
    }
}
