//! Finished practice sessions and exams, stored with the results as they
//! were at that time.
//!
//! Each attempt points to a copy of the exam text it was taken with, so it
//! can still be shown after a question was changed or removed. Attempts
//! taken with the same text share one copy.

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, Row, params, types::Type};

use super::{ExamId, Library, LibraryError, now_unix_seconds, progress};
use crate::practice::{QuestionResult, Tally};

/// Database row ID of an attempt.
pub type AttemptId = i64;

/// Columns read by [`summary_from_row`]. SQLite turns the time into the
/// user's local time.
const SUMMARY_COLUMNS: &str = "id, exam_id, \
     COALESCE(strftime('%Y-%m-%d %H:%M', finished_at, 'unixepoch', 'localtime'), 'unknown date'), \
     mode, earned_points, total_points, passed, seconds_used";

/// How the questions were answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttemptMode {
    Practice,
    Exam,
    /// Practice with only the questions that went wrong before.
    Mistakes,
}

impl AttemptMode {
    /// Shown to the user.
    pub fn label(self) -> &'static str {
        match self {
            AttemptMode::Practice => "Practice",
            AttemptMode::Exam => "Exam",
            AttemptMode::Mistakes => "Mistakes",
        }
    }

    /// Stored in the database; never change these.
    pub(super) fn key(self) -> &'static str {
        match self {
            AttemptMode::Practice => "practice",
            AttemptMode::Exam => "exam",
            AttemptMode::Mistakes => "mistakes",
        }
    }

    /// Whether an attempt says how well the user knows the exam. Practising
    /// mistakes covers only a part of it.
    pub fn is_exam_result(self) -> bool {
        match self {
            AttemptMode::Practice | AttemptMode::Exam => true,
            AttemptMode::Mistakes => false,
        }
    }

    pub(super) fn from_key(key: &str) -> Option<Self> {
        [
            AttemptMode::Practice,
            AttemptMode::Exam,
            AttemptMode::Mistakes,
        ]
        .into_iter()
        .find(|mode| mode.key() == key)
    }
}

/// How one question of an attempt went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttemptAnswer {
    pub question_id: String,
    /// The picked option letters, sorted.
    pub picked: Vec<char>,
    pub result: QuestionResult,
}

/// A finished attempt that is not stored yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAttempt {
    pub mode: AttemptMode,
    /// Points of the main exam, the part the pass mark applies to
    /// (TEMPLATE_SPEC §3.3). For mistakes, the points of all questions.
    pub earned_points: u64,
    pub total_points: u64,
    /// `None` when there was no pass mark to apply.
    pub passed: Option<bool>,
    /// `None` when the time was not measured.
    pub seconds_used: Option<u64>,
    /// Every question of the attempt, in order.
    pub answers: Vec<AttemptAnswer>,
}

/// What the history list shows about one attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttemptSummary {
    pub id: AttemptId,
    pub exam_id: ExamId,
    /// Local date and time, "2027-01-31 18:05".
    pub finished: String,
    pub mode: AttemptMode,
    pub earned_points: u64,
    pub total_points: u64,
    pub passed: Option<bool>,
    pub seconds_used: Option<u64>,
}

impl AttemptSummary {
    /// Rounded down, like on the results screen.
    pub fn percent(&self) -> u64 {
        Tally {
            earned_points: self.earned_points,
            total_points: self.total_points,
            ..Tally::default()
        }
        .percent()
    }
}

/// A stored attempt with everything needed to show it again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredAttempt {
    pub summary: AttemptSummary,
    /// The exam text the attempt was taken with.
    pub eff_text: String,
    pub answers: Vec<AttemptAnswer>,
}

/// The attempt with the highest share of points; the first one in the list
/// (the newest) wins a tie. Practising mistakes does not count.
pub fn best_attempt(attempts: &[AttemptSummary]) -> Option<&AttemptSummary> {
    let better = |a: &AttemptSummary, b: &AttemptSummary| {
        // a.earned / a.total > b.earned / b.total, without rounding.
        u128::from(a.earned_points) * u128::from(b.total_points.max(1))
            > u128::from(b.earned_points) * u128::from(a.total_points.max(1))
    };
    attempts
        .iter()
        .filter(|attempt| attempt.mode.is_exam_result())
        .reduce(|best, next| if better(next, best) { next } else { best })
}

fn result_key(result: QuestionResult) -> &'static str {
    match result {
        QuestionResult::Correct => "correct",
        QuestionResult::Incorrect => "incorrect",
        QuestionResult::Unanswered => "unanswered",
    }
}

fn result_from_key(key: &str) -> Option<QuestionResult> {
    [
        QuestionResult::Correct,
        QuestionResult::Incorrect,
        QuestionResult::Unanswered,
    ]
    .into_iter()
    .find(|result| result_key(*result) == key)
}

/// Reads a text column that must hold one of a few known words.
pub(super) fn known_word<T>(
    row: &Row<'_>,
    column: usize,
    parse: impl Fn(&str) -> Option<T>,
) -> rusqlite::Result<T> {
    let word: String = row.get(column)?;
    parse(&word).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            Type::Text,
            format!("unknown value \"{word}\"").into(),
        )
    })
}

/// SQLite integers are signed; no real value comes near the limit.
fn signed(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn unsigned(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

fn summary_from_row(row: &Row<'_>) -> rusqlite::Result<AttemptSummary> {
    Ok(AttemptSummary {
        id: row.get(0)?,
        exam_id: row.get(1)?,
        finished: row.get(2)?,
        mode: known_word(row, 3, AttemptMode::from_key)?,
        earned_points: unsigned(row.get(4)?),
        total_points: unsigned(row.get(5)?),
        passed: row.get(6)?,
        seconds_used: row.get::<_, Option<i64>>(7)?.map(unsigned),
    })
}

/// Removes attempts of exams that are gone, and exam texts that no attempt
/// uses any more.
pub(super) fn remove_orphans(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "DELETE FROM attempt_answers WHERE attempt_id IN
             (SELECT id FROM attempts WHERE exam_id NOT IN (SELECT id FROM exams));
         DELETE FROM attempts WHERE exam_id NOT IN (SELECT id FROM exams);",
    )?;
    remove_unused_texts(conn)
}

/// Removes exam texts that neither an attempt nor an unfinished session
/// uses.
pub(super) fn remove_unused_texts(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "DELETE FROM attempt_texts WHERE id NOT IN (SELECT text_id FROM attempts)
             AND id NOT IN (SELECT text_id FROM progress);",
    )
}

/// The ID of the stored copy of an exam text, adding the copy if needed.
pub(super) fn text_id(
    conn: &Connection,
    exam: ExamId,
    eff_text: &str,
) -> Result<i64, LibraryError> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM exams WHERE id = ?1)",
        params![exam],
        |row| row.get(0),
    )?;
    if !exists {
        return Err(LibraryError::NotFound(exam));
    }
    let found = conn
        .query_row(
            "SELECT id FROM attempt_texts WHERE exam_id = ?1 AND eff_text = ?2",
            params![exam, eff_text],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = found {
        return Ok(id);
    }
    conn.execute(
        "INSERT INTO attempt_texts (exam_id, eff_text) VALUES (?1, ?2)",
        params![exam, eff_text],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Deletes every attempt of an exam.
pub(super) fn delete_all(conn: &Connection, exam: ExamId) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM attempt_answers WHERE attempt_id IN \
         (SELECT id FROM attempts WHERE exam_id = ?1)",
        params![exam],
    )?;
    conn.execute("DELETE FROM attempts WHERE exam_id = ?1", params![exam])?;
    remove_unused_texts(conn)
}

impl Library {
    /// Stores a finished attempt and removes the unfinished session it
    /// completes, all of it or nothing. `eff_text` is the exam text the
    /// attempt was taken with.
    pub fn add_attempt(
        &mut self,
        exam: ExamId,
        eff_text: &str,
        attempt: &NewAttempt,
    ) -> Result<AttemptId, LibraryError> {
        let tx = self.conn.transaction()?;
        let text_id = text_id(&tx, exam, eff_text)?;
        tx.execute(
            "INSERT INTO attempts (exam_id, text_id, finished_at, mode, earned_points, \
             total_points, passed, seconds_used) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                exam,
                text_id,
                now_unix_seconds(),
                attempt.mode.key(),
                signed(attempt.earned_points),
                signed(attempt.total_points),
                attempt.passed,
                attempt.seconds_used.map(signed),
            ],
        )?;
        let id = tx.last_insert_rowid();
        for (position, answer) in (0_i64..).zip(&attempt.answers) {
            tx.execute(
                "INSERT INTO attempt_answers (attempt_id, position, question_id, picked, result) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    id,
                    position,
                    answer.question_id,
                    answer.picked.iter().collect::<String>(),
                    result_key(answer.result),
                ],
            )?;
        }
        progress::delete(&tx, exam)?;
        remove_unused_texts(&tx)?;
        tx.commit()?;
        Ok(id)
    }

    /// The attempts of an exam, newest first.
    pub fn attempts(&self, exam: ExamId) -> Result<Vec<AttemptSummary>, LibraryError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {SUMMARY_COLUMNS} FROM attempts WHERE exam_id = ?1 \
             ORDER BY finished_at DESC, id DESC"
        ))?;
        let rows = stmt.query_map(params![exam], summary_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The newest attempt of every exam that has one. Practising mistakes
    /// does not count.
    pub fn latest_attempts(&self) -> Result<HashMap<ExamId, AttemptSummary>, LibraryError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {SUMMARY_COLUMNS} FROM attempts ORDER BY finished_at, id"
        ))?;
        let rows = stmt.query_map([], summary_from_row)?;
        let mut latest = HashMap::new();
        for summary in rows {
            let summary = summary?;
            if summary.mode.is_exam_result() {
                latest.insert(summary.exam_id, summary);
            }
        }
        Ok(latest)
    }

    /// IDs of the questions whose most recent answer, over all attempts of
    /// an exam, was wrong. Leaving a question unanswered changes nothing.
    pub fn mistakes(&self, exam: ExamId) -> Result<HashSet<String>, LibraryError> {
        let mut stmt = self.conn.prepare(
            "SELECT question_id, result FROM attempt_answers \
             JOIN attempts ON attempts.id = attempt_id \
             WHERE exam_id = ?1 ORDER BY finished_at, attempts.id",
        )?;
        let rows = stmt.query_map(params![exam], |row| {
            Ok((row.get(0)?, known_word(row, 1, result_from_key)?))
        })?;
        let mut mistakes = HashSet::new();
        for row in rows {
            let (question, result): (String, _) = row?;
            match result {
                QuestionResult::Correct => {
                    mistakes.remove(&question);
                }
                QuestionResult::Incorrect => {
                    mistakes.insert(question);
                }
                QuestionResult::Unanswered => {}
            }
        }
        Ok(mistakes)
    }

    /// One attempt with its answers, or `None` if it was deleted.
    pub fn attempt(&self, id: AttemptId) -> Result<Option<StoredAttempt>, LibraryError> {
        let found = self
            .conn
            .query_row(
                &format!(
                    "SELECT {SUMMARY_COLUMNS}, \
                     (SELECT eff_text FROM attempt_texts WHERE id = text_id) \
                     FROM attempts WHERE id = ?1"
                ),
                params![id],
                |row| Ok((summary_from_row(row)?, row.get(8)?)),
            )
            .optional()?;
        let Some((summary, eff_text)) = found else {
            return Ok(None);
        };
        let mut stmt = self.conn.prepare(
            "SELECT question_id, picked, result FROM attempt_answers \
             WHERE attempt_id = ?1 ORDER BY position",
        )?;
        let rows = stmt.query_map(params![id], |row| {
            let picked: String = row.get(1)?;
            Ok(AttemptAnswer {
                question_id: row.get(0)?,
                picked: picked.chars().collect(),
                result: known_word(row, 2, result_from_key)?,
            })
        })?;
        let answers = rows.collect::<rusqlite::Result<_>>()?;
        Ok(Some(StoredAttempt {
            summary,
            eff_text,
            answers,
        }))
    }

    /// Deletes one attempt, if it is there.
    pub fn delete_attempt(&mut self, id: AttemptId) -> Result<(), LibraryError> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM attempt_answers WHERE attempt_id = ?1",
            params![id],
        )?;
        tx.execute("DELETE FROM attempts WHERE id = ?1", params![id])?;
        remove_orphans(&tx)?;
        tx.commit()?;
        Ok(())
    }

    /// Deletes every attempt of an exam. The exam stays.
    pub fn delete_attempts(&mut self, exam: ExamId) -> Result<(), LibraryError> {
        let tx = self.conn.transaction()?;
        delete_all(&tx, exam)?;
        tx.commit()?;
        Ok(())
    }

    /// Makes saving attempts fail, so tests in other modules can see how
    /// that is handled.
    #[cfg(test)]
    pub(crate) fn break_attempts_for_test(&mut self) {
        let broken = self.conn.execute_batch(
            "CREATE TRIGGER broken BEFORE INSERT ON attempts
             BEGIN SELECT RAISE(ABORT, 'disk is full'); END;",
        );
        assert!(broken.is_ok(), "{broken:?}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = include_str!("../../../../tests/fixtures/valid-minimal.md");
    const WARNINGS: &str = include_str!("../../../../tests/fixtures/valid-warnings.md");

    fn attempt(earned: u64, total: u64) -> NewAttempt {
        NewAttempt {
            mode: AttemptMode::Practice,
            earned_points: earned,
            total_points: total,
            passed: Some(earned == total),
            seconds_used: None,
            answers: vec![
                AttemptAnswer {
                    question_id: "1".to_string(),
                    picked: vec!['b', 'd'],
                    result: QuestionResult::Correct,
                },
                AttemptAnswer {
                    question_id: "A2".to_string(),
                    picked: vec!['a'],
                    result: QuestionResult::Incorrect,
                },
                AttemptAnswer {
                    question_id: "3".to_string(),
                    picked: Vec::new(),
                    result: QuestionResult::Unanswered,
                },
            ],
        }
    }

    fn rows(lib: &Library, table: &str) -> i64 {
        lib.conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn attempts_are_saved_and_loaded_newest_first() {
        let mut lib = Library::open_in_memory().unwrap();
        let exam = lib.insert(MINIMAL).unwrap();
        assert!(lib.attempts(exam).unwrap().is_empty());
        assert!(lib.latest_attempts().unwrap().is_empty());

        let first = lib.add_attempt(exam, MINIMAL, &attempt(1, 3)).unwrap();
        let timed = NewAttempt {
            mode: AttemptMode::Exam,
            passed: None,
            seconds_used: Some(125),
            ..attempt(2, 3)
        };
        let second = lib.add_attempt(exam, MINIMAL, &timed).unwrap();

        let list = lib.attempts(exam).unwrap();
        assert_eq!(
            list.iter().map(|a| a.id).collect::<Vec<_>>(),
            [second, first]
        );
        assert_eq!(list[0].mode, AttemptMode::Exam);
        assert_eq!(list[0].seconds_used, Some(125));
        assert_eq!(list[0].passed, None);
        assert_eq!(list[0].percent(), 66);
        assert_eq!(list[1].passed, Some(false));
        assert_eq!(list[1].finished.len(), "2027-01-31 18:05".len());
        assert_eq!(lib.latest_attempts().unwrap()[&exam], list[0]);

        let stored = lib.attempt(first).unwrap().unwrap();
        assert_eq!(stored.summary, list[1]);
        assert_eq!(stored.eff_text, MINIMAL);
        assert_eq!(stored.answers, attempt(1, 3).answers);
        assert_eq!(rows(&lib, "attempt_texts"), 1, "the same text is shared");
        assert_eq!(lib.attempt(999).unwrap(), None);
    }

    #[test]
    fn newest_goes_by_date() {
        let mut lib = Library::open_in_memory().unwrap();
        let exam = lib.insert(MINIMAL).unwrap();
        let newest = lib.add_attempt(exam, MINIMAL, &attempt(1, 3)).unwrap();
        let old = lib.add_attempt(exam, MINIMAL, &attempt(2, 3)).unwrap();
        lib.conn
            .execute("UPDATE attempts SET finished_at = 5 WHERE id = ?1", [old])
            .unwrap();
        assert_eq!(lib.attempts(exam).unwrap()[0].id, newest);
        assert_eq!(lib.latest_attempts().unwrap()[&exam].id, newest);
    }

    #[test]
    fn attempts_keep_the_text_they_were_taken_with() {
        let mut lib = Library::open_in_memory().unwrap();
        let exam = lib.insert(MINIMAL).unwrap();
        let old = lib.add_attempt(exam, MINIMAL, &attempt(1, 3)).unwrap();
        lib.update_text(exam, WARNINGS).unwrap();
        let new = lib.add_attempt(exam, WARNINGS, &attempt(3, 3)).unwrap();
        let stored = lib.attempt(old).unwrap().unwrap();
        assert_eq!(stored.eff_text, MINIMAL);
        assert_eq!(stored.summary.earned_points, 1);

        // The old text goes with the last attempt that used it.
        lib.delete_attempt(old).unwrap();
        assert_eq!(rows(&lib, "attempt_texts"), 1);
        assert_eq!(lib.attempt(new).unwrap().unwrap().eff_text, WARNINGS);
    }

    #[test]
    fn deleting_one_all_or_the_exam_leaves_nothing_behind() {
        let mut lib = Library::open_in_memory().unwrap();
        let builtin = lib.list().unwrap().exams[0].id;
        let exam = lib.insert(MINIMAL).unwrap();
        let kept = lib.add_attempt(builtin, "text", &attempt(1, 1)).unwrap();
        let one = lib.add_attempt(exam, MINIMAL, &attempt(1, 3)).unwrap();
        let two = lib.add_attempt(exam, MINIMAL, &attempt(1, 3)).unwrap();

        lib.delete_attempt(one).unwrap();
        lib.delete_attempt(one).unwrap();
        assert_eq!(lib.attempts(exam).unwrap()[0].id, two);
        assert_eq!(rows(&lib, "attempt_answers"), 6);

        lib.delete_attempts(exam).unwrap();
        assert!(lib.attempts(exam).unwrap().is_empty());
        assert!(lib.get(exam).is_ok(), "the exam stays");

        lib.add_attempt(exam, MINIMAL, &attempt(1, 3)).unwrap();
        lib.delete(exam).unwrap();
        assert_eq!(lib.attempts(builtin).unwrap()[0].id, kept);
        assert_eq!(rows(&lib, "attempts"), 1);
        assert_eq!(rows(&lib, "attempt_answers"), 3);
        assert_eq!(rows(&lib, "attempt_texts"), 1);
        assert!(matches!(
            lib.add_attempt(exam, MINIMAL, &attempt(1, 3)),
            Err(LibraryError::NotFound(id)) if id == exam
        ));
    }

    #[test]
    fn builtin_attempts_survive_an_app_update() {
        let mut lib = Library::open_in_memory().unwrap();
        let builtin = lib.list().unwrap().exams[0].id;
        // An older app version shipped another text.
        lib.conn
            .execute(
                "UPDATE exams SET eff_text = ?1 WHERE id = ?2",
                params![MINIMAL, builtin],
            )
            .unwrap();
        let id = lib.add_attempt(builtin, MINIMAL, &attempt(1, 3)).unwrap();
        lib.seed_builtins().unwrap();
        assert_ne!(lib.text(builtin).unwrap(), MINIMAL);
        assert_eq!(lib.attempts(builtin).unwrap().len(), 1);
        assert_eq!(lib.attempt(id).unwrap().unwrap().eff_text, MINIMAL);
    }

    #[test]
    fn a_mistake_is_a_question_last_answered_wrong() {
        use QuestionResult::{Correct, Incorrect, Unanswered};
        let mut lib = Library::open_in_memory().unwrap();
        let exam = lib.insert(MINIMAL).unwrap();
        let builtin = lib.list().unwrap().exams[0].id;
        let mut add = |exam, mode, results: [QuestionResult; 3]| {
            let answers = ["1", "2", "3"].into_iter().zip(results);
            let new = NewAttempt {
                mode,
                answers: answers
                    .map(|(id, result)| AttemptAnswer {
                        question_id: id.to_string(),
                        picked: Vec::new(),
                        result,
                    })
                    .collect(),
                ..attempt(0, 3)
            };
            lib.add_attempt(exam, MINIMAL, &new).unwrap();
            let mut mistakes: Vec<_> = lib.mistakes(exam).unwrap().into_iter().collect();
            mistakes.sort();
            mistakes.join(" ")
        };
        let practice = AttemptMode::Practice;
        assert_eq!(add(builtin, practice, [Incorrect; 3]), "1 2 3");
        assert_eq!(add(exam, practice, [Incorrect, Correct, Unanswered]), "1");
        assert_eq!(
            add(exam, AttemptMode::Exam, [Unanswered, Incorrect, Correct]),
            "1 2"
        );
        // Fixed, and then wrong again.
        let fixing = AttemptMode::Mistakes;
        assert_eq!(add(exam, fixing, [Correct, Correct, Unanswered]), "");
        assert_eq!(add(exam, practice, [Incorrect, Unanswered, Correct]), "1");
    }

    #[test]
    fn practising_mistakes_is_no_result_of_the_exam() {
        let mut lib = Library::open_in_memory().unwrap();
        let exam = lib.insert(MINIMAL).unwrap();
        let fixing = NewAttempt {
            mode: AttemptMode::Mistakes,
            ..attempt(3, 3)
        };
        lib.add_attempt(exam, MINIMAL, &fixing).unwrap();
        assert!(lib.latest_attempts().unwrap().is_empty());
        assert_eq!(best_attempt(&lib.attempts(exam).unwrap()), None);

        let whole = lib.add_attempt(exam, MINIMAL, &attempt(1, 3)).unwrap();
        lib.add_attempt(exam, MINIMAL, &fixing).unwrap();
        assert_eq!(lib.latest_attempts().unwrap()[&exam].id, whole);
        let list = lib.attempts(exam).unwrap();
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].mode, AttemptMode::Mistakes);
        assert_eq!(best_attempt(&list).unwrap().id, whole);
    }

    #[test]
    fn a_failed_save_stores_nothing() {
        let mut lib = Library::open_in_memory().unwrap();
        let exam = lib.insert(MINIMAL).unwrap();
        lib.break_attempts_for_test();
        assert!(lib.add_attempt(exam, MINIMAL, &attempt(1, 3)).is_err());
        assert_eq!(rows(&lib, "attempt_texts"), 0);
    }

    #[test]
    fn best_is_the_highest_share_and_the_newest_on_a_tie() {
        let make = |id, earned_points, total_points| AttemptSummary {
            id,
            exam_id: 1,
            finished: String::new(),
            mode: AttemptMode::Practice,
            earned_points,
            total_points,
            passed: None,
            seconds_used: None,
        };
        assert_eq!(best_attempt(&[]), None);
        let list = [make(4, 0, 0), make(3, 2, 4), make(2, 1, 2), make(1, 3, 9)];
        assert_eq!(best_attempt(&list).unwrap().id, 3);
    }
}
