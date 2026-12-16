//! Line splitting and line classification (TEMPLATE_SPEC §3.1).

/// One source line with its original 1-based line number.
///
/// The parser core works on slices of these so that pasted-text extraction
/// (TEMPLATE_SPEC §2.1) can hand over only the kept lines while preserving
/// the line numbers the user sees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceLine {
    pub number: usize,
    pub text: String,
}

impl SourceLine {
    pub fn new(number: usize, text: impl Into<String>) -> Self {
        SourceLine {
            number,
            text: text.into(),
        }
    }

    /// Empty or whitespace only.
    pub fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
    }
}

/// Splits text into numbered lines. A leading byte-order mark is dropped,
/// LF and CRLF endings are accepted, and trailing spaces and tabs are
/// removed from directive lines.
pub fn split_lines(text: &str) -> Vec<SourceLine> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    text.lines()
        .enumerate()
        .map(|(i, raw)| {
            let raw = raw.strip_suffix('\r').unwrap_or(raw);
            let raw = if raw.starts_with('@') {
                raw.trim_end_matches([' ', '\t'])
            } else {
                raw
            };
            SourceLine::new(i + 1, raw)
        })
        .collect()
}

/// If `text` is a directive (`@` in column 1), returns its name and its
/// argument. The name ends at the first space or tab; the argument is the
/// rest with surrounding spaces and tabs removed (possibly empty).
pub fn classify_directive(text: &str) -> Option<(&str, &str)> {
    let rest = text.strip_prefix('@')?;
    let rest = rest.trim_end_matches([' ', '\t']);
    match rest.find([' ', '\t']) {
        Some(pos) => {
            let (name, arg) = rest.split_at(pos);
            Some((name, arg.trim_matches([' ', '\t'])))
        }
        None => Some((rest, "")),
    }
}

/// If `text` is a property line (`^[a-z][a-z0-9_]*:[ \t]` or
/// `^[a-z][a-z0-9_]*:$`), returns its key and trimmed value.
pub fn match_property(text: &str) -> Option<(&str, &str)> {
    let colon = text.find(':')?;
    let (key, rest) = text.split_at(colon);
    let mut chars = key.chars();
    let first = chars.next()?;
    if !first.is_ascii_lowercase() {
        return None;
    }
    if !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
        return None;
    }
    let after = rest.strip_prefix(':')?;
    if after.is_empty() || after.starts_with([' ', '\t']) {
        Some((key, after.trim()))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_handles_bom_crlf_and_directive_whitespace() {
        let lines = split_lines("\u{feff}@exam-forge 1  \r\ntitle: x  \r\n@question\tA1 \t\r\n");
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], SourceLine::new(1, "@exam-forge 1"));
        assert_eq!(lines[1], SourceLine::new(2, "title: x  "));
        assert_eq!(lines[2], SourceLine::new(3, "@question\tA1"));
    }

    #[test]
    fn split_keeps_blank_lines_and_numbers() {
        let lines = split_lines("a\n\n\nb");
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[3].number, 4);
        assert!(lines[1].is_blank());
    }

    #[test]
    fn directives() {
        assert_eq!(
            classify_directive("@question\tA1  "),
            Some(("question", "A1"))
        );
        assert_eq!(
            classify_directive("@question   A1"),
            Some(("question", "A1"))
        );
        assert_eq!(classify_directive("@stem"), Some(("stem", "")));
        assert_eq!(classify_directive("@stem  "), Some(("stem", "")));
        assert_eq!(classify_directive("@answer a, e"), Some(("answer", "a, e")));
        assert_eq!(classify_directive("@Question A1"), Some(("Question", "A1")));
        assert_eq!(classify_directive(" @stem"), None);
        assert_eq!(classify_directive("x@stem"), None);
        assert_eq!(classify_directive("@"), Some(("", "")));
    }

    #[test]
    fn properties() {
        assert_eq!(match_property("title: x"), Some(("title", "x")));
        assert_eq!(match_property("title:\tx  "), Some(("title", "x")));
        assert_eq!(match_property("k_level: K2"), Some(("k_level", "K2")));
        assert_eq!(match_property("key2:"), Some(("key2", "")));
        assert_eq!(match_property("key:   "), Some(("key", "")));
        assert_eq!(match_property("Title: x"), None);
        assert_eq!(match_property("TC1: test, done"), None);
        assert_eq!(match_property("title:x"), None);
        assert_eq!(match_property("1key: x"), None);
        assert_eq!(match_property("my-key: x"), None);
        assert_eq!(match_property(" title: x"), None);
        assert_eq!(match_property(": x"), None);
        assert_eq!(match_property("no colon"), None);
        assert_eq!(match_property("thus:"), Some(("thus", "")));
    }
}
