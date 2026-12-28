//! Extracting an exam from a pasted AI reply (TEMPLATE_SPEC §2.1).
//!
//! The steps below are numbered as in the spec. Lines keep the numbers they
//! have in the pasted text, so diagnostics point at what the user pasted.

use std::collections::HashSet;

use crate::diagnostic::{Code, Diagnostic, sort_diagnostics};
use crate::lines::{SourceLine, classify_directive, split_lines};
use crate::load::MAX_FILE_BYTES;
use crate::{ParseOutcome, parse_lines};

/// The result of reading a pasted reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasteOutcome {
    /// The exam and every diagnostic. Line numbers refer to the pasted text.
    pub outcome: ParseOutcome,
    /// The extracted EFF text, without chat text and discarded copies. This
    /// is what should be stored when the outcome has no errors.
    pub eff_text: String,
}

/// Extracts the exam from an AI's whole reply (or several replies pasted one
/// after another) and parses it.
pub fn parse_pasted(text: &str) -> PasteOutcome {
    if u64::try_from(text.len()).map_or(true, |len| len > MAX_FILE_BYTES) {
        return rejected(format!(
            "The pasted text is larger than {} MB",
            MAX_FILE_BYTES / (1024 * 1024)
        ));
    }
    if text.trim_start_matches('\u{feff}').trim().is_empty() {
        return rejected("The pasted text is empty".to_string());
    }

    let mut notices = Vec::new();
    let segments = split_segments(split_lines(text)); // steps 1 to 3
    let segments = drop_partial_directives(segments, &mut notices); // step 3
    let segments = split_at_repeats(segments); // step 4
    let segments = trim_to_exam(segments); // step 5
    let segments = recover_cut_offs(segments, &mut notices); // step 6

    let lines: Vec<SourceLine> = segments.into_iter().flatten().collect();
    let mut outcome = parse_lines(&lines); // step 7
    outcome.diagnostics.append(&mut notices);
    sort_diagnostics(&mut outcome.diagnostics);

    let mut eff_text = String::new();
    for line in &lines {
        eff_text.push_str(&line.text);
        eff_text.push('\n');
    }
    PasteOutcome { outcome, eff_text }
}

type Segment = Vec<SourceLine>;

fn rejected(message: String) -> PasteOutcome {
    PasteOutcome {
        outcome: ParseOutcome {
            exam: None,
            diagnostics: vec![Diagnostic::file(Code::E17, message)],
        },
        eff_text: String::new(),
    }
}

/// If the line is a fence line, returns its info string (empty for a bare
/// fence).
fn fence_info(text: &str) -> Option<&str> {
    text.starts_with("```")
        .then(|| text.trim_start_matches('`').trim())
}

fn is_signature(line: &SourceLine) -> bool {
    matches!(classify_directive(&line.text), Some(("exam-forge", arg)) if !arg.is_empty())
}

fn is_end(line: &SourceLine) -> bool {
    classify_directive(&line.text) == Some(("end-exam", ""))
}

/// The kind and ID of a line that starts a `@question` or `@section` block.
fn block_id(line: &SourceLine) -> Option<(&str, &str)> {
    classify_directive(&line.text)
        .filter(|(name, id)| matches!(*name, "question" | "section") && !id.is_empty())
}

/// Steps 1 to 3: the lines inside code fences, one segment per fenced part,
/// or all lines as one segment when no fenced part holds a signature.
fn split_segments(lines: Vec<SourceLine>) -> Vec<Segment> {
    // For each line, whether the next non-blank line is a directive.
    let mut directive_follows = vec![false; lines.len()];
    let mut next_is_directive = false;
    for (follows, line) in directive_follows.iter_mut().zip(&lines).rev() {
        *follows = next_is_directive;
        if !line.is_blank() {
            next_is_directive = line.text.starts_with('@');
        }
    }

    let mut segments: Vec<Segment> = Vec::new();
    let mut open: Option<Segment> = None;
    for (line, follows) in lines.iter().zip(directive_follows) {
        match fence_info(&line.text) {
            Some(info) => {
                let was_open = open.is_some();
                segments.extend(open.take());
                if !info.is_empty() || follows || !was_open {
                    open = Some(Vec::new());
                }
            }
            None => {
                if let Some(segment) = &mut open {
                    segment.push(line.clone());
                }
            }
        }
    }
    segments.extend(open);

    if segments.iter().flatten().any(is_signature) {
        segments
    } else {
        vec![
            lines
                .into_iter()
                .filter(|line| fence_info(&line.text).is_none())
                .collect(),
        ]
    }
}

/// Step 3, "Partial directive lines": a directive that is a strict prefix of
/// the next directive was cut off; it is dropped with everything up to the
/// next one.
fn drop_partial_directives(segments: Vec<Segment>, notices: &mut Vec<Diagnostic>) -> Vec<Segment> {
    // Line numbers are unique, so ranges of them identify what to drop.
    let mut dropped: HashSet<usize> = HashSet::new();
    let mut since_directive: Vec<&SourceLine> = Vec::new();
    for line in segments.iter().flatten() {
        if line.text.starts_with('@') {
            if let Some(previous) = since_directive.first()
                && line.text != previous.text
                && line.text.starts_with(&previous.text)
            {
                notices.push(Diagnostic::at(
                    Code::W06,
                    previous,
                    "The reply was cut off in the middle of this line; the partial line was \
                     discarded",
                ));
                dropped.extend(since_directive.iter().map(|l| l.number));
            }
            since_directive.clear();
            since_directive.push(line);
        } else if !since_directive.is_empty() {
            since_directive.push(line);
        }
    }
    segments
        .into_iter()
        .map(|segment| {
            segment
                .into_iter()
                .filter(|line| !dropped.contains(&line.number))
                .collect()
        })
        .collect()
}

/// Step 4: starts a new segment at every block that already appeared and at
/// every signature line after the first.
fn split_at_repeats(segments: Vec<Segment>) -> Vec<Segment> {
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut seen_signature = false;
    let mut result = Vec::new();
    for segment in segments {
        let mut current = Vec::new();
        for line in segment {
            let repeated = if is_signature(&line) {
                std::mem::replace(&mut seen_signature, true)
            } else {
                block_id(&line)
                    .is_some_and(|(kind, id)| !seen.insert((kind.to_string(), id.to_string())))
            };
            if repeated {
                result.push(std::mem::take(&mut current));
            }
            current.push(line);
        }
        result.push(current);
    }
    result
}

/// Step 5: keeps everything from the first signature line to the last
/// `@end-exam` after it. A missing line trims nothing on its side.
fn trim_to_exam(segments: Vec<Segment>) -> Vec<Segment> {
    let first = segments
        .iter()
        .flatten()
        .find(|line| is_signature(line))
        .map_or(0, |line| line.number);
    let last = segments
        .iter()
        .flatten()
        .rfind(|line| is_end(line) && line.number > first)
        .map_or(usize::MAX, |line| line.number);
    segments
        .into_iter()
        .map(|segment| {
            segment
                .into_iter()
                .filter(|line| (first..=last).contains(&line.number))
                .collect()
        })
        .collect()
}

/// Step 6: drops the incomplete copy of the file header or of the last block
/// of a cut-off segment when a later segment repeats it.
fn recover_cut_offs(mut segments: Vec<Segment>, notices: &mut Vec<Diagnostic>) -> Vec<Segment> {
    let truncated: Vec<bool> = segments.iter().map(|s| !s.iter().any(is_end)).collect();

    // File headers first. Going backwards, `later` says whether a signature
    // follows in a later segment.
    let mut later = false;
    for (segment, truncated) in segments.iter_mut().zip(&truncated).rev() {
        let Some(at) = segment.iter().position(is_signature) else {
            continue;
        };
        if *truncated && later {
            notices.push(Diagnostic::at(
                Code::W06,
                &segment[at],
                "The reply was cut off and started again; the incomplete copy of the file \
                 header and what followed it was discarded",
            ));
            segment.truncate(at);
        }
        later = true;
    }

    // Then the last block of each cut-off segment.
    let mut later: HashSet<(String, String)> = HashSet::new();
    for (segment, truncated) in segments.iter_mut().zip(&truncated).rev() {
        let ids: Vec<(String, String)> = segment
            .iter()
            .filter_map(block_id)
            .map(|(kind, id)| (kind.to_string(), id.to_string()))
            .collect();
        if *truncated
            && let Some(last) = ids.last()
            && later.contains(last)
            && let Some(at) = segment.iter().rposition(|line| block_id(line).is_some())
        {
            let (kind, id) = last;
            notices.push(Diagnostic::at(
                Code::W06,
                &segment[at],
                format!(
                    "The reply was cut off and continued; the incomplete copy of {kind} \
                     \"{id}\" was discarded"
                ),
            ));
            segment.truncate(at);
        }
        later.extend(ids);
    }
    segments
}
