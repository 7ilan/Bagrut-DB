//! Where a question lies in its box, in pixels of the screen. Everything is known before anything is drawn.

use bagr_core::geom::Segment;

/// White space around the question in its box.
pub const PADDING: f32 = 20.0;
const PADDING_Y: f32 = 16.0;
/// What sticks out of the text column stays at least this far from the edge.
const EDGE: f32 = 8.0;
/// Between two parts of a question, as in `bagr_pdf::render_question`.
const SEGMENT_GAP: f32 = 0.016;

/// The text column in a box, the same for every question of an exam: one scale for all.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Column {
    pub x: u32,
    pub width: u32,
}

/// How far anything reaches out of the text column at the left and right, as a part of its width.
pub fn overhang<'a>(segments: impl Iterator<Item = &'a Segment>) -> [f32; 2] {
    segments.fold([0.0; 2], |[l, r], s| {
        let [a, b] = s.column;
        [l.max((a - s.rect[0]) / (b - a)), r.max((s.rect[2] - b) / (b - a))]
    })
}

/// `inside` = the width of the box without its border, in pixels of the screen.
pub fn column(inside: u32, scale: f32, overhang: [f32; 2]) -> Column {
    let inside = inside as f32;
    let mut width = inside;
    let mut left = 0.0;
    // The margins depend on the width and the other way round; this settles at once.
    for _ in 0..8 {
        let [l, r] = overhang.map(|o| (PADDING * scale).max(EDGE * scale + o * width));
        left = l;
        width = (inside - l - r).max(16.0);
    }
    Column { x: left.round() as u32, width: width.floor() as u32 }
}

/// Height of the white part of the box for a question that is drawn `width` wide.
pub fn height(segments: &[Segment], width: u32, scale: f32) -> u32 {
    let w = width as f32;
    let part = |s: &Segment| ((s.rect[3] - s.rect[1]) * w / (s.column[1] - s.column[0])).round().max(1.0);
    let gaps = segments.len().saturating_sub(1) as f32 * (w * SEGMENT_GAP).round();
    (segments.iter().map(part).sum::<f32>() + gaps + 2.0 * (PADDING_Y * scale).round()) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segment(rect: [f32; 4]) -> Segment {
        Segment { page: 0, column: [100.0, 500.0], rect, ..Default::default() }
    }

    #[test]
    fn one_column_for_all() {
        assert_eq!(column(858, 1.0, [0.013, 0.01]), Column { x: 20, width: 818 });
        assert_eq!(column(1287, 1.5, [0.0, 0.0]), Column { x: 30, width: 1227 });
        // A figure that reaches far out makes room for itself and stays inside.
        let c = column(858, 1.0, [0.008, 0.071]);
        assert!(c.x == 20 && c.width < 790);
        assert!(c.x as f32 + c.width as f32 * 1.071 <= 850.5, "{c:?}");
    }

    #[test]
    fn overhang_is_the_largest_of_all() {
        let s = [segment([96.0, 0.0, 480.0, 10.0]), segment([100.0, 0.0, 520.0, 10.0])];
        assert_eq!(overhang(s.iter()), [0.01, 0.05]);
        assert_eq!(overhang([segment([200.0, 0.0, 300.0, 1.0])].iter()), [0.0, 0.0]);
    }

    /// The boxes are laid out before the pictures arrive, so both have to agree to the pixel.
    #[test]
    fn height_is_that_of_the_picture() {
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let data = std::env::var_os("BAGRUT_DB_DATA").map_or(data, Into::into);
        let c = bagr_core::catalog::Catalog::embedded();
        let mut checked = 0;
        for id in ["35007-2004-6", "35807-2010-1", "35582-2017-1", "35572-2023-8", "35582-2026-6"] {
            let Ok(file) = bagr_pdf::PdfFile::open(&data.join("pdf").join(format!("{id}.pdf"))) else {
                eprintln!("skipped: no exam PDFs here");
                return;
            };
            let exam = c.exam_by_id(id).unwrap();
            let mut all: Vec<_> = c.questions_of(exam).map(|q| c.question(q).segments.clone()).collect();
            // No exam has a question on two pages yet; it must fit all the same.
            all.push([all[0].clone(), all[1].clone()].concat());
            for segments in all {
                for width in [690, 818, 1227] {
                    let b = bagr_pdf::render_question(&file, &segments, width).bitmap;
                    assert_eq!(b.height + 32, height(&segments, width, 1.0), "{id}");
                    checked += 1;
                }
            }
        }
        assert!(checked >= 75);
    }
}
