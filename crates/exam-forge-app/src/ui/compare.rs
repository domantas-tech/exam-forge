//! The compare screen: a question on the left, the matching page of the
//! source PDF on the right.

use std::collections::HashMap;

use eframe::egui::{self, RichText};

use super::{ExamForgeApp, content, good_color, viewer::DrawnPage};
use crate::compare::{self, Risk};
use crate::library::{ExamId, Review};
use crate::practice;

/// Zoom steps of the source page; 1 fits the width of its panel.
const MAX_ZOOM: f32 = 4.0;
const ZOOM_STEP: f32 = 0.25;

/// What the compare screen holds between frames.
#[derive(Debug)]
pub(super) struct CompareState {
    /// Every question of the opened exam, in file order.
    items: Vec<Item>,
    reviews: HashMap<String, Review>,
    /// Index into `items`.
    current: usize,
    /// Go through all questions, not only the risky ones.
    show_all: bool,
    /// The question's text while it is being fixed.
    edit: Option<String>,
    /// Why the fix could not be saved, or another problem.
    errors: Vec<String>,
    zoom: f32,
}

impl Default for CompareState {
    fn default() -> Self {
        CompareState {
            items: Vec::new(),
            reviews: HashMap::new(),
            current: 0,
            show_all: false,
            edit: None,
            errors: Vec::new(),
            zoom: 1.0,
        }
    }
}

#[derive(Debug)]
struct Item {
    id: String,
    risks: Vec<Risk>,
}

impl Item {
    /// "table, picture"
    fn reasons(&self) -> String {
        let labels: Vec<&str> = self.risks.iter().map(|r| r.label()).collect();
        labels.join(", ")
    }
}

impl CompareState {
    pub(super) fn new(exam: &eff::Exam, reviews: HashMap<String, Review>) -> Self {
        let items: Vec<Item> = exam
            .questions()
            .map(|q| Item {
                id: q.id.clone(),
                risks: compare::risks(q),
            })
            .collect();
        CompareState {
            // Nothing risky: go through everything instead.
            show_all: items.iter().all(|i| i.risks.is_empty()),
            items,
            reviews,
            ..CompareState::default()
        }
    }

    fn is_checked(&self, item: &Item) -> bool {
        self.reviews.get(&item.id).is_some_and(|r| r.checked)
    }

    /// Indexes of the questions to go through.
    fn listed(&self) -> Vec<usize> {
        (0..self.items.len())
            .filter(|i| {
                self.show_all
                    || self
                        .items
                        .get(*i)
                        .is_some_and(|item| !item.risks.is_empty())
            })
            .collect()
    }

    /// The next listed question after the current one that is not checked,
    /// starting again from the top if needed.
    fn next_unchecked(&self) -> Option<usize> {
        let listed = self.listed();
        let open = |i: &&usize| {
            self.items
                .get(**i)
                .is_some_and(|item| !self.is_checked(item))
        };
        let later = listed.iter().filter(|i| **i > self.current).find(open);
        later.or_else(|| listed.iter().find(open)).copied()
    }

    /// Checked and total number of listed questions.
    fn progress(&self) -> (usize, usize) {
        let listed = self.listed();
        let checked = listed
            .iter()
            .filter(|i| {
                self.items
                    .get(**i)
                    .is_some_and(|item| self.is_checked(item))
            })
            .count();
        (checked, listed.len())
    }
}

enum CompareAction {
    Back,
    Show(usize),
    ShowAll(bool),
    Page(usize),
    SetChecked(bool),
    Edit,
    SaveEdit,
    CancelEdit,
}

impl ExamForgeApp {
    /// "Compare with source" on the exam's page.
    pub(super) fn compare_entry_ui(&mut self, ui: &mut egui::Ui, id: ExamId) {
        let (checked, total) = self.compare.progress();
        if total == 0 {
            return;
        }
        let mut open = false;
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            open = ui
                .button("Compare with source")
                .on_hover_text(
                    "AIs sometimes swap table cells or reorder statements. See each question \
                     next to the PDF it came from.",
                )
                .clicked();
            let text = format!("{checked} of {total} checked");
            if checked == total {
                ui.colored_label(good_color(ui), text);
            } else {
                ui.weak(text);
            }
        });
        if open {
            self.start_compare(id);
        }
    }

    fn start_compare(&mut self, id: ExamId) {
        self.compare.edit = None;
        self.compare.errors.clear();
        self.viewer.message = None;
        let first = self.compare.listed().first().copied().unwrap_or(0);
        // Carry on where the user left off.
        self.compare.current = 0;
        let start = if self
            .compare
            .listed()
            .first()
            .and_then(|i| self.compare.items.get(*i))
            .is_some_and(|item| self.compare.is_checked(item))
        {
            self.compare.next_unchecked().unwrap_or(first)
        } else {
            first
        };
        self.update_state(|state| state.open_compare(id));
        self.show_question(start);
    }

    fn show_question(&mut self, index: usize) {
        self.compare.current = index;
        self.compare.edit = None;
        self.compare.errors.clear();
        self.show_remembered_page();
    }

    /// Shows the source page remembered for the current question, if it is
    /// in the open PDF. Otherwise the page stays: the next question is
    /// usually on the same page or the one after it.
    pub(super) fn show_remembered_page(&mut self) {
        let compare = &self.compare;
        let page = compare
            .items
            .get(compare.current)
            .and_then(|item| compare.reviews.get(&item.id))
            .and_then(|review| review.page.as_ref())
            .filter(|(name, _)| Some(name.as_str()) == self.viewer.file_name())
            .and_then(|(_, page)| usize::try_from(*page).ok());
        if let Some(page) = page
            && page != self.viewer.page()
        {
            self.viewer.go_to(page);
        }
    }

    /// Stores the current question's page and, if given, its checked mark.
    fn save_review(&mut self, id: ExamId, checked: Option<bool>) {
        let Some(item) = self.compare.items.get(self.compare.current) else {
            return;
        };
        let question = item.id.clone();
        let mut review = self
            .compare
            .reviews
            .get(&question)
            .cloned()
            .unwrap_or_default();
        if let Some(checked) = checked {
            review.checked = checked;
        }
        if let (Some(name), Ok(page)) = (self.viewer.file_name(), u32::try_from(self.viewer.page()))
        {
            review.page = Some((name.to_string(), page));
        }
        let Ok(library) = &mut self.library else {
            return;
        };
        match library.set_review(id, &question, &review) {
            Ok(()) => {
                self.compare.reviews.insert(question, review);
            }
            Err(err) => self.compare.errors = vec![err.to_string()],
        }
    }

    /// Checks and stores the fixed text of the current question.
    fn save_edit(&mut self, id: ExamId) {
        let (Some(item), Some(edited), Ok(library)) = (
            self.compare.items.get(self.compare.current),
            &self.compare.edit,
            &mut self.library,
        ) else {
            return;
        };
        let saved = library
            .text(id)
            .map_err(|err| vec![err.to_string()])
            .and_then(|text| compare::replace_question(&text, &item.id, edited))
            .and_then(|new| {
                library
                    .update_text(id, &new)
                    .map_err(|err| vec![err.to_string()])
            });
        if let Err(errors) = saved {
            self.compare.errors = errors;
            return;
        }
        // Show the exam as it is stored now, on the same question.
        let (current, show_all, zoom) = (
            self.compare.current,
            self.compare.show_all,
            self.compare.zoom,
        );
        if self.load_exam(id) {
            self.compare.current = current;
            self.compare.show_all = show_all || self.compare.show_all;
            self.compare.zoom = zoom;
            // The fix may have removed what made the question risky.
            if !self.compare.listed().contains(&current) {
                self.compare.show_all = true;
            }
            // The new text has not been compared yet.
            let checked = self
                .compare
                .items
                .get(current)
                .is_some_and(|item| self.compare.is_checked(item));
            if checked {
                self.save_review(id, Some(false));
            }
        } else {
            self.compare.errors = self.status.take().into_iter().collect();
        }
    }

    fn start_edit(&mut self, id: ExamId) {
        let (Some(item), Ok(library)) =
            (self.compare.items.get(self.compare.current), &self.library)
        else {
            return;
        };
        self.compare.errors.clear();
        match library.text(id) {
            Ok(text) => self.compare.edit = compare::question_text(&text, &item.id),
            Err(err) => self.compare.errors = vec![err.to_string()],
        }
    }

    pub(super) fn compare_ui(&mut self, ui: &mut egui::Ui, id: ExamId) {
        let mut action = None;
        self.compare_header_ui(ui, &mut action);
        ui.separator();

        egui::Panel::left("compare question")
            .resizable(true)
            .default_size(ui.available_width() * 0.45)
            .size_range(260.0..=ui.available_width() * 0.7)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("compare question", self.compare.current))
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.compare_question_ui(ui, &mut action));
            });
        egui::CentralPanel::default_margins().show(ui, |ui| self.compare_page_ui(ui, &mut action));

        match action {
            Some(CompareAction::Back) => {
                self.compare.edit = None;
                self.update_state(|state| state.open_exam(id));
            }
            Some(CompareAction::Show(index)) => self.show_question(index),
            Some(CompareAction::ShowAll(all)) => {
                self.compare.show_all = all;
                let listed = self.compare.listed();
                if !listed.contains(&self.compare.current) {
                    self.show_question(listed.first().copied().unwrap_or(0));
                }
            }
            Some(CompareAction::Page(page)) => {
                self.viewer.go_to(page);
                self.save_review(id, None);
            }
            Some(CompareAction::SetChecked(checked)) => {
                self.save_review(id, Some(checked));
                if checked
                    && self.compare.errors.is_empty()
                    && let Some(next) = self.compare.next_unchecked()
                {
                    self.show_question(next);
                }
            }
            Some(CompareAction::Edit) => self.start_edit(id),
            Some(CompareAction::SaveEdit) => self.save_edit(id),
            Some(CompareAction::CancelEdit) => {
                self.compare.edit = None;
                self.compare.errors.clear();
            }
            None => {}
        }
    }

    /// Back, the question picker and the progress. Locked while a question
    /// is being fixed, so an unsaved fix cannot get lost.
    fn compare_header_ui(&self, ui: &mut egui::Ui, action: &mut Option<CompareAction>) {
        let compare = &self.compare;
        let listed = compare.listed();
        let position = listed.iter().position(|i| *i == compare.current);
        let editing = compare.edit.is_some();
        ui.add_enabled_ui(!editing, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("‹ Back to exam").clicked() {
                    *action = Some(CompareAction::Back);
                }
                ui.separator();
                let previous = position.and_then(|p| listed.get(p.checked_sub(1)?));
                if ui
                    .add_enabled(previous.is_some(), egui::Button::new("‹ Previous"))
                    .clicked()
                {
                    *action = previous.map(|i| CompareAction::Show(*i));
                }
                let current = compare.items.get(compare.current);
                egui::ComboBox::from_id_salt("compare picker")
                    .selected_text(format!(
                        "Question {}",
                        current.map_or("", |item| item.id.as_str())
                    ))
                    .show_ui(ui, |ui| {
                        for i in &listed {
                            let Some(item) = compare.items.get(*i) else {
                                continue;
                            };
                            let mut text = format!("Question {}", item.id);
                            if !item.risks.is_empty() {
                                text.push_str(&format!(" · {}", item.reasons()));
                            }
                            let mut text = RichText::new(text);
                            if compare.is_checked(item) {
                                text = text.color(good_color(ui));
                            }
                            if ui.selectable_label(*i == compare.current, text).clicked() {
                                *action = Some(CompareAction::Show(*i));
                            }
                        }
                    });
                let next = position.and_then(|p| listed.get(p + 1));
                if ui
                    .add_enabled(next.is_some(), egui::Button::new("Next ›"))
                    .clicked()
                {
                    *action = next.map(|i| CompareAction::Show(*i));
                }
                ui.separator();
                let mut all = compare.show_all;
                let any_risky = compare.items.iter().any(|i| !i.risks.is_empty());
                if ui
                    .add_enabled(any_risky, egui::Checkbox::new(&mut all, "All questions"))
                    .on_hover_text(
                        "Off: only questions with a table, a statement list or a picture, where \
                         mistakes are most likely.",
                    )
                    .changed()
                {
                    *action = Some(CompareAction::ShowAll(all));
                }
                let (checked, total) = compare.progress();
                let text = format!("{checked} of {total} checked");
                if checked == total {
                    ui.colored_label(good_color(ui), text);
                } else {
                    ui.weak(text);
                }
            });
        });
    }

    fn compare_question_ui(&mut self, ui: &mut egui::Ui, action: &mut Option<CompareAction>) {
        let Some(stored) = &self.opened else {
            return;
        };
        let Some(question) = stored.exam.questions().nth(self.compare.current) else {
            ui.label("This exam has no questions.");
            return;
        };
        let checked = self
            .compare
            .items
            .get(self.compare.current)
            .is_some_and(|item| self.compare.is_checked(item));

        if let Some(text) = &mut self.compare.edit {
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Save fix").strong()).clicked() {
                    *action = Some(CompareAction::SaveEdit);
                }
                if ui.button("Cancel").clicked() {
                    *action = Some(CompareAction::CancelEdit);
                }
            });
            errors_ui(ui, &self.compare.errors);
            ui.add_space(6.0);
            ui.add(
                egui::TextEdit::multiline(text)
                    .code_editor()
                    .desired_width(f32::INFINITY),
            );
            return;
        }

        ui.horizontal(|ui| {
            if checked {
                ui.colored_label(good_color(ui), RichText::new("Checked").strong());
                if ui.button("Undo").clicked() {
                    *action = Some(CompareAction::SetChecked(false));
                }
            } else if ui
                .button(RichText::new("Matches the source").strong())
                .on_hover_text("Marks this question as checked and shows the next one.")
                .clicked()
            {
                *action = Some(CompareAction::SetChecked(true));
            }
            let hint = if stored.summary.builtin {
                "The built-in exam cannot be changed."
            } else {
                "Correct a cell or a line of this question."
            };
            if ui
                .add_enabled(!stored.summary.builtin, egui::Button::new("Fix text"))
                .on_hover_text(hint)
                .on_disabled_hover_text(hint)
                .clicked()
            {
                *action = Some(CompareAction::Edit);
            }
        });
        errors_ui(ui, &self.compare.errors);
        ui.add_space(8.0);

        ui.label(RichText::new(format!("Question {}", question.id)).weak());
        ui.add_space(4.0);
        content::content(ui, &question.stem, &self.pictures);
        ui.add_space(8.0);
        ui.label(RichText::new(practice::select_hint(question.select_count())).italics());
        ui.add_space(4.0);
        for option in &question.options {
            let is_answer = question.answer.contains(&option.letter);
            let color = is_answer.then(|| good_color(ui));
            let prefix = format!("{}) ", option.letter);
            let job = content::spans_job(ui, Some(&prefix), &option.text, color);
            ui.add(egui::Label::new(job).wrap());
        }
        ui.add_space(6.0);
        let answer: Vec<String> = question.answer.iter().map(char::to_string).collect();
        ui.label(
            RichText::new(format!("Answer: {}", answer.join(", ")))
                .strong()
                .color(good_color(ui)),
        );
        if let Some(explanation) = &question.explanation {
            ui.add_space(8.0);
            ui.label(RichText::new("Explanation").strong());
            ui.add_space(4.0);
            content::explanation(ui, explanation, &self.pictures);
        }
    }

    fn compare_page_ui(&mut self, ui: &mut egui::Ui, action: &mut Option<CompareAction>) {
        let mut page = None;
        ui.horizontal_wrapped(|ui| {
            page = self.viewer.controls(ui);
            if self.viewer.page_count() > 0 {
                ui.separator();
                let zoom = &mut self.compare.zoom;
                if ui
                    .add_enabled(*zoom > 1.0, egui::Button::new("−"))
                    .on_hover_text("Zoom out")
                    .clicked()
                {
                    *zoom = (*zoom - ZOOM_STEP).max(1.0);
                }
                if ui
                    .add_enabled(*zoom < MAX_ZOOM, egui::Button::new("+"))
                    .on_hover_text("Zoom in")
                    .clicked()
                {
                    *zoom = (*zoom + ZOOM_STEP).min(MAX_ZOOM);
                }
            }
        });
        if let Some(page) = page {
            *action = Some(CompareAction::Page(page));
        }
        match self.viewer.file_name() {
            Some(name) => {
                ui.weak(format!(
                    "{name} — the page is remembered for each question."
                ));
            }
            None => {
                ui.label("Open the PDF that the exam came from.");
            }
        }
        if let Some(message) = &self.viewer.message {
            ui.colored_label(ui.visuals().error_fg_color, message);
        }
        ui.add_space(4.0);

        self.viewer.draw_page(ui.ctx());
        match self.viewer.drawn() {
            Some(Ok(page)) => {
                egui::ScrollArea::both()
                    .id_salt(("compare page", self.viewer.page()))
                    .auto_shrink([false, false])
                    .show(ui, |ui| zoomed_page(ui, page, self.compare.zoom));
            }
            Some(Err(message)) => {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            None => {}
        }
    }
}

/// Draws the page `zoom` times as wide as the panel. It can be dragged
/// around.
fn zoomed_page(ui: &mut egui::Ui, page: &DrawnPage, zoom: f32) {
    let width = ui.available_width() * zoom;
    let height = width * page.image.height() as f32 / page.image.width().max(1) as f32;
    let image =
        egui::Image::from_texture(&page.texture).fit_to_exact_size(egui::vec2(width, height));
    let response = ui
        .add(image.sense(egui::Sense::drag()))
        .on_hover_cursor(egui::CursorIcon::Grab);
    if response.dragged() {
        ui.scroll_with_delta(response.drag_delta());
    }
}

fn errors_ui(ui: &mut egui::Ui, errors: &[String]) {
    for error in errors {
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(error).color(ui.visuals().error_fg_color)).wrap());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Library;
    use crate::state::Screen;

    const EXAM: &str = "@exam-forge 1\ntitle: Compare\nquestion_count: 3\n\
        @question 1\n@stem\ni. One\nii. Two\n@options\na) A\nb) B\n@answer a\n\
        @question 2\n@stem\nPlain\n@options\na) A\nb) B\n@answer a\n\
        @question 3\n@stem\n| X |\n|---|\n| wrong |\n@options\na) A\nb) B\n@answer a\n\
        @end-exam\n";

    fn app() -> (ExamForgeApp, ExamId) {
        let mut library = Library::open_in_memory().unwrap();
        let id = library.insert(EXAM).unwrap();
        let mut app = ExamForgeApp::with_library(Ok(library));
        app.open_exam(id);
        (app, id)
    }

    #[test]
    fn checked_questions_and_pages_are_remembered() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = dir.path().join("source");
        std::fs::write(&pdf, crate::pdf::test_pdf(3)).unwrap();
        let (mut app, id) = app();
        assert_eq!(app.compare.progress(), (0, 2));
        app.start_compare(id);
        assert_eq!(app.state.screen(), Screen::Compare(id));
        app.pdf_chosen(&pdf);

        app.viewer.go_to(2);
        app.save_review(id, Some(true));
        assert_eq!(app.compare.next_unchecked(), Some(2));
        app.show_question(2);
        // No page remembered yet, so the page stays.
        assert_eq!(app.viewer.page(), 2);
        app.viewer.go_to(1);
        app.save_review(id, None);
        app.show_question(0);
        assert_eq!(app.viewer.page(), 2);

        // All of it is still there after opening the exam again, and the
        // screen carries on with the first unchecked question.
        app.open_exam(id);
        assert_eq!(app.compare.progress(), (1, 2));
        app.start_compare(id);
        assert_eq!(app.compare.current, 2);
        assert_eq!(app.viewer.page(), 1);

        // Pages of another PDF are not mixed up with this one.
        let other = dir.path().join("other");
        std::fs::write(&other, crate::pdf::test_pdf(3)).unwrap();
        app.pdf_chosen(&other);
        assert_eq!(app.viewer.page(), 0);
    }

    #[test]
    fn a_fix_is_checked_and_saved() {
        let (mut app, id) = app();
        app.start_compare(id);
        app.show_question(2);
        app.save_review(id, Some(true));
        app.start_edit(id);
        let text = app.compare.edit.clone().unwrap();

        app.compare.edit = Some(text.replace("@answer a", "@answer x"));
        app.save_edit(id);
        assert!(app.compare.edit.is_some(), "the text is kept to correct it");
        assert!(!app.compare.errors.is_empty());

        app.compare.edit = Some(text.replace("wrong", "right"));
        app.save_edit(id);
        assert!(app.compare.edit.is_none() && app.compare.errors.is_empty());
        assert_eq!(app.compare.current, 2);
        assert_eq!(app.state.screen(), Screen::Compare(id));
        app.open_exam(id);
        assert_eq!(app.compare.progress(), (0, 2), "a fix needs a new check");
        app.show_question(2);
        app.start_edit(id);
        assert!(app.compare.edit.as_ref().unwrap().contains("right"));

        // A question that is no longer risky stays on screen.
        app.compare.edit = Some(text.replace("| X |\n|---|\n| wrong |", "Plain"));
        app.save_edit(id);
        assert_eq!(app.compare.current, 2);
        assert!(app.compare.listed().contains(&2));
    }

    #[test]
    fn an_exam_without_risky_questions_lists_all() {
        let text = include_str!("../../../../tests/fixtures/valid-minimal.md");
        let exam = eff::parse_eff(text).exam.unwrap();
        let compare = CompareState::new(&exam, HashMap::new());
        assert_eq!(compare.progress(), (0, 1));
        assert_eq!(compare.next_unchecked(), Some(0));
    }
}
