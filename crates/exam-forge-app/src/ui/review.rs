//! The results screen's question list and the read-only review of one
//! question.

use eframe::egui::{self, RichText};

use super::{ExamForgeApp, good_color, question};
use crate::practice::QuestionResult;
use crate::review::Review;
use crate::state::AppState;

/// Something the user clicked in the list or the review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ReviewAction {
    Open(usize),
    OnlyMissed(bool),
    Previous,
    Next,
    Back,
}

/// The "Only wrong and unanswered" switch.
fn filter_ui(ui: &mut egui::Ui, review: &Review, action: &mut Option<ReviewAction>) {
    let mut on = review.only_missed();
    if ui.checkbox(&mut on, "Only wrong and unanswered").changed() {
        *action = Some(ReviewAction::OnlyMissed(on));
    }
}

fn all_correct_ui(ui: &mut egui::Ui) {
    let text = RichText::new("Well done! You got every question right, so nothing is left to fix.")
        .color(good_color(ui))
        .strong();
    ui.add(egui::Label::new(text).wrap());
}

/// "Previous" and "Next".
fn move_buttons(ui: &mut egui::Ui, review: &Review, action: &mut Option<ReviewAction>) {
    let (place, total) = review.position().unwrap_or((0, 0));
    if ui
        .add_enabled(place > 0, egui::Button::new("‹ Previous"))
        .clicked()
    {
        *action = Some(ReviewAction::Previous);
    }
    if ui
        .add_enabled(place + 1 < total, egui::Button::new("Next ›"))
        .clicked()
    {
        *action = Some(ReviewAction::Next);
    }
}

/// Draws how every question went. Each row opens its review.
pub(super) fn question_list(ui: &mut egui::Ui, review: &Review) -> Option<ReviewAction> {
    let mut action = None;
    let good = good_color(ui);
    let bad = ui.visuals().error_fg_color;
    let attempt = review.attempt();

    ui.weak("Click a question to review it.");
    filter_ui(ui, review, &mut action);
    ui.add_space(4.0);
    if attempt.all_correct() {
        all_correct_ui(ui);
        ui.add_space(4.0);
    }
    egui::Grid::new("results")
        .striped(true)
        .num_columns(if attempt.has_sections { 3 } else { 2 })
        .show(ui, |ui| {
            for i in review.shown() {
                let Some(item) = attempt.questions.get(i) else {
                    continue;
                };
                let (color, text) = match item.result {
                    QuestionResult::Correct => (good, "Correct"),
                    QuestionResult::Incorrect => (bad, "Incorrect"),
                    QuestionResult::Unanswered => (ui.visuals().weak_text_color(), "Not answered"),
                };
                let mut clicked = ui.link(format!("Question {}", item.question.id)).clicked();
                let mut cell = |text: RichText| {
                    clicked |= ui
                        .add(egui::Label::new(text).sense(egui::Sense::click()))
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked();
                };
                if attempt.has_sections {
                    cell(RichText::new(&item.section).weak());
                }
                cell(RichText::new(text).color(color));
                if clicked {
                    action = Some(ReviewAction::Open(i));
                }
                ui.end_row();
            }
        });
    action
}

impl ExamForgeApp {
    /// The read-only review of one question.
    pub(super) fn review_ui(&mut self, ui: &mut egui::Ui) {
        let Some(review) = self.state.review() else {
            ui.label("There is nothing to review.");
            if ui.button("‹ Library").clicked() {
                self.update_state(AppState::back_to_library);
            }
            return;
        };
        let mut action = None;

        ui.horizontal_wrapped(|ui| {
            if ui.button("‹ Back to results").clicked() {
                action = Some(ReviewAction::Back);
            }
            move_buttons(ui, review, &mut action);
            filter_ui(ui, review, &mut action);
        });
        ui.add_space(8.0);
        ui.label(RichText::new(&review.attempt().title).weak());

        if let (Some(item), Some((place, total))) = (review.current(), review.position()) {
            let what = if review.only_missed() {
                "Wrong or unanswered question"
            } else {
                "Question"
            };
            ui.label(RichText::new(format!("{what} {} / {total}", place + 1)).strong());
            ui.add_space(8.0);
            if let Some(change) = item.change {
                let text = RichText::new(change.message()).color(ui.visuals().warn_fg_color);
                ui.add(egui::Label::new(text).wrap());
                ui.add_space(8.0);
            }
            question::stem(ui, &item.question, &self.pictures);
            question::options(ui, &item.question, &item.picked, true);
            ui.add_space(12.0);
            question::verdict(ui, &item.question, item.result);
            ui.label(item.picked_text());
            question::explanation(ui, &item.question, &self.pictures);
            // Again below a long explanation, where the reader ends up.
            ui.add_space(12.0);
            ui.horizontal(|ui| move_buttons(ui, review, &mut action));
        } else {
            ui.add_space(8.0);
            all_correct_ui(ui);
        }

        if let Some(action) = action {
            self.apply_review(action);
        }
    }

    pub(super) fn apply_review(&mut self, action: ReviewAction) {
        match action {
            ReviewAction::Open(index) => self.update_state(|state| state.open_review(index)),
            ReviewAction::Back => self.update_state(AppState::back_to_results),
            ReviewAction::OnlyMissed(on) => {
                if let Some(review) = self.state.review_mut() {
                    review.set_only_missed(on);
                }
            }
            ReviewAction::Previous => {
                if let Some(review) = self.state.review_mut() {
                    review.go_previous();
                }
            }
            ReviewAction::Next => {
                if let Some(review) = self.state.review_mut() {
                    review.go_next();
                }
            }
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::library::Library;
    use crate::practice::PracticeSession;
    use crate::state::Screen;

    /// The app on the results of the built-in exam after these picks; an
    /// empty string leaves the question unanswered.
    fn results(picks: [&str; 6]) -> ExamForgeApp {
        let mut app = ExamForgeApp::with_library(Ok(Library::open_in_memory().unwrap()));
        let id = app.exams[0].id;
        app.open_exam(id);
        let mut session = PracticeSession::new(id, &app.opened.as_ref().unwrap().exam).unwrap();
        for letters in picks {
            letters.chars().for_each(|c| session.toggle(c));
            session.check();
            session.go_next();
        }
        app.update_state(|state| state.start_practice(session));
        app.update_state(AppState::finish_practice);
        app
    }

    /// Draws the current screen without a window. Returns its texts with
    /// their positions.
    fn draw(
        app: &mut ExamForgeApp,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> Vec<(String, egui::Pos2)> {
        fn collect(shape: &egui::Shape, out: &mut Vec<(String, egui::Pos2)>) {
            match shape {
                egui::Shape::Text(text) => out.push((
                    text.galley.text().to_string(),
                    text.pos + text.galley.size() / 2.0,
                )),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
                _ => {}
            }
        }
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 3000.0),
            )),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| app.screen_ui(ui));
        output.textures_delta.clear(); // nothing is painted
        let mut texts = Vec::new();
        for clipped in &output.shapes {
            collect(&clipped.shape, &mut texts);
        }
        texts
    }

    pub(in crate::ui) fn texts(app: &mut ExamForgeApp, ctx: &egui::Context) -> Vec<String> {
        draw(app, ctx, Vec::new()); // sizes settle in the first frame
        draw(app, ctx, Vec::new())
            .into_iter()
            .map(|(text, _)| text)
            .collect()
    }

    /// Clicks the first text that is exactly `label`.
    pub(in crate::ui) fn click(app: &mut ExamForgeApp, ctx: &egui::Context, label: &str) {
        draw(app, ctx, Vec::new());
        let pos = draw(app, ctx, Vec::new())
            .into_iter()
            .find(|(text, _)| text == label)
            .unwrap_or_else(|| panic!("{label:?} is on the screen"))
            .1;
        for pressed in [true, false] {
            let button = egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            draw(app, ctx, vec![egui::Event::PointerMoved(pos), button]);
        }
    }

    pub(in crate::ui) fn has(texts: &[String], wanted: &str) -> bool {
        texts.iter().any(|t| t.contains(wanted))
    }

    #[test]
    fn clicking_through_the_filtered_review_and_back() {
        // Right, wrong (one of two), right, not answered, right, wrong.
        let mut app = results(["b", "ab", "b", "", "a", "b"]);
        let ctx = egui::Context::default();

        click(&mut app, &ctx, "Question 5");
        assert_eq!(app.state.screen(), Screen::Review);
        let shown = texts(&mut app, &ctx);
        assert!(has(&shown, "Question 1 / 6"));
        assert!(has(&shown, "You picked: b"));
        assert!(has(&shown, "Explanation"));

        click(&mut app, &ctx, "Only wrong and unanswered");
        let shown = texts(&mut app, &ctx);
        assert!(has(&shown, "Wrong or unanswered question 1 / 3"));
        assert!(has(&shown, "Incorrect — answer: a, e"));
        assert!(has(&shown, "You picked: a, b"));

        click(&mut app, &ctx, "Next ›");
        let shown = texts(&mut app, &ctx);
        assert!(has(&shown, "Wrong or unanswered question 2 / 3"));
        assert!(has(&shown, "Not answered — answer: d"));

        click(&mut app, &ctx, "‹ Back to results");
        assert_eq!(app.state.screen(), Screen::Results);
        let shown = texts(&mut app, &ctx);
        assert!(has(&shown, "3 of 6 questions correct, 5 answered."));
        assert!(!has(&shown, "Question 5"), "still filtered");
        assert!(has(&shown, "Question 6"));
        assert!(has(&shown, "Question 23"));

        // The result text opens the question too.
        click(&mut app, &ctx, "Not answered");
        assert!(has(&texts(&mut app, &ctx), "Not answered — answer: d"));
    }

    #[test]
    fn all_correct_says_so() {
        let mut app = results(["b", "ae", "b", "d", "a", "a"]);
        let ctx = egui::Context::default();
        assert!(has(&texts(&mut app, &ctx), "Well done!"));
        click(&mut app, &ctx, "Question 6");
        assert!(!has(&texts(&mut app, &ctx), "Well done!"));
        click(&mut app, &ctx, "Only wrong and unanswered");
        let shown = texts(&mut app, &ctx);
        assert!(has(&shown, "Well done!"));
        assert!(!has(&shown, "You picked"));
        click(&mut app, &ctx, "‹ Back to results");
        assert_eq!(app.state.screen(), Screen::Results);
    }

    #[test]
    fn an_attempt_without_a_session_uses_the_same_screens() {
        let mut app = results(["b", "ab", "b", "", "a", "b"]);
        let attempt = app.state.review().unwrap().attempt().clone();
        let ctx = egui::Context::default();
        assert!(has(&texts(&mut app, &ctx), "Retry"));

        app.update_state(AppState::back_to_library);
        app.update_state(|state| state.show_attempt(attempt));
        let shown = texts(&mut app, &ctx);
        assert!(has(&shown, "3 of 6 questions correct"));
        assert!(!has(&shown, "Retry"), "there is no session to repeat");
        click(&mut app, &ctx, "Question 6");
        assert!(has(&texts(&mut app, &ctx), "You picked: a, b"));
    }
}
