//! Drawing EFF content (TEMPLATE_SPEC §4): inline spans, blocks and
//! explanations.

use eff::{Align, Block, Content, Explanation, ExplanationPart, Span, Table};
use eframe::egui::{self, Color32, RichText, text::LayoutJob};

use super::pictures::Pictures;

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

/// Narrowest a table column is squeezed to when the table is wider than
/// the space it has.
const MIN_TABLE_COLUMN: f32 = 24.0;

/// Horizontal alignment of a table cell for a column's alignment. `Auto` is
/// left, as in Markdown.
fn cell_align(align: Align) -> egui::Align {
    match align {
        Align::Auto | Align::Left => egui::Align::Min,
        Align::Center => egui::Align::Center,
        Align::Right => egui::Align::Max,
    }
}

/// Layout of a table cell for a column's alignment.
fn cell_layout(align: Align) -> egui::Layout {
    egui::Layout::top_down(cell_align(align))
}

/// Column widths for a table: each column is as wide as its widest cell.
/// If the columns plus a `gap` per column (cell margins) do not fit in
/// `available`, they
/// are shrunk in proportion (to at least [`MIN_TABLE_COLUMN`]) and the text
/// wraps.
fn table_column_widths(natural: &[f32], gap: f32, available: f32) -> Vec<f32> {
    let gaps = gap * natural.len() as f32;
    let total: f32 = natural.iter().sum();
    let room = (available - gaps).max(0.0);
    let scale = if total > room && total > 0.0 {
        room / total
    } else {
        1.0
    };
    natural
        .iter()
        .map(|w| {
            let w = w.ceil();
            if scale < 1.0 {
                (w * scale).floor().max(MIN_TABLE_COLUMN.min(w))
            } else {
                w
            }
        })
        .collect()
}

/// Draws a table. Each column is exactly as wide as its widest cell, and
/// cells are aligned within that width (a plain [`egui::Grid`] gives the
/// last column all the remaining width, so right-aligned text would drift
/// to the panel edge).
fn draw_table(ui: &mut egui::Ui, table: &Table) {
    let header: Vec<Vec<Span>> = table
        .header
        .iter()
        .map(|text| {
            text.iter()
                .map(|s| Span {
                    bold: true,
                    ..s.clone()
                })
                .collect()
        })
        .collect();
    let rows: Vec<&[Vec<Span>]> = std::iter::once(header.as_slice())
        .chain(table.rows.iter().map(Vec::as_slice))
        .collect();
    let columns = rows.iter().map(|row| row.len()).max().unwrap_or(0);
    let align = |column: usize| {
        let align = table.align.get(column).copied().unwrap_or(Align::Auto);
        let halign = match cell_align(align) {
            egui::Align::Min => egui::Align::LEFT,
            egui::Align::Center => egui::Align::Center,
            egui::Align::Max => egui::Align::RIGHT,
        };
        (cell_layout(align), halign)
    };
    let job = |ui: &egui::Ui, text: &[Span], column: usize, wrap: f32| {
        let mut job = spans_job(ui, None, text, None);
        job.wrap.max_width = wrap;
        job.halign = align(column).1;
        job
    };

    // First pass: the natural (unwrapped) width of every column.
    let mut natural = vec![0.0_f32; columns];
    for row in &rows {
        for (column, text) in row.iter().enumerate() {
            let job = job(ui, text, column, f32::INFINITY);
            let width = ui.fonts_mut(|f| f.layout_job(job)).size().x;
            if let Some(slot) = natural.get_mut(column) {
                *slot = slot.max(width);
            }
        }
    }
    let gap = ui.spacing().item_spacing.x;
    let widths = table_column_widths(&natural, gap, ui.available_width());

    // Second pass: lay out each cell at its column width.
    let galleys: Vec<Vec<std::sync::Arc<egui::Galley>>> = rows
        .iter()
        .map(|row| {
            row.iter()
                .enumerate()
                .map(|(column, text)| {
                    let wrap = widths.get(column).copied().unwrap_or(f32::INFINITY);
                    let job = job(ui, text, column, wrap);
                    ui.fonts_mut(|f| f.layout_job(job))
                })
                .collect()
        })
        .collect();

    egui::Grid::new(ui.next_auto_id())
        .striped(true)
        .num_columns(columns)
        .min_col_width(0.0)
        .show(ui, |ui| {
            for row in galleys {
                let height = row.iter().map(|g| g.size().y).fold(0.0, f32::max);
                for (column, galley) in row.into_iter().enumerate() {
                    let width = widths.get(column).copied().unwrap_or(galley.size().x);
                    let (layout, _) = align(column);
                    ui.allocate_ui_with_layout(egui::vec2(width, height), layout, |ui| {
                        ui.set_width(width);
                        ui.add(egui::Label::new(galley));
                    });
                }
                ui.end_row();
            }
        });
}

/// Draws one content block.
pub(super) fn block(ui: &mut egui::Ui, block: &Block, pictures: &Pictures) {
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
            egui::Frame::group(ui.style()).show(ui, |ui| draw_table(ui, table));
        }
        Block::Image(image) => {
            if !pictures.show(ui, &image.path, &image.description) {
                let text = RichText::new(format!("[Image: {}]", image.description)).italics();
                ui.add(egui::Label::new(text).wrap())
                    .on_hover_text("You can add this picture from the exam's page in the library.");
            }
        }
    }
}

/// Draws a stem or other formatted content, with space between blocks.
pub(super) fn content(ui: &mut egui::Ui, content: &Content, pictures: &Pictures) {
    for (i, b) in content.blocks.iter().enumerate() {
        if i > 0 {
            ui.add_space(6.0);
        }
        block(ui, b, pictures);
    }
}

/// Draws an explanation: free reasoning and per-option notes, in source
/// order.
pub(super) fn explanation(ui: &mut egui::Ui, explanation: &Explanation, pictures: &Pictures) {
    for (i, part) in explanation.parts.iter().enumerate() {
        if i > 0 {
            ui.add_space(4.0);
        }
        match part {
            ExplanationPart::Content(b) => block(ui, b, pictures),
            ExplanationPart::OptionNote { letter, lines } => {
                for (n, line) in lines.iter().enumerate() {
                    let prefix = (n == 0).then(|| format!("{letter}) "));
                    ui.add(egui::Label::new(spans_job(ui, prefix.as_deref(), line, None)).wrap());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_layout_follows_column_alignment() {
        let cross = |a| cell_layout(a).horizontal_align();
        assert_eq!(cross(Align::Auto), egui::Align::Min);
        assert_eq!(cross(Align::Left), egui::Align::Min);
        assert_eq!(cross(Align::Center), egui::Align::Center);
        assert_eq!(cross(Align::Right), egui::Align::Max);
    }

    #[test]
    fn table_columns_keep_their_natural_width_when_they_fit() {
        // Wide panel: no column takes the leftover space.
        let widths = table_column_widths(&[30.2, 50.0, 12.0], 8.0, 1000.0);
        assert_eq!(widths, vec![31.0, 50.0, 12.0]);
    }

    #[test]
    fn table_columns_shrink_to_fit_a_narrow_panel() {
        let widths = table_column_widths(&[300.0, 100.0], 10.0, 220.0);
        assert_eq!(widths, vec![150.0, 50.0]);
        // Never below the minimum (unless the text itself is narrower).
        let widths = table_column_widths(&[1000.0, 10.0], 0.0, 100.0);
        assert_eq!(widths, vec![99.0, 10.0]);
        let widths = table_column_widths(&[], 8.0, 100.0);
        assert!(widths.is_empty());
    }
}
