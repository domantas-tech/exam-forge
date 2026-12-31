//! Importing an exam: checks a pasted AI reply or an exam file and keeps the
//! result until the user adds it to the library. Nothing is saved before
//! that.
//!
//! This module has no GUI dependencies and is unit-tested directly.

use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;

use eff::{Code, Diagnostic, Exam, ParseOutcome};
use zip::ZipArchive;

use crate::pdf::PdfDocument;
use crate::pdf_text;
use crate::pictures::{self, MAX_PICTURE_BYTES};

/// Largest zip package that is opened: room for many pictures.
const MAX_ZIP_BYTES: u64 = 500 * 1024 * 1024;

/// A checked exam, or the reasons it cannot be added.
#[derive(Debug, Clone)]
pub struct Review {
    /// Name of the opened file, or `None` for pasted text.
    pub file_name: Option<String>,
    /// The text was read from a PDF, which can lose parts of it.
    pub from_pdf: bool,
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
    /// Pictures from a zip package: path in the exam and file contents.
    pub pictures: Vec<(String, Vec<u8>)>,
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
        let ready = outcome.exam.map(|exam| ReadyExam {
            exam,
            eff_text,
            pictures: Vec::new(),
        });
        Review {
            file_name,
            from_pdf: false,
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
    let mut file = File::open(path).map_err(cannot_read)?;
    let mut start = Vec::new();
    file.by_ref()
        .take(4)
        .read_to_end(&mut start)
        .map_err(cannot_read)?;
    let is_zip = start.starts_with(b"PK");
    // Read at most one byte past the limit, to notice larger files.
    let limit = if is_zip {
        MAX_ZIP_BYTES
    } else {
        eff::MAX_FILE_BYTES
    };
    let mut bytes = start;
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(cannot_read)?;
    let too_large = u64::try_from(bytes.len()).map_or(true, |len| len > limit);

    if is_zip || bytes.starts_with(b"%PDF") {
        if too_large {
            return Err(format!(
                "\"{name}\" is larger than {} MB, too large for an exam.",
                limit / (1024 * 1024)
            ));
        }
        return if is_zip {
            check_zip(name, bytes)
        } else {
            check_pdf(name, bytes)
        };
    }

    // The parser reports a file that is too large (E17).
    let outcome = eff::parse_md_bytes(&bytes);
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Ok(Review::new(Some(name), outcome, &text, text.clone()))
}

/// Checks a zip package: one `.md` file at its root plus pictures
/// (TEMPLATE_SPEC §2).
fn check_zip(name: String, bytes: Vec<u8>) -> Result<Review, String> {
    let damaged = |_| format!("\"{name}\" could not be opened. It may be damaged.");
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(damaged)?;

    // Entry number and path of every file; some tools write backslashes.
    let mut files = Vec::new();
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index).map_err(damaged)?;
        if entry.is_file()
            && let Ok(path) = entry.name()
        {
            files.push((index, path.replace('\\', "/")));
        }
    }
    let texts: Vec<&(usize, String)> = files
        .iter()
        .filter(|(_, path)| {
            // macOS adds hidden "._" files.
            !path.contains('/') && !path.starts_with('.') && has_md_ending(path)
        })
        .collect();
    let &[(index, _)] = texts.as_slice() else {
        let found = if texts.is_empty() {
            let nested = files
                .iter()
                .any(|(_, path)| has_md_ending(path) && !path.starts_with("__MACOSX/"));
            if nested {
                "The exam's .md file is inside a folder of this zip. Zip the .md file and the \
                 images folder themselves, not the folder around them"
                    .to_string()
            } else {
                "This zip contains no .md file, so it is not an exam package".to_string()
            }
        } else {
            format!(
                "This zip contains {} .md files; an exam package has exactly one",
                texts.len()
            )
        };
        let outcome = ParseOutcome {
            exam: None,
            diagnostics: vec![Diagnostic::file(Code::E18, found)],
        };
        return Ok(Review::new(Some(name), outcome, "", String::new()));
    };

    let text = read_entry(&mut archive, *index, eff::MAX_FILE_BYTES).ok_or_else(|| {
        format!("The exam inside \"{name}\" could not be read. The zip may be damaged or protected with a password.")
    })?;
    let mut outcome = eff::parse_md_bytes(&text);
    // "A single file has no pictures" does not apply to a package.
    outcome.diagnostics.retain(|d| d.code != Code::W03);

    let mut pictures: Vec<(String, Vec<u8>)> = Vec::new();
    let refs = outcome.exam.as_ref().map(Exam::image_refs);
    let mut seen = Vec::new();
    for image in refs.unwrap_or_default() {
        if seen.contains(&image.path) {
            continue;
        }
        seen.push(image.path.clone());
        let entry = files.iter().find(|(_, p)| *p == image.path).or_else(|| {
            files
                .iter()
                .find(|(_, p)| p.eq_ignore_ascii_case(&image.path))
        });
        let problem = match entry {
            None => "is not in the zip",
            Some((index, _)) => match read_picture(&mut archive, *index) {
                Ok(data) => {
                    pictures.push((image.path, data));
                    continue;
                }
                Err(problem) => problem,
            },
        };
        outcome.diagnostics.push(Diagnostic::new(
            Code::W02,
            Some(image.line),
            format!(
                "The picture \"{}\" {problem}; its text description is shown instead",
                image.path
            ),
        ));
    }
    let text = String::from_utf8_lossy(&text).into_owned();
    let mut review = Review::new(Some(name), outcome, &text, text.clone());
    if let Some(ready) = &mut review.ready {
        ready.pictures = pictures;
    }
    Ok(review)
}

fn has_md_ending(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".md")
}

/// Unpacks one file, at most one byte past `limit`. `None` when it is
/// damaged or encrypted.
fn read_entry(
    archive: &mut ZipArchive<Cursor<Vec<u8>>>,
    index: usize,
    limit: u64,
) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let entry = archive.by_index(index).ok()?;
    entry.take(limit + 1).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// Unpacks a picture. `Err` says what is wrong with it.
fn read_picture(
    archive: &mut ZipArchive<Cursor<Vec<u8>>>,
    index: usize,
) -> Result<Vec<u8>, &'static str> {
    const DAMAGED: &str = "is damaged or not a PNG or JPEG picture";
    let data = read_entry(archive, index, MAX_PICTURE_BYTES as u64).ok_or(DAMAGED)?;
    if data.len() > MAX_PICTURE_BYTES {
        return Err("is larger than 5 MB");
    }
    if !pictures::is_readable(&data) {
        return Err(DAMAGED);
    }
    Ok(data)
}

/// Checks an exam whose text was saved or printed as a PDF.
fn check_pdf(name: String, bytes: Vec<u8>) -> Result<Review, String> {
    let document = PdfDocument::from_bytes(bytes, name.clone())?;
    let text = pdf_text::rebuild(&document.letters()?);
    if text.trim().is_empty() {
        return Err(format!(
            "\"{name}\" contains no text, only pictures of it. Convert it with an AI chat \
             first, then paste its reply here."
        ));
    }
    if !text.lines().any(|l| l.trim().starts_with("@exam-forge")) {
        return Err(format!(
            "\"{name}\" is an ordinary PDF, not an exam made for this app. Convert it with an \
             AI chat first, then paste its reply here. You will need this PDF again to add \
             pictures and to compare the questions."
        ));
    }
    // The same rules as for pasted text also drop what the page has around
    // the exam, such as code fences or a date at the top.
    let mut pasted = eff::parse_pasted(&text);
    let first_image = pasted
        .outcome
        .exam
        .as_ref()
        .and_then(|exam| exam.image_refs().iter().map(|i| i.line).min());
    if let Some(line) = first_image {
        pasted.outcome.diagnostics.push(Diagnostic::new(
            Code::W03,
            Some(line),
            "Pictures are not read from a PDF; their text descriptions are shown instead. You \
             can add the pictures after adding the exam",
        ));
    }
    let mut review = Review::new(Some(name), pasted.outcome, &text, pasted.eff_text);
    review.from_pdf = true;
    Ok(review)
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
        assert!(check_file(&path).unwrap_err().contains("damaged"));
        let (_dir, path) = write("exam.pdf", b"%PDF-1.7");
        assert!(check_file(&path).unwrap_err().contains("exam.pdf"));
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

    const WITH_PICTURES: &str = "@exam-forge 1\ntitle: T\nquestion_count: 1\n@question 1\n\
        @stem\n![one](images/a.png)\n![two](images/b.png)\n![three](images/c.jpg)\n\
        @options\na) A\nb) B\n@answer a\n@end-exam\n";

    fn zip_file(entries: &[(&str, &[u8])]) -> (tempfile::TempDir, std::path::PathBuf) {
        use std::io::Write;
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in entries {
            let options = zip::write::SimpleFileOptions::default();
            writer.start_file(*name, options).unwrap();
            writer.write_all(data).unwrap();
        }
        let bytes = writer.finish().unwrap().into_inner();
        write("exam.zip", &bytes)
    }

    fn png() -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        image::RgbImage::new(20, 20)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }

    #[test]
    fn zip_package_brings_its_pictures() {
        let png = png();
        let (_dir, path) = zip_file(&[
            ("my.exam.md", WITH_PICTURES.as_bytes()),
            ("__MACOSX/._my.exam.md", b"x"),
            ("._my.exam.md", b"x"),
            ("images\\A.PNG", &png),
            ("images/b.png", b"not a picture"),
            ("images/unused.png", &png),
        ]);
        let review = check_file(&path).unwrap();
        assert!(review.errors.is_empty(), "{:?}", review.errors);
        let ready = review.ready.unwrap();
        assert_eq!(ready.eff_text, WITH_PICTURES);
        assert_eq!(ready.pictures, [("images/a.png".to_string(), png)]);
        let warnings: Vec<&str> = review.warnings.iter().map(|w| w.message.as_str()).collect();
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(warnings[0].starts_with("W02 (line 7)") && warnings[0].contains("damaged"));
        assert!(warnings[1].starts_with("W02 (line 8)") && warnings[1].contains("not in the zip"));
    }

    #[test]
    fn oversized_pictures_are_left_out() {
        let mut big = png();
        big.resize(MAX_PICTURE_BYTES + 1, 0);
        let (_dir, path) = zip_file(&[("e.md", WITH_PICTURES.as_bytes()), ("images/a.png", &big)]);
        let review = check_file(&path).unwrap();
        assert!(review.ready.unwrap().pictures.is_empty());
        assert!(review.warnings[0].message.contains("5 MB"));
    }

    #[test]
    fn zip_needs_exactly_one_exam_at_its_root() {
        let valid = VALID.as_bytes();
        for (entries, expected) in [
            (vec![], "no .md file"),
            (vec![("a.txt", valid)], "no .md file"),
            (vec![("exam/a.md", valid)], "inside a folder"),
            (vec![("a.md", valid), ("b.MD", valid)], "2 .md files"),
        ] {
            let (_dir, path) = zip_file(&entries);
            let review = check_file(&path).unwrap();
            assert!(review.ready.is_none());
            let message = &review.errors[0].message;
            assert!(message.starts_with("E18"), "{message}");
            assert!(message.contains(expected), "{message}");
        }
        // Mistakes in the exam itself are reported as usual.
        let (_dir, path) = zip_file(&[("a.md", INVALID.as_bytes())]);
        let review = check_file(&path).unwrap();
        assert!(review.ready.is_none() && review.errors[0].excerpt.is_some());
    }

    #[test]
    fn pdf_text_is_checked_like_pasted_text() {
        let pdf = crate::pdf::text_pdf(&[WITH_PICTURES]);
        let (_dir, path) = write("exam.pdf", &pdf);
        let review = check_file(&path).unwrap();
        assert!(review.from_pdf && review.errors.is_empty(), "{review:?}");
        assert_eq!(review.warnings.len(), 1);
        assert!(review.warnings[0].message.starts_with("W03"));
        let ready = review.ready.unwrap();
        assert_eq!(ready.exam, eff::parse_eff(WITH_PICTURES).exam.unwrap());
        assert!(ready.pictures.is_empty());
    }

    #[test]
    fn the_source_pdf_is_recognized() {
        let pdf = crate::pdf::text_pdf(&["Sample Exam A\nQuestion 1"]);
        let (_dir, path) = write("source.pdf", &pdf);
        assert!(check_file(&path).unwrap_err().contains("ordinary PDF"));
        let (_dir, path) = write("scan.pdf", &crate::pdf::test_pdf(1));
        assert!(check_file(&path).unwrap_err().contains("no text"));
    }
}
