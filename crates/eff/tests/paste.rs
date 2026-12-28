//! Pasted-text extraction (TEMPLATE_SPEC §2.1).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use eff::Code::{self, *};
use eff::{PasteOutcome, parse_eff, parse_pasted};

const HEADER: &str = "@exam-forge 1\ntitle: T\n";

fn question(id: &str) -> String {
    format!("@question {id}\n@stem\nQ {id}?\n@options\na) A\nb) B\n@answer a\n")
}

fn codes(out: &PasteOutcome) -> Vec<(Code, Option<usize>)> {
    let diagnostics = &out.outcome.diagnostics;
    diagnostics.iter().map(|d| (d.code, d.line)).collect()
}

fn ids(out: &PasteOutcome) -> Vec<String> {
    let exam = out.outcome.exam.as_ref().expect("the exam is valid");
    exam.questions().map(|q| q.id.clone()).collect()
}

/// The stored text must give the same exam as the paste, without warnings
/// about the paste itself.
fn assert_round_trip(out: &PasteOutcome) {
    let again = parse_eff(&out.eff_text);
    assert!(again.is_ok(), "{:?}", again.diagnostics);
    assert!(again.warnings().all(|d| d.code != W06 && d.code != W07));
    let (a, b) = (again.exam.unwrap(), out.outcome.exam.clone().unwrap());
    assert_eq!(a.title, b.title);
    let list = |e: &eff::Exam| -> Vec<_> {
        e.questions()
            .map(|q| (q.id.clone(), q.answer.clone(), q.options.len()))
            .collect()
    };
    assert_eq!(list(&a), list(&b));
}

#[test]
fn fixture_cut_off_reply_is_recovered() {
    let out = parse_pasted(include_str!(
        "../../../tests/fixtures/valid-pasted-cut-off.md"
    ));
    assert_eq!(codes(&out), [(W06, Some(16))]);
    assert_eq!(ids(&out), ["A1", "A2", "A3"]);
    assert!(out.eff_text.contains("Second, complete?"));
    assert!(!out.eff_text.contains("Second, cut o"));
    assert!(!out.eff_text.contains("Report"));
    assert_round_trip(&out);
}

#[test]
fn fixture_real_duplicate_stays_an_error() {
    let out = parse_pasted(include_str!(
        "../../../tests/fixtures/invalid-pasted-duplicate.md"
    ));
    assert_eq!(codes(&out), [(E05, Some(6)), (E07, Some(24))]);
    assert!(out.outcome.exam.is_none());
}

#[test]
fn clean_exam_is_unchanged() {
    let text = include_str!("../../../docs/examples/istqb-ctfl-sample-a-excerpt.md");
    let out = parse_pasted(text);
    assert_eq!(out.outcome, parse_eff(text));
    assert_round_trip(&out);
}

#[test]
fn empty_and_too_large_are_e17() {
    for text in ["", " \n\t\r\n", "\u{feff}\n"] {
        assert_eq!(codes(&parse_pasted(text)), [(E17, None)]);
    }
    let size = usize::try_from(eff::MAX_FILE_BYTES).unwrap() + 1;
    assert_eq!(codes(&parse_pasted(&"x".repeat(size))), [(E17, None)]);
}

#[test]
fn text_without_an_exam_is_e01() {
    let out = parse_pasted("Sorry, I cannot help with that.");
    assert!(codes(&out).contains(&(E01, Some(1))), "{:?}", codes(&out));
}

#[test]
fn newer_version_is_e02() {
    let out = parse_pasted("Hi\n```\n@exam-forge 2\ntitle: T\n@end-exam\n```");
    assert!(codes(&out).contains(&(E02, Some(3))), "{:?}", codes(&out));
}

#[test]
fn copied_without_fences_drops_text_around_the_exam() {
    let text = format!(
        "Here you go\ntext\nCopy code\n{HEADER}question_count: 1\n{}@end-exam\nAnything else?",
        question("1")
    );
    let out = parse_pasted(&text);
    assert_eq!(codes(&out), []);
    assert_eq!(ids(&out), ["1"]);
    assert!(out.eff_text.starts_with("@exam-forge 1\n"));
    assert!(out.eff_text.ends_with("@end-exam\n"));
}

#[test]
fn bare_fence_before_a_directive_opens_a_segment() {
    // The first reply never closed its fence; the continuation opens with a
    // bare one, which must not count as the missing close.
    let text = format!(
        "```\n{HEADER}question_count: 2\n{}```\n\n{}@end-exam\n```\nDone!",
        question("1"),
        question("2")
    );
    let out = parse_pasted(&text);
    assert_eq!(codes(&out), []);
    assert_eq!(ids(&out), ["1", "2"]);
    assert_round_trip(&out);
}

#[test]
fn properly_closed_replies_drop_the_text_between() {
    let text = format!(
        "```text\n{HEADER}question_count: 2\n{}```\nSay continue.\n```text\n{}@end-exam\n```",
        question("1"),
        question("2")
    );
    let out = parse_pasted(&text);
    assert_eq!(codes(&out), []);
    assert_eq!(ids(&out), ["1", "2"]);
}

#[test]
fn first_reply_unfenced_and_continuation_fenced() {
    let text = format!(
        "{HEADER}question_count: 2\n{}@question 2\n@stem\nCut\n```text\n{}@end-exam\n```",
        question("1"),
        question("2")
    );
    let out = parse_pasted(&text);
    assert_eq!(codes(&out), [(W06, Some(11))]);
    assert_eq!(ids(&out), ["1", "2"]);
}

#[test]
fn partial_directive_line_is_dropped() {
    let text = format!(
        "```text\n{HEADER}question_count: 2\n{}@question A1\n```text\n{}@end-exam\n```",
        question("A0"),
        question("A12")
    );
    let out = parse_pasted(&text);
    assert_eq!(codes(&out), [(W06, Some(12))]);
    assert_eq!(ids(&out), ["A0", "A12"]);
}

#[test]
fn restarted_file_drops_the_first_attempt() {
    let text = format!(
        "```text\n{HEADER}question_count: 2\n{}```\nLet me start over.\n```text\n\
         {HEADER}question_count: 2\n{}{}@end-exam\n```",
        question("1"),
        question("1"),
        question("2")
    );
    let out = parse_pasted(&text);
    assert_eq!(codes(&out), [(W06, Some(2))]);
    assert_eq!(ids(&out), ["1", "2"]);
}

#[test]
fn a_block_cut_off_twice_keeps_the_last_copy() {
    let cut = "@question 2\n@stem\nCut\n";
    let text = format!(
        "```text\n{HEADER}question_count: 2\n{}{cut}```text\n{cut}```text\n{}@end-exam\n```",
        question("1"),
        question("2")
    );
    let out = parse_pasted(&text);
    assert_eq!(codes(&out), [(W06, Some(12)), (W06, Some(16))]);
    assert_eq!(ids(&out), ["1", "2"]);
}

#[test]
fn a_section_and_a_question_may_share_an_id() {
    let text = format!(
        "{HEADER}question_count: 1\n@section x\ntitle: X\n{}@end-exam",
        question("x")
    );
    let out = parse_pasted(&text);
    assert_eq!(codes(&out), []);
    assert_eq!(ids(&out), ["x"]);
}

#[test]
fn missing_end_is_e03_with_original_line_numbers() {
    let text = format!(
        "Hi\n\n```\n{HEADER}question_count: 1\n{}stray\n",
        question("1")
    );
    let out = parse_pasted(&text);
    assert_eq!(codes(&out), [(E19, Some(14)), (E03, None)]);
}

#[test]
fn end_line_before_the_exam_does_not_count() {
    let text = format!("@end-exam\n{HEADER}question_count: 1\n{}", question("1"));
    assert_eq!(codes(&parse_pasted(&text)), [(E03, None)]);
}
