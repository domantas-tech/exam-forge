//! Saving the running session after every step, and the buttons on an exam's
//! page that start or continue one.

use std::time::{Duration, Instant};

use eframe::egui::{self, RichText};

use super::{ExamForgeApp, confirm_ui};
use crate::exam_mode::ExamSession;
use crate::library::ExamId;
use crate::library::attempts::AttemptMode;
use crate::practice::PracticeSession;
use crate::progress::{CannotResume, Session, resume, snapshot};
use crate::state::{AppState, PendingLeave, Screen};

/// During an exam the used time is also saved this often without any click,
/// so a crash gives back no more than this.
const CLOCK_SAVE_INTERVAL: Duration = Duration::from_secs(10);

/// The unfinished session of the opened exam.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) enum UnfinishedEntry {
    #[default]
    None,
    Ready {
        /// What "Start again" starts.
        again: StartRequest,
        /// "question 12 of 40".
        place: String,
        notes: Vec<String>,
    },
    /// There is one, but its data is damaged.
    Damaged,
    /// The database failed, for this reason. The progress may be fine.
    Unreadable(String),
    /// None of its questions is in the exam any more.
    NothingLeft,
}

/// A new session the user wants to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum StartRequest {
    Practice,
    Exam,
    /// Practise the questions with these IDs.
    Mistakes(Vec<String>),
}

impl StartRequest {
    fn mode(&self) -> AttemptMode {
        match self {
            StartRequest::Practice => AttemptMode::Practice,
            StartRequest::Exam => AttemptMode::Exam,
            StartRequest::Mistakes(_) => AttemptMode::Mistakes,
        }
    }
}

/// Something the user clicked among the start buttons.
#[derive(Debug, Clone, PartialEq, Eq)]
enum StartAction {
    Continue,
    /// Start this, or ask first if that loses progress.
    Start(StartRequest),
    /// Look for the unfinished session again.
    Reload,
}

impl ExamForgeApp {
    /// Looks for an unfinished session of the opened exam.
    pub(super) fn load_unfinished(&mut self) {
        self.pending_start = None;
        self.unfinished = UnfinishedEntry::None;
        let (Ok(library), Some(opened)) = (&self.library, &self.opened) else {
            return;
        };
        let now = Instant::now();
        self.unfinished = match library.progress(opened.summary.id) {
            Ok(None) => UnfinishedEntry::None,
            Ok(Some(stored)) => match resume(&stored, opened, now) {
                Ok(unfinished) => UnfinishedEntry::Ready {
                    again: match unfinished.mode() {
                        AttemptMode::Practice => StartRequest::Practice,
                        AttemptMode::Exam => StartRequest::Exam,
                        AttemptMode::Mistakes => StartRequest::Mistakes(unfinished.question_ids()),
                    },
                    place: unfinished.place(),
                    notes: unfinished.notes(now),
                },
                Err(CannotResume::Damaged) => UnfinishedEntry::Damaged,
                Err(CannotResume::NothingLeft) => UnfinishedEntry::NothingLeft,
            },
            Err(err) if err.is_damaged_value() => UnfinishedEntry::Damaged,
            Err(err) => UnfinishedEntry::Unreadable(err.to_string()),
        };
    }

    /// Saves how far the running practice or exam got. If that fails, the
    /// session goes on and shows why.
    pub(super) fn save_progress(&mut self, now: Instant) {
        let (id, progress) = match (self.state.screen(), self.state.practice()) {
            (Screen::Practice, Some(session)) => {
                (session.exam_id(), snapshot(session, session.mode(), None))
            }
            (Screen::Exam, _) => match self.state.exam() {
                Some(exam) => (exam.exam_id(), exam.progress(now)),
                None => return,
            },
            _ => return,
        };
        self.clock_saved = progress.used.unwrap_or_default();
        let saved = match (&mut self.library, &self.opened) {
            (Ok(library), Some(opened)) if opened.summary.id == id => library
                .save_progress(id, &opened.text, &progress)
                .map_err(|err| err.to_string()),
            _ => Err("The exam is no longer open.".to_string()),
        };
        self.progress_error = saved.err();
    }

    /// Saves the time used in an exam every few seconds.
    pub(super) fn save_clock(&mut self, now: Instant) {
        let due = self.state.exam().is_some_and(|exam| {
            exam.elapsed(now).saturating_sub(self.clock_saved) >= CLOCK_SAVE_INTERVAL
        });
        if due {
            self.save_progress(now);
        }
    }

    /// Says that the last save failed, if it did.
    pub(super) fn progress_error_ui(&self, ui: &mut egui::Ui) {
        if let Some(error) = &self.progress_error {
            let text = format!("Your progress could not be saved: {error}");
            let text = RichText::new(text).color(ui.visuals().warn_fg_color);
            ui.add(egui::Label::new(text).wrap());
            ui.add_space(4.0);
        }
    }

    /// Carries out a confirmed request to leave or finish. A session that is
    /// only left is saved first, with its clock. If that fails, the user is
    /// asked again, knowing that the answers would be lost. Returns whether
    /// the request was carried out.
    pub(super) fn confirm_leave(&mut self, now: Instant) -> bool {
        let leaving = matches!(
            self.state.pending_leave(),
            Some(PendingLeave::Navigate(_) | PendingLeave::CloseApp)
        );
        if leaving {
            let knew = self.progress_error.is_some();
            self.save_progress(now);
            if self.progress_error.is_some() && !knew {
                return false;
            }
        }
        self.update_state(|state| state.confirm_leave(now));
        true
    }

    /// The user is closing the window. Returns whether it must stay open to
    /// ask first.
    pub(super) fn request_close(&mut self, now: Instant) -> bool {
        if self.progress_error.is_some() {
            // Perhaps saving works again.
            self.save_progress(now);
        }
        self.state.request_close(self.progress_error.is_none())
    }

    /// Start, or continue, a practice or an exam.
    pub(super) fn start_ui(&mut self, ui: &mut egui::Ui, id: ExamId) {
        let mut action = None;
        let warn = |ui: &mut egui::Ui, text: &str| {
            let text = RichText::new(text).color(ui.visuals().warn_fg_color);
            ui.add(egui::Label::new(text).wrap());
        };
        match &self.unfinished {
            UnfinishedEntry::None => {}
            UnfinishedEntry::Damaged => warn(
                ui,
                "The saved progress of this exam cannot be read, so it cannot be continued. You \
                 can start again below.",
            ),
            UnfinishedEntry::NothingLeft => warn(
                ui,
                "The questions of your unfinished session are no longer in this exam, so it \
                 cannot be continued. You can start again below.",
            ),
            UnfinishedEntry::Unreadable(error) => warn(
                ui,
                &format!(
                    "You have an unfinished session, but it cannot be read right now: {error}"
                ),
            ),
            UnfinishedEntry::Ready { notes, .. } => {
                for note in notes {
                    ui.add(egui::Label::new(note).wrap());
                }
            }
        }
        ui.add_space(4.0);
        self.start_confirm_ui(ui);

        // While a confirmation is open, answer it first.
        ui.add_enabled_ui(self.pending_start.is_none(), |ui| {
            let big = |text: &str| RichText::new(text).size(16.0);
            let mut unfinished_mode = None;
            match &self.unfinished {
                UnfinishedEntry::Ready { again, place, .. } => {
                    unfinished_mode = Some(again.mode());
                    ui.horizontal_wrapped(|ui| {
                        let text = big(&format!("Continue ({place})")).strong();
                        if ui.button(text).clicked() {
                            action = Some(StartAction::Continue);
                        }
                        if ui
                            .button(big("Start again"))
                            .on_hover_text("Begin at the first question, without any answers.")
                            .clicked()
                        {
                            action = Some(StartAction::Start(again.clone()));
                        }
                    });
                    ui.add_space(4.0);
                }
                UnfinishedEntry::Unreadable(_) => {
                    if ui.button(big("Try again")).clicked() {
                        action = Some(StartAction::Reload);
                    }
                    ui.add_space(4.0);
                }
                _ => {}
            }
            ui.horizontal_wrapped(|ui| {
                for (request, label, hint) in [
                    (
                        StartRequest::Practice,
                        "Start practice",
                        "Answer one question at a time and check each answer right away.",
                    ),
                    (
                        StartRequest::Exam,
                        "Start exam",
                        "Like the real exam: only the first section, with its time limit, and \
                         no feedback until the end.",
                    ),
                ] {
                    // "Start again" already starts the unfinished mode.
                    if unfinished_mode != Some(request.mode())
                        && ui.button(big(label)).on_hover_text(hint).clicked()
                    {
                        action = Some(StartAction::Start(request));
                    }
                }
            });
            ui.add_space(4.0);
            let mistakes = &self.history.mistakes;
            let reason = if self.history.attempts.is_empty() {
                "No mistakes yet: finish a practice or an exam first."
            } else {
                "No mistakes left: every question you answered was right the last time."
            };
            if mistakes_button(ui, mistakes.len(), reason) {
                action = Some(StartAction::Start(StartRequest::Mistakes(mistakes.clone())));
            }
        });

        match action {
            Some(StartAction::Continue) => self.continue_unfinished(id),
            Some(StartAction::Reload) => self.load_unfinished(),
            Some(StartAction::Start(request)) => self.request_start(request),
            None => {}
        }
    }

    /// "Practise my mistakes" for the questions with these IDs.
    pub(super) fn request_mistakes(&mut self, ids: Vec<String>) {
        self.request_start(StartRequest::Mistakes(ids));
    }

    fn request_start(&mut self, request: StartRequest) {
        if self.start_question(&request).is_some() {
            self.pending_start = Some(request);
        } else {
            self.start(request);
        }
    }

    /// What to ask before starting, if that would lose unfinished work.
    fn start_question(&self, request: &StartRequest) -> Option<String> {
        match &self.unfinished {
            UnfinishedEntry::None | UnfinishedEntry::Damaged | UnfinishedEntry::NothingLeft => None,
            UnfinishedEntry::Unreadable(_) => Some(
                "Start anyway? Your unfinished session may still be fine, but its answers will \
                 be lost."
                    .to_string(),
            ),
            UnfinishedEntry::Ready { again, place, .. } => Some(start_again_text(
                again.mode(),
                request.mode(),
                again == request,
                place,
            )),
        }
    }

    /// The question of [`Self::start_question`], while it waits for an answer.
    pub(super) fn start_confirm_ui(&mut self, ui: &mut egui::Ui) {
        let question = match &self.pending_start {
            Some(request) => self.start_question(request),
            None => return,
        };
        let answer = question.map_or(Some(false), |question| confirm_ui(ui, &question));
        ui.add_space(4.0);
        if answer.is_some()
            && let Some(request) = self.pending_start.take()
            && answer == Some(true)
        {
            self.start(request);
        }
    }

    /// Starts a new session. Unfinished work of the exam is lost.
    fn start(&mut self, request: StartRequest) {
        let Some(opened) = &self.opened else {
            return;
        };
        let (id, exam) = (opened.summary.id, &opened.exam);
        let (session, problem) = match &request {
            StartRequest::Practice => (
                PracticeSession::new(id, exam).map(Session::Practice),
                "This exam has no questions.",
            ),
            StartRequest::Exam => (
                ExamSession::new(id, exam, Instant::now()).map(Session::Exam),
                "The first section is the real exam, but it has no questions here. You can still \
                 practise.",
            ),
            StartRequest::Mistakes(ids) => (
                PracticeSession::mistakes(id, exam, ids).map(Session::Practice),
                "These questions are no longer in the exam.",
            ),
        };
        match session {
            None => self.status = Some(problem.to_string()),
            Some(session) => {
                if self.forget_unfinished(id) {
                    self.run_session(session, Duration::ZERO);
                }
            }
        }
    }

    /// Deletes the unfinished session, if there is one. Returns false, with
    /// a status message, if that failed.
    fn forget_unfinished(&mut self, id: ExamId) -> bool {
        if self.unfinished != UnfinishedEntry::None
            && let Ok(library) = &mut self.library
            && let Err(err) = library.delete_progress(id)
        {
            self.status = Some(err.to_string());
            return false;
        }
        self.unfinished = UnfinishedEntry::None;
        true
    }

    fn continue_unfinished(&mut self, id: ExamId) {
        let (Ok(library), Some(opened)) = (&self.library, &self.opened) else {
            return;
        };
        let now = Instant::now();
        let stored = library.progress(id).ok().flatten();
        match stored.map(|stored| resume(&stored, opened, now)) {
            Some(Ok(unfinished)) => {
                let used = match &unfinished.session {
                    Session::Practice(_) => Duration::ZERO,
                    Session::Exam(exam) => exam.elapsed(now),
                };
                self.run_session(unfinished.session, used);
            }
            // It was readable when the page opened; look again.
            _ => self.load_unfinished(),
        }
    }

    fn run_session(&mut self, session: Session, used: Duration) {
        self.progress_error = None;
        self.clock_saved = used;
        self.update_state(|state| match session {
            Session::Practice(session) => state.start_practice(session),
            Session::Exam(exam) => state.start_exam(exam),
        });
    }

    /// "Retry" on the results screen. Asks first if the finished attempt is
    /// still kept as unfinished because the history could not be saved.
    pub(super) fn request_retry(&mut self) {
        if self.unfinished == UnfinishedEntry::None {
            self.retry();
        } else {
            self.pending_retry = true;
        }
    }

    /// The question of [`Self::request_retry`], while it waits for an answer.
    pub(super) fn retry_confirm_ui(&mut self, ui: &mut egui::Ui) {
        if !self.pending_retry {
            return;
        }
        let question = "Retry? This attempt is not in your history, and its answers will be lost.";
        let answer = confirm_ui(ui, question);
        ui.add_space(8.0);
        if let Some(answer) = answer {
            self.pending_retry = false;
            let id = self.opened.as_ref().map(|o| o.summary.id);
            if answer && id.is_some_and(|id| self.forget_unfinished(id)) {
                self.retry();
            }
        }
    }

    fn retry(&mut self) {
        self.progress_error = None;
        self.clock_saved = Duration::ZERO;
        self.update_state(|state: &mut AppState| {
            if !state.restart_practice() {
                state.restart_exam(Instant::now());
            }
        });
    }
}

/// "Practise my mistakes (N)". Without any it is not clickable and says why.
pub(super) fn mistakes_button(ui: &mut egui::Ui, n: usize, reason: &str) -> bool {
    let text = RichText::new(format!("Practise my mistakes ({n})")).size(16.0);
    let clicked = ui
        .add_enabled(n > 0, egui::Button::new(text))
        .on_hover_text("Practise only the questions you got wrong.")
        .clicked();
    if n == 0 {
        ui.weak(reason);
    }
    clicked
}

fn start_again_text(old: AttemptMode, new: AttemptMode, same: bool, place: &str) -> String {
    let name = |mode| match mode {
        AttemptMode::Practice => "practice",
        AttemptMode::Exam => "exam",
        AttemptMode::Mistakes => "practice of your mistakes",
    };
    let start = if same {
        "Start again".to_string()
    } else {
        format!("Start a new {}", name(new))
    };
    format!(
        "{start}? The answers of your unfinished {} ({place}) will be lost.",
        name(old)
    )
}

#[cfg(test)]
mod tests {
    use super::super::review::tests::{click, has, texts};
    use super::*;
    use crate::library::Library;
    use crate::state::NavItem;

    /// Main section: questions 5, 6 (two answers), 14, 23, 29; right answers
    /// b, ae, b, d, a. A sixth question is in the second section.
    const CTFL: &str = include_str!("../../../../docs/examples/istqb-ctfl-sample-a-excerpt.md");

    fn app() -> (ExamForgeApp, ExamId, egui::Context) {
        let mut library = Library::open_in_memory().unwrap();
        let id = library.insert(CTFL).unwrap();
        let mut app = ExamForgeApp::with_library(Ok(library));
        app.open_exam(id);
        (app, id, egui::Context::default())
    }

    fn library(app: &mut ExamForgeApp) -> &mut Library {
        app.library.as_mut().unwrap()
    }

    const BREAK_PROGRESS: &str = "CREATE TRIGGER broken BEFORE INSERT ON progress
         BEGIN SELECT RAISE(ABORT, 'disk is full'); END;";

    /// Starts the app again on the same library, as after a crash: nothing
    /// is done to end the session first.
    fn restart(app: ExamForgeApp, id: ExamId) -> ExamForgeApp {
        let mut app = ExamForgeApp::with_library(app.library);
        app.open_exam(id);
        app
    }

    /// The text of an option, as drawn.
    fn option(app: &ExamForgeApp, letter: char) -> String {
        let question = match app.state.screen() {
            Screen::Exam => app.state.exam().unwrap().current_question(),
            _ => app.state.practice().unwrap().current_question(),
        };
        let mut options = question.options.iter();
        let text = &options.find(|o| o.letter == letter).unwrap().text;
        let text: String = text.iter().map(|span| span.text.as_str()).collect();
        format!("{letter}) {text}")
    }

    fn pick(app: &mut ExamForgeApp, ctx: &egui::Context, letter: char) {
        let label = option(app, letter);
        click(app, ctx, &label);
    }

    #[test]
    fn a_practice_survives_a_crash_and_is_finished_once() {
        let (mut app, id, ctx) = app();
        click(&mut app, &ctx, "Start practice");
        assert!(library(&mut app).progress(id).unwrap().is_none());
        pick(&mut app, &ctx, 'b');
        click(&mut app, &ctx, "Check");
        click(&mut app, &ctx, "Next ›");
        pick(&mut app, &ctx, 'a');

        let mut app = restart(app, id);
        let shown = texts(&mut app, &ctx);
        assert!(has(&shown, "You have an unfinished practice."));
        assert!(has(&shown, "Start again") && has(&shown, "Start exam"));
        assert!(!has(&shown, "Start practice"));
        click(&mut app, &ctx, "Continue (question 2 of 6)");
        let session = app.state.practice().unwrap();
        assert_eq!(session.current_index(), 1);
        assert!(session.is_checked_at(0) && session.is_correct(0));
        assert_eq!(session.selection().len(), 1);

        pick(&mut app, &ctx, 'e');
        click(&mut app, &ctx, "Check");
        click(&mut app, &ctx, "End now");
        click(&mut app, &ctx, "Yes");
        assert_eq!(app.state.screen(), Screen::Results);
        let attempts = library(&mut app).attempts(id).unwrap();
        assert_eq!(attempts.len(), 1);
        assert_eq!(attempts[0].earned_points, 2);
        assert!(library(&mut app).progress(id).unwrap().is_none());
        click(&mut app, &ctx, "‹ Back to exam");
        assert!(!has(&texts(&mut app, &ctx), "Continue"));
        let app = restart(app, id);
        assert_eq!(app.history.attempts.len(), 1);
        assert_eq!(app.unfinished, UnfinishedEntry::None);
    }

    #[test]
    fn finishing_without_an_answer_leaves_nothing_unfinished() {
        let (mut app, id, ctx) = app();
        click(&mut app, &ctx, "Start practice");
        click(&mut app, &ctx, "Next ›");
        let mut app = restart(app, id);
        assert!(app.in_progress.contains(&id));
        click(&mut app, &ctx, "Continue (question 2 of 6)");
        click(&mut app, &ctx, "End now");
        click(&mut app, &ctx, "Yes");
        click(&mut app, &ctx, "‹ Back to library");
        assert!(!has(&texts(&mut app, &ctx), "In progress"));
        assert!(library(&mut app).attempts(id).unwrap().is_empty());
    }

    #[test]
    fn leaving_an_exam_stops_its_clock() {
        let (mut app, id, ctx) = app();
        let exam = &app.opened.as_ref().unwrap().exam;
        let session = PracticeSession::first_section(id, exam).unwrap();
        let used = Duration::from_secs(600);
        let session = ExamSession::resumed(session, exam, used, Instant::now());
        app.run_session(Session::Exam(session), used);
        pick(&mut app, &ctx, 'b');
        click(&mut app, &ctx, "Next ›");
        click(&mut app, &ctx, "Leave exam");
        let shown = texts(&mut app, &ctx);
        assert!(has(&shown, "The clock is stopped while you are away"));
        assert!(!has(&shown, "lost"));
        click(&mut app, &ctx, "Yes");
        assert_eq!(app.state.screen(), Screen::Library);
        let shown = texts(&mut app, &ctx);
        assert_eq!(shown.iter().filter(|t| *t == " In progress ").count(), 1);
        assert!(library(&mut app).attempts(id).unwrap().is_empty());

        let used = |app: &mut ExamForgeApp| {
            let stored = library(app).progress(id).unwrap().unwrap();
            stored.progress.used.unwrap()
        };
        let before = used(&mut app);
        assert!(before >= Duration::from_secs(600) && before < Duration::from_secs(660));
        let mut app = restart(app, id);
        assert!(has(&texts(&mut app, &ctx), "You have an unfinished exam."));
        std::thread::sleep(Duration::from_millis(30));
        let continued = Instant::now();
        click(&mut app, &ctx, "Continue (question 2 of 5)");
        let exam = app.state.exam().unwrap();
        assert!(exam.is_answered(0));
        // The time on the exam page did not count.
        assert!(exam.elapsed(continued) <= before);

        click(&mut app, &ctx, "Finish exam");
        click(&mut app, &ctx, "Yes");
        let attempts = library(&mut app).attempts(id).unwrap();
        assert_eq!(attempts.len(), 1);
        assert_eq!(attempts[0].mode, AttemptMode::Exam);
        assert!(attempts[0].seconds_used >= Some(600));
        assert!(library(&mut app).progress(id).unwrap().is_none());
    }

    #[test]
    fn the_clock_is_saved_without_any_click() {
        let (mut app, id, ctx) = app();
        click(&mut app, &ctx, "Start exam");
        let now = Instant::now();
        app.save_clock(now + Duration::from_secs(5));
        assert!(library(&mut app).progress(id).unwrap().is_none());
        app.save_clock(now + Duration::from_secs(11));
        let stored = library(&mut app).progress(id).unwrap().unwrap();
        assert!(stored.progress.used >= Some(Duration::from_secs(11)));
    }

    #[test]
    fn starting_again_or_in_another_mode_asks_first() {
        let (mut app, id, ctx) = app();
        click(&mut app, &ctx, "Start practice");
        pick(&mut app, &ctx, 'b');
        let mut app = restart(app, id);

        click(&mut app, &ctx, "Start exam");
        assert!(has(&texts(&mut app, &ctx), "Start a new exam? The answers"));
        click(&mut app, &ctx, "Cancel");
        assert_eq!(app.state.screen(), Screen::ExamDetail(id));
        assert!(library(&mut app).progress(id).unwrap().is_some());

        click(&mut app, &ctx, "Start again");
        assert!(has(&texts(&mut app, &ctx), "Start again? The answers"));
        click(&mut app, &ctx, "Yes");
        assert_eq!(app.state.screen(), Screen::Practice);
        assert!(!app.state.practice().unwrap().has_answers());
        assert!(library(&mut app).progress(id).unwrap().is_none());

        pick(&mut app, &ctx, 'a');
        let mut app = restart(app, id);
        click(&mut app, &ctx, "Start exam");
        click(&mut app, &ctx, "Yes");
        assert_eq!(app.state.screen(), Screen::Exam);
        assert!(library(&mut app).progress(id).unwrap().is_none());
    }

    #[test]
    fn leaving_a_practice_says_that_it_is_saved() {
        let (mut app, id, ctx) = app();
        click(&mut app, &ctx, "Start practice");
        pick(&mut app, &ctx, 'b');
        click(&mut app, &ctx, "Library");
        let shown = texts(&mut app, &ctx);
        assert!(has(&shown, "Your progress is saved"));
        assert!(!has(&shown, "lost"));
        click(&mut app, &ctx, "Yes");
        assert_eq!(app.state.screen(), Screen::Library);
        assert!(app.in_progress.contains(&id));
    }

    #[test]
    fn damaged_progress_offers_a_fresh_start() {
        let (mut app, id, ctx) = app();
        click(&mut app, &ctx, "Start practice");
        pick(&mut app, &ctx, 'b');
        library(&mut app).run_sql_for_test("UPDATE progress SET mode = 'nonsense'");
        let mut app = restart(app, id);
        let shown = texts(&mut app, &ctx);
        assert!(has(&shown, "cannot be read"));
        assert!(has(&shown, "Start exam") && !has(&shown, "Continue ("));
        click(&mut app, &ctx, "Start practice");
        assert_eq!(app.state.screen(), Screen::Practice);
        assert!(library(&mut app).progress(id).unwrap().is_none());
    }

    #[test]
    fn progress_survives_a_database_failure() {
        let (mut app, id, ctx) = app();
        click(&mut app, &ctx, "Start practice");
        pick(&mut app, &ctx, 'b');
        library(&mut app).run_sql_for_test("ALTER TABLE progress RENAME TO hidden");
        let mut app = restart(app, id);
        let shown = texts(&mut app, &ctx);
        assert!(has(&shown, "cannot be read right now"));
        assert!(!has(&shown, "Continue ("));

        // A fresh start asks first.
        click(&mut app, &ctx, "Start practice");
        assert!(has(&texts(&mut app, &ctx), "Start anyway?"));
        click(&mut app, &ctx, "Cancel");
        assert_eq!(app.state.screen(), Screen::ExamDetail(id));

        library(&mut app).run_sql_for_test("ALTER TABLE hidden RENAME TO progress");
        click(&mut app, &ctx, "Try again");
        click(&mut app, &ctx, "Continue (question 1 of 6)");
        assert!(app.state.practice().unwrap().has_answers());
    }

    #[test]
    fn retry_asks_before_replacing_an_attempt_that_was_not_saved() {
        let (mut app, id, ctx) = app();
        library(&mut app).break_attempts_for_test();
        click(&mut app, &ctx, "Start practice");
        pick(&mut app, &ctx, 'b');
        click(&mut app, &ctx, "Check");
        click(&mut app, &ctx, "End now");
        click(&mut app, &ctx, "Yes");
        let shown = texts(&mut app, &ctx);
        assert!(has(&shown, "could not be saved") && has(&shown, "Your answers are kept"));

        click(&mut app, &ctx, "Retry");
        assert!(has(&texts(&mut app, &ctx), "answers will be lost"));
        click(&mut app, &ctx, "Cancel");
        assert_eq!(app.state.screen(), Screen::Results);
        assert!(library(&mut app).progress(id).unwrap().is_some());

        // The kept answers can really be continued.
        click(&mut app, &ctx, "‹ Back to exam");
        click(&mut app, &ctx, "Continue (question 1 of 6)");
        assert!(app.state.practice().unwrap().is_correct(0));
        click(&mut app, &ctx, "End now");
        click(&mut app, &ctx, "Yes");

        click(&mut app, &ctx, "Retry");
        click(&mut app, &ctx, "Yes");
        assert_eq!(app.state.screen(), Screen::Practice);
        assert!(!app.state.practice().unwrap().has_answers());
        assert!(library(&mut app).progress(id).unwrap().is_none());
    }

    #[test]
    fn closing_an_unsaved_practice_asks_first() {
        let (mut app, id, ctx) = app();
        click(&mut app, &ctx, "Start practice");
        pick(&mut app, &ctx, 'b');
        assert!(!app.request_close(Instant::now()), "it is saved");

        library(&mut app).run_sql_for_test(BREAK_PROGRESS);
        pick(&mut app, &ctx, 'a');
        assert!(app.request_close(Instant::now()));
        let shown = texts(&mut app, &ctx);
        assert!(has(&shown, "Close Exam Forge?") && has(&shown, "will be lost"));
        click(&mut app, &ctx, "Cancel");
        assert_eq!(app.state.screen(), Screen::Practice);

        // Saving works again, so there is nothing to ask.
        library(&mut app).run_sql_for_test("DROP TRIGGER broken");
        assert!(!app.request_close(Instant::now()));
        let stored = library(&mut app).progress(id).unwrap().unwrap();
        assert_eq!(stored.progress.answers[0].picked, ['a']);
    }

    /// Practises the whole exam: 5 right, 6 wrong, 14 wrong, the others not
    /// answered. Ends on the results.
    fn practise_with_two_mistakes(app: &mut ExamForgeApp, ctx: &egui::Context) {
        click(app, ctx, "Start practice");
        for letters in ["b", "ab", "a"] {
            letters.chars().for_each(|letter| pick(app, ctx, letter));
            click(app, ctx, "Check");
            click(app, ctx, "Next ›");
        }
        click(app, ctx, "End now");
        click(app, ctx, "Yes");
        assert_eq!(app.state.screen(), Screen::Results);
    }

    fn asked(app: &ExamForgeApp) -> Vec<String> {
        let session = app.state.practice().unwrap();
        (0..session.len())
            .map(|i| session.question(i).unwrap().id.clone())
            .collect()
    }

    #[test]
    fn mistakes_are_continued_and_finished_once() {
        let (mut app, id, ctx) = app();
        let shown = texts(&mut app, &ctx);
        assert!(has(&shown, "Practise my mistakes (0)") && has(&shown, "No mistakes yet"));
        click(&mut app, &ctx, "Practise my mistakes (0)");
        assert_eq!(app.state.screen(), Screen::ExamDetail(id), "not clickable");

        practise_with_two_mistakes(&mut app, &ctx);
        click(&mut app, &ctx, "‹ Back to exam");
        click(&mut app, &ctx, "Practise my mistakes (2)");
        assert_eq!(asked(&app), ["6", "14"]);
        assert!(has(&texts(&mut app, &ctx), "Mistake 1 / 2 · Question 6"));
        pick(&mut app, &ctx, 'a');
        pick(&mut app, &ctx, 'e');
        click(&mut app, &ctx, "Check");
        click(&mut app, &ctx, "Next ›");

        let mut app = restart(app, id);
        assert!(app.in_progress.contains(&id));
        let shown = texts(&mut app, &ctx);
        assert!(has(&shown, "an unfinished practice of your mistakes"));
        // Another mode asks first.
        click(&mut app, &ctx, "Start exam");
        let shown = texts(&mut app, &ctx);
        assert!(has(
            &shown,
            "unfinished practice of your mistakes (question 2 of 2)"
        ));
        click(&mut app, &ctx, "Cancel");

        click(&mut app, &ctx, "Continue (question 2 of 2)");
        assert_eq!(asked(&app), ["6", "14"]);
        assert!(app.state.practice().unwrap().is_correct(0));
        pick(&mut app, &ctx, 'a');
        click(&mut app, &ctx, "Check");
        click(&mut app, &ctx, "Finish");
        let shown = texts(&mut app, &ctx);
        assert!(has(&shown, "You fixed 1 of 2 mistakes"));
        assert!(!has(&shown, "Passed") && !has(&shown, "Not passed"));

        // In the history once, but not as a result of the exam.
        let attempts = library(&mut app).attempts(id).unwrap();
        assert_eq!(attempts.len(), 2);
        assert_eq!(attempts[0].mode, AttemptMode::Mistakes);
        assert_eq!(attempts[0].passed, None);
        assert_eq!(
            (attempts[0].earned_points, attempts[0].total_points),
            (1, 2)
        );
        assert_eq!(app.latest[&id].mode, AttemptMode::Practice);
        assert!(library(&mut app).progress(id).unwrap().is_none());
        click(&mut app, &ctx, "‹ Back to exam");
        let shown = texts(&mut app, &ctx);
        assert!(has(&shown, "Practise my mistakes (1)"));
        assert!(has(&shown, "· Mistakes · 50% (1 / 2 points)"));
        assert!(has(&shown, "Latest result: 20% (1 / 5 points)"));
    }

    #[test]
    fn start_again_keeps_the_list_of_the_unfinished_mistakes() {
        let (mut app, id, ctx) = app();
        practise_with_two_mistakes(&mut app, &ctx);
        // From the results: unanswered questions count too.
        click(&mut app, &ctx, "Practise my mistakes (5)");
        assert_eq!(asked(&app).len(), 5);
        pick(&mut app, &ctx, 'a');
        let mut app = restart(app, id);
        assert!(has(&texts(&mut app, &ctx), "Practise my mistakes (2)"));
        click(&mut app, &ctx, "Start again");
        assert!(has(&texts(&mut app, &ctx), "Start again? The answers"));
        click(&mut app, &ctx, "Yes");
        assert_eq!(asked(&app).len(), 5);
        assert!(!app.state.practice().unwrap().has_answers());
    }

    #[test]
    fn mistakes_of_an_old_attempt_ask_before_replacing_unfinished_work() {
        let (mut app, id, ctx) = app();
        practise_with_two_mistakes(&mut app, &ctx);
        click(&mut app, &ctx, "‹ Back to exam");
        click(&mut app, &ctx, "Start practice");
        pick(&mut app, &ctx, 'b');
        let mut app = restart(app, id);
        let old = app.history.attempts[0].id;
        app.open_attempt(old);

        click(&mut app, &ctx, "Practise my mistakes (5)");
        assert!(has(&texts(&mut app, &ctx), "will be lost"));
        click(&mut app, &ctx, "Cancel");
        assert_eq!(app.state.screen(), Screen::Results);
        assert!(library(&mut app).progress(id).unwrap().is_some());
        click(&mut app, &ctx, "Practise my mistakes (5)");
        click(&mut app, &ctx, "Yes");
        assert_eq!(app.state.screen(), Screen::Practice);
        assert_eq!(asked(&app).len(), 5);
    }

    #[test]
    fn without_mistakes_the_button_says_why() {
        let (mut app, _, ctx) = app();
        click(&mut app, &ctx, "Start practice");
        for (i, letters) in ["b", "ae", "b", "d", "a", "a"].into_iter().enumerate() {
            letters
                .chars()
                .for_each(|letter| pick(&mut app, &ctx, letter));
            click(&mut app, &ctx, "Check");
            click(&mut app, &ctx, if i < 5 { "Next ›" } else { "Finish" });
        }
        let shown = texts(&mut app, &ctx);
        assert!(has(&shown, "Practise my mistakes (0)") && has(&shown, "Nothing to practise"));
        click(&mut app, &ctx, "‹ Back to exam");
        assert!(has(&texts(&mut app, &ctx), "No mistakes left"));
    }

    #[test]
    fn a_removed_question_is_no_mistake_any_more() {
        let (mut app, id, ctx) = app();
        practise_with_two_mistakes(&mut app, &ctx);
        // Question 6 gets another number, so 6 is gone.
        let text = CTFL.replace("@question 6\r\n", "@question 6\n");
        let text = text.replacen("@question 6\n", "@question 600\n", 1);
        library(&mut app).update_text(id, &text).unwrap();
        let mut app = restart(app, id);
        click(&mut app, &ctx, "Practise my mistakes (1)");
        assert_eq!(asked(&app), ["14"]);
    }

    #[test]
    fn a_question_fixed_in_between_is_mentioned() {
        let (mut app, id, ctx) = app();
        click(&mut app, &ctx, "Start practice");
        pick(&mut app, &ctx, 'b');
        click(&mut app, &ctx, "Next ›");
        let start = CTFL.find("@question 5").unwrap();
        let fixed = CTFL[start..].replacen("@answer b", "@answer a", 1);
        let text = format!("{}{fixed}", &CTFL[..start]);
        library(&mut app).update_text(id, &text).unwrap();
        let mut app = restart(app, id);
        assert!(has(&texts(&mut app, &ctx), "its answer was cleared"));
        click(&mut app, &ctx, "Continue (question 2 of 6)");
        click(&mut app, &ctx, "‹ Previous");
        assert!(!app.state.practice().unwrap().has_answers());
        // Saved with the new text now, so the note is gone.
        let mut app = restart(app, id);
        assert!(!has(&texts(&mut app, &ctx), "cleared"));
    }

    #[test]
    fn a_failed_save_is_shown_and_leaving_warns() {
        let (mut app, _, ctx) = app();
        library(&mut app).run_sql_for_test(BREAK_PROGRESS);
        click(&mut app, &ctx, "Start exam");
        app.update_state(|state| state.request_navigate(NavItem::About));
        assert!(!app.confirm_leave(Instant::now()), "asks again");
        let shown = texts(&mut app, &ctx);
        assert!(has(&shown, "could not be saved") && has(&shown, "disk is full"));
        assert!(has(&shown, "will be lost"));
        assert!(app.confirm_leave(Instant::now()));
        assert_eq!(app.state.screen(), Screen::About);
    }
}
