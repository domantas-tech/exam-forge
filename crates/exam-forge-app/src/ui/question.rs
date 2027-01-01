//! Drawing one question with its options and feedback. Shared by the
//! practice screen and the review screen.

use std::collections::BTreeSet;

use eframe::egui::{self, RichText};

use super::pictures::Pictures;
use super::{content, good_color};
use crate::practice::{self, QuestionResult};
use crate::review::letters;

/// Draws the question's details, its stem and how many options to pick.
pub(super) fn stem(ui: &mut egui::Ui, question: &eff::Question, pictures: &Pictures) {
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

/// Draws the options with the `picked` ones marked. Returns the option the
/// user clicked.
///
/// With `reveal` the options are read-only: the correct ones are green and
/// wrong picks are red.
pub(super) fn options(
    ui: &mut egui::Ui,
    question: &eff::Question,
    picked: &BTreeSet<char>,
    reveal: bool,
) -> Option<char> {
    let good = good_color(ui);
    let bad = ui.visuals().error_fg_color;
    let multi = question.select_count() > 1;
    let mut clicked = None;
    for option in &question.options {
        let selected = picked.contains(&option.letter);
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

/// Draws how the question went, with the correct answer if it was missed.
pub(super) fn verdict(ui: &mut egui::Ui, question: &eff::Question, result: QuestionResult) {
    let answer = letters(&question.answer);
    let bad = ui.visuals().error_fg_color;
    let (text, color) = match result {
        QuestionResult::Correct => ("Correct".to_string(), good_color(ui)),
        QuestionResult::Incorrect => (format!("Incorrect — answer: {answer}"), bad),
        QuestionResult::Unanswered => (
            format!("Not answered — answer: {answer}"),
            ui.visuals().warn_fg_color,
        ),
    };
    ui.add(egui::Label::new(RichText::new(text).color(color).strong().size(16.0)).wrap());
}

/// Draws the question's explanation, if it has one.
pub(super) fn explanation(ui: &mut egui::Ui, question: &eff::Question, pictures: &Pictures) {
    if let Some(explanation) = &question.explanation {
        ui.add_space(8.0);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Explanation").strong());
            ui.add_space(4.0);
            content::explanation(ui, explanation, pictures);
        });
    }
}
