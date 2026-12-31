//! Rebuilding the lines of an exam's text from the letters on PDF pages
//! (TEMPLATE_SPEC §2, "PDF").
//!
//! A PDF only knows where each letter is. Lines, spaces, indentation and
//! blank lines follow from the distances, page headers and footers from
//! repeating on most pages, and lines broken at the page edge from the first
//! word of the next line not having fitted.
//!
//! This module has no PDF or GUI dependencies and is unit-tested directly.

use std::collections::HashMap;

/// A letter (or ligature) on a page. Positions are in points from the top
/// left corner.
#[derive(Debug, Clone)]
pub struct Letter {
    pub text: String,
    pub x: f64,
    /// The baseline.
    pub y: f64,
    pub width: f64,
    /// Font size.
    pub size: f64,
}

/// The letters of one page, in any order.
#[derive(Debug, Clone)]
pub struct PageText {
    pub width: f64,
    pub letters: Vec<Letter>,
}

/// A gap of this many font sizes between two letters is a space.
const SPACE_GAP: f64 = 0.18;

/// Letters whose baselines differ by less than this many font sizes are on
/// one line.
const SAME_LINE: f64 = 0.35;

/// Most lines at the top and at the bottom of a page that can be a header or
/// footer.
const MAX_HEADER_LINES: usize = 3;

/// The page is wider than the text by more than this part: nothing was
/// broken at the page edge.
const MAX_UNUSED_WIDTH: f64 = 0.15;

/// Properties of TEMPLATE_SPEC §3; each starts a new line.
const PROPERTIES: [&str; 11] = [
    "title",
    "source",
    "language",
    "time_limit_minutes",
    "pass_percent",
    "question_count",
    "description",
    "points",
    "lo",
    "k_level",
    "topic",
];

#[derive(Debug, Clone)]
struct Line {
    page: usize,
    text: String,
    x: f64,
    right: f64,
    y: f64,
    /// Width of the first word.
    first_word: f64,
    /// The line ended with a space, so its last word was complete.
    ends_with_space: bool,
}

/// The text of the pages, one exam line per line.
pub fn rebuild(pages: &[PageText]) -> String {
    let space = space_width(pages);
    let mut by_page: Vec<Vec<Line>> = pages
        .iter()
        .enumerate()
        .map(|(n, page)| page_lines(n, page))
        .collect();
    let pitch = line_pitch(&by_page);
    strip_headers(&mut by_page, pitch);
    let lines: Vec<Line> = by_page.into_iter().flatten().collect();
    let page_width = pages.iter().map(|p| p.width).fold(0.0, f64::max);
    let left = left_margin(&lines);
    let edge = right_edge(&lines, left, page_width);

    // Half a letter of tolerance.
    let did_not_fit = |line: &Line, next: &Line| {
        edge.is_some_and(|edge| line.right + space + next.first_word > edge + space / 2.0)
    };
    // Most programs keep the space where they break a line. Then a break
    // without one is inside a word.
    let (mut breaks, mut with_space) = (0_usize, 0_usize);
    for pair in lines.windows(2) {
        if let [line, next] = pair
            && did_not_fit(line, next)
        {
            breaks += 1;
            with_space += usize::from(line.ends_with_space);
        }
    }
    let spaces_kept = with_space * 2 > breaks;

    let mut out = String::new();
    let mut previous: Option<&Line> = None;
    // The exam line being put together, which the rules below look at.
    let mut whole = String::new();
    for line in &lines {
        let indent = ((line.x - left) / space).round().clamp(0.0, 40.0) as usize;
        if let Some(prev) = previous {
            let blank_lines = if prev.page == line.page {
                (((line.y - prev.y) / pitch).round() - 1.0).clamp(0.0, 3.0) as usize
            } else {
                0
            };
            let prev_indent = ((prev.x - left) / space).round().max(0.0) as usize;
            let broken = blank_lines == 0
                && (indent == 0 || indent == prev_indent)
                && did_not_fit(prev, line)
                && may_continue(&whole, &line.text);
            if broken {
                let text_width = edge.unwrap_or(page_width) - left;
                if prev.ends_with_space || (!spaces_kept && needs_space(prev, line, text_width)) {
                    whole.push(' ');
                }
                whole.push_str(&line.text);
                previous = Some(line);
                continue;
            }
            out.push_str(&whole);
            out.push('\n');
            out.push_str(&"\n".repeat(blank_lines));
            whole.clear();
        }
        whole.push_str(&" ".repeat(indent));
        whole.push_str(&line.text);
        previous = Some(line);
    }
    out.push_str(&whole);
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

/// Groups the letters of a page into lines, from top to bottom.
fn page_lines(page: usize, text: &PageText) -> Vec<Line> {
    let mut letters: Vec<&Letter> = text.letters.iter().filter(|l| l.size > 0.0).collect();
    letters.sort_by(|a, b| a.y.total_cmp(&b.y));
    let mut rows: Vec<Vec<&Letter>> = Vec::new();
    for letter in letters {
        match rows.last_mut() {
            Some(row)
                if row
                    .last()
                    .is_some_and(|l| letter.y - l.y < SAME_LINE * l.size.max(letter.size)) =>
            {
                row.push(letter);
            }
            _ => rows.push(vec![letter]),
        }
    }
    rows.into_iter()
        .filter_map(|row| make_line(page, row))
        .collect()
}

/// Joins the letters of one line. `None` if it has no visible text.
fn make_line(page: usize, mut row: Vec<&Letter>) -> Option<Line> {
    row.sort_by(|a, b| a.x.total_cmp(&b.x));
    let mut text = String::new();
    let mut first: Option<&Letter> = None;
    let mut last: Option<&Letter> = None;
    let mut first_word_end = None;
    let mut pending_space = false;
    for letter in row {
        let visible: String = letter
            .text
            .chars()
            .filter(|c| !c.is_control() && !is_invisible(*c))
            .collect();
        if visible.trim().is_empty() {
            pending_space |= !visible.is_empty();
            continue;
        }
        if let Some(last) = last {
            // Bold is sometimes made by printing a letter twice.
            if letter.text == last.text && (letter.x - last.x).abs() < 0.1 * letter.size {
                continue;
            }
            let gap = letter.x - (last.x + last.width);
            if pending_space || gap > SPACE_GAP * letter.size {
                text.push(' ');
                first_word_end.get_or_insert(last.x + last.width);
            }
        }
        pending_space = false;
        text.push_str(&visible);
        first.get_or_insert(letter);
        last = Some(letter);
    }
    let (first, last) = (first?, last?);
    let right = last.x + last.width;
    Some(Line {
        page,
        text,
        x: first.x,
        right,
        y: first.y,
        first_word: first_word_end.unwrap_or(right) - first.x,
        ends_with_space: pending_space,
    })
}

/// Zero-width characters and soft hyphens.
fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}'
    )
}

/// The width of a space, to count the spaces of an indentation.
fn space_width(pages: &[PageText]) -> f64 {
    let letters = || pages.iter().flat_map(|p| &p.letters);
    let width = median(
        letters()
            .filter(|l| l.text == " " || l.text == "\u{a0}")
            .map(|l| l.width)
            .collect(),
    );
    width
        .filter(|w| *w > 0.1)
        // No spaces in the file: a common width for text fonts.
        .or_else(|| median(letters().map(|l| l.size * 0.28).collect()))
        .filter(|w| *w > 0.1)
        .unwrap_or(3.0)
}

fn median(mut values: Vec<f64>) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied()
}

/// The usual distance between two lines without a blank line between them.
fn line_pitch(pages: &[Vec<Line>]) -> f64 {
    let gaps: Vec<f64> = pages
        .iter()
        .flat_map(|lines| lines.windows(2))
        .filter_map(|pair| match pair {
            [a, b] => Some(b.y - a.y),
            _ => None,
        })
        .collect();
    let mut counts: HashMap<i64, usize> = HashMap::new();
    for gap in &gaps {
        *counts.entry((gap * 2.0).round() as i64).or_default() += 1;
    }
    // The most common gap; the smaller one if two are equally common.
    counts
        .into_iter()
        .max_by_key(|(gap, count)| (*count, -gap))
        .map_or(12.0, |(gap, _)| (gap as f64 / 2.0).max(1.0))
}

/// Removes lines at the top and bottom that repeat on most pages. Numbers
/// may differ, for page numbers. Such lines must stand apart from the text and
/// from directives, so that exam lines that happen to repeat are kept.
fn strip_headers(pages: &mut [Vec<Line>], pitch: f64) {
    if pages.len() < 2 {
        return;
    }
    let key = |line: &Line| {
        let mut text = String::new();
        for c in line.text.chars() {
            let c = if c.is_ascii_digit() { '#' } else { c };
            if c != '#' || !text.ends_with('#') {
                text.push(c);
            }
        }
        ((line.y / 2.0).round() as i64, text)
    };
    // How many lines at the start (or end) of a page may be a header.
    let edge_lines = |lines: &[Line], from_top: bool| -> usize {
        (1..=MAX_HEADER_LINES.min(lines.len().saturating_sub(1)))
            .rev()
            .find(|n| {
                let at = if from_top { *n } else { lines.len() - n };
                let (above, below) = lines.split_at(at);
                let group = if from_top { above } else { below };
                if group.iter().any(|l| l.text.starts_with('@')) {
                    return false;
                }
                match (at.checked_sub(1).and_then(|i| lines.get(i)), lines.get(at)) {
                    (Some(a), Some(b)) => b.y - a.y > pitch * 1.4,
                    _ => false,
                }
            })
            .unwrap_or(0)
    };
    let mut counts: HashMap<(i64, String), usize> = HashMap::new();
    let mut candidates = Vec::new();
    for lines in pages.iter() {
        let (top, bottom) = (edge_lines(lines, true), edge_lines(lines, false));
        candidates.push((top, bottom));
        for (i, line) in lines.iter().enumerate() {
            if i < top || i + bottom >= lines.len() {
                *counts.entry(key(line)).or_default() += 1;
            }
        }
    }
    let total = pages.len();
    for (lines, (top, bottom)) in pages.iter_mut().zip(candidates) {
        let len = lines.len();
        let mut i = 0;
        lines.retain(|line| {
            let at_edge = i < top || i + bottom >= len;
            i += 1;
            let count = counts.get(&key(line)).copied().unwrap_or(0);
            !at_edge || count < 2 || count * 2 < total
        });
    }
}

/// Where column 1 is: directives always start there.
fn left_margin(lines: &[Line]) -> f64 {
    let directives = lines.iter().filter(|l| l.text.starts_with('@'));
    median(directives.map(|l| l.x).collect())
        .unwrap_or_else(|| lines.iter().map(|l| l.x).reduce(f64::min).unwrap_or(0.0))
}

/// How far to the right text can go before it is broken, or `None` if no
/// line was broken at the page edge.
fn right_edge(lines: &[Line], left: f64, page_width: f64) -> Option<f64> {
    let longest = lines.iter().map(|l| l.right).reduce(f64::max)?;
    // Margins are usually equal on both sides.
    let mirrored = page_width - left;
    if longest > mirrored {
        return Some(longest);
    }
    if mirrored - longest < MAX_UNUSED_WIDTH * (mirrored - left) {
        return Some(mirrored);
    }
    // A wide right margin, or short lines only. Table rows and pictures are
    // never spread over lines, so a broken one settles it.
    let broken = lines.iter().any(|l| {
        (l.text.starts_with('|') && !l.text.ends_with('|'))
            || (l.text.starts_with("![") && !l.text.ends_with(')'))
    });
    broken.then_some(longest)
}

/// Can `next` be the rest of the exam line `line`, going by what they say?
fn may_continue(line: &str, next: &str) -> bool {
    if next.starts_with('@') || next.starts_with("```") {
        return false;
    }
    if line.starts_with('@') || line.starts_with("```") {
        return false;
    }
    if line.starts_with('|') {
        // A complete row is not followed by the rest of it.
        return !(line.ends_with('|') && line.len() > 1 && next.starts_with('|'));
    }
    if line.starts_with("![") {
        return !(line.contains("](") && line.ends_with(')'));
    }
    if next.starts_with("- ") || next.starts_with("* ") || next.starts_with("![") {
        return false;
    }
    if starts_with_property(next) || starts_with_marker(next) {
        return false;
    }
    // "For example:" is nearly always followed by a new line. Options and
    // properties cannot be spread over lines, so there it is not.
    !(line.ends_with(':')
        && next.starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit())
        && !starts_with_property(line)
        && !starts_with_marker(line))
}

fn starts_with_property(text: &str) -> bool {
    text.split_once(':')
        .is_some_and(|(key, _)| PROPERTIES.contains(&key))
}

/// Does the text start with a marker like "b) ", "ii. " or "2. "?
fn starts_with_marker(text: &str) -> bool {
    let marker = text.trim_start().split(' ').next().unwrap_or_default();
    marker.len() <= 5
        && marker
            .strip_suffix([')', '.'])
            .is_some_and(|m| match m.len() {
                0 => false,
                1 => m.chars().all(|c| c.is_ascii_alphanumeric()),
                _ => m
                    .chars()
                    .all(|c| c.is_ascii_digit() || matches!(c, 'i' | 'v' | 'x')),
            })
}

/// Was there a space where the line was broken? A guess, for files that do
/// not say.
fn needs_space(line: &Line, next: &Line, text_width: f64) -> bool {
    if line.text.ends_with(']') && next.text.starts_with("(images/") {
        return false;
    }
    let is_separator = |text: &str| text.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '));
    if is_separator(&line.text) && is_separator(&next.text) {
        return false;
    }
    // Words are also broken after a hyphen or a slash, and before the name
    // in "--name".
    let mut end = line.text.chars().rev();
    if matches!(end.next(), Some('-' | '/')) && end.next().is_some_and(char::is_alphanumeric) {
        return false;
    }
    if line.text.ends_with(" --") && next.text.contains("--") {
        return false;
    }
    // One word that is wider than the page is broken anywhere.
    let one_word = !line.text.contains(' ');
    !(one_word && line.right - line.x + next.first_word > text_width)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTFL: &str = include_str!("../../../docs/examples/istqb-ctfl-sample-a-excerpt.md");
    const FULL: &str = include_str!("../../../tests/fixtures/valid-full.md");

    /// Prints text like a text editor: 6 points per letter, 12 per line,
    /// broken between words after `columns` letters, `rows` lines a page.
    fn print(text: &str, columns: usize, rows: usize, header: bool) -> Vec<PageText> {
        let mut printed: Vec<String> = Vec::new();
        for line in text.lines() {
            let mut rest: Vec<char> = line.chars().collect();
            while rest.len() > columns {
                let cut = rest[..=columns].iter().rposition(|c| *c == ' ');
                let cut = cut.filter(|c| *c > 0).unwrap_or(columns);
                printed.push(rest[..cut].iter().collect());
                let skip = usize::from(rest[cut] == ' ');
                rest.drain(..cut + skip);
            }
            printed.push(rest.iter().collect());
        }
        let mut pages = Vec::new();
        for (n, lines) in printed.chunks(rows).enumerate() {
            let mut letters = Vec::new();
            let mut put = |x: f64, y: f64, line: &str| {
                for (i, c) in line.chars().enumerate() {
                    letters.push(Letter {
                        text: c.to_string(),
                        x: x + i as f64 * 6.0,
                        y,
                        width: 6.0,
                        size: 10.0,
                    });
                }
            };
            if header {
                put(30.0, 20.0, "exam.md - Editor");
                put(200.0, 90.0 + rows as f64 * 12.0, &format!("Page {}", n + 1));
            }
            for (i, line) in lines.iter().enumerate() {
                put(50.0, 60.0 + i as f64 * 12.0, line);
            }
            pages.push(PageText {
                width: 100.0 + columns as f64 * 6.0,
                letters,
            });
        }
        pages
    }

    /// Everything but spaces and line breaks, which are partly a guess.
    fn letters_of(text: &str) -> String {
        text.split_whitespace().collect()
    }

    #[test]
    fn a_printed_exam_comes_back() {
        for text in [CTFL, FULL] {
            for columns in 60..130 {
                // One long page, so no blank line falls on a page end.
                let rebuilt = rebuild(&print(text, columns, 10_000, false));
                assert_eq!(letters_of(&rebuilt), letters_of(text), "{columns}");
                let outcome = eff::parse_eff(&rebuilt);
                let Some(got) = outcome.exam else {
                    panic!("{columns} columns: {:?}", outcome.diagnostics);
                };
                let want = eff::parse_eff(text).exam.unwrap();
                assert_eq!(got.image_refs().len(), want.image_refs().len(), "{columns}");
                for (got, want) in got.questions().zip(want.questions()) {
                    let options = |q: &eff::Question| -> Vec<_> {
                        q.options.iter().map(|o| o.text.clone()).collect()
                    };
                    assert_eq!(options(got), options(want), "{columns} columns");
                    assert_eq!(got.answer, want.answer);
                    let tables = |q: &eff::Question| -> Vec<_> {
                        let blocks = q.stem.blocks.iter();
                        blocks
                            .filter(|b| matches!(b, eff::Block::Table(_)))
                            .cloned()
                            .collect()
                    };
                    assert_eq!(tables(got), tables(want), "{columns} columns");
                }
            }
        }
    }

    #[test]
    fn page_headers_and_numbers_are_removed() {
        let rebuilt = rebuild(&print(CTFL, 90, 40, true));
        assert!(!rebuilt.contains("exam.md - Editor"));
        assert!(!rebuilt.lines().any(|l| l.trim().starts_with("Page ")));
        let exam = eff::parse_eff(&rebuilt).exam.unwrap();
        assert_eq!(exam.questions().count(), 6);
    }

    #[test]
    fn repeated_exam_lines_at_page_edges_are_kept() {
        let page = "a) Yes\nb) No\n@answer a\n\nx\n\n@options";
        let text = [page; 4].join("\n");
        assert_eq!(rebuild(&print(&text, 80, 7, false)).trim(), text.trim());
    }

    #[test]
    fn short_lines_are_not_joined() {
        let text = "@exam-forge 1\ntitle: The longest line here\nquestion_count: 2\n";
        assert_eq!(rebuild(&print(text, 90, 50, false)), text);
    }

    #[test]
    fn indentation_spaces_and_blank_lines_are_kept() {
        let text = "@options\na) One\n   more\n\n- x\n  - y\n";
        assert_eq!(rebuild(&print(text, 40, 50, false)), text);
    }

    #[test]
    fn letters_in_any_order_and_doubled_letters() {
        let mut pages = print("@stem\nBold text\n", 40, 50, false);
        let doubled: Vec<Letter> = pages[0].letters.iter().rev().cloned().collect();
        pages[0].letters.extend(doubled);
        assert_eq!(rebuild(&pages), "@stem\nBold text\n");
        assert_eq!(rebuild(&[]), "");
    }

    #[test]
    fn a_kept_space_tells_words_from_breaks_inside_words() {
        // "aaa bbb-" / "ccc" with the space kept only at the first break.
        let mut pages = print("aaa bbb\nccc ddd-\neee fff\n@stem", 8, 50, false);
        let space = Letter {
            text: " ".to_string(),
            x: 50.0 + 7.0 * 6.0,
            y: 60.0,
            width: 6.0,
            size: 10.0,
        };
        let other = Letter {
            y: 84.0,
            ..space.clone()
        };
        pages[0].letters.extend([space, other]);
        assert_eq!(rebuild(&pages), "aaa bbb ccc ddd-eee fff\n@stem\n");
    }
}
