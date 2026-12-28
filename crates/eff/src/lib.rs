//! Parser for the Exam Forge Format (EFF) v1, as defined in
//! `docs/TEMPLATE_SPEC.md`.
//!
//! This crate is pure: no GUI, no PDF handling and no network access. It
//! turns one EFF text into a typed [`Exam`] and reports every error and
//! warning it finds, each with its line number.

mod content;
mod diagnostic;
mod explanation;
mod inline;
mod lines;
mod load;
mod model;
mod parser;
mod paste;

pub use diagnostic::{Code, Diagnostic, Severity};
pub use lines::SourceLine;
pub use load::{LoadError, MAX_FILE_BYTES, load_md_file, parse_md_bytes};
pub use model::{
    Align, AnswerOption, Block, BulletItem, Content, Exam, Explanation, ExplanationPart, ImageRef,
    Question, Section, Span, Table,
};
pub use paste::{PasteOutcome, parse_pasted};

/// The result of parsing: the exam if there were no errors, and every
/// diagnostic sorted by line (file-level ones last).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseOutcome {
    /// `Some` if and only if there are no errors.
    pub exam: Option<Exam>,
    pub diagnostics: Vec<Diagnostic>,
}

impl ParseOutcome {
    pub fn errors(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics.iter().filter(|d| d.is_error())
    }

    pub fn warnings(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics.iter().filter(|d| !d.is_error())
    }

    /// True when there are no errors (warnings are allowed).
    pub fn is_ok(&self) -> bool {
        self.errors().next().is_none()
    }
}

/// Parses EFF text. A leading byte-order mark and CRLF line endings are
/// accepted. Does not add W03; use [`parse_md_bytes`] or [`load_md_file`]
/// for files.
pub fn parse_eff(text: &str) -> ParseOutcome {
    parse_lines(&lines::split_lines(text))
}

/// Parses already-split lines, keeping their original line numbers. This is
/// the entry point for pasted-text extraction (TEMPLATE_SPEC §2.1).
pub(crate) fn parse_lines(lines: &[SourceLine]) -> ParseOutcome {
    parser::parse(lines).outcome
}
