//! egui/eframe rendering of the app state.
//!
//! This layer only draws and forwards clicks: navigation lives in
//! [`crate::state`], storage in [`crate::library`] and practice logic in
//! [`crate::practice`].

mod content;

use eframe::egui::{self, Color32, RichText};

use crate::library::{ExamId, ExamSummary, Library, StoredExam};
use crate::practice::{PracticeSession, QuestionResult};
use crate::state::{APP_NAME, APP_TAGLINE, APP_VERSION, AppState, NavItem, Screen};

/// Width of the side menu, including margins.
const NAV_WIDTH: f32 = 200.0;

/// Widest the main content gets, so long lines stay readable.
const CONTENT_MAX_WIDTH: f32 = 760.0;

/// Non-ASCII characters the UI itself writes. egui's default fonts have
/// no emoji or arrows, so the UI sticks to these (checked by a test).
#[cfg(test)]
const UI_SYMBOLS: &[&str] = &["•", "·", "—", "‹", "›", "®", "©"];

/// Something the user clicked on the practice screen.
enum PracticeAction {
    Toggle(char),
    Check,
    Previous,
    Next,
    Finish,
}

/// The eframe application.
#[derive(Debug)]
pub struct ExamForgeApp {
    state: AppState,
    /// The library, or a user-facing message if it could not be opened.
    library: Result<Library, String>,
    /// Exams shown on the library screen.
    exams: Vec<ExamSummary>,
    /// The exam shown on the detail screen and used for practice.
    opened: Option<StoredExam>,
    /// An exam waiting for the user to confirm deletion.
    pending_delete: Option<ExamId>,
    /// A one-line message shown above the library list.
    status: Option<String>,
}

impl ExamForgeApp {
    /// Create the app. Called once by eframe before the first frame.
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let library = Library::default_path()
            .and_then(|path| Library::open(&path))
            .map_err(|err| err.to_string());
        Self::with_library(library)
    }

    fn with_library(library: Result<Library, String>) -> Self {
        let mut app = ExamForgeApp {
            state: AppState::default(),
            library,
            exams: Vec::new(),
            opened: None,
            pending_delete: None,
            status: None,
        };
        if app.library.is_err() {
            app.state.storage_failed();
        } else {
            app.refresh();
        }
        app
    }

    /// Reloads the exam list from the library.
    fn refresh(&mut self) {
        if let Ok(library) = &self.library {
            match library.list() {
                Ok(exams) => self.exams = exams,
                Err(err) => {
                    self.exams.clear();
                    self.status = Some(err.to_string());
                }
            }
        }
    }

    fn nav_ui(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        ui.heading(RichText::new(APP_NAME).strong());
        ui.add_space(12.0);

        let active = self.state.active_nav();
        for item in NavItem::ALL {
            let text = RichText::new(item.label()).size(16.0);
            let response = ui
                .add_sized(
                    [ui.available_width(), 32.0],
                    egui::Button::selectable(item == active, text),
                )
                .on_hover_text(item.description());
            if response.clicked() {
                self.pending_delete = None;
                self.status = None;
                self.state.navigate(item);
            }
        }

        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(4.0);
            ui.small(format!("Version {APP_VERSION}"));
        });
    }

    fn library_ui(&mut self, ui: &mut egui::Ui) {
        if let Err(message) = &self.library {
            storage_error_ui(ui, message);
            return;
        }

        ui.heading("Library");
        ui.weak("Your exams. Open one to see its details and start practising.");
        ui.add_space(8.0);

        if let Some(status) = &self.status {
            ui.colored_label(ui.visuals().warn_fg_color, status);
            ui.add_space(8.0);
        }

        if self.exams.is_empty() {
            ui.label("No exams yet. Use Import to add one.");
            return;
        }

        let mut open = None;
        let mut delete = None;
        let mut confirm_delete = None;
        let mut cancel_delete = false;
        for exam in &self.exams {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&exam.title).strong().size(16.0));
                    if exam.builtin {
                        ui.label(
                            RichText::new(" Built-in ")
                                .small()
                                .background_color(ui.visuals().selection.bg_fill)
                                .color(ui.visuals().selection.stroke.color),
                        );
                    }
                });
                ui.label(stats_line(
                    exam.question_count,
                    exam.time_limit_minutes,
                    exam.pass_percent,
                ));
                if let Some(source) = exam.source.as_deref().and_then(|s| s.lines().next()) {
                    ui.add(egui::Label::new(RichText::new(source).weak()).wrap());
                }
                ui.horizontal(|ui| {
                    if ui.button("Open").clicked() {
                        open = Some(exam.id);
                    }
                    if !exam.builtin {
                        if self.pending_delete == Some(exam.id) {
                            ui.label("Delete this exam?");
                            if ui.button("Yes, delete").clicked() {
                                confirm_delete = Some(exam.id);
                            }
                            if ui.button("Cancel").clicked() {
                                cancel_delete = true;
                            }
                        } else if ui.button("Delete").clicked() {
                            delete = Some(exam.id);
                        }
                    }
                });
            });
            ui.add_space(6.0);
        }

        if let Some(id) = open {
            self.open_exam(id);
        }
        if delete.is_some() {
            self.pending_delete = delete;
        }
        if cancel_delete {
            self.pending_delete = None;
        }
        if let Some(id) = confirm_delete {
            self.delete_exam(id);
        }
    }

    fn open_exam(&mut self, id: ExamId) {
        let Ok(library) = &self.library else {
            return;
        };
        match library.get(id) {
            Ok(stored) => {
                self.opened = Some(stored);
                self.status = None;
                self.pending_delete = None;
                self.state.open_exam(id);
            }
            Err(err) => self.status = Some(err.to_string()),
        }
    }

    fn delete_exam(&mut self, id: ExamId) {
        self.pending_delete = None;
        let Ok(library) = &mut self.library else {
            return;
        };
        match library.delete(id) {
            Ok(()) => {
                if self.opened.as_ref().is_some_and(|o| o.summary.id == id) {
                    self.opened = None;
                }
                self.status = None;
            }
            Err(err) => self.status = Some(err.to_string()),
        }
        self.refresh();
    }

    fn exam_detail_ui(&mut self, ui: &mut egui::Ui, id: ExamId) {
        if ui.button("‹ Library").clicked() {
            self.state.back_to_library();
            return;
        }
        ui.add_space(8.0);

        let Some(stored) = self.opened.as_ref().filter(|o| o.summary.id == id) else {
            ui.label("This exam is not loaded. Go back to the library and open it again.");
            return;
        };
        let exam = &stored.exam;

        ui.heading(RichText::new(&exam.title).strong());
        ui.add_space(4.0);
        ui.label(stats_line(
            exam.question_count,
            exam.time_limit_minutes,
            exam.pass_percent,
        ));
        if let Some(description) = &exam.description {
            ui.add_space(8.0);
            ui.add(egui::Label::new(description).wrap());
        }
        if let Some(source) = &exam.source {
            ui.add_space(8.0);
            ui.add(egui::Label::new(RichText::new(format!("Source: {source}")).weak()).wrap());
        }

        ui.add_space(12.0);
        ui.label(RichText::new("Sections").strong());
        for section in &exam.sections {
            let name = section.title.as_deref().unwrap_or(if section.implicit {
                "Main"
            } else {
                &section.id
            });
            let n = section.questions.len();
            ui.label(format!("• {name} — {n} {}", plural(n, "question")));
        }

        ui.add_space(16.0);
        if ui
            .add(egui::Button::new(
                RichText::new("Start practice").size(16.0),
            ))
            .on_hover_text("Answer one question at a time and check each answer right away.")
            .clicked()
        {
            match PracticeSession::new(id, exam) {
                Some(session) => self.state.start_practice(session),
                None => self.status = Some("This exam has no questions.".to_string()),
            }
        }
        if let Some(status) = &self.status {
            ui.colored_label(ui.visuals().warn_fg_color, status);
        }
    }

    fn practice_ui(&mut self, ui: &mut egui::Ui) {
        let Some(session) = self.state.practice() else {
            ui.label("No practice session is running.");
            if ui.button("‹ Library").clicked() {
                self.state.back_to_library();
            }
            return;
        };

        let mut action = None;
        let index = session.current_index();
        let total = session.len();
        let question = session.current_question();
        let checked = session.is_checked();
        let multi = question.select_count() > 1;

        ui.horizontal(|ui| {
            ui.label(RichText::new(session.title()).weak());
        });
        ui.label(RichText::new(format!("Question {} / {}", index + 1, total)).strong());
        let progress = (index + 1) as f32 / total as f32;
        ui.add(egui::ProgressBar::new(progress).desired_height(6.0));
        ui.add_space(8.0);

        let mut meta = format!("Question {}", question.id);
        if let Some(lo) = &question.lo {
            meta.push_str(&format!(" · {lo}"));
        }
        if let Some(k) = &question.k_level {
            meta.push_str(&format!(" · {k}"));
        }
        if question.points != 1 {
            meta.push_str(&format!(" · {} points", question.points));
        }
        ui.label(RichText::new(meta).weak());
        ui.add_space(4.0);

        content::content(ui, &question.stem);
        ui.add_space(8.0);
        let n = question.select_count();
        ui.label(RichText::new(format!("Select {n} {}.", plural(n, "option"))).italics());
        ui.add_space(4.0);

        let good = good_color(ui);
        let bad = ui.visuals().error_fg_color;
        for option in &question.options {
            let selected = session.selection().contains(&option.letter);
            let is_answer = question.answer.contains(&option.letter);
            let color = match (checked, is_answer, selected) {
                (true, true, _) => Some(good),
                (true, false, true) => Some(bad),
                _ => None,
            };
            let prefix = format!("{}) ", option.letter);
            let job = content::spans_job(ui, Some(&prefix), &option.text, color);
            let row = ui.horizontal(|ui| {
                let indicator = if multi {
                    let mut value = selected;
                    ui.add_enabled(!checked, egui::Checkbox::without_text(&mut value))
                } else {
                    ui.add_enabled(!checked, egui::RadioButton::new(selected, ""))
                };
                let label = ui.add(egui::Label::new(job).wrap().sense(if checked {
                    egui::Sense::hover()
                } else {
                    egui::Sense::click()
                }));
                indicator.clicked() || label.clicked()
            });
            if row.inner {
                action = Some(PracticeAction::Toggle(option.letter));
            }
            if checked && let Some(explanation) = &question.explanation {
                let notes = explanation.notes_for(option.letter);
                if !notes.is_empty() {
                    let text: Vec<String> = notes
                        .iter()
                        .map(|line| line.iter().map(|s| s.text.as_str()).collect())
                        .collect();
                    row.response.on_hover_text(text.join("\n"));
                }
            }
        }

        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(index > 0, egui::Button::new("‹ Previous"))
                .clicked()
            {
                action = Some(PracticeAction::Previous);
            }
            if ui
                .add_enabled(session.can_check(), egui::Button::new("Check"))
                .clicked()
            {
                action = Some(PracticeAction::Check);
            }
            if session.is_last() {
                if ui.button("Finish").clicked() {
                    action = Some(PracticeAction::Finish);
                }
            } else {
                if ui.button("Next ›").clicked() {
                    action = Some(PracticeAction::Next);
                }
                if ui
                    .button("End now")
                    .on_hover_text("Stop here and see your score.")
                    .clicked()
                {
                    action = Some(PracticeAction::Finish);
                }
            }
        });

        if checked {
            ui.add_space(12.0);
            let correct = session.is_correct(index);
            let answer: Vec<String> = question.answer.iter().map(char::to_string).collect();
            let verdict = if correct {
                RichText::new("Correct").color(good)
            } else {
                RichText::new(format!("Incorrect — answer: {}", answer.join(", "))).color(bad)
            };
            ui.label(verdict.strong().size(16.0));
            if let Some(explanation) = &question.explanation {
                ui.add_space(8.0);
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("Explanation").strong());
                    ui.add_space(4.0);
                    content::explanation(ui, explanation);
                });
            }
        }

        let Some(action) = action else {
            return;
        };
        if matches!(action, PracticeAction::Finish) {
            self.state.finish_practice();
            return;
        }
        if let Some(session) = self.state.practice_mut() {
            match action {
                PracticeAction::Toggle(letter) => session.toggle(letter),
                PracticeAction::Check => {
                    session.check();
                }
                PracticeAction::Previous => {
                    session.go_previous();
                }
                PracticeAction::Next => {
                    session.go_next();
                }
                PracticeAction::Finish => {}
            }
        }
    }

    fn results_ui(&mut self, ui: &mut egui::Ui) {
        let Some(session) = self.state.practice() else {
            ui.label("There are no results to show.");
            if ui.button("‹ Library").clicked() {
                self.state.back_to_library();
            }
            return;
        };
        let score = session.score();
        let good = good_color(ui);
        let bad = ui.visuals().error_fg_color;

        ui.heading("Results");
        ui.label(RichText::new(session.title()).weak());
        ui.add_space(8.0);
        ui.label(
            RichText::new(format!(
                "{} / {} points ({}%)",
                score.earned_points, score.total_points, score.percent
            ))
            .size(22.0)
            .strong(),
        );
        ui.label(format!(
            "{} of {} questions correct, {} answered.",
            score.correct, score.total, score.answered
        ));
        match (score.passed, session.pass_percent()) {
            (Some(true), Some(pass)) => {
                ui.label(RichText::new(format!("Passed (pass mark {pass}%)")).color(good));
            }
            (Some(false), Some(pass)) => {
                ui.label(RichText::new(format!("Not passed (pass mark {pass}%)")).color(bad));
            }
            _ => {
                ui.weak("This exam has no pass mark.");
            }
        }

        ui.add_space(12.0);
        egui::Grid::new("results")
            .striped(true)
            .num_columns(2)
            .show(ui, |ui| {
                for (i, result) in session.results().into_iter().enumerate() {
                    let id = session.question(i).map_or("?", |q| q.id.as_str());
                    let (color, text) = match result {
                        QuestionResult::Correct => (good, "Correct"),
                        QuestionResult::Incorrect => (bad, "Incorrect"),
                        QuestionResult::Unanswered => {
                            (ui.visuals().weak_text_color(), "Not answered")
                        }
                    };
                    ui.label(format!("Question {id}"));
                    ui.label(RichText::new(text).color(color));
                    ui.end_row();
                }
            });

        ui.add_space(16.0);
        let mut back = false;
        let mut retry = false;
        ui.horizontal(|ui| {
            back = ui.button("‹ Back to library").clicked();
            retry = ui.button("Retry").clicked();
        });
        if back {
            self.state.back_to_library();
        } else if retry && let Some(mut session) = self.state.practice().cloned() {
            session.restart();
            self.state.start_practice(session);
        }
    }

    fn settings_ui(&self, ui: &mut egui::Ui) {
        ui.heading("Settings");
        ui.add_space(8.0);
        ui.label(RichText::new("Theme").strong());
        egui::widgets::global_theme_preference_buttons(ui);
        ui.add_space(12.0);
        ui.label(RichText::new("Library").strong());
        match &self.library {
            Ok(library) => match library.path() {
                Some(path) => {
                    ui.label("Your exams are stored in:");
                    ui.add(
                        egui::Label::new(RichText::new(path.display().to_string()).monospace())
                            .wrap(),
                    );
                }
                None => {
                    ui.label("Your exams are kept in memory only.");
                }
            },
            Err(_) => {
                ui.label("The library could not be opened.");
            }
        }
    }
}

impl eframe::App for ExamForgeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Panel::left("nav")
            .resizable(false)
            .exact_size(NAV_WIDTH)
            .show(ui, |ui| self.nav_ui(ui));

        egui::CentralPanel::default_margins().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_max_width(CONTENT_MAX_WIDTH);
                    match self.state.screen() {
                        Screen::Library => self.library_ui(ui),
                        Screen::ExamDetail(id) => self.exam_detail_ui(ui, id),
                        Screen::Practice => self.practice_ui(ui),
                        Screen::Results => self.results_ui(ui),
                        Screen::Import => import_ui(ui),
                        Screen::Settings => self.settings_ui(ui),
                        Screen::About => about_ui(ui),
                        Screen::StorageError => match &self.library {
                            Err(message) => storage_error_ui(ui, message),
                            Ok(_) => self.library_ui(ui),
                        },
                    }
                });
        });
    }
}

fn import_ui(ui: &mut egui::Ui) {
    ui.heading("Import");
    ui.add_space(8.0);
    ui.label(
        "Coming soon: paste an AI reply that contains an exam, or open a .md, .zip or .pdf file.",
    );
}

fn about_ui(ui: &mut egui::Ui) {
    ui.heading("About");
    ui.add_space(8.0);
    ui.label(RichText::new(APP_NAME).strong().size(18.0));
    ui.label(format!("Version {APP_VERSION}"));
    ui.label(APP_TAGLINE);
    ui.add_space(8.0);
    ui.label("Works fully offline: Exam Forge never connects to the internet.");
    ui.add_space(8.0);
    ui.add(
        egui::Label::new(
            "The built-in sample exam is an excerpt of the ISTQB® CTFL v4.0 Sample Exam A. \
             © International Software Testing Qualifications Board, used for \
             non-commercial practice.",
        )
        .wrap(),
    );
}

fn storage_error_ui(ui: &mut egui::Ui, message: &str) {
    ui.heading("The exam library could not be opened");
    ui.add_space(8.0);
    ui.colored_label(ui.visuals().error_fg_color, message);
    ui.add_space(8.0);
    ui.label("Check that your user data folder exists and is writable, then restart Exam Forge.");
}

/// "6 questions · 60 min · pass 65%", leaving out unknown parts.
fn stats_line(questions: u32, minutes: Option<u32>, pass: Option<u8>) -> String {
    let n = usize::try_from(questions).unwrap_or(usize::MAX);
    let mut parts = vec![format!("{questions} {}", plural(n, "question"))];
    if let Some(minutes) = minutes {
        parts.push(format!("{minutes} min"));
    }
    if let Some(pass) = pass {
        parts.push(format!("pass {pass}%"));
    }
    parts.join(" · ")
}

/// `word` with an "s" unless `n` is 1.
fn plural(n: usize, word: &str) -> String {
    if n == 1 {
        word.to_string()
    } else {
        format!("{word}s")
    }
}

/// Green that reads well on the current background.
fn good_color(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(0x6c, 0xd0, 0x7a)
    } else {
        Color32::from_rgb(0x1e, 0x80, 0x34)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_line_leaves_out_unknown_parts() {
        assert_eq!(
            stats_line(6, Some(60), Some(65)),
            "6 questions · 60 min · pass 65%"
        );
        assert_eq!(stats_line(1, None, None), "1 question");
    }

    #[test]
    fn app_without_library_shows_storage_error() {
        let app = ExamForgeApp::with_library(Err("broken".to_string()));
        assert_eq!(app.state.screen(), Screen::StorageError);
        assert!(app.exams.is_empty());
    }

    #[test]
    fn app_with_library_lists_builtin() {
        let app = ExamForgeApp::with_library(Ok(Library::open_in_memory().unwrap()));
        assert_eq!(app.state.screen(), Screen::Library);
        assert_eq!(app.exams.len(), 1);
        assert!(app.exams[0].builtin);
    }

    /// Every non-ASCII character the UI writes must exist in egui's default
    /// fonts, or it would show as a box. The app enables no emoji or system
    /// fonts.
    #[test]
    fn ui_symbols_are_in_default_fonts() {
        let mut fonts = egui::epaint::text::Fonts::new(
            egui::epaint::text::TextOptions::default(),
            egui::FontDefinitions::default(),
        );
        let font = egui::FontId::proportional(14.0);
        let mut view = fonts.with_pixels_per_point(1.0);
        for text in UI_SYMBOLS {
            assert!(view.has_glyphs(&font, text), "missing glyph for {text:?}");
        }
        // Sanity check: an emoji is not available, so the test is meaningful.
        assert!(!view.has_glyphs(&font, "\u{1F4DA}"));
    }
}
