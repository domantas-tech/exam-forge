//! The "History" list on an exam's page, and saving finished attempts.

use std::time::Instant;

use eframe::egui::{self, RichText};

use super::progress::UnfinishedEntry;
use super::{ExamForgeApp, good_color};
use crate::history::{attempt_line, finished_attempt, result_text, saved_attempt};
use crate::library::ExamId;
use crate::library::attempts::{AttemptId, AttemptMode, AttemptSummary, best_attempt};
use crate::practice::PracticeSession;
use crate::state::Screen;

/// How many attempts are listed before "Show all" is clicked.
const SHORT_LIST: usize = 10;

/// What the user wants to delete, waiting for confirmation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PendingDelete {
    One(AttemptId),
    All,
}

/// The attempts of the opened exam.
#[derive(Debug, Default)]
pub(super) struct History {
    /// Newest first.
    pub(super) attempts: Vec<AttemptSummary>,
    /// IDs of the questions of the exam that were last answered wrong, in
    /// file order.
    pub(super) mistakes: Vec<String>,
    /// Why the attempts could not be read or deleted.
    error: Option<String>,
    pub(super) pending: Option<PendingDelete>,
    show_all: bool,
}

/// Something the user clicked in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HistoryAction {
    Open(AttemptId),
    Ask(PendingDelete),
    Delete(PendingDelete),
    Cancel,
    ShowAll,
}

impl ExamForgeApp {
    /// Reads the attempts of an exam. A failure is shown in the list and
    /// does not keep the exam from opening.
    pub(super) fn load_history(&mut self, id: ExamId) {
        self.history = History::default();
        if let Ok(library) = &self.library {
            match library.attempts(id) {
                Ok(attempts) => self.history.attempts = attempts,
                Err(err) => self.history.error = Some(err.to_string()),
            }
            match (library.mistakes(id), &self.opened) {
                (Ok(mistakes), Some(opened)) if opened.summary.id == id => {
                    self.history.mistakes = opened
                        .exam
                        .questions()
                        .filter(|q| mistakes.contains(&q.id))
                        .map(|q| q.id.clone())
                        .collect();
                }
                (Ok(_), _) => {}
                (Err(err), _) => self.history.error = Some(err.to_string()),
            }
        }
    }

    /// Stores the attempt that just ended. Called once, when the results
    /// are shown for the first time. The results stay on screen if it fails.
    pub(super) fn save_attempt(&mut self) {
        let Some((session, mode, seconds)) = self.finished_session() else {
            return;
        };
        let id = session.exam_id();
        let Some(attempt) = finished_attempt(session, mode, seconds) else {
            // Nothing to save, and nothing to continue either.
            let mut deleted = Ok(());
            if let Ok(library) = &mut self.library {
                deleted = library.delete_progress(id);
            }
            self.refresh();
            self.load_unfinished();
            if let Err(err) = deleted {
                self.status = Some(err.to_string());
            }
            return;
        };
        let saved = match (&mut self.library, &self.opened) {
            (Ok(library), Some(opened)) if opened.summary.id == id => library
                .add_attempt(id, &opened.text, &attempt)
                .map_err(|err| err.to_string()),
            _ => Err("The exam is no longer open.".to_string()),
        };
        match saved {
            Ok(_) => {
                self.refresh();
                self.load_history(id);
                self.load_unfinished();
            }
            Err(err) => {
                self.refresh();
                self.load_unfinished();
                let mut status = format!("This attempt could not be saved to your history: {err}");
                if matches!(self.unfinished, UnfinishedEntry::Ready { .. }) {
                    status.push_str(
                        "\nYour answers are kept: go back to the exam and click \"Continue\" to \
                         finish it again.",
                    );
                }
                self.status = Some(status);
            }
        }
    }

    /// The session that just ended, how it was taken and the seconds used,
    /// if they were measured.
    fn finished_session(&self) -> Option<(&PracticeSession, AttemptMode, Option<u64>)> {
        if self.state.screen() != Screen::Results {
            return None;
        }
        if let Some(session) = self.state.practice() {
            return Some((session, session.mode(), None));
        }
        let exam = self.state.exam()?;
        let seconds = exam.elapsed(Instant::now()).as_secs();
        Some((exam.finished()?, AttemptMode::Exam, Some(seconds)))
    }

    pub(super) fn history_ui(&mut self, ui: &mut egui::Ui, id: ExamId) {
        let history = &self.history;
        let mut action = None;

        ui.add_space(16.0);
        ui.label(RichText::new("History").strong());
        if let Some(error) = &history.error {
            ui.colored_label(ui.visuals().warn_fg_color, error);
        }
        let mut results = history.attempts.iter();
        let latest = results.find(|attempt| attempt.mode.is_exam_result());
        if let (Some(best), Some(latest)) = (best_attempt(&history.attempts), latest) {
            ui.label(format!("Best result: {}", result_text(best)));
            ui.label(format!("Latest result: {}", result_text(latest)));
        }
        if !history.attempts.is_empty() {
            ui.weak("Click an attempt to look at its answers.");
        } else if history.error.is_none() {
            ui.weak("No attempts yet. Every practice or exam you finish is saved here.");
        }

        let shown = if history.show_all {
            history.attempts.len()
        } else {
            SHORT_LIST
        };
        for attempt in history.attempts.iter().take(shown) {
            ui.horizontal_wrapped(|ui| {
                let color = match attempt.passed {
                    Some(true) => good_color(ui),
                    Some(false) => ui.visuals().error_fg_color,
                    None => ui.visuals().text_color(),
                };
                if ui
                    .link(RichText::new(attempt_line(attempt)).color(color))
                    .clicked()
                {
                    action = Some(HistoryAction::Open(attempt.id));
                }
                let one = PendingDelete::One(attempt.id);
                if history.pending == Some(one) {
                    confirm_ui(ui, "Delete this attempt?", one, &mut action);
                } else if ui.small_button("Delete").clicked() {
                    action = Some(HistoryAction::Ask(one));
                }
            });
        }

        ui.horizontal_wrapped(|ui| {
            let n = history.attempts.len();
            if n > shown && ui.button(format!("Show all {n}")).clicked() {
                action = Some(HistoryAction::ShowAll);
            }
            if history.pending == Some(PendingDelete::All) {
                let question = "Delete the whole history of this exam?";
                confirm_ui(ui, question, PendingDelete::All, &mut action);
            } else if (n > 0 || history.error.is_some())
                && ui.button("Delete all attempts").clicked()
            {
                action = Some(HistoryAction::Ask(PendingDelete::All));
            }
        });

        match action {
            Some(HistoryAction::Open(attempt)) => self.open_attempt(attempt),
            Some(HistoryAction::Ask(what)) => self.history.pending = Some(what),
            Some(HistoryAction::Delete(what)) => self.delete_history(id, what),
            Some(HistoryAction::Cancel) => self.history.pending = None,
            Some(HistoryAction::ShowAll) => self.history.show_all = true,
            None => {}
        }
    }

    /// Shows a stored attempt on the results screen.
    pub(super) fn open_attempt(&mut self, id: AttemptId) {
        let (Ok(library), Some(opened)) = (&self.library, &self.opened) else {
            return;
        };
        let attempt = match library.attempt(id) {
            Ok(Some(stored)) => saved_attempt(&stored, &opened.exam),
            Ok(None) => Err("This attempt was already deleted.".to_string()),
            Err(err) => Err(err.to_string()),
        };
        match attempt {
            Ok(attempt) => self.update_state(|state| state.show_attempt(attempt)),
            Err(err) => self.history.error = Some(err),
        }
    }

    pub(super) fn delete_history(&mut self, id: ExamId, what: PendingDelete) {
        let Ok(library) = &mut self.library else {
            return;
        };
        let deleted = match what {
            PendingDelete::One(attempt) => library.delete_attempt(attempt),
            PendingDelete::All => library.delete_attempts(id),
        };
        let show_all = self.history.show_all;
        self.load_history(id);
        self.history.show_all = show_all;
        if let Err(err) = deleted {
            self.history.error = Some(err.to_string());
        }
        self.refresh();
    }
}

fn confirm_ui(
    ui: &mut egui::Ui,
    question: &str,
    what: PendingDelete,
    action: &mut Option<HistoryAction>,
) {
    ui.label(question);
    if ui.button("Yes, delete").clicked() {
        *action = Some(HistoryAction::Delete(what));
    }
    if ui.button("Cancel").clicked() {
        *action = Some(HistoryAction::Cancel);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::super::review::tests::{click, has, texts};
    use super::*;
    use crate::exam_mode::ExamSession;
    use crate::library::Library;
    use crate::state::{AppState, NavItem};

    const CTFL: &str = include_str!("../../../../docs/examples/istqb-ctfl-sample-a-excerpt.md");

    /// The app on the page of a user's copy of the CTFL exam.
    fn app() -> (ExamForgeApp, ExamId) {
        let mut library = Library::open_in_memory().unwrap();
        let id = library.insert(CTFL).unwrap();
        let mut app = ExamForgeApp::with_library(Ok(library));
        app.open_exam(id);
        (app, id)
    }

    fn library(app: &mut ExamForgeApp) -> &mut Library {
        app.library.as_mut().unwrap()
    }

    fn start(app: &mut ExamForgeApp, id: ExamId) {
        let session = PracticeSession::new(id, &app.opened.as_ref().unwrap().exam).unwrap();
        app.update_state(|state| state.start_practice(session));
    }

    /// Answers the current question.
    fn answer(app: &mut ExamForgeApp, letter: char) {
        let session = app.state.practice_mut().unwrap();
        session.toggle(letter);
        assert!(session.check().is_some());
    }

    /// Practises with only the first question answered.
    fn practise(app: &mut ExamForgeApp, id: ExamId, letter: char) {
        start(app, id);
        answer(app, letter);
        app.update_state(AppState::finish_practice);
        app.update_state(|state| state.open_exam(id));
    }

    #[test]
    fn finishing_saves_once_and_retry_saves_another() {
        let (mut app, id) = app();
        let ctx = egui::Context::default();
        start(&mut app, id);
        answer(&mut app, 'b');
        app.update_state(AppState::finish_practice);
        assert_eq!(app.history.attempts.len(), 1);

        // Looking at a question and coming back does not save again.
        click(&mut app, &ctx, "Question 5");
        assert_eq!(app.state.screen(), Screen::Review);
        click(&mut app, &ctx, "‹ Back to results");
        texts(&mut app, &ctx);
        assert_eq!(library(&mut app).attempts(id).unwrap().len(), 1);

        // A second round without any answer is not saved.
        click(&mut app, &ctx, "Retry");
        app.update_state(AppState::finish_practice);
        assert_eq!(library(&mut app).attempts(id).unwrap().len(), 1);

        click(&mut app, &ctx, "Retry");
        answer(&mut app, 'a');
        app.update_state(AppState::finish_practice);
        let attempts = library(&mut app).attempts(id).unwrap();
        assert_eq!(attempts.len(), 2);
        assert_eq!(attempts[0].earned_points, 0);
        assert_eq!(attempts[1].earned_points, 1);
        assert_eq!(attempts[0].mode, AttemptMode::Practice);
        assert_eq!(attempts[0].seconds_used, None);
        assert!(app.status.is_none());
    }

    #[test]
    fn leaving_saves_nothing() {
        let (mut app, id) = app();
        start(&mut app, id);
        answer(&mut app, 'b');
        app.update_state(|state| state.request_navigate(NavItem::About));
        app.update_state(|state| state.confirm_leave(Instant::now()));
        assert_eq!(app.state.screen(), Screen::About);
        assert!(library(&mut app).attempts(id).unwrap().is_empty());
    }

    #[test]
    fn an_exam_that_runs_out_of_time_is_saved_with_its_time() {
        let (mut app, id) = app();
        let ctx = egui::Context::default();
        let now = Instant::now();
        let exam = &app.opened.as_ref().unwrap().exam;
        let session = ExamSession::new(id, exam, now).unwrap();
        app.update_state(|state| state.start_exam(session));
        app.state.exam_mut().unwrap().toggle('b');
        let end = now + Duration::from_secs(3600);
        app.update_state(|state| state.tick(end));
        app.update_state(|state| state.tick(end));

        let attempts = library(&mut app).attempts(id).unwrap();
        assert_eq!(attempts.len(), 1);
        assert_eq!(attempts[0].mode, AttemptMode::Exam);
        assert_eq!(attempts[0].seconds_used, Some(3600));
        assert_eq!(attempts[0].passed, Some(false));
        let stored = library(&mut app).attempt(attempts[0].id).unwrap().unwrap();
        assert_eq!(stored.answers.len(), 5, "the first section only");

        assert!(has(&texts(&mut app, &ctx), "The time ran out"));
        click(&mut app, &ctx, "Question 5");
        assert!(has(&texts(&mut app, &ctx), "You picked: b"));
        click(&mut app, &ctx, "‹ Back to results");
        click(&mut app, &ctx, "Retry");
        assert_eq!(app.state.screen(), Screen::Exam);
    }

    #[test]
    fn a_failed_save_still_shows_the_results() {
        let (mut app, id) = app();
        let ctx = egui::Context::default();
        library(&mut app).break_attempts_for_test();
        start(&mut app, id);
        answer(&mut app, 'b');
        app.update_state(AppState::finish_practice);
        let shown = texts(&mut app, &ctx);
        assert!(has(&shown, "could not be saved"));
        assert!(has(&shown, "disk is full"));
        assert!(has(&shown, "1 of 6 questions correct"));
    }

    #[test]
    fn history_and_library_show_the_results() {
        let (mut app, id) = app();
        let ctx = egui::Context::default();
        assert!(has(&texts(&mut app, &ctx), "No attempts yet"));
        practise(&mut app, id, 'b');
        practise(&mut app, id, 'a');
        let shown = texts(&mut app, &ctx);
        assert!(has(&shown, "Best result: 20% (1 / 5 points) · Not passed"));
        assert!(has(&shown, "Latest result: 0% (0 / 5 points) · Not passed"));

        app.update_state(AppState::back_to_library);
        let latest: Vec<_> = texts(&mut app, &ctx)
            .into_iter()
            .filter(|t| t.starts_with("Latest result:"))
            .collect();
        assert_eq!(latest.len(), 1, "the built-in exam has none");
        assert!(latest[0].contains("Practice · 0% (0 / 5 points)"));
    }

    #[test]
    fn old_attempts_open_after_questions_were_changed_or_removed() {
        let (mut app, id) = app();
        let ctx = egui::Context::default();
        practise(&mut app, id, 'b');
        let line = attempt_line(&app.history.attempts[0]);

        // Nothing changed yet.
        click(&mut app, &ctx, &line);
        assert_eq!(app.state.screen(), Screen::Results);
        let shown = texts(&mut app, &ctx);
        assert!(has(&shown, "Practice on 20"));
        assert!(!has(&shown, "since then"));
        assert!(!has(&shown, "Retry"));
        click(&mut app, &ctx, "Question 5");
        assert!(!has(&texts(&mut app, &ctx), "since this attempt"));

        // Question 5 gets another right answer, question 6 another number.
        let start = CTFL.find("@question 5").unwrap();
        let changed = CTFL[start..].replacen("@answer b", "@answer a", 1);
        let changed = changed.replacen("@question 6\n", "@question 600\n", 1);
        let changed = changed.replacen("@question 6\r\n", "@question 600\r\n", 1);
        let text = format!("{}{changed}", &CTFL[..start]);
        library(&mut app).update_text(id, &text).unwrap();
        app.open_exam(id);
        let attempts = app.history.attempts.len();

        click(&mut app, &ctx, &line);
        let shown = texts(&mut app, &ctx);
        assert!(has(
            &shown,
            "2 questions were changed or removed since then"
        ));
        assert!(has(&shown, "Main exam: 1 / 5 points (20%)"));
        click(&mut app, &ctx, "Question 5");
        let shown = texts(&mut app, &ctx);
        assert!(has(&shown, "This question was changed since this attempt."));
        assert!(has(&shown, "Correct"), "still right, as it was then");
        click(&mut app, &ctx, "Next ›");
        assert!(has(&texts(&mut app, &ctx), "no longer in the exam"));

        click(&mut app, &ctx, "‹ Back to results");
        click(&mut app, &ctx, "‹ Back to exam");
        assert_eq!(app.state.screen(), Screen::ExamDetail(id));
        assert_eq!(library(&mut app).attempts(id).unwrap().len(), attempts);
    }

    #[test]
    fn deleting_asks_first() {
        let (mut app, id) = app();
        let ctx = egui::Context::default();
        for _ in 0..3 {
            practise(&mut app, id, 'b');
        }
        let newest = app.history.attempts[0].id;

        click(&mut app, &ctx, "Delete");
        assert!(has(&texts(&mut app, &ctx), "Delete this attempt?"));
        click(&mut app, &ctx, "Cancel");
        assert_eq!(app.history.attempts.len(), 3);
        click(&mut app, &ctx, "Delete");
        click(&mut app, &ctx, "Yes, delete");
        assert_eq!(app.history.attempts.len(), 2);
        assert!(app.history.attempts.iter().all(|a| a.id != newest));

        click(&mut app, &ctx, "Delete all attempts");
        assert!(has(&texts(&mut app, &ctx), "Delete the whole history"));
        assert_eq!(app.history.attempts.len(), 2);
        click(&mut app, &ctx, "Yes, delete");
        assert!(app.history.attempts.is_empty());
        assert!(library(&mut app).attempts(id).unwrap().is_empty());
        assert!(app.latest.is_empty());
    }

    #[test]
    fn a_long_history_is_shortened() {
        let (mut app, id) = app();
        let ctx = egui::Context::default();
        for _ in 0..SHORT_LIST + 2 {
            practise(&mut app, id, 'b');
        }
        let rows = |app: &mut ExamForgeApp| {
            let shown = texts(app, &ctx);
            shown.iter().filter(|t| *t == "Delete").count()
        };
        assert_eq!(rows(&mut app), SHORT_LIST);
        click(&mut app, &ctx, "Show all 12");
        assert_eq!(rows(&mut app), SHORT_LIST + 2);
    }
}
