//! Checking an exam against its source PDF: which questions are likely to
//! hide a conversion mistake, and fixing a question's text.
//!
//! AIs can produce a file that passes every format check yet has swapped
//! table cells or reordered statement lists, so the user compares those
//! questions with the source. This module has no GUI dependencies and is
//! unit-tested directly.

use eff::{Block, Exam, ExplanationPart, Question, Span};

/// Why a question deserves a look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Risk {
    Table,
    /// Statements marked i., 1. or A.
    List,
    Picture,
}

impl Risk {
    pub fn label(self) -> &'static str {
        match self {
            Risk::Table => "table",
            Risk::List => "statement list",
            Risk::Picture => "picture",
        }
    }
}

/// What makes a question risky, each reason once. Empty for plain text.
pub fn risks(question: &Question) -> Vec<Risk> {
    let explanation = question
        .explanation
        .iter()
        .flat_map(|e| &e.parts)
        .filter_map(|part| match part {
            ExplanationPart::Content(block) => Some(block),
            ExplanationPart::OptionNote { .. } => None,
        });
    let mut found = Vec::new();
    for block in question.stem.blocks.iter().chain(explanation) {
        let risk = match block {
            Block::Table(_) => Risk::Table,
            Block::Image(_) => Risk::Picture,
            Block::Paragraph { lines } | Block::Quote { lines }
                if lines.iter().filter(|l| is_statement(l)).count() >= 2 =>
            {
                Risk::List
            }
            _ => continue,
        };
        if !found.contains(&risk) {
            found.push(risk);
        }
    }
    found
}

/// Does the line start with a marker like `iv.`, `2)` or `A.`?
fn is_statement(line: &[Span]) -> bool {
    let text: String = line.iter().map(|s| s.text.as_str()).collect();
    let Some((marker, rest)) = text.trim_start().split_once(['.', ')']) else {
        return false;
    };
    let number = marker.len() <= 2 && marker.chars().all(|c| c.is_ascii_digit());
    let roman = marker.len() <= 5 && marker.chars().all(|c| matches!(c, 'i' | 'v' | 'x'));
    let letter = marker.len() == 1 && marker.chars().all(|c| c.is_ascii_alphabetic());
    !marker.is_empty() && rest.starts_with([' ', '\t']) && (number || roman || letter)
}

/// Where a question's block is in the exam text, as a byte range, and the
/// 1-based number of its first line.
fn block_range(text: &str, question: &Question) -> Option<(std::ops::Range<usize>, usize)> {
    let mut start = None;
    let mut at = 0;
    for (i, line) in text.split_inclusive('\n').enumerate() {
        let number = i + 1;
        if number == question.line {
            start = Some(at);
        } else if let Some(start) = start
            && matches!(
                line.split_whitespace().next(),
                Some("@question" | "@section" | "@end-exam")
            )
        {
            return Some((start..at, question.line));
        }
        at += line.len();
    }
    start.map(|start| (start..at, question.line))
}

fn find<'a>(exam: &'a Exam, id: &str) -> Option<&'a Question> {
    exam.questions().find(|q| q.id == id)
}

/// The text of one question, from its `@question` line, for editing.
pub fn question_text(text: &str, id: &str) -> Option<String> {
    let exam = eff::parse_eff(text).exam?;
    let (range, _) = block_range(text, find(&exam, id)?)?;
    let block = text.get(range)?.trim_end().replace("\r\n", "\n");
    Some(block)
}

/// Puts a question's edited text back and checks the whole exam again.
/// Returns the new exam text, or user-facing messages; their line numbers
/// count from the question's first line.
pub fn replace_question(text: &str, id: &str, edited: &str) -> Result<String, Vec<String>> {
    let lost = || vec!["This question is no longer in the exam.".to_string()];
    let exam = eff::parse_eff(text).exam.ok_or_else(lost)?;
    let question = find(&exam, id).ok_or_else(lost)?;
    let (range, first_line) = block_range(text, question).ok_or_else(lost)?;
    let (before, after) = (
        text.get(..range.start).ok_or_else(lost)?,
        text.get(range.end..).ok_or_else(lost)?,
    );
    let edited = edited.trim();
    let new_text = format!("{before}{edited}\n\n{after}");

    let outcome = eff::parse_eff(&new_text);
    let ids = |exam: &Exam| -> Vec<String> { exam.questions().map(|q| q.id.clone()).collect() };
    if let Some(new_exam) = &outcome.exam {
        return if ids(new_exam) == ids(&exam) {
            Ok(new_text)
        } else {
            Err(vec![format!(
                "Keep the first line as it was (@question {id}), and edit only this question."
            )])
        };
    }
    let lines = edited.lines().count();
    Err(outcome
        .errors()
        .map(|d| match d.line.and_then(|l| l.checked_sub(first_line)) {
            Some(offset) if offset < lines => format!("Line {}: {}", offset + 1, d.message),
            _ => d.message.clone(),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTFL: &str = include_str!("../../../docs/examples/istqb-ctfl-sample-a-excerpt.md");

    const TWO: &str = "@exam-forge 1\ntitle: T\nquestion_count: 2\n\n@question 1\n@stem\nOne\n\
                       @options\na) A\nb) B\n@answer a\n\n@section x\ntitle: X\n\n@question 2\n\
                       @stem\nTwo\n@options\na) A\nb) B\n@answer b\n@end-exam\n";

    fn question(stem: &str) -> Question {
        let text = format!(
            "@exam-forge 1\ntitle: T\nquestion_count: 1\n@question 1\n@stem\n{stem}\n@options\n\
             a) A\nb) B\n@answer a\n@end-exam\n"
        );
        let exam = eff::parse_eff(&text).exam.unwrap();
        exam.questions().next().unwrap().clone()
    }

    #[test]
    fn risky_content_is_found() {
        assert_eq!(risks(&question("Plain text.\nMore text.")), []);
        assert_eq!(risks(&question("| A |\n|---|\n| 1 |")), [Risk::Table]);
        assert_eq!(risks(&question("![d](images/a.png)")), [Risk::Picture]);
        for list in [
            "i. One\nii. Two",
            "1. One\n2. Two",
            "A. One\nB. Two",
            "1) One\n2) Two",
            "> i. One\n> iv. Two",
        ] {
            assert_eq!(risks(&question(list)), [Risk::List], "{list}");
        }
        // One marker is no list, and ordinary words are no markers.
        for text in ["1. Only one", "e.g. this\ne.g. that", "Yes. One\nNo. Two"] {
            assert_eq!(risks(&question(text)), [], "{text}");
        }
        assert_eq!(
            risks(&question(
                "i. One\nii. Two\n\n| A |\n|---|\n| 1 |\n\n| B |\n|---|\n| 1 |"
            )),
            [Risk::List, Risk::Table]
        );
    }

    #[test]
    fn every_question_of_the_sample_can_be_put_back_unchanged() {
        let exam = eff::parse_eff(CTFL).exam.unwrap();
        for q in exam.questions() {
            let block = question_text(CTFL, &q.id).unwrap();
            assert!(block.starts_with(&format!("@question {}", q.id)));
            assert_eq!(block.matches("@question").count(), 1);
            let again = replace_question(CTFL, &q.id, &block).unwrap();
            let again = eff::parse_eff(&again).exam.unwrap();
            let same = again.questions().find(|a| a.id == q.id).unwrap();
            assert_eq!(same.options.len(), q.options.len());
            assert_eq!(same.answer, q.answer);
            assert_eq!(same.stem.blocks.len(), q.stem.blocks.len());
        }
        assert!(question_text(CTFL, "none").is_none());
    }

    #[test]
    fn a_fix_changes_only_that_question() {
        let block = question_text(TWO, "1").unwrap();
        assert!(!block.contains("@section"));
        let new = replace_question(TWO, "1", &block.replace("One", "Fixed")).unwrap();
        assert!(new.contains("Fixed") && new.contains("Two") && new.contains("@section x"));
        // Windows line endings elsewhere in the text do not matter.
        let crlf = TWO.replace('\n', "\r\n");
        let new = replace_question(&crlf, "2", &question_text(&crlf, "2").unwrap()).unwrap();
        assert_eq!(eff::parse_eff(&new).exam.unwrap().questions().count(), 2);
    }

    #[test]
    fn mistakes_are_reported_with_the_line_in_the_question() {
        let block = question_text(TWO, "2").unwrap();
        let errors = replace_question(TWO, "2", &block.replace("@answer b", "@answer z"));
        let errors = errors.unwrap_err();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].starts_with("Line 7: "), "{errors:?}");
    }

    #[test]
    fn other_questions_cannot_be_touched() {
        let block = question_text(TWO, "1").unwrap();
        let renamed = block.replace("@question 1", "@question 9");
        let errors = replace_question(TWO, "1", &renamed).unwrap_err();
        assert!(errors[0].contains("@question 1"), "{errors:?}");
        for bad in [String::new(), format!("{block}\n@end-exam")] {
            assert!(replace_question(TWO, "1", &bad).is_err(), "{bad}");
        }
    }
}
