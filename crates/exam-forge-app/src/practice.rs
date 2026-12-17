//! A practice session: one question at a time, with instant feedback after
//! "Check" and a score at the end.
//!
//! Scoring follows TEMPLATE_SPEC §3.7: a question earns its points only if
//! the user picked exactly the correct options. There is no partial credit,
//! and a question that was never checked earns nothing.
//!
//! This module has no GUI dependencies and is unit-tested directly.

use std::collections::BTreeSet;

use crate::library::ExamId;

/// How one question went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestionResult {
    /// Checked, and exactly the correct options were picked.
    Correct,
    /// Checked, but the picked options were not exactly the correct ones.
    Incorrect,
    /// Never checked.
    Unanswered,
}

/// The score of a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Score {
    /// Points from correctly answered questions.
    pub earned_points: u64,
    /// Points of all questions.
    pub total_points: u64,
    /// Number of correctly answered questions.
    pub correct: usize,
    /// Number of checked questions.
    pub answered: usize,
    /// Number of questions.
    pub total: usize,
    /// `earned_points / total_points` in percent, rounded to the nearest
    /// whole number.
    pub percent: u64,
    /// `None` when the exam has no pass mark.
    pub passed: Option<bool>,
}

/// One run through an exam's questions.
#[derive(Debug, Clone)]
pub struct PracticeSession {
    exam_id: ExamId,
    title: String,
    pass_percent: Option<u8>,
    /// Never empty.
    questions: Vec<eff::Question>,
    /// Always a valid index into `questions`.
    current: usize,
    selected: Vec<BTreeSet<char>>,
    checked: Vec<bool>,
}

impl PracticeSession {
    /// Starts a session over every question of `exam`, in file order.
    /// Returns `None` if the exam has no questions.
    pub fn new(exam_id: ExamId, exam: &eff::Exam) -> Option<Self> {
        let questions: Vec<eff::Question> = exam.questions().cloned().collect();
        if questions.is_empty() {
            return None;
        }
        let len = questions.len();
        Some(PracticeSession {
            exam_id,
            title: exam.title.clone(),
            pass_percent: exam.pass_percent,
            questions,
            current: 0,
            selected: vec![BTreeSet::new(); len],
            checked: vec![false; len],
        })
    }

    /// Clears every answer and goes back to the first question.
    pub fn restart(&mut self) {
        self.current = 0;
        self.selected.iter_mut().for_each(BTreeSet::clear);
        self.checked.iter_mut().for_each(|c| *c = false);
    }

    pub fn exam_id(&self) -> ExamId {
        self.exam_id
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn pass_percent(&self) -> Option<u8> {
        self.pass_percent
    }

    /// Number of questions (at least 1).
    pub fn len(&self) -> usize {
        self.questions.len()
    }

    /// Always `false`: a session has at least one question.
    pub fn is_empty(&self) -> bool {
        self.questions.is_empty()
    }

    /// 0-based index of the current question.
    pub fn current_index(&self) -> usize {
        self.current
    }

    pub fn current_question(&self) -> &eff::Question {
        &self.questions[self.current]
    }

    /// The question at `index`, if there is one.
    pub fn question(&self, index: usize) -> Option<&eff::Question> {
        self.questions.get(index)
    }

    /// Options picked for the current question.
    pub fn selection(&self) -> &BTreeSet<char> {
        &self.selected[self.current]
    }

    /// Whether the current question has been checked.
    pub fn is_checked(&self) -> bool {
        self.checked[self.current]
    }

    /// Picks or unpicks an option of the current question.
    ///
    /// Ignored after the question was checked or for a letter that is not
    /// an option. For a single-answer question the new letter replaces the
    /// old one; for a multi-answer question letters toggle, up to the
    /// number of options to select.
    pub fn toggle(&mut self, letter: char) {
        let current = self.current;
        if self.checked[current] {
            return;
        }
        let question = &self.questions[current];
        if !question.options.iter().any(|o| o.letter == letter) {
            return;
        }
        let max = question.select_count();
        let selection = &mut self.selected[current];
        if max <= 1 {
            selection.clear();
            selection.insert(letter);
        } else if !selection.remove(&letter) && selection.len() < max {
            selection.insert(letter);
        }
    }

    /// Whether "Check" is allowed: not yet checked, and exactly as many
    /// options picked as the question asks for.
    pub fn can_check(&self) -> bool {
        !self.is_checked() && self.selection().len() == self.current_question().select_count()
    }

    /// Locks the current answer. Returns whether it is correct, or `None`
    /// if it cannot be checked yet.
    pub fn check(&mut self) -> Option<bool> {
        if !self.can_check() {
            return None;
        }
        self.checked[self.current] = true;
        Some(self.is_correct(self.current))
    }

    /// Whether the question at `index` was checked and answered exactly
    /// right.
    pub fn is_correct(&self, index: usize) -> bool {
        self.result(index) == Some(QuestionResult::Correct)
    }

    /// How the question at `index` went, or `None` if there is no such
    /// question.
    pub fn result(&self, index: usize) -> Option<QuestionResult> {
        let question = self.questions.get(index)?;
        let checked = *self.checked.get(index)?;
        let selected = self.selected.get(index)?;
        if !checked {
            return Some(QuestionResult::Unanswered);
        }
        let correct = selected.len() == question.answer.len()
            && question.answer.iter().all(|a| selected.contains(a));
        Some(if correct {
            QuestionResult::Correct
        } else {
            QuestionResult::Incorrect
        })
    }

    /// How every question went, in order.
    pub fn results(&self) -> Vec<QuestionResult> {
        (0..self.len()).filter_map(|i| self.result(i)).collect()
    }

    /// Goes to the next question. Returns `false` on the last one.
    pub fn go_next(&mut self) -> bool {
        if self.current + 1 < self.questions.len() {
            self.current += 1;
            true
        } else {
            false
        }
    }

    /// Goes to the previous question. Returns `false` on the first one.
    pub fn go_previous(&mut self) -> bool {
        if self.current > 0 {
            self.current -= 1;
            true
        } else {
            false
        }
    }

    pub fn is_last(&self) -> bool {
        self.current + 1 == self.questions.len()
    }

    /// The score so far. Unchecked questions earn nothing.
    pub fn score(&self) -> Score {
        let mut earned_points: u64 = 0;
        let mut total_points: u64 = 0;
        let mut correct = 0;
        let mut answered = 0;
        for (index, question) in self.questions.iter().enumerate() {
            let points = u64::from(question.points);
            total_points = total_points.saturating_add(points);
            match self.result(index) {
                Some(QuestionResult::Correct) => {
                    earned_points = earned_points.saturating_add(points);
                    correct += 1;
                    answered += 1;
                }
                Some(QuestionResult::Incorrect) => answered += 1,
                Some(QuestionResult::Unanswered) | None => {}
            }
        }
        // Rounded to the nearest whole percent; 0 when there are no points.
        let percent = earned_points
            .saturating_mul(100)
            .saturating_add(total_points / 2)
            .checked_div(total_points)
            .unwrap_or(0);
        let passed = self.pass_percent.map(|pass| {
            earned_points.saturating_mul(100) >= u64::from(pass).saturating_mul(total_points)
        });
        Score {
            earned_points,
            total_points,
            correct,
            answered,
            total: self.questions.len(),
            percent,
            passed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTFL: &str = include_str!("../../../docs/examples/istqb-ctfl-sample-a-excerpt.md");

    /// Three questions worth 2, 1 and 1 points; pass mark 50 %.
    const WEIGHTED: &str = "@exam-forge 1\ntitle: Weighted\npass_percent: 50\n\
        question_count: 3\n\
        @question 1\npoints: 2\n@stem\nOne?\n@options\na) A\nb) B\n@answer a\n\
        @question 2\n@stem\nTwo?\n@options\na) A\nb) B\n@answer b\n\
        @question 3\n@stem\nThree?\n@options\na) A\nb) B\n@answer a\n\
        @end-exam\n";

    fn exam(text: &str) -> eff::Exam {
        let outcome = eff::parse_eff(text);
        assert!(outcome.is_ok(), "{:?}", outcome.diagnostics);
        outcome.exam.unwrap()
    }

    fn ctfl() -> PracticeSession {
        PracticeSession::new(1, &exam(CTFL)).unwrap()
    }

    fn weighted() -> PracticeSession {
        PracticeSession::new(2, &exam(WEIGHTED)).unwrap()
    }

    /// Answers the current question with `letters` and checks it.
    fn answer(session: &mut PracticeSession, letters: &str) {
        for letter in letters.chars() {
            session.toggle(letter);
        }
        assert!(session.check().is_some());
    }

    fn selection(session: &PracticeSession) -> String {
        session.selection().iter().collect()
    }

    #[test]
    fn new_for_ctfl_has_six_questions() {
        let s = ctfl();
        assert_eq!(s.len(), 6);
        assert!(!s.is_empty());
        assert_eq!(s.exam_id(), 1);
        assert!(s.title().starts_with("ISTQB CTFL"));
        assert_eq!(s.pass_percent(), Some(65));
        assert_eq!(s.current_index(), 0);
        assert_eq!(s.current_question().id, "5");
        assert!(s.selection().is_empty());
        assert!(!s.is_checked());
    }

    #[test]
    fn new_without_questions_is_none() {
        let mut empty = exam(CTFL);
        empty.sections.clear();
        assert!(PracticeSession::new(1, &empty).is_none());
    }

    #[test]
    fn single_select_replaces() {
        let mut s = ctfl();
        s.toggle('a');
        assert_eq!(selection(&s), "a");
        s.toggle('c');
        assert_eq!(selection(&s), "c");
        s.toggle('c');
        assert_eq!(selection(&s), "c");
    }

    #[test]
    fn multi_select_toggles_and_caps() {
        let mut s = ctfl();
        assert!(s.go_next());
        assert_eq!(s.current_question().id, "6");
        assert_eq!(s.current_question().select_count(), 2);
        s.toggle('a');
        s.toggle('e');
        assert_eq!(selection(&s), "ae");
        // Cap reached: a third letter is ignored.
        s.toggle('b');
        assert_eq!(selection(&s), "ae");
        // Untoggle, then another letter fits.
        s.toggle('a');
        assert_eq!(selection(&s), "e");
        s.toggle('b');
        assert_eq!(selection(&s), "be");
    }

    #[test]
    fn unknown_letter_is_ignored() {
        let mut s = ctfl();
        s.toggle('z');
        s.toggle('e'); // question 5 has options a-d only
        assert!(s.selection().is_empty());
    }

    #[test]
    fn can_check_needs_exact_count() {
        let mut s = ctfl();
        assert!(!s.can_check());
        assert_eq!(s.check(), None);
        s.toggle('b');
        assert!(s.can_check());

        s.go_next();
        s.toggle('a');
        assert!(!s.can_check());
        s.toggle('e');
        assert!(s.can_check());
    }

    #[test]
    fn check_locks_the_answer() {
        let mut s = ctfl();
        s.toggle('a');
        assert_eq!(s.check(), Some(false));
        assert!(s.is_checked());
        assert!(!s.can_check());
        assert_eq!(s.check(), None);
        s.toggle('b');
        assert_eq!(selection(&s), "a");
        assert_eq!(s.result(0), Some(QuestionResult::Incorrect));
    }

    #[test]
    fn selections_are_kept_per_question() {
        let mut s = ctfl();
        s.toggle('b');
        s.go_next();
        assert!(s.selection().is_empty());
        s.go_previous();
        assert_eq!(selection(&s), "b");
    }

    #[test]
    fn next_previous_bounds_and_is_last() {
        let mut s = ctfl();
        assert!(!s.go_previous());
        assert_eq!(s.current_index(), 0);
        assert!(!s.is_last());
        for i in 1..6 {
            assert!(s.go_next());
            assert_eq!(s.current_index(), i);
        }
        assert!(s.is_last());
        assert!(!s.go_next());
        assert_eq!(s.current_index(), 5);
        assert_eq!(s.current_question().id, "A1");
        assert!(s.go_previous());
        assert_eq!(s.current_index(), 4);
    }

    #[test]
    fn all_correct_scores_100_and_passes() {
        let mut s = ctfl();
        for letters in ["b", "ae", "b", "d", "a", "a"] {
            answer(&mut s, letters);
            s.go_next();
        }
        let score = s.score();
        assert_eq!(
            score,
            Score {
                earned_points: 6,
                total_points: 6,
                correct: 6,
                answered: 6,
                total: 6,
                percent: 100,
                passed: Some(true),
            }
        );
        assert!(s.results().iter().all(|r| *r == QuestionResult::Correct));
    }

    #[test]
    fn partial_multi_select_is_wrong() {
        let mut s = ctfl();
        s.go_next();
        s.toggle('a');
        s.toggle('b');
        assert_eq!(s.check(), Some(false));
        assert!(!s.is_correct(1));
        assert_eq!(s.score().earned_points, 0);
        assert_eq!(s.score().answered, 1);
    }

    #[test]
    fn unchecked_questions_score_zero() {
        let mut s = ctfl();
        s.toggle('b'); // right answer, but never checked
        assert_eq!(s.result(0), Some(QuestionResult::Unanswered));
        assert!(!s.is_correct(0));
        let score = s.score();
        assert_eq!(score.earned_points, 0);
        assert_eq!(score.answered, 0);
        assert_eq!(score.percent, 0);
        assert_eq!(score.passed, Some(false));
        assert_eq!(s.result(99), None);
    }

    #[test]
    fn points_are_weighted() {
        let mut s = weighted();
        assert_eq!(s.current_question().points, 2);
        answer(&mut s, "a"); // 2 points, correct
        s.go_next();
        answer(&mut s, "a"); // wrong
        s.go_next();
        answer(&mut s, "b"); // wrong
        let score = s.score();
        assert_eq!(score.earned_points, 2);
        assert_eq!(score.total_points, 4);
        assert_eq!(score.correct, 1);
        assert_eq!(score.answered, 3);
        assert_eq!(score.percent, 50);
    }

    #[test]
    fn boundary_score_passes() {
        // Exactly 50 % with a 50 % pass mark passes.
        let mut s = weighted();
        answer(&mut s, "a");
        assert_eq!(s.score().passed, Some(true));

        // Just below fails: 1 of 4 points.
        let mut s = weighted();
        s.go_next();
        answer(&mut s, "b");
        assert_eq!(s.score().percent, 25);
        assert_eq!(s.score().passed, Some(false));
    }

    #[test]
    fn percent_is_rounded() {
        // 2 of 3 points = 66.67 % -> 67.
        let text = WEIGHTED.replace("points: 2\n", "");
        let mut s = PracticeSession::new(3, &exam(&text)).unwrap();
        answer(&mut s, "a");
        s.go_next();
        answer(&mut s, "b");
        assert_eq!(s.score().percent, 67);
    }

    #[test]
    fn passed_is_none_without_pass_mark() {
        let text = WEIGHTED.replace("pass_percent: 50\n", "");
        let mut s = PracticeSession::new(3, &exam(&text)).unwrap();
        answer(&mut s, "a");
        assert_eq!(s.score().passed, None);
    }

    #[test]
    fn restart_clears_answers() {
        let mut s = ctfl();
        answer(&mut s, "b");
        s.go_next();
        s.toggle('a');
        s.restart();
        assert_eq!(s.current_index(), 0);
        assert!(s.selection().is_empty());
        assert!(!s.is_checked());
        assert_eq!(s.score().answered, 0);
    }
}
