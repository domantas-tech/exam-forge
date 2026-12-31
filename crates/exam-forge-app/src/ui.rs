//! egui/eframe rendering of the app state.
//!
//! This layer only draws and forwards clicks: navigation lives in
//! [`crate::state`], storage in [`crate::library`] and the logic of practice
//! and exams in [`crate::practice`] and [`crate::exam_mode`].

mod compare;
mod content;
mod exam;
mod import;
mod pictures;
mod viewer;

use std::collections::BTreeSet;
use std::time::Instant;

use eframe::egui::{self, Color32, RichText};

use crate::exam_mode::ExamSession;
use crate::import::ImportState;
use crate::library::{DamagedExam, ExamId, ExamSummary, Library, StoredExam};
use crate::practice::{self, PracticeSession, QuestionResult, Tally};
use crate::state::{APP_NAME, APP_TAGLINE, APP_VERSION, AppState, NavItem, PendingLeave, Screen};

/// Width of the side menu, including margins.
const NAV_WIDTH: f32 = 200.0;

/// Widest the main content gets, so long lines stay readable.
const CONTENT_MAX_WIDTH: f32 = 760.0;

/// Something the user clicked on the practice screen.
enum PracticeAction {
    Toggle(char),
    Check,
    Previous,
    Next,
    Finish,
    EndNow,
    ConfirmLeave,
    CancelLeave,
}

/// The eframe application.
#[derive(Debug)]
pub struct ExamForgeApp {
    state: AppState,
    /// The library, or a user-facing message if it could not be opened.
    library: Result<Library, String>,
    /// Exams shown on the library screen.
    exams: Vec<ExamSummary>,
    /// Library rows that could not be read.
    damaged: Vec<DamagedExam>,
    /// The exam shown on the detail screen and used for practice.
    opened: Option<StoredExam>,
    /// An exam waiting for the user to confirm deletion.
    pending_delete: Option<ExamId>,
    /// A one-line message shown above the library list.
    status: Option<String>,
    /// The pasted text and the exam waiting to be added.
    import: ImportState,
    /// The pictures of the opened exam.
    pictures: pictures::Pictures,
    crop: pictures::CropTool,
    /// The compare screen of the opened exam.
    compare: compare::CompareState,
    /// The open source PDF.
    viewer: viewer::PdfViewer,
    /// "Open file" was clicked; the dialog opens after this frame is drawn.
    choose_file: bool,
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
            damaged: Vec::new(),
            opened: None,
            pending_delete: None,
            status: None,
            import: ImportState::default(),
            pictures: pictures::Pictures::default(),
            crop: pictures::CropTool::default(),
            compare: compare::CompareState::default(),
            viewer: viewer::PdfViewer::default(),
            choose_file: false,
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
                Ok(list) => {
                    self.exams = list.exams;
                    self.damaged = list.damaged;
                }
                Err(err) => {
                    self.exams.clear();
                    self.damaged.clear();
                    self.status = Some(err.to_string());
                }
            }
        }
    }

    /// Applies a navigation change. When the screen changes, the status
    /// line and any pending delete belong to the old screen and are cleared.
    fn update_state(&mut self, change: impl FnOnce(&mut AppState)) {
        let before = self.state.screen();
        change(&mut self.state);
        if self.state.screen() != before {
            self.status = None;
            self.pending_delete = None;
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
                self.update_state(|state| state.request_navigate(item));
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

        if !self.damaged.is_empty() {
            let n = self.damaged.len();
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!(
                    "{n} {} in the library could not be read. Delete {} to tidy up the list.",
                    plural(n, "exam"),
                    if n == 1 { "it" } else { "them" },
                ),
            );
            ui.add_space(8.0);
        }

        if self.exams.is_empty() && self.damaged.is_empty() {
            ui.label("No exams yet. Use Import to add one.");
            return;
        }

        let mut open = None;
        let mut delete = None;
        let mut confirm_delete = None;
        let mut cancel_delete = false;
        let pending_delete = self.pending_delete;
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
                        delete_buttons(
                            ui,
                            exam.id,
                            pending_delete,
                            &mut delete,
                            &mut confirm_delete,
                            &mut cancel_delete,
                        );
                    }
                });
            });
            ui.add_space(6.0);
        }

        for damaged in &self.damaged {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(format!("Damaged exam #{}", damaged.id))
                        .strong()
                        .size(16.0)
                        .color(ui.visuals().warn_fg_color),
                );
                ui.add(egui::Label::new(format!("Cannot be opened: {}", damaged.message)).wrap());
                ui.horizontal(|ui| {
                    if damaged.builtin {
                        ui.weak("Built-in exams are repaired the next time Exam Forge starts.");
                    } else {
                        delete_buttons(
                            ui,
                            damaged.id,
                            pending_delete,
                            &mut delete,
                            &mut confirm_delete,
                            &mut cancel_delete,
                        );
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
        if self.load_exam(id) {
            self.status = None;
            self.pending_delete = None;
            self.update_state(|state| state.open_exam(id));
        }
    }

    /// Loads an exam with its pictures and compare notes. Returns false,
    /// with a status message, if that failed.
    fn load_exam(&mut self, id: ExamId) -> bool {
        let Ok(library) = &self.library else {
            return false;
        };
        let loaded = library
            .get(id)
            .and_then(|stored| Ok((stored, library.pictures(id)?, library.reviews(id)?)));
        match loaded {
            Ok((stored, pictures, reviews)) => {
                self.pictures = pictures::Pictures::new(&stored.exam, pictures);
                self.compare = compare::CompareState::new(&stored.exam, reviews);
                self.opened = Some(stored);
                true
            }
            Err(err) => {
                self.status = Some(err.to_string());
                false
            }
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
            self.update_state(AppState::back_to_library);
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
            let name = practice::section_title(section);
            let n = section.questions.len();
            ui.label(format!("• {name} — {n} {}", plural(n, "question")));
        }

        ui.add_space(16.0);
        let (practise, take_exam) = ui
            .horizontal(|ui| {
                let practise = ui
                    .button(RichText::new("Start practice").size(16.0))
                    .on_hover_text(
                        "Answer one question at a time and check each answer right away.",
                    )
                    .clicked();
                let take_exam = ui
                    .button(RichText::new("Start exam").size(16.0))
                    .on_hover_text(
                        "Like the real exam: only the first section, with its time limit, and \
                         no feedback until the end.",
                    )
                    .clicked();
                (practise, take_exam)
            })
            .inner;
        if practise {
            match PracticeSession::new(id, exam) {
                Some(session) => self.update_state(|state| state.start_practice(session)),
                None => self.status = Some("This exam has no questions.".to_string()),
            }
        } else if take_exam {
            match ExamSession::new(id, exam, Instant::now()) {
                Some(session) => self.update_state(|state| state.start_exam(session)),
                None => {
                    self.status = Some(
                        "The first section is the real exam, but it has no questions here. You \
                         can still practise."
                            .to_string(),
                    );
                }
            }
        }
        if let Some(status) = &self.status {
            ui.colored_label(ui.visuals().warn_fg_color, status);
        }
        self.compare_entry_ui(ui, id);
        self.pictures_ui(ui, id);
    }

    fn practice_ui(&mut self, ui: &mut egui::Ui) {
        let Some(session) = self.state.practice() else {
            ui.label("No practice session is running.");
            if ui.button("‹ Library").clicked() {
                self.update_state(AppState::back_to_library);
            }
            return;
        };

        let mut action = None;
        if let Some(pending) = self.state.pending_leave() {
            let question = match pending {
                PendingLeave::Navigate(item) => format!(
                    "Leave this practice and open {}? Your answers will be lost.",
                    item.label()
                ),
                PendingLeave::EndPractice => {
                    "End the practice now and see your score? Unanswered questions earn no \
                     points."
                        .to_string()
                }
                // Only an exam asks these.
                PendingLeave::FinishExam | PendingLeave::CloseApp => return,
            };
            match confirm_ui(ui, &question) {
                Some(true) => action = Some(PracticeAction::ConfirmLeave),
                Some(false) => action = Some(PracticeAction::CancelLeave),
                None => {}
            }
            ui.add_space(8.0);
        }
        let index = session.current_index();
        let total = session.len();
        let question = session.current_question();
        let checked = session.is_checked();

        ui.horizontal(|ui| {
            ui.label(RichText::new(session.title()).weak());
        });
        ui.label(RichText::new(format!("Question {} / {}", index + 1, total)).strong());
        let progress = (index + 1) as f32 / total as f32;
        ui.add(egui::ProgressBar::new(progress).desired_height(6.0));
        ui.add_space(8.0);

        question_ui(ui, question, &self.pictures);

        let good = good_color(ui);
        let bad = ui.visuals().error_fg_color;
        // While a leave/end confirmation is open, the question cannot be
        // changed: answer it with Yes or Cancel first.
        let leaving = self.state.pending_leave().is_some();
        ui.add_enabled_ui(!leaving, |ui| {
            if let Some(letter) = options_ui(ui, question, session.selection(), checked) {
                action = Some(PracticeAction::Toggle(letter));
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
                        action = Some(PracticeAction::EndNow);
                    }
                }
            });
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
                    content::explanation(ui, explanation, &self.pictures);
                });
            }
        }

        let Some(action) = action else {
            return;
        };
        match action {
            PracticeAction::Finish => self.update_state(AppState::finish_practice),
            PracticeAction::EndNow => self.update_state(AppState::request_end_practice),
            PracticeAction::ConfirmLeave => {
                self.update_state(|state| state.confirm_leave(Instant::now()));
            }
            PracticeAction::CancelLeave => self.update_state(AppState::cancel_leave),
            PracticeAction::Toggle(letter) => {
                if let Some(session) = self.state.practice_mut() {
                    session.toggle(letter);
                }
            }
            PracticeAction::Check => {
                if let Some(session) = self.state.practice_mut() {
                    session.check();
                }
            }
            PracticeAction::Previous => {
                if let Some(session) = self.state.practice_mut() {
                    session.go_previous();
                }
            }
            PracticeAction::Next => {
                if let Some(session) = self.state.practice_mut() {
                    session.go_next();
                }
            }
        }
    }

    fn results_ui(&mut self, ui: &mut egui::Ui) {
        let Some(session) = self.state.practice() else {
            ui.label("There are no results to show.");
            if ui.button("‹ Library").clicked() {
                self.update_state(AppState::back_to_library);
            }
            return;
        };
        ui.heading("Results");
        ui.label(RichText::new(session.title()).weak());
        ui.add_space(8.0);
        score_ui(ui, session);

        ui.add_space(16.0);
        let mut back = false;
        let mut retry = false;
        ui.horizontal(|ui| {
            back = ui.button("‹ Back to library").clicked();
            retry = ui.button("Retry").clicked();
        });
        if back {
            self.update_state(AppState::back_to_library);
        } else if retry {
            self.update_state(|state| {
                state.restart_practice();
            });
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
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let now = Instant::now();
        self.update_state(|state| state.tick(now));
        self.guard_close(ui.ctx());

        // The compare screen needs the width for two columns; it has its own
        // way back.
        let compare = match self.state.screen() {
            Screen::Compare(id) => Some(id),
            _ => None,
        };
        if compare.is_none() {
            egui::Panel::left("nav")
                .resizable(false)
                .exact_size(NAV_WIDTH)
                .show(ui, |ui| self.nav_ui(ui));
        }

        egui::CentralPanel::default_margins().show(ui, |ui| {
            if let Some(id) = compare {
                self.compare_ui(ui, id);
                return;
            }
            if let Screen::CropPicture(id) = self.state.screen() {
                // Has its own scroll area, so its buttons stay in view.
                self.crop_ui(ui, id);
                return;
            }
            if self.state.screen() == Screen::Exam {
                // Has its own scroll area, so the time stays in view.
                self.exam_ui(ui, now);
                return;
            }
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_max_width(CONTENT_MAX_WIDTH);
                    match self.state.screen() {
                        Screen::Library => self.library_ui(ui),
                        Screen::ExamDetail(id) => self.exam_detail_ui(ui, id),
                        Screen::Practice => self.practice_ui(ui),
                        Screen::Results => self.results_ui(ui),
                        Screen::ExamResults => self.exam_results_ui(ui, now),
                        Screen::CropPicture(_) | Screen::Compare(_) | Screen::Exam => {}
                        Screen::Import => self.import_ui(ui),
                        Screen::Settings => self.settings_ui(ui),
                        Screen::About => about_ui(ui),
                        Screen::StorageError => match &self.library {
                            Err(message) => storage_error_ui(ui, message),
                            Ok(_) => self.library_ui(ui),
                        },
                    }
                });
        });

        self.handle_import_files(ui.ctx(), frame);
        self.handle_pdf_dialog(ui.ctx(), frame);
    }
}

/// A question with "Yes" and "Cancel". Returns which one was clicked.
fn confirm_ui(ui: &mut egui::Ui, question: &str) -> Option<bool> {
    let mut answer = None;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(egui::Label::new(RichText::new(question).strong()).wrap());
        ui.horizontal(|ui| {
            if ui.button("Yes").clicked() {
                answer = Some(true);
            }
            if ui.button("Cancel").clicked() {
                answer = Some(false);
            }
        });
    });
    answer
}

/// The question itself: its ID and details, the stem and how many options
/// to pick.
fn question_ui(ui: &mut egui::Ui, question: &eff::Question, pictures: &pictures::Pictures) {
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

    content::content(ui, &question.stem, pictures);
    ui.add_space(8.0);
    ui.label(RichText::new(practice::select_hint(question.select_count())).italics());
    ui.add_space(4.0);
}

/// The options of a question. Returns the letter that was clicked.
///
/// `reveal` locks the options and colours the right and wrong ones. Without
/// it, only the number of options to pick depends on the correct answer.
fn options_ui(
    ui: &mut egui::Ui,
    question: &eff::Question,
    selection: &BTreeSet<char>,
    reveal: bool,
) -> Option<char> {
    let multi = question.select_count() > 1;
    let good = good_color(ui);
    let bad = ui.visuals().error_fg_color;
    let mut clicked = None;
    for option in &question.options {
        let selected = selection.contains(&option.letter);
        let is_answer = question.answer.contains(&option.letter);
        let color = match (reveal, is_answer, selected) {
            (true, true, _) => Some(good),
            (true, false, true) => Some(bad),
            _ => None,
        };
        let prefix = format!("{}) ", option.letter);
        let job = content::spans_job(ui, Some(&prefix), &option.text, color);
        let row = ui.horizontal(|ui| {
            let indicator = if multi {
                let mut value = selected;
                ui.add_enabled(!reveal, egui::Checkbox::without_text(&mut value))
            } else {
                ui.add_enabled(!reveal, egui::RadioButton::new(selected, ""))
            };
            let label = ui.add(egui::Label::new(job).wrap().sense(if reveal {
                egui::Sense::hover()
            } else {
                egui::Sense::click()
            }));
            indicator.clicked() || label.clicked()
        });
        if row.inner {
            clicked = Some(option.letter);
        }
    }
    clicked
}

/// The score of a finished session and how each question went.
fn score_ui(ui: &mut egui::Ui, session: &PracticeSession) {
    let score = session.score();
    let good = good_color(ui);
    let bad = ui.visuals().error_fg_color;

    // The pass mark applies to the first section only (TEMPLATE_SPEC
    // §3.3), so the verdict sits next to that section's score.
    let main = tally_line("Main exam", &score.main.tally);
    let (main_text, color) = match score.passed {
        Some(true) => (format!("{main} — Passed"), Some(good)),
        Some(false) => (format!("{main} — Not passed"), Some(bad)),
        None => (main, None),
    };
    let mut main_text = RichText::new(main_text).size(22.0).strong();
    if let Some(color) = color {
        main_text = main_text.color(color);
    }
    ui.add(egui::Label::new(main_text).wrap());
    match (score.passed, session.pass_percent()) {
        (Some(_), Some(pass)) => {
            ui.weak(format!(
                "Pass mark {pass}%, applied to \"{}\" only.",
                score.main.title
            ));
        }
        (None, Some(_)) => {
            ui.weak("The pass mark cannot be applied: the main exam has no questions.");
        }
        _ => {
            ui.weak("This exam has no pass mark.");
        }
    }

    if !score.additional.is_empty() {
        ui.add_space(8.0);
        for section in &score.additional {
            ui.label(tally_line(&section.title, &section.tally));
        }
        ui.label(RichText::new(tally_line("Overall", &score.overall)).strong());
    }
    ui.label(format!(
        "{} of {} questions correct, {} answered.",
        score.overall.correct, score.overall.total, score.overall.answered
    ));

    ui.add_space(12.0);
    let with_sections = session.section_count() > 1;
    egui::Grid::new("results")
        .striped(true)
        .num_columns(if with_sections { 3 } else { 2 })
        .show(ui, |ui| {
            for (i, result) in session.results().into_iter().enumerate() {
                let id = session.question(i).map_or("?", |q| q.id.as_str());
                let (color, text) = match result {
                    QuestionResult::Correct => (good, "Correct"),
                    QuestionResult::Incorrect => (bad, "Incorrect"),
                    QuestionResult::Unanswered => (ui.visuals().weak_text_color(), "Not answered"),
                };
                ui.label(format!("Question {id}"));
                if with_sections {
                    ui.weak(session.section_title_of(i).unwrap_or_default());
                }
                ui.label(RichText::new(text).color(color));
                ui.end_row();
            }
        });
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

/// "Delete" for one exam, or the inline "Delete this exam?" confirmation
/// when it is the pending one.
fn delete_buttons(
    ui: &mut egui::Ui,
    id: ExamId,
    pending: Option<ExamId>,
    delete: &mut Option<ExamId>,
    confirm: &mut Option<ExamId>,
    cancel: &mut bool,
) {
    if pending == Some(id) {
        ui.label("Delete this exam?");
        if ui.button("Yes, delete").clicked() {
            *confirm = Some(id);
        }
        if ui.button("Cancel").clicked() {
            *cancel = true;
        }
    } else if ui.button("Delete").clicked() {
        *delete = Some(id);
    }
}

/// "Main exam: 4 / 5 points (80%)".
fn tally_line(label: &str, tally: &Tally) -> String {
    format!(
        "{label}: {} / {} {} ({}%)",
        tally.earned_points,
        tally.total_points,
        if tally.total_points == 1 {
            "point"
        } else {
            "points"
        },
        tally.percent()
    )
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

    #[test]
    fn tally_line_shows_points_and_floored_percent() {
        let tally = Tally {
            earned_points: 2,
            total_points: 3,
            correct: 2,
            answered: 3,
            total: 3,
        };
        assert_eq!(
            tally_line("Main exam", &tally),
            "Main exam: 2 / 3 points (66%)"
        );
        let one = Tally {
            total_points: 1,
            total: 1,
            ..Tally::default()
        };
        assert_eq!(tally_line("Extra", &one), "Extra: 0 / 1 point (0%)");
    }

    #[test]
    fn status_is_cleared_when_the_screen_changes() {
        let mut app = ExamForgeApp::with_library(Ok(Library::open_in_memory().unwrap()));
        let id = app.exams[0].id;

        // Same screen: the message stays.
        app.status = Some("Something happened.".to_string());
        app.pending_delete = Some(42);
        app.update_state(|state| state.request_navigate(NavItem::Library));
        assert_eq!(app.status.as_deref(), Some("Something happened."));

        // New screen: it goes.
        app.update_state(|state| state.open_exam(id));
        assert_eq!(app.state.screen(), Screen::ExamDetail(id));
        assert_eq!(app.status, None);
        assert_eq!(app.pending_delete, None);

        app.status = Some("This exam has no questions.".to_string());
        app.update_state(AppState::back_to_library);
        assert_eq!(app.status, None);
    }

    #[test]
    fn retry_restarts_the_same_session() {
        let mut app = ExamForgeApp::with_library(Ok(Library::open_in_memory().unwrap()));
        let id = app.exams[0].id;
        app.open_exam(id);
        let exam = app.opened.as_ref().map(|o| o.exam.clone()).unwrap();
        app.update_state(|state| state.start_practice(PracticeSession::new(id, &exam).unwrap()));
        app.state.practice_mut().unwrap().toggle('b');
        app.update_state(AppState::finish_practice);
        app.update_state(|state| {
            state.restart_practice();
        });
        assert_eq!(app.state.screen(), Screen::Practice);
        assert!(!app.state.practice().unwrap().has_answers());
    }

    #[test]
    fn damaged_rows_are_listed_and_deletable() {
        let mut library = Library::open_in_memory().unwrap();
        let id = library
            .insert(include_str!("../../../tests/fixtures/valid-minimal.md"))
            .unwrap();
        library.damage_for_test(id);
        let mut app = ExamForgeApp::with_library(Ok(library));
        assert_eq!(app.exams.len(), 1);
        assert_eq!(app.damaged.len(), 1);
        assert_eq!(app.damaged[0].id, id);

        app.delete_exam(id);
        assert!(app.damaged.is_empty());
        assert_eq!(app.status, None);
        assert_eq!(app.exams.len(), 1);
    }

    /// Every non-ASCII character in the UI sources must exist in egui's
    /// default fonts, or it would show as a box. The app enables no emoji
    /// or system fonts.
    #[test]
    fn ui_symbols_are_in_default_fonts() {
        const SOURCES: [(&str, &str); 14] = [
            ("ui.rs", include_str!("ui.rs")),
            ("ui/content.rs", include_str!("ui/content.rs")),
            ("ui/exam.rs", include_str!("ui/exam.rs")),
            ("exam_mode.rs", include_str!("exam_mode.rs")),
            ("ui/import.rs", include_str!("ui/import.rs")),
            ("ui/pictures.rs", include_str!("ui/pictures.rs")),
            ("ui/compare.rs", include_str!("ui/compare.rs")),
            ("ui/viewer.rs", include_str!("ui/viewer.rs")),
            ("pdf_text.rs", include_str!("pdf_text.rs")),
            ("compare.rs", include_str!("compare.rs")),
            ("pictures.rs", include_str!("pictures.rs")),
            ("pdf.rs", include_str!("pdf.rs")),
            ("import.rs", include_str!("import.rs")),
            ("state.rs", include_str!("state.rs")),
        ];
        let mut fonts = egui::epaint::text::Fonts::new(
            egui::epaint::text::TextOptions::default(),
            egui::FontDefinitions::default(),
        );
        let font = egui::FontId::proportional(14.0);
        let mut view = fonts.with_pixels_per_point(1.0);
        let mut seen = std::collections::BTreeSet::new();
        for (file, source) in SOURCES {
            for c in source.chars().filter(|c| !c.is_ascii()) {
                if seen.insert(c) {
                    assert!(
                        view.has_glyphs(&font, &c.to_string()),
                        "missing glyph for {c:?} (U+{:04X}) used in {file}",
                        u32::from(c)
                    );
                }
            }
        }
        assert!(!seen.is_empty(), "the scan found the UI's symbols");
        // Sanity check: an emoji is not available, so the test is meaningful.
        assert!(!view.has_glyphs(&font, "\u{1F4DA}"));
    }
}
