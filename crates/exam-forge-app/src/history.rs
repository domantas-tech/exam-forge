//! Turning finished sessions into stored attempts, and telling what became
//! of an attempt's questions since then.
//!
//! This module has no GUI dependencies and is unit-tested directly.

use eff::{Block, Exam, ExplanationPart, Question};

use std::time::Duration;

use crate::exam_mode::format_time;
use crate::library::attempts::{
    AttemptAnswer, AttemptMode, AttemptSummary, NewAttempt, StoredAttempt,
};
use crate::practice::{PracticeSession, Score, SectionScore, Tally, section_title};
use crate::review::{AnsweredQuestion, Attempt};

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
    let counted = if mode.is_exam_result() {
        score.main.tally
    } else {
        // Mistakes can come from any section.
        score.overall
    };
    Some(NewAttempt {
        mode,
        earned_points: counted.earned_points,
        total_points: counted.total_points,
        passed: score.passed,
        seconds_used,
        answers,
    })
}

/// Rebuilds a stored attempt for the results and review screens. The
/// questions are shown as they were then and compared with the exam as it is
/// `now`. Points, verdict and results are the stored ones, never worked out
/// again.
pub fn saved_attempt(stored: &StoredAttempt, now: &Exam) -> Result<Attempt, String> {
    let damaged = || "This attempt is damaged, so its answers cannot be shown.".to_string();
    let summary = &stored.summary;
    let then = eff::parse_eff(&stored.eff_text).exam.ok_or_else(damaged)?;
    let titles: Vec<String> = then.sections.iter().map(section_title).collect();
    let mut tallies = vec![Tally::default(); titles.len()];
    let mut overall = Tally::default();
    let mut questions = Vec::with_capacity(stored.answers.len());
    for answer in &stored.answers {
        let (index, question) = then
            .sections
            .iter()
            .enumerate()
            .find_map(|(i, section)| {
                let mut questions = section.questions.iter();
                Some((i, questions.find(|q| q.id == answer.question_id)?))
            })
            .ok_or_else(damaged)?;
        overall.add(question.points, answer.result);
        tallies[index].add(question.points, answer.result);
        questions.push(AnsweredQuestion {
            question: question.clone(),
            section: titles[index].clone(),
            picked: answer.picked.iter().copied().collect(),
            result: answer.result,
            change: change_since(question, now),
        });
    }
    let mut scores = titles
        .into_iter()
        .zip(tallies)
        .map(|(title, tally)| SectionScore { title, tally });
    let mut main = scores.next().ok_or_else(damaged)?;
    if summary.mode.is_exam_result() {
        main.tally.earned_points = summary.earned_points;
        main.tally.total_points = summary.total_points;
    }

    let mut notes = vec![format!("{} on {}", summary.mode.label(), summary.finished)];
    if let Some(seconds) = summary.seconds_used {
        notes.push(format!("Time used: {}", time_text(seconds)));
    }
    match questions.iter().filter(|q| q.change.is_some()).count() {
        0 => {}
        1 => notes.push(
            "1 question was changed or removed since then. Your score stays as it was.".to_string(),
        ),
        n => notes.push(format!(
            "{n} questions were changed or removed since then. Your score stays as it was."
        )),
    }
    Ok(Attempt {
        title: then.title.clone(),
        pass_percent: then.pass_percent.filter(|_| summary.mode.is_exam_result()),
        mistakes: summary.mode == AttemptMode::Mistakes,
        has_sections: summary.mode != AttemptMode::Exam && then.sections.len() > 1,
        notes,
        score: Score {
            main,
            additional: scores.filter(|s| s.tally.total > 0).collect(),
            overall,
            passed: summary.passed,
        },
        questions,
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

/// "2027-01-31 18:05 · Exam · 80% (4 / 5 points) · Passed · Time 12:05".
pub fn attempt_line(attempt: &AttemptSummary) -> String {
    let mut line = format!(
        "{} · {} · {}",
        attempt.finished,
        attempt.mode.label(),
        result_text(attempt)
    );
    if let Some(seconds) = attempt.seconds_used {
        line.push_str(&format!(" · Time {}", time_text(seconds)));
    }
    line
}

fn time_text(seconds: u64) -> String {
    format_time(Duration::from_secs(seconds))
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
    fn a_saved_attempt_shows_the_same_as_the_finished_one() {
        let now = exam(CTFL);
        saved_shows_the_same(PracticeSession::new(1, &now).unwrap(), "Practice");
        let ids: Vec<String> = now.questions().skip(2).map(|q| q.id.clone()).collect();
        saved_shows_the_same(
            PracticeSession::mistakes(1, &now, &ids).unwrap(),
            "Mistakes",
        );
    }

    fn saved_shows_the_same(mut session: PracticeSession, mode: &str) {
        let now = exam(CTFL);
        for letters in ["b", "ab", "", "d", "a", "b"] {
            letters.chars().for_each(|c| session.toggle(c));
            session.check();
            session.go_next();
        }
        let new = finished_attempt(&session, session.mode(), None).unwrap();
        let stored = StoredAttempt {
            summary: AttemptSummary {
                id: 1,
                exam_id: 1,
                finished: "2027-01-31 18:05".to_string(),
                mode: new.mode,
                earned_points: new.earned_points,
                total_points: new.total_points,
                passed: new.passed,
                seconds_used: None,
            },
            eff_text: CTFL.to_string(),
            answers: new.answers,
        };
        let mut shown = saved_attempt(&stored, &now).unwrap();
        assert_eq!(shown.notes, [format!("{mode} on 2027-01-31 18:05")]);
        shown.notes.clear();
        assert_eq!(shown, Attempt::from_session(&session));

        let broken = StoredAttempt {
            eff_text: "not an exam".to_string(),
            ..stored
        };
        assert!(
            saved_attempt(&broken, &now)
                .unwrap_err()
                .contains("damaged")
        );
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
            "2027-01-31 18:05 · Exam · 80% (4 / 5 points) · Passed · Time 12:05"
        );
        attempt.mode = AttemptMode::Practice;
        attempt.passed = None;
        attempt.seconds_used = None;
        assert_eq!(
            attempt_line(&attempt),
            "2027-01-31 18:05 · Practice · 80% (4 / 5 points)"
        );
        assert_eq!(time_text(3_845), "1:04:05");
    }
}
