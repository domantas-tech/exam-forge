//! Importing an exam: checks a pasted AI reply or an exam file and keeps the
//! result until the user adds it to the library. Nothing is saved before
//! that.
//!
//! This module has no GUI dependencies and is unit-tested directly.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use eff::{Diagnostic, Exam, ParseOutcome};

/// A checked exam, or the reasons it cannot be added.
#[derive(Debug, Clone)]
pub struct Review {
    /// Name of the opened file, or `None` for pasted text.
    pub file_name: Option<String>,
    pub errors: Vec<Problem>,
    pub warnings: Vec<Problem>,
    /// Present if and only if there are no errors.
    pub ready: Option<ReadyExam>,
}

/// An exam without errors, ready to be added.
#[derive(Debug, Clone)]
pub struct ReadyExam {
    pub exam: Exam,
    /// The text to store in the library.
    pub eff_text: String,
}

/// One error or warning, ready to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// "E10 (line 27): …"
    pub message: String,
    /// The offending line, shortened if it is very long.
    pub excerpt: Option<String>,
}

/// Longest excerpt shown, in characters.
const MAX_EXCERPT_CHARS: usize = 160;

impl Problem {
    fn new(diagnostic: &Diagnostic, source: &str) -> Self {
        let line = diagnostic.excerpt.as_deref().or_else(|| {
            let index = diagnostic.line?.checked_sub(1)?;
            source.lines().nth(index)
        });
        let excerpt = line.map(str::trim).filter(|l| !l.is_empty()).map(|line| {
            if line.chars().count() > MAX_EXCERPT_CHARS {
                let start: String = line.chars().take(MAX_EXCERPT_CHARS).collect();
                format!("{start}…")
            } else {
                line.to_string()
            }
        });
        Problem {
            message: diagnostic.to_string(),
            excerpt,
        }
    }
}

impl Review {
    fn new(
        file_name: Option<String>,
        outcome: ParseOutcome,
        source: &str,
        eff_text: String,
    ) -> Self {
        let problems = |diagnostics: Vec<&Diagnostic>| -> Vec<Problem> {
            diagnostics
                .into_iter()
                .map(|d| Problem::new(d, source))
                .collect()
        };
        let errors = problems(outcome.errors().collect());
        let warnings = problems(outcome.warnings().collect());
        let ready = outcome.exam.map(|exam| ReadyExam { exam, eff_text });
        Review {
            file_name,
            errors,
            warnings,
            ready,
        }
    }
}

/// Checks an AI reply pasted by the user (TEMPLATE_SPEC §2.1).
pub fn check_pasted(text: &str) -> Review {
    let pasted = eff::parse_pasted(text);
    Review::new(None, pasted.outcome, text, pasted.eff_text)
}

/// Reads and checks a single exam file. `Err` is a user-facing message for a
/// file that could not be read or is of a kind that is not supported.
pub fn check_file(path: &Path) -> Result<Review, String> {
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let cannot_read = |err: std::io::Error| format!("Could not read \"{name}\": {err}");
    // Read at most one byte past the limit; the parser then reports the file
    // as too large (E17).
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(eff::MAX_FILE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(cannot_read)?;

    let kind = if bytes.starts_with(b"PK\x03\x04") {
        Some("Zip packages")
    } else if bytes.starts_with(b"%PDF") {
        Some("PDF files")
    } else {
        None
    };
    if let Some(kind) = kind {
        return Err(format!(
            "{kind} cannot be opened yet. Open the exam's .md file, or paste its text below."
        ));
    }

    let outcome = eff::parse_md_bytes(&bytes);
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Ok(Review::new(Some(name), outcome, &text, text.clone()))
}

/// What the import screen holds between frames.
#[derive(Debug, Default)]
pub struct ImportState {
    /// The text box.
    pub text: String,
    review: Option<Review>,
    /// A file that could not be read, or a failure to save.
    message: Option<String>,
}

impl ImportState {
    pub fn review(&self) -> Option<&Review> {
        self.review.as_ref()
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    pub fn set_message(&mut self, message: String) {
        self.message = Some(message);
    }

    /// Checks the text box.
    pub fn check_text(&mut self) {
        self.message = None;
        self.review = Some(check_pasted(&self.text));
    }

    /// Checks a file. The text box is left alone.
    pub fn open_file(&mut self, path: &Path) {
        self.review = None;
        self.message = None;
        match check_file(path) {
            Ok(review) => self.review = Some(review),
            Err(message) => self.message = Some(message),
        }
    }

    /// The text changed, so an earlier result no longer describes it.
    pub fn text_changed(&mut self) {
        self.review = None;
        self.message = None;
    }

    /// Starts over with an empty screen.
    pub fn clear(&mut self) {
        *self = ImportState::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &str = include_str!("../../../tests/fixtures/valid-minimal.md");
    const CUT_OFF: &str = include_str!("../../../tests/fixtures/valid-pasted-cut-off.md");
    const INVALID: &str = include_str!("../../../tests/fixtures/invalid-options-answer.md");

    fn write(name: &str, bytes: &[u8]) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        (dir, path)
    }

    #[test]
    fn pasted_reply_is_ready_with_a_warning() {
        let review = check_pasted(CUT_OFF);
        assert!(review.errors.is_empty());
        assert_eq!(review.warnings.len(), 1);
        assert_eq!(review.warnings[0].excerpt.as_deref(), Some("@question A2"));
        let ready = review.ready.unwrap();
        assert_eq!(ready.exam.question_count, 3);
        assert!(ready.eff_text.starts_with("@exam-forge 1\n"));
    }

    #[test]
    fn errors_block_adding_and_name_their_line() {
        let review = check_pasted(INVALID);
        assert!(review.ready.is_none());
        assert!(!review.errors.is_empty());
        assert!(review.errors.iter().any(|e| e.message.contains("(line ")));
        assert!(review.errors.iter().any(|e| e.excerpt.is_some()));
    }

    #[test]
    fn missing_excerpt_is_looked_up_and_long_ones_are_shortened() {
        let long = "é".repeat(MAX_EXCERPT_CHARS + 1);
        let source = format!("one\n  two  \n\n{long}");
        let at = |line| {
            Problem::new(&Diagnostic::new(eff::Code::E19, Some(line), "Bad"), &source).excerpt
        };
        assert_eq!(at(2).as_deref(), Some("two"));
        assert_eq!(at(3), None);
        assert_eq!(at(4).unwrap().chars().count(), MAX_EXCERPT_CHARS + 1);
        assert_eq!(at(99), None);
        assert_eq!(at(0), None);
    }

    #[test]
    fn md_file_is_checked() {
        let (_dir, path) = write("my.exam.md", VALID.as_bytes());
        let review = check_file(&path).unwrap();
        assert_eq!(review.file_name.as_deref(), Some("my.exam.md"));
        assert_eq!(review.ready.unwrap().eff_text, VALID);
    }

    #[test]
    fn unsupported_and_unreadable_files_are_explained() {
        let (_dir, path) = write("exam.zip", b"PK\x03\x04rest");
        assert!(check_file(&path).unwrap_err().contains("Zip packages"));
        let (_dir, path) = write("exam.pdf", b"%PDF-1.7");
        assert!(check_file(&path).unwrap_err().contains("PDF files"));
        let (dir, _path) = write("x", b"");
        let missing = check_file(&dir.path().join("gone.md")).unwrap_err();
        assert!(missing.contains("gone.md"), "{missing}");
        // Text in another encoding is an E17 error, not a crash.
        let (_dir, path) = write("latin1.md", b"@exam-forge 1\ntitle: caf\xE9\n");
        let review = check_file(&path).unwrap();
        assert!(review.errors[0].message.starts_with("E17"));
        assert!(review.ready.is_none());
    }

    #[test]
    fn editing_the_text_drops_the_old_result() {
        let mut state = ImportState {
            text: VALID.to_string(),
            ..ImportState::default()
        };
        state.check_text();
        assert!(state.review().unwrap().ready.is_some());
        state.text_changed();
        assert!(state.review().is_none());
        state.open_file(Path::new("/does/not/exist.md"));
        assert!(state.message().is_some());
        assert_eq!(state.text, VALID);
        state.clear();
        assert!(state.text.is_empty() && state.message().is_none());
    }
}
