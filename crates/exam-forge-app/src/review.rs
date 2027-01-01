//! Looking back at a finished attempt: which questions went how, and moving
//! through them one at a time.
//!
//! An [`Attempt`] holds everything the results and review screens show and
//! does not depend on a running session. It does not matter how the attempt
//! was made (practice, exam mode) or whether it was just finished or comes
//! from somewhere else, such as a saved attempt.
//!
//! This module has no GUI dependencies and is unit-tested directly.

use std::collections::BTreeSet;

use crate::history::QuestionChange;
use crate::library::attempts::AttemptMode;
use crate::practice::{PracticeSession, QuestionResult, Score};

/// One question of an attempt, with what the user did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnsweredQuestion {
    pub question: eff::Question,
    /// Title of the section the question belongs to.
    pub section: String,
    /// The options the user picked. An unanswered question can have some:
    /// picked, but never checked.
    pub picked: BTreeSet<char>,
    pub result: QuestionResult,
    /// What happened to the question since a saved attempt.
    pub change: Option<QuestionChange>,
}

impl AnsweredQuestion {
    /// What the user picked, in words.
    pub fn picked_text(&self) -> String {
        let letters = letters(&self.picked);
        match (self.result, self.picked.is_empty()) {
            (_, true) => "You picked nothing.".to_string(),
            (QuestionResult::Unanswered, false) => {
                format!(
                    "You picked {letters}, but did not finish the question, so it does not count."
                )
            }
            (_, false) => format!("You picked: {letters}"),
        }
    }
}

/// "a, e".
pub fn letters<'a>(letters: impl IntoIterator<Item = &'a char>) -> String {
    let letters: Vec<String> = letters.into_iter().map(char::to_string).collect();
    letters.join(", ")
}

/// A finished attempt at an exam.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    /// Title of the exam.
    pub title: String,
    pub pass_percent: Option<u8>,
    /// Whether only questions that went wrong before were asked.
    pub mistakes: bool,
    /// Whether the exam has more than one section.
    pub has_sections: bool,
    /// Lines shown above the score, such as the time used.
    pub notes: Vec<String>,
    pub score: Score,
    /// Every question, in the order it was asked.
    pub questions: Vec<AnsweredQuestion>,
}

impl Attempt {
    /// The attempt as it stands in `session`.
    pub fn from_session(session: &PracticeSession) -> Self {
        let questions = (0..session.len())
            .filter_map(|i| {
                Some(AnsweredQuestion {
                    question: session.question(i)?.clone(),
                    section: session.section_title_of(i).unwrap_or_default().to_string(),
                    picked: session.selection_of(i)?.clone(),
                    result: session.result(i)?,
                    change: None,
                })
            })
            .collect();
        Attempt {
            title: session.title().to_string(),
            pass_percent: session.pass_percent(),
            mistakes: session.mode() == AttemptMode::Mistakes,
            has_sections: session.section_count() > 1,
            notes: Vec::new(),
            score: session.score(),
            questions,
        }
    }

    /// IDs of the wrong and unanswered questions that are still in `exam`.
    pub fn missed_in(&self, exam: &eff::Exam) -> Vec<String> {
        self.questions
            .iter()
            .filter(|q| q.result != QuestionResult::Correct)
            .map(|q| &q.question.id)
            .filter(|id| exam.questions().any(|q| q.id == **id))
            .cloned()
            .collect()
    }

    /// Whether every question was answered correctly.
    pub fn all_correct(&self) -> bool {
        self.questions
            .iter()
            .all(|q| q.result == QuestionResult::Correct)
    }
}

/// Looking through an attempt, with the "Only wrong and unanswered" switch.
#[derive(Debug, Clone)]
pub struct Review {
    attempt: Attempt,
    only_missed: bool,
    /// Index of the question the review screen is on.
    current: usize,
}

impl Review {
    pub fn new(attempt: Attempt) -> Self {
        Review {
            attempt,
            only_missed: false,
            current: 0,
        }
    }

    pub fn attempt(&self) -> &Attempt {
        &self.attempt
    }

    /// Whether only wrong and unanswered questions are shown.
    pub fn only_missed(&self) -> bool {
        self.only_missed
    }

    /// Turns the switch on or off. If that hides the current question, the
    /// next shown one becomes current, or else the last one before it.
    pub fn set_only_missed(&mut self, on: bool) {
        self.only_missed = on;
        let shown = self.shown();
        let nearest = shown
            .iter()
            .find(|i| **i >= self.current)
            .or_else(|| shown.last());
        if let Some(&index) = nearest {
            self.current = index;
        }
    }

    /// Indexes of the questions the switch lets through, in order.
    pub fn shown(&self) -> Vec<usize> {
        self.attempt
            .questions
            .iter()
            .enumerate()
            .filter(|(_, q)| !self.only_missed || q.result != QuestionResult::Correct)
            .map(|(i, _)| i)
            .collect()
    }

    /// Goes to the question at `index`. Returns `false` (and stays) if it is
    /// not shown.
    pub fn open(&mut self, index: usize) -> bool {
        let shown = self.shown().contains(&index);
        if shown {
            self.current = index;
        }
        shown
    }

    /// Index of the current question in the attempt.
    pub fn current_index(&self) -> usize {
        self.current
    }

    /// The current question, or `None` if the switch hides every question.
    pub fn current(&self) -> Option<&AnsweredQuestion> {
        self.position()?;
        self.attempt.questions.get(self.current)
    }

    /// The 0-based place of the current question among the shown ones, and
    /// how many are shown.
    pub fn position(&self) -> Option<(usize, usize)> {
        let shown = self.shown();
        let place = shown.iter().position(|i| *i == self.current)?;
        Some((place, shown.len()))
    }

    /// Goes to the next shown question. Returns `false` on the last one.
    pub fn go_next(&mut self) -> bool {
        let next = self.shown().into_iter().find(|i| *i > self.current);
        next.is_some_and(|i| self.open(i))
    }

    /// Goes to the previous shown question. Returns `false` on the first one.
    pub fn go_previous(&mut self) -> bool {
        let previous = self.shown().into_iter().rfind(|i| *i < self.current);
        previous.is_some_and(|i| self.open(i))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTFL: &str = include_str!("../../../docs/examples/istqb-ctfl-sample-a-excerpt.md");

    /// The right answers to the six CTFL questions. The second one has two.
    const RIGHT: [&str; 6] = ["b", "ae", "b", "d", "a", "a"];

    /// Reviews the CTFL exam after picking these letters; an empty string
    /// leaves the question unanswered.
    fn review(picks: [&str; 6]) -> Review {
        let exam = eff::parse_eff(CTFL).exam.unwrap();
        let mut session = PracticeSession::new(1, &exam).unwrap();
        for letters in picks {
            letters.chars().for_each(|c| session.toggle(c));
            session.check();
            session.go_next();
        }
        Review::new(Attempt::from_session(&session))
    }

    #[test]
    fn attempt_keeps_picks_and_results() {
        // Right, right (two options), wrong, unanswered, right, wrong.
        let review = review(["b", "ae", "a", "", "a", "b"]);
        let attempt = review.attempt();
        assert!(attempt.title.starts_with("ISTQB CTFL"));
        assert_eq!(attempt.pass_percent, Some(65));
        assert!(attempt.has_sections);
        assert_eq!(attempt.score.overall.correct, 3);
        let results: Vec<_> = attempt.questions.iter().map(|q| q.result).collect();
        assert_eq!(
            results,
            [
                QuestionResult::Correct,
                QuestionResult::Correct,
                QuestionResult::Incorrect,
                QuestionResult::Unanswered,
                QuestionResult::Correct,
                QuestionResult::Incorrect,
            ]
        );
        assert_eq!(attempt.questions[1].picked_text(), "You picked: a, e");
        assert_eq!(attempt.questions[2].picked_text(), "You picked: a");
        assert_eq!(attempt.questions[3].picked_text(), "You picked nothing.");
        assert_eq!(attempt.questions[5].section, "Additional questions");
        assert!(!attempt.all_correct());
    }

    #[test]
    fn half_answered_multi_select_is_unanswered_but_keeps_the_pick() {
        let review = review(["b", "a", "b", "d", "a", "a"]);
        let question = &review.attempt().questions[1];
        assert_eq!(question.result, QuestionResult::Unanswered);
        assert_eq!(letters(&question.picked), "a");
        assert!(question.picked_text().contains("does not count"));
    }

    #[test]
    fn partly_right_multi_select_is_wrong() {
        let review = review(["b", "ab", "b", "d", "a", "a"]);
        let question = &review.attempt().questions[1];
        assert_eq!(question.result, QuestionResult::Incorrect);
        assert_eq!(letters(&question.picked), "a, b");
        assert_eq!(letters(&question.question.answer), "a, e");
    }

    #[test]
    fn moves_through_every_question() {
        let mut review = review(RIGHT);
        assert!(!review.go_previous());
        for i in 1..6 {
            assert!(review.go_next());
            assert_eq!(review.position(), Some((i, 6)));
        }
        assert!(!review.go_next());
        assert_eq!(review.current_index(), 5);
        assert!(!review.open(6), "no such question");
        assert_eq!(review.current_index(), 5);
    }

    #[test]
    fn filter_limits_list_and_moving() {
        let mut review = review(["b", "ab", "b", "", "a", "b"]);
        review.set_only_missed(true);
        assert_eq!(review.shown(), [1, 3, 5]);
        // Question 0 is hidden, so the next missed one is current.
        assert_eq!(review.position(), Some((0, 3)));
        assert_eq!(review.current_index(), 1);
        assert!(!review.go_previous());
        assert!(review.go_next());
        assert_eq!(review.current_index(), 3);
        assert!(review.go_next());
        assert_eq!(review.current_index(), 5);
        assert!(!review.go_next());
        assert!(review.go_previous());
        assert_eq!(review.current_index(), 3);
        assert!(!review.open(4), "hidden by the switch");

        // Switching off stays on the question and shows all of them again.
        review.set_only_missed(false);
        assert_eq!(review.position(), Some((3, 6)));
        assert!(review.go_next());
        assert_eq!(review.current_index(), 4);
    }

    #[test]
    fn filter_falls_back_to_the_last_missed_question() {
        let mut review = review(["b", "ab", "b", "d", "a", "a"]);
        assert!(review.open(4));
        review.set_only_missed(true);
        assert_eq!(review.current_index(), 1);
        assert_eq!(review.position(), Some((0, 1)));
    }

    #[test]
    fn all_correct_leaves_nothing_to_filter() {
        let mut review = review(RIGHT);
        assert!(review.attempt().all_correct());
        assert!(review.open(2));
        review.set_only_missed(true);
        assert!(review.shown().is_empty());
        assert!(review.current().is_none());
        assert!(!review.go_next());
        assert!(!review.go_previous());
        // Nothing is lost: switching off returns to the same question.
        review.set_only_missed(false);
        assert_eq!(review.position(), Some((2, 6)));
    }
}
