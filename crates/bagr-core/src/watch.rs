//! Watches the Ministry's site for new maths exams and solutions, and adds them to the [`Supplement`].
//!
//! The Ministry's own archive page (<https://meyda.education.gov.il/bagmgr/>) searches a list of all exams, newest first,
//! with their codes, sittings and solutions. One request for the top of that list says what is new, papers with codes
//! never seen before included. The list is not complete (it has none of summer 2021), so the addresses of papers that
//! ought to exist by now are asked for as well, a few at a time. Addresses are always made here; those in the list are
//! never followed.
//!
//! Requests come one after the other with a pause between them. A round stops at the first answer that is neither the
//! thing asked for nor "not found".

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::catalog::{Catalog, ExamIx};
use crate::clock::{DAY, Date, HOUR};
use crate::data::*;
use crate::download::{DownloadError, hex};
use crate::pdfs::PdfKind;
use crate::supplement::{Entry, Rounds, Supplement, checked, parts, whole_pages};
use crate::web::{Query, Web, read};

pub const SITE: &str = "https://meyda.education.gov.il";
/// The longest wait between two rounds.
pub const LONGEST: i64 = DAY;
/// Between two requests.
pub const PAUSE: Duration = Duration::from_millis(1500);
/// The largest exam so far has 6 MB.
const PDF_LIMIT: usize = 60 << 20;
const LIST_LIMIT: usize = 2 << 20;
/// Entries per page of the list; the papers of four sittings.
const PER_PAGE: usize = 60;
/// How long after an exam its paper is looked for without the list.
const LOOK_FOR: i64 = 240 * DAY;
/// How long after an exam its paper usually comes, so that the program asks often.
const OFTEN_FOR: i64 = 90 * DAY;

/// Month in the address, and the first day on which the exam can have been held.
const SITTINGS: [(u8, u32, u32); 3] = [(1, 1, 15), (6, 5, 10), (8, 6, 20)];

pub fn exam_url(site: &str, id: &str) -> String {
    let (code, year, month) = parts(id).unwrap_or_default();
    format!("{site}/sheeloney_bagrut/{year}/{month}/HEB/{code}.PDF")
}

pub fn solution_url(site: &str, id: &str) -> String {
    let (code, year, month) = parts(id).unwrap_or_default();
    format!("{site}/sheeloney_bagrut/Pitronot_bagrut/{year}/{month}/pitron-0{code}-00-HEB.pdf")
}

fn list_url(site: &str, page: usize) -> String {
    format!("{site}/bagmgr/Ajax.ashx?search=1&sheelon=&miktzoa=35&safa=1&pagesize={PER_PAGE}&page={page}")
}

/// Units and paper of a code by the Ministry's numbering: 35**4**7**1** has 4 units and is their first paper. `None` if it
/// is not maths with 3 to 5 units.
pub fn paper_of(code: &str) -> Option<(u8, u8)> {
    let d: Vec<u8> = code.bytes().map(|b| b.wrapping_sub(b'0')).collect();
    let [3, 5, group, _, last] = d[..] else { return None };
    match (group, last) {
        (1, _) => Some((3, 1)),
        (3, 1) => Some((3, 2)),
        (3, 2) => Some((3, 3)),
        (4 | 5, 1 | 2) => Some((group, last)),
        _ => None,
    }
}

/// An exam as its id describes it, without what only the PDF can tell. `paper` for codes that are known already.
pub fn describe(id: &str, paper: Option<(u8, u8)>) -> Option<Exam> {
    let (code, year, month) = parts(id)?;
    let (season, moed) = Season::of_month(month)?;
    let (units, paper) = paper.or_else(|| paper_of(code)).unwrap_or((5, 1));
    Some(Exam {
        id: id.into(),
        code: code.into(),
        units,
        paper,
        year,
        month,
        season,
        moed,
        url: exam_url(SITE, id),
        bytes: 0,
        sha256: "0".repeat(64),
        pages: u32::MAX,
        text_layer: TextLayer::None,
        problem: None,
        own: None,
    })
}

// ---- what is known, and what to look for ----

/// What the archive has: the program's own data together with the supplement.
#[derive(Debug, Clone, Default)]
pub struct Known {
    exams: HashSet<String>,
    solved: HashSet<String>,
    /// Papers of the newest year and the one before, by code, with units and paper.
    papers: BTreeMap<String, (u8, u8)>,
    codes: HashMap<String, (u8, u8)>,
    /// Newest year.
    year: i64,
}

impl Known {
    pub fn of(c: &Catalog) -> Known {
        let mut k = Known { year: c.exams().first().map_or(0, |e| e.year.into()), ..Default::default() };
        for (i, e) in c.exams().iter().enumerate().filter(|(_, e)| e.own.is_none()) {
            k.exams.insert(e.id.clone());
            k.codes.insert(e.code.clone(), (e.units, e.paper));
            if i64::from(e.year) + 1 >= k.year {
                k.papers.insert(e.code.clone(), (e.units, e.paper));
            }
            if c.exam_solution(ExamIx(i as u32)).is_some() {
                k.solved.insert(e.id.clone());
            }
        }
        k
    }

    fn paper(&self, code: &str) -> Option<(u8, u8)> {
        self.codes.get(code).copied().or_else(|| paper_of(code))
    }

    /// The year on the computer's clock, if the clock can be right.
    fn this_year(&self, now: i64) -> Option<i64> {
        Some(Date::of(now).year).filter(|y| (self.year..=self.year + 6).contains(y))
    }

    /// Whether an exam of that year can be there and is worth adding: old ones that are not in the archive were left out
    /// of it for a reason.
    fn fits(&self, year: u16, now: i64) -> bool {
        let last = self.this_year(now).unwrap_or(self.year + 1);
        (self.year - 1..=last).contains(&year.into())
    }

    /// Sittings held in the last months of which papers are missing, with the time since they began.
    fn expected(&self, now: i64) -> Vec<(i64, u8, i64)> {
        let Some(year) = self.this_year(now) else { return Vec::new() };
        let all =
            [year, year - 1].into_iter().flat_map(|y| SITTINGS.map(|(m, month, day)| (y, m, Date::new(y, month, day))));
        all.map(|(y, m, from)| (y, m, now - from.seconds()))
            .filter(|&(y, m, since)| (0..LOOK_FOR).contains(&since) && self.papers.keys().any(|c| !self.has(c, y, m)))
            .collect()
    }

    fn has(&self, code: &str, year: i64, month: u8) -> bool {
        self.exams.contains(&format!("{code}-{year}-{month}"))
    }

    /// Papers to ask for without the list: all that are missing from a sitting of which some are there, else two.
    fn guesses(&self, now: i64) -> Vec<String> {
        let mut out = Vec::new();
        for (year, month, _) in self.expected(now) {
            let missing: Vec<_> = self.papers.keys().filter(|c| !self.has(c, year, month)).collect();
            let some_there = missing.len() < self.papers.len();
            let take = if some_there { missing.len() } else { 2 };
            // Other ones every day, because a paper may come to its end.
            let from = (now.div_euclid(DAY) as usize * 2) % missing.len();
            out.extend(missing.iter().cycle().skip(from).take(take).map(|c| format!("{c}-{year}-{month}")));
        }
        out
    }

    fn next_round(&self, now: i64) -> i64 {
        let often = self.expected(now).iter().any(|(_, _, since)| *since < OFTEN_FOR);
        now + if often { HOUR } else { DAY }
    }
}

/// One line of the Ministry's list. Everything is optional, so that a change there cannot break the rest.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Listed {
    semel_sheelon: serde_json::Value,
    shana: serde_json::Value,
    code_moed: serde_json::Value,
    pitron: Option<String>,
}

impl Listed {
    fn id(&self) -> Option<String> {
        let number = |v: &serde_json::Value| match v {
            serde_json::Value::String(s) => s.trim().parse::<u32>().ok(),
            v => v.as_u64().and_then(|n| n.try_into().ok()),
        };
        let id = format!("{:05}-{}-{}", number(&self.semel_sheelon)?, number(&self.shana)?, number(&self.code_moed)?);
        parts(&id)?;
        Some(id)
    }
}

// ---- the exam itself ----

/// An exam divided into questions.
#[derive(Debug, Clone, PartialEq)]
pub struct Divided {
    pub questions: QuestionFile,
    pub tags: TagFile,
    pub text_layer: TextLayer,
    /// As the paper itself says, where it could be read.
    pub code: Option<String>,
    pub year: Option<u16>,
    pub month: Option<u8>,
}

/// The answers in an official solution.
#[derive(Debug, Clone, PartialEq)]
pub struct Answers {
    pub kind: SolutionKind,
    pub parts: BTreeMap<u32, Vec<crate::geom::Segment>>,
    /// As in [`crate::data::SolutionEntry`].
    pub small: BTreeMap<u32, Vec<Vec<crate::geom::Segment>>>,
    /// First and last page that may be shown, counted from 0.
    pub show_pages: [u32; 2],
    pub show_bottom: Option<f32>,
}

/// Reads PDFs, which this crate cannot. An error says why, for a log.
pub trait Reader {
    /// The size of each page in points. An error means that it is not a PDF that can be shown.
    fn pages(&self, pdf: &[u8]) -> Result<Vec<(f32, f32)>, String>;
    fn divide(&self, pdf: &[u8], exam_id: &str, taxonomy: &Taxonomy) -> Result<Divided, String>;
    fn answers(&self, pdf: &[u8], questions: &QuestionFile) -> Result<Answers, String>;
}

// ---- a round ----

/// What a round needs.
pub struct Watch<'a> {
    pub web: &'a dyn Web,
    /// [`SITE`], or a server on this computer in tests.
    pub site: &'a str,
    pub reader: &'a dyn Reader,
    pub supplement: &'a Supplement,
    pub taxonomy: &'a Taxonomy,
    /// Where PDFs are kept, [`crate::pdfs::PdfFolders::download_root`].
    pub root: &'a Path,
    pub now: i64,
    pub pause: Duration,
    pub cancel: &'a AtomicBool,
    /// Version of the program.
    pub version: &'a str,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub exams: Vec<String>,
    pub solutions: Vec<String>,
    /// Why the round ended early.
    pub stopped: Option<DownloadError>,
}

enum Get {
    Pdf(Vec<u8>),
    /// 404, or not what it should be: ask again another day.
    Not,
}

impl Watch<'_> {
    /// One round. `added` hears of everything at once when it is saved.
    pub fn round(&self, catalog: &Catalog, added: &mut dyn FnMut(&str)) -> Found {
        let mut known = Known::of(catalog);
        let mut rounds = self.supplement.rounds();
        rounds.schema = 1;
        // Also forgets what was put off by a clock that was wrong.
        rounds.later.retain(|_, t| *t > self.now && *t < self.now + 30 * DAY);
        let mut found = Found::default();
        self.divide_again(catalog, &mut |id| {
            found.exams.push(id.into());
            added(id);
        });
        let mut contacted = false;
        let result = self.look(catalog, &mut known, &mut rounds, &mut found, &mut contacted, added);
        if contacted {
            rounds.checked = Some(self.now);
        }
        rounds.next = match &result {
            Ok(()) => known.next_round(self.now),
            // No connection: soon again. An odd answer: leave the site alone for a while.
            Err(DownloadError::Network(_)) => self.now + HOUR / 2,
            Err(DownloadError::Cancelled) => self.now,
            Err(_) => self.now + 6 * HOUR,
        };
        found.stopped = result.err();
        // Without it the next round only asks for more than it needs to.
        let _ = self.supplement.save_rounds(&rounds);
        found
    }

    fn look(
        &self,
        catalog: &Catalog,
        known: &mut Known,
        rounds: &mut Rounds,
        found: &mut Found,
        contacted: &mut bool,
        added: &mut dyn FnMut(&str),
    ) -> Result<(), DownloadError> {
        let mut first = true;
        let mut listed: Vec<(String, bool)> = Vec::new();
        for page in 1..=6 {
            let url = list_url(self.site, page);
            self.wait(&mut first)?;
            let (head, body) = read(self.web, Query { url: &url, ..Default::default() }, LIST_LIMIT)?;
            let rows: Option<Vec<Listed>> = body.and_then(|b| {
                let text = b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b);
                serde_json::from_slice(text).ok()
            });
            // The archive page may move or change one day; the exams themselves are asked for either way.
            let Some(rows) = rows else {
                if head.status != 200 && head.status != 404 {
                    return Err(DownloadError::Status(head.status));
                }
                break;
            };
            *contacted = true;
            let has_solution = |r: &Listed| r.pitron.as_ref().is_some_and(|p| !p.trim().is_empty());
            listed.extend(rows.iter().filter_map(|r| Some((r.id()?, has_solution(r)))));
            // The list is newest first: from something that is known on, so is the rest.
            let reached = rows.iter().rev().find_map(Listed::id).is_none_or(|id| known.exams.contains(&id));
            if rows.len() < PER_PAGE || reached {
                break;
            }
        }

        let year = |id: &str| parts(id).map_or(0, |p| p.1);
        let maths = |id: &str| parts(id).is_some_and(|(code, _, _)| known.paper(code).is_some());
        let mut seen = HashSet::new();
        let new: Vec<String> = (listed.iter().map(|(id, _)| id))
            .filter(|id| !known.exams.contains(*id) && known.fits(year(id), self.now) && maths(id))
            .filter(|id| seen.insert(id.as_str()))
            .cloned()
            .collect();
        for id in new.into_iter().filter(|id| !rounds.later.contains_key(id)).collect::<Vec<_>>() {
            self.wait(&mut first)?;
            self.take_exam(&id, false, known, rounds, found, added)?;
            *contacted = true;
        }

        // Asking for one paper of a sitting may show that it is out, and then for the others too.
        let mut asked = BTreeSet::new();
        while let Some(id) =
            known.guesses(self.now).into_iter().find(|id| !rounds.later.contains_key(id) && !asked.contains(id))
        {
            asked.insert(id.clone());
            self.wait(&mut first)?;
            self.take_exam(&id, true, known, rounds, found, added)?;
            *contacted = true;
        }

        // Solutions of new exams, and of recent ones that had none.
        let mut wanted: Vec<String> = listed.iter().filter(|(_, s)| *s).map(|(id, _)| id.clone()).collect();
        // Those that are not in the list, where the solution cannot be seen either.
        let in_list: HashSet<&String> = listed.iter().map(|(id, _)| id).collect();
        let mut unlisted: Vec<String> = known.exams.iter().filter(|id| !in_list.contains(id)).cloned().collect();
        unlisted.retain(|id| {
            let (_, y, m) = parts(id).unwrap_or_default();
            let held = SITTINGS.iter().find(|s| s.0 == m).map(|s| Date::new(y.into(), s.1, s.2).seconds());
            known.this_year(self.now).is_some() && held.is_some_and(|h| (0..LOOK_FOR).contains(&(self.now - h)))
        });
        unlisted.sort();
        wanted.extend(unlisted);
        wanted.retain(|id| {
            known.exams.contains(id)
                && !known.solved.contains(id)
                && known.fits(year(id), self.now)
                && !rounds.later.contains_key(&format!("{id}+"))
        });
        for id in wanted {
            self.wait(&mut first)?;
            self.take_solution(&id, catalog, rounds, found, added)?;
            *contacted = true;
        }
        Ok(())
    }

    fn wait(&self, first: &mut bool) -> Result<(), DownloadError> {
        if !std::mem::take(first) {
            crate::download::pause(self.pause, self.cancel);
        }
        if self.cancel.load(Ordering::Relaxed) { Err(DownloadError::Cancelled) } else { Ok(()) }
    }

    /// `ask` = with a small request first, because it probably is not there.
    fn get(&self, url: &str, ask: bool) -> Result<Get, DownloadError> {
        let odd = |status, kind: &str| status != 200 || kind != "application/pdf";
        if ask {
            let head = self.web.send(Query { url, head: true, ..Default::default() }, &mut |_| Ok(()))?;
            if head.status == 404 {
                return Ok(Get::Not);
            }
            if odd(head.status, &head.content_type) {
                return Err(DownloadError::Status(head.status));
            }
            self.wait(&mut false)?;
        }
        let mut body = Vec::new();
        let head = self.web.send(Query { url, ..Default::default() }, &mut |part| {
            if self.cancel.load(Ordering::Relaxed) {
                return Err(DownloadError::Cancelled);
            }
            if body.len() + part.len() > PDF_LIMIT {
                return Err(DownloadError::Mismatch);
            }
            body.extend_from_slice(part);
            Ok(())
        })?;
        if head.status == 404 {
            return Ok(Get::Not);
        }
        // A page that asks whether we are a robot, for example.
        if odd(head.status, &head.content_type) {
            return Err(DownloadError::Status(head.status));
        }
        let whole =
            body.starts_with(b"%PDF") && body[body.len().saturating_sub(2048)..].windows(5).any(|w| w == b"%%EOF");
        Ok(if whole { Get::Pdf(body) } else { Get::Not })
    }

    fn take_exam(
        &self,
        id: &str,
        ask: bool,
        known: &mut Known,
        rounds: &mut Rounds,
        found: &mut Found,
        added: &mut dyn FnMut(&str),
    ) -> Result<(), DownloadError> {
        let entry = match self.get(&exam_url(self.site, id), ask)? {
            Get::Pdf(pdf) => self.make(id, &pdf, known).map(|e| (e, pdf)),
            Get::Not => None,
        };
        let Some((entry, pdf)) = entry else {
            rounds.later.insert(id.into(), self.now + DAY - HOUR);
            return Ok(());
        };
        self.keep(PdfKind::Exam, id, &pdf)?;
        self.supplement.save(&entry).map_err(|e| DownloadError::Disk(e.to_string()))?;
        let e = entry.exam.expect("an exam was just made");
        known.exams.insert(id.into());
        known.papers.insert(e.code.clone(), (e.units, e.paper));
        known.codes.insert(e.code, (e.units, e.paper));
        found.exams.push(id.into());
        added(id);
        Ok(())
    }

    /// `None` if it is not that exam.
    fn make(&self, id: &str, pdf: &[u8], known: &Known) -> Option<Entry> {
        let (code, year, month) = parts(id)?;
        let pages = self.reader.pages(pdf).ok().filter(|p| (1..=80).contains(&p.len()))?;
        let mut exam = describe(id, known.paper(code))?;
        exam.bytes = pdf.len() as u64;
        exam.sha256 = hex(&Sha256::digest(pdf));
        exam.pages = pages.len() as u32;
        let mut entry = Entry { made_by: self.version.into(), added: Some(self.now), ..Entry::new(id) };
        // Dividing is the difficult part; whatever goes wrong there, the exam itself can be shown.
        if let Ok(d) = self.reader.divide(pdf, id, self.taxonomy) {
            // Not every summer paper says that it is of the second sitting. Papers of a new programme may be printed with the
            // code of the old one, as in winter 2018.
            let winter = |m: u8| m < 6;
            let same_sitting = d.year == Some(year) && d.month.is_some_and(|m| winter(m) == winter(month));
            let another = d.year.is_some_and(|y| y != year)
                || d.month.is_some_and(|m| winter(m) != winter(month))
                || d.code.as_ref().is_some_and(|c| c != code && !same_sitting);
            if another {
                return None;
            }
            exam.text_layer = d.text_layer;
            let divided =
                Entry { exam: Some(exam.clone()), questions: Some(d.questions), tags: Some(d.tags), ..entry.clone() };
            if let Some(e) = checked(divided, self.taxonomy) {
                return Some(e);
            }
        }
        entry.exam = Some(exam);
        entry.questions = Some(whole_pages(id, &pages));
        entry.whole_pages = true;
        checked(entry, self.taxonomy)
    }

    fn take_solution(
        &self,
        id: &str,
        catalog: &Catalog,
        rounds: &mut Rounds,
        found: &mut Found,
        added: &mut dyn FnMut(&str),
    ) -> Result<(), DownloadError> {
        let taxonomy = self.taxonomy;
        let saved = self.supplement.load(taxonomy).into_iter().find(|e| e.id == id);
        let entry = saved.unwrap_or_else(|| Entry::new(id));
        let questions = match (&entry.questions, catalog.exam_by_id(id)) {
            (Some(q), _) => q.clone(),
            (None, Some(ix)) => catalog.question_file(ix),
            (None, None) => return Ok(()),
        };
        let solution = match self.get(&solution_url(self.site, id), true)? {
            Get::Pdf(pdf) => self.solution(id, &pdf, &questions, entry.whole_pages).map(|s| (s, pdf)),
            Get::Not => None,
        };
        let entry = solution.and_then(|(s, pdf)| {
            let entry = Entry { solution: Some(s), solved: Some(self.now), ..entry };
            Some((checked(entry, taxonomy).filter(|e| e.solution.is_some())?, pdf))
        });
        let Some((entry, pdf)) = entry else {
            rounds.later.insert(format!("{id}+"), self.now + 3 * DAY);
            return Ok(());
        };
        self.keep(PdfKind::Solution, id, &pdf)?;
        self.supplement.save(&entry).map_err(|e| DownloadError::Disk(e.to_string()))?;
        found.solutions.push(id.into());
        added(id);
        Ok(())
    }

    fn solution(&self, id: &str, pdf: &[u8], questions: &QuestionFile, whole: bool) -> Option<SolutionEntry> {
        let pages = self.reader.pages(pdf).ok()?.len() as u32;
        // Without knowing which pages answer this version of the exam, none may be shown.
        let mut a = self.reader.answers(pdf, questions).ok()?;
        if whole {
            a.parts.clear();
        }
        a.parts.retain(|n, p| !p.is_empty() && questions.questions.iter().any(|q| q.number == *n));
        a.small.retain(|n, _| a.parts.contains_key(n));
        if a.parts.is_empty() && !whole {
            return None;
        }
        Some(SolutionEntry {
            exam_id: id.into(),
            url: solution_url(SITE, id),
            bytes: pdf.len() as u64,
            sha256: hex(&Sha256::digest(pdf)),
            pages,
            kind: a.kind,
            questions: a.parts.iter().map(|(n, p)| (*n, p[0].page)).collect(),
            show_pages: a.show_pages,
            show_bottom: a.show_bottom,
            parts: a.parts,
            small: a.small,
        })
    }

    /// Puts the PDF where downloads go.
    fn keep(&self, kind: PdfKind, id: &str, pdf: &[u8]) -> Result<(), DownloadError> {
        let dir = self.root.join(kind.folder());
        let tmp = dir.join(format!("{id}.pdf.part-{}", std::process::id()));
        let write = || {
            std::fs::create_dir_all(&dir)?;
            std::fs::write(&tmp, pdf)?;
            crate::state::replace(&tmp, &dir.join(format!("{id}.pdf")))
        };
        write().map_err(|e: std::io::Error| {
            let _ = std::fs::remove_file(&tmp);
            DownloadError::Disk(e.to_string())
        })
    }

    /// A newer version of the program may be able to divide what an older one could not.
    fn divide_again(&self, catalog: &Catalog, added: &mut dyn FnMut(&str)) {
        let known = Known::of(catalog);
        for old in self.supplement.load(self.taxonomy) {
            if !old.whole_pages || old.made_by == self.version {
                continue;
            }
            let path = self.root.join(PdfKind::Exam.folder()).join(format!("{}.pdf", old.id));
            let Some(new) = std::fs::read(path).ok().and_then(|pdf| self.make(&old.id, &pdf, &known)) else { continue };
            let done = !new.whole_pages;
            // The solution was read without its questions, so it is read again too.
            if self.supplement.save(&Entry { added: old.added, ..new }).is_ok() && done {
                added(&old.id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::download::Sink;
    use crate::supplement::merge;
    use crate::testutil::*;
    use crate::web::Head;

    const PDF: &[u8] = b"%PDF-1.4 exam %%EOF\n";

    #[derive(Clone)]
    enum Answer {
        Pdf(&'static [u8]),
        Page(u32, &'static str, String),
        Down,
    }

    /// Answers 404 to everything it does not have.
    #[derive(Default)]
    struct Site {
        files: RefCell<HashMap<String, Answer>>,
        log: RefCell<Vec<String>>,
    }

    impl Site {
        fn put(&self, url: String, a: Answer) {
            self.files.borrow_mut().insert(url, a);
        }
        fn list(&self, page: usize, rows: &[(&str, bool)]) {
            let row = |(id, solved): &(&str, bool)| {
                let (code, year, month) = parts(id).unwrap();
                serde_json::json!({ "semel_sheelon": code, "shana": year.to_string(), "code_moed": format!("{month:02}"),
                    "question": "http://evil.test/x.pdf", "pitron": solved.then_some("http://evil.test/y.pdf") })
            };
            let text = serde_json::to_string(&rows.iter().map(row).collect::<Vec<_>>()).unwrap();
            self.put(list_url(SITE, page), Answer::Page(200, "text/html", text));
        }
        fn asked(&self) -> Vec<String> {
            let short = |u: String| u.replace(SITE, "").replace("/sheeloney_bagrut", "");
            self.log.take().into_iter().map(short).collect()
        }
    }

    impl Web for Site {
        fn send(&self, q: Query<'_>, sink: &mut Sink<'_>) -> Result<Head, DownloadError> {
            self.log.borrow_mut().push(format!("{}{}", if q.head { "HEAD " } else { "" }, q.url));
            let answer = self.files.borrow().get(q.url).cloned();
            let (status, kind, body) = match answer {
                Some(Answer::Pdf(b)) => (200, "application/pdf", b.to_vec()),
                Some(Answer::Page(s, kind, b)) => (s, kind, b.into_bytes()),
                Some(Answer::Down) => return Err(DownloadError::Network("down".into())),
                None => (404, "text/html", Vec::new()),
            };
            if status == 200 && !q.head {
                sink(&body)?;
            }
            Ok(Head { status, content_type: kind.into(), ..Default::default() })
        }
    }
    #[derive(Default)]
    struct Fake {
        fail: bool,
        code: Option<&'static str>,
        year: Option<u16>,
        month: Option<u8>,
    }
    impl Reader for Fake {
        fn pages(&self, _: &[u8]) -> Result<Vec<(f32, f32)>, String> {
            Ok(vec![(595.0, 842.0); 4])
        }
        fn divide(&self, _: &[u8], id: &str, _: &Taxonomy) -> Result<Divided, String> {
            if self.fail {
                return Err("no".into());
            }
            let e = crate::supplement::tests::entry(id);
            Ok(Divided {
                questions: e.questions.unwrap(),
                tags: e.tags.unwrap(),
                text_layer: TextLayer::Full,
                code: self.code.map(Into::into),
                year: self.year,
                month: self.month,
            })
        }
        fn answers(&self, _: &[u8], _: &QuestionFile) -> Result<Answers, String> {
            let part = crate::geom::Segment {
                page: 1,
                column: [50.0, 530.0],
                rect: [300.0, 100.0, 520.0, 300.0],
                ..Default::default()
            };
            Ok(Answers {
                kind: SolutionKind::FinalAnswers,
                parts: [(1, vec![part.clone()]), (9, vec![part])].into(),
                small: BTreeMap::new(),
                show_pages: [0, 1],
                show_bottom: None,
            })
        }
    }

    struct Bench {
        dir: TempDir,
        site: Site,
        reader: Fake,
        now: i64,
    }

    impl Bench {
        fn new(now: Date) -> Bench {
            Bench { dir: TempDir::new(), site: Site::default(), reader: Fake::default(), now: now.seconds() }
        }
        fn bundle(&self) -> Bundle {
            let mut b = small_bundle();
            let entries = Supplement::at(self.dir.path()).load(&b.taxonomy);
            merge(&mut b, &entries);
            b
        }
        fn round(&self) -> Found {
            let supplement = Supplement::at(self.dir.path());
            let b = self.bundle();
            let w = Watch {
                web: &self.site,
                site: SITE,
                reader: &self.reader,
                supplement: &supplement,
                taxonomy: &b.taxonomy.clone(),
                root: self.dir.path(),
                now: self.now,
                pause: Duration::ZERO,
                cancel: &AtomicBool::new(false),
                version: "1.2.0",
            };
            w.round(&Catalog::new(b), &mut |_| ())
        }
        fn rounds(&self) -> Rounds {
            Supplement::at(self.dir.path()).rounds()
        }
    }

    #[test]
    fn codes() {
        let all = ["35172", "35182", "35371", "35382", "35471", "35482", "35571", "35582", "35591"];
        let papers = [(3, 1), (3, 1), (3, 2), (3, 3), (4, 1), (4, 2), (5, 1), (5, 2), (5, 1)];
        assert_eq!(all.map(|c| paper_of(c).unwrap()), papers);
        for other in ["00311", "16582", "35007", "35999", "35", "3547a"] {
            assert_eq!(paper_of(other), None);
        }
    }

    #[test]
    fn a_new_exam_in_the_list_is_added_with_its_solution() {
        // The archive of the tests ends with summer 2023.
        let b = Bench::new(Date::new(2024, 3, 20));
        b.site.list(1, &[("35591-2024-1", true), ("16382-2024-1", true), ("35572-2023-8", false)]);
        b.site.put(exam_url(SITE, "35591-2024-1"), Answer::Pdf(PDF));
        b.site.put(solution_url(SITE, "35591-2024-1"), Answer::Pdf(PDF));
        let found = b.round();
        assert_eq!(
            (found.exams, found.solutions, found.stopped),
            (vec!["35591-2024-1".into()], vec!["35591-2024-1".into()], None)
        );
        let c = Catalog::new(b.bundle());
        let ix = c.exam_by_id("35591-2024-1").unwrap();
        assert_eq!((c.exam(ix).units, c.exam(ix).paper, c.questions_of(ix).len()), (5, 1, 2));
        let s = c.exam_solution(ix).unwrap();
        assert!(s.answer(1, None).is_some() && s.answer(9, None).is_none(), "an answer to no question is left out");
        assert!(
            b.dir.path().join("pdf/35591-2024-1.pdf").exists()
                && b.dir.path().join("solutions/35591-2024-1.pdf").exists()
        );
        assert!(b.site.asked().iter().all(|u| !u.contains("evil") && !u.contains("16382")));
        // The other papers of that sitting were asked for once, and not again right after.
        assert_eq!(b.round().exams.len(), 0);
        assert_eq!(b.site.asked().len(), 1, "only the list");
        assert_eq!(b.rounds().next, b.now + HOUR, "papers are missing at the time they come out");
        assert_eq!(b.rounds().checked, Some(b.now));
    }

    #[test]
    fn exams_that_the_list_does_not_have() {
        let b = Bench::new(Date::new(2024, 3, 20));
        b.site.list(1, &[("35572-2023-8", false)]);
        for id in ["35582-2024-1", "35572-2024-1"] {
            b.site.put(exam_url(SITE, id), Answer::Pdf(PDF));
        }
        assert_eq!(b.round().exams, ["35572-2024-1", "35582-2024-1"]);
        let asked = b.site.asked();
        assert_eq!(asked[1], "HEAD /2024/1/HEB/35572.PDF", "{asked:?}");
        // Nothing is asked about before an exam can have been held, nor with a clock that is wrong.
        for (date, next) in
            [(Date::new(2024, 1, 10), DAY), (Date::new(2019, 3, 20), DAY), (Date::new(2050, 3, 20), DAY)]
        {
            let b = Bench::new(date);
            b.site.list(1, &[("35572-2023-8", false)]);
            b.round();
            let asked = b.site.asked();
            assert!(asked.iter().all(|a| !a.contains("/HEB/")), "{date:?}: {asked:?}");
            assert_eq!(b.rounds().next, b.now + next);
        }
    }

    #[test]
    fn without_a_list_the_addresses_still_work() {
        let b = Bench::new(Date::new(2024, 3, 20));
        b.site.put(exam_url(SITE, "35582-2024-1"), Answer::Pdf(PDF));
        assert_eq!(b.round().exams, ["35582-2024-1"]);
    }

    #[test]
    fn odd_answers_stop_the_round() {
        let robot = || Answer::Page(200, "text/html", "<html>are you a robot?".into());
        let b = Bench::new(Date::new(2024, 3, 20));
        b.site.put(list_url(SITE, 1), robot());
        // The one that is asked for first on that day.
        b.site.put(exam_url(SITE, "35572-2024-1"), robot());
        let found = b.round();
        assert_eq!((found.stopped, b.site.asked().len()), (Some(DownloadError::Status(200)), 2));
        assert_eq!((b.rounds().next, b.rounds().checked), (b.now + 6 * HOUR, None));

        let b = Bench::new(Date::new(2024, 3, 20));
        b.site.put(list_url(SITE, 1), Answer::Page(503, "text/html", String::new()));
        assert_eq!((b.round().stopped, b.site.asked().len()), (Some(DownloadError::Status(503)), 1));

        let b = Bench::new(Date::new(2024, 3, 20));
        b.site.put(list_url(SITE, 1), Answer::Down);
        assert!(matches!(b.round().stopped, Some(DownloadError::Network(_))));
        assert_eq!((b.site.asked().len(), b.rounds().next, b.rounds().checked), (1, b.now + HOUR / 2, None));
    }

    #[test]
    fn a_file_that_is_not_the_exam_is_not_added() {
        for (body, reader) in [
            (&PDF[..12], Fake::default()),
            (&b"<html> %%EOF"[..], Fake::default()),
            (PDF, Fake { year: Some(2023), ..Fake::default() }),
            (PDF, Fake { month: Some(6), ..Fake::default() }),
            (PDF, Fake { code: Some("35804"), ..Fake::default() }),
        ] {
            let b = Bench { reader, ..Bench::new(Date::new(2024, 3, 20)) };
            b.site.list(1, &[("35572-2024-1", false), ("35572-2023-8", false)]);
            b.site.put(exam_url(SITE, "35572-2024-1"), Answer::Pdf(body));
            let found = b.round();
            assert_eq!((found.exams.len(), found.stopped), (0, None));
            assert!(b.rounds().later.contains_key("35572-2024-1") && !b.dir.path().join("pdf").exists());
        }
    }

    #[test]
    fn a_new_programme_may_print_the_old_code() {
        let reader = Fake { code: Some("35807"), year: Some(2024), month: Some(1), fail: false };
        let b = Bench { reader, ..Bench::new(Date::new(2024, 3, 20)) };
        b.site.list(1, &[("35572-2024-1", false), ("35572-2023-8", false)]);
        b.site.put(exam_url(SITE, "35572-2024-1"), Answer::Pdf(PDF));
        assert_eq!(b.round().exams, ["35572-2024-1"]);
    }

    #[test]
    fn an_exam_that_cannot_be_divided_is_shown_by_page() {
        let mut b = Bench::new(Date::new(2024, 3, 20));
        b.reader.fail = true;
        b.site.list(1, &[("35572-2024-1", false), ("35572-2023-8", false)]);
        b.site.put(exam_url(SITE, "35572-2024-1"), Answer::Pdf(PDF));
        assert_eq!(b.round().exams.len(), 1);
        assert!(Catalog::new(b.bundle()).question_by_id("35572-2024-1-p4").is_some());
        // A newer version divides it. The same one does not try again.
        b.reader.fail = false;
        assert_eq!(b.round().exams.len(), 0);
        let s = Supplement::at(b.dir.path());
        let mut old = s.load(&small_bundle().taxonomy).remove(0);
        old.made_by = "1.1.9".into();
        s.save(&old).unwrap();
        assert_eq!(b.round().exams, ["35572-2024-1"]);
        assert!(Catalog::new(b.bundle()).question_by_id("35572-2024-1-q2").is_some());
    }
}
