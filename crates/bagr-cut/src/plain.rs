//! Questions of a paper that is not the Ministry's: a teacher's own sheet, with "1.", "1)", "(1)" or "שאלה 1" at the right
//! edge. Everything from one number to the next belongs to the question.

use bagr_core::data::{QuestionEntry, QuestionFile};
use bagr_core::geom::Segment;

use crate::finder::{AIR, round};
use crate::ink::Box4;
use crate::page::{Char, Line, Page, hebrew};
use crate::text::starts;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Style {
    /// "שאלה 1"
    Word,
    /// "1."
    Dot,
    /// "1)" or "(1)"
    Bracket,
}

#[derive(Debug, Clone)]
struct Mark {
    page: usize,
    number: u32,
    /// Of the number with everything that goes with it.
    area: Box4,
    /// Of the line that it stands on.
    top: f64,
    /// Nothing else stands on the line.
    alone: bool,
}

/// The number that a line starts with. `chars` from right to left.
fn number_at(chars: &[&Char]) -> Option<(Style, u32, usize)> {
    let is = |i: usize, what: &str| chars.get(i).is_some_and(|c| what.contains(c.c));
    let word = |at: usize, w: &str| w.chars().enumerate().all(|(k, c)| chars.get(at + k).is_some_and(|x| x.c == c));
    let mut i = 0;
    let mut named = false;
    if word(0, "שאלה") {
        (i, named) = (4, true);
        for w in ["מספר", "מס"] {
            if word(i, w) {
                i += w.chars().count();
                break;
            }
        }
        while is(i, "'׳.:-–") {
            i += 1;
        }
    }
    let mut bracket = is(i, "()");
    let mut dot = false;
    if bracket || (!named && is(i, ".")) {
        dot = is(i, ".");
        i += 1;
    }
    let from = i;
    while i - from < 3 && chars.get(i).is_some_and(|c| c.c.is_ascii_digit()) {
        // Digits of one number touch, nearly.
        if i > from && chars[i - 1].x0 - chars[i].x1 > 0.35 * chars[i].size.clamp(6.0, 20.0) {
            break;
        }
        i += 1;
    }
    // They run from left to right.
    let digits: String = chars.get(from..i)?.iter().rev().map(|c| c.c).collect();
    let number: u32 = digits.parse().ok().filter(|n| (1..=60).contains(n))?;
    let mut end = i;
    // "שאלה 1 (20 נקודות)": that bracket belongs to what follows.
    while end - i < 2 && is(end, ").(:") && chars[end - 1].x0 - chars[end].x1 < 2.0 {
        bracket |= is(end, "()");
        dot |= is(end, ".:");
        end += 1;
    }
    // "1.5" and "1)x" with nothing between are no numbers of questions.
    let gap = chars.get(end).map_or(99.0, |c| chars[end - 1].x0 - c.x1);
    let follows_digit = chars.get(end).is_some_and(|c| c.c.is_ascii_digit()) && gap < 3.0;
    let style = match (named, bracket, dot) {
        (true, ..) => Style::Word,
        (_, true, _) => Style::Bracket,
        (_, _, true) => Style::Dot,
        _ => return None,
    };
    (!follows_digit && (named || gap > 0.8)).then_some((style, number, end))
}

/// A page number, or a line about the page.
fn is_edge(p: &Page, l: &Line) -> bool {
    let t = l.tight.trim_matches(|c: char| "-–|".contains(c));
    let at_edge = l.y1 < 0.08 * p.h || l.y0 > 0.92 * p.h;
    let digits = !t.is_empty() && t.chars().count() < 4 && t.chars().all(|c| c.is_ascii_digit());
    at_edge && (digits || (starts(t, &["עמוד", "דף", "המשך"]) && t.chars().count() < 24))
}

fn is_end(l: &Line) -> bool {
    starts(&l.tight, &["בהצלחה", "סוףהמבחן", "סוףמבחן", "עבודהנעימה"]) && l.tight.chars().count() < 30
}

fn marks(pages: &[Page]) -> Vec<Mark> {
    let mut found: Vec<(Style, Mark)> = Vec::new();
    for (page, p) in pages.iter().enumerate() {
        for l in p.lines.iter().filter(|l| !is_edge(p, l)) {
            let mut chars: Vec<&Char> = p.on(l).collect();
            chars.sort_by(|a, b| b.x1.total_cmp(&a.x1));
            let Some((style, number, n)) = number_at(&chars) else { continue };
            let area = chars[..n].iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, c| {
                [b[0].min(c.x0), b[1].min(c.y0), b[2].max(c.x1), b[3].max(c.y1)]
            });
            found.push((style, Mark { page, number, area, top: l.y0, alone: chars.len() == n }));
        }
    }
    let mut best: Vec<Mark> = Vec::new();
    for style in [Style::Word, Style::Dot, Style::Bracket] {
        let all: Vec<&Mark> = found.iter().filter(|f| f.0 == style).map(|f| &f.1).collect();
        for first in all.iter().filter(|m| m.number == 1) {
            let edge = first.area[2];
            let here: Vec<&&Mark> =
                all.iter().filter(|m| style == Style::Word || (m.area[2] - edge).abs() < 7.0).collect();
            // Parts of a question, numbered anew in each one.
            if here.iter().filter(|m| m.number == 1).count() > 1 {
                continue;
            }
            let mut run: Vec<Mark> = Vec::new();
            for m in here {
                if m.number as usize == run.len() + 1 {
                    run.push((*m).clone());
                }
            }
            if run.len() > best.len() {
                best = run;
            }
        }
        // A sheet that says "שאלה" means it.
        if style == Style::Word && best.len() > 1 {
            break;
        }
    }
    best
}

/// `None` = fewer than two numbers.
pub fn find(exam_id: &str, pages: &[Page]) -> Option<QuestionFile> {
    let marks = marks(pages);
    if marks.len() < 2 {
        return None;
    }
    let mut questions = Vec::new();
    for (i, m) in marks.iter().enumerate() {
        let next = marks.get(i + 1);
        let last = next.map_or(pages.len() - 1, |n| n.page);
        let mut segments = Vec::new();
        for page in m.page..=last {
            let p = &pages[page];
            let mut ink = p.ink.clone();
            p.lines.iter().filter(|l| is_edge(p, l)).for_each(|l| ink.erase([l.x0 - 1.0, l.y0 - 1.0, l.x1 + 1.0, l.y1 + 1.0]));
            let number = (page == m.page).then(|| {
                let [x0, y0, x1, y1] = m.area;
                [x0 - 0.7, y0 - 0.7, x1 + 0.7, y1 + 0.7]
            });
            if let Some(n) = number {
                ink.erase(n);
            }
            let from = match page == m.page {
                true if m.alone => m.area[3] + 0.7,
                // Something tall in the first line reaches above its number.
                true => {
                    let bands = p.ink.bands(0.0, p.h, 0.0, p.w);
                    let before = i.checked_sub(1).map(|k| &marks[k]).filter(|b| b.page == page).map_or(0.0, |b| b.area[3]);
                    let row = bands.iter().find(|(a, b)| *a <= m.area[1] + 1.0 && m.area[1] < *b).map(|r| r.0);
                    row.unwrap_or(m.top).max(before).max(m.top - 30.0)
                }
                false => 12.0,
            };
            let mut to = match next {
                Some(n) if n.page == page => {
                    let bands = p.ink.bands(0.0, p.h, 0.0, p.w);
                    let row = bands.iter().find(|(a, b)| *a <= n.area[1] + 1.0 && n.area[1] < *b).map(|r| r.0);
                    row.unwrap_or(n.top).max(n.top - 30.0) - 0.4
                }
                _ => p.h - 12.0,
            };
            if let Some(end) = p.lines.iter().find(|l| l.y0 > from && l.y0 < to && is_end(l)) {
                to = end.y0 - 1.0;
            }
            // What stands on a page of its own after the last question may be anything; a few words are no question.
            let Some(b) = ink.ink_box(12.0, from, p.w - 12.0, to).filter(|b| b[3] - b[1] > 4.0) else { continue };
            if page > m.page && b[3] - b[1] < 14.0 && !p.lines.iter().any(|l| hebrew(l) > 0 && l.y0 >= b[1] - 1.0 && l.y1 <= b[3] + 1.0) {
                continue;
            }
            let rect = [
                (b[0] - AIR).max(0.0),
                (b[1] - AIR).max(from - 0.4).max(0.0),
                (b[2] + AIR).min(p.w),
                (b[3] + AIR).min(to + 0.4).min(p.h),
            ];
            let inside = |m: Box4| [m[0].max(rect[0]), m[1].max(rect[1]), m[2].min(rect[2]), m[3].min(rect[3])];
            let mask = number.map(inside).filter(|m| m[2] - m[0] > 0.2 && m[3] - m[1] > 0.2);
            segments.push(Segment {
                page: page as u32,
                column: [round(rect[0]), round(rect[2])],
                rect: rect.map(round),
                masks: mask.into_iter().map(|m| m.map(round)).collect(),
                letter: None,
            });
            if to < p.h - 13.0 && next.is_none_or(|n| n.page != page) {
                break; // "good luck"
            }
        }
        if segments.is_empty() {
            return None;
        }
        questions.push(QuestionEntry {
            id: format!("{exam_id}-q{}", i + 1),
            number: i as u32 + 1,
            chapter: None,
            chapter_title: None,
            points: None,
            segments,
            review: Vec::new(),
            same_as: None,
            small: None,
        });
    }
    Some(QuestionFile { schema: 1, exam_id: exam_id.into(), instructions: String::new(), questions })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `text` as it stands on the page, from right to left; a space is a gap.
    fn line(text: &str) -> Vec<Char> {
        let mut x = 500.0;
        let mut out = Vec::new();
        for c in text.chars() {
            if c != ' ' {
                out.push(Char { c, x0: x - 5.0, y0: 0.0, x1: x, y1: 8.0, base: 8.0, size: 10.0 });
            }
            x -= 5.2;
        }
        out
    }
    fn read(text: &str) -> Option<(Style, u32)> {
        let l = line(text);
        number_at(&l.iter().collect::<Vec<_>>()).map(|(s, n, _)| (s, n))
    }

    #[test]
    fn ways_to_number_a_question() {
        assert_eq!(read("1. נתון"), Some((Style::Dot, 1)));
        assert_eq!(read(".1 נתון"), Some((Style::Dot, 1)));
        assert_eq!(read("1) נתון"), Some((Style::Bracket, 1)));
        assert_eq!(read("(1) נתון"), Some((Style::Bracket, 1)));
        assert_eq!(read("21. נתון"), Some((Style::Dot, 12)));
        assert_eq!(read("שאלה 3"), Some((Style::Word, 3)));
        assert_eq!(read("שאלה מספר 3:"), Some((Style::Word, 3)));
        assert_eq!(read("שאלה מס' 01 (20 נקודות)"), Some((Style::Word, 10)));
        // A number in the words, a fraction, a year, a line without a number.
        assert_eq!(read("5 מטרים"), None);
        assert_eq!(read("5.1 מטרים"), None);
        assert_eq!(read("6202."), None);
        assert_eq!(read("נתון 1."), None);
    }
}
