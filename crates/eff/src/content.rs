//! Block content of `@stem` and the free parts of `@explanation`
//! (TEMPLATE_SPEC §4).

use crate::diagnostic::{Code, Diagnostic};
use crate::inline::parse_inline;
use crate::lines::SourceLine;
use crate::model::{Align, Block, BulletItem, Content, ImageRef, Span, Table};

/// Parses content lines into blocks. A blank line or a change of kind ends a
/// block.
pub fn parse_content(lines: &[SourceLine], diags: &mut Vec<Diagnostic>) -> Content {
    let mut b = Builder::default();
    let mut i = 0;
    while let Some(line) = lines.get(i) {
        let text = trim_end(&line.text);
        if text.trim().is_empty() {
            b.flush();
            i += 1;
            continue;
        }
        if is_table_line(text) {
            let start = i;
            while lines
                .get(i)
                .is_some_and(|l| is_table_line(trim_end(&l.text)))
            {
                i += 1;
            }
            let run = lines.get(start..i).unwrap_or_default();
            b.flush();
            b.blocks.push(parse_table(run, diags));
            continue;
        }
        i += 1;

        if let Some((description, path)) = split_image_line(text) {
            check_image(line, description, path, diags);
            b.flush();
            b.blocks.push(Block::Image(ImageRef {
                description: description.to_string(),
                path: path.to_string(),
                line: line.number,
            }));
            continue;
        }

        warn_inline_image(line, text, diags);

        if let Some(rest) = text.strip_prefix("- ") {
            b.bullet(0, rest);
        } else if let Some(rest) = text.strip_prefix("  - ") {
            b.bullet(1, rest);
        } else if let Some(rest) = text.strip_prefix("> ") {
            b.quote(rest);
        } else {
            b.paragraph(unescape_at(text));
        }
    }
    b.flush();
    Content { blocks: b.blocks }
}

/// Trailing spaces and tabs are not part of the content.
pub(crate) fn trim_end(text: &str) -> &str {
    text.trim_end_matches([' ', '\t'])
}

/// `\@` at the start of a line shows as `@`.
pub(crate) fn unescape_at(text: &str) -> &str {
    match text.strip_prefix("\\@") {
        Some(_) => text.get(1..).unwrap_or(text),
        None => text,
    }
}

/// W08 if `text` contains an image reference that is not a valid image line.
pub(crate) fn warn_inline_image(line: &SourceLine, text: &str, diags: &mut Vec<Diagnostic>) {
    if contains_image_ref(text) {
        diags.push(Diagnostic::at(
            Code::W08,
            line,
            "Image reference is not alone on its line (or is inside a table, quote, option or \
             per-option note); it is shown as plain text",
        ));
    }
}

#[derive(Default)]
struct Builder {
    blocks: Vec<Block>,
    current: Option<Block>,
}

impl Builder {
    fn flush(&mut self) {
        if let Some(block) = self.current.take() {
            self.blocks.push(block);
        }
    }

    fn paragraph(&mut self, text: &str) {
        let spans = parse_inline(text);
        if let Some(Block::Paragraph { lines }) = &mut self.current {
            lines.push(spans);
            return;
        }
        self.flush();
        self.current = Some(Block::Paragraph { lines: vec![spans] });
    }

    fn quote(&mut self, text: &str) {
        let spans = parse_inline(text);
        if let Some(Block::Quote { lines }) = &mut self.current {
            lines.push(spans);
            return;
        }
        self.flush();
        self.current = Some(Block::Quote { lines: vec![spans] });
    }

    fn bullet(&mut self, level: u8, text: &str) {
        let item = BulletItem {
            level,
            text: parse_inline(text.trim_start_matches([' ', '\t'])),
        };
        if let Some(Block::Bullets { items }) = &mut self.current {
            items.push(item);
            return;
        }
        self.flush();
        self.current = Some(Block::Bullets { items: vec![item] });
    }
}

// ---------------------------------------------------------------- tables --

/// A table line starts with `|` in column 1 and ends with an unescaped `|`
/// (trailing spaces and tabs already removed).
fn is_table_line(text: &str) -> bool {
    text.len() >= 2 && text.starts_with('|') && text.ends_with('|') && !text.ends_with("\\|")
}

/// Splits a table line into cells on unescaped `|`, trims each cell and
/// turns `\|` into `|`.
fn split_cells(text: &str) -> Vec<String> {
    let inner = text
        .strip_prefix('|')
        .and_then(|t| t.strip_suffix('|'))
        .unwrap_or(text);
    let mut cells = Vec::new();
    let mut cell = String::new();
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek() == Some(&'|') {
            chars.next();
            cell.push('|');
        } else if c == '|' {
            cells.push(std::mem::take(&mut cell).trim().to_string());
        } else {
            cell.push(c);
        }
    }
    cells.push(cell.trim().to_string());
    cells
}

/// Alignment of each separator cell, or `None` if the row is not a valid
/// separator (`:?-+:?` in every cell).
fn separator_align(cells: &[String]) -> Option<Vec<Align>> {
    cells
        .iter()
        .map(|cell| {
            let left = cell.starts_with(':');
            let right = cell.len() > 1 && cell.ends_with(':');
            let core = cell.strip_prefix(':').unwrap_or(cell);
            let core = if right {
                core.strip_suffix(':').unwrap_or(core)
            } else {
                core
            };
            if core.is_empty() || !core.chars().all(|c| c == '-') {
                return None;
            }
            Some(match (left, right) {
                (true, true) => Align::Center,
                (true, false) => Align::Left,
                (false, true) => Align::Right,
                (false, false) => Align::Auto,
            })
        })
        .collect()
}

fn parse_table(run: &[SourceLine], diags: &mut Vec<Diagnostic>) -> Block {
    for line in run {
        warn_inline_image(line, &line.text, diags);
    }
    match build_table(run) {
        Ok(table) => Block::Table(table),
        Err(diag) => {
            diags.push(diag);
            // Keep the text visible as plain lines.
            Block::Paragraph {
                lines: run
                    .iter()
                    .map(|l| vec![Span::plain(trim_end(&l.text))])
                    .collect(),
            }
        }
    }
}

fn build_table(run: &[SourceLine]) -> Result<Table, Diagnostic> {
    let rows: Vec<(&SourceLine, Vec<String>)> = run
        .iter()
        .map(|l| (l, split_cells(trim_end(&l.text))))
        .collect();
    let (header_line, header) = match rows.first() {
        Some(first) => first,
        None => {
            return Err(Diagnostic::new(Code::E14, None, "Malformed table"));
        }
    };
    let Some((sep_line, sep)) = rows.get(1) else {
        return Err(Diagnostic::at(
            Code::E14,
            header_line,
            "Malformed table: a table needs a header row followed by a separator row \
             such as |---|---|",
        ));
    };
    let Some(align) = separator_align(sep) else {
        return Err(Diagnostic::at(
            Code::E14,
            sep_line,
            "Malformed table: the second row must be a separator row made of `-` \
             (optionally with `:`), such as |---|:---:|",
        ));
    };
    let width = header.len();
    for (line, cells) in rows.iter().skip(1) {
        if cells.len() != width {
            return Err(Diagnostic::at(
                Code::E14,
                line,
                format!(
                    "Malformed table: this row has {} cells but the header row has {}",
                    cells.len(),
                    width
                ),
            ));
        }
    }
    Ok(Table {
        header: header.iter().map(|c| parse_inline(c)).collect(),
        align,
        rows: rows
            .iter()
            .skip(2)
            .map(|(_, cells)| cells.iter().map(|c| parse_inline(c)).collect())
            .collect(),
    })
}

// ---------------------------------------------------------------- images --

/// If the whole line is `![description](path)`, returns description and
/// path. The description ends at the first `]`, which must be followed by
/// `(`; the path runs to the final `)` at the end of the line.
fn split_image_line(text: &str) -> Option<(&str, &str)> {
    let rest = text.strip_prefix("![")?;
    let close = rest.find(']')?;
    let (description, after) = rest.split_at(close);
    let path = after.strip_prefix("](")?.strip_suffix(')')?;
    Some((description, path))
}

/// True if `text` contains `![…](…)` anywhere.
pub(crate) fn contains_image_ref(text: &str) -> bool {
    let mut search = text;
    while let Some(start) = search.find("![") {
        let after = search.get(start + 2..).unwrap_or("");
        if let Some(close) = after.find(']') {
            let tail = after.get(close + 1..).unwrap_or("");
            if let Some(inner) = tail.strip_prefix('(')
                && inner.contains(')')
            {
                return true;
            }
        }
        search = after;
    }
    false
}

fn check_image(line: &SourceLine, description: &str, path: &str, diags: &mut Vec<Diagnostic>) {
    if description.trim().is_empty() {
        diags.push(Diagnostic::at(
            Code::E16,
            line,
            "Image reference has an empty description; describe everything needed to answer \
             without the picture",
        ));
    }
    if let Some(reason) = image_path_problem(path) {
        diags.push(Diagnostic::at(
            Code::E15,
            line,
            format!("Invalid image path `{path}`: {reason}"),
        ));
    }
}

/// Why an image path is not allowed, or `None` if it is fine.
fn image_path_problem(path: &str) -> Option<&'static str> {
    let bytes = path.as_bytes();
    let drive = bytes.len() >= 2
        && bytes.first().is_some_and(u8::is_ascii_alphabetic)
        && bytes.get(1) == Some(&b':');
    if path.is_empty() {
        Some("the path is empty")
    } else if path.contains("://") {
        Some("URLs are not allowed; use a file under images/")
    } else if path.starts_with('/') || path.starts_with('\\') || drive {
        Some("absolute paths are not allowed; use a relative path under images/")
    } else if path.chars().any(char::is_whitespace) {
        Some("the path must not contain spaces")
    } else if path.contains(')') {
        Some("the path must not contain `)`")
    } else if path.contains('\\') {
        Some("use `/` instead of `\\` in paths")
    } else if path.contains("..") {
        Some("the path must not contain `..`")
    } else if !path.starts_with("images/") {
        Some("the path must start with images/")
    } else {
        let lower = path.to_ascii_lowercase();
        if [".png", ".jpg", ".jpeg"]
            .iter()
            .any(|ext| lower.ends_with(ext))
        {
            None
        } else {
            Some("unsupported file type; use .png, .jpg or .jpeg")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(text: &str) -> Vec<SourceLine> {
        text.lines()
            .enumerate()
            .map(|(i, l)| SourceLine::new(i + 1, l))
            .collect()
    }

    fn run(text: &str) -> (Content, Vec<(Code, Option<usize>)>) {
        let mut diags = Vec::new();
        let content = parse_content(&src(text), &mut diags);
        (content, diags.iter().map(|d| (d.code, d.line)).collect())
    }

    fn text_of(spans: &[Span]) -> String {
        spans.iter().map(|s| s.text.as_str()).collect()
    }

    #[test]
    fn paragraphs_split_on_blank_lines_and_keep_line_breaks() {
        let (c, d) = run("one\ntwo\n\n  three  ");
        assert!(d.is_empty());
        assert_eq!(c.blocks.len(), 2);
        let Block::Paragraph { lines } = &c.blocks[0] else {
            panic!("expected paragraph")
        };
        assert_eq!(lines.len(), 2);
        let Block::Paragraph { lines } = &c.blocks[1] else {
            panic!("expected paragraph")
        };
        assert_eq!(text_of(&lines[0]), "  three");
    }

    #[test]
    fn table_with_alignment() {
        let (c, d) = run("| a | b | c | d |\n|---|:--|:-:|--:|\n| **x** | 2 | 3 | 4 |\t\n");
        assert!(d.is_empty(), "{d:?}");
        let Block::Table(t) = &c.blocks[0] else {
            panic!("expected table")
        };
        assert_eq!(
            t.align,
            vec![Align::Auto, Align::Left, Align::Center, Align::Right]
        );
        assert_eq!(t.header.len(), 4);
        assert_eq!(t.rows.len(), 1);
        assert!(t.rows[0][0][0].bold);
    }

    #[test]
    fn escaped_pipe_in_cell() {
        let (c, d) = run("| a \\| b | c |\n|---|---|\n| \\|x\\| | |");
        assert!(d.is_empty(), "{d:?}");
        let Block::Table(t) = &c.blocks[0] else {
            panic!("expected table")
        };
        assert_eq!(text_of(&t.header[0]), "a | b");
        assert_eq!(text_of(&t.rows[0][0]), "|x|");
        assert!(t.rows[0][1].is_empty());
    }

    #[test]
    fn pipe_text_is_not_a_table() {
        let (c, d) = run("|x| < 5\n| a \\|");
        assert!(d.is_empty());
        assert!(matches!(&c.blocks[0], Block::Paragraph { lines } if lines.len() == 2));
    }

    #[test]
    fn indented_table_is_text() {
        let (c, d) = run(" | a |\n |---|");
        assert!(d.is_empty());
        assert!(matches!(&c.blocks[0], Block::Paragraph { .. }));
    }

    #[test]
    fn one_line_table_is_e14() {
        let (_, d) = run("text\n| a | b |\ntext");
        assert_eq!(d, vec![(Code::E14, Some(2))]);
    }

    #[test]
    fn missing_separator_is_e14() {
        let (_, d) = run("| a | b |\n| c | d |");
        assert_eq!(d, vec![(Code::E14, Some(2))]);
    }

    #[test]
    fn wrong_cell_count_is_e14() {
        let (_, d) = run("| a | b |\n|---|---|\n| 1 | 2 |\n| 1 | 2 | 3 |\n| 1 |");
        assert_eq!(d, vec![(Code::E14, Some(4))]);
        let (_, d) = run("| a | b |\n|---|---|---|");
        assert_eq!(d, vec![(Code::E14, Some(2))]);
    }

    #[test]
    fn nested_bullets_and_quotes() {
        let (c, d) = run("- one\n  - nested\n- two\n> *quoted*\n> more\n>\n   - three spaces");
        assert!(d.is_empty());
        let Block::Bullets { items } = &c.blocks[0] else {
            panic!("expected bullets")
        };
        assert_eq!(
            items.iter().map(|i| i.level).collect::<Vec<_>>(),
            vec![0, 1, 0]
        );
        let Block::Quote { lines } = &c.blocks[1] else {
            panic!("expected quote")
        };
        assert_eq!(lines.len(), 2);
        assert!(lines[0][0].italic);
        // A lone `>` and a three-space bullet are plain text.
        let Block::Paragraph { lines } = &c.blocks[2] else {
            panic!("expected paragraph")
        };
        assert_eq!(text_of(&lines[0]), ">");
        assert_eq!(text_of(&lines[1]), "   - three spaces");
    }

    #[test]
    fn image_line() {
        let (c, d) = run("![A diagram](images/q1-x.PNG)");
        assert!(d.is_empty());
        assert_eq!(
            c.blocks,
            vec![Block::Image(ImageRef {
                description: "A diagram".into(),
                path: "images/q1-x.PNG".into(),
                line: 1
            })]
        );
        let (_, d) = run("![d](images/sub/x.jpeg)\n![d](images/x.JPG)");
        assert!(d.is_empty());
    }

    #[test]
    fn image_path_rules_e15() {
        for path in [
            "/abs.png",
            "images/../x.png",
            "http://example.com/x.png",
            "images/a b.png",
            "images/x.gif",
            "pics/x.png",
            "",
            "C:/images/x.png",
            "images\\x.png",
            "images/a)b.png",
            "images/x",
        ] {
            let (_, d) = run(&format!("![desc]({path})"));
            assert_eq!(d, vec![(Code::E15, Some(1))], "path {path:?}");
        }
    }

    #[test]
    fn empty_description_e16() {
        let (_, d) = run("![  ](images/x.png)");
        assert_eq!(d, vec![(Code::E16, Some(1))]);
        let (_, d) = run("![](x.png)");
        assert_eq!(d, vec![(Code::E16, Some(1)), (Code::E15, Some(1))]);
    }

    #[test]
    fn image_not_alone_is_w08() {
        let (c, d) = run("See ![d](images/x.png) here");
        assert_eq!(d, vec![(Code::W08, Some(1))]);
        assert!(matches!(&c.blocks[0], Block::Paragraph { .. }));
        let (_, d) = run("> ![d](images/x.png)");
        assert_eq!(d, vec![(Code::W08, Some(1))]);
        let (_, d) = run("| ![d](images/x.png) |\n|---|");
        assert_eq!(d, vec![(Code::W08, Some(1))]);
        let (_, d) = run("- ![d](images/x.png)");
        assert_eq!(d, vec![(Code::W08, Some(1))]);
        let (_, d) = run(" ![d](images/x.png)");
        assert_eq!(d, vec![(Code::W08, Some(1))]);
        // Not an image reference at all.
        let (_, d) = run("![no link] here\nan ![x] (y)");
        assert!(d.is_empty());
    }

    #[test]
    fn escaped_at_line_start() {
        let (c, _) = run("\\@home is a handle\nmail \\@ x");
        let Block::Paragraph { lines } = &c.blocks[0] else {
            panic!("expected paragraph")
        };
        assert_eq!(text_of(&lines[0]), "@home is a handle");
        assert_eq!(text_of(&lines[1]), "mail \\@ x");
    }
}
