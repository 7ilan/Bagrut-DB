//! Splits a maths bagrut paper into questions, on the user's own computer. See `README.md`.
//!
//! ```no_run
//! # fn main() -> Result<(), bagr_cut::CutError> {
//! # let (exam, solution, taxonomy) = (vec![], vec![], bagr_core::data::Taxonomy::default());
//! let cut = bagr_cut::cut(&exam, "35572-2027-1", &taxonomy)?;     // Cut { questions, tags, pages, .. }
//! let found = bagr_cut::answers(&solution, &cut.questions)?;      // Answers { parts, show_pages, .. }
//! # Ok(()) }
//! ```
//!
//! Both calls block for up to a few seconds: use a background thread. They return errors for files they do not
//! understand and catch panics of the PDF reader.

mod answers;
mod booklet;
mod finder;
mod ink;
mod page;
mod plain;
mod small;
mod tags;
mod text;
mod title_page;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use bagr_core::data::{QuestionFile, TagEntry, TagFile, Taxonomy, TextLayer};
use hayro::RenderCache;
use hayro::hayro_interpret::InterpreterCache;
use hayro::hayro_syntax::Pdf;

pub use answers::Answers;
use page::Page;

/// An exam has up to 24 pages.
const MAX_PAGES: usize = 60;
/// Each one holds a drawn page of about 40 MB.
const THREADS: usize = 3;
const MAX_BYTES: usize = 80 << 20;
/// Looked at between pages, so one strange page may run over it.
const TIME: Duration = Duration::from_secs(60);

/// A paper split into questions.
#[derive(Debug, Clone, PartialEq)]
pub struct Cut {
    pub questions: QuestionFile,
    /// A guess from the words of each question; every entry has low confidence.
    pub tags: TagFile,
    pub pages: u32,
    pub text_layer: TextLayer,
    /// What the paper says about itself, to compare with where it was found: `35572`, 2027, and 1, 6 or 8.
    pub code: Option<String>,
    pub year: Option<u16>,
    pub month: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CutError {
    /// Not a readable PDF.
    Pdf(String),
    /// Too many or too large pages, or too slow.
    TooLarge(String),
    /// The words are drawings or scans.
    NoText,
    /// No column of question numbers.
    NoQuestions,
    /// The page is set in a way this crate does not know.
    Layout(String),
    /// No answers that surely belong to this exam.
    NoAnswers(String),
    /// The PDF reader gave up.
    Crashed,
}

impl std::fmt::Display for CutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CutError::Pdf(e) => write!(f, "invalid PDF: {e}"),
            CutError::TooLarge(e) => write!(f, "not an exam: {e}"),
            CutError::NoText => f.write_str("the file has no text to read"),
            CutError::NoQuestions => f.write_str("no question numbers found"),
            CutError::Layout(e) => write!(f, "unknown layout: {e}"),
            CutError::NoAnswers(e) => write!(f, "no answers: {e}"),
            CutError::Crashed => f.write_str("the PDF could not be read"),
        }
    }
}

impl std::error::Error for CutError {}

/// Splits a paper into questions and guesses their tags. Look at `review` of each question: not empty means doubt.
/// `same_as` stays empty.
pub fn cut(pdf: &[u8], exam_id: &str, taxonomy: &Taxonomy) -> Result<Cut, CutError> {
    cut_with(pdf, exam_id, taxonomy, true, true)
}

/// Like [`cut`], with every question in one piece, also one that consists of small questions.
pub fn cut_whole(pdf: &[u8], exam_id: &str, taxonomy: &Taxonomy) -> Result<Cut, CutError> {
    let first = match cut_with(pdf, exam_id, taxonomy, false, true) {
        Err(CutError::NoText | CutError::NoQuestions | CutError::Layout(_)) => {
            // A school's own exam often starts with question 1 right under its title.
            cut_with(pdf, exam_id, taxonomy, false, false)
        }
        done => done,
    };
    // The Ministry's papers say which one they are.
    if first.as_ref().is_ok_and(|c| c.code.is_some()) {
        return first;
    }
    let found = first.as_ref().map_or(0, |c| c.questions.questions.len());
    let plain = with_pages(pdf, |pages| {
        let q = plain::find(exam_id, &pages).filter(|q| q.questions.len() > found).ok_or(CutError::NoQuestions)?;
        Ok(finished(&pages, q, taxonomy))
    });
    plain.or(first)
}

/// Guesses topics from the words in the segments of `questions`, of a paper with this code if it has one. Questions without
/// words, as in a scan, get none.
pub fn guess(pdf: &[u8], questions: &QuestionFile, code: &str, taxonomy: &Taxonomy) -> Result<Vec<TagEntry>, CutError> {
    /// Hebrew words that say something.
    const LEAST: usize = 4;
    with_pages(pdf, |pages| {
        let texts = question_texts(&pages, questions);
        let file = QuestionFile { exam_id: format!("{code:0>5}-0-0"), ..questions.clone() };
        let words =
            |t: &String| t.split_whitespace().filter(|w| w.chars().filter(|&c| text::is_heb(c)).count() > 1).count();
        let guessed = tags::guess(&file, &texts, taxonomy).questions;
        Ok(guessed.into_iter().zip(&texts).filter(|(_, t)| words(t) >= LEAST).map(|(g, _)| g).collect())
    })
}

fn cut_with(pdf: &[u8], exam_id: &str, taxonomy: &Taxonomy, divide: bool, title_page: bool) -> Result<Cut, CutError> {
    with_pages(pdf, |mut pages| {
        let mut questions = finder::Finder::new(exam_id, &mut pages, title_page).run()?;
        if divide {
            small::divide(&pages, &mut questions);
        }
        Ok(finished(&pages, questions, taxonomy))
    })
}

fn finished(pages: &[Page], questions: QuestionFile, taxonomy: &Taxonomy) -> Cut {
    let text_layer = match pages.iter().filter(|p| p.has_text()).count() {
        0 => TextLayer::None,
        n if n == pages.len() => TextLayer::Full,
        _ => TextLayer::Partial,
    };
    let paper = title_page::read(pages);
    let texts = question_texts(pages, &questions);
    Cut {
        tags: tags::guess(&questions, &texts, taxonomy),
        questions,
        pages: pages.len() as u32,
        text_layer,
        code: paper.code,
        year: paper.year,
        month: paper.month,
    }
}

/// Finds the answers in the Ministry's file of final answers. Questions in doubt are left out.
pub fn answers(pdf: &[u8], questions: &QuestionFile) -> Result<Answers, CutError> {
    with_pages(pdf, |pages| answers::find(&pages, questions))
}

fn question_texts(pages: &[Page], questions: &QuestionFile) -> Vec<String> {
    let text = |s: &bagr_core::geom::Segment| {
        let wide = |r: &[f32; 4]| r.map(|v| v as f64);
        let masks: Vec<_> = s.masks.iter().map(wide).collect();
        pages.get(s.page as usize).map_or(String::new(), |p| p.text_in(wide(&s.rect), &masks))
    };
    questions.questions.iter().map(|q| q.segments.iter().map(text).collect()).collect()
}

fn with_pages<T>(pdf: &[u8], work: impl FnOnce(Vec<Page>) -> Result<T, CutError>) -> Result<T, CutError> {
    if pdf.len() > MAX_BYTES {
        return Err(CutError::TooLarge(format!("{} bytes", pdf.len())));
    }
    let guarded = AssertUnwindSafe(|| {
        let start = Instant::now();
        let pdf = Pdf::new(pdf.to_vec()).map_err(|e| CutError::Pdf(e.to_string()))?;
        let n = pdf.pages().len();
        if n > MAX_PAGES {
            return Err(CutError::TooLarge(format!("{n} pages")));
        }
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get() / 2).clamp(1, THREADS).min(n.max(1));
        let (next, done) = (AtomicUsize::new(0), Mutex::new(Vec::with_capacity(n)));
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| {
                    // The caches cannot be shared between threads.
                    let (cache, names) = (RenderCache::new(), InterpreterCache::new());
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(p) = pdf.pages().get(i) else { return };
                        let page = if start.elapsed() > TIME {
                            Err(CutError::TooLarge("too slow".into()))
                        } else {
                            Page::read(p, &cache, &names)
                                .ok_or_else(|| CutError::TooLarge("page size or number of letters".into()))
                        };
                        done.lock().unwrap().push((i, page));
                    }
                });
            }
        }); // panics here if a thread did
        let mut done = done.into_inner().unwrap();
        done.sort_by_key(|(i, _)| *i);
        let pages = done.into_iter().map(|(_, p)| p).collect::<Result<Vec<_>, _>>()?;
        work(pages)
    });
    catch_unwind(guarded).unwrap_or(Err(CutError::Crashed))
}

/// For the example and the tests: looking at files beside the cuts that people checked.
#[doc(hidden)]
pub mod check {
    use std::collections::BTreeMap;

    use bagr_core::geom::Segment;

    use super::*;

    /// The questions with small ones in the place of those that consist of them. For the cuts that Python made.
    pub fn divided(pdf: &[u8], questions: &QuestionFile) -> Result<QuestionFile, CutError> {
        with_pages(pdf, |pages| {
            let mut out = questions.clone();
            small::divide(&pages, &mut out);
            Ok(out)
        })
    }

    /// The answers to them, out of the answers to whole questions.
    pub fn small_answers(
        pdf: &[u8],
        questions: &QuestionFile,
        parts: &BTreeMap<u32, Vec<Segment>>,
    ) -> Result<BTreeMap<u32, Vec<Vec<Segment>>>, CutError> {
        with_pages(pdf, |pages| Ok(small::answers(&pages, questions, parts)))
    }

    /// The words of each question that the tags go by, for `tools/train.py`.
    pub fn features(pdf: &[u8], questions: &QuestionFile) -> Result<Vec<Vec<String>>, CutError> {
        with_pages(pdf, |pages| {
            let texts = question_texts(&pages, questions);
            let of = |(q, t): (_, &String)| tags::features(&questions.exam_id, q, t).into_iter().collect();
            Ok(questions.questions.iter().zip(&texts).map(of).collect())
        })
    }

    /// Letters and digits that `truth` shows and `mine` does not, by question number.
    pub fn lost(pdf: &[u8], truth: &QuestionFile, mine: &QuestionFile) -> Result<Vec<(u32, String)>, CutError> {
        with_pages(pdf, |pages| {
            let shows = |q: &bagr_core::data::QuestionEntry, page: usize, c: &page::Char| {
                let (x, y) = c.mid();
                let (x, y) = (x as f32, y as f32);
                let inside = |r: &[f32; 4]| r[0] <= x && x <= r[2] && r[1] <= y && y <= r[3];
                q.segments.iter().any(|s| s.page as usize == page && inside(&s.rect) && !s.masks.iter().any(inside))
            };
            let mut out = Vec::new();
            for t in &truth.questions {
                let m = mine.questions.iter().find(|m| m.number == t.number);
                let mut gone = String::new();
                for (i, p) in pages.iter().enumerate() {
                    let chars = p.chars.iter().filter(|c| shows(t, i, c) && !m.is_some_and(|m| shows(m, i, c)));
                    gone.extend(chars.map(|c| c.c));
                }
                if !gone.is_empty() {
                    out.push((t.number, gone));
                }
            }
            Ok(out)
        })
    }

    /// The lines of every page, for finding out why a file is read wrongly.
    pub fn lines(pdf: &[u8]) -> Result<String, CutError> {
        with_pages(pdf, |pages| {
            let mut out = String::new();
            for (i, p) in pages.iter().enumerate() {
                out += &format!("== page {i}, {:.0} x {:.0}, answer paper {:?}\n", p.w, p.h, p.erased);
                for l in &p.lines {
                    out += &format!("{:.1} {:.1}-{:.1} {}\n", l.base, l.x0, l.x1, l.text);
                }
            }
            Ok(out)
        })
    }
}
