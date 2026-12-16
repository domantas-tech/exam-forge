//! The parser must never panic and must keep its invariants on any input:
//! `exam` is `Some` exactly when there are no errors, and diagnostics are
//! sorted by line with file-level ones last.

use eff::{ParseOutcome, parse_eff, parse_md_bytes};

const EXAMPLE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/examples/istqb-ctfl-sample-a-excerpt.md"
));

fn check(out: &ParseOutcome) {
    assert_eq!(out.exam.is_some(), out.is_ok(), "{:?}", out.diagnostics);
    let keys: Vec<_> = out
        .diagnostics
        .iter()
        .map(|d| (d.line.is_none(), d.line, d.code))
        .collect();
    let mut sorted = keys.clone();
    sorted.sort();
    assert_eq!(keys, sorted);
}

#[test]
fn every_line_prefix_of_the_example() {
    let lines: Vec<&str> = EXAMPLE.lines().collect();
    for n in 0..=lines.len() {
        let text = lines.get(..n).unwrap_or_default().join("\n");
        check(&parse_eff(&text));
    }
}

#[test]
fn every_char_prefix_of_a_short_exam() {
    let text = "\u{feff}@exam-forge 1\r\ntitle: Ä **b** *c*\r\nquestion_count: 1\r\n\
                @question Ω\r\n@stem\r\n| ä | ö |\r\n|:-:|--|\r\n| 1 | 2 |\r\n\
                ![é](images/é.png)\r\n@options\r\na) ü\r\n  ü\r\nb) ß\r\n@answer a\r\n\
                @explanation\r\na) ✓\r\n@end-exam\r\n";
    for (i, _) in text.char_indices() {
        check(&parse_eff(text.get(..i).unwrap_or_default()));
    }
    for i in 0..=text.len() {
        check(&parse_md_bytes(
            text.as_bytes().get(..i).unwrap_or_default(),
        ));
    }
}

#[test]
fn random_fragment_soup() {
    const FRAGMENTS: &[&str] = &[
        "@exam-forge 1",
        "@exam-forge 2",
        "title: T",
        "question_count: 2",
        "question_count: x",
        "points: 0",
        "@section s",
        "@section main",
        "@section",
        "@question 1",
        "@question a1",
        "@question A1",
        "@question",
        "@stem",
        "@stem x",
        "@options",
        "@answer a",
        "@answer a, b, c",
        "@answer",
        "@explanation",
        "@end-exam",
        "@bogus",
        "",
        "  ",
        "a) A",
        "b) B",
        "c)",
        "  cont",
        "\tx",
        "- item",
        "  - nested",
        "> quote",
        ">",
        "| a | b |",
        "|---|---|",
        "|-|",
        "| x |",
        "![d](images/x.png)",
        "![](../x)",
        "x ![d](images/x.png) y",
        "***",
        "**a *b* c**",
        "*",
        "\\@x",
        "\\",
        "f) note",
        "é ö ü ✓",
        "key: value",
    ];
    let mut state: u64 = 0x2545_F491_4F6C_DD1D;
    let mut next = || {
        // xorshift64
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for _ in 0..3000 {
        let len = usize::try_from(next() % 40).unwrap_or(0);
        let mut text = String::new();
        for _ in 0..len {
            let pick = usize::try_from(next()).unwrap_or(0) % FRAGMENTS.len();
            text.push_str(FRAGMENTS.get(pick).copied().unwrap_or_default());
            text.push('\n');
        }
        check(&parse_eff(&text));
        // Always-valid prefix so the body is exercised past the signature.
        let with_sig = format!("@exam-forge 1\n{text}");
        check(&parse_eff(&with_sig));
    }
}
