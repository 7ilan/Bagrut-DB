//! The shipped metadata, joined up: exams, their questions, their tags. Never modified at run time.

use std::collections::HashMap;
use std::ops::Range;

pub use crate::data::{Bundle, Confidence, Exam, Moed, Season, Taxonomy, TextLayer};
use crate::data::{QuestionEntry, TagEntry};
use crate::geom::Segment;

static EMBEDDED: &str = include_str!(concat!(env!("OUT_DIR"), "/bundle.json"));

/// Position of an exam in [`Catalog::exams`]. Not stable between builds: save the string id instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ExamIx(pub u32);

/// Position of a question in [`Catalog::questions`]. Not stable between builds: save the string id instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct QuestionIx(pub u32);

#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    pub id: String,
    pub exam: ExamIx,
    pub number: u32,
    pub chapter: Option<u32>,
    pub chapter_title: Option<String>,
    pub points: Option<String>,
    pub segments: Vec<Segment>,
    pub review: Vec<String>,
    /// First question of its group of identical ones; itself when it has no twin.
    pub canonical: QuestionIx,
    /// Shipped tags. A twin without tags of its own gets those of the canonical question.
    pub tags: Option<Tags>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tags {
    pub topics: Vec<String>,
    pub contents: Vec<String>,
    pub summary: String,
    pub confidence: Confidence,
    pub note: String,
}

impl From<TagEntry> for Tags {
    fn from(t: TagEntry) -> Self {
        Tags { topics: t.topics, contents: t.contents, summary: t.summary, confidence: t.confidence, note: t.note }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Catalog {
    exams: Vec<Exam>,
    instructions: Vec<String>,
    ranges: Vec<Range<u32>>,
    questions: Vec<Question>,
    /// For a canonical question with twins: the whole group, canonical first.
    twins: HashMap<QuestionIx, Vec<QuestionIx>>,
    exam_ids: HashMap<String, ExamIx>,
    question_ids: HashMap<String, QuestionIx>,
    taxonomy: Taxonomy,
}

impl Catalog {
    /// The metadata built into the program.
    pub fn embedded() -> Catalog {
        // build.rs wrote this from the same types, so it always parses.
        Catalog::new(serde_json::from_str(EMBEDDED).expect("embedded metadata"))
    }

    /// Entries that refer to something unknown are left out; `validate` reports them.
    pub fn new(bundle: Bundle) -> Catalog {
        let mut exams = bundle.manifest.exams;
        // Newest first; papers of one sitting side by side.
        exams.sort_by(|a, b| (b.year, b.month).cmp(&(a.year, a.month)).then_with(|| a.code.cmp(&b.code)));
        exams.dedup_by(|a, b| a.id == b.id);
        let exam_ids: HashMap<_, _> = exams.iter().enumerate().map(|(i, e)| (e.id.clone(), ExamIx(i as u32))).collect();

        let mut files: HashMap<String, _> = bundle.questions.into_iter().map(|f| (f.exam_id.clone(), f)).collect();
        let mut tags: HashMap<String, Tags> =
            bundle.tags.into_iter().flat_map(|f| f.questions).map(|t| (t.id.clone(), t.into())).collect();

        let mut questions: Vec<Question> = Vec::new();
        let mut same_as: Vec<Option<String>> = Vec::new();
        let mut question_ids = HashMap::new();
        let mut ranges = Vec::with_capacity(exams.len());
        let mut instructions = Vec::with_capacity(exams.len());
        for (i, exam) in exams.iter().enumerate() {
            let start = questions.len() as u32;
            let file = files.remove(&exam.id);
            let (text, mut entries) = file.map(|f| (f.instructions, f.questions)).unwrap_or_default();
            entries.sort_by_key(|q| q.number);
            for q in entries {
                let ix = QuestionIx(questions.len() as u32);
                if question_ids.contains_key(&q.id) {
                    continue;
                }
                question_ids.insert(q.id.clone(), ix);
                let QuestionEntry { id, number, chapter, chapter_title, points, segments, review, same_as: same } = q;
                same_as.push(same);
                let tags = tags.remove(&id);
                questions.push(Question {
                    id,
                    exam: ExamIx(i as u32),
                    number,
                    chapter,
                    chapter_title,
                    points,
                    segments,
                    review,
                    canonical: ix,
                    tags,
                });
            }
            ranges.push(start..questions.len() as u32);
            instructions.push(text);
        }

        let mut twins: HashMap<QuestionIx, Vec<QuestionIx>> = HashMap::new();
        for (i, same) in same_as.iter().enumerate() {
            let ix = QuestionIx(i as u32);
            let Some(&canon) = same.as_ref().and_then(|s| question_ids.get(s)) else { continue };
            // A chain or a loop is a data error; treating such an entry as unique is harmless.
            if canon == ix || same_as[canon.0 as usize].is_some() {
                continue;
            }
            questions[i].canonical = canon;
            twins.entry(canon).or_insert_with(|| vec![canon]).push(ix);
            if questions[i].tags.is_none() {
                questions[i].tags = questions[canon.0 as usize].tags.clone();
            }
        }
        Catalog { exams, instructions, ranges, questions, twins, exam_ids, question_ids, taxonomy: bundle.taxonomy }
    }

    /// Newest first.
    pub fn exams(&self) -> &[Exam] {
        &self.exams
    }
    /// In exam order, then by number.
    pub fn questions(&self) -> &[Question] {
        &self.questions
    }
    pub fn taxonomy(&self) -> &Taxonomy {
        &self.taxonomy
    }
    pub fn exam(&self, ix: ExamIx) -> &Exam {
        &self.exams[ix.0 as usize]
    }
    pub fn question(&self, ix: QuestionIx) -> &Question {
        &self.questions[ix.0 as usize]
    }
    pub fn exam_by_id(&self, id: &str) -> Option<ExamIx> {
        self.exam_ids.get(id).copied()
    }
    pub fn question_by_id(&self, id: &str) -> Option<QuestionIx> {
        self.question_ids.get(id).copied()
    }
    pub fn questions_of(&self, exam: ExamIx) -> impl ExactSizeIterator<Item = QuestionIx> + use<> {
        self.ranges[exam.0 as usize].clone().map(QuestionIx)
    }
    /// The instruction text printed on the exam itself.
    pub fn exam_instructions(&self, exam: ExamIx) -> &str {
        &self.instructions[exam.0 as usize]
    }
    /// All questions identical to this one, itself included, canonical first. Empty when it has no twin.
    pub fn twins(&self, ix: QuestionIx) -> &[QuestionIx] {
        self.twins.get(&self.question(ix).canonical).map_or(&[], Vec::as_slice)
    }
    /// Hebrew label of a topic; the slug itself when unknown.
    pub fn topic_label<'a>(&'a self, id: &'a str) -> &'a str {
        self.taxonomy.topics.iter().find(|t| t.id == id).map_or(id, |t| &t.he)
    }
    /// Hebrew label of a content tag; the slug itself when unknown.
    pub fn content_label<'a>(&'a self, id: &'a str) -> &'a str {
        self.taxonomy.contents.iter().find(|t| t.id == id).map_or(id, |t| &t.he)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::*;

    #[test]
    fn joins_and_orders() {
        let c = Catalog::new(small_bundle());
        let ids: Vec<_> = c.exams().iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["35572-2023-8", "35582-2023-8", "35582-2023-6", "35007-2006-1", "35007-2005-1"]);
        let q = c.question_by_id("35007-2006-1-q1").unwrap();
        assert_eq!(c.question(q).tags.as_ref().unwrap().contents, ["locus", "ellipse"]);
        assert_eq!(c.questions_of(c.exam_by_id("35007-2006-1").unwrap()).count(), 2);
        assert_eq!(c.questions_of(c.exam_by_id("35007-2005-1").unwrap()).count(), 0);
        assert_eq!(c.topic_label("vectors"), "וקטורים");
        assert_eq!(c.content_label("nope"), "nope");
    }

    #[test]
    fn twins_share_tags() {
        let c = Catalog::new(small_bundle());
        let canon = c.question_by_id("35572-2023-8-q1").unwrap();
        let twin = c.question_by_id("35582-2023-8-q1").unwrap();
        assert_eq!(c.question(twin).canonical, canon);
        assert_eq!(c.twins(twin), [canon, twin]);
        assert_eq!(c.question(twin).tags, c.question(canon).tags);
        assert!(c.twins(c.question_by_id("35007-2006-1-q1").unwrap()).is_empty());
    }

    #[test]
    fn missing_and_malformed_files() {
        let dir = TempDir::new();
        assert_eq!(crate::data::load_dir(dir.path()).unwrap(), Bundle::default());
        std::fs::create_dir_all(dir.path().join("questions")).unwrap();
        std::fs::write(dir.path().join("questions/bad-one.json"), "{ \"schema\": 1, ").unwrap();
        std::fs::write(dir.path().join("taxonomy.json"), "{\"schema\":2,\"topics\":[],\"contents\":[]}").unwrap();
        let e = crate::data::load_dir(dir.path()).unwrap_err().to_string();
        assert!(e.contains("bad-one.json") && e.contains("line 1"), "{e}");
        assert!(e.contains("taxonomy.json: unsupported schema 2"), "{e}");
    }

    #[test]
    fn startup_is_fast() {
        let json = serde_json::to_string(&big_bundle(100, 6)).unwrap();
        let best = best_of(15, || {
            crate::library::Library::new(Catalog::new(serde_json::from_str(&json).unwrap()), Default::default())
        });
        eprintln!("startup, 100 exams / 600 questions: {best:?}");
        // Unoptimised builds get slack; the target is for the release build.
        assert!(best.as_millis() < if cfg!(debug_assertions) { 150 } else { 20 }, "{best:?}");
        Catalog::embedded();
    }
}
