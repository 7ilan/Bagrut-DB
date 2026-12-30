//! Fixtures shared by the unit tests.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use crate::data::*;
use crate::geom::Segment;

pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new() -> TempDir {
        static N: AtomicU32 = AtomicU32::new(0);
        let name = format!("bagr-core-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed));
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn best_of<T>(n: u32, mut f: impl FnMut() -> T) -> Duration {
    let time = |f: &mut dyn FnMut() -> T| {
        let t = Instant::now();
        std::hint::black_box(f());
        t.elapsed()
    };
    (0..n).map(|_| time(&mut f)).min().unwrap()
}

pub fn exam(code: &str, year: u16, month: u8) -> Exam {
    Exam {
        id: format!("{code}-{year}-{month}"),
        code: code.into(),
        units: 5,
        paper: 2,
        year,
        month,
        season: Season::of_month(month).unwrap().0,
        moed: Season::of_month(month).unwrap().1,
        url: format!("https://example.test/{year}/{month}/HEB/{code}.PDF"),
        bytes: 3,
        sha256: "0".repeat(64),
        pages: 8,
        text_layer: TextLayer::Full,
        problem: None,
        own: None,
    }
}

pub fn question(exam_id: &str, number: u32) -> QuestionEntry {
    QuestionEntry {
        id: format!("{exam_id}-q{number}"),
        number,
        chapter: Some(if number <= 3 { 1 } else { 2 }),
        chapter_title: None,
        points: Some("33⅓".into()),
        segments: vec![Segment {
            page: 1,
            column: [70.0, 520.0],
            rect: [60.0, 100.0, 530.0, 400.0],
            masks: vec![[508.0, 101.0, 520.0, 114.0]],
            letter: None,
        }],
        review: vec![],
        same_as: None,
        small: None,
    }
}

pub fn tags(id: &str, topics: &[&str], contents: &[&str], summary: &str) -> TagEntry {
    TagEntry {
        id: id.into(),
        topics: topics.iter().map(|s| s.to_string()).collect(),
        contents: contents.iter().map(|s| s.to_string()).collect(),
        summary: summary.into(),
        confidence: Confidence::High,
        note: String::new(),
        difficulty: 1 + (id.bytes().map(u32::from).sum::<u32>() % 5) as u8,
    }
}

fn taxonomy() -> Taxonomy {
    let l = |id: &str, he: &str| Label { id: id.into(), he: he.into() };
    let c = |id: &str, he: &str| ContentLabel { id: id.into(), he: he.into(), group: "g".into() };
    Taxonomy {
        schema: 1,
        topics: vec![
            l("analytic-geometry", "גאומטרייה אנליטית"),
            l("vectors", "וקטורים"),
            l("exponential-functions", "פונקציה מעריכית"),
        ],
        groups: vec![l("g", "קבוצה")],
        contents: vec![c("circle", "מעגל"), c("ellipse", "אליפסה"), c("locus", "מקום גאומטרי"), c("volume", "נפח")],
    }
}

fn file(exam_id: &str, questions: Vec<QuestionEntry>) -> QuestionFile {
    QuestionFile { schema: 1, exam_id: exam_id.into(), instructions: String::new(), questions }
}

/// Five exams: one without question data, one untagged question, one doubtful one, and a pair of twins.
pub fn small_bundle() -> Bundle {
    let mut doubtful = question("35007-2006-1", 2);
    doubtful.review = vec!["footer".into()];
    let mut twin = question("35582-2023-8", 1);
    twin.same_as = Some("35572-2023-8-q1".into());
    let tag = |exam: &str, t: Vec<TagEntry>| TagFile { schema: 1, exam_id: exam.into(), questions: t };
    let part =
        |page| vec![Segment { page, column: [50.0, 530.0], rect: [300.0, 100.0, 520.0, 300.0], ..Default::default() }];
    let solution = SolutionEntry {
        exam_id: "35582-2023-8".into(),
        url: "https://example.test/pitron.pdf".into(),
        bytes: 3,
        sha256: "0".repeat(64),
        pages: 6,
        kind: SolutionKind::Full,
        questions: [(1, 1), (4, 3), (5, 5)].into(),
        show_pages: [0, 3],
        show_bottom: Some(400.0),
        parts: [(1, part(1)), (4, part(3)), (5, part(5))].into(),
        small: Default::default(),
    };
    Bundle {
        solutions: SolutionFile { schema: 1, solutions: vec![solution], missing: vec![] },
        manifest: Manifest {
            schema: 1,
            exams: vec![
                exam("35007", 2005, 1),
                exam("35007", 2006, 1),
                exam("35582", 2023, 6),
                exam("35582", 2023, 8),
                exam("35572", 2023, 8),
            ],
            missing: vec![],
        },
        taxonomy: taxonomy(),
        questions: vec![
            file("35007-2006-1", vec![doubtful, question("35007-2006-1", 1)]),
            file("35582-2023-6", vec![question("35582-2023-6", 1)]),
            file("35582-2023-8", vec![twin, question("35582-2023-8", 4)]),
            file("35572-2023-8", vec![question("35572-2023-8", 1)]),
        ],
        tags: vec![
            tag(
                "35007-2006-1",
                vec![
                    tags("35007-2006-1-q1", &["analytic-geometry"], &["locus", "ellipse"], "אמצעי קטעים"),
                    tags("35007-2006-1-q2", &["vectors"], &["volume"], "פירמידה"),
                ],
            ),
            tag("35582-2023-8", vec![tags("35582-2023-8-q4", &["exponential-functions"], &[], "חקירה")]),
            tag("35572-2023-8", vec![tags("35572-2023-8-q1", &["analytic-geometry"], &["ellipse"], "משיק")]),
        ],
    }
}

/// A made-up archive with twins, doubtful tags and untagged questions sprinkled in.
pub fn big_bundle(exams: usize, per_exam: u32) -> Bundle {
    let mut b = Bundle { taxonomy: taxonomy(), ..Default::default() };
    let contents = ["circle", "ellipse", "locus", "volume"];
    let topics = ["analytic-geometry", "vectors", "exponential-functions"];
    b.manifest.schema = 1;
    let mut n = 0usize;
    for i in 0..exams {
        let (code, year) = (["35007", "35582"][i % 2].to_owned(), 2004 + (i / 6) as u16);
        let e = exam(&code, year, [1, 6, 8][i / 2 % 3]);
        let mut questions = Vec::new();
        let mut tagged = Vec::new();
        for k in 1..=per_exam {
            n += 1;
            let mut q = question(&e.id, k);
            if i % 2 == 1 && k == 1 {
                q.same_as = Some(format!("35007-{}-{}-q1", e.year, e.month));
            }
            if n.is_multiple_of(11) {
                q.review.push("why".into());
            }
            if !n.is_multiple_of(13) {
                let c: Vec<_> = contents.iter().enumerate().filter(|(j, _)| n >> j & 1 == 1).map(|x| *x.1).collect();
                let summary = "מקום גאומטרי של אמצעי קטעים שקצותיהם על מעגל נתון, ומציאת שטח המשולש הגדול ביותר";
                tagged.push(tags(&q.id, &[topics[n % 3]], &c, summary));
            }
            questions.push(q);
        }
        b.questions.push(file(&e.id, questions));
        b.tags.push(TagFile { schema: 1, exam_id: e.id.clone(), questions: tagged });
        b.manifest.exams.push(e);
    }
    b
}
