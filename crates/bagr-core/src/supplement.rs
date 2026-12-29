//! Exams and solutions that came out after this version of the program, one JSON file each, in
//! `%LOCALAPPDATA%\Bagrut DB\supplement`. [`crate::watch`] writes them.
//!
//! Everything here can be fetched again, so a file that cannot be used is deleted, not kept. What is built into the
//! program always wins over the supplement for the same exam.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::data::*;
use crate::validate::validate;

/// An exam, its solution, or both.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub schema: u32,
    pub id: String,
    /// When the exam was added on this computer, in seconds since 1970.
    #[serde(default)]
    pub added: Option<i64>,
    #[serde(default)]
    pub exam: Option<Exam>,
    #[serde(default)]
    pub questions: Option<QuestionFile>,
    #[serde(default)]
    pub tags: Option<TagFile>,
    /// The exam could not be divided into questions: each of its pages stands for one, see [`is_page`].
    #[serde(default)]
    pub whole_pages: bool,
    /// Version of the program that divided it.
    #[serde(default)]
    pub made_by: String,
    /// When the solution was added.
    #[serde(default)]
    pub solved: Option<i64>,
    #[serde(default)]
    pub solution: Option<SolutionEntry>,
}

impl Entry {
    pub fn new(id: &str) -> Entry {
        Entry {
            schema: 1,
            id: id.into(),
            added: None,
            exam: None,
            questions: None,
            tags: None,
            whole_pages: false,
            made_by: String::new(),
            solved: None,
            solution: None,
        }
    }
}

/// What the watch remembers between rounds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rounds {
    pub schema: u32,
    /// Last time the site answered.
    pub checked: Option<i64>,
    /// Not before this.
    pub next: i64,
    /// Exams (`35572-2027-1`) and solutions (`35572-2027-1+`) that were not there or not right: when to ask again.
    pub later: BTreeMap<String, i64>,
}

/// `35572-2027-1-p3`, a whole page. Never the id of a question, so a test that uses it cannot turn into another one.
pub fn page_id(exam_id: &str, page: u32) -> String {
    format!("{exam_id}-p{}", page + 1)
}

pub fn is_page(question_id: &str) -> bool {
    question_id.rsplit_once('-').is_some_and(|(_, last)| last.starts_with('p'))
}

/// One question per page, for an exam that could not be divided. `pages` are their sizes in points.
pub fn whole_pages(exam_id: &str, pages: &[(f32, f32)]) -> QuestionFile {
    let page = |(i, &(w, h)): (usize, &(f32, f32))| QuestionEntry {
        id: page_id(exam_id, i as u32),
        number: i as u32 + 1,
        chapter: None,
        chapter_title: None,
        points: None,
        segments: vec![crate::geom::Segment {
            page: i as u32,
            column: [0.0, w],
            rect: [0.0, 0.0, w, h],
            ..Default::default()
        }],
        review: vec!["the exam was not divided into questions".into()],
        same_as: None,
        small: None,
    };
    QuestionFile {
        schema: 1,
        exam_id: exam_id.into(),
        instructions: String::new(),
        questions: pages.iter().enumerate().map(page).collect(),
    }
}

#[derive(Debug, Clone)]
pub struct Supplement {
    dir: PathBuf,
}

impl Supplement {
    /// `root` is [`crate::pdfs::PdfFolders::download_root`]. Nothing is created until something is saved.
    pub fn at(root: &Path) -> Supplement {
        Supplement { dir: root.join("supplement") }
    }
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Those that can be used, in order of their ids. Damaged ones are deleted, so that they are fetched again.
    pub fn load(&self, taxonomy: &Taxonomy) -> Vec<Entry> {
        let Ok(files) = fs::read_dir(&self.dir) else { return Vec::new() };
        let mut out = Vec::new();
        for path in files.flatten().map(|f| f.path()) {
            let name = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".json"));
            let Some(id) = name.filter(|n| *n != "rounds") else { continue };
            // One that cannot be read now may be readable next time.
            let Ok(bytes) = fs::read(&path) else { continue };
            match serde_json::from_slice::<Entry>(&bytes).ok().and_then(|e| usable(e, id, taxonomy)) {
                Some(e) => out.push(e),
                None => drop(fs::remove_file(&path)),
            }
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    pub fn save(&self, entry: &Entry) -> io::Result<()> {
        self.write(&entry.id, entry)
    }
    pub fn remove(&self, id: &str) {
        if parts(id).is_some() {
            let _ = fs::remove_file(self.dir.join(format!("{id}.json")));
        }
    }

    pub fn rounds(&self) -> Rounds {
        let bytes = fs::read(self.dir.join("rounds.json")).unwrap_or_default();
        serde_json::from_slice(&bytes).unwrap_or_default()
    }
    pub fn save_rounds(&self, rounds: &Rounds) -> io::Result<()> {
        self.write("rounds", rounds)
    }

    /// Changes when another copy of the program added something.
    pub fn stamp(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let Ok(files) = fs::read_dir(&self.dir) else { return 0 };
        let entries = files.flatten().filter(|f| f.file_name() != "rounds.json");
        let one = |f: fs::DirEntry| {
            let mut h = DefaultHasher::new();
            let m = f.metadata().ok();
            (f.file_name(), m.as_ref().map(|m| m.len()), m.and_then(|m| m.modified().ok())).hash(&mut h);
            h.finish()
        };
        entries.map(one).fold(0, u64::wrapping_add)
    }

    fn write(&self, name: &str, value: &impl Serialize) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join(format!("{name}.tmp-{}", std::process::id()));
        fs::write(&tmp, serde_json::to_vec(value)?)?;
        crate::state::replace(&tmp, &self.dir.join(format!("{name}.json"))).inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })
    }
}

/// Code, year and month of an exam id that this program can have made.
pub fn parts(id: &str) -> Option<(&str, u16, u8)> {
    let mut p = id.split('-');
    let (code, year, month) = (p.next()?, p.next()?, p.next()?);
    let ok = p.next().is_none()
        && code.len() == 5
        && year.len() == 4
        && [code, year, month].iter().all(|s| s.bytes().all(|b| b.is_ascii_digit()));
    Some((code, year.parse().ok()?, month.parse().ok()?))
        .filter(|(_, _, m)| ok && crate::data::Season::of_month(*m).is_some())
}

/// Whether [`Supplement::load`] will accept it; without the parts that it would drop.
pub fn checked(entry: Entry, taxonomy: &Taxonomy) -> Option<Entry> {
    let id = entry.id.clone();
    usable(entry, &id, taxonomy)
}

/// The same checks that the data of a release must pass; then nothing in the file can surprise the rest of the program.
fn usable(mut e: Entry, id: &str, taxonomy: &Taxonomy) -> Option<Entry> {
    parts(id)?;
    if e.schema != 1 || e.id != id || (e.exam.is_none() && e.solution.is_none()) {
        return None;
    }
    let mut bundle = Bundle { taxonomy: taxonomy.clone(), ..Default::default() };
    bundle.manifest.schema = 1;
    if let Some(exam) = &e.exam {
        let ours = exam.id == id && exam.url == crate::watch::exam_url(crate::watch::SITE, id);
        let questions = e.questions.as_ref()?;
        let tags_ours = e.tags.as_ref().is_none_or(|t| t.exam_id == id);
        if !ours || questions.exam_id != id || questions.questions.is_empty() || !tags_ours {
            return None;
        }
        // An older program may have used tags that no longer exist.
        for t in e.tags.iter_mut().flat_map(|t| &mut t.questions) {
            t.topics.retain(|t| taxonomy.topics.iter().any(|k| k.id == *t));
            t.contents.retain(|t| taxonomy.contents.iter().any(|k| k.id == *t));
        }
        if let Some(t) = &mut e.tags {
            t.questions.retain(|q| !q.topics.is_empty());
        }
        let mut questions = questions.clone();
        if e.whole_pages {
            for q in &mut questions.questions {
                if q.id != page_id(id, q.number.checked_sub(1)?) {
                    return None;
                }
                q.id = format!("{id}-q{}", q.number);
            }
        }
        bundle.manifest.exams.push(exam.clone());
        bundle.questions.push(questions);
        bundle.tags.extend(e.tags.clone());
    }
    if !validate(&bundle).errors.is_empty() {
        return None;
    }
    // A solution that cannot be used does not take the exam with it.
    if e.solution.as_ref().is_some_and(|s| !solution_fits(s, id, bundle)) {
        (e.solution, e.solved) = (None, None);
    }
    (e.exam.is_some() || e.solution.is_some()).then_some(e)
}

fn solution_fits(s: &SolutionEntry, id: &str, mut bundle: Bundle) -> bool {
    let ours = s.exam_id == id && s.url == crate::watch::solution_url(crate::watch::SITE, id);
    let finite = |p: &crate::geom::Segment| p.column.iter().chain(&p.rect).all(|n| n.is_finite());
    if bundle.manifest.exams.is_empty() {
        bundle.manifest.exams.extend(crate::watch::describe(id, None));
    }
    bundle.solutions = SolutionFile { schema: 1, solutions: vec![s.clone()], missing: Vec::new() };
    ours && s.parts.values().flatten().all(finite) && validate(&bundle).errors.is_empty()
}

/// Adds what the program does not have yet. Solutions also go to exams that it has without one.
pub fn merge(bundle: &mut Bundle, entries: &[Entry]) {
    let known: HashSet<String> = bundle.manifest.exams.iter().map(|e| e.id.clone()).collect();
    let solved: HashSet<String> = bundle.solutions.solutions.iter().map(|s| s.exam_id.clone()).collect();
    for e in entries {
        if let Some(exam) = e.exam.as_ref().filter(|_| !known.contains(&e.id)) {
            bundle.manifest.exams.push(exam.clone());
            bundle.questions.extend(e.questions.clone());
            bundle.tags.extend(e.tags.clone());
        }
        if !solved.contains(&e.id) {
            bundle.solutions.solutions.extend(e.solution.clone());
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::catalog::Catalog;
    use crate::table::Table;
    use crate::testutil::*;

    pub fn entry(id: &str) -> Entry {
        let (code, year, month) = parts(id).unwrap();
        let mut e = exam(code, year, month);
        e.url = crate::watch::exam_url(crate::watch::SITE, id);
        Entry {
            added: Some(5),
            exam: Some(e),
            questions: Some(QuestionFile {
                schema: 1,
                exam_id: id.into(),
                instructions: String::new(),
                questions: vec![question(id, 1), question(id, 2)],
            }),
            tags: Some(TagFile {
                schema: 1,
                exam_id: id.into(),
                questions: vec![
                    TagEntry { confidence: Confidence::Low, ..tags(&format!("{id}-q1"), &["vectors"], &["gone"], "x") },
                    tags(&format!("{id}-q2"), &["gone"], &[], ""),
                ],
            }),
            ..Entry::new(id)
        }
    }

    #[test]
    fn a_new_year_and_a_new_paper_appear() {
        let t = TempDir::new();
        let s = Supplement::at(t.path());
        let mut b = small_bundle();
        assert!(s.load(&b.taxonomy).is_empty() && s.stamp() == 0);
        s.save(&entry("35572-2027-1")).unwrap();
        let stamp = s.stamp();
        s.save(&entry("35591-2027-1")).unwrap();
        assert!(stamp != 0 && s.stamp() != stamp);
        let found = s.load(&b.taxonomy);
        assert_eq!(found.len(), 2);
        let left = &found[0].tags.as_ref().unwrap().questions;
        assert_eq!((left.len(), left[0].contents.len()), (1, 0), "tags that no longer exist are dropped");
        merge(&mut b, &found);
        let table = Table::new(&Catalog::new(b));
        assert_eq!((table.rows[0].year, table.rows[0].label.as_str()), (2027, "חורף 2027"));
        assert!(table.columns.iter().any(|c| c.code == "35591"));
    }

    #[test]
    fn what_is_built_in_wins() {
        let mut b = small_bundle();
        let mut e = entry("35572-2023-8");
        let mut s = b.solutions.solutions[0].clone();
        s.exam_id = e.id.clone();
        e.solution = Some(s);
        merge(&mut b, &[e]);
        let c = Catalog::new(b);
        let ix = c.exam_by_id("35572-2023-8").unwrap();
        assert_eq!((c.questions_of(ix).len(), c.exam(ix).url.contains("example")), (1, true));
        assert!(c.exam_solution(ix).is_some(), "a solution that was missing is added");
    }

    #[test]
    fn damaged_files_are_deleted() {
        let t = TempDir::new();
        let s = Supplement::at(t.path());
        let tax = small_bundle().taxonomy;
        type Break = fn(&mut Entry);
        let breaks: [Break; 8] = [
            |e| e.schema = 9,
            |e| e.id = "35572-2027-6".into(),
            |e| e.exam.as_mut().unwrap().url = "https://evil.test/a.pdf".into(),
            |e| e.exam.as_mut().unwrap().sha256 = "no".into(),
            |e| e.questions = None,
            |e| e.questions.as_mut().unwrap().questions[0].segments[0].page = 99,
            |e| e.questions.as_mut().unwrap().questions[0].segments[0].rect = [5.0, 5.0, 5.0, 5.0],
            |e| e.questions.as_mut().unwrap().questions[0].id = "35007-2006-1-q1".into(),
        ];
        for (i, damage) in breaks.iter().enumerate() {
            let mut e = entry("35572-2027-1");
            damage(&mut e);
            s.write("35572-2027-1", &e).unwrap();
            assert!(s.load(&tax).is_empty(), "case {i}");
            assert_eq!(fs::read_dir(s.dir()).unwrap().count(), 0, "case {i}");
        }
        fs::write(s.dir().join("35572-2027-1.json"), "{ \"schema\": 1, \"id").unwrap();
        fs::write(s.dir().join("rounds.json"), "}").unwrap();
        assert!(s.load(&tax).is_empty() && s.rounds() == Rounds::default());
        assert!(!s.dir().join("35572-2027-1.json").exists());
    }

    #[test]
    fn whole_pages_are_never_questions() {
        let t = TempDir::new();
        let s = Supplement::at(t.path());
        let mut e = entry("35572-2027-1");
        (e.tags, e.whole_pages) = (None, true);
        e.questions = Some(whole_pages(&e.id, &[(595.0, 842.0), (595.0, 842.0)]));
        s.save(&e).unwrap();
        let mut b = small_bundle();
        let entries = s.load(&b.taxonomy);
        merge(&mut b, &entries);
        let c = Catalog::new(b);
        let q = c.question(c.question_by_id("35572-2027-1-p2").unwrap());
        assert!(q.is_page() && q.number == 2);
        assert!(c.question_by_id("35572-2027-1-q2").is_none() && !is_page("35572-2027-1-q2"));
    }
}
