//! Drawing EFF content (TEMPLATE_SPEC §4): inline spans, blocks and
//! explanations.

use eff::{Block, Content, Explanation, ExplanationPart, Span};
use eframe::egui::{self, Color32, RichText, text::LayoutJob};

/// Width of one bullet indentation level.
const BULLET_INDENT: f32 = 18.0;

/// Builds a layout job from styled spans, optionally starting with plain
/// `prefix` text and drawn in `color`.
pub(super) fn spans_job(
    ui: &egui::Ui,
    prefix: Option<&str>,
    spans: &[Span],
    color: Option<Color32>,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    let style = ui.style();
    let mut append = |text: RichText| {
        let text = match color {
            Some(color) => text.color(color),
            None => text,
        };
        text.append_to(
            &mut job,
            style,
            egui::FontSelection::Default,
            egui::Align::Center,
        );
    };
    if let Some(prefix) = prefix {
        append(RichText::new(prefix));
    }
    for span in spans {
        let mut text = RichText::new(&span.text);
        if span.bold {
            text = text.strong();
        }
        if span.italic {
            text = text.italics();
        }
        append(text);
    }
    job
}

/// Draws one line of styled spans, wrapping at the available width.
pub(super) fn spans(ui: &mut egui::Ui, spans: &[Span]) {
    ui.add(egui::Label::new(spans_job(ui, None, spans, None)).wrap());
}

/// Draws one content block.
pub(super) fn block(ui: &mut egui::Ui, block: &Block) {
    match block {
        Block::Paragraph { lines } => {
            for line in lines {
                spans(ui, line);
            }
        }
        Block::Quote { lines } => {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                for line in lines {
                    spans(ui, line);
                }
            });
        }
        Block::Bullets { items } => {
            for item in items {
                ui.horizontal(|ui| {
                    ui.add_space(f32::from(item.level) * BULLET_INDENT);
                    ui.label("•");
                    spans(ui, &item.text);
                });
            }
        }
        Block::Table(table) => {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                egui::Grid::new(ui.next_auto_id())
                    .striped(true)
                    .num_columns(table.header.len())
                    .show(ui, |ui| {
                        for cell in &table.header {
                            let bold: Vec<Span> = cell
                                .iter()
                                .map(|s| Span {
                                    bold: true,
                                    ..s.clone()
                                })
                                .collect();
                            spans(ui, &bold);
                        }
                        ui.end_row();
                        for row in &table.rows {
                            for cell in row {
                                spans(ui, cell);
                            }
                            ui.end_row();
                        }
                    });
            });
        }
        Block::Image(image) => {
            ui.label(RichText::new(format!("[Image: {}]", image.description)).italics())
                .on_hover_text(format!("Pictures are not shown yet. File: {}", image.path));
        }
    }
}

/// Draws a stem or other formatted content, with space between blocks.
pub(super) fn content(ui: &mut egui::Ui, content: &Content) {
    for (i, b) in content.blocks.iter().enumerate() {
        if i > 0 {
            ui.add_space(6.0);
        }
        block(ui, b);
    }
}

/// Draws an explanation: free reasoning and per-option notes, in source
/// order.
pub(super) fn explanation(ui: &mut egui::Ui, explanation: &Explanation) {
    for (i, part) in explanation.parts.iter().enumerate() {
        if i > 0 {
            ui.add_space(4.0);
        }
        match part {
            ExplanationPart::Content(b) => block(ui, b),
            ExplanationPart::OptionNote { letter, lines } => {
                for (n, line) in lines.iter().enumerate() {
                    let prefix = (n == 0).then(|| format!("{letter}) "));
                    ui.add(egui::Label::new(spans_job(ui, prefix.as_deref(), line, None)).wrap());
                }
            }
        }
    }
}
