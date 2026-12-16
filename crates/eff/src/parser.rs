//! The EFF v1 state machine (TEMPLATE_SPEC §3 and §5).
//!
//! The parser never stops early except for E01/E02: every other problem is
//! recorded and parsing continues, so the user sees all errors at once.

use crate::ParseOutcome;
use crate::content::{parse_content, warn_inline_image};
use crate::diagnostic::{Code, Diagnostic, sort_diagnostics};
use crate::explanation::parse_explanation;
use crate::inline::parse_inline;
use crate::lines::{SourceLine, classify_directive, match_property};
use crate::model::{
    AnswerOption, Block, Content, Exam, Explanation, ExplanationPart, Question, Section,
};

const MAX_TITLE_CHARS: usize = 200;
const MIN_OPTIONS: usize = 2;
const MAX_OPTIONS: usize = 10;

/// Result of parsing, plus the lines of every image line found (used for
/// W03 by file loaders).
pub(crate) struct ParseResult {
    pub outcome: ParseOutcome,
    pub image_lines: Vec<usize>,
}

pub(crate) fn parse(lines: &[SourceLine]) -> ParseResult {
    let mut iter = lines.iter().skip_while(|l| l.is_blank());
    let Some(sig) = iter.next() else {
        return single(Diagnostic::file(
            Code::E01,
            "The file is empty; the first line must be `@exam-forge 1`",
        ));
    };
    if let Err(diag) = check_signature(sig) {
        return single(diag);
    }

    let mut p = Parser::new(sig.clone());
    for line in iter {
        if p.ended {
            if !line.is_blank() {
                p.diags.push(Diagnostic::at(
                    Code::W07,
                    line,
                    "Text after `@end-exam` was ignored",
                ));
                break;
            }
            continue;
        }
        p.line(line);
    }
    p.finish()
}

fn single(diag: Diagnostic) -> ParseResult {
    ParseResult {
        outcome: ParseOutcome {
            exam: None,
            diagnostics: vec![diag],
        },
        image_lines: Vec::new(),
    }
}

fn check_signature(line: &SourceLine) -> Result<(), Diagnostic> {
    if let Some(("exam-forge", version)) = classify_directive(&line.text) {
        if version == "1" {
            return Ok(());
        }
        if !version.is_empty() && version.bytes().all(|b| b.is_ascii_digit()) {
            let significant = version.trim_start_matches('0');
            if !significant.is_empty() && significant != "1" {
                return Err(Diagnostic::at(
                    Code::E02,
                    line,
                    format!(
                        "This exam was made for a newer version of the format (version \
                         {version}); this app reads version 1. Please update the app"
                    ),
                ));
            }
        }
    }
    Err(Diagnostic::at(
        Code::E01,
        line,
        "This is not an exam-forge file: the first non-blank line must be exactly \
         `@exam-forge 1`",
    ))
}

// ------------------------------------------------------------ builders --

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Zone {
    Header,
    SectionProps,
    QuestionProps,
    Stem,
    Options,
    AfterAnswer,
    Explanation,
    /// Content after a misplaced or repeated directive; ignored silently
    /// until the next directive to avoid follow-up errors.
    Skip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PartKind {
    Stem,
    Options,
    Answer,
    Explanation,
}

impl PartKind {
    fn order(self) -> u8 {
        match self {
            PartKind::Stem => 0,
            PartKind::Options => 1,
            PartKind::Answer => 2,
            PartKind::Explanation => 3,
        }
    }
    fn directive(self) -> &'static str {
        match self {
            PartKind::Stem => "@stem",
            PartKind::Options => "@options",
            PartKind::Answer => "@answer",
            PartKind::Explanation => "@explanation",
        }
    }
}

#[derive(Default)]
struct Header {
    seen: Vec<&'static str>,
    title: Option<String>,
    source: Option<String>,
    language: Option<String>,
    time_limit_minutes: Option<u32>,
    pass_percent: Option<u8>,
    /// Value and line; `Some((None, line))` when the value was invalid.
    question_count: Option<(Option<u32>, SourceLine)>,
    description: Option<String>,
}

struct SectionBuilder {
    section: Section,
    directive: SourceLine,
    seen: Vec<&'static str>,
}

/// A block of lines that follows a part directive.
struct Part {
    directive: SourceLine,
    lines: Vec<SourceLine>,
}

struct QuestionBuilder {
    id: String,
    directive: SourceLine,
    seen: Vec<&'static str>,
    points: u32,
    lo: Option<String>,
    k_level: Option<String>,
    topic: Option<String>,
    stem: Option<Part>,
    options: Option<Part>,
    answer: Option<(SourceLine, String)>,
    explanation: Option<Part>,
    last_order: Option<u8>,
    had_e08: bool,
}

impl QuestionBuilder {
    fn has(&self, kind: PartKind) -> bool {
        match kind {
            PartKind::Stem => self.stem.is_some(),
            PartKind::Options => self.options.is_some(),
            PartKind::Answer => self.answer.is_some(),
            PartKind::Explanation => self.explanation.is_some(),
        }
    }
}

struct Parser {
    signature: SourceLine,
    diags: Vec<Diagnostic>,
    zone: Zone,
    ended: bool,
    header: Header,
    sections: Vec<Section>,
    section: Option<SectionBuilder>,
    question: Option<QuestionBuilder>,
    section_ids: Vec<String>,
    question_ids: Vec<String>,
    question_blocks: usize,
    image_lines: Vec<usize>,
}

impl Parser {
    fn new(signature: SourceLine) -> Self {
        Parser {
            signature,
            diags: Vec::new(),
            zone: Zone::Header,
            ended: false,
            header: Header::default(),
            sections: Vec::new(),
            section: None,
            question: None,
            section_ids: Vec::new(),
            question_ids: Vec::new(),
            question_blocks: 0,
            image_lines: Vec::new(),
        }
    }

    fn err(&mut self, code: Code, line: &SourceLine, message: impl Into<String>) {
        self.diags.push(Diagnostic::at(code, line, message));
    }

    // ------------------------------------------------------------ lines --

    fn line(&mut self, line: &SourceLine) {
        if let Some((name, arg)) = classify_directive(&line.text) {
            self.directive(line, name, arg);
            return;
        }
        match self.zone {
            Zone::Header | Zone::SectionProps | Zone::QuestionProps => {
                if line.is_blank() {
                    return;
                }
                match match_property(&line.text) {
                    Some((key, value)) => self.property(line, key, value),
                    None => self.stray(line),
                }
            }
            Zone::AfterAnswer => {
                if !line.is_blank() {
                    self.err(
                        Code::E19,
                        line,
                        "Unexpected text after `@answer`; only a directive (such as \
                         `@explanation` or `@question`) may follow the answer line",
                    );
                }
            }
            Zone::Stem | Zone::Options | Zone::Explanation => {
                if let Some(part) = self.current_part() {
                    part.lines.push(line.clone());
                }
            }
            Zone::Skip => {}
        }
    }

    fn stray(&mut self, line: &SourceLine) {
        let place = match self.zone {
            Zone::Header => "in the file header",
            Zone::SectionProps => "after the `@section` properties",
            _ => "between the question properties and `@stem`",
        };
        self.err(
            Code::E19,
            line,
            format!("Unexpected text {place}; only `key: value` properties are allowed here"),
        );
    }

    fn current_part(&mut self) -> Option<&mut Part> {
        let q = self.question.as_mut()?;
        match self.zone {
            Zone::Stem => q.stem.as_mut(),
            Zone::Options => q.options.as_mut(),
            Zone::Explanation => q.explanation.as_mut(),
            _ => None,
        }
    }

    // ------------------------------------------------------- directives --

    fn directive(&mut self, line: &SourceLine, name: &str, arg: &str) {
        match name {
            "exam-forge" => self.err(
                Code::E06,
                line,
                "Only the first line may be `@exam-forge`; this second signature line is ignored",
            ),
            "end-exam" if arg.is_empty() => self.ended = true,
            "section" => {
                self.close_question();
                self.close_section();
                self.start_section(line, arg);
            }
            "question" => {
                self.close_question();
                self.start_question(line, arg);
            }
            "answer" => self.part(line, PartKind::Answer, arg),
            "stem" | "options" | "explanation" | "end-exam" if !arg.is_empty() => {
                self.err(
                    Code::E06,
                    line,
                    format!("`@{name}` takes no argument; write it alone on its line"),
                );
            }
            "stem" => self.part(line, PartKind::Stem, arg),
            "options" => self.part(line, PartKind::Options, arg),
            "explanation" => self.part(line, PartKind::Explanation, arg),
            _ => {
                let hint = if name.chars().any(|c| c.is_ascii_uppercase()) {
                    " (directives are lowercase)"
                } else {
                    ""
                };
                self.err(
                    Code::E06,
                    line,
                    format!(
                        "Unknown directive `@{name}`{hint}. If the line should start with a \
                         literal `@`, write `\\@`"
                    ),
                );
            }
        }
    }

    fn part(&mut self, line: &SourceLine, kind: PartKind, arg: &str) {
        let Some(q) = self.question.as_mut() else {
            self.err(
                Code::E08,
                line,
                format!(
                    "`{}` must be inside a question (after a `@question` line)",
                    kind.directive()
                ),
            );
            self.zone = Zone::Skip;
            return;
        };
        if q.has(kind) {
            q.had_e08 = true;
            let msg = format!("Question {} has more than one `{}`", q.id, kind.directive());
            self.err(Code::E08, line, msg);
            self.zone = Zone::Skip;
            return;
        }
        let order = kind.order();
        if q.last_order.is_some_and(|last| order < last) {
            q.had_e08 = true;
            let msg = format!(
                "`{}` is out of order in question {}; the order is `@stem`, `@options`, \
                 `@answer`, then optional `@explanation`",
                kind.directive(),
                q.id
            );
            self.diags.push(Diagnostic::at(Code::E08, line, msg));
        }
        q.last_order = Some(q.last_order.map_or(order, |last| last.max(order)));
        let part = Part {
            directive: line.clone(),
            lines: Vec::new(),
        };
        self.zone = match kind {
            PartKind::Stem => {
                q.stem = Some(part);
                Zone::Stem
            }
            PartKind::Options => {
                q.options = Some(part);
                Zone::Options
            }
            PartKind::Explanation => {
                q.explanation = Some(part);
                Zone::Explanation
            }
            PartKind::Answer => {
                q.answer = Some((line.clone(), arg.to_string()));
                Zone::AfterAnswer
            }
        };
    }

    // ------------------------------------------------------- properties --

    fn property(&mut self, line: &SourceLine, key: &str, value: &str) {
        let allowed: &[&'static str] = match self.zone {
            Zone::Header => &[
                "title",
                "source",
                "language",
                "time_limit_minutes",
                "pass_percent",
                "question_count",
                "description",
            ],
            Zone::SectionProps => &["title"],
            _ => &["points", "lo", "k_level", "topic"],
        };
        let Some(key) = allowed.iter().copied().find(|k| *k == key) else {
            self.diags.push(Diagnostic::at(
                Code::W01,
                line,
                format!("Unknown property `{key}` is ignored"),
            ));
            return;
        };
        let seen = match self.zone {
            Zone::Header => Some(&mut self.header.seen),
            Zone::SectionProps => self.section.as_mut().map(|s| &mut s.seen),
            _ => self.question.as_mut().map(|q| &mut q.seen),
        };
        if let Some(seen) = seen {
            if seen.contains(&key) {
                self.err(
                    Code::E12,
                    line,
                    format!("Property `{key}` is given more than once; the first value is used"),
                );
                return;
            }
            seen.push(key);
        }
        let text = (!value.is_empty()).then(|| value.to_string());
        match (self.zone, key) {
            (Zone::Header, "title") => {
                if value.chars().count() > MAX_TITLE_CHARS {
                    self.err(
                        Code::E12,
                        line,
                        format!("`title` is longer than {MAX_TITLE_CHARS} characters"),
                    );
                }
                self.header.title = text;
            }
            (Zone::Header, "source") => self.header.source = text,
            (Zone::Header, "language") => self.header.language = text,
            (Zone::Header, "description") => self.header.description = text,
            (Zone::Header, "time_limit_minutes") => {
                self.header.time_limit_minutes =
                    self.positive_int(line, key, value, "a whole number of minutes, at least 1");
            }
            (Zone::Header, "pass_percent") => {
                let v = parse_u32(value).filter(|v| (1..=100).contains(v));
                if v.is_none() {
                    self.err(
                        Code::E12,
                        line,
                        format!(
                            "Invalid `pass_percent` value `{value}`; use a whole number from 1 to 100"
                        ),
                    );
                }
                self.header.pass_percent = v.and_then(|v| u8::try_from(v).ok());
            }
            (Zone::Header, "question_count") => {
                if value.is_empty() {
                    // Treated as missing: E04 at the end.
                    return;
                }
                let v = parse_u32(value);
                if v.is_none() {
                    self.err(
                        Code::E12,
                        line,
                        format!(
                            "Invalid `question_count` value `{value}`; use a whole number such as 40"
                        ),
                    );
                }
                self.header.question_count = Some((v, line.clone()));
            }
            (Zone::SectionProps, "title") => {
                if let Some(s) = self.section.as_mut() {
                    s.section.title = text;
                }
            }
            (_, "points") => {
                let v = self.positive_int(line, key, value, "a whole number, at least 1");
                if let (Some(q), Some(v)) = (self.question.as_mut(), v) {
                    q.points = v;
                }
            }
            (_, "lo") => {
                if let Some(q) = self.question.as_mut() {
                    q.lo = text;
                }
            }
            (_, "k_level") => {
                if let Some(q) = self.question.as_mut() {
                    q.k_level = text;
                }
            }
            (_, "topic") => {
                if let Some(q) = self.question.as_mut() {
                    q.topic = text;
                }
            }
            _ => {}
        }
    }

    fn positive_int(
        &mut self,
        line: &SourceLine,
        key: &str,
        value: &str,
        hint: &str,
    ) -> Option<u32> {
        let v = parse_u32(value).filter(|v| *v >= 1);
        if v.is_none() {
            self.err(
                Code::E12,
                line,
                format!("Invalid `{key}` value `{value}`; use {hint}"),
            );
        }
        v
    }

    // --------------------------------------------------------- sections --

    fn start_section(&mut self, line: &SourceLine, id: &str) {
        if let Some(problem) = id_problem(id, |c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'
        }) {
            self.err(
                Code::E07,
                line,
                format!(
                    "Invalid section ID `{id}`: {problem}; use lowercase letters a-z, digits and `-`"
                ),
            );
        } else if self.section_ids.iter().any(|s| s == id) {
            let msg = if id == "main" && self.sections.iter().any(|s| s.implicit) {
                "Duplicate section ID `main`: questions before the first `@section` already \
                 form the section `main`"
                    .to_string()
            } else {
                format!("Duplicate section ID `{id}`")
            };
            self.err(Code::E07, line, msg);
        } else {
            self.section_ids.push(id.to_string());
        }
        self.section = Some(SectionBuilder {
            section: Section {
                id: id.to_string(),
                title: None,
                implicit: false,
                line: line.number,
                questions: Vec::new(),
            },
            directive: line.clone(),
            seen: Vec::new(),
        });
        self.zone = Zone::SectionProps;
    }

    fn close_section(&mut self) {
        let Some(b) = self.section.take() else {
            return;
        };
        if !b.section.implicit {
            if b.section.title.is_none() {
                self.err(
                    Code::E04,
                    &b.directive,
                    format!(
                        "Section `{}` is missing its `title:` property",
                        b.section.id
                    ),
                );
            }
            if b.section.questions.is_empty() {
                self.err(
                    Code::W04,
                    &b.directive,
                    format!("Section `{}` has no questions", b.section.id),
                );
            }
        }
        self.sections.push(b.section);
    }

    // -------------------------------------------------------- questions --

    fn start_question(&mut self, line: &SourceLine, id: &str) {
        self.question_blocks += 1;
        if let Some(problem) = id_problem(id, |c| c.is_ascii_alphanumeric() || c == '-') {
            self.err(
                Code::E07,
                line,
                format!(
                    "Invalid question ID `{id}`: {problem}; use letters A-Z/a-z, digits and `-`"
                ),
            );
        } else if self.question_ids.iter().any(|q| q == id) {
            self.err(Code::E07, line, format!("Duplicate question ID `{id}`"));
        } else if let Some(other) = self
            .question_ids
            .iter()
            .find(|q| q.eq_ignore_ascii_case(id))
        {
            let msg = format!(
                "Question ID `{id}` differs from `{other}` only in case; IDs must differ in more \
                 than case because image names use the lowercased ID"
            );
            self.err(Code::E07, line, msg);
        } else {
            self.question_ids.push(id.to_string());
        }

        if self.section.is_none() {
            // Questions before the first `@section` form the implicit `main`.
            self.section_ids.push("main".to_string());
            self.section = Some(SectionBuilder {
                section: Section {
                    id: "main".to_string(),
                    title: None,
                    implicit: true,
                    line: line.number,
                    questions: Vec::new(),
                },
                directive: line.clone(),
                seen: Vec::new(),
            });
        }

        self.question = Some(QuestionBuilder {
            id: id.to_string(),
            directive: line.clone(),
            seen: Vec::new(),
            points: 1,
            lo: None,
            k_level: None,
            topic: None,
            stem: None,
            options: None,
            answer: None,
            explanation: None,
            last_order: None,
            had_e08: false,
        });
        self.zone = Zone::QuestionProps;
    }

    fn close_question(&mut self) {
        let Some(mut q) = self.question.take() else {
            return;
        };

        let missing: Vec<&str> = [PartKind::Stem, PartKind::Options, PartKind::Answer]
            .into_iter()
            .filter(|k| !q.has(*k))
            .map(PartKind::directive)
            .collect();
        if !missing.is_empty() {
            q.had_e08 = true;
            let msg = format!("Question {} is missing {}", q.id, join_list(&missing));
            self.err(Code::E08, &q.directive, msg);
        }

        let stem = match &q.stem {
            Some(part) => {
                if part.lines.iter().all(SourceLine::is_blank) {
                    let msg = format!("Question {} has an empty `@stem`", q.id);
                    self.err(Code::E09, &part.directive, msg);
                }
                parse_content(&part.lines, &mut self.diags)
            }
            None => Content::default(),
        };

        let options = match &q.options {
            Some(part) => parse_options(part, &mut self.diags),
            None => Vec::new(),
        };
        let letters: Vec<char> = options.iter().map(|o| o.letter).collect();

        let answer = match &q.answer {
            Some((line, arg)) => {
                let check_options = q.options.is_some()
                    && !q.had_e08
                    && (MIN_OPTIONS..=MAX_OPTIONS).contains(&options.len());
                check_answer(
                    line,
                    arg,
                    check_options.then_some(letters.as_slice()),
                    &mut self.diags,
                )
            }
            None => Vec::new(),
        };

        let explanation = q.explanation.as_ref().and_then(|part| {
            let known = q.options.is_some().then_some(letters.as_slice());
            let e = parse_explanation(&part.lines, known, &mut self.diags);
            (!e.parts.is_empty()).then_some(e)
        });

        self.collect_images(&stem, explanation.as_ref());

        let question = Question {
            id: q.id,
            line: q.directive.number,
            points: q.points,
            lo: q.lo,
            k_level: q.k_level,
            topic: q.topic,
            stem,
            options,
            answer,
            explanation,
        };
        if let Some(section) = self.section.as_mut() {
            section.section.questions.push(question);
        }
    }

    fn collect_images(&mut self, stem: &Content, explanation: Option<&Explanation>) {
        for block in &stem.blocks {
            if let Block::Image(img) = block {
                self.image_lines.push(img.line);
            }
        }
        if let Some(e) = explanation {
            for part in &e.parts {
                if let ExplanationPart::Content(Block::Image(img)) = part {
                    self.image_lines.push(img.line);
                }
            }
        }
    }

    // ----------------------------------------------------------- finish --

    fn finish(mut self) -> ParseResult {
        self.close_question();
        self.close_section();

        if !self.ended {
            self.diags.push(Diagnostic::file(
                Code::E03,
                "The file has no `@end-exam` line; it was probably cut off. Make sure the \
                 whole exam was copied and that it ends with `@end-exam`",
            ));
        }

        if self.header.title.is_none() {
            let sig = self.signature.clone();
            self.err(
                Code::E04,
                &sig,
                "The header is missing the required `title:` property",
            );
        }
        match &self.header.question_count {
            None => {
                let sig = self.signature.clone();
                self.err(
                    Code::E04,
                    &sig,
                    "The header is missing the required `question_count:` property",
                );
            }
            Some((Some(count), line)) => {
                let found = self.question_blocks;
                if usize::try_from(*count).ok() != Some(found) {
                    let line = line.clone();
                    self.err(
                        Code::E05,
                        &line,
                        format!(
                            "`question_count` is {count} but the file contains {found} \
                             `@question` blocks"
                        ),
                    );
                }
            }
            Some((None, _)) => {}
        }

        sort_diagnostics(&mut self.diags);
        let has_errors = self.diags.iter().any(Diagnostic::is_error);
        let exam = if has_errors {
            None
        } else {
            let h = self.header;
            Some(Exam {
                title: h.title.unwrap_or_default(),
                source: h.source,
                language: h.language,
                time_limit_minutes: h.time_limit_minutes,
                pass_percent: h.pass_percent,
                question_count: h.question_count.and_then(|(v, _)| v).unwrap_or_default(),
                description: h.description,
                sections: self.sections,
            })
        };
        ParseResult {
            outcome: ParseOutcome {
                exam,
                diagnostics: self.diags,
            },
            image_lines: self.image_lines,
        }
    }
}

// ------------------------------------------------------------- helpers --

/// Digits only, fits in `u32`.
fn parse_u32(value: &str) -> Option<u32> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

fn id_problem(id: &str, allowed: impl Fn(char) -> bool) -> Option<&'static str> {
    if id.is_empty() {
        Some("the ID is missing")
    } else if !id.chars().all(allowed) {
        Some("it contains characters that are not allowed")
    } else {
        None
    }
}

fn join_list(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => format!("`{one}`"),
        [init @ .., last] => {
            let head: Vec<String> = init.iter().map(|s| format!("`{s}`")).collect();
            format!("{} and `{last}`", head.join(", "))
        }
    }
}

/// `x) text` with `x` in `a`–`z`. Returns the letter and the raw text after
/// `)` (`None` for text if the line is exactly `x)`).
fn option_line(text: &str) -> Option<(char, &str)> {
    let mut chars = text.chars();
    let letter = chars.next()?;
    if !letter.is_ascii_lowercase() {
        return None;
    }
    let rest = chars.as_str().strip_prefix(')')?;
    if rest.is_empty() {
        return Some((letter, ""));
    }
    let text = rest.strip_prefix(' ')?;
    Some((letter, text))
}

fn parse_options(part: &Part, diags: &mut Vec<Diagnostic>) -> Vec<AnswerOption> {
    // (letter, joined raw text, line number)
    let mut raw: Vec<(char, String, usize)> = Vec::new();
    for line in &part.lines {
        if line.is_blank() {
            continue;
        }
        let text = line.text.trim_end();
        if let Some((letter, rest)) = option_line(text) {
            let expected = raw.last().map_or('a', |(prev, _, _)| {
                char::from((*prev as u8).wrapping_add(1))
            });
            if letter != expected {
                diags.push(Diagnostic::at(
                    Code::E10,
                    line,
                    format!(
                        "Option letters must run a, b, c, ... without gaps; expected `{expected})` \
                         but found `{letter})`"
                    ),
                ));
            }
            let rest = rest.trim();
            if rest.is_empty() {
                diags.push(Diagnostic::at(
                    Code::E10,
                    line,
                    format!("Option `{letter})` has no text"),
                ));
            }
            warn_inline_image(line, rest, diags);
            raw.push((letter, rest.to_string(), line.number));
        } else if text.starts_with("  ") {
            match raw.last_mut() {
                Some((_, joined, _)) => {
                    warn_inline_image(line, text, diags);
                    if !joined.is_empty() {
                        joined.push(' ');
                    }
                    joined.push_str(text.trim());
                }
                None => diags.push(Diagnostic::at(
                    Code::E10,
                    line,
                    "Indented continuation line before the first option",
                )),
            }
        } else {
            diags.push(Diagnostic::at(
                Code::E10,
                line,
                "Not an option line: write `a) text`, or indent a continuation line by at least \
                 two spaces",
            ));
        }
    }
    if raw.len() < MIN_OPTIONS || raw.len() > MAX_OPTIONS {
        diags.push(Diagnostic::at(
            Code::E10,
            &part.directive,
            format!(
                "A question needs {MIN_OPTIONS} to {MAX_OPTIONS} options; this one has {}",
                raw.len()
            ),
        ));
    }
    raw.into_iter()
        .map(|(letter, text, line)| AnswerOption {
            letter,
            text: parse_inline(&text),
            line,
        })
        .collect()
}

/// Checks the `@answer` argument. `options` is `None` when the
/// answer-vs-options checks must be skipped (the question already has an
/// E08 or an invalid number of options).
fn check_answer(
    line: &SourceLine,
    arg: &str,
    options: Option<&[char]>,
    diags: &mut Vec<Diagnostic>,
) -> Vec<char> {
    let mut fail = |msg: String| {
        diags.push(Diagnostic::at(Code::E11, line, msg));
        Vec::new()
    };
    if arg.is_empty() {
        return fail(
            "`@answer` is empty; write the correct letter(s), for example `@answer b`".into(),
        );
    }
    let mut letters: Vec<char> = Vec::new();
    for piece in arg.split(',') {
        let piece = piece.trim();
        let mut chars = piece.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) if ('a'..='j').contains(&c) => letters.push(c),
            _ => {
                return fail(format!(
                    "Invalid answer `{arg}`; use lowercase letters a-j separated by commas, \
                     for example `@answer a, e`"
                ));
            }
        }
    }
    let mut sorted = letters.clone();
    sorted.sort_unstable();
    if let Some(w) = sorted.windows(2).find(|w| w.first() == w.get(1)) {
        let dup = w.first().copied().unwrap_or_default();
        return fail(format!("Answer letter `{dup}` is given more than once"));
    }
    if let Some(known) = options {
        if let Some(bad) = letters.iter().find(|c| !known.contains(c)) {
            return fail(format!("Answer letter `{bad}` is not one of the options"));
        }
        if sorted.len() >= known.len() {
            return fail(
                "The answer selects every option; at least one option must be wrong".into(),
            );
        }
    }
    sorted
}

#[cfg(test)]
mod tests {
    use crate::diagnostic::Code;
    use crate::model::{Block, ExplanationPart};
    use crate::parse_eff;

    fn codes(text: &str) -> Vec<(Code, Option<usize>)> {
        parse_eff(text)
            .diagnostics
            .iter()
            .map(|d| (d.code, d.line))
            .collect()
    }

    const HEAD: &str = "@exam-forge 1\ntitle: T\nquestion_count: 1\n";

    /// One valid question; lines 4-11.
    const Q: &str = "@question 1\n@stem\nWhat?\n@options\na) Yes\nb) No\n@answer a\n";

    fn exam(body: &str) -> String {
        format!("{HEAD}{body}@end-exam\n")
    }

    #[test]
    fn minimal_is_ok() {
        let out = parse_eff(&exam(Q));
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        let exam = out.exam.unwrap();
        assert_eq!(exam.title, "T");
        assert_eq!(exam.sections.len(), 1);
        assert!(exam.sections[0].implicit);
        assert_eq!(exam.sections[0].id, "main");
        assert_eq!(exam.sections[0].line, 4);
        let q = exam.questions().next().unwrap();
        assert_eq!(q.points, 1);
        assert_eq!(q.answer, vec!['a']);
        assert_eq!(q.select_count(), 1);
    }

    #[test]
    fn bom_and_crlf_match_lf() {
        let lf = exam(Q);
        let crlf = format!("\u{feff}{}", lf.replace('\n', "\r\n"));
        let a = parse_eff(&lf);
        let b = parse_eff(&crlf);
        assert_eq!(a, b);
        assert!(b.is_ok());
    }

    #[test]
    fn e01_signature() {
        assert_eq!(codes("hello\n@exam-forge 1"), vec![(Code::E01, Some(1))]);
        assert_eq!(codes("\n\n@exam-forge 0\n"), vec![(Code::E01, Some(3))]);
        assert_eq!(codes("@exam-forge x"), vec![(Code::E01, Some(1))]);
        assert_eq!(codes("@exam-forge 01"), vec![(Code::E01, Some(1))]);
        assert_eq!(codes("@exam-forge"), vec![(Code::E01, Some(1))]);
        assert_eq!(codes(" @exam-forge 1"), vec![(Code::E01, Some(1))]);
        assert_eq!(codes(""), vec![(Code::E01, None)]);
    }

    #[test]
    fn e02_newer_version_only() {
        assert_eq!(
            codes("@exam-forge 2\ngarbage\n@bogus"),
            vec![(Code::E02, Some(1))]
        );
        assert_eq!(
            codes("@exam-forge 99999999999999999999999"),
            vec![(Code::E02, Some(1))]
        );
        assert_eq!(codes("@exam-forge\t1  \n"), {
            // A valid signature with tab and trailing spaces: other errors follow.
            vec![
                (Code::E04, Some(1)),
                (Code::E04, Some(1)),
                (Code::E03, None),
            ]
        });
    }

    #[test]
    fn e03_missing_end() {
        let text = format!("{HEAD}{Q}");
        assert_eq!(codes(&text), vec![(Code::E03, None)]);
        // `@end-exam foo` is not an end line.
        let text = format!("{HEAD}{Q}@end-exam foo\n");
        assert_eq!(codes(&text), vec![(Code::E06, Some(11)), (Code::E03, None)]);
    }

    #[test]
    fn e04_missing_required() {
        assert_eq!(
            codes(&format!(
                "@exam-forge 1\ntitle:\nquestion_count: 1\n{Q}@end-exam"
            )),
            vec![(Code::E04, Some(1))]
        );
        assert_eq!(
            codes(&format!("@exam-forge 1\ntitle: T\n{Q}@end-exam")),
            vec![(Code::E04, Some(1))]
        );
        assert_eq!(
            codes(&exam(&format!("@section s\n{Q}"))),
            vec![(Code::E04, Some(4))]
        );
    }

    #[test]
    fn e05_count_mismatch() {
        assert_eq!(
            codes(&format!(
                "@exam-forge 1\ntitle: T\nquestion_count: 2\n{Q}@end-exam"
            )),
            vec![(Code::E05, Some(3))]
        );
    }

    #[test]
    fn zero_questions_is_ok() {
        let out = parse_eff("@exam-forge 1\ntitle: T\nquestion_count: 0\n@end-exam");
        assert!(out.diagnostics.is_empty());
        assert_eq!(out.exam.unwrap().sections.len(), 0);
    }

    #[test]
    fn e06_unknown_directive() {
        let text = exam(
            "@question 1\n@Stem\n@stem\nWhat?\n@note here\n@options\na) Yes\nb) No\n@answer a\n\
             @exam-forge 1\n",
        );
        assert_eq!(
            codes(&text),
            vec![
                (Code::E06, Some(5)),
                (Code::E06, Some(8)),
                (Code::E06, Some(13))
            ]
        );
        let text = exam("@question 1\n@stem x\n@stem\nWhat?\n@options\na) Yes\nb) No\n@answer a\n");
        assert_eq!(codes(&text), vec![(Code::E06, Some(5))]);
    }

    #[test]
    fn e07_ids() {
        let text = format!(
            "@exam-forge 1\ntitle: T\nquestion_count: 4\n{Q}{}{}{}@end-exam",
            Q,
            Q.replace(" 1", " q_1"),
            Q.replace(" 1", "")
        );
        assert_eq!(
            codes(&text),
            vec![
                (Code::E07, Some(11)),
                (Code::E07, Some(18)),
                (Code::E07, Some(25))
            ]
        );
        let text = format!(
            "@exam-forge 1\ntitle: T\nquestion_count: 2\n{}{}@end-exam",
            Q.replace(" 1", " a1"),
            Q.replace(" 1", " A1")
        );
        assert_eq!(codes(&text), vec![(Code::E07, Some(11))]);
    }

    #[test]
    fn section_main_rules() {
        // Explicit `@section main` before any question is an ordinary section.
        let out = parse_eff(&exam(&format!("@section main\ntitle: Main\n{Q}")));
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        let exam_ = out.exam.unwrap();
        assert!(!exam_.sections[0].implicit);
        assert_eq!(exam_.sections[0].title.as_deref(), Some("Main"));

        // After implicit-main questions it is a duplicate.
        let text = exam(&format!("{Q}@section main\ntitle: Main\n"));
        assert_eq!(
            codes(&text),
            vec![(Code::E07, Some(11)), (Code::W04, Some(11))]
        );

        // Bad section IDs and duplicates.
        let text = exam(&format!(
            "@section Big\ntitle: x\n{Q}@section big\ntitle: y\n@section big\ntitle: z\n@section\ntitle: w\n"
        ));
        assert_eq!(
            codes(&text),
            vec![
                (Code::E07, Some(4)),
                (Code::W04, Some(13)),
                (Code::E07, Some(15)),
                (Code::W04, Some(15)),
                (Code::E07, Some(17)),
                (Code::W04, Some(17)),
            ]
        );
    }

    #[test]
    fn e08_structure() {
        // Missing @answer: reported on the @question line.
        let text = exam("@question 1\n@stem\nWhat?\n@options\na) Yes\nb) No\n");
        assert_eq!(codes(&text), vec![(Code::E08, Some(4))]);
        // @options before @stem: reported on the late @stem.
        let text = exam("@question 1\n@options\na) Yes\nb) No\n@stem\nWhat?\n@answer a\n");
        assert_eq!(codes(&text), vec![(Code::E08, Some(8))]);
        // Repeated @stem.
        let text =
            exam("@question 1\n@stem\nWhat?\n@stem\nAgain\n@options\na) Yes\nb) No\n@answer a\n");
        assert_eq!(codes(&text), vec![(Code::E08, Some(7))]);
        // Part directive outside a question.
        let text = format!("{HEAD}@stem\ntext\n{Q}@end-exam");
        assert_eq!(codes(&text), vec![(Code::E08, Some(4))]);
        // Explanation before answer.
        let text = exam(
            "@question 1\n@stem\nWhat?\n@options\na) Yes\nb) No\n@explanation\nWhy\n@answer a\n",
        );
        assert_eq!(codes(&text), vec![(Code::E08, Some(12))]);
    }

    #[test]
    fn e09_empty_stem() {
        let text = exam("@question 1\n@stem\n\n  \n@options\na) Yes\nb) No\n@answer a\n");
        assert_eq!(codes(&text), vec![(Code::E09, Some(5))]);
    }

    #[test]
    fn e10_options() {
        let body = |opts: &str| {
            exam(&format!(
                "@question 1\n@stem\nWhat?\n@options\n{opts}@answer a\n"
            ))
        };
        // Too few: no E11 cascade for "selects every option".
        assert_eq!(codes(&body("a) Only\n")), vec![(Code::E10, Some(7))]);
        assert_eq!(codes(&body("a) A\nc) C\n")), vec![(Code::E10, Some(9))]);
        assert_eq!(codes(&body("a) A\nb)\n")), vec![(Code::E10, Some(9))]);
        assert_eq!(
            codes(&body("a) A\nb) B\nstray\n")),
            vec![(Code::E10, Some(10))]
        );
        assert_eq!(
            codes(&body("  early\na) A\nb) B\n")),
            vec![(Code::E10, Some(8))]
        );
        assert_eq!(
            codes(&body("a) A\n\tcont\nb) B\n")),
            vec![(Code::E10, Some(9))]
        );
        assert_eq!(
            codes(&body("a) A\nb) B\nc)C\n")),
            vec![(Code::E10, Some(10))]
        );
        let eleven: String = ('a'..='k').map(|c| format!("{c}) x\n")).collect();
        assert_eq!(codes(&body(&eleven)), vec![(Code::E10, Some(7))]);
        // Continuations and blank lines are fine.
        let out = parse_eff(&body("a)  First\n  continued\n\nb) B\n"));
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        let q = out.exam.unwrap().questions().next().unwrap().clone();
        assert_eq!(q.options[0].text[0].text, "First continued");
    }

    #[test]
    fn e11_answer() {
        let body = |ans: &str| {
            exam(&format!(
                "@question 1\n@stem\nWhat?\n@options\na) A\nb) B\nc) C\n@answer{ans}\n"
            ))
        };
        for bad in [
            "", " A", " a,", " a b", " d", " a, a", " a,b,c", " ab", " ,a",
        ] {
            assert_eq!(
                codes(&body(bad)),
                vec![(Code::E11, Some(11))],
                "answer {bad:?}"
            );
        }
        let out = parse_eff(&body(" c ,a"));
        assert!(out.is_ok());
        assert_eq!(
            out.exam.unwrap().questions().next().unwrap().answer,
            vec!['a', 'c']
        );
    }

    #[test]
    fn e12_values() {
        let text = format!(
            "@exam-forge 1\ntitle: {}\ntime_limit_minutes: 0\npass_percent: 150\nquestion_count: x\n\
             @question 1\npoints: zero\n@stem\nQ\n@options\na) A\nb) B\n@answer a\n@end-exam",
            "x".repeat(201)
        );
        assert_eq!(
            codes(&text),
            vec![
                (Code::E12, Some(2)),
                (Code::E12, Some(3)),
                (Code::E12, Some(4)),
                (Code::E12, Some(5)),
                (Code::E12, Some(7)),
            ]
        );
        // Duplicate key, empty numeric value, u32 overflow.
        let text = "@exam-forge 1\ntitle: T\ntitle: U\npass_percent:\nquestion_count: 1\n\
                    time_limit_minutes: 99999999999\n@question 1\n@stem\nQ\n@options\na) A\nb) B\n@answer a\n@end-exam";
        assert_eq!(
            codes(text),
            vec![
                (Code::E12, Some(3)),
                (Code::E12, Some(4)),
                (Code::E12, Some(6))
            ]
        );
    }

    #[test]
    fn e14_e15_e16_in_stem() {
        let text = exam(
            "@question 1\n@stem\n| a |\n![](images/x.png)\n![d](x.gif)\n@options\na) A\nb) B\n@answer a\n",
        );
        assert_eq!(
            codes(&text),
            vec![
                (Code::E14, Some(6)),
                (Code::E16, Some(7)),
                (Code::E15, Some(8))
            ]
        );
    }

    #[test]
    fn e19_stray_text() {
        let text = "@exam-forge 1\ntitle: T\nstray\nquestion_count: 1\n@section s\ntitle: S\nmore\n\
             @question 1\nlo: x\nTitle: no\n@stem\nQ\n@options\na) A\nb) B\n@answer a\n\
             key: v\n\nWhy\n@explanation\nok\n@end-exam";
        assert_eq!(
            codes(text),
            vec![
                (Code::E19, Some(3)),
                (Code::E19, Some(7)),
                (Code::E19, Some(10)),
                (Code::E19, Some(17)),
                (Code::E19, Some(19)),
            ]
        );
    }

    #[test]
    fn w01_unknown_keys() {
        let text = "@exam-forge 1\ntitle: T\nauthor: me\nquestion_count: 1\n@section s\ntitle: S\ncolor: red\n\
             @question 1\ndifficulty: hard\n@stem\nQ\n@options\na) A\nb) B\n@answer a\n@end-exam";
        let out = parse_eff(text);
        assert!(out.is_ok());
        assert_eq!(
            out.diagnostics
                .iter()
                .map(|d| (d.code, d.line))
                .collect::<Vec<_>>(),
            vec![
                (Code::W01, Some(3)),
                (Code::W01, Some(7)),
                (Code::W01, Some(9))
            ]
        );
    }

    #[test]
    fn w04_w05_w07() {
        let text = format!(
            "{HEAD}@section empty\ntitle: E\n@section s\ntitle: S\n@question 1\n@stem\nQ\n@options\n\
             a) A\nb) B\n@answer a\n@explanation\na) ok\nf) no such option\n@end-exam\n\nafter\nmore\n"
        );
        let out = parse_eff(&text);
        assert!(out.is_ok(), "{:?}", out.diagnostics);
        assert_eq!(
            out.diagnostics
                .iter()
                .map(|d| (d.code, d.line))
                .collect::<Vec<_>>(),
            vec![
                (Code::W04, Some(4)),
                (Code::W05, Some(17)),
                (Code::W07, Some(20))
            ]
        );
    }

    #[test]
    fn content_lines_may_look_like_properties() {
        let text = exam(
            "@question 1\n@stem\nnote: x\nTC1: a\n@options\na) A\nb) B\n@answer a\n@explanation\n\
             Thus:\nkey: v\n",
        );
        let out = parse_eff(&text);
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        let exam_ = out.exam.unwrap();
        let q = exam_.questions().next().unwrap();
        assert!(matches!(&q.stem.blocks[0], Block::Paragraph { lines } if lines.len() == 2));
        assert!(matches!(
            &q.explanation.as_ref().unwrap().parts[0],
            ExplanationPart::Content(Block::Paragraph { lines }) if lines.len() == 2
        ));
    }

    #[test]
    fn first_end_exam_wins() {
        let text = format!("{HEAD}{Q}@end-exam\n@end-exam\n");
        assert_eq!(codes(&text), vec![(Code::W07, Some(12))]);
    }
}
