//! Continuing an unfinished practice or exam: turning a running session into
//! stored progress and back.
//!
//! The exam may have been changed in between. The answer to a question that
//! was changed is cleared; the other answers stay.
//!
//! This module has no GUI dependencies and is unit-tested directly.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use eff::Question;

use crate::exam_mode::{ExamSession, format_time};
use crate::history::change_since;
use crate::library::attempts::AttemptMode;
use crate::library::progress::{Progress, ProgressAnswer, StoredProgress};
use crate::library::{ExamId, StoredExam};
use crate::practice::PracticeSession;

/// A session that can be continued.
#[derive(Debug, Clone)]
pub enum Session {
    Practice(PracticeSession),
    Exam(ExamSession),
}

/// An unfinished session, rebuilt for the exam as it is now.
#[derive(Debug, Clone)]
pub struct Unfinished {
    pub session: Session,
    /// Answers that were cleared because their question was changed.
    pub cleared: usize,
    /// Answers whose question is no longer in the exam.
    pub removed: usize,
}

/// How far `session` got.
pub fn snapshot(session: &PracticeSession, mode: AttemptMode, used: Option<Duration>) -> Progress {
    let answers = (0..session.len())
        .filter_map(|i| {
            Some(ProgressAnswer {
                question_id: session.question(i)?.id.clone(),
                picked: session.selection_of(i)?.iter().copied().collect(),
                checked: session.is_checked_at(i),
            })
        })
        .collect();
    Progress {
        mode,
        position: session.current_index(),
        used,
        answers,
    }
}

/// Rebuilds an unfinished session; an exam's clock goes on at `now`. `None`
/// if the stored progress makes no sense or nothing is left to continue.
pub fn resume(stored: &StoredProgress, exam: &StoredExam, now: Instant) -> Option<Unfinished> {
    let progress = &stored.progress;
    let id: ExamId = exam.summary.id;
    // The text is only read again if it was changed.
    let old_exam;
    let then = if stored.eff_text == exam.text {
        &exam.exam
    } else {
        old_exam = eff::parse_eff(&stored.eff_text).exam?;
        &old_exam
    };
    let then: HashMap<&str, &Question> = then.questions().map(|q| (q.id.as_str(), q)).collect();

    // A new mode needs its own set of questions here.
    let mut session = match progress.mode {
        AttemptMode::Practice => PracticeSession::new(id, &exam.exam)?,
        AttemptMode::Exam => PracticeSession::first_section(id, &exam.exam)?,
    };
    let now_at: HashMap<String, usize> = (0..session.len())
        .filter_map(|i| Some((session.question(i)?.id.clone(), i)))
        .collect();

    let (mut cleared, mut removed) = (0, 0);
    for answer in &progress.answers {
        // An exam locks nothing before its end.
        if answer.checked && progress.mode == AttemptMode::Exam {
            return None;
        }
        let question = then.get(answer.question_id.as_str())?;
        if !session_allows(question, answer) {
            return None;
        }
        if answer.picked.is_empty() {
            continue;
        }
        match now_at.get(&answer.question_id) {
            None => removed += 1,
            Some(_) if change_since(question, &exam.exam).is_some() => cleared += 1,
            Some(&index) => session.restore(index, &answer.picked, answer.checked),
        }
    }

    // The question the user was on. If it is gone, the next one that is
    // still there, or else the last one before it.
    let place = |answer: &ProgressAnswer| now_at.get(&answer.question_id).copied();
    let (before, after) = progress.answers.split_at_checked(progress.position)?;
    if after.is_empty() {
        return None;
    }
    let position = after
        .iter()
        .find_map(place)
        .or_else(|| before.iter().rev().find_map(place));
    session.go_to(position.unwrap_or(0));

    let session = match progress.mode {
        AttemptMode::Practice => Session::Practice(session),
        AttemptMode::Exam => Session::Exam(ExamSession::resumed(
            session,
            &exam.exam,
            progress.used?,
            now,
        )),
    };
    Some(Unfinished {
        session,
        cleared,
        removed,
    })
}

/// Whether the app could have stored this answer to `question`.
fn session_allows(question: &Question, answer: &ProgressAnswer) -> bool {
    let picked = &answer.picked;
    let max = question.select_count().max(1);
    picked.len() <= max
        && picked.is_sorted_by(|a, b| a < b)
        && picked
            .iter()
            .all(|letter| question.options.iter().any(|o| o.letter == *letter))
        && (!answer.checked || picked.len() == question.select_count())
}

impl Unfinished {
    pub fn mode(&self) -> AttemptMode {
        match self.session {
            Session::Practice(_) => AttemptMode::Practice,
            Session::Exam(_) => AttemptMode::Exam,
        }
    }

    /// "question 12 of 40".
    pub fn place(&self) -> String {
        let (index, len) = match &self.session {
            Session::Practice(session) => (session.current_index(), session.len()),
            Session::Exam(exam) => (exam.current_index(), exam.len()),
        };
        format!("question {} of {len}", index + 1)
    }

    /// What the user should know before continuing. `now` is when the
    /// session was rebuilt.
    pub fn notes(&self, now: Instant) -> Vec<String> {
        let mut notes = Vec::new();
        notes.push(match &self.session {
            Session::Practice(_) => "You have an unfinished practice.".to_string(),
            Session::Exam(exam) => {
                format!("You have an unfinished exam. {}", paused_text(exam, now))
            }
        });
        match self.cleared {
            0 => {}
            1 => notes.push(
                "1 question you had answered was changed since then, so its answer was cleared."
                    .to_string(),
            ),
            n => notes.push(format!(
                "{n} questions you had answered were changed since then, so their answers were \
                 cleared."
            )),
        }
        match self.removed {
            0 => {}
            1 => notes.push("1 question you had answered is no longer in the exam.".to_string()),
            n => notes.push(format!(
                "{n} questions you had answered are no longer in the exam."
            )),
        }
        notes
    }
}

/// What happens to the clock of an exam that is left.
pub fn paused_text(exam: &ExamSession, now: Instant) -> String {
    match exam.remaining(now) {
        Some(left) => format!(
            "The clock is stopped while you are away, with {} left.",
            format_time(left)
        ),
        None => format!(
            "The clock is stopped while you are away, with {} used.",
            format_time(exam.elapsed(now))
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Library;
    use crate::practice::QuestionResult;

    /// Questions 5, 6 (two answers), 14, 23, 29 and, in a second section,
    /// one more; right answers b, ae, b, d, a. 60 minutes.
    const CTFL: &str = include_str!("../../../docs/examples/istqb-ctfl-sample-a-excerpt.md");

    fn stored_exam(text: &str) -> StoredExam {
        let mut library = Library::open_in_memory().unwrap();
        let id = library.insert(text).unwrap();
        library.get(id).unwrap()
    }

    fn ctfl() -> String {
        CTFL.replace("\r\n", "\n")
    }

    /// `text` without the question `id`.
    fn without(text: &str, id: &str) -> String {
        let start = text.find(&format!("@question {id}\n")).unwrap();
        let rest = &text[start + 1..];
        let end = ["\n@question ", "\n@section ", "\n@end-exam"]
            .iter()
            .filter_map(|next| rest.find(next))
            .min()
            .unwrap();
        let count = eff::parse_eff(text).exam.unwrap().question_count;
        format!("{}{}", &text[..start], &rest[end + 1..]).replacen(
            &format!("question_count: {count}"),
            &format!("question_count: {}", count - 1),
            1,
        )
    }

    fn answer(session: &mut PracticeSession, index: usize, letters: &str, check: bool) {
        session.go_to(index);
        letters.chars().for_each(|l| session.toggle(l));
        if check {
            assert!(session.check().is_some());
        }
    }

    /// 5 right, 6 wrong, 14 picked but not checked, now at 23.
    fn practised(exam: &StoredExam) -> StoredProgress {
        let mut session = PracticeSession::new(exam.summary.id, &exam.exam).unwrap();
        answer(&mut session, 0, "b", true);
        answer(&mut session, 1, "ab", true);
        answer(&mut session, 2, "b", false);
        session.go_to(3);
        StoredProgress {
            progress: snapshot(&session, AttemptMode::Practice, None),
            eff_text: exam.text.clone(),
        }
    }

    fn practice(unfinished: &Unfinished) -> &PracticeSession {
        match &unfinished.session {
            Session::Practice(session) => session,
            Session::Exam(_) => panic!("this is an exam"),
        }
    }

    fn picked(session: &PracticeSession, index: usize) -> String {
        session.selection_of(index).unwrap().iter().collect()
    }

    #[test]
    fn practice_continues_where_it_was_left() {
        let exam = stored_exam(CTFL);
        let unfinished = resume(&practised(&exam), &exam, Instant::now()).unwrap();
        assert_eq!(unfinished.mode(), AttemptMode::Practice);
        assert_eq!(unfinished.place(), "question 4 of 6");
        assert_eq!((unfinished.cleared, unfinished.removed), (0, 0));
        assert_eq!(unfinished.notes(Instant::now()).len(), 1);
        let session = practice(&unfinished);
        assert_eq!(session.exam_id(), exam.summary.id);
        assert_eq!(session.result(0), Some(QuestionResult::Correct));
        assert_eq!(session.result(1), Some(QuestionResult::Incorrect));
        assert_eq!(picked(session, 1), "ab");
        assert!(!session.is_checked_at(2));
        assert_eq!(picked(session, 2), "b");
        assert_eq!(picked(session, 3), "");
        // Nothing gets lost by storing it again.
        let again = snapshot(session, AttemptMode::Practice, None);
        assert_eq!(again, practised(&exam).progress);
    }

    #[test]
    fn an_exam_continues_with_the_remaining_time() {
        let exam = stored_exam(CTFL);
        let start = Instant::now();
        let mut session = ExamSession::new(exam.summary.id, &exam.exam, start).unwrap();
        session.toggle('b');
        session.go_to(1);
        session.toggle('a');
        let left = start + Duration::from_millis(600_500);
        let stored = StoredProgress {
            progress: session.progress(left),
            eff_text: exam.text.clone(),
        };

        // Hours later.
        let now = left + Duration::from_secs(9_999);
        let unfinished = resume(&stored, &exam, now).unwrap();
        assert_eq!(unfinished.mode(), AttemptMode::Exam);
        assert_eq!(unfinished.place(), "question 2 of 5");
        assert!(unfinished.notes(now)[0].contains("with 49:59 left"));
        let Session::Exam(mut session) = unfinished.session else {
            panic!("this is a practice");
        };
        assert!(session.is_answered(0));
        assert!(!session.is_answered(1));
        assert_eq!(session.selection().len(), 1);
        assert_eq!(session.elapsed(now), Duration::from_millis(600_500));
        let later = now + Duration::from_secs(60);
        assert_eq!(session.elapsed(later), Duration::from_millis(660_500));
        assert_eq!(
            session.remaining(later),
            Some(Duration::from_millis(2_939_500))
        );
        // Left a second time.
        assert_eq!(
            session.progress(later).used,
            Some(Duration::from_millis(660_500))
        );
        assert!(session.finished().is_none());
        session.finish(later);
        assert!(session.finished().unwrap().is_correct(0));
        session.restart(later);
        assert_eq!(session.elapsed(later), Duration::ZERO);
    }

    #[test]
    fn a_changed_question_loses_only_its_own_answer() {
        let exam = stored_exam(&ctfl());
        let stored = practised(&exam);
        let start = exam.text.find("@question 6\n").unwrap();
        let stem = start + exam.text[start..].find("@stem\n").unwrap() + "@stem\n".len();
        let mut fixed = exam.text.clone();
        fixed.insert_str(stem, "Fixed. ");
        // An edit above it moves the lines of all questions, which is no change.
        let fixed = fixed.replacen("@question 5\n", "\n@question 5\n", 1);
        let fixed = stored_exam(&fixed);

        let unfinished = resume(&stored, &fixed, Instant::now()).unwrap();
        assert_eq!((unfinished.cleared, unfinished.removed), (1, 0));
        assert!(unfinished.notes(Instant::now())[1].contains("its answer was cleared"));
        let session = practice(&unfinished);
        assert!(session.is_checked_at(0));
        assert_eq!(picked(session, 1), "");
        assert!(!session.is_checked_at(1));
        assert_eq!(picked(session, 2), "b");
        assert_eq!(unfinished.place(), "question 4 of 6");
    }

    #[test]
    fn a_removed_question_is_skipped() {
        let exam = stored_exam(&ctfl());
        let mut stored = practised(&exam);
        let shorter = stored_exam(&without(&exam.text, "6"));
        let unfinished = resume(&stored, &shorter, Instant::now()).unwrap();
        assert_eq!((unfinished.cleared, unfinished.removed), (0, 1));
        assert_eq!(unfinished.place(), "question 3 of 5");
        let session = practice(&unfinished);
        assert_eq!(session.current_question().id, "23");
        assert!(session.is_correct(0));
        assert_eq!(picked(session, 1), "b");

        // It was the current one: the next one takes its place.
        stored.progress.position = 1;
        let unfinished = resume(&stored, &shorter, Instant::now()).unwrap();
        assert_eq!(practice(&unfinished).current_question().id, "14");

        // It was the current and the last one: the one before.
        let last = exam.exam.questions().last().unwrap().id.clone();
        stored.progress.position = 5;
        let shorter = stored_exam(&without(&exam.text, &last));
        let unfinished = resume(&stored, &shorter, Instant::now()).unwrap();
        assert_eq!(unfinished.removed, 0, "it had no answer");
        assert_eq!(practice(&unfinished).current_question().id, "29");
    }

    #[test]
    fn progress_that_makes_no_sense_is_refused() {
        let exam = stored_exam(CTFL);
        let refused = |damage: &dyn Fn(&mut StoredProgress)| {
            let mut stored = practised(&exam);
            damage(&mut stored);
            resume(&stored, &exam, Instant::now()).is_none()
        };
        assert!(!refused(&|_| {}));
        assert!(refused(&|s| s.eff_text = "not an exam".to_string()));
        assert!(refused(&|s| s.progress.position = 6));
        assert!(refused(&|s| s.progress.position = usize::MAX));
        assert!(refused(&|s| s.progress.answers.clear()));
        assert!(refused(&|s| s.progress.mode = AttemptMode::Exam)); // no time
        let answer =
            |change: fn(&mut ProgressAnswer)| refused(&|s| change(&mut s.progress.answers[0]));
        assert!(answer(|a| a.question_id = "nonsense".to_string()));
        assert!(answer(|a| a.picked = vec!['z']));
        assert!(answer(|a| a.picked = vec!['a', 'b']));
        assert!(answer(|a| a.picked.clear())); // but checked
    }

    #[test]
    fn a_shorter_time_limit_never_leaves_less_than_nothing() {
        let exam = stored_exam(&ctfl());
        let now = Instant::now();
        let session = ExamSession::new(exam.summary.id, &exam.exam, now).unwrap();
        let stored = StoredProgress {
            progress: session.progress(now + Duration::from_secs(1800)),
            eff_text: exam.text.clone(),
        };
        let text = exam
            .text
            .replacen("time_limit_minutes: 60", "time_limit_minutes: 10", 1);
        let unfinished = resume(&stored, &stored_exam(&text), now).unwrap();
        let Session::Exam(session) = unfinished.session else {
            panic!("this is a practice");
        };
        assert!(session.time_is_up(now));
    }
}
