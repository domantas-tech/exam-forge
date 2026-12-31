//! The "History" list on an exam's page, and saving finished attempts.

use eframe::egui::{self, RichText};

use super::{ExamForgeApp, good_color};
use crate::history::{attempt_line, finished_attempt, result_text};
use crate::library::ExamId;
use crate::library::attempts::{AttemptId, AttemptMode, AttemptSummary, best_attempt};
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
        }
    }

    /// Stores the attempt that just ended. Called once, when the results
    /// are shown for the first time. The results stay on screen if it fails.
    pub(super) fn save_attempt(&mut self) {
        let Some((session, mode, seconds)) = self.finished_session() else {
            return;
        };
        let Some(attempt) = finished_attempt(session, mode, seconds) else {
            return;
        };
        let id = session.exam_id();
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
            }
            Err(err) => {
                self.status = Some(format!(
                    "This attempt could not be saved to your history: {err}"
                ));
            }
        }
    }

    fn finished_session(
        &self,
    ) -> Option<(&crate::practice::PracticeSession, AttemptMode, Option<u64>)> {
        match self.state.screen() {
            Screen::Results => Some((self.state.practice()?, AttemptMode::Practice, None)),
            _ => None,
        }
    }

    pub(super) fn history_ui(&mut self, ui: &mut egui::Ui, id: ExamId) {
        let history = &self.history;
        let mut action = None;

        ui.add_space(16.0);
        ui.label(RichText::new("History").strong());
        if let Some(error) = &history.error {
            ui.colored_label(ui.visuals().warn_fg_color, error);
        }
        if let (Some(best), Some(latest)) =
            (best_attempt(&history.attempts), history.attempts.first())
        {
            ui.label(format!("Best result: {}", result_text(best)));
            ui.label(format!("Latest result: {}", result_text(latest)));
            ui.weak("Click an attempt to look at its answers.");
        } else if history.error.is_none() {
            ui.weak("No attempts yet. Every practice you finish is saved here.");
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

    fn open_attempt(&mut self, _id: AttemptId) {}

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
