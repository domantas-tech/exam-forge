//! `@explanation` parsing with per-option notes (TEMPLATE_SPEC §3.8).

use crate::content::{parse_content, trim_end, unescape_at, warn_inline_image};
use crate::diagnostic::{Code, Diagnostic};
use crate::inline::parse_inline;
use crate::lines::SourceLine;
use crate::model::{Explanation, ExplanationPart, Span};

/// Parses explanation lines.
///
/// `option_letters` are the question's option letters. `None` means the
/// question has no `@options` block (already an error); then no line starts
/// a note and W05 is not reported.
pub fn parse_explanation(
    lines: &[SourceLine],
    option_letters: Option<&[char]>,
    diags: &mut Vec<Diagnostic>,
) -> Explanation {
    let mut parts = Vec::new();
    let mut pending: Vec<SourceLine> = Vec::new();
    let mut note: Option<(char, Vec<Vec<Span>>)> = None;

    for line in lines {
        let text = trim_end(&line.text);
        if let Some((letter, rest)) = note_start(text) {
            close_note(&mut note, &mut parts);
            match option_letters {
                Some(letters) if letters.contains(&letter) => {
                    flush_content(&mut pending, &mut parts, diags);
                    warn_inline_image(line, rest, diags);
                    note = Some((letter, vec![parse_inline(rest.trim())]));
                }
                Some(_) => {
                    diags.push(Diagnostic::at(
                        Code::W05,
                        line,
                        format!(
                            "Explanation line starts with `{letter}) ` but the question has no \
                             option {letter}; it is shown as ordinary text"
                        ),
                    ));
                    pending.push(line.clone());
                }
                None => pending.push(line.clone()),
            }
            continue;
        }
        if let Some((_, note_lines)) = &mut note {
            if text.trim().is_empty() {
                close_note(&mut note, &mut parts);
                pending.push(line.clone());
            } else {
                warn_inline_image(line, text, diags);
                note_lines.push(parse_inline(unescape_at(text)));
            }
            continue;
        }
        pending.push(line.clone());
    }
    close_note(&mut note, &mut parts);
    flush_content(&mut pending, &mut parts, diags);
    Explanation { parts }
}

/// `x) ` at the start of a line, with `x` in `a`–`j`. Returns the letter and
/// the rest of the line.
fn note_start(text: &str) -> Option<(char, &str)> {
    let mut chars = text.chars();
    let letter = chars.next()?;
    if !('a'..='j').contains(&letter) {
        return None;
    }
    let rest = chars.as_str().strip_prefix(") ")?;
    Some((letter, rest))
}

fn close_note(note: &mut Option<(char, Vec<Vec<Span>>)>, parts: &mut Vec<ExplanationPart>) {
    if let Some((letter, lines)) = note.take() {
        parts.push(ExplanationPart::OptionNote { letter, lines });
    }
}

fn flush_content(
    pending: &mut Vec<SourceLine>,
    parts: &mut Vec<ExplanationPart>,
    diags: &mut Vec<Diagnostic>,
) {
    if pending.is_empty() {
        return;
    }
    let content = parse_content(pending, diags);
    parts.extend(content.blocks.into_iter().map(ExplanationPart::Content));
    pending.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Block;

    fn src(text: &str) -> Vec<SourceLine> {
        text.lines()
            .enumerate()
            .map(|(i, l)| SourceLine::new(i + 1, l))
            .collect()
    }

    fn text_of(spans: &[Span]) -> String {
        spans.iter().map(|s| s.text.as_str()).collect()
    }

    const ABCD: &[char] = &['a', 'b', 'c', 'd'];

    #[test]
    fn free_reasoning_then_notes() {
        let mut d = Vec::new();
        let e = parse_explanation(
            &src(
                "E = (2+(4*11)+14)/6 = 10\n\nThus:\na) Is not correct\nb) Is not correct\n\
                 c) Is not correct\nd) Is correct",
            ),
            Some(ABCD),
            &mut d,
        );
        assert!(d.is_empty());
        assert_eq!(e.parts.len(), 6);
        assert!(matches!(
            &e.parts[0],
            ExplanationPart::Content(Block::Paragraph { .. })
        ));
        assert!(
            matches!(&e.parts[1], ExplanationPart::Content(Block::Paragraph { lines }) if text_of(&lines[0]) == "Thus:")
        );
        let letters: Vec<char> = e
            .parts
            .iter()
            .filter_map(|p| match p {
                ExplanationPart::OptionNote { letter, .. } => Some(*letter),
                _ => None,
            })
            .collect();
        assert_eq!(letters, ABCD);
        assert_eq!(text_of(e.notes_for('d')[0]), "Is correct");
    }

    #[test]
    fn continuation_and_blank_end_note() {
        let mut d = Vec::new();
        let e = parse_explanation(
            &src("a) Is correct.\nIt covers two criteria\n\nAfter the blank line"),
            Some(ABCD),
            &mut d,
        );
        assert!(d.is_empty());
        assert_eq!(e.notes_for('a').len(), 2);
        assert!(
            matches!(&e.parts[1], ExplanationPart::Content(Block::Paragraph { lines }) if text_of(&lines[0]) == "After the blank line")
        );
    }

    #[test]
    fn unknown_letter_is_w05_and_ends_note() {
        let mut d = Vec::new();
        let e = parse_explanation(
            &src("a) Note a\nf) Not an option\nmore text"),
            Some(ABCD),
            &mut d,
        );
        let got: Vec<_> = d.iter().map(|x| (x.code, x.line)).collect();
        assert_eq!(got, vec![(Code::W05, Some(2))]);
        assert_eq!(e.notes_for('a').len(), 1);
        let ExplanationPart::Content(Block::Paragraph { lines }) = &e.parts[1] else {
            panic!("expected paragraph")
        };
        assert_eq!(text_of(&lines[0]), "f) Not an option");
        assert_eq!(text_of(&lines[1]), "more text");
    }

    #[test]
    fn letters_after_j_are_not_note_starts() {
        let mut d = Vec::new();
        let e = parse_explanation(&src("a) Note\nk) still note"), Some(ABCD), &mut d);
        assert!(d.is_empty());
        assert_eq!(e.notes_for('a').len(), 2);
    }

    #[test]
    fn image_in_note_is_w08() {
        let mut d = Vec::new();
        parse_explanation(&src("a) see ![x](images/x.png)"), Some(ABCD), &mut d);
        let got: Vec<_> = d.iter().map(|x| (x.code, x.line)).collect();
        assert_eq!(got, vec![(Code::W08, Some(1))]);
    }

    #[test]
    fn no_options_means_no_notes_and_no_w05() {
        let mut d = Vec::new();
        let e = parse_explanation(&src("a) text"), None, &mut d);
        assert!(d.is_empty());
        assert!(matches!(&e.parts[0], ExplanationPart::Content(_)));
    }
}
