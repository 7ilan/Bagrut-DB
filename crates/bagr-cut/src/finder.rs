//! Finds the questions of a paper. The counterpart of `tools/cut/cut.py`; the thresholds come from there.
//!
//! The question numbers are lone digits with one right edge, running 1..N. From there each page is walked down by
//! rows of ink: a number starts a question, a heading or an instruction ends it, and anything else belongs to the
//! open question, also on later pages.

use std::collections::BTreeMap;

use bagr_core::data::{QuestionEntry, QuestionFile};
use bagr_core::geom::Segment;

use crate::CutError;
use crate::ink::{Box4, Ink};
use crate::page::{Line, Page, hebrew};
use crate::text::{clean, digit_after, has, is_heb, squeeze, starts, title};

/// White kept around the content.
pub(crate) const AIR: f64 = 3.0;
/// Widths of the body column in the page layouts so far.
const FAMILY_WIDTHS: [f64; 3] = [371.0, 458.0, 487.0];
/// Booklets whose header does give the left margin.
const BOOKLET_WIDTHS: [f64; 3] = [433.5, 444.7, 468.7];
const CHAPTERS: [&str; 5] = ["פרקראשון", "פרקשני", "פרקשלישי", "פרקרביעי", "פרקחמישי"];

fn is_footer(t: &str) -> bool {
    has(t, &["המשךבעמוד", "המשךמעבר", "מעברלדף"])
}

fn is_head(t: &str) -> bool {
    has(t, &["מתמטיקה,", "מתמטיקהקיץ", "מתמטיקהחורף", "מתמטיקהתש"])
}

/// "- 3 -"
fn is_page_no(t: &str) -> bool {
    t.strip_prefix('-')
        .and_then(|t| t.strip_suffix('-'))
        .is_some_and(|t| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()))
}

fn is_answer_on(t: &str) -> bool {
    starts(t, &["ענהעל", "ענועל", "עליךלענותעל", "עליכםלענותעל", "ישלענותעל"]) && digit_after(t, "השאלות")
}

fn always_stops(t: &str) -> bool {
    let clock = t.trim_start_matches(|c: char| c.is_ascii_digit());
    starts(t, &CHAPTERS)
        || starts(t, &["בהצלחה", "בצלחה", "טיוטה", "נוסחאותבהסתברות", "נוסחתבייס", "זכותהיוצרים", "איןלהעתיק"])
        || has(t, &["בהמשךדפימחברת", "בהמשךדפיטיוטה", "דפימחברתנוספים"])
        || (starts(clock, &["AM:", "PM:"]) && clock[3..].starts_with(|c: char| c.is_ascii_digit()))
        || t == "השאלות"
        || is_answer_on(t)
}

/// What may interrupt a running question from the right margin. Anything else there is a label of a figure.
fn is_heading(t: &str) -> bool {
    const WORDS: [&str; 34] = [
        "אלגברה",
        "טריגונומטרי",
        "הסתברות",
        "סטטיסטיק",
        "חשבוןדיפ",
        "הנדסת",
        "גיאומטרי",
        "גאומטרי",
        "סדרות",
        "אשכול",
        "וקטורים",
        "פרופורציה",
        "חשיבה",
        "ישקשר",
        "גדילהודעיכה",
        "מספריםמרוכבים",
        "פונקציות",
        "פינקציות",
        "נוסח",
        "פרק",
        "מןהפרקים",
        "לכלשאלה",
        "(לכלשאלה",
        "ענה",
        "ענו",
        "פתור",
        "פתרו",
        "אםתענ",
        "שיםלב",
        "שימולב",
        "שימילב",
        "בשאלוןזה",
        "אסור",
        "מתמטיקה",
    ];
    starts(t, &WORDS)
}

/// "The question goes on on the next page."
fn goes_on(t: &str) -> bool {
    t.contains("המשךהשאלהבעמודהבא")
        || t.find("סעיפים").is_some_and(|i| {
            let rest = &t[i + "סעיפים".len()..];
            rest.find("בעמודהבא").is_some_and(|j| (1..=6).contains(&rest[..j].chars().count()))
        })
}

fn is_topic(t: &str) -> bool {
    t.chars().count() < 40 && !has(t, &[".", "!", "שים", "שימו", "ענה", "ענו"])
}

fn is_instruction(t: &str) -> bool {
    starts(t, &["ענה", "ענו", "עליך", "עליכם", "יש", "שים", "שימו", "אםתענה", "אםתענו", "לכלשאלה", "בשאלוןזה"])
}

/// Page furniture, headings and instructions, which belong to no question.
fn is_known(t: &str) -> bool {
    const WORDS: [&str; 60] = [
        "מתמטיקה",
        "המשך",
        "בהצלחה",
        "זכותהיוצרים",
        "איןלהעתיק",
        "לכלשאלה",
        "נקודות",
        "נקודה",
        "שימ",
        "שים",
        "ייבדק",
        "במחברת",
        "הסבר",
        "הסבי",
        "עלוללגרום",
        "לפסילת",
        "כתבואת",
        "כתובאת",
        "כתבאת",
        "תלישת",
        "פרק",
        "אלגברה",
        "טריגונומ",
        "הסתברות",
        "סטטיסטיק",
        "אינטגרלי",
        "גאומטרי",
        "גיאומטרי",
        "הנדס",
        "סדרות",
        "וקטורים",
        "אשכול",
        "מרוכבים",
        "גדילהודעיכה",
        "פונקציות",
        "נספח",
        "ענועל",
        "ענהעל",
        "ענוהעל",
        "מותרלענות",
        "שאלותכרצונ",
        "תשובהמלאה",
        "המחברת",
        "נוסח",
        "טיוטה",
        "דפי",
        "מקוםל",
        "לתשובות",
        "עמוד",
        "השאלות1",
        "השאלות2",
        "השאלות3",
        "השאלות4",
        "השאלות5",
        "השאלות6",
        "השאלות7",
        "השאלות8",
        "השאלות9",
        "משרדהחינוך",
        "מדינתישראל",
    ];
    has(t, &WORDS)
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    (n > 0).then(|| (v[(n - 1) / 2] + v[n / 2]) / 2.0)
}

/// A question number: page, character and the full stop beside it.
struct Number {
    page: usize,
    ch: usize,
    dot: Option<usize>,
    near: f64,
}

struct Part {
    page: usize,
    y0: f64,
    y1: f64,
}

struct Question {
    chapter: u32,
    parts: Vec<Part>,
}

/// Something above a question that may be the top of its figure: rows, and the heading beside it to mask.
struct Above {
    y0: f64,
    y1: f64,
    masks: Vec<Box4>,
}

/// Left and right edge of the body column, and right edge of the numbers.
#[derive(Clone, Copy)]
struct Frame {
    l: f64,
    b: f64,
    r: f64,
}

pub struct Finder<'p> {
    id: &'p str,
    pages: &'p mut [Page],
    body: Vec<usize>,
    main: Frame,
    /// How far a page stands from the usual place.
    shift: BTreeMap<usize, f64>,
    review: BTreeMap<usize, Vec<String>>,
    /// Page furniture inside or beside the cuts, by page.
    furniture: BTreeMap<usize, Vec<Box4>>,
    /// What headings and instructions of each chapter say, for the points.
    said: BTreeMap<u32, Vec<String>>,
    known_width: bool,
    title_page: bool,
}

impl<'p> Finder<'p> {
    /// `title_page`: a paper without the Ministry's running header has a first page that holds no questions.
    pub fn new(id: &'p str, pages: &'p mut [Page], title_page: bool) -> Self {
        // Booklets have more pages before the questions: those have no running header.
        let first = (title_page as usize..pages.len())
            .find(|&i| pages[i].lines.iter().any(|l| l.base < 0.2 * pages[i].h && is_head(&l.tight)))
            .unwrap_or(title_page as usize)
            .min(pages.len());
        // The formula sheets bound in behind the questions.
        let end = (first..pages.len())
            .find(|&i| pages[i].lines.iter().take(3).any(|l| l.tight.contains("נוסחאוןמתמטיקה")))
            .unwrap_or(pages.len());
        let body = (first..end).filter(|&i| pages[i].has_text()).collect();
        Finder {
            id,
            pages,
            body,
            main: Frame { l: 0.0, b: 0.0, r: 0.0 },
            shift: BTreeMap::new(),
            review: BTreeMap::new(),
            furniture: BTreeMap::new(),
            said: BTreeMap::new(),
            known_width: true,
            title_page,
        }
    }

    // ---- numbers, frame, column ----

    fn numbers(&mut self) -> Vec<Number> {
        let mut found: Vec<(Number, f64, char)> = Vec::new();
        for &pi in &self.body {
            let p = &self.pages[pi];
            for (i, c) in p.chars.iter().enumerate() {
                if !('1'..='9').contains(&c.c) || c.x1 < 0.6 * p.w {
                    continue;
                }
                let row: Vec<(usize, &crate::page::Char)> =
                    p.chars.iter().enumerate().filter(|(k, o)| *k != i && (o.base - c.base).abs() < 6.0).collect();
                if row.iter().any(|(_, o)| o.x0 > c.x1 - 0.5 && o.c != '.') {
                    continue;
                }
                let left = row.iter().filter(|(_, o)| o.x1 < c.x0 + 0.5 && o.c != '.').map(|(_, o)| o.x1);
                let near = left.reduce(f64::max).unwrap_or_else(|| {
                    // An exam whose words are drawings, not text.
                    p.ink.ink_box(c.x0 - 60.0, c.y0, c.x0 - 8.0, c.y1).map_or(0.0, |b| b[2])
                });
                if near > 0.0 && c.x0 - near < 5.0 {
                    continue;
                }
                let beside = |d: f64, most: f64| -1.0 < d && d < most;
                let dot = row
                    .iter()
                    .find(|(_, o)| o.c == '.' && (beside(c.x0 - o.x1, 5.0) || beside(o.x0 - c.x1, 4.0)))
                    .map(|(k, _)| *k);
                found.push((Number { page: pi, ch: i, dot, near }, c.x1, c.c));
            }
        }
        let mut best: Vec<usize> = Vec::new();
        // A few exams have a page set some points to the side.
        for loose in [4.0, 16.0] {
            for r in &found {
                let mut seq = Vec::new();
                for (k, t) in found.iter().enumerate() {
                    if (t.1 - r.1).abs() < loose && t.2.to_digit(10) == Some(seq.len() as u32 + 1) {
                        seq.push(k);
                    }
                }
                if seq.len() > best.len() && (loose < 5.0 || seq.len() > 4) {
                    best = seq;
                }
            }
            if best.len() >= 4 {
                break;
            }
        }
        let mid = median(best.iter().map(|&k| found[k].1).collect()).unwrap_or(0.0);
        for &pi in &self.body {
            let off = median(best.iter().filter(|&&k| found[k].0.page == pi).map(|&k| found[k].1 - mid).collect());
            if let Some(d) = off.filter(|d| d.abs() > 5.0) {
                self.shift.insert(pi, d);
            }
        }
        let mut k = 0;
        found.retain(|_| {
            k += 1;
            best.contains(&(k - 1))
        });
        found.into_iter().map(|f| f.0).collect()
    }

    fn frame(&mut self, nums: &[Number]) -> Result<Frame, CutError> {
        let odd = || CutError::Layout("no text column".into());
        let r = median(nums.iter().map(|n| self.pages[n.page].chars[n.ch].x1).collect()).ok_or_else(odd)?;
        let b = median(nums.iter().map(|n| n.near).filter(|&n| n > r - 45.0).collect()).ok_or_else(odd)?;
        let mut lefts = Vec::new();
        for p in self.body.iter().map(|&i| &self.pages[i]) {
            if let Some(l) = p.lines.iter().find(|l| l.base < 0.2 * p.h && is_head(&l.tight)) {
                lefts.push(p.ink.ink_box(0.0, l.y0 - 1.0, p.w * 0.5, l.y1 + 3.0).map_or(l.x0, |b| b[0]));
            }
        }
        // No running header: the leftmost line of words.
        let words = |p: &Page| p.lines.iter().filter(|l| hebrew(l) > 9).map(|l| l.x0).reduce(f64::min);
        let mut l = median(lefts)
            .or_else(|| median(self.body.iter().filter_map(|&i| words(&self.pages[i])).collect()))
            .ok_or_else(odd)?;
        // The header gives the left margin, a few points off now and then: use the width of the layout.
        self.known_width = BOOKLET_WIDTHS.iter().any(|w| (b - l - w).abs() < 1.5);
        for width in FAMILY_WIDTHS {
            if -11.0 < b - l - width && b - l - width < 3.0 {
                l = b - width;
                self.known_width = true;
            }
        }
        if !self.title_page {
            // Nobody's layout: a figure may stand further left than any words.
            let inks =
                self.body.iter().map(|&i| &self.pages[i]).filter_map(|p| p.ink.ink_box(15.0, 15.0, b, p.h - 15.0));
            l = inks.map(|x| x[0] - 1.0).fold(l, f64::min);
        }
        if b - l < 200.0 { Err(odd()) } else { Ok(Frame { l, b, r }) }
    }

    /// The column on one page.
    fn at(&self, page: usize) -> Frame {
        let d = self.shift.get(&page).copied().unwrap_or(0.0);
        Frame { l: self.main.l + d, b: self.main.b + d, r: self.main.r + d }
    }

    // ---- page furniture ----

    /// Top of the area that can hold questions.
    fn top(&self, pi: usize) -> f64 {
        let (p, f) = (&self.pages[pi], self.at(pi));
        let mut top: f64 = 0.0;
        let head = p.lines.iter().find(|l| l.base < 0.2 * p.h && is_head(&l.tight)).map(|l| l.base);
        if let Some(h) = head {
            for l in p.lines.iter().filter(|l| (l.base - h).abs() < 17.0) {
                let t = &l.tight;
                let short = l.base > h && t.chars().count() < 8 && l.x1 < 0.6 * p.w && hebrew(l) > 0;
                if l.base == h || is_page_no(t) || short {
                    top = top.max(l.y1);
                }
            }
        }
        // The rule under the header.
        for (a, b) in p.ink.bands(top - 9.0, p.h.min(top + 30.0), 0.0, p.w) {
            let rule = p.ink.ink_box(0.0, a, p.w, b).is_some_and(|x| x[0] < f.l + 14.0 && x[2] - x[0] > 80.0);
            if a < top + 9.0 && b - a < 2.5 && rule {
                top = top.max(b);
            } else if head.is_some() && a <= top && top < b && b < top + 3.0 {
                top = b; // the rule touches the letters
            }
        }
        top + 0.5
    }

    /// Takes "continued on page N" with its arrow, the corner code and crop marks out of the ink.
    /// A last line of text may share rows with them, so they are boxes, not a cut-off height.
    fn erase_footer(&mut self, pi: usize) {
        let f = self.at(pi);
        let p = &self.pages[pi];
        let mut boxes: Vec<Box4> = Vec::new();
        let hull = |cs: &[usize]| {
            cs.iter().map(|&i| &p.chars[i]).fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, c| {
                [b[0].min(c.x0), b[1].min(c.y0), b[2].max(c.x1), b[3].max(c.y1)]
            })
        };
        for l in &p.lines {
            let from = if l.tight.contains('/') { 0.55 } else { 0.3 };
            if l.base > from * p.h && is_footer(&l.tight) {
                let mut cs = l.ix.clone();
                cs.sort_by(|&a, &b| p.chars[a].x0.total_cmp(&p.chars[b].x0));
                let mut run = vec![cs[0]];
                for &i in &cs[1..] {
                    let gap = p.chars[i].x0 - p.chars[run[run.len() - 1]].x1;
                    if gap > 14.0
                        || gap > 1.5 && p.chars[i].c != '/' && p.line(l.base, run.clone()).tight.contains("המשךבעמוד")
                    {
                        break;
                    }
                    run.push(i);
                }
                let [mut x0, mut y0, x1, mut y1] = hull(&run);
                // The triangle, taller than the text.
                if let Some(a) = p.ink.ink_box(x0 - 16.0, y0 - 9.0, x0 - 0.3, y1 + 9.0) {
                    (x0, y0, y1) = (a[0], y0.min(a[1]), y1.max(a[3]));
                }
                boxes.push([x0 - 0.7, y0 - 0.7, x1 + 0.7, y1 + 0.7]);
            }
            // "page 7" of a booklet, on grey
            let low = |far: f64| -> Vec<usize> { l.ix.iter().copied().filter(|&i| p.chars[i].x0 > far).collect() };
            if l.base > 0.85 * p.h {
                let cs = low(0.6 * p.w);
                let holds = |c: char| cs.iter().any(|&i| p.chars[i].c == c);
                if holds('ע') && holds('ד') && cs.iter().all(|&i| "עמוד/0123456789".contains(p.chars[i].c)) {
                    let b = hull(&cs);
                    boxes.push([b[0] - 9.0, l.y0 - 8.0, b[2] + 9.0, l.y1 + 8.0]);
                }
            }
            if l.base > 0.9 * p.h {
                let cs: Vec<usize> = low(f.b).into_iter().filter(|&i| p.chars[i].c.is_ascii_digit()).collect();
                if cs.len() == 2 {
                    let b = hull(&cs);
                    boxes.push([b[0] - 1.0, b[1] - 1.0, b[2] + 1.0, b[3] + 1.0]);
                }
            }
        }
        let shapes = p.ink.shapes();
        let holds_char = |s: &Box4, by: f64, plus: bool| {
            p.chars.iter().filter(|c| plus || c.c != '+').any(|c| {
                let (x, y) = c.mid();
                s[0] - by < x && x < s[0] + s[2] + by && s[1] - by < y && y < s[1] + s[3] + by
            })
        };
        let mark = |v: f64| 3.0 < v && v < 11.0;
        let outer = |y: f64, low: f64| y < 0.15 * p.h || y > low * p.h;
        let grown = |s: &Box4| [s[0] - 0.3, s[1] - 0.3, s[0] + s[2] + 0.3, s[1] + s[3] + 0.3];
        let small: Vec<&Box4> = shapes
            .iter()
            .filter(|s| mark(s[2]) && mark(s[3]) && outer(s[1], 0.7) && !holds_char(s, 1.0, true))
            .collect();
        // Crop marks: a pair at one height, a page width apart.
        for m in &small {
            let twin = |o: &&Box4| {
                (m[1] - o[1]).abs() < 1.0
                    && (m[2] - o[2]).abs() < 0.6
                    && (m[3] - o[3]).abs() < 0.6
                    && (m[0] - o[0]).abs() > 380.0
            };
            if small.iter().any(twin) {
                boxes.push(grown(m));
            }
        }
        for s in &shapes {
            let [x, y, w, h] = *s;
            // Fold and cut lines in the margin.
            if w > 15.0 && h < 2.0 && (x + w < f.l || x > f.r + 4.0)
                || w < 2.0 && h > 15.0 && (x < 2.0 || x + w > p.w - 2.0)
            {
                boxes.push(grown(s));
            }
            let square = 7.0 < w && w < 10.0 && 7.0 < h && h < 10.0;
            let cross = square && (x + w < f.l + 2.0 || x > f.r - 6.0) && outer(y, 0.75);
            let lone = mark(w) && mark(h) && (x < f.l + 24.0 || x > f.r - 6.0) && outer(y, 0.7);
            if (!cross && !lone) || holds_char(s, 0.0, false) {
                continue;
            }
            if cross
                || !p.ink.any([x + w + 2.0, y - 6.0, x + w + 60.0, y + h + 6.0])
                    && !p.ink.any([x - 20.0, y - 12.0, x + w + 60.0, y - 1.0])
                    && !holds_char(s, 1.0, true)
            {
                boxes.push(grown(s));
            }
        }
        for b in &boxes {
            self.pages[pi].ink.erase(*b);
        }
        self.furniture.insert(pi, boxes);
    }

    fn hide(&mut self, page: usize, b: Box4) {
        self.furniture.entry(page).or_default().push(b);
        self.pages[page].ink.erase_near(b);
    }

    fn flag(&mut self, q: usize, why: &str) {
        let r = self.review.entry(q).or_default();
        if !r.iter().any(|w| w == why) {
            r.push(why.into());
        }
    }

    // ---- headings ----

    /// The words of a heading: from the right margin to the first wide gap, without labels of a figure beside it.
    fn words_of(&self, page: usize, l: &Line) -> Line {
        let p = &self.pages[page];
        let mut cs = l.ix.clone();
        cs.sort_by(|&a, &b| p.chars[b].x1.total_cmp(&p.chars[a].x1));
        let (mut run, mut left) = (Vec::new(), f64::MAX);
        for i in cs {
            let c = &p.chars[i];
            if !run.is_empty() && left - c.x1 > 12.0 {
                break;
            }
            left = left.min(c.x0);
            run.push(i);
        }
        p.line(l.base, run)
    }

    /// A small heading over the number of a question: its text and a box to mask.
    fn heading_over(&self, page: usize, n: &Number, here: &[Line]) -> Option<(String, Box4)> {
        let (f, top) = (self.at(page), self.pages[page].chars[n.ch].y0);
        here.iter().filter(|l| l.x1 >= f.r - 12.0 && l.y1 <= top - 2.0 && !l.ix.contains(&n.ch)).find_map(|l| {
            let w = self.words_of(page, l);
            (w.tight.chars().count() >= 5 && hebrew(&w) > 0 && is_topic(&w.tight))
                .then(|| (clean(&w.text), [w.x0 - 2.0, w.y0 - 1.5, f.r + 6.0, w.y1 + 4.0]))
        })
    }

    /// The number may stand beside the small heading instead of the first line: the heading, and a box to mask.
    fn heading_beside(&self, page: usize, n: &Number, here: &[Line]) -> Option<(String, Box4)> {
        let l = here.iter().find(|l| l.ix.contains(&n.ch))?;
        let rest = l.ix.iter().copied().filter(|&i| i != n.ch && Some(i) != n.dot).collect();
        let w = self.words_of(page, &self.pages[page].line(l.base, rest));
        let plain = w.tight.chars().all(|c| is_heb(c) || c == ',') && w.x1 > self.at(page).b - 12.0;
        (plain && is_heading(&w.tight) && is_topic(&w.tight))
            .then(|| (clean(&w.text), [w.x0 - 2.0, w.y0 - 1.5, w.x1 + 2.0, w.y1 + 1.5]))
    }

    /// The top of a figure may stand level with the small heading over its question, like the tip of a pyramid.
    fn beside_heading(&self, page: usize, a: f64, b: f64, here: &[Line]) -> Option<Above> {
        let (p, f) = (&self.pages[page], self.at(page));
        let words = here.iter().filter(|l| hebrew(l) > 0).flat_map(|l| p.on(l));
        let mut x0 = words.filter(|c| c.x1 > f.r - 160.0 && is_heb(c.c)).map(|c| c.x0).reduce(f64::min)?;
        let mut run: Vec<_> = here.iter().flat_map(|l| p.on(l)).collect();
        run.sort_by(|a, b| b.x1.total_cmp(&a.x1));
        for c in run {
            if c.x1 < x0 && x0 - c.x1 < 12.0 {
                x0 = c.x0; // the whole heading, up to a wide gap
            }
        }
        let fig = p.ink.ink_box(f.l - 6.0, a, x0 - 14.0, b)?;
        if fig[3] - fig[1] < 3.0 || x0 < f.l + 120.0 {
            return None;
        }
        Some(Above { y0: fig[1], y1: b, masks: vec![[x0 - 2.0, a - 0.5, f.r + 6.0, b + 0.3]] })
    }

    fn is_stop(&self, page: usize, l: &Line, num: Option<&Number>, running: bool) -> bool {
        if num.is_some_and(|n| l.ix.contains(&n.ch)) {
            return false;
        }
        let (t, f) = (&l.tight, self.at(page));
        if always_stops(t) {
            return true;
        }
        if running && !is_heading(t) {
            return false;
        }
        let edge = if f.r - f.b > 21.0 { 12.0 } else { 6.0 };
        l.x1 > f.b + 8.0 && l.x1 > f.r - edge && t.chars().count() > 4 && num.is_none()
    }

    /// Rows of ink as blocks. A numerator or exponent may float above the line that holds the question number.
    fn rows(&self, page: usize, marks: &[&Number]) -> Vec<(f64, f64)> {
        let (p, f) = (&self.pages[page], self.at(page));
        let mut rows: Vec<(f64, f64)> = Vec::new();
        for (a, b) in p.ink.bands(self.top(page), p.h, f.l - 12.0, p.w.min(f.r + 6.0)) {
            match rows.last_mut() {
                Some(r) if a - r.1 < 0.6 => r.1 = b,
                _ => rows.push((a, b)),
            }
        }
        let mut out: Vec<(f64, f64)> = Vec::new();
        for (mut a, b) in rows {
            let num = marks.iter().any(|m| within(p.chars[m.ch].mid().1, a, b));
            while num && let Some(&(u, v)) = out.last() {
                let words = p.chars.iter().any(|c| is_heb(c.c) && c.y0 < v && c.y1 > u && c.x1 > f.l);
                let before = if out.len() > 1 { u - out[out.len() - 2].1 } else { 99.0 };
                if words || a - v > 6.0 || a - v >= before || v - u > 25.0 {
                    break;
                }
                a = u;
                out.pop();
            }
            out.push((a, b));
        }
        out
    }

    // ---- the walk ----

    pub fn run(mut self) -> Result<QuestionFile, CutError> {
        if self.body.is_empty() {
            return Err(CutError::NoText);
        }
        let nums = self.numbers();
        if nums.is_empty() {
            return Err(CutError::NoQuestions);
        }
        // Every paper so far has at least five questions. One or two mean that most numbers were not read.
        if nums.len() < 3 {
            return Err(CutError::Layout(format!("only {} question numbers", nums.len())));
        }
        self.main = self.frame(&nums)?;
        let mut qs: Vec<Option<Question>> = nums.iter().map(|_| None).collect();
        let mut instr: Vec<String> = Vec::new();
        let mut titles: BTreeMap<u32, String> = BTreeMap::new();
        let (mut chapter, mut current, mut in_head) = (0u32, None::<usize>, false);
        // Topic headings inside a chapter are not chapters of their own.
        let named = self.body.iter().any(|&i| self.pages[i].lines.iter().any(|l| starts(&l.tight, &CHAPTERS)));
        for pi in self.body.clone() {
            let f = self.at(pi);
            self.erase_footer(pi);
            let marks: Vec<&Number> = nums.iter().filter(|n| n.page == pi).collect();
            // Does the open question already have a part on this page?
            let mut open = false;
            let mut above: Option<Above> = None;
            for (mut a, b) in self.rows(pi, &marks) {
                let p = &self.pages[pi];
                let mut here: Vec<Line> = p
                    .lines
                    .iter()
                    .filter(|l| l.y1 > a + 0.3 && l.y0 < b - 0.3 && !is_footer(&l.tight))
                    .cloned()
                    .collect();
                let num: Vec<usize> = (0..nums.len())
                    .filter(|&i| nums[i].page == pi && within(p.chars[nums[i].ch].mid().1, a, b))
                    .collect();
                for l in here.extract_if(.., |l| goes_on(&l.tight)) {
                    self.hide(pi, [l.x0 - 2.0, l.y0 - 2.0, l.x1 + 2.0, l.y1 + 2.0]);
                }
                let first = num.first().map(|&i| &nums[i]);
                let mut stop: Vec<bool> = here.iter().map(|l| self.is_stop(pi, l, first, current.is_some())).collect();
                if let Some(&n) = num.first() {
                    let ch = nums[n].ch;
                    for (l, s) in here.iter().zip(&mut stop).filter(|(_, s)| **s) {
                        if starts(&l.tight, &["בהצלחה", "בצלחה", "זכותהיוצרים", "איןלהעתיק"])
                        {
                            self.hide(pi, [l.x0 - 3.0, l.y0 - 2.0, l.x1 + 3.0, l.y1 + 2.0]);
                            *s = false;
                        }
                    }
                    let over = self.heading_over(pi, &nums[n], &here);
                    if let Some((text, mask)) = over.or_else(|| self.heading_beside(pi, &nums[n], &here)) {
                        // The figure of the question reaches up beside the small heading, so they share rows.
                        if !named {
                            chapter += 1;
                            titles.insert(chapter, text);
                        }
                        self.hide(pi, mask);
                        here.iter().zip(&mut stop).for_each(|(l, s)| *s &= l.y0 > mask[3]);
                    }
                    if stop.iter().any(|s| *s) {
                        self.flag(n, "heading or instructions share rows with the question");
                    }
                    if num.len() > 1 {
                        self.flag(n, "two question numbers in one block of rows");
                    }
                    if open && self.pages[pi].chars[ch].y0 - a > 22.0 {
                        self.flag(n, "content starts well above the question number");
                    }
                    // The top of a figure over the first line of the page, still counted with the question before.
                    if let Some(q) = current.filter(|_| open).and_then(|c| qs[c].as_mut())
                        && q.parts.len() > 1
                        && let Some(last) = q.parts.last()
                        && last.y1 - last.y0 < 45.0
                        && a - last.y1 < 16.0
                        && !self.pages[pi]
                            .lines
                            .iter()
                            .any(|l| hebrew(l) > 0 && l.tight.chars().count() > 9 && l.y1 > last.y0 && l.y0 < last.y1)
                    {
                        a = last.y0;
                        q.parts.pop();
                    }
                    let mut part = Part { page: pi, y0: a, y1: b };
                    if let Some(over) = above.take().filter(|o| a - o.y1 < 14.0) {
                        part.y0 = over.y0;
                        over.masks.iter().for_each(|m| self.hide(pi, *m));
                    }
                    current = Some(n);
                    open = true;
                    qs[n] = Some(Question { chapter, parts: vec![part] });
                    in_head = false;
                } else if stop.iter().any(|s| *s) {
                    current = None;
                    open = false;
                    above = self.beside_heading(pi, a, b, &here);
                    for (l, s) in here.iter().zip(&stop) {
                        let t = &l.tight;
                        let at_edge = l.x1 > f.r - 8.0 && is_topic(t);
                        let is_chapter = t.starts_with("פרק");
                        let opens = is_chapter || (!named && *s && at_edge);
                        self.said.entry(chapter + opens as u32).or_default().push(clean(&l.text));
                        if !s {
                            // Second line of a heading, set tight against its neighbours.
                            let points = t.trim_matches(|c: char| "()⅓⅔".contains(c) || c.is_ascii_digit());
                            if in_head
                                && t.chars().count() > 4
                                && hebrew(l) > 0
                                && !points.starts_with("נקודות")
                                && let Some(o) = titles.get_mut(&chapter)
                            {
                                *o += " ";
                                *o += &clean(&l.text);
                            }
                        } else if named && !is_chapter && at_edge {
                            in_head = false;
                        } else if is_chapter || at_edge {
                            chapter += 1;
                            let words = if named { l.text.clone() } else { self.words_of(pi, l).text };
                            titles.insert(chapter, clean(&words));
                            in_head = true;
                        } else if t.contains("תלישתדף") {
                            // the strip at the top of a booklet page
                        } else if is_instruction(t) {
                            instr.push(clean(&l.text));
                            in_head = false;
                        } else if !starts(t, &["בהצלחה", "זכות", "אין", "השאלות", "טיוטה", "בהמשךדפי", "נוסחאון"])
                            && !has(t, &["בהמשךדפי", "דפימחברתנוספים"])
                            && !instr.is_empty()
                            && !in_head
                        {
                            instr.push(clean(&l.text));
                        }
                    }
                } else if let Some(q) = current.and_then(|c| qs[c].as_mut()) {
                    if !open {
                        q.parts.push(Part { page: pi, y0: a, y1: b });
                        open = true;
                    }
                    if let Some(p) = q.parts.last_mut() {
                        p.y1 = b;
                    }
                } else {
                    let text = here.iter().find(|l| hebrew(l) > 0);
                    // A label at the top of a figure, between the heading and the first line of the question.
                    let ink = &self.pages[pi].ink;
                    let any = ink.ink_box(f.l - 12.0, a, (f.r + 6.0).min(self.pages[pi].w), b).is_some();
                    let digits = here.iter().all(|l| l.tight.chars().all(|c| c.is_ascii_digit()));
                    if text.is_none() && any && !digits {
                        above = Some(match above.take().filter(|o| a - o.y1 < 14.0) {
                            Some(o) => Above { y1: b, ..o },
                            None => Above { y0: a, y1: b, masks: Vec::new() },
                        });
                    }
                    if let Some(l) = text.filter(|l| in_head && l.tight.chars().count() > 4)
                        && let Some(o) = titles.get_mut(&chapter)
                    {
                        *o += " ";
                        *o += &clean(&l.text);
                    }
                }
            }
        }
        Ok(self.finish(&nums, qs, &titles, instr))
    }

    // ---- segments ----

    fn finish(
        mut self,
        nums: &[Number],
        qs: Vec<Option<Question>>,
        titles: &BTreeMap<u32, String>,
        instr: Vec<String>,
    ) -> QuestionFile {
        let mut out = Vec::new();
        for (i, q) in qs.into_iter().enumerate() {
            let Some(mut q) = q else {
                self.flag(i.saturating_sub(1), "the question after this one was not found");
                continue;
            };
            // A rule or a speck of the page furniture is no continuation.
            let mut k = 0;
            q.parts.retain(|t| {
                k += 1;
                let p = &self.pages[t.page];
                k == 1
                    || t.y1 - t.y0 > 40.0
                    || p.lines
                        .iter()
                        .any(|l| !l.tight.contains("נספח") && p.on(l).any(|c| t.y0 <= c.mid().1 && c.mid().1 <= t.y1))
            });
            let mut segments = Vec::new();
            for (k, part) in q.parts.iter().enumerate() {
                match self.segment(i, part, (k == 0).then_some(&nums[i])) {
                    Some(s) => segments.push(s),
                    None => self.flag(i, "empty segment"),
                }
            }
            let name = titles.get(&q.chapter).map(|t| title(t).replace("פינקציות", "פונקציות")).unwrap_or_default();
            out.push(QuestionEntry {
                id: format!("{}-q{}", self.id, i + 1),
                number: i as u32 + 1,
                chapter: Some(q.chapter),
                chapter_title: Some(name),
                points: self.points(q.chapter),
                segments,
                review: Vec::new(),
                same_as: None,
                small: None,
            });
        }
        self.doubts(&out, titles, &instr);
        for q in &mut out {
            q.review = self.review.remove(&(q.number as usize - 1)).unwrap_or_default();
        }
        QuestionFile { schema: 1, exam_id: self.id.into(), instructions: instr.join("\n"), questions: out }
    }

    fn segment(&mut self, i: usize, part: &Part, num: Option<&Number>) -> Option<Segment> {
        let f = self.at(part.page);
        let p = &self.pages[part.page];
        // The ink without the number.
        let number = num.map(|n| {
            let cs = [Some(n.ch), n.dot].into_iter().flatten().map(|i| &p.chars[i]);
            let b = cs.fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, c| {
                [b[0].min(c.x0), b[1].min(c.y0), b[2].max(c.x1), b[3].max(c.y1)]
            });
            [b[0] - 0.7, b[1] - 0.7, b[2] + 0.7, b[3] + 0.7]
        });
        let copy;
        let ink: &Ink = if let Some(b) = number {
            let mut c = p.ink.clone();
            c.erase(b);
            copy = c;
            &copy
        } else {
            &p.ink
        };
        let right = p.w.min(f.r + 6.0);
        let mut b = ink.ink_box(f.l - 12.0, part.y0, right, part.y1)?;
        if b[0] < f.l - 11.5 {
            b = ink.ink_box(f.l - 40.0, part.y0, right, part.y1)?; // a figure in the margin
        }
        // White rows above and below, so that the air never runs into a neighbour.
        let up = ink.bands(b[1] - AIR - 1.0, b[1] - 0.01, f.l - 12.0, right).last().map_or(AIR, |r| b[1] - r.1);
        let down =
            ink.bands(b[3] + 0.01, p.h.min(b[3] + AIR + 1.0), f.l - 12.0, right).first().map_or(AIR, |r| r.0 - b[3]);
        let mut rect = [
            (f.l.min(b[0]) - AIR).max(0.0),
            b[1] - AIR.min(up.max(0.0)),
            (f.b.max(b[2]) + AIR).min(p.w),
            b[3] + AIR.min(down.max(0.0)),
        ];
        // The air stops at squared paper and at the strip beside the page.
        for e in &p.erased {
            if e[1] == 0.0 && e[3] == p.h {
                if e[2] <= b[0] {
                    rect[0] = rect[0].max(e[2]);
                } else if e[0] >= b[2] {
                    rect[2] = rect[2].min(e[0]);
                }
            } else if b[3] <= e[1] + 1.0 {
                rect[3] = rect[3].min(e[1] + 0.3).max(b[3]);
            }
        }
        let furniture = self.furniture.get(&part.page).cloned().unwrap_or_default();
        for m in furniture.iter().filter(|m| b[3] <= m[1]) {
            rect[3] = rect[3].min(m[1].max(b[3] + 0.5));
        }
        let page_height = p.h;
        if b[0] < f.l - 4.0 {
            self.flag(i, "content reaches left of the column");
        }
        if b[2] > f.b + 4.0 {
            self.flag(i, "content reaches right of the column");
        }
        rect[3] = rect[3].min(page_height);
        let inside = |m: &Box4| [m[0].max(rect[0]), m[1].max(rect[1]), m[2].min(rect[2]), m[3].min(rect[3])];
        let mut masks: Vec<Box4> = number.iter().filter(|n| n[0] < rect[2]).map(inside).collect();
        masks.extend(furniture.iter().map(inside).filter(|m| m[2] - m[0] > 0.2 && m[3] - m[1] > 0.2));
        Some(Segment {
            page: part.page as u32,
            column: [round(f.l), round(f.b)],
            rect: rect.map(round),
            masks: masks.into_iter().map(|m| m.map(round)).collect(),
            letter: None,
        })
    }

    /// "(לכל שאלה – 25 נקודות)", or the points of the chapter when one question is answered. A chapter that does not
    /// say goes by the others when they agree: an exam gives its questions equal weight.
    fn points(&self, chapter: u32) -> Option<String> {
        let of = |c: u32| -> Option<&'static str> {
            let text = self.said.get(&c)?.join(" ");
            let number = |t: &str| -> Option<String> {
                let i = t.find(|c: char| c.is_ascii_digit())?;
                (t[..i].chars().count() <= 6)
                    .then(|| t[i..].chars().take_while(|c| c.is_ascii_digit() || "⅓⅔½".contains(*c)).collect())
            };
            let v = match text.find("לכל שאלה") {
                Some(i) => number(&text[i + "לכל שאלה".len()..]),
                None if has(&text, &["על שאלה אחת", "על אחת"]) => text.find("נקודות").map(|i| {
                    let t: Vec<char> = text[..i].trim_end().chars().collect();
                    let n = t.iter().rev().take_while(|c| c.is_ascii_digit() || "⅓⅔½".contains(**c)).count();
                    t[t.len() - n..].iter().collect()
                }),
                None => None,
            }?;
            match v.as_str() {
                "33⅓" => Some("33⅓"),
                "25" => Some("25"),
                "20" => Some("20"),
                "16" | "16⅔" => Some("16⅔"),
                _ => None,
            }
        };
        of(chapter)
            .or_else(|| {
                let mut all: Vec<_> = self.said.keys().filter_map(|&c| of(c)).collect();
                all.dedup();
                (all.len() == 1).then(|| all[0])
            })
            .map(Into::into)
    }

    // ---- second look ----

    /// Everything that suggests a cut is not right, beyond what the walk noticed.
    fn doubts(&mut self, qs: &[QuestionEntry], titles: &BTreeMap<u32, String>, instr: &[String]) {
        let Some(last) = qs.last() else { return };
        let last_ix = last.number as usize - 1;
        // Words on an exam page that no question holds, as tools/cut/lost.py looks for them.
        let first_page = qs.iter().flat_map(|q| &q.segments).map(|s| s.page as usize).min().unwrap_or(0);
        let end_page = qs.iter().flat_map(|q| &q.segments).map(|s| s.page as usize).max().unwrap_or(0);
        let mut lost: Vec<usize> = Vec::new();
        let titles: Vec<String> = titles.values().map(|t| squeeze(t)).collect();
        for &pi in self.body.iter().filter(|&&i| i >= first_page) {
            let p = &self.pages[pi];
            let mine: Vec<(usize, &Segment)> = qs
                .iter()
                .flat_map(|q| q.segments.iter().map(move |s| (q.number as usize - 1, s)))
                .filter(|(_, s)| s.page as usize == pi)
                .collect();
            let top = mine.iter().map(|(_, s)| s.rect[1]).reduce(f32::min).unwrap_or(0.0) as f64;
            for l in p.lines.iter().filter(|l| hebrew(l) >= 5 && !is_known(&l.tight)) {
                let (x, y) = ((l.x0 + l.x1) / 2.0, (l.y0 + l.y1) / 2.0);
                let held = |s: &Segment| {
                    let r = s.rect.map(|v| v as f64);
                    r[1] <= y && y <= r[3] && r[0] <= x && x <= r[2]
                };
                if mine.iter().any(|(_, s)| held(s)) || (pi == first_page && y < top) || pi > end_page {
                    continue;
                }
                // A further line of a chapter heading, set in the middle.
                if l.x1 < self.at(pi).b - 30.0 && titles.iter().any(|t| t.contains(&l.tight)) {
                    continue;
                }
                let before =
                    qs.iter().rfind(|q| q.segments.iter().any(|s| (s.page as usize, s.rect[1] as f64) < (pi, y)));
                lost.push(before.map_or(0, |q| q.number as usize - 1));
            }
        }
        for i in lost {
            self.flag(i, "words after this question belong to no question");
        }
        // Letters cut in half at an edge.
        for q in qs {
            for s in &q.segments {
                let p = &self.pages[s.page as usize];
                let r = s.rect.map(|v| v as f64);
                let hidden = self.furniture.get(&(s.page as usize));
                let cut = p.chars.iter().any(|c| {
                    let (x, y) = c.mid();
                    let over = |e: f64| c.y0 < e - 1.0 && c.y1 > e + 1.0;
                    let covers = |m: &Box4| m[0] <= x && x <= m[2] && m[1] <= y && y <= m[3];
                    r[0] < x
                        && x < r[2]
                        && is_heb(c.c)
                        && (over(r[1]) || over(r[3]))
                        && !hidden.is_some_and(|h| h.iter().any(covers))
                });
                if cut {
                    self.flag(q.number as usize - 1, "letters are cut at the edge");
                }
                if s.rect[3] - s.rect[1] < 25.0 && q.segments.len() == 1 {
                    self.flag(q.number as usize - 1, "very short question");
                }
            }
        }
        // The words may be drawings: then nothing here was read, only numbers.
        for q in qs {
            let words = q.segments.iter().map(|s| {
                let p = &self.pages[s.page as usize];
                let r = s.rect.map(|v| v as f64);
                p.lines.iter().filter(|l| l.y0 >= r[1] && l.y1 <= r[3]).map(hebrew).sum::<usize>()
            });
            if words.sum::<usize>() < 40 {
                self.flag(q.number as usize - 1, "few words could be read");
            }
        }
        // "מן השאלות 1–5" gives the number of questions.
        let mut said = 0;
        for t in self.said.values().flatten().chain(instr) {
            let t = squeeze(t);
            for (i, w) in t.match_indices("השאלות") {
                let mut n = t[i + w.len()..].chars();
                if let (Some(a), Some('-' | '–'), Some(b)) = (n.next(), n.next(), n.next())
                    && let (Some(_), Some(b)) = (a.to_digit(10), b.to_digit(10))
                {
                    said = said.max(b);
                }
            }
        }
        if said > 0 && said != last.number {
            self.flag(last_ix, "the instructions name another number of questions");
        }
        if !self.known_width {
            self.flag(0, "unknown page layout");
        }
        if qs.iter().any(|q| q.segments.is_empty()) {
            self.flag(last_ix, "a question without a place");
        }
    }
}

fn within(y: f64, a: f64, b: f64) -> bool {
    a - 0.5 <= y && y <= b + 0.5
}

pub(crate) fn round(v: f64) -> f32 {
    ((v * 100.0).round() / 100.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_that_end_a_question() {
        assert!(always_stops("פרקשני–גדילהודעיכה"));
        assert!(always_stops("ענועלאחתמןהשאלות4–5"));
        assert!(always_stops("12PM:3"));
        assert!(!always_stops("ענועלהסעיפים"));
        assert!(!always_stops("פרקזמן"));
        assert!(is_page_no("-3-") && !is_page_no("--") && !is_page_no("3"));
        assert!(goes_on("המשךהשאלהבעמודהבא") && goes_on("סעיפיםג-דבעמודהבא") && !goes_on("סעיפיםג-דבעמוד"));
    }

    #[test]
    fn median_of_even_and_odd() {
        assert_eq!(median(vec![3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(vec![4.0, 1.0]), Some(2.5));
        assert_eq!(median(vec![]), None);
    }
}
