//! Typed representation of a parsed EFF v1 exam.

/// A whole exam (TEMPLATE_SPEC §3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exam {
    pub title: String,
    pub source: Option<String>,
    pub language: Option<String>,
    pub time_limit_minutes: Option<u32>,
    pub pass_percent: Option<u8>,
    pub question_count: u32,
    pub description: Option<String>,
    pub sections: Vec<Section>,
}

impl Exam {
    /// All questions in file order, across sections.
    pub fn questions(&self) -> impl Iterator<Item = &Question> {
        self.sections.iter().flat_map(|s| s.questions.iter())
    }

    /// Every image reference in stems and explanations, in file order.
    pub fn image_refs(&self) -> Vec<ImageRef> {
        let mut out = Vec::new();
        for q in self.questions() {
            for block in &q.stem.blocks {
                if let Block::Image(img) = block {
                    out.push(img.clone());
                }
            }
            if let Some(expl) = &q.explanation {
                for part in &expl.parts {
                    if let ExplanationPart::Content(Block::Image(img)) = part {
                        out.push(img.clone());
                    }
                }
            }
        }
        out
    }
}

/// A group of questions (TEMPLATE_SPEC §3.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub id: String,
    /// `None` only for the implicit `main` section.
    pub title: Option<String>,
    /// `true` for the implicit `main` section that holds questions placed
    /// before the first `@section`.
    pub implicit: bool,
    /// Line of the `@section` directive, or of the first question for the
    /// implicit section.
    pub line: usize,
    pub questions: Vec<Question>,
}

/// One `@question` block (TEMPLATE_SPEC §3.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub id: String,
    pub line: usize,
    /// Defaults to 1.
    pub points: u32,
    pub lo: Option<String>,
    pub k_level: Option<String>,
    pub topic: Option<String>,
    pub stem: Content,
    pub options: Vec<AnswerOption>,
    /// Correct option letters, sorted.
    pub answer: Vec<char>,
    /// `None` when the question has no `@explanation` or it is empty.
    pub explanation: Option<Explanation>,
}

impl Question {
    /// How many options the user must pick.
    pub fn select_count(&self) -> usize {
        self.answer.len()
    }
}

/// One `x) text` option line, with any continuation lines joined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnswerOption {
    pub letter: char,
    pub text: Vec<Span>,
    pub line: usize,
}

/// Formatted content of a `@stem` or the free parts of an `@explanation`
/// (TEMPLATE_SPEC §4).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Content {
    pub blocks: Vec<Block>,
}

/// A blank line or a change of kind ends a block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// Consecutive text lines; line breaks are kept as written.
    Paragraph {
        lines: Vec<Vec<Span>>,
    },
    Bullets {
        items: Vec<BulletItem>,
    },
    Quote {
        lines: Vec<Vec<Span>>,
    },
    Table(Table),
    Image(ImageRef),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BulletItem {
    /// 0 for `- `, 1 for `  - `.
    pub level: u8,
    pub text: Vec<Span>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub header: Vec<Vec<Span>>,
    pub align: Vec<Align>,
    pub rows: Vec<Vec<Vec<Span>>>,
}

/// Column alignment from the separator row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// `---`
    Auto,
    /// `:---`
    Left,
    /// `:---:`
    Center,
    /// `---:`
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageRef {
    pub description: String,
    pub path: String,
    pub line: usize,
}

/// A run of text with one style.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
}

impl Span {
    pub fn plain(text: impl Into<String>) -> Self {
        Span {
            text: text.into(),
            bold: false,
            italic: false,
        }
    }
}

/// `@explanation` content (TEMPLATE_SPEC §3.8), in source order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Explanation {
    pub parts: Vec<ExplanationPart>,
}

impl Explanation {
    /// The lines of every per-option note for `letter`, in source order.
    pub fn notes_for(&self, letter: char) -> Vec<&Vec<Span>> {
        self.parts
            .iter()
            .filter_map(|p| match p {
                ExplanationPart::OptionNote { letter: l, lines } if *l == letter => Some(lines),
                _ => None,
            })
            .flatten()
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExplanationPart {
    /// Free reasoning (paragraphs, lists, tables, images, ...).
    Content(Block),
    /// A per-option note starting with `x) `; inline text only.
    OptionNote { letter: char, lines: Vec<Vec<Span>> },
}
