//! Finds the answer to each question in a file with final answers. The counterpart of `tools/cut/answers.py`.
//!
//! These files are ruled tables, read right table first. A section without a number goes on with the question before
//! it. A wrong answer is worse than none, so whatever does not add up is left out.

use std::collections::{BTreeMap, BTreeSet};

use bagr_core::data::QuestionFile;
use bagr_core::geom::Segment;

use crate::CutError;
use crate::ink::Box4;
use crate::page::{Line, Page};
use crate::small;
use crate::text::has;

/// Points of width given to an answer, so that its type is as large as that of the question above it.
const SHOWN: f64 = 480.0;
/// White beside the answer.
const MARGIN: f64 = 8.0;
const HEAD: &str = "התשובההנכונה";

/// The answers of one file, as in `data/solutions.json`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Answers {
    /// Question number to the regions that answer it and nothing else. Questions in doubt are not here.
    pub parts: BTreeMap<u32, Vec<Segment>>,
    /// The parts of the small questions, by the number of the question.
    pub small: BTreeMap<u32, Vec<Vec<Segment>>>,
    /// Question number to the page its answer starts on, for the questions in `parts`.
    pub questions: BTreeMap<u32, u32>,
    /// First and last page that may be shown; the others answer other versions of the exam.
    pub show_pages: [u32; 2],
}

struct Table {
    a: f64,
    b: f64,
    sections: Vec<(f64, f64)>,
}

/// Horizontal rules with touching pieces joined.
fn joined(page: &Page) -> Vec<(f64, f64, f64)> {
    let mut hs = page.across.clone();
    hs.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.1.total_cmp(&q.1)));
    let mut rows: Vec<(f64, f64, f64)> = Vec::new();
    for (y, a, b) in hs {
        match rows.iter_mut().find(|r| (r.0 - y).abs() < 1.5 && a <= r.2 + 2.0 && b >= r.1 - 2.0) {
            Some(r) => (r.1, r.2) = (r.1.min(a), r.2.max(b)),
            None => rows.push((y, a, b)),
        }
    }
    rows
}

/// The tables of a page from right to left; the header row is left out.
fn tables(page: &Page) -> Vec<Table> {
    let mut found: Vec<(f64, f64, Vec<f64>)> = Vec::new();
    for (y, a, b) in joined(page).into_iter().filter(|r| r.2 - r.1 >= 150.0) {
        let same = |t: &&mut (f64, f64, Vec<f64>)| (t.0 - a).abs() < 4.0 && (t.1 - b).abs() < 4.0;
        if let Some(t) = found.iter_mut().find(same) {
            t.2.push(y);
        } else if page.down.iter().any(|&(x, y0, y1)| (x - a).abs() < 3.0 && y1 > y + 5.0 && y0 < y + 40.0) {
            found.push((a, b, vec![y]));
        }
    }
    let mut out = Vec::new();
    for (a, b, mut ys) in found {
        let is_head = |l: &&Line| {
            l.tight.contains(HEAD)
                && ys[0] < l.base
                && l.base < ys[0] + 45.0
                && page.on(l).any(|c| c.x0 >= a && c.x1 <= b)
        };
        let Some(head) = page.lines.iter().find(is_head).map(|l| l.base) else { continue };
        let ends = page.down.iter().filter(|(x, y0, _)| a - 3.0 <= *x && *x <= b + 3.0 && *y0 > ys[0] - 3.0);
        let end = ends.map(|v| v.2).fold(0.0, f64::max);
        ys.sort_by(f64::total_cmp);
        if end > ys[ys.len() - 1] + 5.0 {
            ys.push(end);
        }
        ys.retain(|&y| y > head);
        out.push(Table { a, b, sections: ys.windows(2).map(|w| (w[0], w[1])).collect() });
    }
    out.sort_by(|p, q| q.b.total_cmp(&p.b));
    out
}

/// A lone digit among these characters, with or without a full stop.
fn lone_digit(mut cs: Vec<&crate::page::Char>) -> Option<u32> {
    cs.sort_by(|a, b| a.x0.total_cmp(&b.x0));
    let t: String = cs.iter().map(|c| c.c).collect();
    let t = t.strip_prefix('.').unwrap_or(&t);
    let t = t.strip_suffix('.').unwrap_or(t);
    let mut c = t.chars();
    c.next().filter(|_| c.next().is_none())?.to_digit(10)
}

fn number_of(page: &Page, b: f64, top: f64, bottom: f64) -> Option<u32> {
    let mine = |c: &&crate::page::Char| c.x0 > b - 26.0 && c.x1 < b && top < c.base && c.base < bottom.min(top + 24.0);
    lone_digit(page.chars.iter().filter(mine).collect())
}

/// A second number further down a section opens its own, when the rule between two questions is missing.
fn split(page: &Page, b: f64, sections: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for &(mut top, bottom) in sections {
        let mut n = number_of(page, b, top, bottom);
        for l in page.lines.iter().filter(|l| l.base < bottom) {
            let cs = page.on(l).filter(|c| c.x0 > b - 26.0 && c.x1 < b).collect();
            if n.is_some() && l.base > top + 24.0 && lone_digit(cs) == n.map(|n| n + 1) {
                out.push((top, l.base - 13.0));
                top = l.base - 13.0;
                n = n.map(|n| n + 1);
            }
        }
        out.push((top, bottom));
    }
    out
}

/// Height of the text and drawings of a section. The rule between the two columns is ink from top to bottom.
fn content(page: &Page, a: f64, b: f64, top: f64, bottom: f64) -> Option<(f64, f64)> {
    let between = page.down.iter().filter(|(x, y0, y1)| a + 20.0 < *x && *x < b - 20.0 && *y1 > top && *y0 < bottom);
    // It is the vertical rule nearest the numbers.
    let d = between.map(|v| v.0).reduce(f64::max).unwrap_or(b - 60.0);
    let boxes = [(a + 2.0, d - 1.5), (d + 1.5, b - 2.0)];
    let boxes: Vec<Box4> = boxes.iter().filter_map(|&(l, r)| page.ink.ink_box(l, top + 2.0, r, bottom - 2.0)).collect();
    let y0 = boxes.iter().map(|x| x[1]).reduce(f64::min)?;
    let y1 = boxes.iter().map(|x| x[3]).reduce(f64::max)?;
    (y1 > y0).then_some((y0, y1))
}

/// Which version of the exam a page says it answers: "נוסח א".
fn version(t: &str) -> Option<char> {
    ["גרסה", "גירסה", "נוסח"]
        .iter()
        .flat_map(|w| t.match_indices(w).map(|(i, w)| &t[i + w.len()..]))
        .filter_map(|rest| {
            let mut c = rest.chars();
            let letter = c.next().filter(|c| "אבג".contains(*c))?;
            c.next().is_none_or(|n| !('א'..='ת').contains(&n)).then_some(letter)
        })
        .next()
}

/// The pages with answers to the archived exam. Only version א is that exam.
fn shown(pages: &[(bool, Option<char>)]) -> Result<[usize; 2], CutError> {
    let no = |why: &str| Err(CutError::NoAnswers(why.into()));
    let Some(first) = pages.iter().position(|p| p.0) else { return no("no table of final answers") };
    if pages[first..].iter().all(|p| p.1.is_none()) {
        return Ok([0, pages.len() - 1]);
    }
    if pages[first].1 != Some('א') {
        return no("the versions of the exam cannot be told apart");
    }
    let end = (first..pages.len()).find(|&i| matches!(pages[i].1, Some('ב' | 'ג'))).unwrap_or(pages.len());
    Ok([first, end - 1])
}

/// One stretch of a table: its number, if it has one, and its place, if there is anything in it.
type Section = (Option<u32>, Option<Segment>);

pub fn find(pages: &[Page], questions: &QuestionFile) -> Result<Answers, CutError> {
    let kinds: Vec<(bool, Option<char>)> = pages
        .iter()
        .map(|p| {
            let t: String = p.lines.iter().map(|l| l.tight.as_str()).collect::<Vec<_>>().join(" ");
            (has(&t, &[HEAD]), version(&t))
        })
        .collect();
    let show = shown(&kinds)?;
    let mut sections: Vec<Section> = Vec::new();
    for (i, page) in pages.iter().enumerate().take(show[1] + 1).skip(show[0]) {
        for t in tables(page) {
            for (top, bottom) in split(page, t.b, &t.sections) {
                let place = content(page, t.a, t.b, top, bottom).map(|(y0, y1)| {
                    let r = |v: f64| ((v * 100.0).round() / 100.0) as f32;
                    let right = t.b + MARGIN;
                    Segment {
                        page: i as u32,
                        column: [r((t.a + 2.0).min(right - SHOWN)), r(right)],
                        rect: [
                            r(t.a + 2.0),
                            r((y0 - 5.0).max(top + 1.5)),
                            r(t.b - 1.5),
                            r((y1 + 5.0).min(bottom - 1.5)),
                        ],
                        ..Default::default()
                    }
                });
                sections.push((number_of(page, t.b, top, bottom), place));
            }
        }
    }
    let parts = assign(sections, &questions.questions.iter().map(|q| q.number).collect())?;
    let starts = parts.iter().map(|(n, s)| (*n, s[0].page)).collect();
    let small = small::answers(pages, questions, &parts);
    Ok(Answers { parts, small, questions: starts, show_pages: show.map(|v| v as u32) })
}

/// Gives every section to its question. The numbers must run upwards; where one is missing, the section before it may
/// hold the missing answer, so both are left out.
fn assign(sections: Vec<Section>, want: &BTreeSet<u32>) -> Result<BTreeMap<u32, Vec<Segment>>, CutError> {
    let mut parts: BTreeMap<u32, Vec<Segment>> = BTreeMap::new();
    let mut now: Option<u32> = None;
    for (n, place) in sections {
        if let Some(n) = n {
            if now.is_some_and(|m| n < m) {
                return Err(CutError::NoAnswers("the numbers start again, perhaps for another version".into()));
            }
            now = Some(n);
        }
        match (now, place) {
            (Some(n), Some(s)) => parts.entry(n).or_default().push(s),
            (None, Some(_)) => return Err(CutError::NoAnswers("an answer without a number".into())),
            _ => {}
        }
    }
    let found: BTreeSet<u32> = parts.keys().copied().collect();
    if found.iter().any(|n| !want.contains(n)) {
        return Err(CutError::NoAnswers("answers to questions the exam does not have".into()));
    }
    parts.retain(|n, _| match want.range(n + 1..).next() {
        Some(next) => found.contains(next),
        None => true,
    });
    if parts.is_empty() { Err(CutError::NoAnswers("no numbered answers".into())) } else { Ok(parts) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(page: u32) -> Option<Segment> {
        Some(Segment { page, column: [0.0, 480.0], rect: [0.0, 0.0, 9.0, 9.0], ..Default::default() })
    }

    #[test]
    fn versions_are_kept_apart() {
        let (a, b) = (Some('א'), Some('ב'));
        assert_eq!(version("פתרוןנוסחא'שאלון"), a);
        assert_eq!(version("נוסחאותנוסחב"), b);
        assert_eq!(version("נוסחאות"), None);
        assert_eq!(shown(&[(false, None), (true, a), (true, None), (true, b)]).unwrap(), [1, 2]);
        assert_eq!(shown(&[(false, None), (true, None)]).unwrap(), [0, 1]);
        assert!(shown(&[(true, b), (true, a)]).is_err());
        assert!(shown(&[(true, None), (true, b)]).is_err());
        assert!(shown(&[(false, None)]).is_err());
    }

    #[test]
    fn sections_go_to_their_questions() {
        let want = BTreeSet::from([1, 2, 3]);
        let all = assign(vec![(Some(1), seg(0)), (None, seg(1)), (Some(2), seg(1)), (Some(3), seg(2))], &want).unwrap();
        assert_eq!(all.iter().map(|(n, s)| (*n, s.len())).collect::<Vec<_>>(), [(1, 2), (2, 1), (3, 1)]);
        // Number 2 was not read: what stands under 1 may be its answer.
        let some = assign(vec![(Some(1), seg(0)), (None, seg(1)), (Some(3), seg(2))], &want).unwrap();
        assert_eq!(some.into_keys().collect::<Vec<_>>(), [3]);
        // A second version, or another exam.
        assert!(assign(vec![(Some(1), seg(0)), (Some(2), seg(0)), (Some(1), seg(1))], &want).is_err());
        assert!(assign(vec![(Some(1), seg(0)), (Some(7), seg(0))], &want).is_err());
    }
}
