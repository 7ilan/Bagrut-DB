//! Divides a question made of small ones, of which the pupil answers some: "ענו על שניים מארבעת הסעיפים א–ד
//! שלפניכם". Question 1 of paper 35571 is like that since 2022. Each part is a question of its own, on another subject.
//!
//! The letters א, ב, ג... stand alone at the right edge, with a full stop. What does not add up is left whole.

use std::collections::BTreeMap;

use bagr_core::data::{QuestionEntry, QuestionFile, Small, question_id};
use bagr_core::geom::{Rect, Segment};

use crate::finder::{AIR, round};
use crate::ink::Box4;
use crate::page::Page;

const LETTERS: [char; 10] = ['א', 'ב', 'ג', 'ד', 'ה', 'ו', 'ז', 'ח', 'ט', 'י'];
/// White between two small questions is never less.
const GAP: f64 = 2.0;

/// Puts small questions in the place of the questions that consist of them.
pub fn divide(pages: &[Page], file: &mut QuestionFile) {
    let exam = file.exam_id.clone();
    let whole = std::mem::take(&mut file.questions);
    file.questions = whole.into_iter().flat_map(|q| questions(pages, &exam, &q).unwrap_or_else(|| vec![q])).collect();
}

/// The answers of the questions that have small ones.
pub fn answers(
    pages: &[Page],
    file: &QuestionFile,
    parts: &BTreeMap<u32, Vec<Segment>>,
) -> BTreeMap<u32, Vec<Vec<Segment>>> {
    let of = |q: &QuestionEntry| {
        let small = q.small.filter(|s| s.n == 1)?;
        // In a table the letter stands beside the rule, up to 60 points from the edge.
        let divided = cut(pages, parts.get(&q.number)?, small.of as usize, 70.0, Way::Nearest)?;
        Some((q.number, divided))
    };
    file.questions.iter().filter_map(of).collect()
}

fn questions(pages: &[Page], exam: &str, q: &QuestionEntry) -> Option<Vec<QuestionEntry>> {
    let (of, choose) = instruction(&text(pages, q.segments.first()?))?;
    let parts = cut(pages, &q.segments, of, 4.0, Way::Widest)?;
    let one = |(i, segments)| {
        let n = i as u32 + 1;
        QuestionEntry {
            id: question_id(exam, q.number, Some(n)),
            segments,
            small: Some(Small { n, of: of as u32, choose }),
            ..q.clone()
        }
    };
    Some(parts.into_iter().enumerate().map(one).collect())
}

fn wide(r: Rect) -> Box4 {
    r.map(f64::from)
}

fn text(pages: &[Page], s: &Segment) -> String {
    pages.get(s.page as usize).map_or(String::new(), |p| p.text_in(wide(s.rect), &[]))
}

/// How many small questions there are, and how many of them to answer, from the first lines of a question.
fn instruction(text: &str) -> Option<(usize, Option<u32>)> {
    const COUNTS: [(&str, u32); 8] = [
        ("אחד", 1),
        ("אחת", 1),
        ("שני", 2),
        ("שתי", 2),
        ("שלוש", 3),
        ("ארבע", 4),
        ("חמש", 5),
        ("שש", 6),
    ];
    let head: String = text.lines().take(3).collect::<Vec<_>>().join(" ");
    let start = ["ענו על ", "ענה על "].iter().filter_map(|w| Some(head.find(w)? + w.len())).min()?;
    // Before the first full stop, which ends the instruction.
    let line = head[start..].split('.').next()?;
    let range = &line[line.find("הסעיפים א")? + "הסעיפים א".len()..];
    let last = range.trim_start_matches([' ', '-', '–', '־']).chars().next()?;
    let of = LETTERS.iter().position(|&l| l == last)? + 1;
    let choose = COUNTS.iter().find(|(w, _)| line.trim_start().starts_with(w)).map(|c| c.1);
    (of > 1).then_some((of, choose))
}

/// Where the cut above a letter goes.
#[derive(Clone, Copy)]
enum Way {
    /// The widest white between the line before and the letter: a figure or an exponent may begin above the letter.
    Widest,
    /// The white nearest to the letter: in a table every answer stands beside its number.
    Nearest,
}

struct Mark {
    part: usize,
    /// Tightly around the letter and its full stop.
    ink: Box4,
    base: f64,
}

/// The letters from א on, each lone one at most `edge` points from the right edge of the parts.
fn marks(pages: &[Page], parts: &[Segment], edge: f64) -> Option<Vec<Mark>> {
    let mut out: Vec<Mark> = Vec::new();
    for (part, s) in parts.iter().enumerate() {
        let (page, [x0, y0, _, y1]) = (pages.get(s.page as usize)?, wide(s.rect));
        let right = s.column[1] as f64;
        for l in page.lines.iter().filter(|l| y0 < l.base && l.base < y1 + 1.0) {
            let mut cs: Vec<_> = page.on(l).filter(|c| c.x0 > x0 && c.x1 < right + 4.0).collect();
            cs.sort_by(|a, b| b.x1.total_cmp(&a.x1));
            // What is further right than the letter is only the number of the question.
            let Some(at) = cs.iter().position(|c| Some(&c.c) == LETTERS.get(out.len())) else { continue };
            let (letter, stop) = (cs[at], cs.get(at + 1));
            let Some(stop) = stop.filter(|c| c.c == '.' && letter.x0 - c.x1 < 4.0) else { continue };
            let next = cs.get(at + 2).is_none_or(|c| stop.x0 - c.x1 > 2.0);
            let lone = cs[..at].iter().all(|c| c.c == '.' || c.c.is_ascii_digit());
            if letter.x1 < right - edge || !next || !lone {
                continue;
            }
            let ink = page.ink.ink_box(stop.x0 - 0.5, letter.base - letter.size, letter.x1 + 1.0, letter.base + 1.5)?;
            out.push(Mark { part, ink, base: letter.base });
        }
    }
    Some(out)
}

/// The pieces of the vertical rule between the letters and the answers.
fn rule(page: &Page, [x0, y0, x1, y1]: Box4) -> Vec<(f64, f64, f64)> {
    let inside = |d: &&(f64, f64, f64)| x0 < d.0 && d.0 < x1 && d.1 < y1 - 1.0 && d.2 > y0 + 1.0;
    let all: Vec<_> = page.down.iter().filter(inside).copied().collect();
    let on = |x: f64| all.iter().filter(move |d| (d.0 - x).abs() < 0.6).copied();
    let long = |x: f64| on(x).map(|d| d.2.min(y1) - d.1.max(y0)).sum::<f64>();
    let Some(x) = all.iter().map(|d| d.0).max_by(|&a, &b| long(a).total_cmp(&long(b))) else { return Vec::new() };
    if long(x) < 0.8 * (y1 - y0) { Vec::new() } else { on(x).collect() }
}

fn cut(pages: &[Page], parts: &[Segment], of: usize, edge: f64, way: Way) -> Option<Vec<Vec<Segment>>> {
    let marks = marks(pages, parts, edge)?;
    if marks.len() != of {
        return None;
    }
    let mut out: Vec<Vec<Segment>> = vec![Vec::new(); of];
    for (i, s) in parts.iter().enumerate() {
        let (page, [x0, y0, x1, y1]) = (&pages[s.page as usize], wide(s.rect));
        let here: Vec<usize> = (0..of).filter(|&k| marks[k].part == i).collect();
        // Rows of ink, without the long rule of a table and what the masks cover.
        let mut ink = page.ink.clone();
        s.masks.iter().for_each(|m| ink.erase(wide(*m)));
        let rule = matches!(way, Way::Nearest).then(|| rule(page, [x0, y0, x1, y1])).unwrap_or_default();
        for (x, a, b) in &rule {
            ink.erase([x - 0.8, *a - 1.0, x + 0.8, *b + 1.0]);
        }
        let rows = ink.bands(y0, y1, x0, x1);
        let above = |k: usize| -> Option<f64> {
            let m = &marks[k];
            // The rule is drawn anew for every row of the table.
            if let Some(row) = rule.iter().find(|r| r.1 < m.base && m.base < r.2).filter(|_| rule.len() > of) {
                // A tall fraction may stick out of its row a little.
                let far = |g: &(f64, f64)| (g.0 - row.1).max(row.1 - g.1).max(0.0);
                let white = rows.windows(2).map(|w| (w[0].1, w[1].0));
                let near = white.min_by(|a, b| far(a).total_cmp(&far(b))).filter(|g| far(g) < 8.0);
                let y = near.map_or(row.1, |g| (g.0 + g.1) / 2.0);
                return Some(y.max(y0));
            }
            // The last line of the text before; words in a figure do not reach so far right.
            let edge = s.column[1] as f64 - 40.0;
            let text = page.lines.iter().filter(|l| l.x1 > edge && y0 < l.base && l.base < m.base - 3.0);
            let floor = match way {
                Way::Widest => text.map(|l| l.base).reduce(f64::max),
                Way::Nearest => k.checked_sub(1).map(|p| &marks[p]).filter(|p| p.part == i).map(|p| p.base),
            };
            let white = rows.windows(2).map(|w| (w[0].1, w[1].0));
            let gaps = white.filter(|g| g.0 >= floor.unwrap_or(y0) && g.1 <= m.ink[1] + 1.0 && g.1 - g.0 >= GAP);
            let gap = match way {
                Way::Widest if floor.is_none() => return Some(y0),
                Way::Widest => gaps.max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0))),
                Way::Nearest => gaps.last(),
            };
            match gap {
                Some(g) => Some((g.0 + g.1) / 2.0),
                None => floor.is_none().then_some(y0),
            }
        };
        let tops = here.iter().map(|&k| above(k)).collect::<Option<Vec<f64>>>()?;
        // What stands above the first letter goes on with the last one of the page before.
        let before = here.first().map_or(of, |&k| k).checked_sub(1).filter(|_| i > 0);
        let starts = before.map(|k| (k, y0)).into_iter().chain(here.iter().copied().zip(tops.iter().copied()));
        let starts: Vec<(usize, f64)> = starts.collect();
        for (j, &(k, top)) in starts.iter().enumerate() {
            let bottom = starts.get(j + 1).map_or(y1, |n| n.1);
            let Some(b) = ink.ink_box(x0, top.max(y0), x1, bottom) else { continue };
            let (a, z) = ((b[1] - AIR).max(top).max(0.0), (b[3] + AIR).min(bottom).min(page.h));
            let inside = |m: &&Rect| m[3] as f64 > a && (m[1] as f64) < z;
            let letter = marks.get(k).filter(|m| m.part == i && here.contains(&k));
            out[k].push(Segment {
                rect: [s.rect[0], round(a), s.rect[2], round(z)],
                masks: s.masks.iter().filter(inside).copied().collect(),
                letter: letter.map(|m| m.ink.map(round)),
                ..s.clone()
            });
        }
    }
    out.iter().all(|p| p.first().is_some_and(|s| s.letter.is_some())).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_instruction() {
        let new = "ענו על שניים מארבעת הסעיפים א–ד שלפניכם. אם תענו על יותר משני סעיפים, ייבדקו רק שתי התשובות";
        assert_eq!(instruction(new), Some((4, Some(2))));
        assert_eq!(instruction("ענה על שלושה מארבעת הסעיפים א–ד שלפניך.\nאם"), Some((4, Some(3))));
        assert_eq!(instruction("ענו על כל הסעיפים א-ה."), Some((5, None)));
        assert_eq!(instruction("נתונה סדרה. ענו על הסעיפים שלפניכם"), None);
        assert_eq!(instruction("א. מצאו את a"), None);
    }
}
