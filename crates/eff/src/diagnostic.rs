//! Error and warning codes from `docs/TEMPLATE_SPEC.md` §5.

use std::fmt;

use crate::lines::SourceLine;

/// A validation code from TEMPLATE_SPEC §5. `E13` is reserved and has no
/// variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Code {
    E01,
    E02,
    E03,
    E04,
    E05,
    E06,
    E07,
    E08,
    E09,
    E10,
    E11,
    E12,
    E14,
    E15,
    E16,
    E17,
    E18,
    E19,
    W01,
    W02,
    W03,
    W04,
    W05,
    W06,
    W07,
    W08,
}

impl Code {
    /// The code as written in the spec, for example `"E10"`.
    pub fn as_str(self) -> &'static str {
        match self {
            Code::E01 => "E01",
            Code::E02 => "E02",
            Code::E03 => "E03",
            Code::E04 => "E04",
            Code::E05 => "E05",
            Code::E06 => "E06",
            Code::E07 => "E07",
            Code::E08 => "E08",
            Code::E09 => "E09",
            Code::E10 => "E10",
            Code::E11 => "E11",
            Code::E12 => "E12",
            Code::E14 => "E14",
            Code::E15 => "E15",
            Code::E16 => "E16",
            Code::E17 => "E17",
            Code::E18 => "E18",
            Code::E19 => "E19",
            Code::W01 => "W01",
            Code::W02 => "W02",
            Code::W03 => "W03",
            Code::W04 => "W04",
            Code::W05 => "W05",
            Code::W06 => "W06",
            Code::W07 => "W07",
            Code::W08 => "W08",
        }
    }

    /// Errors stop loading; warnings do not.
    pub fn severity(self) -> Severity {
        match self {
            Code::W01
            | Code::W02
            | Code::W03
            | Code::W04
            | Code::W05
            | Code::W06
            | Code::W07
            | Code::W08 => Severity::Warning,
            _ => Severity::Error,
        }
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

/// One error or warning found while loading an exam.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: Code,
    /// 1-based source line; `None` for file-level problems (for example E03,
    /// E17).
    pub line: Option<usize>,
    /// User-facing explanation.
    pub message: String,
    /// The offending line's text, when there is one.
    pub excerpt: Option<String>,
}

impl Diagnostic {
    /// A diagnostic with an optional line number and no excerpt.
    pub fn new(code: Code, line: Option<usize>, message: impl Into<String>) -> Self {
        Diagnostic {
            code,
            line,
            message: message.into(),
            excerpt: None,
        }
    }

    /// A diagnostic about a whole file (no line number).
    pub fn file(code: Code, message: impl Into<String>) -> Self {
        Diagnostic::new(code, None, message)
    }

    /// A diagnostic about one source line; the line text becomes the
    /// excerpt.
    pub(crate) fn at(code: Code, line: &SourceLine, message: impl Into<String>) -> Self {
        Diagnostic {
            code,
            line: Some(line.number),
            message: message.into(),
            excerpt: Some(line.text.clone()),
        }
    }

    pub fn severity(&self) -> Severity {
        self.code.severity()
    }

    pub fn is_error(&self) -> bool {
        self.severity() == Severity::Error
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "{} (line {}): {}", self.code, line, self.message),
            None => write!(f, "{}: {}", self.code, self.message),
        }
    }
}

/// Sorts by line (file-level diagnostics last), then by code. The sort is
/// stable, so diagnostics with the same key keep their discovery order.
pub(crate) fn sort_diagnostics(diags: &mut [Diagnostic]) {
    diags.sort_by_key(|d| (d.line.is_none(), d.line, d.code));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_with_and_without_line() {
        let d = Diagnostic::new(Code::E10, Some(27), "Bad option");
        assert_eq!(d.to_string(), "E10 (line 27): Bad option");
        let d = Diagnostic::file(Code::E03, "Truncated");
        assert_eq!(d.to_string(), "E03: Truncated");
    }

    #[test]
    fn severity() {
        assert_eq!(Code::E19.severity(), Severity::Error);
        assert_eq!(Code::W01.severity(), Severity::Warning);
        assert_eq!(Code::W08.as_str(), "W08");
    }

    #[test]
    fn sort_puts_file_level_last() {
        let mut v = vec![
            Diagnostic::file(Code::E03, "x"),
            Diagnostic::new(Code::W01, Some(3), "x"),
            Diagnostic::new(Code::E19, Some(3), "x"),
            Diagnostic::new(Code::E04, Some(1), "x"),
        ];
        sort_diagnostics(&mut v);
        let got: Vec<_> = v.iter().map(|d| (d.code, d.line)).collect();
        assert_eq!(
            got,
            vec![
                (Code::E04, Some(1)),
                (Code::E19, Some(3)),
                (Code::W01, Some(3)),
                (Code::E03, None)
            ]
        );
    }
}
