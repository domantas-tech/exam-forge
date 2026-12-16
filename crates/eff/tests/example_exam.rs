//! The worked example from `docs/examples/` must parse cleanly.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use eff::{Block, Code, Exam, ExplanationPart, Question, Span, parse_eff, parse_md_bytes};

const EXAMPLE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/examples/istqb-ctfl-sample-a-excerpt.md"
));

fn exam() -> Exam {
    let out = parse_eff(EXAMPLE);
    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
    out.exam.expect("example must parse")
}

fn question<'a>(exam: &'a Exam, id: &str) -> &'a Question {
    exam.questions()
        .find(|q| q.id == id)
        .unwrap_or_else(|| panic!("question {id} not found"))
}

fn text_of(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

#[test]
fn parses_without_diagnostics() {
    let out = parse_eff(EXAMPLE);
    assert!(out.is_ok());
    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
}

#[test]
fn as_single_md_file_warns_once_about_images() {
    let out = parse_md_bytes(EXAMPLE.as_bytes());
    let got: Vec<_> = out.diagnostics.iter().map(|d| (d.code, d.line)).collect();
    // Line 93 holds the state-transition diagram of question 23.
    assert_eq!(got, vec![(Code::W03, Some(93))]);
    assert!(out.exam.is_some());
}

#[test]
fn header() {
    let exam = exam();
    assert_eq!(exam.title, "ISTQB CTFL v4.0 — Sample Exam A (excerpt)");
    assert_eq!(exam.language.as_deref(), Some("en"));
    assert_eq!(exam.time_limit_minutes, Some(60));
    assert_eq!(exam.pass_percent, Some(65));
    assert_eq!(exam.question_count, 6);
    assert!(
        exam.source
            .as_deref()
            .unwrap()
            .starts_with("ISTQB CTFL v4.0")
    );
    assert!(exam.description.is_some());
}

#[test]
fn sections_and_questions() {
    let exam = exam();
    assert_eq!(exam.questions().count(), 6);
    assert_eq!(exam.sections.len(), 2);
    let main = &exam.sections[0];
    assert_eq!(main.id, "main");
    assert!(!main.implicit);
    assert_eq!(main.title.as_deref(), Some("Sample exam"));
    let ids: Vec<&str> = main.questions.iter().map(|q| q.id.as_str()).collect();
    assert_eq!(ids, ["5", "6", "14", "23", "29"]);
    let additional = &exam.sections[1];
    assert_eq!(additional.id, "additional");
    assert_eq!(additional.title.as_deref(), Some("Additional questions"));
    let ids: Vec<&str> = additional.questions.iter().map(|q| q.id.as_str()).collect();
    assert_eq!(ids, ["A1"]);
}

#[test]
fn question_6_selects_two() {
    let exam = exam();
    let q = question(&exam, "6");
    assert_eq!(q.answer, vec!['a', 'e']);
    assert_eq!(q.select_count(), 2);
    assert_eq!(q.options.len(), 5);
    assert_eq!(q.points, 1);
    assert_eq!(q.lo.as_deref(), Some("FL-1.4.5"));
    assert_eq!(q.k_level.as_deref(), Some("K2"));
}

#[test]
fn question_14_table() {
    let exam = exam();
    let q = question(&exam, "14");
    let table = q
        .stem
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::Table(t) => Some(t),
            _ => None,
        })
        .expect("question 14 has a table");
    assert_eq!(table.header.len(), 4);
    assert_eq!(table.align.len(), 4);
    assert_eq!(table.rows.len(), 3);
    assert!(table.rows.iter().all(|r| r.len() == 4));
    assert_eq!(text_of(&table.header[1]), "Execution 1");
    let tc1 = &table.rows[0][0];
    assert_eq!(tc1.len(), 1);
    assert_eq!(tc1[0].text, "TC1");
    assert!(tc1[0].bold);
    assert_eq!(text_of(&table.rows[2][3]), "(9) Passed");
    assert_eq!(q.answer, vec!['b']);
    assert!(q.explanation.is_none());
}

#[test]
fn question_23_image() {
    let exam = exam();
    let q = question(&exam, "23");
    let img = q
        .stem
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::Image(i) => Some(i),
            _ => None,
        })
        .expect("question 23 has an image");
    assert_eq!(img.path, "images/q23-state-diagram.png");
    assert_eq!(img.line, 93);
    assert!(img.description.starts_with("State transition diagram."));
    assert_eq!(exam.image_refs().len(), 1);
}

#[test]
fn question_29_quote_and_bullets() {
    let exam = exam();
    let q = question(&exam, "29");
    let quote = q
        .stem
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::Quote { lines } => Some(lines),
            _ => None,
        })
        .expect("question 29 has a quote");
    assert_eq!(quote.len(), 3);
    for line in quote {
        assert!(line.iter().all(|s| s.italic && !s.bold), "{line:?}");
    }
    assert_eq!(text_of(&quote[0]), "As an Editor");
    let items = q
        .stem
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::Bullets { items } => Some(items),
            _ => None,
        })
        .expect("question 29 has a bullet list");
    assert_eq!(items.len(), 6);
    assert!(items.iter().all(|i| i.level == 0));
}

#[test]
fn question_5_explanation() {
    let exam = exam();
    let q = question(&exam, "5");
    let expl = q
        .explanation
        .as_ref()
        .expect("question 5 has an explanation");
    let ExplanationPart::Content(Block::Paragraph { lines }) = &expl.parts[0] else {
        panic!("expected the i.-v. lines as a paragraph")
    };
    assert_eq!(lines.len(), 5);
    assert!(text_of(&lines[0]).starts_with("i. Is true."));
    assert!(text_of(&lines[4]).starts_with("v. Is false."));
    let ExplanationPart::Content(Block::Paragraph { lines }) = &expl.parts[1] else {
        panic!("expected `Thus:` as a paragraph")
    };
    assert_eq!(text_of(&lines[0]), "Thus:");
    let notes: Vec<char> = expl
        .parts
        .iter()
        .filter_map(|p| match p {
            ExplanationPart::OptionNote { letter, .. } => Some(*letter),
            _ => None,
        })
        .collect();
    assert_eq!(notes, ['a', 'b', 'c', 'd']);
    assert_eq!(text_of(expl.notes_for('b')[0]), "Is correct");
    // The stem keeps the statement list line by line.
    let Block::Paragraph { lines } = &q.stem.blocks[1] else {
        panic!("expected statement list paragraph")
    };
    assert_eq!(lines.len(), 5);
}
