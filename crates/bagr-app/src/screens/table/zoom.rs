//! How large the table is. Nothing is scaled as a picture: every measure is worked out anew, letters never get too
//! small to read, and a button says less when it has less room.

use crate::{CellFace, TableSize};

/// What the buttons and the keys go through.
const STEPS: [f32; 13] = [0.35, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0, 1.15, 1.3, 1.5, 1.75, 2.0];
/// The smallest and largest table, zoom and text size together.
const LEAST: f32 = 0.35;
const MOST: f32 = 2.5;
/// Few papers do not get huge just because they would fit.
const LARGEST_FIT: f32 = 1.5;
/// No letter is smaller than this, and no column narrower.
const LETTER: f32 = 12.0;
const COLUMN: f32 = 36.0;
/// At the left, for the scroll bar, and under the last row.
pub const EDGE: f32 = 12.0;

/// What one notch of the wheel does. A pinch on a touchpad comes as many small parts of a notch.
const NOTCH: f32 = 1.1;

pub fn clamp(zoom: f32, text: f32) -> f32 {
    let (least, most) = (LEAST / text, (MOST / text).min(2.0));
    if zoom.is_finite() { zoom.clamp(least, most) } else { 1.0 }
}

/// The next step up or down; 0 is 100%.
pub fn step(zoom: f32, text: f32, steps: i32) -> f32 {
    let next = match steps {
        0 => Some(1.0),
        1.. => STEPS.into_iter().find(|s| *s > zoom * 1.01),
        _ => STEPS.into_iter().rev().find(|s| *s < zoom * 0.99),
    };
    clamp(next.unwrap_or(if steps > 0 { f32::MAX } else { 0.0 }), text)
}

pub fn wheel(zoom: f32, text: f32, notches: f32) -> f32 {
    let to = zoom * NOTCH.powf(notches);
    // The wheel comes through 100% and not past it.
    let to = if (zoom < 0.999 && to > 1.0)
        || (zoom > 1.001 && to < 1.0)
        || (to - 1.0).abs() < 0.02 && notches.abs() >= 1.0
    {
        1.0
    } else {
        to
    };
    clamp(to, text)
}

/// The narrowest a column gets.
fn least_column(e: f32) -> f32 {
    (96.0 * e).max(COLUMN)
}

fn labels(e: f32) -> (f32, f32) {
    ((86.0 * e).max(44.0).round(), (86.0 * e).max(46.0).round())
}

/// Every measure for a table `width` wide.
pub fn size(width: f32, papers: usize, zoom: f32, text_size: f32) -> TableSize {
    let e = clamp(zoom, text_size) * text_size;
    let (text, small, title) = ((14.0 * e).max(LETTER).round(), (12.0 * e).max(LETTER).round(), (20.0 * e).max(LETTER + 1.0).round());
    let (year, sitting) = labels(e);
    let gap_x = (5.0 * e).clamp(2.0, 8.0).round();
    let gap_y = (4.0 * e).clamp(2.0, 7.0).round();
    let row = (52.0 * e).max(26.0).round();
    let column = ((width - year - sitting - EDGE) / papers.max(1) as f32).max(least_column(e));

    // Widths and heights of the words in the font of the interface, bold, with some air.
    let (inside, high) = (column - 2.0 * gap_x - 6.0, row - 2.0 * gap_y);
    let (questions, solution, word) = (4.8 * text, 3.5 * small, 2.4 * small);
    let two = high >= 1.55 * text + 1.25 * small;
    let face = if inside >= questions + solution + 0.6 * text {
        CellFace::Line
    } else if two && inside >= questions {
        CellFace::Stack
    } else if inside >= questions + small {
        CellFace::Check
    } else if two && inside >= word {
        CellFace::Word
    } else {
        CellFace::Chip
    };
    let no_years = column < 3.1 * small;
    let pad = (9.0 * e).max(4.0).round();
    TableSize {
        row,
        column,
        gap_x,
        gap_y,
        year,
        sitting,
        band: (22.0 * e).max(20.0).round() + (8.0 * e).round(),
        head: (2.0 * pad + 1.2 * title + if no_years { 0.0 } else { 1.5 * small + 2.0 }).round(),
        pad,
        text,
        small,
        title,
        face,
        no_years,
        brief_years: column < 6.2 * small,
        brief_sittings: row < 1.35 * text + 1.25 * small + 9.0,
    }
}

/// The largest zoom with which all papers are on the screen, or the smallest there is.
pub fn fit(width: f32, papers: usize, text: f32) -> f32 {
    let fits = |zoom: f32| {
        let e = zoom * text;
        let (year, sitting) = labels(e);
        papers as f32 * least_column(e) + year + sitting + EDGE <= width
    };
    let (mut low, mut high) = (clamp(0.0, text), clamp(LARGEST_FIT, text));
    if fits(high) {
        return high;
    }
    for _ in 0..16 {
        let middle = (low + high) / 2.0;
        if fits(middle) { low = middle } else { high = middle }
    }
    low
}

/// What is seen of the table: the size of the part under the headings, and how far it is scrolled, sideways from the
/// right.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub width: f32,
    pub height: f32,
    pub offset: f32,
    pub from_right: f32,
}

/// `view` scrolled so that what lies under the point `at` stays there when the table goes from one size to another.
pub fn anchored(view: View, papers: usize, rows: usize, from: &TableSize, to: &TableSize, at: (f32, f32)) -> View {
    let y = at.1.clamp(0.0, view.height);
    let row = (view.offset + y) / from.row;
    // The headings above grow and shrink too. Every paper belongs to a group, so there is always a band.
    let lower = to.head + to.band - from.head - from.band;
    let y = (y - lower).max(0.0).min(if y > 0.0 { f32::MAX } else { 0.0 });
    let bottom = (rows as f32 * to.row + EDGE - (view.height - lower)).max(0.0);

    // From the right edge. The labels stay in place, so over them it is the first column that is seen.
    let x = (view.width - at.0).clamp(0.0, view.width);
    let (old, new) = (from.year + from.sitting, to.year + to.sitting);
    let column = (view.from_right + (x - old).max(0.0)) / from.column;
    let hidden = (papers as f32 * to.column + new + EDGE - view.width).max(0.0);
    View {
        offset: (row * to.row - y).clamp(0.0, bottom),
        from_right: (column * to.column - (x - new).max(0.0)).clamp(0.0, hidden),
        ..view
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_100_percent_it_is_the_design() {
        let s = size(1157.0, 28, 1.0, 1.0);
        assert_eq!((s.row, s.column, s.gap_x, s.gap_y), (52.0, 96.0, 5.0, 4.0));
        assert_eq!((s.year, s.sitting, s.band, s.head), (86.0, 86.0, 30.0, 62.0));
        assert_eq!((s.text, s.small, s.title, s.face), (14.0, 12.0, 20.0, CellFace::Stack));
        assert!(!s.brief_years && !s.brief_sittings);
    }

    #[test]
    fn steps_and_limits() {
        assert_eq!((step(1.0, 1.0, 1), step(1.0, 1.0, -1), step(0.42, 1.0, 0)), (1.15, 0.9, 1.0));
        assert_eq!((step(2.0, 1.0, 1), step(0.35, 1.0, -1)), (2.0, 0.35), "the ends");
        assert_eq!((step(0.97, 1.0, 1), step(1.03, 1.0, -1)), (1.0, 1.0));
        assert_eq!((clamp(9.0, 1.0), clamp(0.0, 1.0), clamp(f32::NAN, 1.0)), (2.0, 0.35, 1.0));
        // Larger text leaves the smallest and the largest table as they are.
        assert!((clamp(0.0, 1.5) * 1.5 - LEAST).abs() < 1e-5 && (clamp(9.0, 1.5) * 1.5 - MOST).abs() < 1e-5);
        let mut z = 0.35;
        for _ in 0..40 {
            z = step(z, 1.0, 1);
        }
        assert_eq!(z, 2.0);
    }

    #[test]
    fn the_wheel() {
        assert!((wheel(1.0, 1.0, 1.0) - 1.1).abs() < 1e-5);
        assert_eq!((wheel(1.05, 1.0, -1.0), wheel(0.95, 1.0, 1.0)), (1.0, 1.0), "stops at 100%");
        assert!(wheel(1.0, 1.0, -1.0) < 0.95 && wheel(1.0, 1.0, 0.1) > 1.005);
        assert_eq!((wheel(2.0, 1.0, 3.0), wheel(0.35, 1.0, -3.0)), (2.0, 0.35));
    }

    #[test]
    fn letters_stay_legible_and_buttons_say_less() {
        let mut last = None;
        for i in 0..=165 {
            let zoom = 0.35 + i as f32 * 0.01;
            let s = size(1157.0, 28, zoom, 1.0);
            assert!(s.small >= LETTER && s.text >= LETTER && s.column >= COLUMN);
            assert!(s.row - 2.0 * s.gap_y >= 1.5 * s.text, "one line fits at {zoom}");
            if matches!(s.face, CellFace::Stack | CellFace::Word) {
                assert!(s.row - 2.0 * s.gap_y >= 1.55 * s.text + 1.25 * s.small);
            }
            assert!(last.is_none_or(|row| row <= s.row), "never smaller while the zoom grows");
            last = Some(s.row);
        }
        let face = |papers, zoom| size(1157.0, papers, zoom, 1.0).face;
        assert_eq!((face(28, 0.35), face(28, 2.0)), (CellFace::Chip, CellFace::Stack));
        assert_eq!((face(4, 1.0), face(4, 0.5)), (CellFace::Line, CellFace::Line), "wide columns say it in full");
    }

    #[test]
    fn columns_fill_the_width() {
        for (width, papers, zoom) in [(1157.0, 8, 0.6), (2020.0, 12, 1.0), (1157.0, 1, 1.0), (2020.0, 28, 0.5)] {
            let s = size(width, papers, zoom, 1.0);
            let all = s.column * papers as f32 + s.year + s.sitting + EDGE;
            assert!((all - width).abs() < 0.1, "{all} of {width}");
        }
    }

    #[test]
    fn fitting() {
        for (width, papers, text) in [(1157.0, 28, 1.0), (1157.0, 12, 1.0), (2020.0, 28, 1.0), (2020.0, 28, 1.5)] {
            let zoom = fit(width, papers, text);
            let all = |z| {
                let s = size(width, papers, z, text);
                s.column * papers as f32 + s.year + s.sitting + EDGE
            };
            assert!(all(zoom) <= width + 0.1, "{papers} papers in {width}");
            assert!(all(zoom * 1.03) > width + 1.0, "it could be larger");
        }
        assert_eq!(fit(700.0, 28, 1.0), 0.35, "not smaller than can be read");
        assert_eq!(fit(1157.0, 1, 1.0), 1.5);
    }

    #[test]
    fn the_point_under_the_pointer_stays() {
        let view = View { width: 1157.0, height: 700.0, offset: 900.0, from_right: 600.0 };
        let at = (400.0, 250.0);
        // Which row and column are under the pointer, in parts.
        let under = |v: &View, s: &TableSize| {
            let y = at.1 - (s.head + s.band - 92.0);
            ((v.offset + y) / s.row, (v.from_right + v.width - at.0 - s.year - s.sitting) / s.column)
        };
        let from = size(view.width, 28, 1.0, 1.0);
        for zoom in [0.8, 0.9, 1.1, 1.5, 2.0] {
            let to = size(view.width, 28, zoom, 1.0);
            let new = anchored(view, 28, 70, &from, &to, at);
            let (a, b) = (under(&view, &from), under(&new, &to));
            assert!((a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01, "{zoom}: {a:?} {b:?}");
        }
        // At the beginning it stays at the beginning, and it never leaves the table.
        let start = View { offset: 0.0, from_right: 0.0, ..view };
        let to = size(view.width, 28, 0.35, 1.0);
        assert_eq!(anchored(start, 28, 70, &from, &to, (1157.0, 0.0)), start);
        let end = View { offset: 70.0 * 52.0 + EDGE - 700.0, from_right: 1715.0, ..view };
        let new = anchored(end, 28, 70, &from, &to, (0.0, 700.0));
        assert!(new.offset <= 70.0 * to.row + EDGE - 700.0 && new.from_right <= 10.0, "{new:?}");
    }
}
