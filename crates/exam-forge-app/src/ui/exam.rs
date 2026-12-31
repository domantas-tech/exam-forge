//! The exam screen and its results.
//!
//! While the exam runs, nothing drawn here may depend on the right answers.

use std::time::Instant;

use eframe::egui::{self, RichText};

use super::{
    CONTENT_MAX_WIDTH, ExamForgeApp, confirm_ui, options_ui, plural, question_ui, score_ui,
};
use crate::exam_mode::{ExamSession, format_time};
use crate::state::{AppState, NavItem, PendingLeave};

/// Highest the list of question numbers gets before it scrolls.
const NUMBERS_MAX_HEIGHT: f32 = 92.0;

/// Something the user clicked on the exam screen.
enum ExamAction {
    Toggle(char),
    GoTo(usize),
    Finish,
    Leave,
    Confirm,
    Cancel,
}

impl ExamForgeApp {
    /// Keeps the window open while a running exam asks for confirmation.
    pub(super) fn guard_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && self.state.request_close() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
    }

    pub(super) fn exam_ui(&mut self, ui: &mut egui::Ui, now: Instant) {
        let Some(exam) = self.state.exam() else {
            return;
        };
        // Keeps the clock going, and ends the exam, without any input.
        ui.ctx().request_repaint_after(exam.next_tick(now));

        let mut action = None;
        let pending = self.state.pending_leave();

        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                clock_ui(ui, exam, now);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(exam.title()).weak()).truncate());
                });
            });
        });
        ui.add_space(4.0);
        if let Some(pending) = pending {
            match confirm_ui(ui, &confirm_text(pending, exam.unanswered())) {
                Some(true) => action = Some(ExamAction::Confirm),
                Some(false) => action = Some(ExamAction::Cancel),
                None => {}
            }
            ui.add_space(4.0);
        }

        // While a confirmation is open, answer it first.
        ui.add_enabled_ui(pending.is_none(), |ui| {
            if let Some(index) = numbers_ui(ui, exam) {
                action = Some(ExamAction::GoTo(index));
            }
            ui.horizontal(|ui| {
                ui.label(format!(
                    "{} of {} answered (filled numbers)",
                    exam.len() - exam.unanswered(),
                    exam.len()
                ));
                if ui.button("Finish exam").clicked() {
                    action = Some(ExamAction::Finish);
                }
                if ui
                    .button("Leave exam")
                    .on_hover_text("Stop without a score.")
                    .clicked()
                {
                    action = Some(ExamAction::Leave);
                }
            });
            ui.separator();

            let index = exam.current_index();
            // A new scroll position for every question.
            egui::ScrollArea::vertical()
                .id_salt(("exam question", index))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_max_width(CONTENT_MAX_WIDTH.min(ui.available_width()));
                    let question = exam.current_question();
                    ui.label(
                        RichText::new(format!("Question {} / {}", index + 1, exam.len())).strong(),
                    );
                    question_ui(ui, question, &self.pictures);
                    if let Some(letter) = options_ui(ui, question, exam.selection(), false) {
                        action = Some(ExamAction::Toggle(letter));
                    }
                    let picked = exam.selection().len();
                    if picked > 0 && !exam.is_answered(index) {
                        let more = question.select_count().saturating_sub(picked);
                        ui.weak(format!(
                            "Pick {more} more {}, or this question counts as unanswered.",
                            plural(more, "option")
                        ));
                    }
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(index > 0, egui::Button::new("‹ Previous"))
                            .clicked()
                        {
                            action = Some(ExamAction::GoTo(index.saturating_sub(1)));
                        }
                        if ui
                            .add_enabled(index + 1 < exam.len(), egui::Button::new("Next ›"))
                            .clicked()
                        {
                            action = Some(ExamAction::GoTo(index + 1));
                        }
                    });
                });
        });

        match action {
            Some(ExamAction::Toggle(letter)) => {
                if let Some(exam) = self.state.exam_mut() {
                    exam.toggle(letter);
                }
            }
            Some(ExamAction::GoTo(index)) => {
                if let Some(exam) = self.state.exam_mut() {
                    exam.go_to(index);
                }
            }
            Some(ExamAction::Finish) => self.update_state(AppState::request_finish_exam),
            Some(ExamAction::Leave) => {
                self.update_state(|state| state.request_navigate(NavItem::Library));
            }
            Some(ExamAction::Confirm) => {
                self.update_state(|state| state.confirm_leave(now));
                if pending == Some(PendingLeave::CloseApp) {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Some(ExamAction::Cancel) => self.update_state(AppState::cancel_leave),
            None => {}
        }
    }

    pub(super) fn exam_results_ui(&mut self, ui: &mut egui::Ui, now: Instant) {
        let Some((exam, session)) = self.state.exam().and_then(|e| Some((e, e.finished()?))) else {
            return;
        };
        ui.heading("Exam results");
        ui.label(RichText::new(exam.title()).weak());
        ui.add_space(8.0);
        if exam.time_is_up(now) {
            ui.label(RichText::new("The time ran out, so the exam ended.").strong());
        }
        let used = format_time(exam.elapsed(now));
        ui.label(match exam.limit() {
            Some(limit) => format!("Time used: {used} of {}", format_time(limit)),
            None => format!("Time used: {used}"),
        });
        ui.add_space(8.0);
        score_ui(ui, session);

        ui.add_space(16.0);
        let (back, retry) = ui
            .horizontal(|ui| {
                (
                    ui.button("‹ Back to library").clicked(),
                    ui.button("Retry").clicked(),
                )
            })
            .inner;
        if back {
            self.update_state(AppState::back_to_library);
        } else if retry {
            self.update_state(|state| state.restart_exam(now));
        }
    }
}

fn clock_ui(ui: &mut egui::Ui, exam: &ExamSession, now: Instant) {
    let mut text = RichText::new(format!(" {} ", exam.clock(now)))
        .size(18.0)
        .strong();
    if exam.time_is_short(now) {
        let visuals = ui.visuals();
        text = text
            .color(visuals.extreme_bg_color)
            .background_color(visuals.error_fg_color);
    }
    ui.label(text);
}

/// The question numbers: filled when answered, outlined for the current
/// question. Returns the index that was clicked.
fn numbers_ui(ui: &mut egui::Ui, exam: &ExamSession) -> Option<usize> {
    let mut clicked = None;
    egui::ScrollArea::vertical()
        .id_salt("exam numbers")
        .max_height(NUMBERS_MAX_HEIGHT)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for index in 0..exam.len() {
                    let answered = exam.is_answered(index);
                    let visuals = ui.visuals();
                    let mut text = RichText::new((index + 1).to_string());
                    let mut button_fill = visuals.extreme_bg_color;
                    if answered {
                        text = text.color(visuals.selection.stroke.color);
                        button_fill = visuals.selection.bg_fill;
                    }
                    let stroke = if index == exam.current_index() {
                        egui::Stroke::new(2.0, visuals.strong_text_color())
                    } else {
                        visuals.widgets.noninteractive.bg_stroke
                    };
                    let button = egui::Button::new(text)
                        .fill(button_fill)
                        .stroke(stroke)
                        .min_size(egui::vec2(34.0, 24.0));
                    let hover = if answered { "Answered" } else { "Not answered" };
                    if ui.add(button).on_hover_text(hover).clicked() {
                        clicked = Some(index);
                    }
                }
            });
        });
    clicked
}

fn confirm_text(pending: PendingLeave, unanswered: usize) -> String {
    match pending {
        PendingLeave::Navigate(item) => format!(
            "Leave the exam and open {}? Your answers will be lost and there is no score.",
            item.label()
        ),
        PendingLeave::CloseApp => {
            "Leave the exam and close Exam Forge? Your answers will be lost and there is no score."
                .to_string()
        }
        PendingLeave::FinishExam | PendingLeave::EndPractice => match unanswered {
            0 => "Finish the exam and see your score? All questions are answered.".to_string(),
            1 => "Finish the exam and see your score? 1 question is unanswered and earns no \
                  points."
                .to_string(),
            n => format!(
                "Finish the exam and see your score? {n} questions are unanswered and earn no \
                 points."
            ),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::library::Library;
    use crate::state::Screen;

    const CTFL: &str = include_str!("../../../../docs/examples/istqb-ctfl-sample-a-excerpt.md");

    fn app_with(exam: &eff::Exam, now: Instant) -> ExamForgeApp {
        let mut app = ExamForgeApp::with_library(Ok(Library::open_in_memory().unwrap()));
        let session = ExamSession::new(1, exam, now).unwrap();
        app.update_state(|state| state.start_exam(session));
        app
    }

    /// Draws the exam or its results, and returns everything drawn, as text.
    fn draw(app: &mut ExamForgeApp, now: Instant) -> (String, Duration) {
        let ctx = egui::Context::default();
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 2000.0),
            )),
            ..Default::default()
        };
        let mut show = || {
            let mut output = ctx.run_ui(input(), |ui| match app.state.screen() {
                Screen::Exam => app.exam_ui(ui, now),
                _ => app.exam_results_ui(ui, now),
            });
            output.textures_delta.clear();
            output
        };
        // The first frames only measure.
        show();
        show();
        let output = show();
        let delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        (format!("{:?}", output.shapes), delay)
    }

    #[test]
    fn nothing_drawn_during_the_exam_depends_on_the_right_answer() {
        let now = Instant::now();
        let exam = eff::parse_eff(CTFL).exam.unwrap();
        // The same exam with other right answers and no explanations.
        let mut other = exam.clone();
        for question in &mut other.sections[0].questions {
            question.explanation = None;
            let n = question.answer.len();
            let wrong = question.options.iter().map(|o| o.letter);
            question.answer = wrong
                .filter(|l| !question.answer.contains(l))
                .take(n)
                .collect();
            assert_eq!(question.answer.len(), n);
        }

        let mut a = app_with(&exam, now);
        let mut b = app_with(&other, now);
        for index in 0..5 {
            for letter in ['a', 'b', 'e'] {
                for app in [&mut a, &mut b] {
                    let session = app.state.exam_mut().unwrap();
                    session.go_to(index);
                    session.toggle(letter);
                }
                let (drawn, _) = draw(&mut a, now);
                assert!(drawn.contains("Finish exam"));
                assert!(!drawn.contains("Check") && !drawn.contains("Explanation"));
                assert_eq!(drawn, draw(&mut b, now).0, "question {index}");
            }
        }

        // The comparison is meaningful: the results do differ.
        for app in [&mut a, &mut b] {
            app.state.request_finish_exam();
            app.state.confirm_leave(now);
        }
        assert_ne!(draw(&mut a, now).0, draw(&mut b, now).0);
    }

    #[test]
    fn the_clock_asks_for_the_next_frame_by_itself() {
        let now = Instant::now();
        let mut app = app_with(&eff::parse_eff(CTFL).exam.unwrap(), now);
        let (drawn, delay) = draw(&mut app, now + Duration::from_millis(300));
        assert!(drawn.contains("Time left 1:00:00"));
        assert!(delay <= Duration::from_millis(700), "{delay:?}");
    }

    #[test]
    fn the_clock_fits_in_the_smallest_window() {
        let now = Instant::now();
        let mut app = app_with(&eff::parse_eff(CTFL).exam.unwrap(), now);
        app.state.request_finish_exam();
        // The smallest window without the side menu.
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(440.0, 420.0));
        let ctx = egui::Context::default();
        let mut clock = None;
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| app.exam_ui(ui, now));
            output.textures_delta.clear();
            clock = output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text().contains("Time left") => {
                    Some(s.shape.visual_bounding_rect())
                }
                _ => None,
            });
        }
        let clock = clock.unwrap();
        assert!(screen.contains_rect(clock), "{clock:?}");
    }

    #[test]
    fn results_show_points_verdict_and_time() {
        let now = Instant::now();
        let mut app = app_with(&eff::parse_eff(CTFL).exam.unwrap(), now);
        app.state.exam_mut().unwrap().toggle('b');
        let end = now + Duration::from_secs(3600);
        app.state.tick(end);
        let (drawn, _) = draw(&mut app, end);
        for text in [
            "Main exam: 1 / 5 points (20%) — Not passed",
            "Time used: 1:00:00 of 1:00:00",
            "The time ran out",
        ] {
            assert!(drawn.contains(text), "{text}");
        }
    }

    #[test]
    fn finishing_says_how_many_are_unanswered() {
        let text = |n| confirm_text(PendingLeave::FinishExam, n);
        assert!(text(0).contains("All questions are answered"));
        assert!(text(1).contains("1 question is unanswered"));
        assert!(text(7).contains("7 questions are unanswered"));
    }
}
