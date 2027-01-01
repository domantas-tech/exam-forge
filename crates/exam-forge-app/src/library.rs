//! The local exam library: a SQLite database in the platform data folder.
//!
//! Each exam is stored as its raw EFF text and re-parsed when it is opened,
//! so the parser stays the single source of truth for the format
//! (`docs/TEMPLATE_SPEC.md`). A few header fields are copied into their own
//! columns so the library list can be shown without parsing every exam.
//!
//! The built-in ISTQB CTFL excerpt is compiled into the app and written to
//! the database every time it is opened, so it is always present and always
//! listed first. Built-in exams cannot be deleted; built-in rows that no
//! longer ship with the app are removed when the library is opened.
//!
//! Finished attempts are stored by the [`attempts`] submodule, unfinished
//! ones by [`progress`].
//!
//! This module has no GUI dependencies and is unit-tested directly.

pub mod attempts;
pub mod progress;

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params, params_from_iter};

/// Database row ID of an exam.
pub type ExamId = i64;

/// Stable key of the built-in ISTQB CTFL excerpt.
pub const BUILTIN_CTFL_KEY: &str = "istqb-ctfl-v4-sample-a-excerpt";

/// EFF text of the built-in ISTQB CTFL excerpt.
const CTFL_EFF: &str = include_str!("../../../docs/examples/istqb-ctfl-sample-a-excerpt.md");

/// Every built-in exam shipped with this version: stable key and EFF text.
const BUILTINS: &[(&str, &str)] = &[(BUILTIN_CTFL_KEY, CTFL_EFF)];

/// How long to wait for another process that holds the database lock.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// SQL expression that is 1 for a built-in row and 0 otherwise, even when
/// the `builtin` column holds an unexpected value. Anything other than 0
/// counts as built-in, so a damaged row is never deleted by mistake.
const BUILTIN_FLAG_SQL: &str = "(builtin IS NOT 0)";

/// Current database schema version, stored in `PRAGMA user_version`.
const SCHEMA_VERSION: i32 = 5;

/// File name of the library database inside the data folder.
const DB_FILE_NAME: &str = "library.sqlite3";

/// Columns read for an [`ExamSummary`], in the order `summary_from_row`
/// expects.
const SUMMARY_COLUMNS: &str = "id, title, source, description, question_count, \
     time_limit_minutes, pass_percent, builtin, added_at";

/// What the library list shows about one exam.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExamSummary {
    pub id: ExamId,
    pub title: String,
    pub source: Option<String>,
    pub description: Option<String>,
    pub question_count: u32,
    pub time_limit_minutes: Option<u32>,
    pub pass_percent: Option<u8>,
    /// Built-in exams ship with the app and cannot be deleted.
    pub builtin: bool,
    /// Seconds since the Unix epoch.
    pub added_at: i64,
}

/// A library row whose details could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DamagedExam {
    pub id: ExamId,
    /// Built-in rows cannot be deleted.
    pub builtin: bool,
    /// What is wrong, for the user.
    pub message: String,
}

/// The library list: healthy exams plus rows that could not be read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListResult {
    /// Built-in exams first, then by title (case-insensitive), then by ID.
    pub exams: Vec<ExamSummary>,
    /// Damaged rows, by ID.
    pub damaged: Vec<DamagedExam>,
}

/// A stored exam, parsed and ready to use.
#[derive(Debug, Clone)]
pub struct StoredExam {
    pub summary: ExamSummary,
    pub exam: eff::Exam,
    /// The EFF text `exam` was parsed from.
    pub text: String,
}

/// What the user did with one question on the compare screen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Review {
    /// Compared with the source and found correct.
    pub checked: bool,
    /// The matching source page: PDF file name and page, counted from 0.
    pub page: Option<(String, u32)>,
}

/// Something went wrong with the library.
#[derive(Debug)]
pub enum LibraryError {
    /// The system has no folder for app data.
    NoDataDir,
    /// The library folder could not be created.
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// The database reported an error.
    Db(rusqlite::Error),
    /// The exam text has errors; one message per error.
    Invalid(Vec<String>),
    /// No exam with this ID.
    NotFound(ExamId),
    /// Built-in exams cannot be changed or deleted.
    BuiltinReadOnly,
    /// A stored exam could not be read back. `id` is `None` for the
    /// built-in exam compiled into the app.
    Corrupt { id: Option<ExamId>, message: String },
    /// The database was created by a newer version of the app.
    NewerSchema(i32),
}

impl fmt::Display for LibraryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LibraryError::NoDataDir => f.write_str(
                "Could not find a folder for app data on this system, so the exam library \
                 cannot be stored.",
            ),
            LibraryError::Io { path, source } => write!(
                f,
                "Could not create the library folder \"{}\": {source}",
                path.display()
            ),
            LibraryError::Db(err) => write!(f, "The exam library database failed: {err}"),
            LibraryError::Invalid(errors) => {
                let count = errors.len();
                let noun = if count == 1 { "error" } else { "errors" };
                write!(f, "The exam was not added because it has {count} {noun}:")?;
                for error in errors {
                    write!(f, "\n- {error}")?;
                }
                Ok(())
            }
            LibraryError::NotFound(id) => write!(f, "Exam #{id} is no longer in the library."),
            LibraryError::BuiltinReadOnly => {
                f.write_str("Built-in exams are part of the app and cannot be deleted.")
            }
            LibraryError::Corrupt {
                id: Some(id),
                message,
            } => write!(
                f,
                "Exam #{id} in the library is damaged and cannot be opened: {message}"
            ),
            LibraryError::Corrupt { id: None, message } => {
                write!(f, "The built-in exam is damaged: {message}")
            }
            LibraryError::NewerSchema(version) => write!(
                f,
                "The exam library was created by a newer version of Exam Forge (schema \
                 version {version}). Update the app to open it."
            ),
        }
    }
}

impl LibraryError {
    /// Whether a stored value itself is wrong. Any other failure, such as a
    /// locked database, may go away.
    pub fn is_damaged_value(&self) -> bool {
        use rusqlite::Error;
        matches!(
            self,
            LibraryError::Db(
                Error::FromSqlConversionFailure(..)
                    | Error::InvalidColumnType(..)
                    | Error::IntegralValueOutOfRange(..)
                    | Error::Utf8Error(..)
            )
        )
    }
}

impl std::error::Error for LibraryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            LibraryError::Io { source, .. } => Some(source),
            LibraryError::Db(err) => Some(err),
            _ => None,
        }
    }
}

impl From<rusqlite::Error> for LibraryError {
    fn from(err: rusqlite::Error) -> Self {
        LibraryError::Db(err)
    }
}

/// Raw column values of a summary row, before range checks.
struct RawSummary {
    id: i64,
    title: String,
    source: Option<String>,
    description: Option<String>,
    question_count: i64,
    time_limit_minutes: Option<i64>,
    pass_percent: Option<i64>,
    builtin: i64,
    added_at: i64,
}

fn raw_summary_from_row(row: &Row<'_>) -> rusqlite::Result<RawSummary> {
    Ok(RawSummary {
        id: row.get(0)?,
        title: row.get(1)?,
        source: row.get(2)?,
        description: row.get(3)?,
        question_count: row.get(4)?,
        time_limit_minutes: row.get(5)?,
        pass_percent: row.get(6)?,
        builtin: row.get(7)?,
        added_at: row.get(8)?,
    })
}

impl RawSummary {
    /// Converts database integers to their real types, reporting values out
    /// of range as a damaged row.
    fn into_summary(self) -> Result<ExamSummary, LibraryError> {
        let id = self.id;
        let corrupt = |field: &str, value: i64| LibraryError::Corrupt {
            id: Some(id),
            message: format!("invalid {field} value {value}"),
        };
        let question_count = u32::try_from(self.question_count)
            .map_err(|_| corrupt("question count", self.question_count))?;
        let time_limit_minutes = self
            .time_limit_minutes
            .map(|v| u32::try_from(v).map_err(|_| corrupt("time limit", v)))
            .transpose()?;
        let pass_percent = self
            .pass_percent
            .map(|v| {
                u8::try_from(v)
                    .ok()
                    .filter(|p| (1..=100).contains(p))
                    .ok_or_else(|| corrupt("pass mark", v))
            })
            .transpose()?;
        Ok(ExamSummary {
            id,
            title: self.title,
            source: self.source,
            description: self.description,
            question_count,
            time_limit_minutes,
            pass_percent,
            builtin: self.builtin != 0,
            added_at: self.added_at,
        })
    }
}

/// Parses EFF text, returning the exam or one message per error. Warnings
/// are allowed.
fn parse(text: &str) -> Result<eff::Exam, Vec<String>> {
    let outcome = eff::parse_eff(text);
    let errors: Vec<String> = outcome.errors().map(ToString::to_string).collect();
    match outcome.exam {
        Some(exam) if errors.is_empty() => Ok(exam),
        _ if errors.is_empty() => Err(vec!["The exam could not be read.".to_string()]),
        _ => Err(errors),
    }
}

fn now_unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_secs()).ok())
        .unwrap_or(0)
}

/// The exam library.
#[derive(Debug)]
pub struct Library {
    conn: Connection,
    /// Database file, or `None` for an in-memory library.
    path: Option<PathBuf>,
}

impl Library {
    /// Where the library is stored by default: `library.sqlite3` in the
    /// platform data folder.
    pub fn default_path() -> Result<PathBuf, LibraryError> {
        directories::ProjectDirs::from("", "", "exam-forge")
            .map(|dirs| dirs.data_dir().join(DB_FILE_NAME))
            .ok_or(LibraryError::NoDataDir)
    }

    /// Opens (or creates) the library at `path`, creating its folder,
    /// upgrading the schema and adding the built-in exams.
    pub fn open(path: &Path) -> Result<Self, LibraryError> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(|source| LibraryError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let conn = Connection::open(path)?;
        Self::from_connection(conn, Some(path.to_path_buf()))
    }

    /// Opens an empty library that lives only in memory (with the built-in
    /// exams).
    pub fn open_in_memory() -> Result<Self, LibraryError> {
        Self::from_connection(Connection::open_in_memory()?, None)
    }

    fn from_connection(conn: Connection, path: Option<PathBuf>) -> Result<Self, LibraryError> {
        conn.busy_timeout(BUSY_TIMEOUT)?;
        // Write-ahead logging makes the frequent saves of unfinished sessions
        // fast. Where it is not possible, everything still works, only slower.
        let _mode: rusqlite::Result<String> =
            conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0));
        let mut library = Library { conn, path };
        library.migrate()?;
        library.seed_builtins()?;
        Ok(library)
    }

    /// The database file, or `None` for an in-memory library.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// All exams: built-in ones first, then by title (case-insensitive,
    /// Unicode-aware), then by ID. A row that cannot be read does not hide
    /// the others: it is reported in [`ListResult::damaged`].
    pub fn list(&self) -> Result<ListResult, LibraryError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {SUMMARY_COLUMNS}, {BUILTIN_FLAG_SQL} FROM exams ORDER BY id"
        ))?;
        let rows = stmt.query_map([], |row| {
            let id: ExamId = row.get(0)?;
            let builtin: i64 = row.get(9)?;
            Ok((id, builtin != 0, raw_summary_from_row(row)))
        })?;
        let mut result = ListResult::default();
        for row in rows {
            let (id, builtin, raw) = row?;
            let summary = raw
                .map_err(|_| "some of its stored details are unreadable".to_string())
                .and_then(|raw| {
                    raw.into_summary().map_err(|err| match err {
                        LibraryError::Corrupt { message, .. } => message,
                        other => other.to_string(),
                    })
                });
            match summary {
                Ok(summary) => result.exams.push(summary),
                Err(message) => result.damaged.push(DamagedExam {
                    id,
                    builtin,
                    message,
                }),
            }
        }
        sort_exams(&mut result.exams);
        Ok(result)
    }

    /// Loads and parses one exam.
    pub fn get(&self, id: ExamId) -> Result<StoredExam, LibraryError> {
        let found = self
            .conn
            .query_row(
                &format!("SELECT {SUMMARY_COLUMNS}, eff_text FROM exams WHERE id = ?1"),
                params![id],
                |row| Ok((raw_summary_from_row(row)?, row.get::<_, String>(9)?)),
            )
            .optional()?;
        let (raw, text) = found.ok_or(LibraryError::NotFound(id))?;
        let summary = raw.into_summary()?;
        let exam = parse(&text).map_err(|errors| LibraryError::Corrupt {
            id: Some(id),
            message: errors.join("; "),
        })?;
        Ok(StoredExam {
            summary,
            exam,
            text,
        })
    }

    /// Validates EFF text and adds it to the library. Errors reject the
    /// exam with [`LibraryError::Invalid`]; warnings are allowed.
    pub fn insert(&mut self, eff_text: &str) -> Result<ExamId, LibraryError> {
        self.insert_with_pictures(eff_text, &[])
    }

    /// Adds a user exam together with its pictures (path, file contents):
    /// all of it, or nothing.
    pub fn insert_with_pictures(
        &mut self,
        eff_text: &str,
        pictures: &[(String, Vec<u8>)],
    ) -> Result<ExamId, LibraryError> {
        let exam = parse(eff_text).map_err(LibraryError::Invalid)?;
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO exams (builtin_key, title, source, description, question_count, \
             time_limit_minutes, pass_percent, builtin, eff_text, added_at) \
             VALUES (NULL, ?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?8)",
            params![
                exam.title,
                exam.source,
                exam.description,
                exam.question_count,
                exam.time_limit_minutes,
                exam.pass_percent,
                eff_text,
                now_unix_seconds(),
            ],
        )?;
        let id = tx.last_insert_rowid();
        for (path, data) in pictures {
            tx.execute(
                "INSERT INTO pictures (exam_id, path, data) VALUES (?1, ?2, ?3)",
                params![id, path, data],
            )?;
        }
        tx.commit()?;
        Ok(id)
    }

    /// Deletes a user exam. Built-in exams are refused.
    pub fn delete(&mut self, id: ExamId) -> Result<(), LibraryError> {
        if self.is_builtin(id)? {
            return Err(LibraryError::BuiltinReadOnly);
        }
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM pictures WHERE exam_id = ?1", params![id])?;
        tx.execute("DELETE FROM reviews WHERE exam_id = ?1", params![id])?;
        progress::delete(&tx, id)?;
        attempts::delete_all(&tx, id)?;
        tx.execute("DELETE FROM exams WHERE id = ?1", params![id])?;
        tx.commit()?;
        Ok(())
    }

    fn is_builtin(&self, id: ExamId) -> Result<bool, LibraryError> {
        let builtin: Option<i64> = self
            .conn
            .query_row(
                &format!("SELECT {BUILTIN_FLAG_SQL} FROM exams WHERE id = ?1"),
                params![id],
                |row| row.get(0),
            )
            .optional()?;
        builtin.map(|b| b != 0).ok_or(LibraryError::NotFound(id))
    }

    /// The EFF text of an exam.
    pub fn text(&self, id: ExamId) -> Result<String, LibraryError> {
        self.conn
            .query_row(
                "SELECT eff_text FROM exams WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(LibraryError::NotFound(id))
    }

    /// Replaces the text of a user exam. Errors in the text reject it with
    /// [`LibraryError::Invalid`]. Built-in exams are refused.
    pub fn update_text(&mut self, id: ExamId, eff_text: &str) -> Result<(), LibraryError> {
        let exam = parse(eff_text).map_err(LibraryError::Invalid)?;
        if self.is_builtin(id)? {
            return Err(LibraryError::BuiltinReadOnly);
        }
        self.conn.execute(
            "UPDATE exams SET title = ?2, source = ?3, description = ?4, question_count = ?5, \
             time_limit_minutes = ?6, pass_percent = ?7, eff_text = ?8 WHERE id = ?1",
            params![
                id,
                exam.title,
                exam.source,
                exam.description,
                exam.question_count,
                exam.time_limit_minutes,
                exam.pass_percent,
                eff_text,
            ],
        )?;
        Ok(())
    }

    /// The compare-screen notes of an exam, by question ID.
    pub fn reviews(&self, id: ExamId) -> Result<HashMap<String, Review>, LibraryError> {
        let mut stmt = self.conn.prepare(
            "SELECT question_id, checked IS NOT 0, pdf_name, page FROM reviews \
             WHERE exam_id = ?1",
        )?;
        let rows = stmt.query_map(params![id], |row| {
            let name: Option<String> = row.get(2)?;
            let page: Option<i64> = row.get(3)?;
            let page = page.and_then(|p| u32::try_from(p).ok());
            let review = Review {
                checked: row.get(1)?,
                page: name.zip(page),
            };
            Ok((row.get(0)?, review))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Stores the compare-screen notes of one question.
    pub fn set_review(
        &mut self,
        id: ExamId,
        question: &str,
        review: &Review,
    ) -> Result<(), LibraryError> {
        let (name, page) = review.page.clone().unzip();
        let stored = self.conn.execute(
            "INSERT INTO reviews (exam_id, question_id, checked, pdf_name, page) \
             SELECT id, ?2, ?3, ?4, ?5 FROM exams WHERE id = ?1 \
             ON CONFLICT (exam_id, question_id) DO UPDATE SET checked = excluded.checked, \
             pdf_name = excluded.pdf_name, page = excluded.page",
            params![id, question, review.checked, name, page],
        )?;
        if stored == 0 {
            return Err(LibraryError::NotFound(id));
        }
        Ok(())
    }

    /// The pictures added to an exam: path and PNG or JPEG data.
    pub fn pictures(&self, id: ExamId) -> Result<Vec<(String, Vec<u8>)>, LibraryError> {
        let mut stmt = self
            .conn
            .prepare("SELECT path, data FROM pictures WHERE exam_id = ?1 ORDER BY path")?;
        let rows = stmt.query_map(params![id], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Adds or replaces a picture. Built-in exams can have pictures too: the
    /// pictures belong to the user, the exam text is not changed.
    pub fn set_picture(&mut self, id: ExamId, path: &str, data: &[u8]) -> Result<(), LibraryError> {
        let added = self.conn.execute(
            "INSERT INTO pictures (exam_id, path, data) \
             SELECT id, ?2, ?3 FROM exams WHERE id = ?1 \
             ON CONFLICT (exam_id, path) DO UPDATE SET data = excluded.data",
            params![id, path, data],
        )?;
        if added == 0 {
            return Err(LibraryError::NotFound(id));
        }
        Ok(())
    }

    /// Removes a picture, if it is there.
    pub fn remove_picture(&mut self, id: ExamId, path: &str) -> Result<(), LibraryError> {
        self.conn.execute(
            "DELETE FROM pictures WHERE exam_id = ?1 AND path = ?2",
            params![id, path],
        )?;
        Ok(())
    }

    /// Puts an out-of-range value into a row, so tests in other modules
    /// can see how damaged rows are handled.
    #[cfg(test)]
    pub(crate) fn damage_for_test(&mut self, id: ExamId) {
        let changed = self
            .conn
            .execute(
                "UPDATE exams SET question_count = -1 WHERE id = ?1",
                params![id],
            )
            .unwrap_or(0);
        assert_eq!(changed, 1, "exam #{id} was not damaged");
    }

    /// Creates or upgrades the schema. A database from a newer app version
    /// is left untouched.
    fn migrate(&mut self) -> Result<(), LibraryError> {
        let version = self.user_version()?;
        if version > SCHEMA_VERSION {
            return Err(LibraryError::NewerSchema(version));
        }
        if version == SCHEMA_VERSION {
            return Ok(());
        }
        // Take the write lock first, then look again: another instance of
        // the app may have migrated the database in the meantime.
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i32 = tx.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(LibraryError::NewerSchema(version));
        }
        if version == 0 {
            tx.execute_batch(
                "CREATE TABLE exams (
                    id INTEGER PRIMARY KEY,
                    builtin_key TEXT UNIQUE,
                    title TEXT NOT NULL,
                    source TEXT,
                    description TEXT,
                    question_count INTEGER NOT NULL,
                    time_limit_minutes INTEGER,
                    pass_percent INTEGER,
                    builtin INTEGER NOT NULL DEFAULT 0,
                    eff_text TEXT NOT NULL,
                    added_at INTEGER NOT NULL
                );",
            )?;
        }
        if version < 2 {
            // Pictures by the path the exam text uses for them.
            tx.execute_batch(
                "CREATE TABLE pictures (
                    exam_id INTEGER NOT NULL REFERENCES exams (id) ON DELETE CASCADE,
                    path TEXT NOT NULL,
                    data BLOB NOT NULL,
                    PRIMARY KEY (exam_id, path)
                );",
            )?;
        }
        if version < 3 {
            // What the user did on the compare screen, per question.
            tx.execute_batch(
                "CREATE TABLE reviews (
                    exam_id INTEGER NOT NULL REFERENCES exams (id) ON DELETE CASCADE,
                    question_id TEXT NOT NULL,
                    checked INTEGER NOT NULL DEFAULT 0,
                    pdf_name TEXT,
                    page INTEGER,
                    PRIMARY KEY (exam_id, question_id)
                );",
            )?;
        }
        if version < 4 {
            // Finished attempts, with the exam text they were taken with.
            tx.execute_batch(
                "CREATE TABLE attempt_texts (
                    id INTEGER PRIMARY KEY,
                    exam_id INTEGER NOT NULL REFERENCES exams (id) ON DELETE CASCADE,
                    eff_text TEXT NOT NULL
                );
                CREATE TABLE attempts (
                    id INTEGER PRIMARY KEY,
                    exam_id INTEGER NOT NULL REFERENCES exams (id) ON DELETE CASCADE,
                    text_id INTEGER NOT NULL REFERENCES attempt_texts (id),
                    finished_at INTEGER NOT NULL,
                    mode TEXT NOT NULL,
                    earned_points INTEGER NOT NULL,
                    total_points INTEGER NOT NULL,
                    passed INTEGER,
                    seconds_used INTEGER
                );
                CREATE INDEX attempts_by_exam ON attempts (exam_id, finished_at);
                CREATE TABLE attempt_answers (
                    attempt_id INTEGER NOT NULL REFERENCES attempts (id) ON DELETE CASCADE,
                    position INTEGER NOT NULL,
                    question_id TEXT NOT NULL,
                    picked TEXT NOT NULL,
                    result TEXT NOT NULL,
                    PRIMARY KEY (attempt_id, position)
                );",
            )?;
        }
        if version < 5 {
            // The unfinished session of an exam, at most one.
            tx.execute_batch(
                "CREATE TABLE progress (
                    exam_id INTEGER PRIMARY KEY REFERENCES exams (id) ON DELETE CASCADE,
                    text_id INTEGER NOT NULL REFERENCES attempt_texts (id),
                    mode TEXT NOT NULL,
                    position INTEGER NOT NULL,
                    millis_used INTEGER
                );
                CREATE TABLE progress_answers (
                    exam_id INTEGER NOT NULL REFERENCES exams (id) ON DELETE CASCADE,
                    position INTEGER NOT NULL,
                    question_id TEXT NOT NULL,
                    picked TEXT NOT NULL,
                    checked INTEGER NOT NULL,
                    PRIMARY KEY (exam_id, position)
                );",
            )?;
        }
        tx.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION};"))?;
        tx.commit()?;
        Ok(())
    }

    fn user_version(&self) -> Result<i32, LibraryError> {
        Ok(self
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))?)
    }

    /// Writes the built-in exams, replacing older copies, and removes
    /// built-in rows that this version no longer ships. Safe to run on
    /// every start.
    fn seed_builtins(&mut self) -> Result<(), LibraryError> {
        let mut parsed = Vec::with_capacity(BUILTINS.len());
        for (key, text) in BUILTINS {
            let exam = parse(text).map_err(|errors| LibraryError::Corrupt {
                id: None,
                message: errors.join("; "),
            })?;
            parsed.push((*key, *text, exam));
        }

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let placeholders: Vec<String> = (1..=BUILTINS.len()).map(|i| format!("?{i}")).collect();
        tx.execute(
            &format!(
                "DELETE FROM exams WHERE {BUILTIN_FLAG_SQL} \
                 AND (builtin_key IS NULL OR builtin_key NOT IN ({}))",
                placeholders.join(", ")
            ),
            params_from_iter(BUILTINS.iter().map(|(key, _)| *key)),
        )?;
        for (key, text, exam) in &parsed {
            tx.execute(
                "INSERT INTO exams (builtin_key, title, source, description, question_count, \
                 time_limit_minutes, pass_percent, builtin, eff_text, added_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, ?9) \
                 ON CONFLICT(builtin_key) DO UPDATE SET \
                 title = excluded.title, source = excluded.source, \
                 description = excluded.description, question_count = excluded.question_count, \
                 time_limit_minutes = excluded.time_limit_minutes, \
                 pass_percent = excluded.pass_percent, builtin = 1, eff_text = excluded.eff_text",
                params![
                    key,
                    exam.title,
                    exam.source,
                    exam.description,
                    exam.question_count,
                    exam.time_limit_minutes,
                    exam.pass_percent,
                    text,
                    now_unix_seconds(),
                ],
            )?;
        }
        // What belonged to built-in exams that no longer ship.
        tx.execute_batch(
            "DELETE FROM pictures WHERE exam_id NOT IN (SELECT id FROM exams);
             DELETE FROM reviews WHERE exam_id NOT IN (SELECT id FROM exams);",
        )?;
        progress::remove_orphans(&tx)?;
        attempts::remove_orphans(&tx)?;
        tx.commit()?;
        Ok(())
    }
}

/// Sorts built-in exams first, then by lowercased title (so non-ASCII
/// letters fold too, unlike SQLite's `NOCASE`), then by ID.
fn sort_exams(exams: &mut [ExamSummary]) {
    exams.sort_by_cached_key(|e| (!e.builtin, e.title.to_lowercase(), e.id));
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID_MINIMAL: &str = include_str!("../../../tests/fixtures/valid-minimal.md");
    const VALID_WARNINGS: &str = include_str!("../../../tests/fixtures/valid-warnings.md");
    const INVALID_STRUCTURE: &str = include_str!("../../../tests/fixtures/invalid-structure.md");

    const ALPHA_EXAM: &str = "@exam-forge 1\ntitle: AAA first alphabetically\n\
                              question_count: 1\n@question 1\n@stem\nQ?\n@options\na) A\nb) B\n\
                              @answer a\n@end-exam\n";

    fn memory() -> Library {
        Library::open_in_memory().unwrap()
    }

    fn count(lib: &Library) -> usize {
        lib.list().unwrap().exams.len()
    }

    #[test]
    fn builtin_eff_parses_without_errors() {
        assert!(parse(CTFL_EFF).is_ok());
    }

    #[test]
    fn seed_creates_builtin_ctfl_first() {
        let lib = memory();
        let list = lib.list().unwrap().exams;
        assert_eq!(list.len(), 1);
        let first = &list[0];
        assert!(first.builtin);
        assert!(first.title.starts_with("ISTQB CTFL"), "{}", first.title);
        assert_eq!(first.question_count, 6);
        assert_eq!(first.time_limit_minutes, Some(60));
        assert_eq!(first.pass_percent, Some(65));

        let stored = lib.get(first.id).unwrap();
        assert_eq!(stored.exam.questions().count(), 6);
        assert_eq!(stored.summary, *first);
    }

    #[test]
    fn seed_is_idempotent() {
        let mut lib = memory();
        let before = lib.list().unwrap().exams;
        lib.seed_builtins().unwrap();
        lib.seed_builtins().unwrap();
        assert_eq!(lib.list().unwrap().exams, before);
    }

    #[test]
    fn reopen_file_db_keeps_user_exams_and_single_builtin() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("library.sqlite3");

        let user_id = {
            let mut lib = Library::open(&path).unwrap();
            assert_eq!(lib.path(), Some(path.as_path()));
            lib.insert(VALID_MINIMAL).unwrap()
        };

        let lib = Library::open(&path).unwrap();
        let list = lib.list().unwrap().exams;
        assert_eq!(list.len(), 2);
        assert_eq!(list.iter().filter(|e| e.builtin).count(), 1);
        assert!(list[0].builtin);
        assert_eq!(list[1].id, user_id);
        assert_eq!(list[1].title, "Minimal exam");
    }

    #[test]
    fn builtin_sorts_before_user_exams_even_alphabetically() {
        let mut lib = memory();
        lib.insert(ALPHA_EXAM).unwrap();
        lib.insert(VALID_MINIMAL).unwrap();
        let titles: Vec<_> = lib
            .list()
            .unwrap()
            .exams
            .into_iter()
            .map(|e| e.title)
            .collect();
        assert!(titles[0].starts_with("ISTQB CTFL"), "{titles:?}");
        assert_eq!(titles[1], "AAA first alphabetically");
        assert_eq!(titles[2], "Minimal exam");
    }

    #[test]
    fn pictures_are_stored_replaced_and_removed() {
        let mut lib = memory();
        let builtin = lib.list().unwrap().exams[0].id;
        let user = lib.insert(VALID_MINIMAL).unwrap();
        lib.set_picture(user, "images/b.png", b"1").unwrap();
        lib.set_picture(user, "images/a.png", b"2").unwrap();
        lib.set_picture(user, "images/b.png", b"3").unwrap();
        lib.set_picture(builtin, "images/a.png", b"4").unwrap();
        assert_eq!(
            lib.pictures(user).unwrap(),
            [
                ("images/a.png".to_string(), b"2".to_vec()),
                ("images/b.png".to_string(), b"3".to_vec())
            ]
        );
        lib.remove_picture(user, "images/a.png").unwrap();
        lib.remove_picture(user, "images/none.png").unwrap();
        assert_eq!(lib.pictures(user).unwrap().len(), 1);

        // Deleting an exam deletes its pictures only; starting the app
        // again keeps those of the built-in exam.
        lib.delete(user).unwrap();
        lib.seed_builtins().unwrap();
        assert!(lib.pictures(user).unwrap().is_empty());
        assert_eq!(lib.pictures(builtin).unwrap().len(), 1);
        assert!(matches!(
            lib.set_picture(user, "images/a.png", b"5"),
            Err(LibraryError::NotFound(id)) if id == user
        ));
    }

    #[test]
    fn an_exam_is_added_with_its_pictures_or_not_at_all() {
        let mut lib = memory();
        let picture = |path: &str| (path.to_string(), vec![1, 2, 3]);
        let pictures = [picture("images/a.png"), picture("images/b.png")];
        let id = lib.insert_with_pictures(VALID_MINIMAL, &pictures).unwrap();
        assert_eq!(lib.pictures(id).unwrap().len(), 2);
        let count = lib.list().unwrap().exams.len();
        let twice = [picture("images/a.png"), picture("images/a.png")];
        assert!(lib.insert_with_pictures(VALID_MINIMAL, &twice).is_err());
        assert_eq!(lib.list().unwrap().exams.len(), count);
    }

    #[test]
    fn reviews_are_stored_per_question_and_deleted_with_the_exam() {
        let mut lib = memory();
        let id = lib.insert(VALID_MINIMAL).unwrap();
        assert!(lib.reviews(id).unwrap().is_empty());
        let mut review = Review {
            checked: false,
            page: Some(("exam.pdf".to_string(), 7)),
        };
        lib.set_review(id, "1", &review).unwrap();
        review.checked = true;
        lib.set_review(id, "1", &review).unwrap();
        lib.set_review(id, "2", &Review::default()).unwrap();
        let stored = lib.reviews(id).unwrap();
        assert_eq!(stored.len(), 2);
        assert_eq!(stored["1"], review);
        assert_eq!(stored["2"], Review::default());
        lib.delete(id).unwrap();
        assert!(lib.reviews(id).unwrap().is_empty());
        assert!(lib.set_review(id, "1", &review).is_err());
    }

    #[test]
    fn update_text_keeps_the_exam_valid_and_builtins_unchanged() {
        let mut lib = memory();
        let builtin = lib.list().unwrap().exams[0].id;
        let id = lib.insert(VALID_MINIMAL).unwrap();
        lib.update_text(id, ALPHA_EXAM).unwrap();
        assert_eq!(lib.text(id).unwrap(), ALPHA_EXAM);
        let title = lib.get(id).unwrap().summary.title;
        assert_eq!(title, "AAA first alphabetically");

        let err = lib.update_text(id, INVALID_STRUCTURE).unwrap_err();
        assert!(matches!(err, LibraryError::Invalid(_)));
        assert_eq!(lib.text(id).unwrap(), ALPHA_EXAM);
        let err = lib.update_text(builtin, ALPHA_EXAM).unwrap_err();
        assert!(matches!(err, LibraryError::BuiltinReadOnly));
        assert!(matches!(lib.text(999), Err(LibraryError::NotFound(999))));
    }

    /// The schema exactly as older app versions created it, step by step.
    /// Released versions wrote these, so never change them.
    const OLD_SCHEMAS: [&str; 4] = [
        "CREATE TABLE exams (id INTEGER PRIMARY KEY, builtin_key TEXT UNIQUE,
             title TEXT NOT NULL, source TEXT, description TEXT,
             question_count INTEGER NOT NULL, time_limit_minutes INTEGER,
             pass_percent INTEGER, builtin INTEGER NOT NULL DEFAULT 0,
             eff_text TEXT NOT NULL, added_at INTEGER NOT NULL);",
        "CREATE TABLE pictures (
             exam_id INTEGER NOT NULL REFERENCES exams (id) ON DELETE CASCADE,
             path TEXT NOT NULL, data BLOB NOT NULL, PRIMARY KEY (exam_id, path));
         INSERT INTO pictures VALUES (7, 'images/a.png', x'01');",
        "CREATE TABLE reviews (
             exam_id INTEGER NOT NULL REFERENCES exams (id) ON DELETE CASCADE,
             question_id TEXT NOT NULL, checked INTEGER NOT NULL DEFAULT 0,
             pdf_name TEXT, page INTEGER, PRIMARY KEY (exam_id, question_id));
         INSERT INTO reviews VALUES (7, '1', 1, 'exam.pdf', 3);",
        "CREATE TABLE attempt_texts (id INTEGER PRIMARY KEY,
             exam_id INTEGER NOT NULL REFERENCES exams (id) ON DELETE CASCADE,
             eff_text TEXT NOT NULL);
         CREATE TABLE attempts (id INTEGER PRIMARY KEY,
             exam_id INTEGER NOT NULL REFERENCES exams (id) ON DELETE CASCADE,
             text_id INTEGER NOT NULL REFERENCES attempt_texts (id),
             finished_at INTEGER NOT NULL, mode TEXT NOT NULL,
             earned_points INTEGER NOT NULL, total_points INTEGER NOT NULL,
             passed INTEGER, seconds_used INTEGER);
         CREATE INDEX attempts_by_exam ON attempts (exam_id, finished_at);
         CREATE TABLE attempt_answers (
             attempt_id INTEGER NOT NULL REFERENCES attempts (id) ON DELETE CASCADE,
             position INTEGER NOT NULL, question_id TEXT NOT NULL,
             picked TEXT NOT NULL, result TEXT NOT NULL,
             PRIMARY KEY (attempt_id, position));
         INSERT INTO attempt_texts VALUES (4, 7, 'old text');
         INSERT INTO attempts VALUES (9, 7, 4, 50, 'exam', 1, 2, 0, 65);
         INSERT INTO attempt_answers VALUES (9, 0, '1', 'b', 'incorrect');",
    ];

    #[test]
    fn every_older_version_is_upgraded_and_keeps_its_data() {
        use crate::practice::QuestionResult;
        use attempts::{AttemptAnswer, AttemptMode, NewAttempt};
        use progress::Progress;

        assert_eq!(
            OLD_SCHEMAS.len() + 1,
            usize::try_from(SCHEMA_VERSION).unwrap(),
            "add the schema of the version before this one"
        );
        for version in 1..=OLD_SCHEMAS.len() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("library.sqlite3");
            {
                let conn = Connection::open(&path).unwrap();
                for (step, sql) in OLD_SCHEMAS[..version].iter().enumerate() {
                    conn.execute_batch(sql).unwrap();
                    if step == 0 {
                        conn.execute(
                            "INSERT INTO exams (id, title, question_count, eff_text, added_at) \
                             VALUES (7, 'Minimal exam', 1, ?1, 12)",
                            params![VALID_MINIMAL],
                        )
                        .unwrap();
                    }
                }
                conn.execute_batch(&format!("PRAGMA user_version = {version};"))
                    .unwrap();
            }

            let mut lib = Library::open(&path).unwrap();
            assert_eq!(lib.user_version().unwrap(), SCHEMA_VERSION);
            let stored = lib.get(7).unwrap();
            assert_eq!(stored.summary.title, "Minimal exam");
            assert_eq!(stored.summary.added_at, 12);
            assert_eq!(stored.text, VALID_MINIMAL);
            let pictures = lib.pictures(7).unwrap();
            assert_eq!(pictures.len(), usize::from(version >= 2), "{version}");
            let reviews = lib.reviews(7).unwrap();
            assert_eq!(reviews.len(), usize::from(version >= 3), "{version}");
            if let Some(review) = reviews.get("1") {
                assert!(review.checked);
                assert_eq!(review.page, Some(("exam.pdf".to_string(), 3)));
            }

            lib.set_picture(7, "images/b.png", b"1").unwrap();
            let old = lib.attempts(7).unwrap();
            let old_attempts = old.len();
            assert_eq!(old_attempts, usize::from(version >= 4), "{version}");
            if let Some(old) = old.first() {
                let old = lib.attempt(old.id).unwrap().unwrap();
                assert_eq!(old.eff_text, "old text");
                assert_eq!(old.summary.seconds_used, Some(65));
                assert_eq!(old.answers[0].picked, ['b']);
            }
            assert_eq!(lib.progress(7).unwrap(), None);
            let progress = Progress {
                mode: AttemptMode::Practice,
                position: 0,
                used: None,
                answers: Vec::new(),
            };
            lib.save_progress(7, VALID_MINIMAL, &progress).unwrap();
            assert!(lib.progress(7).unwrap().is_some());
            let attempt = NewAttempt {
                mode: AttemptMode::Practice,
                earned_points: 1,
                total_points: 1,
                passed: None,
                seconds_used: None,
                answers: vec![AttemptAnswer {
                    question_id: "1".to_string(),
                    picked: vec!['a'],
                    result: QuestionResult::Correct,
                }],
            };
            lib.add_attempt(7, VALID_MINIMAL, &attempt).unwrap();
            drop(lib);
            let lib = Library::open(&path).unwrap();
            assert_eq!(lib.attempts(7).unwrap().len(), old_attempts + 1);
        }
    }

    #[test]
    fn insert_valid_exam_roundtrips() {
        let mut lib = memory();
        let id = lib.insert(VALID_MINIMAL).unwrap();
        let stored = lib.get(id).unwrap();
        assert_eq!(stored.summary.id, id);
        assert_eq!(stored.summary.title, "Minimal exam");
        assert_eq!(stored.summary.question_count, 1);
        assert_eq!(stored.summary.source, None);
        assert_eq!(stored.summary.time_limit_minutes, None);
        assert_eq!(stored.summary.pass_percent, None);
        assert!(!stored.summary.builtin);
        assert!(stored.summary.added_at > 0);
        assert_eq!(stored.exam, eff::parse_eff(VALID_MINIMAL).exam.unwrap());
    }

    #[test]
    fn insert_invalid_exam_is_rejected_with_messages() {
        let mut lib = memory();
        let before = count(&lib);
        let err = lib.insert(INVALID_STRUCTURE).unwrap_err();
        match &err {
            LibraryError::Invalid(messages) => {
                assert!(!messages.is_empty());
                assert!(messages.iter().all(|m| m.starts_with('E')), "{messages:?}");
            }
            other => panic!("expected Invalid, got {other:?}"),
        }
        assert!(err.to_string().contains("was not added"));
        assert_eq!(count(&lib), before);
    }

    #[test]
    fn insert_with_warnings_is_accepted() {
        let mut lib = memory();
        assert!(eff::parse_eff(VALID_WARNINGS).warnings().next().is_some());
        let id = lib.insert(VALID_WARNINGS).unwrap();
        assert_eq!(lib.get(id).unwrap().summary.title, "Warnings exam");
    }

    #[test]
    fn delete_user_exam_works() {
        let mut lib = memory();
        let id = lib.insert(VALID_MINIMAL).unwrap();
        assert_eq!(count(&lib), 2);
        lib.delete(id).unwrap();
        assert_eq!(count(&lib), 1);
        assert!(matches!(lib.get(id), Err(LibraryError::NotFound(x)) if x == id));
    }

    #[test]
    fn delete_builtin_is_refused() {
        let mut lib = memory();
        let id = lib.list().unwrap().exams[0].id;
        assert!(matches!(lib.delete(id), Err(LibraryError::BuiltinReadOnly)));
        assert_eq!(count(&lib), 1);
    }

    #[test]
    fn delete_missing_is_not_found() {
        let mut lib = memory();
        assert!(matches!(
            lib.delete(9999),
            Err(LibraryError::NotFound(9999))
        ));
    }

    #[test]
    fn get_missing_is_not_found() {
        let lib = memory();
        let err = lib.get(4242).unwrap_err();
        assert!(matches!(err, LibraryError::NotFound(4242)));
        assert!(err.to_string().contains("4242"));
    }

    #[test]
    fn corrupt_row_reports_corrupt() {
        let mut lib = memory();
        let id = lib.insert(VALID_MINIMAL).unwrap();
        lib.conn
            .execute(
                "UPDATE exams SET eff_text = 'not an exam' WHERE id = ?1",
                params![id],
            )
            .unwrap();
        assert!(matches!(
            lib.get(id),
            Err(LibraryError::Corrupt { id: Some(x), .. }) if x == id
        ));

        // Out-of-range numbers are reported too, by list() and get().
        lib.conn
            .execute(
                "UPDATE exams SET question_count = -1 WHERE id = ?1",
                params![id],
            )
            .unwrap();
        let list = lib.list().unwrap();
        assert_eq!(list.exams.len(), 1, "the built-in exam is still listed");
        assert_eq!(list.damaged.len(), 1);
        assert_eq!(list.damaged[0].id, id);
        assert!(!list.damaged[0].builtin);
        assert!(list.damaged[0].message.contains("question count"));
        assert!(matches!(lib.get(id), Err(LibraryError::Corrupt { .. })));
    }

    #[test]
    fn damaged_row_does_not_hide_others_and_can_be_deleted() {
        let mut lib = memory();
        let good = lib.insert(ALPHA_EXAM).unwrap();
        let bad_type = lib.insert(VALID_MINIMAL).unwrap();
        let bad_range = lib.insert(VALID_WARNINGS).unwrap();
        // A wrong column type and an out-of-range value.
        lib.conn
            .execute(
                "UPDATE exams SET title = x'00ff' WHERE id = ?1",
                params![bad_type],
            )
            .unwrap();
        lib.conn
            .execute(
                "UPDATE exams SET pass_percent = 300 WHERE id = ?1",
                params![bad_range],
            )
            .unwrap();

        let list = lib.list().unwrap();
        let ids: Vec<_> = list.exams.iter().map(|e| e.id).collect();
        assert_eq!(ids.len(), 2);
        assert!(list.exams[0].builtin);
        assert_eq!(ids[1], good);
        let damaged: Vec<_> = list.damaged.iter().map(|d| d.id).collect();
        assert_eq!(damaged, vec![bad_type, bad_range]);
        assert!(list.damaged.iter().all(|d| !d.builtin));
        assert!(list.damaged.iter().all(|d| !d.message.is_empty()));
        // A wrong column type gets a plain sentence, not the database error.
        assert_eq!(
            list.damaged[0].message,
            "some of its stored details are unreadable"
        );
        assert!(list.damaged[1].message.contains("pass mark"));

        lib.delete(bad_type).unwrap();
        lib.delete(bad_range).unwrap();
        let list = lib.list().unwrap();
        assert!(list.damaged.is_empty());
        assert_eq!(list.exams.len(), 2);
    }

    #[test]
    fn damaged_builtin_flag_is_not_deletable() {
        let mut lib = memory();
        let id = lib.insert(VALID_MINIMAL).unwrap();
        lib.conn
            .execute(
                "UPDATE exams SET builtin = 'yes', title = x'00' WHERE id = ?1",
                params![id],
            )
            .unwrap();
        let list = lib.list().unwrap();
        assert_eq!(list.damaged.len(), 1);
        assert!(list.damaged[0].builtin);
        assert!(matches!(lib.delete(id), Err(LibraryError::BuiltinReadOnly)));

        // The next start repairs it: a built-in row without a shipped key
        // is pruned, whatever its flag holds.
        lib.seed_builtins().unwrap();
        let list = lib.list().unwrap();
        assert!(list.damaged.is_empty(), "{:?}", list.damaged);
        assert_eq!(list.exams.len(), 1);
        assert!(list.exams[0].builtin);
        assert!(matches!(lib.get(id), Err(LibraryError::NotFound(_))));
    }

    #[test]
    fn out_of_range_pass_mark_is_damaged() {
        let mut lib = memory();
        for value in [0, 101, 255] {
            let id = lib.insert(VALID_MINIMAL).unwrap();
            lib.conn
                .execute(
                    "UPDATE exams SET pass_percent = ?1 WHERE id = ?2",
                    params![value, id],
                )
                .unwrap();
            let err = lib.get(id).unwrap_err();
            assert!(
                matches!(&err, LibraryError::Corrupt { id: Some(x), message }
                    if *x == id && message.contains("pass mark")),
                "{err:?}"
            );
        }
        let list = lib.list().unwrap();
        assert_eq!(list.damaged.len(), 3);
        assert!(list.damaged.iter().all(|d| d.message.contains("pass mark")));

        // The edges of the range are fine.
        for value in [1, 100] {
            let id = lib.insert(VALID_MINIMAL).unwrap();
            lib.conn
                .execute(
                    "UPDATE exams SET pass_percent = ?1 WHERE id = ?2",
                    params![value, id],
                )
                .unwrap();
            let stored = lib.get(id).unwrap();
            assert_eq!(stored.summary.pass_percent, Some(value));
        }
    }

    #[test]
    fn seed_removes_builtins_no_longer_shipped() {
        let mut lib = memory();
        let user = lib.insert(VALID_MINIMAL).unwrap();
        for (key, title) in [("old-retired-exam", "Old"), ("", "Keyless")] {
            lib.conn
                .execute(
                    "INSERT INTO exams (builtin_key, title, question_count, builtin, eff_text, \
                     added_at) VALUES (NULLIF(?1, ''), ?2, 1, 1, 'x', 0)",
                    params![key, title],
                )
                .unwrap();
        }
        assert_eq!(count(&lib), 4);

        lib.seed_builtins().unwrap();
        let list = lib.list().unwrap().exams;
        assert_eq!(list.len(), 2, "{list:?}");
        assert!(list[0].builtin);
        assert!(list[0].title.starts_with("ISTQB CTFL"));
        assert_eq!(list[1].id, user);
    }

    #[test]
    fn titles_sort_unicode_case_insensitively() {
        let mut lib = memory();
        let exam = |title: &str| {
            ALPHA_EXAM.replace(
                "title: AAA first alphabetically",
                &format!("title: {title}"),
            )
        };
        let zebra = lib.insert(&exam("zebra")).unwrap();
        let upper = lib.insert(&exam("\u{c4}rger")).unwrap(); // "Ärger"
        let lower = lib.insert(&exam("\u{e4}pfel")).unwrap(); // "äpfel"
        let twin = lib.insert(&exam("zebra")).unwrap();
        let ids: Vec<_> = lib.list().unwrap().exams.iter().map(|e| e.id).collect();
        // "zebra" < "äpfel" < "ärger" by code point after lowercasing; equal
        // titles fall back to the ID.
        assert_eq!(ids[1..], [zebra, twin, lower, upper]);
    }

    #[test]
    fn migrate_is_a_noop_when_current() {
        let mut lib = memory();
        lib.migrate().unwrap();
        assert_eq!(lib.user_version().unwrap(), SCHEMA_VERSION);
        assert_eq!(count(&lib), 1);
    }

    #[test]
    fn newer_schema_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite3");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch("PRAGMA user_version = 99;").unwrap();
        }

        let err = Library::open(&path).unwrap_err();
        assert!(matches!(err, LibraryError::NewerSchema(99)));
        assert!(err.to_string().contains("newer version"));

        // The database was not touched.
        let conn = Connection::open(&path).unwrap();
        let tables: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(tables, 0);
    }
}
