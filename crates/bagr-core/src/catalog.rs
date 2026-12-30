//! The shipped metadata, joined up: exams, their questions, their tags. Never modified at run time.

use std::collections::{BTreeMap, HashMap};
use std::ops::{Range, RangeInclusive};

pub use crate::data::Small;
pub use crate::data::{Bundle, Confidence, Exam, Moed, Season, SolutionKind, Taxonomy, TextLayer};
use crate::data::{QuestionEntry, QuestionFile, SolutionEntry, TagEntry};
use crate::geom::Segment;

static EMBEDDED: &str = include_str!(concat!(env!("OUT_DIR"), "/bundle.json"));

/// The metadata built into the program, before it is joined up; [`crate::supplement::merge`] adds newer exams to it.
pub fn embedded_bundle() -> Bundle {
    // build.rs wrote this from the same types, so it always parses.
    serde_json::from_str(EMBEDDED).expect("embedded metadata")
}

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
    /// Set for a small question: one of those that make up question `number`.
    pub small: Option<Small>,
}

impl Question {
    /// A page of an exam that could not be divided into questions, see [`crate::supplement`]. `number` is the page's.
    pub fn is_page(&self) -> bool {
        crate::supplement::is_page(&self.id)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tags {
    pub topics: Vec<String>,
    pub contents: Vec<String>,
    pub summary: String,
    pub confidence: Confidence,
    pub note: String,
    pub difficulty: u8,
}

impl From<TagEntry> for Tags {
    fn from(t: TagEntry) -> Self {
        Tags {
            topics: t.topics,
            contents: t.contents,
            summary: t.summary,
            confidence: t.confidence,
            note: t.note,
            difficulty: t.difficulty,
        }
    }
}

/// The official solution of an exam. Only the pages that may be shown can be reached through it.
#[derive(Debug, Clone, PartialEq)]
pub struct Solution {
    entry: SolutionEntry,
}

impl Solution {
    fn new(mut entry: SolutionEntry) -> Option<Solution> {
        let [first, last] = entry.show_pages;
        let last = last.min(entry.pages.checked_sub(1)?);
        entry.show_pages[1] = last;
        entry.questions.retain(|_, page| (first..=last).contains(page));
        let shown = |p: &Vec<Segment>| !p.is_empty() && p.iter().all(|s| (first..=last).contains(&s.page));
        entry.parts.retain(|_, p| shown(p));
        entry.small.retain(|_, all| all.iter().all(shown));
        (first <= last).then_some(Solution { entry })
    }
    pub fn exam_id(&self) -> &str {
        &self.entry.exam_id
    }
    pub fn kind(&self) -> SolutionKind {
        self.entry.kind
    }
    /// The pages to show, counted from 0 in the PDF. The PDF may have others, which must stay hidden.
    pub fn show_pages(&self) -> RangeInclusive<u32> {
        self.entry.show_pages[0]..=self.entry.show_pages[1]
    }
    /// Where to cut the last shown page, in points from its top. `None` = show all of it.
    pub fn show_bottom(&self) -> Option<f32> {
        self.entry.show_bottom
    }
    /// Page on which each question's solution starts, by question number.
    pub fn start_pages(&self) -> &BTreeMap<u32, u32> {
        &self.entry.questions
    }
    /// The regions that answer one question, or one small question, and nothing else.
    pub fn answer(&self, number: u32, small: Option<Small>) -> Option<&[Segment]> {
        let parts = match small {
            None => self.entry.parts.get(&number),
            Some(s) => self.entry.small.get(&number)?.get(s.n.checked_sub(1)? as usize),
        };
        parts.map(Vec::as_slice)
    }
    /// [`Self::answer`] without the number or letter printed beside it, for a test in which the question has another.
    pub fn answer_without_number(&self, number: u32, small: Option<Small>) -> Option<Vec<Segment>> {
        /// The number stands alone in a strip at the right edge, 6 to 12 points wide; the answer starts at 16.
        const STRIP: f32 = 13.5;
        let mut parts = self.answer(number, small)?.to_vec();
        // Full solutions are cut without the question, and so without its number.
        if self.kind() == SolutionKind::FinalAnswers {
            for p in &mut parts {
                p.rect[2] -= STRIP;
                if let Some([x0, y0, x1, y1]) = p.letter.take() {
                    p.masks.push([x0 - 1.0, y0 - 1.0, x1 + 1.0, y1 + 1.0]);
                }
            }
        }
        Some(parts)
    }
    pub(crate) fn entry(&self) -> &SolutionEntry {
        &self.entry
    }
}

/// Where to find the solution of one question.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuestionSolution<'a> {
    /// The exam whose solution this is.
    pub exam: ExamIx,
    /// The question's number in that exam.
    pub number: u32,
    /// Its place in that question, for a small one.
    pub small: Option<Small>,
    /// The solution comes from an identical question in another paper; `exam` and `number` are that question's.
    pub from_twin: bool,
    pub start_page: u32,
    pub solution: &'a Solution,
}

/// Of how many questions of an exam there is an official solution, in its own file or in that of an identical question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Solved {
    No,
    Partly,
    Fully,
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
    /// By exam.
    solutions: Vec<Option<Solution>>,
    solved: Vec<Solved>,
}

impl Catalog {
    /// The metadata built into the program.
    pub fn embedded() -> Catalog {
        Catalog::new(embedded_bundle())
    }

    /// Entries that refer to something unknown are left out; `validate` reports them.
    pub fn new(bundle: Bundle) -> Catalog {
        let mut exams = bundle.manifest.exams;
        // Newest first; papers of one sitting side by side. Those of the user at the end, as they came.
        exams.sort_by(|a, b| match (&a.own, &b.own) {
            (None, None) => (b.year, b.month).cmp(&(a.year, a.month)).then_with(|| a.code.cmp(&b.code)),
            _ => a.own.is_some().cmp(&b.own.is_some()),
        });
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
            entries.sort_by_key(|q| (q.number, q.small.map(|s| s.n)));
            for q in entries {
                let ix = QuestionIx(questions.len() as u32);
                if question_ids.contains_key(&q.id) {
                    continue;
                }
                question_ids.insert(q.id.clone(), ix);
                let QuestionEntry {
                    id,
                    number,
                    chapter,
                    chapter_title,
                    points,
                    segments,
                    review,
                    same_as: same,
                    small,
                } = q;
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
                    small,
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
        let mut solutions = vec![None; exams.len()];
        for entry in bundle.solutions.solutions {
            if let Some(ix) = exam_ids.get(&entry.exam_id) {
                solutions[ix.0 as usize] = Solution::new(entry);
            }
        }
        let mut catalog = Catalog {
            solved: Vec::new(),
            solutions,
            exams,
            instructions,
            ranges,
            questions,
            twins,
            exam_ids,
            question_ids,
            taxonomy: bundle.taxonomy,
        };
        catalog.solved = (0..catalog.exams.len()).map(|e| catalog.count_solved(ExamIx(e as u32))).collect();
        catalog
    }

    fn count_solved(&self, exam: ExamIx) -> Solved {
        let all = self.questions_of(exam).filter(|&q| !self.question(q).is_page());
        let (mut yes, mut no) = (false, false);
        for q in all {
            match self.question_solution(q) {
                Some(_) => yes = true,
                None => no = true,
            }
        }
        match (yes, no) {
            (true, true) => Solved::Partly,
            (true, false) => Solved::Fully,
            // Not divided into questions: whatever there is is for all of it.
            (false, false) if self.exam_solution(exam).is_some() => Solved::Fully,
            _ => Solved::No,
        }
    }
    pub fn solved(&self, exam: ExamIx) -> Solved {
        self.solved[exam.0 as usize]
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
    /// The small questions that took the place of this one, if it is a question that consists of them.
    pub fn small_questions(&self, id: &str) -> impl Iterator<Item = QuestionIx> {
        (1..).map_while(move |n| self.question_by_id(&format!("{id}-{n}")))
    }
    /// How many questions an exam has, with small ones counted as the one question that they make.
    pub fn question_count(&self, exam: ExamIx) -> usize {
        self.questions_of(exam).filter(|&q| self.question(q).small.is_none_or(|s| s.n == 1)).count()
    }
    pub fn questions_of(&self, exam: ExamIx) -> impl ExactSizeIterator<Item = QuestionIx> + use<> {
        self.ranges[exam.0 as usize].clone().map(QuestionIx)
    }
    /// The questions of an exam as they came from its file.
    pub fn question_file(&self, exam: ExamIx) -> QuestionFile {
        let entry = |ix| {
            let q = self.question(ix);
            QuestionEntry {
                id: q.id.clone(),
                number: q.number,
                chapter: q.chapter,
                chapter_title: q.chapter_title.clone(),
                points: q.points.clone(),
                segments: q.segments.clone(),
                review: q.review.clone(),
                same_as: (q.canonical != ix).then(|| self.question(q.canonical).id.clone()),
                small: q.small,
            }
        };
        QuestionFile {
            schema: 1,
            exam_id: self.exam(exam).id.clone(),
            instructions: self.exam_instructions(exam).to_owned(),
            questions: self.questions_of(exam).map(entry).collect(),
        }
    }
    /// The exam's own official solution.
    pub fn exam_solution(&self, exam: ExamIx) -> Option<&Solution> {
        self.solutions[exam.0 as usize].as_ref()
    }
    /// The question's solution in its own exam's file, else in that of an identical question.
    pub fn question_solution(&self, ix: QuestionIx) -> Option<QuestionSolution<'_>> {
        std::iter::once(&ix).chain(self.twins(ix)).find_map(|&t| {
            let Question { exam, number, small, .. } = *self.question(t);
            let solution = self.exam_solution(exam)?;
            let start_page = *solution.start_pages().get(&number)?;
            Some(QuestionSolution { exam, number, small, from_twin: t != ix, start_page, solution })
        })
    }
    /// False for a PDF that turned out to be something else and has no questions; it is kept out of the lists.
    pub fn is_listed(&self, exam: ExamIx) -> bool {
        self.exam(exam).problem.is_none() || !self.ranges[exam.0 as usize].is_empty()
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
    fn solutions() {
        let c = Catalog::new(small_bundle());
        let exam = |id| c.exam_by_id(id).unwrap();
        let of = |id| c.question_solution(c.question_by_id(id).unwrap());
        let s = c.exam_solution(exam("35582-2023-8")).unwrap();
        assert_eq!((s.kind(), s.show_pages(), s.show_bottom()), (SolutionKind::Full, 0..=3, Some(400.0)));
        assert_eq!(s.start_pages().len(), 2, "the one on a hidden page is dropped");
        let own = of("35582-2023-8-q1").unwrap();
        assert_eq!((own.exam, own.number, own.start_page, own.from_twin), (exam("35582-2023-8"), 1, 1, false));
        let twin = of("35572-2023-8-q1").unwrap();
        assert_eq!((twin.exam, twin.number, twin.start_page, twin.from_twin), (exam("35582-2023-8"), 1, 1, true));
        assert!(s.answer(1, None).is_some() && s.answer(5, None).is_none(), "5 is on a page that stays hidden");
        assert!(c.exam_solution(exam("35572-2023-8")).is_none());
        assert!(of("35007-2006-1-q1").is_none());
    }

    #[test]
    fn a_twin_with_another_number() {
        let mut b = small_bundle();
        // 35582 question 4 is question 1 of 35572, whose own solution is the only one there is.
        b.questions[2].questions[0].same_as = None;
        b.questions[2].questions[1].same_as = Some("35572-2023-8-q1".into());
        b.solutions.solutions[0].exam_id = "35572-2023-8".into();
        let c = Catalog::new(b);
        let s = c.question_solution(c.question_by_id("35582-2023-8-q4").unwrap()).unwrap();
        assert_eq!((c.exam(s.exam).code.as_str(), s.number, s.from_twin), ("35572", 1, true));
    }

    #[test]
    fn solution_pages_never_exceed_the_shown_range() {
        let entry = |pages, show_pages| {
            let mut e = small_bundle().solutions.solutions.remove(0);
            (e.pages, e.show_pages) = (pages, show_pages);
            Solution::new(e)
        };
        assert_eq!(entry(2, [0, 9]).unwrap().show_pages(), 0..=1);
        assert_eq!((entry(0, [0, 0]), entry(5, [3, 2]), entry(2, [4, 6])), (None, None, None));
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
