//! Exams that the user added from PDFs of their own: `%LOCALAPPDATA%\Bagrut DB\own\{id}.pdf` and `{id}.json`.
//!
//! Nobody can fetch these again. So a file that cannot be used is left where it is, and deleting an exam only puts it
//! aside until the next start of the program ([`OwnExams::sweep`]), so that it can be undone.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::data::*;
use crate::geom::Segment;

const PREFIX: &str = "own-";
/// Of a question without a box that is wider.
const LEAST_COLUMN: f32 = 60.0;

/// Whether an exam or question with this id came from the user.
pub fn is_own(id: &str) -> bool {
    id.starts_with(PREFIX)
}

fn is_exam_id(id: &str) -> bool {
    id.strip_prefix(PREFIX).is_some_and(|n| !n.is_empty() && n.len() < 24 && n.bytes().all(|b| b.is_ascii_digit()))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OwnExam {
    pub schema: u32,
    /// `own-1767040000123`
    pub id: String,
    /// What the user calls it.
    pub name: String,
    /// 3 to 5, 0 = not said.
    pub units: u8,
    /// Of the paper, if it says so: `35572`.
    #[serde(default)]
    pub code: String,
    /// Printed on it, else that in which it was added.
    pub year: u16,
    /// Seconds since 1970.
    pub added: i64,
    pub bytes: u64,
    pub sha256: String,
    pub pages: u32,
    /// In the order of the test. Ids stay with their questions for good, because tests refer to them; the numbers are the
    /// places in this list.
    pub questions: Vec<OwnQuestion>,
    /// Number for the next id of a question.
    pub next: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OwnQuestion {
    pub id: String,
    pub segments: Vec<Segment>,
    /// Guessed from the words. `None` = there are none to go by.
    #[serde(default)]
    pub tags: Option<TagEntry>,
}

impl OwnExam {
    /// An id that no other exam has. `millis` since 1970.
    pub fn new_id(millis: u128) -> String {
        format!("{PREFIX}{millis}")
    }

    pub fn exam(&self) -> Exam {
        Exam {
            id: self.id.clone(),
            code: self.code.clone(),
            units: self.units,
            paper: 0,
            year: self.year,
            month: 0,
            season: Season::Summer,
            moed: Moed::A,
            url: String::new(),
            bytes: self.bytes,
            sha256: self.sha256.clone(),
            pages: self.pages,
            text_layer: TextLayer::None,
            problem: None,
            own: Some(self.name.clone()),
        }
    }

    /// One column for all, so that every question is drawn at the same scale.
    fn column(&self) -> [f32; 2] {
        let all = || self.questions.iter().flat_map(|q| &q.segments);
        let left = all().map(|s| s.rect[0]).fold(f32::MAX, f32::min);
        let right = all().map(|s| s.rect[2]).fold(f32::MIN, f32::max);
        [left.min(right - LEAST_COLUMN), right]
    }

    pub fn question_file(&self) -> QuestionFile {
        let column = self.column();
        let entry = |(i, q): (usize, &OwnQuestion)| QuestionEntry {
            id: q.id.clone(),
            number: i as u32 + 1,
            chapter: None,
            chapter_title: None,
            points: None,
            segments: at_right(&q.segments, column),
            review: Vec::new(),
            same_as: None,
            small: None,
        };
        QuestionFile {
            schema: 1,
            exam_id: self.id.clone(),
            instructions: String::new(),
            questions: self.questions.iter().enumerate().map(entry).collect(),
        }
    }

    fn tag_file(&self) -> TagFile {
        let tags = self.questions.iter().filter_map(|q| Some(TagEntry { id: q.id.clone(), ..q.tags.clone()? }));
        TagFile { schema: 1, exam_id: self.id.clone(), questions: tags.collect() }
    }

    /// Nothing in the file can surprise the rest of the program.
    fn is_sound(&self) -> bool {
        let area = |r: &[f32; 4]| r.iter().all(|v| v.is_finite()) && r[0] < r[2] && r[1] < r[3];
        let ids: std::collections::HashSet<_> = self.questions.iter().map(|q| &q.id).collect();
        self.schema == 1
            && is_exam_id(&self.id)
            && (self.units == 0 || (3..=5).contains(&self.units))
            && !self.questions.is_empty()
            && ids.len() == self.questions.len()
            && self.questions.iter().all(|q| {
                q.id.strip_prefix(&self.id).is_some_and(|r| r.starts_with("-q"))
                    && !q.segments.is_empty()
                    && q.segments.iter().all(|s| s.page < self.pages && area(&s.rect) && s.masks.iter().all(area))
            })
    }
}

/// A question that does not reach as far to the right as the others brings its column along, or it would stand away from its
/// number.
fn at_right(segments: &[Segment], [left, right]: [f32; 2]) -> Vec<Segment> {
    let edge = segments.iter().map(|s| s.rect[2]).fold(f32::MIN, f32::max);
    let column = [left - right + edge, edge];
    segments.iter().map(|s| Segment { column, ..s.clone() }).collect()
}

#[derive(Debug, Clone)]
pub struct OwnExams {
    dir: PathBuf,
}

impl OwnExams {
    /// `root` is [`crate::pdfs::PdfFolders::download_root`]. Nothing is created until something is saved.
    pub fn at(root: &Path) -> OwnExams {
        OwnExams { dir: root.join("own") }
    }

    pub fn pdf(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.pdf"))
    }
    fn file(&self, id: &str, ending: &str) -> PathBuf {
        self.dir.join(format!("{id}.{ending}"))
    }

    /// Newest first.
    pub fn load(&self, taxonomy: &Taxonomy) -> Vec<OwnExam> {
        let Ok(files) = fs::read_dir(&self.dir) else { return Vec::new() };
        let ids = files.flatten().filter_map(|f| Some(f.file_name().to_str()?.strip_suffix(".json")?.to_owned()));
        let mut out: Vec<OwnExam> = ids
            .filter_map(|id| {
                let mut e: OwnExam = serde_json::from_slice(&fs::read(self.file(&id, "json")).ok()?).ok()?;
                for t in e.questions.iter_mut().filter_map(|q| q.tags.as_mut()) {
                    t.topics.retain(|t| taxonomy.topics.iter().any(|k| k.id == *t));
                    t.contents.retain(|t| taxonomy.contents.iter().any(|k| k.id == *t));
                }
                for q in &mut e.questions {
                    q.tags = q.tags.take().filter(|t| !t.topics.is_empty());
                }
                (e.id == id && e.is_sound()).then_some(e)
            })
            .collect();
        out.sort_by(|a, b| (b.added, &b.id).cmp(&(a.added, &a.id)));
        out
    }

    /// `pdf` for a new one. It is written first: an exam is there only once its description is.
    pub fn save(&self, exam: &OwnExam, pdf: Option<&[u8]>) -> io::Result<()> {
        if !exam.is_sound() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "an exam that could not be read again"));
        }
        fs::create_dir_all(&self.dir)?;
        if let Some(pdf) = pdf {
            self.write(&self.pdf(&exam.id), pdf)?;
        }
        self.write(&self.file(&exam.id, "json"), &serde_json::to_vec(exam)?)
    }

    fn write(&self, to: &Path, bytes: &[u8]) -> io::Result<()> {
        let tmp = to.with_extension(format!("tmp-{}", std::process::id()));
        let written = fs::write(&tmp, bytes).and_then(|()| crate::state::replace(&tmp, to));
        written.inspect_err(|_| drop(fs::remove_file(&tmp)))
    }

    /// Can be undone with [`Self::restore`] until the program starts again.
    pub fn remove(&self, id: &str) -> io::Result<()> {
        fs::rename(self.file(id, "json"), self.file(id, "removed"))
    }
    pub fn restore(&self, id: &str) -> io::Result<()> {
        fs::rename(self.file(id, "removed"), self.file(id, "json"))
    }

    /// At the start of the program: deletes what was removed before.
    pub fn sweep(&self) {
        let Ok(files) = fs::read_dir(&self.dir) else { return };
        for f in files.flatten() {
            let name = f.file_name();
            let Some(id) = name.to_str().and_then(|n| n.strip_suffix(".removed")).filter(|i| is_exam_id(i)) else {
                continue;
            };
            if !self.file(id, "json").exists() {
                let _ = fs::remove_file(self.pdf(id));
                let _ = fs::remove_file(f.path());
            }
        }
    }
}

/// Adds them after the exams of the Ministry.
pub fn merge(bundle: &mut Bundle, own: &[OwnExam]) {
    for e in own {
        bundle.manifest.exams.push(e.exam());
        bundle.questions.push(e.question_file());
        bundle.tags.push(e.tag_file());
    }
}

/// Where white paper ends inside `rect`, with a little left around. `None` = there is nothing in it.
/// `ink(x, y)` says whether a dot of the page is not white, at `scale` dots per point.
pub fn trim(rect: [f32; 4], scale: f32, ink: impl Fn(u32, u32) -> bool) -> Option<[f32; 4]> {
    const AROUND: f32 = 3.0;
    let [x0, y0, x1, y1] = rect.map(|v| (v * scale).max(0.0) as u32);
    let (mut a, mut b, mut c, mut d) = (u32::MAX, u32::MAX, 0, 0);
    for y in y0..y1 {
        for x in (x0..x1).filter(|&x| ink(x, y)) {
            (a, b, c, d) = (a.min(x), b.min(y), c.max(x + 1), d.max(y + 1));
        }
    }
    (a < c).then(|| {
        [
            (a as f32 / scale - AROUND).max(rect[0]),
            (b as f32 / scale - AROUND).max(rect[1]),
            (c as f32 / scale + AROUND).min(rect[2]),
            (d as f32 / scale + AROUND).min(rect[3]),
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;
    use crate::labels::{exam_label, source_label};
    use crate::table::Table;
    use crate::testutil::*;

    fn own() -> OwnExam {
        let question = |n: u32, x: f32| OwnQuestion {
            id: format!("own-17-q{n}"),
            segments: vec![Segment { page: 0, rect: [x, 100.0, 500.0, 200.0], ..Default::default() }],
            tags: None,
        };
        OwnExam {
            schema: 1,
            id: "own-17".into(),
            name: "מבחן חזרה".into(),
            units: 5,
            code: String::new(),
            year: 2026,
            added: 17,
            bytes: 3,
            sha256: String::new(),
            pages: 1,
            questions: vec![question(4, 300.0), question(1, 50.0)],
            next: 5,
        }
    }

    #[test]
    fn saved_removed_and_restored() {
        let t = TempDir::new();
        let (own, o, tax) = (own(), OwnExams::at(t.path()), small_bundle().taxonomy);
        assert_eq!(o.load(&tax), []);
        o.save(&own, Some(b"pdf")).unwrap();
        assert_eq!(o.load(&tax), [own.clone()]);
        assert_eq!(fs::read(o.pdf("own-17")).unwrap(), b"pdf");
        o.remove("own-17").unwrap();
        assert_eq!(o.load(&tax), []);
        o.restore("own-17").unwrap();
        o.sweep();
        assert_eq!(o.load(&tax).len(), 1);
        o.remove("own-17").unwrap();
        o.sweep();
        assert!(o.restore("own-17").is_err() && !o.pdf("own-17").exists());

        // What cannot be read stays: it is the only copy.
        let odd = t.path().join("own/own-18.json");
        fs::write(&odd, "{").unwrap();
        assert_eq!(o.load(&tax), []);
        assert!(odd.exists());
        assert!(o.save(&OwnExam { questions: Vec::new(), ..own.clone() }, None).is_err());
        assert!(o.save(&OwnExam { id: "../x".into(), ..own }, None).is_err());
    }

    #[test]
    fn beside_the_ministrys_exams() {
        let mut b = small_bundle();
        let before = Table::new(&Catalog::new(b.clone()));
        merge(&mut b, &[own()]);
        let c = Catalog::new(b);
        let ix = c.exam_by_id("own-17").unwrap();
        // Last, because the first exam is the newest of the Ministry; and it has no place in their table.
        assert_eq!(ix.0 as usize, c.exams().len() - 1);
        let table = Table::new(&c);
        assert_eq!((&table.columns, &table.rows), (&before.columns, &before.rows));
        let q: Vec<_> = c.questions_of(ix).map(|q| c.question(q)).collect();
        assert_eq!((q[0].id.as_str(), q[0].number, q[1].id.as_str(), q[1].number), ("own-17-q4", 1, "own-17-q1", 2));
        assert_eq!((q[0].segments[0].column, q[1].segments[0].column), ([50.0, 500.0], [50.0, 500.0]));
        assert_eq!(exam_label(c.exam(ix)), "מבחן חזרה");
        assert_eq!(source_label(c.exam(ix), 2, None), "מבחן חזרה, שאלה 2");
        assert!(is_own("own-17-q4") && !is_own("35572-2026-1"));
    }

    #[test]
    fn white_edges_go() {
        let ink = |x: u32, y: u32| (40..60).contains(&x) && y == 50;
        assert_eq!(trim([0.0, 0.0, 100.0, 100.0], 2.0, ink), Some([17.0, 22.0, 33.0, 28.5]));
        assert_eq!(trim([0.0, 0.0, 10.0, 10.0], 2.0, ink), None);
        assert_eq!(trim([20.0, 24.0, 30.0, 26.0], 2.0, ink), Some([20.0, 24.0, 30.0, 26.0]));
    }
}
