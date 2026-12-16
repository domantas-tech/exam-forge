//! One test per fixture in `tests/fixtures/` (repository root), asserting the
//! exact, sorted list of `(code, line)` diagnostics.
//!
//! Fixtures are parsed with `parse_eff`, which does not add W03 (that is a
//! file-loading warning); `valid_full_as_md_file_warns_w03` covers it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use eff::Code::{self, *};
use eff::{Align, Block, ExplanationPart, ParseOutcome, Span, parse_eff, parse_md_bytes};

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/",
            $name
        ))
    };
}

fn codes(out: &ParseOutcome) -> Vec<(Code, Option<usize>)> {
    out.diagnostics.iter().map(|d| (d.code, d.line)).collect()
}

fn text_of(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

#[test]
fn valid_minimal() {
    // No sections, one question, two options.
    let out = parse_eff(fixture!("valid-minimal.md"));
    assert_eq!(codes(&out), []);
    let exam = out.exam.unwrap();
    assert_eq!(exam.sections.len(), 1);
    assert!(exam.sections[0].implicit);
    assert_eq!(exam.questions().count(), 1);
    assert_eq!(exam.questions().next().unwrap().options.len(), 2);
}

#[test]
fn valid_full() {
    let out = parse_eff(fixture!("valid-full.md"));
    assert_eq!(codes(&out), []);
    let exam = out.exam.unwrap();
    assert_eq!(exam.time_limit_minutes, Some(30));
    assert_eq!(exam.pass_percent, Some(50));
    assert_eq!(exam.sections.len(), 2);

    let q1 = &exam.sections[0].questions[0];
    assert_eq!(q1.points, 2);
    assert_eq!(q1.topic.as_deref(), Some("Formatting"));
    assert_eq!(q1.answer, vec!['a', 'c']);
    assert_eq!(q1.select_count(), 2);

    // Stem: paragraph (with emphasis, `\*`, `\@` and property-like lines),
    // bullets, quote, table, closing paragraph.
    let blocks = &q1.stem.blocks;
    assert_eq!(blocks.len(), 5, "{blocks:?}");
    let Block::Paragraph { lines } = &blocks[0] else {
        panic!("expected paragraph")
    };
    assert_eq!(lines.len(), 5);
    let first = &lines[0];
    assert!(
        first
            .iter()
            .any(|s| s.text == "bold" && s.bold && !s.italic)
    );
    assert!(
        first
            .iter()
            .any(|s| s.text == "italic" && s.italic && !s.bold)
    );
    assert!(
        first
            .iter()
            .any(|s| s.text == "italic" && s.italic && s.bold)
    );
    assert!(text_of(first).ends_with("E = (o + 4*m + p)/6."));
    assert_eq!(text_of(&lines[1]), "Escaped stars: 2*a*b.");
    assert_eq!(text_of(&lines[2]), "@mention at the start of a line.");
    assert_eq!(text_of(&lines[3]), "note: x");
    assert_eq!(text_of(&lines[4]), "TC1: test, done");

    let Block::Bullets { items } = &blocks[1] else {
        panic!("expected bullets")
    };
    let levels: Vec<u8> = items.iter().map(|i| i.level).collect();
    assert_eq!(levels, [0, 1, 0]);

    let Block::Quote { lines } = &blocks[2] else {
        panic!("expected quote")
    };
    assert_eq!(lines.len(), 2);
    assert!(lines[0][0].italic);

    let Block::Table(table) = &blocks[3] else {
        panic!("expected table")
    };
    assert_eq!(
        table.align,
        [Align::Left, Align::Center, Align::Right, Align::Auto]
    );
    assert_eq!(text_of(&table.rows[0][0]), "a | b");
    assert!(table.rows[0][1][0].bold);
    assert!(table.rows[0][3].is_empty());

    // Options: continuation joined with one space, italic option.
    assert_eq!(
        text_of(&q1.options[0].text),
        "The first option is long and continues on the next line"
    );
    assert!(q1.options[2].text[0].italic);

    // Explanation: paragraph, image, four notes.
    let expl = q1.explanation.as_ref().unwrap();
    assert!(matches!(
        &expl.parts[1],
        ExplanationPart::Content(Block::Image(img)) if img.path == "images/q1-diagram.png" && img.line == 48
    ));
    assert_eq!(expl.notes_for('c').len(), 1);

    // `@question   B-2   ` with extra spaces.
    let q2 = &exam.sections[1].questions[0];
    assert_eq!(q2.id, "B-2");
    assert_eq!(q2.line, 58);
    assert_eq!(q2.options.len(), 3);
}

#[test]
fn valid_full_as_md_file_warns_w03() {
    let out = parse_md_bytes(fixture!("valid-full.md").as_bytes());
    assert_eq!(codes(&out), [(W03, Some(48))]);
    assert!(out.exam.is_some());
}

#[test]
fn valid_warnings() {
    // W01 author (3), W04 empty section (6), W01 colour (11),
    // W01 difficulty (14), W08 inline image (16), W05 `e)` (23),
    // W07 text after @end-exam (27).
    let out = parse_eff(fixture!("valid-warnings.md"));
    assert_eq!(
        codes(&out),
        [
            (W01, Some(3)),
            (W04, Some(6)),
            (W01, Some(11)),
            (W01, Some(14)),
            (W08, Some(16)),
            (W05, Some(23)),
            (W07, Some(27)),
        ]
    );
    assert!(out.is_ok());
    assert!(out.exam.is_some());
}

#[test]
fn invalid_signature() {
    let out = parse_eff(fixture!("invalid-signature.md"));
    assert_eq!(codes(&out), [(E01, Some(1))]);
    assert!(out.exam.is_none());
}

#[test]
fn invalid_newer_version() {
    // Parsing stops at the signature: the stray line 4 is not reported.
    let out = parse_eff(fixture!("invalid-newer-version.md"));
    assert_eq!(codes(&out), [(E02, Some(1))]);
}

#[test]
fn invalid_truncated() {
    // question_count says 3 but only 2 questions arrived, and no @end-exam.
    let out = parse_eff(fixture!("invalid-truncated.md"));
    assert_eq!(codes(&out), [(E05, Some(3)), (E03, None)]);
}

#[test]
fn invalid_header() {
    // E04 missing title (signature line 1), E12 time_limit_minutes: 0 (3),
    // E12 pass_percent: 150 (4), E19 stray header text (6),
    // E04 section without title (8).
    let out = parse_eff(fixture!("invalid-header.md"));
    assert_eq!(
        codes(&out),
        [
            (E04, Some(1)),
            (E12, Some(3)),
            (E12, Some(4)),
            (E19, Some(6)),
            (E04, Some(8)),
        ]
    );
}

#[test]
fn invalid_structure() {
    // E06 `@hint` (8); E07 duplicate `1` (14), case-only `q1` vs `Q1` (30),
    // bad characters `2.1` (38); E08 missing @answer, on the @question line
    // (46); E08 @stem after @options, on the late @stem (57); E09 empty stem
    // (62); E19 text after @answer (68).
    let out = parse_eff(fixture!("invalid-structure.md"));
    assert_eq!(
        codes(&out),
        [
            (E06, Some(8)),
            (E07, Some(14)),
            (E07, Some(30)),
            (E07, Some(38)),
            (E08, Some(46)),
            (E08, Some(57)),
            (E09, Some(62)),
            (E19, Some(68)),
        ]
    );
}

#[test]
fn invalid_options_answer() {
    // E10: one option (on @options, 8), gap a->c (17), empty `b)` (25),
    // stray line (34). The one-option question's `@answer a` is not also
    // reported as "selects every option".
    // E11: `A` (43), `a,` (52), `a e` (61), unknown `e` (69), repeated
    // `a, a` (78), every option `a, b` (86).
    let out = parse_eff(fixture!("invalid-options-answer.md"));
    assert_eq!(
        codes(&out),
        [
            (E10, Some(8)),
            (E10, Some(17)),
            (E10, Some(25)),
            (E10, Some(34)),
            (E11, Some(43)),
            (E11, Some(52)),
            (E11, Some(61)),
            (E11, Some(69)),
            (E11, Some(78)),
            (E11, Some(86)),
        ]
    );
}

#[test]
fn invalid_content() {
    // E14 missing separator row (reported on the second row, 10), E14 short
    // row (16), E15 path outside images/ (24), E16 empty description (26),
    // E15 URL in an explanation image (32).
    let out = parse_eff(fixture!("invalid-content.md"));
    assert_eq!(
        codes(&out),
        [
            (E14, Some(10)),
            (E14, Some(16)),
            (E15, Some(24)),
            (E16, Some(26)),
            (E15, Some(32)),
        ]
    );
}

#[test]
fn diagnostics_carry_excerpt_and_message() {
    let out = parse_eff(fixture!("invalid-structure.md"));
    let first = &out.diagnostics[0];
    assert_eq!(first.excerpt.as_deref(), Some("@hint Look closely"));
    assert!(first.to_string().starts_with("E06 (line 8): "));
}
