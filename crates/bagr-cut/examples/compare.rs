//! Compares this crate with the cuts, answers and tags in `data/`, which people checked. Needs the exam PDFs.
//!
//!     cargo run --release -p bagr-cut --example compare -- [cut|answers|tags|json|features|lines] [exam ids or years] [--held|--dev] [-v]
//!
//! `BAGRUT_DB_DATA` names the folder that holds `pdf` and `solutions`; else the `data` of a parent folder is used.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use bagr_core::data::{Bundle, QuestionFile, SolutionKind, load_dir};
use bagr_core::geom::Segment;

/// One exam in three was put aside: nobody looked at its results while the rules were written.
fn held_out(id: &str) -> bool {
    let n = |r: std::ops::Range<usize>| id[r].parse::<u32>().unwrap_or(0);
    (n(3..5) + n(6..10) + n(11..12)) % 3 == 0
}

fn pdf_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("BAGRUT_DB_DATA") {
        return d.into();
    }
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    here.ancestors().map(|p| p.join("data")).find(|p| p.join("pdf").is_dir()).expect("no folder with exam PDFs")
}

fn far(a: &Segment, b: &Segment) -> f32 {
    let edges = a.rect.iter().zip(&b.rect).chain(a.column.iter().zip(&b.column));
    edges.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
}

/// Largest distance between edges, if the parts are on the same pages.
fn distance(a: &[Segment], b: &[Segment]) -> Option<f32> {
    (a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.page == b.page))
        .then(|| a.iter().zip(b).map(|(a, b)| far(a, b)).fold(0.0, f32::max))
}

type Counts = BTreeMap<&'static str, usize>;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().map_or("cut", |s| s.as_str());
    let has = |f: &str| args.iter().any(|a| a == f);
    let verbose = has("-v");
    let names: Vec<&String> = args.iter().skip(1).filter(|a| !a.starts_with('-')).collect();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let data = load_dir(&root).expect("data");
    let pdfs = pdf_dir();
    let ids: Vec<&QuestionFile> = data
        .questions
        .iter()
        .filter(|q| match names.is_empty() {
            true => q.exam_id[6..10] >= *"2021",
            false => names.iter().any(|n| q.exam_id == **n || q.exam_id[6..10] == **n || **n == "all"),
        })
        .filter(|q| !(has("--held") && !held_out(&q.exam_id) || has("--dev") && held_out(&q.exam_id)))
        .collect();
    let next = AtomicUsize::new(0);
    let sums: Mutex<[Counts; 2]> = Mutex::default();
    let out: Mutex<Vec<serde_json::Value>> = Mutex::default();
    std::thread::scope(|s| {
        for _ in 0..if has("--one") { 1 } else { 3 } {
            s.spawn(|| {
                while let Some(truth) = ids.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let id = &truth.exam_id;
                    let mut n = Counts::new();
                    let mut say = String::new();
                    let folder = if mode == "answers" { "solutions" } else { "pdf" };
                    let Ok(pdf) = std::fs::read(pdfs.join(folder).join(format!("{id}.pdf"))) else { continue };
                    match mode {
                        "cut" => cut(&pdf, truth, &data, &mut n, &mut say),
                        "answers" => answers(&pdf, truth, &data, &mut n, &mut say),
                        "tags" => tags(&pdf, truth, &data, &mut n, &mut say),
                        "json" => {
                            if let Ok(c) = bagr_cut::cut(&pdf, id, &data.taxonomy) {
                                out.lock()
                                    .unwrap()
                                    .push(serde_json::json!({ "questions": c.questions, "tags": c.tags }));
                            }
                        }
                        "features" => {
                            if let Ok(f) = bagr_cut::check::features(&pdf, truth) {
                                out.lock().unwrap().push(serde_json::json!({ "id": id, "features": f }));
                            }
                        }
                        "lines" => println!("{}", bagr_cut::check::lines(&pdf).unwrap_or_else(|e| e.to_string())),
                        _ => panic!("cut, answers, tags, json, features or lines"),
                    }
                    let mut sums = sums.lock().unwrap();
                    let sum = &mut sums[held_out(id) as usize];
                    n.into_iter().for_each(|(k, v)| *sum.entry(k).or_default() += v);
                    *sum.entry("files").or_default() += 1;
                    if verbose && !say.is_empty() {
                        print!("{say}");
                    }
                }
            });
        }
    });
    if mode == "features" || mode == "json" {
        println!("{}", serde_json::to_string(&*out.lock().unwrap()).unwrap());
    } else if mode != "lines" {
        for (name, sum) in ["seen while developing", "held out"].iter().zip(&*sums.lock().unwrap()) {
            println!("{name}: {sum:?}");
        }
    }
}

fn cut(pdf: &[u8], truth: &QuestionFile, data: &Bundle, n: &mut Counts, say: &mut String) {
    let id = &truth.exam_id;
    let mut add = |k, v| *n.entry(k).or_default() += v;
    add("questions", truth.questions.len());
    let start = Instant::now();
    let result = bagr_cut::cut(pdf, id, &data.taxonomy);
    add("ms in cut", start.elapsed().as_millis() as usize);
    if start.elapsed().as_millis() > 2000 {
        *say += &format!("{id}: took {:?}\n", start.elapsed());
    }
    let mine = match result {
        Ok(c) => c,
        Err(e) => {
            add("exams refused", 1);
            *say += &format!("{id}: {e}\n");
            return;
        }
    };
    let label = (mine.code.clone().unwrap_or_default(), mine.year.unwrap_or(0), mine.month.unwrap_or(0));
    if id != &format!("{}-{}-{}", label.0, label.1, label.2) {
        add("exams with another name", 1);
        *say += &format!("{id}: calls itself {label:?}\n");
    }
    let lost = bagr_cut::check::lost(pdf, truth, &mine.questions).unwrap();
    let extra = bagr_cut::check::lost(pdf, &mine.questions, truth).unwrap();
    for t in &truth.questions {
        let q = t.number;
        let gone = lost.iter().find(|l| l.0 == q).map(|l| l.1.as_str()).unwrap_or("");
        let more = extra.iter().find(|l| l.0 == q).map(|l| l.1.as_str()).unwrap_or("");
        let Some(m) = mine.questions.questions.iter().find(|m| m.number == q) else {
            add("not found", 1);
            *say += &format!("{id} q{q}: not found\n");
            continue;
        };
        let d = distance(&m.segments, &t.segments);
        let good = d.is_some_and(|d| d <= 3.0) && gone.is_empty();
        add("right", good as usize);
        add("with lost letters", !gone.is_empty() as usize);
        add("flagged", !m.review.is_empty() as usize);
        add("wrong and not flagged", (!good && m.review.is_empty()) as usize);
        if !good || !more.is_empty() {
            let place = |s: &[Segment]| s.iter().map(|s| format!("p{} {:?}", s.page, s.rect)).collect::<Vec<_>>();
            *say += &format!(
                "{id} q{q}: {d:?} lost {gone:?} extra {more:?} {:?}\n  mine {:?}\n  true {:?}\n",
                m.review,
                place(&m.segments),
                place(&t.segments)
            );
        } else if !m.review.is_empty() {
            *say += &format!("{id} q{q}: right, but {:?}; truth says {:?}\n", m.review, t.review);
        }
        add("chapter right", (m.chapter == t.chapter) as usize);
        add("title right", (m.chapter_title == t.chapter_title) as usize);
        add("points right", (m.points == t.points) as usize);
        if (m.chapter, &m.chapter_title, &m.points) != (t.chapter, &t.chapter_title, &t.points) {
            *say += &format!(
                "{id} q{q}: {:?} {:?} {:?}\n   not {:?} {:?} {:?}\n",
                m.chapter, m.chapter_title, m.points, t.chapter, t.chapter_title, t.points
            );
        }
    }
    if mine.questions.questions.len() > truth.questions.len() {
        add("exams with too many questions", 1);
        *say += &format!("{id}: too many questions\n");
    }
    // The Python tool reads "100." as ".1 00".
    let same = mine.questions.instructions == truth.instructions.replace(".1 00", " 100.");
    add("instructions right", same as usize);
    if !same {
        *say += &format!("{id}: {:?}\n   not {:?}\n", mine.questions.instructions, truth.instructions);
    }
}

fn answers(pdf: &[u8], truth: &QuestionFile, data: &Bundle, n: &mut Counts, say: &mut String) {
    let id = &truth.exam_id;
    let Some(t) = data.solutions.solutions.iter().find(|s| s.exam_id == *id) else { return };
    let mut add = |k, v| *n.entry(k).or_default() += v;
    let kind = if t.kind == SolutionKind::Full { "full solutions" } else { "final answers" };
    add(kind, 1);
    let mine = match bagr_cut::answers(pdf, truth) {
        Ok(a) => a,
        Err(e) => {
            add("files refused", 1);
            *say += &format!("{id}: {e}\n");
            return;
        }
    };
    add("answers", t.parts.len());
    if mine.show_pages != t.show_pages {
        *say += &format!("{id}: pages {:?} not {:?}\n", mine.show_pages, t.show_pages);
        add("other pages shown", 1);
    }
    for (q, parts) in &t.parts {
        match mine.parts.get(q).map(|m| (m, distance(m, parts))) {
            None => {
                add("left out", 1);
                *say += &format!("{id} q{q}: left out\n");
            }
            Some((_, Some(d))) if d <= 3.0 => add("right", 1),
            Some((m, d)) => {
                add("different", 1);
                *say += &format!("{id} q{q}: {d:?}\n  mine {m:?}\n  true {parts:?}\n");
            }
        }
    }
}

fn tags(pdf: &[u8], truth: &QuestionFile, data: &Bundle, n: &mut Counts, say: &mut String) {
    let id = &truth.exam_id;
    let Some(t) = data.tags.iter().find(|t| t.exam_id == *id) else { return };
    let Ok(mine) = bagr_cut::cut(pdf, id, &data.taxonomy) else { return };
    let mut add = |k, v| *n.entry(k).or_default() += v;
    for t in &t.questions {
        let Some(m) = mine.tags.questions.iter().find(|m| m.id == t.id) else { continue };
        add("questions", 1);
        add("main topic right", (m.topics.first() == t.topics.first()) as usize);
        add("main topic among the topics", t.topics.contains(&m.topics[0]) as usize);
        let both = |a: &[String], b: &[String]| a.iter().filter(|x| b.contains(x)).count();
        add("topics given", m.topics.len());
        add("topics right", both(&m.topics, &t.topics));
        add("topics wanted", t.topics.len());
        add("contents given", m.contents.len());
        add("contents right", both(&m.contents, &t.contents));
        add("contents wanted", t.contents.len());
        *say += &format!(
            "{} {:?} {:?} {}\n   not {:?} {:?} {}\n",
            m.id, m.topics, m.contents, m.summary, t.topics, t.contents, t.summary
        );
    }
}
