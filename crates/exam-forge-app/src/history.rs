//! Turning finished sessions into stored attempts, and telling what became
//! of an attempt's questions since then.
//!
//! This module has no GUI dependencies and is unit-tested directly.

use eff::{Block, Exam, ExplanationPart, Question};

use crate::library::attempts::{AttemptAnswer, AttemptMode, AttemptSummary, NewAttempt};
use crate::practice::PracticeSession;

/// The attempt to store for a finished session, or `None` if no question
/// was answered.
pub fn finished_attempt(
    session: &PracticeSession,
    mode: AttemptMode,
    seconds_used: Option<u64>,
) -> Option<NewAttempt> {
    let score = session.score();
    if score.overall.answered == 0 {
        return None;
    }
    let answers = (0..session.len())
        .filter_map(|i| {
            Some(AttemptAnswer {
                question_id: session.question(i)?.id.clone(),
                picked: session.selection_of(i)?.iter().copied().collect(),
                result: session.result(i)?,
            })
        })
        .collect();
    Some(NewAttempt {
        mode,
        earned_points: score.main.tally.earned_points,
        total_points: score.main.tally.total_points,
        passed: score.passed,
        seconds_used,
        answers,
    })
}

/// What happened to a question after an attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestionChange {
    Changed,
    Removed,
}

impl QuestionChange {
    /// Shown to the user in the review.
    pub fn message(self) -> &'static str {
        match self {
            QuestionChange::Changed => {
                "This question was changed since this attempt. You see it as it was then."
            }
            QuestionChange::Removed => {
                "This question is no longer in the exam. You see it as it was then."
            }
        }
    }
}

/// Compares a question of an old attempt with the exam as it is now. `None`
/// if it is still the same. Moving it within the file is not a change.
pub fn change_since(then: &Question, now: &Exam) -> Option<QuestionChange> {
    match now.questions().find(|q| q.id == then.id) {
        None => Some(QuestionChange::Removed),
        Some(q) if without_lines(q) != without_lines(then) => Some(QuestionChange::Changed),
        Some(_) => None,
    }
}

/// The question without its line numbers in the exam file.
fn without_lines(question: &Question) -> Question {
    let mut question = question.clone();
    question.line = 0;
    for option in &mut question.options {
        option.line = 0;
    }
    let explanation = question.explanation.iter_mut().flat_map(|e| &mut e.parts);
    let explained = explanation.filter_map(|part| match part {
        ExplanationPart::Content(block) => Some(block),
        ExplanationPart::OptionNote { .. } => None,
    });
    for block in question.stem.blocks.iter_mut().chain(explained) {
        if let Block::Image(image) = block {
            image.line = 0;
        }
    }
    question
}

/// "80% (4 / 5 points)", with the verdict if there was a pass mark.
pub fn result_text(attempt: &AttemptSummary) -> String {
    let mut text = format!(
        "{}% ({} / {} {})",
        attempt.percent(),
        attempt.earned_points,
        attempt.total_points,
        if attempt.total_points == 1 {
            "point"
        } else {
            "points"
        }
    );
    match attempt.passed {
        Some(true) => text.push_str(" · Passed"),
        Some(false) => text.push_str(" · Not passed"),
        None => {}
    }
    text
}

/// "2027-01-31 18:05 · Exam · 80% (4 / 5 points) · Passed · 12:05".
pub fn attempt_line(attempt: &AttemptSummary) -> String {
    let mut line = format!(
        "{} · {} · {}",
        attempt.finished,
        attempt.mode.label(),
        result_text(attempt)
    );
    if let Some(seconds) = attempt.seconds_used {
        line.push_str(&format!(" · {}", time_text(seconds)));
    }
    line
}

/// "4:05 min" or "1:04:05 h".
fn time_text(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02} h")
    } else {
        format!("{minutes}:{seconds:02} min")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::practice::QuestionResult;

    const CTFL: &str = include_str!("../../../docs/examples/istqb-ctfl-sample-a-excerpt.md");

    fn exam(text: &str) -> Exam {
        eff::parse_eff(text).exam.unwrap()
    }

    #[test]
    fn a_finished_session_becomes_an_attempt() {
        let mut session = PracticeSession::new(1, &exam(CTFL)).unwrap();
        assert_eq!(
            finished_attempt(&session, AttemptMode::Practice, None),
            None
        );
        session.toggle('b');
        assert_eq!(
            finished_attempt(&session, AttemptMode::Practice, None),
            None,
            "picked but not checked is not an answer"
        );
        session.check();
        session.go_next();
        session.toggle('b');
        session.toggle('a');
        session.check();

        let attempt = finished_attempt(&session, AttemptMode::Exam, Some(60)).unwrap();
        assert_eq!(attempt.mode, AttemptMode::Exam);
        assert_eq!(attempt.seconds_used, Some(60));
        assert_eq!(attempt.earned_points, 1);
        assert_eq!(attempt.passed, Some(false));
        assert_eq!(attempt.answers.len(), 6);
        assert_eq!(attempt.answers[0].result, QuestionResult::Correct);
        assert_eq!(attempt.answers[1].picked, ['a', 'b']);
        assert_eq!(attempt.answers[1].result, QuestionResult::Incorrect);
        assert_eq!(attempt.answers[2].result, QuestionResult::Unanswered);
    }

    #[test]
    fn changed_and_removed_questions_are_told_apart() {
        let text = |stem: &str, id: &str| {
            format!(
                "@exam-forge 1\ntitle: T\nquestion_count: 1\n@question {id}\n@stem\n{stem}\n\n\
                 ![A map](images/a.png)\n@options\na) A\nb) B\n@answer a\n@end-exam\n"
            )
        };
        let then = exam(&text("One?", "1"));
        let question = then.questions().next().unwrap();
        assert_eq!(change_since(question, &then), None);
        // The same question further down in the file.
        let moved = text("One?", "1").replace("title: T\n", "title: T\nsource: S\n");
        assert_eq!(change_since(question, &exam(&moved)), None);
        assert_eq!(
            change_since(question, &exam(&text("Two?", "1"))),
            Some(QuestionChange::Changed)
        );
        assert_eq!(
            change_since(question, &exam(&text("One?", "2"))),
            Some(QuestionChange::Removed)
        );
    }

    #[test]
    fn attempt_line_leaves_out_what_is_unknown() {
        let mut attempt = AttemptSummary {
            id: 1,
            exam_id: 1,
            finished: "2027-01-31 18:05".to_string(),
            mode: AttemptMode::Exam,
            earned_points: 4,
            total_points: 5,
            passed: Some(true),
            seconds_used: Some(725),
        };
        assert_eq!(
            attempt_line(&attempt),
            "2027-01-31 18:05 · Exam · 80% (4 / 5 points) · Passed · 12:05 min"
        );
        attempt.mode = AttemptMode::Practice;
        attempt.passed = None;
        attempt.seconds_used = None;
        assert_eq!(
            attempt_line(&attempt),
            "2027-01-31 18:05 · Practice · 80% (4 / 5 points)"
        );
        assert_eq!(time_text(3_845), "1:04:05 h");
    }
}
