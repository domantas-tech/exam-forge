//! Unfinished practice sessions and exams, at most one per exam, so they can
//! be continued later.
//!
//! Like an attempt, unfinished work points to a copy of the exam text it was
//! taken with. That shows which questions were changed in the meantime.

use std::collections::HashSet;
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};

use super::attempts::{self, AttemptMode};
use super::{ExamId, Library, LibraryError};

/// What was done with one question so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgressAnswer {
    pub question_id: String,
    /// The picked option letters, sorted.
    pub picked: Vec<char>,
    /// Checked in practice, so the answer is locked.
    pub checked: bool,
}

/// How far an unfinished session got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    pub mode: AttemptMode,
    /// Index into `answers` of the question the user was on.
    pub position: usize,
    /// The time used so far. `None` when it is not measured.
    pub used: Option<Duration>,
    /// Every question of the session, in order.
    pub answers: Vec<ProgressAnswer>,
}

/// Stored progress, with the exam text the session was taken with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredProgress {
    pub progress: Progress,
    pub eff_text: String,
}

/// Forgets the unfinished session of an exam.
pub(super) fn delete(conn: &Connection, exam: ExamId) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM progress_answers WHERE exam_id = ?1",
        params![exam],
    )?;
    conn.execute("DELETE FROM progress WHERE exam_id = ?1", params![exam])?;
    Ok(())
}

/// Removes the unfinished sessions of exams that are gone.
pub(super) fn remove_orphans(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "DELETE FROM progress_answers WHERE exam_id NOT IN (SELECT id FROM exams);
         DELETE FROM progress WHERE exam_id NOT IN (SELECT id FROM exams);",
    )
}

impl Library {
    /// Stores how far the unfinished session of an exam got, replacing what
    /// was stored before: all of it or nothing. `eff_text` is the exam text
    /// the session was taken with.
    pub fn save_progress(
        &mut self,
        exam: ExamId,
        eff_text: &str,
        progress: &Progress,
    ) -> Result<(), LibraryError> {
        let tx = self.conn.transaction()?;
        let text_id = attempts::text_id(&tx, exam, eff_text)?;
        tx.execute(
            "INSERT INTO progress (exam_id, text_id, mode, position, millis_used) \
             VALUES (?1, ?2, ?3, ?4, ?5) \
             ON CONFLICT (exam_id) DO UPDATE SET text_id = excluded.text_id, \
             mode = excluded.mode, position = excluded.position, \
             millis_used = excluded.millis_used",
            params![
                exam,
                text_id,
                progress.mode.key(),
                i64::try_from(progress.position).unwrap_or(i64::MAX),
                progress
                    .used
                    .map(|used| i64::try_from(used.as_millis()).unwrap_or(i64::MAX)),
            ],
        )?;
        tx.execute(
            "DELETE FROM progress_answers WHERE exam_id = ?1",
            params![exam],
        )?;
        {
            let mut insert = tx.prepare_cached(
                "INSERT INTO progress_answers (exam_id, position, question_id, picked, checked) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for (position, answer) in (0_i64..).zip(&progress.answers) {
                insert.execute(params![
                    exam,
                    position,
                    answer.question_id,
                    answer.picked.iter().collect::<String>(),
                    answer.checked,
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// The unfinished session of an exam, if there is one. An error means
    /// that it cannot be read.
    pub fn progress(&self, exam: ExamId) -> Result<Option<StoredProgress>, LibraryError> {
        let found = self
            .conn
            .query_row(
                "SELECT mode, position, millis_used, \
                 (SELECT eff_text FROM attempt_texts WHERE id = text_id) \
                 FROM progress WHERE exam_id = ?1",
                params![exam],
                |row| {
                    Ok((
                        attempts::known_word(row, 0, AttemptMode::from_key)?,
                        row.get::<_, u32>(1)?,
                        row.get::<_, Option<i64>>(2)?
                            .map(|millis| {
                                u64::try_from(millis).map_err(|_| {
                                    rusqlite::Error::IntegralValueOutOfRange(2, millis)
                                })
                            })
                            .transpose()?,
                        row.get(3)?,
                    ))
                },
            )
            .optional()?;
        let Some((mode, position, millis, eff_text)) = found else {
            return Ok(None);
        };
        let mut stmt = self.conn.prepare(
            "SELECT question_id, picked, checked FROM progress_answers \
             WHERE exam_id = ?1 ORDER BY position",
        )?;
        let rows = stmt.query_map(params![exam], |row| {
            let picked: String = row.get(1)?;
            Ok(ProgressAnswer {
                question_id: row.get(0)?,
                picked: picked.chars().collect(),
                checked: row.get(2)?,
            })
        })?;
        let answers = rows.collect::<rusqlite::Result<_>>()?;
        Ok(Some(StoredProgress {
            progress: Progress {
                mode,
                position: usize::try_from(position).unwrap_or(usize::MAX),
                used: millis.map(Duration::from_millis),
                answers,
            },
            eff_text,
        }))
    }

    /// The exams with an unfinished session, readable or not.
    pub fn exams_in_progress(&self) -> Result<HashSet<ExamId>, LibraryError> {
        let mut stmt = self.conn.prepare("SELECT exam_id FROM progress")?;
        let rows = stmt.query_map([], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Forgets the unfinished session of an exam, if there is one.
    pub fn delete_progress(&mut self, exam: ExamId) -> Result<(), LibraryError> {
        let tx = self.conn.transaction()?;
        delete(&tx, exam)?;
        attempts::remove_unused_texts(&tx)?;
        tx.commit()?;
        Ok(())
    }

    /// Runs SQL, so tests in other modules can damage stored progress or
    /// make saving it fail.
    #[cfg(test)]
    pub(crate) fn run_sql_for_test(&mut self, sql: &str) {
        let done = self.conn.execute_batch(sql);
        assert!(done.is_ok(), "{done:?}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::attempts::NewAttempt;

    const MINIMAL: &str = include_str!("../../../../tests/fixtures/valid-minimal.md");
    const WARNINGS: &str = include_str!("../../../../tests/fixtures/valid-warnings.md");

    fn progress(picked: &str) -> Progress {
        Progress {
            mode: AttemptMode::Practice,
            position: 1,
            used: None,
            answers: vec![
                ProgressAnswer {
                    question_id: "1".to_string(),
                    picked: picked.chars().collect(),
                    checked: true,
                },
                ProgressAnswer {
                    question_id: "A2".to_string(),
                    picked: Vec::new(),
                    checked: false,
                },
            ],
        }
    }

    fn attempt() -> NewAttempt {
        NewAttempt {
            mode: AttemptMode::Practice,
            earned_points: 1,
            total_points: 1,
            passed: None,
            seconds_used: None,
            answers: Vec::new(),
        }
    }

    fn rows(lib: &Library, table: &str) -> i64 {
        lib.conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn progress_is_kept_once_per_exam_and_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite3");
        let mut lib = Library::open(&path).unwrap();
        let exam = lib.insert(MINIMAL).unwrap();
        assert_eq!(lib.progress(exam).unwrap(), None);
        assert!(lib.exams_in_progress().unwrap().is_empty());

        lib.save_progress(exam, MINIMAL, &progress("a")).unwrap();
        let timed = Progress {
            mode: AttemptMode::Exam,
            used: Some(Duration::from_millis(61_250)),
            ..progress("bd")
        };
        lib.save_progress(exam, MINIMAL, &timed).unwrap();
        drop(lib);

        let lib = Library::open(&path).unwrap();
        let stored = lib.progress(exam).unwrap().unwrap();
        assert_eq!(stored.progress, timed);
        assert_eq!(stored.eff_text, MINIMAL);
        assert_eq!(rows(&lib, "progress"), 1);
        assert_eq!(rows(&lib, "attempt_texts"), 1);
        assert_eq!(lib.exams_in_progress().unwrap(), HashSet::from([exam]));
    }

    #[test]
    fn a_finished_attempt_replaces_the_progress() {
        let mut lib = Library::open_in_memory().unwrap();
        let exam = lib.insert(MINIMAL).unwrap();
        lib.save_progress(exam, MINIMAL, &progress("a")).unwrap();
        lib.add_attempt(exam, MINIMAL, &attempt()).unwrap();
        assert_eq!(lib.progress(exam).unwrap(), None);
        assert_eq!(rows(&lib, "progress_answers"), 0);

        // If the attempt cannot be saved, the progress is not lost.
        lib.save_progress(exam, MINIMAL, &progress("a")).unwrap();
        lib.break_attempts_for_test();
        assert!(lib.add_attempt(exam, MINIMAL, &attempt()).is_err());
        assert!(lib.progress(exam).unwrap().is_some());
    }

    #[test]
    fn deleting_attempts_keeps_the_progress_and_its_text() {
        let mut lib = Library::open_in_memory().unwrap();
        let exam = lib.insert(MINIMAL).unwrap();
        lib.add_attempt(exam, WARNINGS, &attempt()).unwrap();
        let id = lib.add_attempt(exam, MINIMAL, &attempt()).unwrap();
        lib.save_progress(exam, MINIMAL, &progress("a")).unwrap();
        lib.delete_attempt(id).unwrap();
        assert_eq!(lib.progress(exam).unwrap().unwrap().eff_text, MINIMAL);
        lib.delete_attempts(exam).unwrap();
        assert_eq!(lib.progress(exam).unwrap().unwrap().eff_text, MINIMAL);
        assert_eq!(rows(&lib, "attempt_texts"), 1);

        lib.delete_progress(exam).unwrap();
        lib.delete_progress(exam).unwrap();
        assert_eq!(lib.progress(exam).unwrap(), None);
        assert_eq!(rows(&lib, "attempt_texts"), 0);
    }

    #[test]
    fn deleting_the_exam_deletes_its_progress() {
        let mut lib = Library::open_in_memory().unwrap();
        let exam = lib.insert(MINIMAL).unwrap();
        lib.save_progress(exam, MINIMAL, &progress("a")).unwrap();
        lib.delete(exam).unwrap();
        for table in ["progress", "progress_answers", "attempt_texts"] {
            assert_eq!(rows(&lib, table), 0, "{table}");
        }
        assert!(lib.save_progress(exam, MINIMAL, &progress("a")).is_err());
        assert_eq!(rows(&lib, "progress"), 0);
    }

    #[test]
    fn builtin_progress_survives_the_next_start() {
        let mut lib = Library::open_in_memory().unwrap();
        let builtin = lib.list().unwrap().exams[0].id;
        lib.save_progress(builtin, MINIMAL, &progress("a")).unwrap();
        lib.seed_builtins().unwrap();
        let stored = lib.progress(builtin).unwrap().unwrap();
        assert_eq!(stored.eff_text, MINIMAL);
    }

    #[test]
    fn damaged_progress_is_an_error() {
        for damage in [
            "UPDATE progress SET mode = 'nonsense'",
            "UPDATE progress SET position = -1",
            "UPDATE progress SET position = 'x'",
            "UPDATE progress SET millis_used = -5",
            "UPDATE progress_answers SET checked = 'x'",
            "UPDATE progress_answers SET question_id = x'00'",
            "PRAGMA foreign_keys = OFF; DELETE FROM attempt_texts",
        ] {
            let mut lib = Library::open_in_memory().unwrap();
            let exam = lib.insert(MINIMAL).unwrap();
            lib.save_progress(exam, MINIMAL, &progress("a")).unwrap();
            lib.run_sql_for_test(damage);
            let err = lib.progress(exam).unwrap_err();
            assert!(err.is_damaged_value(), "{damage}: {err}");
            // It can be replaced.
            lib.save_progress(exam, MINIMAL, &progress("b")).unwrap();
            assert!(lib.progress(exam).unwrap().is_some(), "{damage}");
        }
    }

    #[test]
    fn a_database_failure_is_not_damaged_progress() {
        let mut lib = Library::open_in_memory().unwrap();
        let exam = lib.insert(MINIMAL).unwrap();
        lib.run_sql_for_test("ALTER TABLE progress RENAME TO hidden");
        assert!(!lib.progress(exam).unwrap_err().is_damaged_value());
    }

    /// Saving happens on the UI thread, so print how long it takes. Run with
    /// `cargo test --release -- --ignored --nocapture save_time`.
    #[test]
    #[ignore = "a measurement, not a check"]
    fn save_time() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::open(&dir.path().join("library.sqlite3")).unwrap();
        let exam = lib.insert(MINIMAL).unwrap();
        let text = "x".repeat(300_000);
        let mut progress = progress("a");
        progress.answers = vec![progress.answers[0].clone(); 200];
        let mut times: Vec<Duration> = (0..200)
            .map(|_| {
                let start = std::time::Instant::now();
                lib.save_progress(exam, &text, &progress).unwrap();
                start.elapsed()
            })
            .collect();
        times.sort();
        println!("median {:?}, slowest {:?}", times[100], times[199]);
    }
}
