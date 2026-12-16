//! Loading a single `.md` file (TEMPLATE_SPEC §2, E17 and W03).

use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::ParseOutcome;
use crate::diagnostic::{Code, Diagnostic, sort_diagnostics};
use crate::lines::split_lines;
use crate::parser;

/// Largest accepted file: 20 MB.
pub const MAX_FILE_BYTES: u64 = 20 * 1024 * 1024;

const BOM: &[u8] = &[0xEF, 0xBB, 0xBF];

/// Parses the raw bytes of a single `.md` file: checks size, emptiness and
/// UTF-8 (E17), parses the text, and adds one W03 if the exam contains image
/// references (a single file cannot carry images).
pub fn parse_md_bytes(bytes: &[u8]) -> ParseOutcome {
    if u64::try_from(bytes.len()).map_or(true, |len| len > MAX_FILE_BYTES) {
        return e17(format!(
            "The file is larger than {} MB",
            MAX_FILE_BYTES / (1024 * 1024)
        ));
    }
    let (body, offset) = match bytes.strip_prefix(BOM) {
        Some(rest) => (rest, BOM.len()),
        None => (bytes, 0),
    };
    let text = match std::str::from_utf8(body) {
        Ok(text) => text,
        Err(err) => {
            return e17(format!(
                "The file is not valid UTF-8 text (invalid byte at offset {}); save it as UTF-8",
                err.valid_up_to() + offset
            ));
        }
    };
    if text.trim().is_empty() {
        return e17("The file is empty".to_string());
    }

    let result = parser::parse(&split_lines(text));
    let mut outcome = result.outcome;
    if let Some(first) = result.image_lines.iter().min() {
        outcome.diagnostics.push(Diagnostic::new(
            Code::W03,
            Some(*first),
            "This exam references images, but a single .md file cannot contain them; the \
             text descriptions are shown instead. Load a .zip package or add the pictures \
             in the app",
        ));
        sort_diagnostics(&mut outcome.diagnostics);
    }
    outcome
}

/// Reads and parses a single `.md` file from disk. I/O failures are returned
/// as [`LoadError`]; problems with the content are diagnostics in the
/// outcome.
pub fn load_md_file(path: &Path) -> Result<ParseOutcome, LoadError> {
    let wrap = |source| LoadError {
        path: path.to_path_buf(),
        source,
    };
    let file = File::open(path).map_err(wrap)?;
    let size = file.metadata().map_err(wrap)?.len();
    if size > MAX_FILE_BYTES {
        return Ok(e17(format!(
            "The file is larger than {} MB",
            MAX_FILE_BYTES / (1024 * 1024)
        )));
    }
    // Read at most one byte past the limit in case the file grew meanwhile;
    // `parse_md_bytes` then reports it as too large.
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(wrap)?;
    Ok(parse_md_bytes(&bytes))
}

fn e17(message: String) -> ParseOutcome {
    ParseOutcome {
        exam: None,
        diagnostics: vec![Diagnostic::file(Code::E17, message)],
    }
}

/// The file could not be read at all.
#[derive(Debug)]
pub struct LoadError {
    pub path: PathBuf,
    pub source: std::io::Error,
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Could not read \"{}\": {}",
            self.path.display(),
            self.source
        )
    }
}

impl std::error::Error for LoadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(out: &ParseOutcome) -> Vec<(Code, Option<usize>)> {
        out.diagnostics.iter().map(|d| (d.code, d.line)).collect()
    }

    const VALID: &str = "@exam-forge 1\ntitle: T\nquestion_count: 1\n@question 1\n@stem\nQ\n\
                         @options\na) A\nb) B\n@answer a\n@end-exam\n";

    #[test]
    fn empty_is_e17() {
        assert_eq!(codes(&parse_md_bytes(b"")), vec![(Code::E17, None)]);
        assert_eq!(
            codes(&parse_md_bytes(b" \n\t\r\n")),
            vec![(Code::E17, None)]
        );
        assert_eq!(
            codes(&parse_md_bytes(b"\xEF\xBB\xBF\n")),
            vec![(Code::E17, None)]
        );
    }

    #[test]
    fn invalid_utf8_is_e17_with_offset() {
        let out = parse_md_bytes(b"\xEF\xBB\xBF@exam\xFF");
        assert_eq!(codes(&out), vec![(Code::E17, None)]);
        assert!(
            out.diagnostics[0].message.contains("offset 8"),
            "{}",
            out.diagnostics[0]
        );
    }

    #[test]
    fn too_large_is_e17() {
        let size = usize::try_from(MAX_FILE_BYTES).unwrap() + 1;
        let mut bytes = VALID.as_bytes().to_vec();
        bytes.resize(size, b' ');
        assert_eq!(codes(&parse_md_bytes(&bytes)), vec![(Code::E17, None)]);
        // Exactly at the limit is accepted.
        bytes.truncate(size - 1);
        assert!(parse_md_bytes(&bytes).is_ok());
    }

    #[test]
    fn valid_without_images_has_no_w03() {
        let out = parse_md_bytes(VALID.as_bytes());
        assert!(out.diagnostics.is_empty());
        assert!(out.exam.is_some());
    }

    #[test]
    fn one_w03_for_two_images() {
        let text = "@exam-forge 1\ntitle: T\nquestion_count: 1\n@question 1\n@stem\n\
                    ![one](images/a.png)\n@options\na) A\nb) B\n@answer a\n@explanation\n\
                    ![two](images/b.png)\n@end-exam\n";
        let out = parse_md_bytes(text.as_bytes());
        assert_eq!(codes(&out), vec![(Code::W03, Some(6))]);
        assert!(out.is_ok());
    }

    #[test]
    fn load_from_disk_and_missing_file() {
        let dir = std::env::temp_dir().join(format!("eff-load-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("x.exam.md");
        std::fs::write(&path, VALID).unwrap();
        let out = load_md_file(&path).unwrap();
        assert!(out.is_ok());
        std::fs::remove_file(&path).unwrap();
        let err = load_md_file(&path).unwrap_err();
        assert!(err.to_string().contains("x.exam.md"));
        let _ = std::fs::remove_dir(&dir);
    }
}
