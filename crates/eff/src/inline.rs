//! Inline emphasis (TEMPLATE_SPEC §4): strict `**bold**` and `*italic*`.
//!
//! Rules:
//! - `\*` is a literal `*`; it never opens or closes emphasis and it breaks
//!   any run of `*`. Any other `\` is a literal backslash.
//! - A run of one unescaped `*` is an italic delimiter candidate, a run of two
//!   is a bold candidate, a run of three or more is always literal.
//! - A run can open if the next character exists and is not whitespace; it
//!   can close if the previous character exists and is not whitespace.
//! - `**` is paired first, left to right: a closer pairs with the nearest
//!   preceding unmatched opener. `*` is then paired the same way, but only
//!   within segments bounded by matched bold delimiters, so italic can nest
//!   inside bold but never cross it.
//! - Unmatched delimiters are literal text.
//!
//! The caller handles `\@` (line start) and `\|` (table cells).

use crate::model::Span;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Unmatched,
    Opener,
    Closer,
}

#[derive(Debug)]
enum Tok {
    Text(String),
    Delim {
        len: usize,
        can_open: bool,
        can_close: bool,
        role: Role,
    },
}

/// Parses one line of inline text into styled spans.
pub fn parse_inline(s: &str) -> Vec<Span> {
    let mut toks = tokenize(s);
    let n = toks.len();
    pair(&mut toks, 2, 0, n);

    // Segments for italic pairing are bounded by matched bold delimiters.
    let mut bounds = vec![0];
    for (i, t) in toks.iter().enumerate() {
        if let Tok::Delim { len: 2, role, .. } = t
            && *role != Role::Unmatched
        {
            bounds.push(i);
        }
    }
    bounds.push(toks.len());
    for w in bounds.windows(2) {
        if let [start, end] = w {
            pair(&mut toks, 1, *start, *end);
        }
    }

    render(&toks)
}

fn tokenize(s: &str) -> Vec<Tok> {
    let chars: Vec<char> = s.chars().collect();
    let mut toks = Vec::new();
    let mut buf = String::new();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if c == '\\' && chars.get(i + 1) == Some(&'*') {
            buf.push('*');
            i += 2;
            continue;
        }
        if c == '*' {
            let start = i;
            while chars.get(i) == Some(&'*') {
                i += 1;
            }
            let len = i - start;
            if len >= 3 {
                buf.extend(std::iter::repeat_n('*', len));
                continue;
            }
            let prev = start.checked_sub(1).and_then(|p| chars.get(p)).copied();
            let next = chars.get(i).copied();
            if !buf.is_empty() {
                toks.push(Tok::Text(std::mem::take(&mut buf)));
            }
            toks.push(Tok::Delim {
                len,
                can_open: next.is_some_and(|c| !c.is_whitespace()),
                can_close: prev.is_some_and(|c| !c.is_whitespace()),
                role: Role::Unmatched,
            });
            continue;
        }
        buf.push(c);
        i += 1;
    }
    if !buf.is_empty() {
        toks.push(Tok::Text(buf));
    }
    toks
}

/// Pairs delimiters of length `want` within `toks[start..end]`.
fn pair(toks: &mut [Tok], want: usize, start: usize, end: usize) {
    let mut stack: Vec<usize> = Vec::new();
    for i in start..end {
        let (can_open, can_close) = match toks.get(i) {
            Some(Tok::Delim {
                len,
                can_open,
                can_close,
                role: Role::Unmatched,
            }) if *len == want => (*can_open, *can_close),
            _ => continue,
        };
        if can_close && let Some(opener) = stack.pop() {
            set_role(toks, opener, Role::Opener);
            set_role(toks, i, Role::Closer);
        } else if can_open {
            stack.push(i);
        }
    }
}

fn set_role(toks: &mut [Tok], i: usize, new_role: Role) {
    if let Some(Tok::Delim { role, .. }) = toks.get_mut(i) {
        *role = new_role;
    }
}

fn render(toks: &[Tok]) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    let mut bold = 0usize;
    let mut italic = 0usize;
    for t in toks {
        match t {
            Tok::Text(text) => push(&mut spans, text, bold > 0, italic > 0),
            Tok::Delim { len, role, .. } => {
                let depth = if *len == 2 { &mut bold } else { &mut italic };
                match role {
                    Role::Opener => *depth += 1,
                    Role::Closer => *depth = depth.saturating_sub(1),
                    Role::Unmatched => {
                        let stars = "*".repeat(*len);
                        push(&mut spans, &stars, bold > 0, italic > 0);
                    }
                }
            }
        }
    }
    spans
}

fn push(spans: &mut Vec<Span>, text: &str, bold: bool, italic: bool) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = spans.last_mut()
        && last.bold == bold
        && last.italic == italic
    {
        last.text.push_str(text);
        return;
    }
    spans.push(Span {
        text: text.to_string(),
        bold,
        italic,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(t: &str) -> Span {
        Span::plain(t)
    }
    fn bold(t: &str) -> Span {
        Span {
            text: t.into(),
            bold: true,
            italic: false,
        }
    }
    fn italic(t: &str) -> Span {
        Span {
            text: t.into(),
            bold: false,
            italic: true,
        }
    }
    fn bold_italic(t: &str) -> Span {
        Span {
            text: t.into(),
            bold: true,
            italic: true,
        }
    }

    #[test]
    fn lone_star_is_literal() {
        assert_eq!(
            parse_inline("E = (optimistic + 4*most likely + pessimistic)/6"),
            vec![plain("E = (optimistic + 4*most likely + pessimistic)/6")]
        );
        assert_eq!(
            parse_inline("4*most likely + pessimistic"),
            vec![plain("4*most likely + pessimistic")]
        );
    }

    #[test]
    fn escaped_star() {
        assert_eq!(parse_inline(r"2\*a\*b"), vec![plain("2*a*b")]);
        assert_eq!(parse_inline(r"\*x\*"), vec![plain("*x*")]);
    }

    #[test]
    fn simple_italic_between_letters() {
        assert_eq!(
            parse_inline("2*a*b"),
            vec![plain("2"), italic("a"), plain("b")]
        );
    }

    #[test]
    fn triple_star_is_literal() {
        assert_eq!(parse_inline("***x***"), vec![plain("***x***")]);
    }

    #[test]
    fn space_after_opener_is_literal() {
        assert_eq!(parse_inline("** x**"), vec![plain("** x**")]);
        assert_eq!(parse_inline("* x*"), vec![plain("* x*")]);
        assert_eq!(parse_inline("a * b * c"), vec![plain("a * b * c")]);
    }

    #[test]
    fn bold_and_italic() {
        assert_eq!(
            parse_inline("a **b** c *d* e"),
            vec![
                plain("a "),
                bold("b"),
                plain(" c "),
                italic("d"),
                plain(" e")
            ]
        );
        assert_eq!(parse_inline("**TC1**"), vec![bold("TC1")]);
        assert_eq!(parse_inline("*As an Editor*"), vec![italic("As an Editor")]);
    }

    #[test]
    fn italic_nests_in_bold() {
        assert_eq!(
            parse_inline("**b *i* b**"),
            vec![bold("b "), bold_italic("i"), bold(" b")]
        );
    }

    #[test]
    fn italic_does_not_cross_bold() {
        assert_eq!(
            parse_inline("*a **b** c*"),
            vec![plain("*a "), bold("b"), plain(" c*")]
        );
    }

    #[test]
    fn unmatched_is_literal() {
        assert_eq!(parse_inline("**open"), vec![plain("**open")]);
        assert_eq!(parse_inline("close*"), vec![plain("close*")]);
        assert_eq!(parse_inline("*"), vec![plain("*")]);
        assert_eq!(parse_inline("**"), vec![plain("**")]);
    }

    #[test]
    fn nearest_opener_wins() {
        assert_eq!(parse_inline("*a *b*"), vec![plain("*a "), italic("b")]);
    }

    #[test]
    fn delimiters_on_different_lines_do_not_pair() {
        assert_eq!(parse_inline("*start of"), vec![plain("*start of")]);
        assert_eq!(parse_inline("end of*"), vec![plain("end of*")]);
    }

    #[test]
    fn backslashes() {
        assert_eq!(parse_inline(r"trailing \"), vec![plain(r"trailing \")]);
        assert_eq!(parse_inline(r"a\b \@ \|"), vec![plain(r"a\b \@ \|")]);
        assert_eq!(parse_inline("$x^2$"), vec![plain("$x^2$")]);
    }

    #[test]
    fn empty() {
        assert_eq!(parse_inline(""), Vec::<Span>::new());
    }
}
