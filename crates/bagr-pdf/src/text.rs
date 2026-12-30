//! Hebrew text: markup, bidi, shaping, wrapping and stacked fractions.

use rustybuzz::{Direction, Face, UnicodeBuffer};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::OnceLock;
use unicode_bidi::{BidiInfo, Level};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum FontId {
    Regular,
    Bold,
    /// Greek, mathematical signs and anything else David Libre lacks, from the system.
    Fallback,
}

pub(crate) struct FontData {
    face: Face<'static>,
    pub krilla: krilla::text::Font,
}

impl FontId {
    pub(crate) fn data(self) -> Option<&'static FontData> {
        static REGULAR: OnceLock<Option<FontData>> = OnceLock::new();
        static BOLD: OnceLock<Option<FontData>> = OnceLock::new();
        static FALLBACK: OnceLock<Option<FontData>> = OnceLock::new();
        fn load(bytes: &'static [u8]) -> Option<FontData> {
            Some(FontData {
                face: Face::from_slice(bytes, 0)?,
                krilla: krilla::text::Font::new(krilla::Data::from(bytes.to_vec()), 0)?,
            })
        }
        match self {
            FontId::Regular => REGULAR
                .get_or_init(|| load(include_bytes!("../assets/fonts/DavidLibre-Regular.ttf"))),
            FontId::Bold => {
                BOLD.get_or_init(|| load(include_bytes!("../assets/fonts/DavidLibre-Bold.ttf")))
            }
            FontId::Fallback => FALLBACK.get_or_init(|| {
                let dir = std::env::var_os("WINDIR").unwrap_or("C:\\Windows".into());
                let fonts = std::path::Path::new(&dir).join("Fonts");
                // Loaded once and kept for the life of the program.
                ["times.ttf", "seguisym.ttf"].iter().find_map(|f| {
                    load(Box::leak(
                        std::fs::read(fonts.join(f)).ok()?.into_boxed_slice(),
                    ))
                })
            }),
        }
        .as_ref()
    }

    fn has(self, c: char) -> bool {
        self.data().is_some_and(|f| f.face.glyph_index(c).is_some())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Style {
    pub size: f32,
    pub bold: bool,
    /// 0 = black, 1 = white.
    pub gray: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Align {
    Right,
    Center,
    Left,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Glyph {
    pub id: u32,
    /// Advance and offsets as a part of the font size.
    pub advance: f32,
    pub dx: f32,
    pub dy: f32,
    pub range: Range<usize>,
}

/// Glyphs in visual order that share a font and a baseline.
#[derive(Clone, Debug)]
pub(crate) struct Run {
    pub font: FontId,
    pub size: f32,
    pub x: f32,
    /// Below the line's baseline.
    pub y: f32,
    pub text: String,
    pub glyphs: Vec<Glyph>,
}

/// A horizontal stroke: underline, fraction bar or a blank to write on.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rule {
    pub x0: f32,
    pub x1: f32,
    /// Centre of the stroke, below the baseline.
    pub y: f32,
    pub thickness: f32,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Line {
    pub width: f32,
    pub ascent: f32,
    pub descent: f32,
    pub runs: Vec<Run>,
    pub rules: Vec<Rule>,
}

impl Line {
    pub fn height(&self) -> f32 {
        self.ascent + self.descent
    }

    /// Left and right end of the letters.
    pub fn extent(&self) -> Option<[f32; 2]> {
        let ends = self.runs.iter().map(|r| {
            [
                r.x,
                r.x + r.size * r.glyphs.iter().map(|g| g.advance).sum::<f32>(),
            ]
        });
        ends.reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])])
    }

    pub fn shift(&mut self, dx: f32) {
        self.runs.iter_mut().for_each(|r| r.x += dx);
        for r in &mut self.rules {
            r.x0 += dx;
            r.x1 += dx;
        }
    }
}

impl Hash for Line {
    fn hash<H: Hasher>(&self, h: &mut H) {
        for r in &self.runs {
            (
                r.font,
                r.size.to_bits(),
                r.x.to_bits(),
                r.y.to_bits(),
                &r.text,
            )
                .hash(h);
        }
        for r in &self.rules {
            [r.x0, r.x1, r.y, r.thickness].map(f32::to_bits).hash(h);
        }
    }
}

/// Ascent and descent of a line box, in ems. Hebrew letters are about 0.6 em high; lamed and brackets reach higher.
const ASCENT: f32 = 0.78;
const DESCENT: f32 = 0.24;
/// Space between two lines of a paragraph, in ems.
pub(crate) const LEADING: f32 = 0.45;

const FRACTION_SIZE: f32 = 0.85;

#[derive(Clone, Debug, PartialEq)]
enum Piece {
    Text,
    /// Whole part, numerator, denominator.
    Fraction(String, String, String),
}

/// One character of the text to lay out. A fraction is one unit, so it can never break.
#[derive(Clone, Debug, PartialEq)]
struct Unit {
    /// What the bidi algorithm sees: a digit in place of a fraction.
    c: char,
    piece: Piece,
    underline: bool,
}

fn parse(text: &str) -> Vec<Unit> {
    let mut out: Vec<Unit> = Vec::new();
    let mut underline = false;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if let Some(tail) = rest.strip_prefix("__") {
            // Without a partner the underscores are ordinary text (a hand-made blank, for instance).
            let run = rest.len() - rest.trim_start_matches('_').len();
            if run == 2 && (underline || tail.contains("__")) {
                underline = !underline;
                rest = tail;
            } else {
                out.extend(std::iter::repeat_n(
                    Unit {
                        c: '_',
                        piece: Piece::Text,
                        underline,
                    },
                    run,
                ));
                rest = &rest[run..];
            }
            continue;
        }
        if c == '{'
            && let Some(end) = rest.find('}')
            && let Some(f) = fraction(&rest[1..end])
        {
            out.push(Unit {
                c: '1',
                piece: f,
                underline,
            });
            rest = &rest[end + 1..];
            continue;
        }
        rest = &rest[c.len_utf8()..];
        if let Some((n, d)) = vulgar(c) {
            // The digits before it are its whole part.
            let digits = out
                .iter()
                .rev()
                .take_while(|u| {
                    u.piece == Piece::Text && u.c.is_ascii_digit() && u.underline == underline
                })
                .count();
            let whole = out
                .split_off(out.len() - digits)
                .iter()
                .map(|u| u.c)
                .collect();
            out.push(Unit {
                c: '1',
                piece: Piece::Fraction(whole, n.into(), d.into()),
                underline,
            });
        } else {
            let c = if c == '\t' { ' ' } else { c };
            out.push(Unit {
                c,
                piece: Piece::Text,
                underline,
            });
        }
    }
    out
}

/// `33 1/3` or `1/3`.
fn fraction(body: &str) -> Option<Piece> {
    let (left, den) = body.split_once('/')?;
    let (whole, num) = left
        .trim()
        .rsplit_once(char::is_whitespace)
        .unwrap_or(("", left.trim()));
    let ok = |s: &str| !s.is_empty() && !s.contains(['{', '/', '\n']);
    (ok(num) && ok(den.trim()))
        .then(|| Piece::Fraction(whole.trim().into(), num.into(), den.trim().into()))
}

fn vulgar(c: char) -> Option<(&'static str, &'static str)> {
    Some(match c {
        '½' => ("1", "2"),
        '⅓' => ("1", "3"),
        '⅔' => ("2", "3"),
        '¼' => ("1", "4"),
        '¾' => ("3", "4"),
        '⅕' => ("1", "5"),
        '⅖' => ("2", "5"),
        '⅗' => ("3", "5"),
        '⅘' => ("4", "5"),
        '⅙' => ("1", "6"),
        '⅚' => ("5", "6"),
        '⅛' => ("1", "8"),
        '⅜' => ("3", "8"),
        '⅝' => ("5", "8"),
        '⅞' => ("7", "8"),
        _ => return None,
    })
}

fn shape(text: &str, font: FontId, size: f32, rtl: bool) -> (Run, f32) {
    let mut run = Run {
        font,
        size,
        x: 0.0,
        y: 0.0,
        text: text.to_owned(),
        glyphs: Vec::new(),
    };
    let Some(data) = font.data() else {
        return (run, 0.0);
    };
    let upem = data.face.units_per_em() as f32;
    let mut buffer = UnicodeBuffer::new();
    buffer.push_str(text);
    buffer.guess_segment_properties();
    buffer.set_direction(if rtl {
        Direction::RightToLeft
    } else {
        Direction::LeftToRight
    });
    let shaped = rustybuzz::shape(&data.face, &[], buffer);
    let mut starts: Vec<usize> = shaped
        .glyph_infos()
        .iter()
        .map(|g| g.cluster as usize)
        .collect();
    starts.sort_unstable();
    starts.dedup();
    let mut width = 0.0;
    for (info, pos) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
        let start = info.cluster as usize;
        let end = starts[starts.partition_point(|&s| s <= start)..]
            .first()
            .copied()
            .unwrap_or(text.len());
        let advance = pos.x_advance as f32 / upem;
        width += advance * size;
        run.glyphs.push(Glyph {
            id: info.glyph_id,
            advance,
            dx: pos.x_offset as f32 / upem,
            dy: pos.y_offset as f32 / upem,
            range: start..end,
        });
    }
    (run, width)
}

fn font_for(c: char, style: &Style) -> FontId {
    let main = if style.bold {
        FontId::Bold
    } else {
        FontId::Regular
    };
    if main.has(c)
        || c.is_control()
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        || !FontId::Fallback.has(c)
    {
        main
    } else {
        FontId::Fallback
    }
}

/// Draws a stretch of one direction at `x`; returns its width.
fn place(units: &[Unit], rtl: bool, style: &Style, x: f32, line: &mut Line) -> f32 {
    let mut parts: Vec<&[Unit]> = units
        .chunk_by(|a, b| {
            a.piece == Piece::Text
                && b.piece == Piece::Text
                && a.underline == b.underline
                && font_for(a.c, style) == font_for(b.c, style)
        })
        .collect();
    if rtl {
        parts.reverse();
    }
    let mut at = x;
    for part in parts {
        let start = at;
        let mut under = 0.14 * style.size;
        match &part[0].piece {
            Piece::Text => {
                let text: String = part.iter().map(|u| u.c).collect();
                let (mut run, w) = shape(&text, font_for(part[0].c, style), style.size, rtl);
                run.x = at;
                line.runs.push(run);
                at += w;
            }
            Piece::Fraction(whole, num, den) => {
                at += place_fraction([whole, num, den], style, at, line);
                under = 0.36 * style.size;
            }
        }
        if part[0].underline {
            line.rules.push(Rule {
                x0: start,
                x1: at,
                y: under,
                thickness: 0.05 * style.size,
            });
        }
    }
    at - x
}

fn place_fraction([whole, num, den]: [&str; 3], style: &Style, x: f32, line: &mut Line) -> f32 {
    let em = style.size;
    let small = em * FRACTION_SIZE;
    let mut at = x;
    let mut put = |text: &str, size: f32, x: f32, y: f32, centre: Option<f32>| {
        let mut w = 0.0;
        let chars: Vec<char> = text.chars().collect();
        let runs: Vec<_> = chars
            .chunk_by(|a, b| font_for(*a, style) == font_for(*b, style))
            .map(|p| {
                shape(
                    &p.iter().collect::<String>(),
                    font_for(p[0], style),
                    size,
                    false,
                )
            })
            .collect();
        let total: f32 = runs.iter().map(|r| r.1).sum();
        let from = centre.map_or(x, |box_width| x + (box_width - total) / 2.0);
        for (mut run, rw) in runs {
            run.x = from + w;
            run.y = y;
            w += rw;
            line.runs.push(run);
        }
    };
    let width = |text: &str, size: f32| -> f32 {
        text.chars()
            .map(|c| shape(c.encode_utf8(&mut [0; 4]), font_for(c, style), size, false).1)
            .sum()
    };
    if !whole.is_empty() {
        put(whole, em, at, 0.0, None);
        at += width(whole, em) + 0.08 * em;
    } else {
        at += 0.04 * em;
    }
    let bar = width(num, small).max(width(den, small)) + 0.10 * em;
    // The bar sits at half the height of the digits.
    let axis = 0.30 * em;
    let digit = 0.60 * small;
    put(num, small, at, -(axis + 0.11 * em), Some(bar));
    put(den, small, at, -(axis - 0.11 * em) + digit, Some(bar));
    line.rules.push(Rule {
        x0: at,
        x1: at + bar,
        y: -axis,
        thickness: 0.04 * em,
    });
    line.ascent = line.ascent.max(axis + 0.13 * em + digit);
    line.descent = line.descent.max(digit + 0.13 * em - axis);
    at + bar + 0.04 * em - x
}

fn is_hebrew(c: char) -> bool {
    matches!(c, '\u{0590}'..='\u{08ff}' | '\u{fb1d}'..='\u{fdff}')
}

/// Lays out one line in visual order, starting at x = 0.
fn set_line(
    info: &BidiInfo,
    bytes: Range<usize>,
    units: &[Unit],
    index: &[usize],
    style: &Style,
) -> Line {
    let mut line = Line {
        ascent: ASCENT * style.size,
        descent: DESCENT * style.size,
        ..Default::default()
    };
    if bytes.is_empty() {
        return line;
    }
    let (levels, runs) = info.visual_runs(&info.paragraphs[0], bytes);
    for run in runs {
        let units = &units[index[run.start]..index[run.end]];
        line.width += place(
            units,
            levels[run.start].is_rtl(),
            style,
            line.width,
            &mut line,
        );
    }
    // One stroke under words that are underlined together.
    line.rules.sort_by(|a, b| a.x0.total_cmp(&b.x0));
    line.rules.dedup_by(|b, a| {
        let join =
            a.y == b.y && a.thickness == b.thickness && a.y > 0.0 && (b.x0 - a.x1).abs() < 0.01;
        if join {
            a.x1 = b.x1;
        }
        join
    });
    line
}

/// Breaks `text` into lines no wider than `width` and sets them. `x` = 0 is the left edge of the text area.
/// A text with any Hebrew runs right to left, whatever its first letter is.
pub(crate) fn set(text: &str, style: &Style, width: f32, align: Align) -> Vec<Line> {
    let mut lines = Vec::new();
    for paragraph in text.trim_end().split('\n') {
        let units = parse(paragraph.trim_end_matches('\r'));
        let logical: String = units.iter().map(|u| u.c).collect();
        // Byte offset -> unit; valid at character boundaries.
        let mut index = vec![0; logical.len() + 1];
        let mut offsets = Vec::with_capacity(units.len() + 1);
        for (n, (b, _)) in logical.char_indices().enumerate() {
            index[b] = n;
            offsets.push(b);
        }
        index[logical.len()] = units.len();
        offsets.push(logical.len());

        let rtl = logical.chars().any(is_hebrew) || !logical.chars().any(char::is_alphabetic);
        let info = BidiInfo::new(
            &logical,
            Some(if rtl { Level::rtl() } else { Level::ltr() }),
        );
        let measure = |a: usize, b: usize| {
            set_line(&info, offsets[a]..offsets[b], &units, &index, style).width
        };
        let space = |n: usize| units[n].c == ' ' && units[n].piece == Piece::Text;

        let mut start = 0;
        loop {
            // The longest run of whole words that fits.
            let mut end = start;
            let mut n = start;
            while n < units.len() {
                let mut word = n;
                while word < units.len() && space(word) {
                    word += 1;
                }
                while word < units.len() && !space(word) {
                    word += 1;
                }
                if measure(start, word) > width {
                    break;
                }
                end = word;
                n = word;
            }
            if end == start && start < units.len() {
                // A single word wider than the line.
                end = start + 1;
                while end < units.len() && measure(start, end + 1) <= width {
                    end += 1;
                }
            }
            let mut trimmed = end;
            while trimmed > start && space(trimmed - 1) {
                trimmed -= 1;
            }
            let mut line = set_line(
                &info,
                offsets[start]..offsets[trimmed],
                &units,
                &index,
                style,
            );
            line.shift(match align {
                Align::Right => width - line.width,
                Align::Center => (width - line.width) / 2.0,
                Align::Left => 0.0,
            });
            lines.push(line);
            start = end;
            while start < units.len() && space(start) {
                start += 1;
            }
            if start >= units.len() {
                break;
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    const STYLE: Style = Style {
        size: 12.0,
        bold: false,
        gray: 0.0,
    };

    /// The text as it appears on paper, from left to right.
    fn visual(text: &str, width: f32) -> Vec<String> {
        set(text, &STYLE, width, Align::Right)
            .into_iter()
            .map(|mut l| {
                l.runs
                    .sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
                l.runs
                    .iter()
                    .flat_map(|r| r.glyphs.iter().map(|g| &r.text[g.range.clone()]))
                    .collect()
            })
            .collect()
    }

    fn rev(s: &str) -> String {
        s.chars().rev().collect()
    }

    #[test]
    fn hebrew_order_with_digits_and_punctuation() {
        assert_eq!(
            visual("שאלה 12: אבג.", 500.0),
            [format!(".{} :12 {}", rev("אבג"), rev("שאלה"))]
        );
        // An en dash between numbers follows the Hebrew direction: 1 is on the right.
        assert_eq!(
            visual("השאלות 1–5", 500.0),
            [format!("5–1 {}", rev("השאלות"))]
        );
        assert_eq!(
            visual("הפונקציה f(x) חיובית", 500.0),
            [format!("{} f(x) {}", rev("חיובית"), rev("הפונקציה"))]
        );
        assert_eq!(visual("Good luck!", 500.0), ["Good luck!"]);
    }

    #[test]
    fn brackets_are_mirrored() {
        let line = &set("(א)", &STYLE, 500.0, Align::Right)[0];
        let ids: Vec<u32> = line
            .runs
            .iter()
            .flat_map(|r| r.glyphs.iter().map(|g| g.id))
            .collect();
        let face = &FontId::Regular.data().unwrap().face;
        assert_eq!(ids[0], face.glyph_index('(').unwrap().0 as u32);
        assert_eq!(ids[2], face.glyph_index(')').unwrap().0 as u32);
    }

    #[test]
    fn fractions_stack_to_the_right_of_the_whole_part() {
        for text in ["לכל שאלה – {33 1/3} נקודות", "לכל שאלה – 33⅓ נקודות"]
        {
            let line = &set(text, &STYLE, 500.0, Align::Right)[0];
            let find = |s: &str| line.runs.iter().find(|r| r.text == s).unwrap();
            let (whole, num, den) = (find("33"), find("1"), find("3"));
            assert!(whole.x < num.x && num.y < den.y);
            assert_eq!(line.rules.len(), 1);
            let bar = line.rules[0];
            assert!(num.y < bar.y && den.y > bar.y && bar.x0 <= num.x && bar.x1 > num.x);
        }
    }

    #[test]
    fn markup() {
        let line = &set("על __שלוש מן__ השאלות", &STYLE, 500.0, Align::Right)[0];
        assert_eq!(line.rules.len(), 1);
        assert!(line.runs.iter().all(|r| !r.text.contains('_')));
        // No partner, or a hand-made blank: left as typed.
        for plain in ["שם: ______", "a__b", "{x}", "{1/}"] {
            assert_eq!(parse(plain).iter().map(|u| u.c).collect::<String>(), plain);
        }
    }

    #[test]
    fn wrapping() {
        let text = "ענו על שלוש מן השאלות ".repeat(10);
        let lines = set(&text, &STYLE, 200.0, Align::Right);
        assert!(lines.len() > 3);
        for l in &lines {
            assert!(l.width <= 200.0);
            let right = l
                .runs
                .iter()
                .map(|r| r.x + r.glyphs.iter().map(|g| g.advance * r.size).sum::<f32>());
            assert!((right.fold(0.0, f32::max) - 200.0).abs() < 0.01);
        }
        let words = |v: Vec<String>| v.iter().map(|l| l.split(' ').count()).sum::<usize>();
        assert_eq!(words(visual(&text, 200.0)), 50);
        // A word wider than the line is cut, and nothing is lost.
        let long = "א".repeat(100);
        assert_eq!(visual(&long, 100.0).concat().chars().count(), 100);
        assert_eq!(set("", &STYLE, 100.0, Align::Right).len(), 1);
        assert_eq!(set("א\nב", &STYLE, 100.0, Align::Right).len(), 2);
    }

    #[test]
    fn missing_letters_come_from_a_system_font() {
        if FontId::Fallback.data().is_none() {
            eprintln!("skipped: no system font");
            return;
        }
        let line = &set("זווית α", &STYLE, 500.0, Align::Right)[0];
        assert!(
            line.runs
                .iter()
                .any(|r| r.font == FontId::Fallback && r.text == "α")
        );
        assert!(line.runs.iter().all(|r| r.glyphs.iter().all(|g| g.id != 0)));
    }
}
