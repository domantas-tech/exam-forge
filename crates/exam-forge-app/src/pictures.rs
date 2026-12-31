//! The pictures of an exam: which ones it refers to, and cutting them out of
//! a drawn PDF page (TEMPLATE_SPEC §4.2).
//!
//! This module has no GUI dependencies and is unit-tested directly.

use std::io::Cursor;

use eff::{Block, Exam, Explanation, ExplanationPart};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::{self, FilterType};
use image::{ImageFormat, RgbImage};

/// Largest stored picture: 5 MB (TEMPLATE_SPEC §4.2).
pub const MAX_PICTURE_BYTES: usize = 5 * 1024 * 1024;

/// Smallest side of a picture, in pixels. Anything smaller is a slip of the
/// mouse.
const MIN_CROP_PIXELS: u32 = 12;

const JPEG_QUALITY: u8 = 92;

/// A picture the exam refers to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PictureSlot {
    /// The path in the exam, for example `images/q23-diagram.png`.
    pub path: String,
    pub description: String,
    /// IDs of the questions that use it, in file order.
    pub questions: Vec<String>,
}

impl PictureSlot {
    /// "Question A23" or "Questions A23, A24".
    pub fn questions_label(&self) -> String {
        let noun = if self.questions.len() == 1 {
            "Question"
        } else {
            "Questions"
        };
        format!("{noun} {}", self.questions.join(", "))
    }
}

/// Every picture the exam refers to, once per path, in file order.
pub fn slots(exam: &Exam) -> Vec<PictureSlot> {
    let mut slots: Vec<PictureSlot> = Vec::new();
    for question in exam.questions() {
        let explanation = question
            .explanation
            .iter()
            .flat_map(|e: &Explanation| &e.parts)
            .filter_map(|part| match part {
                ExplanationPart::Content(block) => Some(block),
                ExplanationPart::OptionNote { .. } => None,
            });
        for block in question.stem.blocks.iter().chain(explanation) {
            let Block::Image(image) = block else {
                continue;
            };
            match slots.iter_mut().find(|s| s.path == image.path) {
                Some(slot) => {
                    if !slot.questions.contains(&question.id) {
                        slot.questions.push(question.id.clone());
                    }
                }
                None => slots.push(PictureSlot {
                    path: image.path.clone(),
                    description: image.description.clone(),
                    questions: vec![question.id.clone()],
                }),
            }
        }
    }
    slots
}

/// A rectangle on a page, as fractions of its width and height. The corners
/// may be in any order and may lie outside the page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Selection {
    pub from: (f32, f32),
    pub to: (f32, f32),
}

impl Selection {
    /// Left, top, width and height in pixels on a page of this size, or
    /// `None` when the selection is too small to be a picture.
    fn pixels(&self, width: u32, height: u32) -> Option<(u32, u32, u32, u32)> {
        // Clamping to 0..=1 first keeps the casts in range (NaN becomes 0).
        let at = |fraction: f32, size: u32| (fraction.clamp(0.0, 1.0) * size as f32).round() as u32;
        let (x1, x2) = (at(self.from.0, width), at(self.to.0, width));
        let (y1, y2) = (at(self.from.1, height), at(self.to.1, height));
        let (w, h) = (x1.abs_diff(x2), y1.abs_diff(y2));
        (w >= MIN_CROP_PIXELS && h >= MIN_CROP_PIXELS).then(|| (x1.min(x2), y1.min(y2), w, h))
    }

    pub fn is_big_enough(&self, page: &RgbImage) -> bool {
        self.pixels(page.width(), page.height()).is_some()
    }
}

/// Cuts the selection out of a page and encodes it as PNG or JPEG, whichever
/// the path asks for. `Err` is a user-facing message.
pub fn crop(page: &RgbImage, selection: Selection, path: &str) -> Result<Vec<u8>, String> {
    let (x, y, w, h) = selection
        .pixels(page.width(), page.height())
        .ok_or("Drag a larger rectangle around the picture.")?;
    let mut picture = imageops::crop_imm(page, x, y, w, h).to_image();
    loop {
        let bytes = encode(&picture, path)?;
        if bytes.len() <= MAX_PICTURE_BYTES {
            return Ok(bytes);
        }
        // Too large (a big photo as PNG): shrink until it fits.
        let (w, h) = (picture.width() * 3 / 4, picture.height() * 3 / 4);
        if w < MIN_CROP_PIXELS || h < MIN_CROP_PIXELS {
            return Err("The picture is too large to store. Select a smaller area.".to_string());
        }
        picture = imageops::resize(&picture, w, h, FilterType::Triangle);
    }
}

fn encode(picture: &RgbImage, path: &str) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let is_png = path.to_ascii_lowercase().ends_with(".png");
    let result = if is_png {
        picture.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
    } else {
        picture.write_with_encoder(JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY))
    };
    result
        .map(|()| bytes)
        .map_err(|err| format!("The picture could not be saved: {err}"))
}

/// Is this a PNG or JPEG picture that can be shown?
pub fn is_readable(bytes: &[u8]) -> bool {
    image::load_from_memory(bytes).is_ok()
}

/// Decodes a stored picture, shrunk if needed so that no side is longer than
/// `max_side`. `None` when the data is damaged.
pub fn decode(bytes: &[u8], max_side: u32) -> Option<RgbImage> {
    let picture = image::load_from_memory(bytes).ok()?.into_rgb8();
    Some(fit(picture, max_side))
}

/// Shrinks a picture so that no side is longer than `max_side`.
pub fn fit(picture: RgbImage, max_side: u32) -> RgbImage {
    let (w, h) = picture.dimensions();
    let longest = w.max(h);
    if longest <= max_side || longest == 0 {
        return picture;
    }
    let scale = f64::from(max_side) / f64::from(longest);
    let side = |s: u32| ((f64::from(s) * scale) as u32).max(1);
    imageops::resize(&picture, side(w), side(h), FilterType::Triangle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn select(x1: f32, y1: f32, x2: f32, y2: f32) -> Selection {
        Selection {
            from: (x1, y1),
            to: (x2, y2),
        }
    }

    /// 200 × 100, left half red, right half blue.
    fn page() -> RgbImage {
        RgbImage::from_fn(200, 100, |x, _| {
            if x < 100 {
                Rgb([255, 0, 0])
            } else {
                Rgb([0, 0, 255])
            }
        })
    }

    #[test]
    fn slots_are_unique_by_path_and_name_their_questions() {
        let question = |id: &str, explanation: &str| {
            format!(
                "@question {id}\n@stem\nQ\n![Shared](images/a.png)\n@options\na) A\nb) B\n\
                 @answer a\n{explanation}"
            )
        };
        let text = format!(
            "@exam-forge 1\ntitle: T\nquestion_count: 2\n{}{}@end-exam\n",
            question(
                "1",
                "@explanation\n![Shared](images/a.png)\n![Only here](images/b.jpg)\n"
            ),
            question("2", "")
        );
        let exam = eff::parse_eff(&text).exam.unwrap();
        let slots = slots(&exam);
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[0].path, "images/a.png");
        assert_eq!(slots[0].questions_label(), "Questions 1, 2");
        assert_eq!(slots[1].description, "Only here");
        assert_eq!(slots[1].questions_label(), "Question 1");
    }

    #[test]
    fn crop_cuts_the_selected_part_in_any_drag_direction() {
        for s in [select(0.6, 0.2, 0.9, 0.7), select(0.9, 0.7, 0.6, 0.2)] {
            let bytes = crop(&page(), s, "images/x.PNG").unwrap();
            assert!(bytes.starts_with(b"\x89PNG"));
            let picture = decode(&bytes, 1000).unwrap();
            assert_eq!(picture.dimensions(), (60, 50));
            assert!(picture.pixels().all(|p| *p == Rgb([0, 0, 255])));
        }
    }

    #[test]
    fn jpeg_paths_get_jpeg_data() {
        for path in ["images/x.jpg", "images/x.JPEG"] {
            let bytes = crop(&page(), select(0.0, 0.0, 1.0, 1.0), path).unwrap();
            assert!(bytes.starts_with(b"\xFF\xD8\xFF"), "{path}");
        }
    }

    #[test]
    fn selections_are_clamped_and_tiny_ones_refused() {
        let bytes = crop(&page(), select(-5.0, -1.0, 9.0, 2.0), "images/x.png").unwrap();
        assert_eq!(decode(&bytes, 1000).unwrap().dimensions(), (200, 100));
        for s in [
            select(0.5, 0.5, 0.51, 0.9),
            select(2.0, 0.0, 3.0, 1.0),
            select(f32::NAN, 0.0, 0.0, 1.0),
        ] {
            assert!(!s.is_big_enough(&page()));
            assert!(crop(&page(), s, "images/x.png").is_err());
        }
    }

    #[test]
    fn huge_pictures_are_shrunk_to_the_limit() {
        // Noise does not compress, so this is about 12 MB as PNG.
        let mut seed = 1_u32;
        let noise = RgbImage::from_fn(2000, 2000, |_, _| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let [a, b, c, _] = (seed >> 7).to_le_bytes();
            Rgb([a, b, c])
        });
        let bytes = crop(&noise, select(0.0, 0.0, 1.0, 1.0), "images/x.png").unwrap();
        assert!(bytes.len() <= MAX_PICTURE_BYTES);
        assert!(decode(&bytes, 5000).unwrap().width() < 2000);
    }

    #[test]
    fn decode_shrinks_and_rejects_damaged_data() {
        let bytes = crop(&page(), select(0.0, 0.0, 1.0, 1.0), "images/x.png").unwrap();
        assert_eq!(decode(&bytes, 50).unwrap().dimensions(), (50, 25));
        assert!(decode(b"not a picture", 50).is_none());
        assert!(decode(&bytes[..bytes.len() / 2], 50).is_none());
    }
}
