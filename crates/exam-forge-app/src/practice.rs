//! A practice session: one question at a time, with instant feedback after
//! "Check" and a score at the end.
//!
//! Scoring follows TEMPLATE_SPEC §3.7: a question earns its points only if
//! the user picked exactly the correct options. There is no partial credit,
//! and a question that was never checked earns nothing. The pass mark
//! applies to the first section only (TEMPLATE_SPEC §3.3); other sections
//! are scored separately.
//!
//! This module has no GUI dependencies and is unit-tested directly.

use std::collections::BTreeSet;

use crate::library::ExamId;
use crate::library::attempts::AttemptMode;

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

/// Points and counts for a group of questions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Tally {
    /// Points from correctly answered questions.
    pub earned_points: u64,
    /// Points of all questions in the group.
    pub total_points: u64,
    /// Number of correctly answered questions.
    pub correct: usize,
    /// Number of checked questions.
    pub answered: usize,
    /// Number of questions.
    pub total: usize,
}

impl Tally {
    pub(crate) fn add(&mut self, points: u32, result: QuestionResult) {
        let points = u64::from(points);
        self.total_points = self.total_points.saturating_add(points);
        self.total += 1;
        match result {
            QuestionResult::Correct => {
                self.earned_points = self.earned_points.saturating_add(points);
                self.correct += 1;
                self.answered += 1;
            }
            QuestionResult::Incorrect => self.answered += 1,
            QuestionResult::Unanswered => {}
        }
    }

    /// `earned_points / total_points` in percent, rounded down so the shown
    /// number never contradicts the pass/fail verdict. 0 when there are no
    /// points.
    pub fn percent(&self) -> u64 {
        self.earned_points
            .saturating_mul(100)
            .checked_div(self.total_points)
            .unwrap_or(0)
    }
}

/// The score of one section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionScore {
    /// Section title as shown in the app.
    pub title: String,
    pub tally: Tally,
}

/// The score of a session.
///
/// Per TEMPLATE_SPEC §3.3 the pass mark applies to the first section only,
/// which is the "real" exam; other sections are extra practice and are
/// scored separately.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Score {
    /// The first section of the exam.
    pub main: SectionScore,
    /// The other sections that have questions, in file order.
    pub additional: Vec<SectionScore>,
    /// Every question of the exam.
    pub overall: Tally,
    /// Whether the first section reached the pass mark. `None` when the
    /// exam has no pass mark or its first section has no points.
    pub passed: Option<bool>,
}

/// How many options to pick, as TEMPLATE_SPEC §3.7 words it:
/// "Select ONE option", "Select TWO options", and so on.
pub fn select_hint(n: usize) -> String {
    const WORDS: [&str; 9] = [
        "ONE", "TWO", "THREE", "FOUR", "FIVE", "SIX", "SEVEN", "EIGHT", "NINE",
    ];
    let count = n
        .checked_sub(1)
        .and_then(|i| WORDS.get(i))
        .map_or_else(|| n.to_string(), |w| (*w).to_string());
    let noun = if n == 1 { "option" } else { "options" };
    format!("Select {count} {noun}")
}

/// The title the app shows for a section: its `title`, or "Main" for the
/// implicit section, or its ID.
pub fn section_title(section: &eff::Section) -> String {
    match &section.title {
        Some(title) => title.clone(),
        None if section.implicit => "Main".to_string(),
        None => section.id.clone(),
    }
}

/// One run through an exam's questions.
#[derive(Debug, Clone)]
pub struct PracticeSession {
    exam_id: ExamId,
    title: String,
    pass_percent: Option<u8>,
    /// Titles of the exam's sections, in file order. The first one is the
    /// main exam.
    sections: Vec<String>,
    /// Never empty.
    questions: Vec<eff::Question>,
    /// Index into `sections` of each question.
    question_sections: Vec<usize>,
    /// Always a valid index into `questions`.
    current: usize,
    selected: Vec<BTreeSet<char>>,
    checked: Vec<bool>,
    /// Whether these are only questions that went wrong before.
    mistakes: bool,
}

impl PracticeSession {
    /// Starts a session over every question of `exam`, in file order.
    /// Returns `None` if the exam has no questions.
    pub fn new(exam_id: ExamId, exam: &eff::Exam) -> Option<Self> {
        Self::over(exam_id, exam, &exam.sections)
    }

    /// Starts a session over only the questions with these IDs, in file
    /// order, to practise mistakes. Without a pass mark, because it is not
    /// the whole exam. IDs that are not in the exam are skipped; returns
    /// `None` if none is left.
    pub fn mistakes(exam_id: ExamId, exam: &eff::Exam, ids: &[String]) -> Option<Self> {
        let mut sections = exam.sections.clone();
        for section in &mut sections {
            section.questions.retain(|q| ids.contains(&q.id));
        }
        let mut session = Self::over(exam_id, exam, &sections)?;
        session.pass_percent = None;
        session.mistakes = true;
        Some(session)
    }

    /// Practice, or practising mistakes.
    pub fn mode(&self) -> AttemptMode {
        if self.mistakes {
            AttemptMode::Mistakes
        } else {
            AttemptMode::Practice
        }
    }

    /// Starts a session over the first section only, which is the "real"
    /// exam (TEMPLATE_SPEC §3.3). Returns `None` if it has no questions.
    pub(crate) fn first_section(exam_id: ExamId, exam: &eff::Exam) -> Option<Self> {
        Self::over(exam_id, exam, exam.sections.get(..1)?)
    }

    fn over(exam_id: ExamId, exam: &eff::Exam, sections: &[eff::Section]) -> Option<Self> {
        let mut questions = Vec::new();
        let mut question_sections = Vec::new();
        for (index, section) in sections.iter().enumerate() {
            for question in &section.questions {
                questions.push(question.clone());
                question_sections.push(index);
            }
        }
        if questions.is_empty() {
            return None;
        }
        let len = questions.len();
        Some(PracticeSession {
            exam_id,
            title: exam.title.clone(),
            pass_percent: exam.pass_percent,
            sections: sections.iter().map(section_title).collect(),
            questions,
            question_sections,
            current: 0,
            selected: vec![BTreeSet::new(); len],
            checked: vec![false; len],
            mistakes: false,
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

    /// Number of sections of the exam, including ones without questions.
    pub fn section_count(&self) -> usize {
        self.sections.len()
    }

    /// Title of the section the question at `index` belongs to.
    pub fn section_title_of(&self, index: usize) -> Option<&str> {
        let section = *self.question_sections.get(index)?;
        self.sections.get(section).map(String::as_str)
    }

    /// Whether any option was picked or any question checked.
    pub fn has_answers(&self) -> bool {
        self.checked.iter().any(|c| *c) || self.selected.iter().any(|s| !s.is_empty())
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

    /// Options picked for the question at `index`, checked or not.
    pub fn selection_of(&self, index: usize) -> Option<&BTreeSet<char>> {
        self.selected.get(index)
    }

    /// Whether the current question has been checked.
    pub fn is_checked(&self) -> bool {
        self.checked[self.current]
    }

    /// Whether the question at `index` has been checked.
    pub fn is_checked_at(&self, index: usize) -> bool {
        self.checked.get(index).is_some_and(|checked| *checked)
    }

    /// Brings back a stored answer, which must fit the question at `index`.
    pub(crate) fn restore(&mut self, index: usize, picked: &[char], checked: bool) {
        if let (Some(selected), Some(locked)) =
            (self.selected.get_mut(index), self.checked.get_mut(index))
        {
            *selected = picked.iter().copied().collect();
            *locked = checked;
        }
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
        !self.is_checked() && self.is_complete(self.current)
    }

    /// Whether the question at `index` has exactly as many options picked
    /// as it asks for.
    pub fn is_complete(&self, index: usize) -> bool {
        match (self.questions.get(index), self.selected.get(index)) {
            (Some(question), Some(selected)) => selected.len() == question.select_count(),
            _ => false,
        }
    }

    /// Locks every complete answer at once. Questions with too few options
    /// picked stay unanswered.
    pub(crate) fn check_all(&mut self) {
        for index in 0..self.len() {
            if self.is_complete(index) {
                self.checked[index] = true;
            }
        }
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

    /// Goes to the question at `index`. Ignored if there is none.
    pub(crate) fn go_to(&mut self, index: usize) {
        if index < self.questions.len() {
            self.current = index;
        }
    }

    pub fn is_last(&self) -> bool {
        self.current + 1 == self.questions.len()
    }

    /// The score so far. Unchecked questions earn nothing.
    pub fn score(&self) -> Score {
        let mut sections = vec![Tally::default(); self.sections.len()];
        let mut overall = Tally::default();
        for (index, question) in self.questions.iter().enumerate() {
            let result = self.result(index).unwrap_or(QuestionResult::Unanswered);
            overall.add(question.points, result);
            if let Some(tally) = self
                .question_sections
                .get(index)
                .and_then(|&s| sections.get_mut(s))
            {
                tally.add(question.points, result);
            }
        }
        let mut scores = self
            .sections
            .iter()
            .zip(sections)
            .map(|(title, tally)| SectionScore {
                title: title.clone(),
                tally,
            });
        let main = scores.next().unwrap_or(SectionScore {
            title: "Main".to_string(),
            tally: Tally::default(),
        });
        let additional = scores.filter(|s| s.tally.total > 0).collect();
        let passed = self
            .pass_percent
            .filter(|_| main.tally.total_points > 0)
            .map(|pass| {
                main.tally.earned_points.saturating_mul(100)
                    >= u64::from(pass).saturating_mul(main.tally.total_points)
            });
        Score {
            main,
            additional,
            overall,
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

    fn tally(
        earned: u64,
        total_points: u64,
        correct: usize,
        answered: usize,
        total: usize,
    ) -> Tally {
        Tally {
            earned_points: earned,
            total_points,
            correct,
            answered,
            total,
        }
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
                main: SectionScore {
                    title: "Sample exam".to_string(),
                    tally: tally(5, 5, 5, 5, 5),
                },
                additional: vec![SectionScore {
                    title: "Additional questions".to_string(),
                    tally: tally(1, 1, 1, 1, 1),
                }],
                overall: tally(6, 6, 6, 6, 6),
                passed: Some(true),
            }
        );
        assert_eq!(score.main.tally.percent(), 100);
        assert_eq!(score.overall.percent(), 100);
        assert!(s.results().iter().all(|r| *r == QuestionResult::Correct));
    }

    /// Answers the six CTFL questions (5, 6, 14, 23, 29, A1) right or wrong.
    fn ctfl_with(right: [bool; 6]) -> Score {
        const RIGHT: [&str; 6] = ["b", "ae", "b", "d", "a", "a"];
        const WRONG: [&str; 6] = ["a", "ab", "a", "a", "b", "b"];
        let mut s = ctfl();
        for (i, ok) in right.iter().enumerate() {
            answer(&mut s, if *ok { RIGHT[i] } else { WRONG[i] });
            s.go_next();
        }
        s.score()
    }

    #[test]
    fn pass_mark_applies_to_main_section_only() {
        // 3 of 5 main questions right plus A1 right: 4 of 6 overall (66 %)
        // would pass, but the main exam is only 60 % < 65 %.
        let score = ctfl_with([true, true, true, false, false, true]);
        assert_eq!(score.main.tally, tally(3, 5, 3, 5, 5));
        assert_eq!(score.main.tally.percent(), 60);
        assert_eq!(score.additional[0].tally, tally(1, 1, 1, 1, 1));
        assert_eq!(score.overall, tally(4, 6, 4, 6, 6));
        assert_eq!(score.overall.percent(), 66);
        assert_eq!(score.passed, Some(false));

        // 4 of 5 main right plus A1 wrong: 80 % >= 65 % passes, although
        // the overall score is 66 %.
        let score = ctfl_with([true, true, true, true, false, false]);
        assert_eq!(score.main.tally, tally(4, 5, 4, 5, 5));
        assert_eq!(score.main.tally.percent(), 80);
        assert_eq!(score.additional[0].tally, tally(0, 1, 0, 1, 1));
        assert_eq!(score.passed, Some(true));
    }

    #[test]
    fn section_titles_per_question() {
        let s = ctfl();
        assert_eq!(s.section_count(), 2);
        assert_eq!(s.section_title_of(0), Some("Sample exam"));
        assert_eq!(s.section_title_of(4), Some("Sample exam"));
        assert_eq!(s.section_title_of(5), Some("Additional questions"));
        assert_eq!(s.section_title_of(6), None);

        let w = weighted();
        assert_eq!(w.section_count(), 1);
        assert_eq!(w.section_title_of(0), Some("Main"));
        assert!(w.score().additional.is_empty());
    }

    #[test]
    fn empty_first_section_has_no_verdict() {
        let text = "@exam-forge 1\ntitle: Empty main\npass_percent: 50\nquestion_count: 1\n\
            @section first\ntitle: First\n\
            @section second\ntitle: Second\n\
            @question 1\n@stem\nOne?\n@options\na) A\nb) B\n@answer a\n@end-exam\n";
        let outcome = eff::parse_eff(text);
        let parsed = outcome.exam.unwrap();
        let mut s = PracticeSession::new(4, &parsed).unwrap();
        answer(&mut s, "a");
        let score = s.score();
        assert_eq!(score.main.title, "First");
        assert_eq!(score.main.tally, Tally::default());
        assert_eq!(score.additional.len(), 1);
        assert_eq!(score.passed, None);
    }

    #[test]
    fn select_hint_uses_words() {
        assert_eq!(select_hint(1), "Select ONE option");
        assert_eq!(select_hint(2), "Select TWO options");
        assert_eq!(select_hint(3), "Select THREE options");
        assert_eq!(select_hint(9), "Select NINE options");
        assert_eq!(select_hint(10), "Select 10 options");
        assert_eq!(select_hint(0), "Select 0 options");
    }

    #[test]
    fn has_answers_tracks_picks_and_checks() {
        let mut s = ctfl();
        assert!(!s.has_answers());
        s.toggle('b');
        assert!(s.has_answers());
        s.restart();
        assert!(!s.has_answers());
        answer(&mut s, "b");
        assert!(s.has_answers());
    }

    #[test]
    fn partial_multi_select_is_wrong() {
        let mut s = ctfl();
        s.go_next();
        s.toggle('a');
        s.toggle('b');
        assert_eq!(s.check(), Some(false));
        assert!(!s.is_correct(1));
        assert_eq!(s.score().overall.earned_points, 0);
        assert_eq!(s.score().overall.answered, 1);
    }

    #[test]
    fn unchecked_questions_score_zero() {
        let mut s = ctfl();
        s.toggle('b'); // right answer, but never checked
        assert_eq!(s.result(0), Some(QuestionResult::Unanswered));
        assert!(!s.is_correct(0));
        let score = s.score();
        assert_eq!(score.overall.earned_points, 0);
        assert_eq!(score.overall.answered, 0);
        assert_eq!(score.overall.percent(), 0);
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
        assert_eq!(score.main.tally, tally(2, 4, 1, 3, 3));
        assert_eq!(score.overall, score.main.tally);
        assert_eq!(score.main.tally.percent(), 50);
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
        assert_eq!(s.score().main.tally.percent(), 25);
        assert_eq!(s.score().passed, Some(false));
    }

    #[test]
    fn percent_is_rounded_down() {
        // 2 of 3 points = 66.67 % -> 66, so it never reads as passing a
        // 67 % pass mark that was missed.
        let text = WEIGHTED.replace("points: 2\n", "");
        let mut s = PracticeSession::new(3, &exam(&text)).unwrap();
        answer(&mut s, "a");
        s.go_next();
        answer(&mut s, "b");
        assert_eq!(s.score().main.tally.percent(), 66);
        assert_eq!(s.score().overall.percent(), 66);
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
        assert_eq!(s.score().overall.answered, 0);
    }
}
