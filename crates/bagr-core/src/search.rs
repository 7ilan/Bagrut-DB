//! Filters, results and the index behind them. Use through [`crate::library::Library::search`].

use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::catalog::{Catalog, ExamIx, QuestionIx, Solved};
use crate::library::LEVELS;
use crate::labels::{Sitting, exam_label, units_label};
use crate::text::{Query, Term, Words, haystack};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YearFilter {
    #[default]
    All,
    /// Both ends included; `None` = open.
    Range {
        from: Option<u16>,
        to: Option<u16>,
    },
    Set(BTreeSet<u16>),
}

impl YearFilter {
    /// Whether it narrows anything down.
    pub fn is_active(&self) -> bool {
        match self {
            YearFilter::All => false,
            YearFilter::Range { from, to } => from.is_some() || to.is_some(),
            YearFilter::Set(s) => !s.is_empty(),
        }
    }
    fn accepts(&self, year: u16) -> bool {
        match self {
            YearFilter::Range { from, to } => from.is_none_or(|f| year >= f) && to.is_none_or(|t| year <= t),
            YearFilter::Set(s) if !s.is_empty() => s.contains(&year),
            _ => true,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Match {
    #[default]
    Any,
    All,
}

/// An empty set does not filter. Values within a group are alternatives; groups all have to agree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    pub units: BTreeSet<u8>,
    pub codes: BTreeSet<String>,
    pub years: YearFilter,
    pub sittings: BTreeSet<Sitting>,
    pub topics: BTreeSet<String>,
    pub contents: BTreeSet<String>,
    /// Whether a question needs one of `contents` or all of them.
    pub contents_match: Match,
    /// 1 (easy) to 5 (hard).
    pub levels: BTreeSet<u8>,
    pub text: String,
    /// Only questions whose cut or tags a person should look at.
    pub needs_review: bool,
    /// Only questions with an official solution, their own exam's or that of an identical question.
    pub has_solution: bool,
    /// Show one of several identical questions. On by default.
    pub hide_duplicates: bool,
}

impl Default for Filter {
    fn default() -> Self {
        Filter {
            units: BTreeSet::new(),
            codes: BTreeSet::new(),
            years: YearFilter::All,
            sittings: BTreeSet::new(),
            topics: BTreeSet::new(),
            contents: BTreeSet::new(),
            contents_match: Match::Any,
            levels: BTreeSet::new(),
            text: String::new(),
            needs_review: false,
            has_solution: false,
            hide_duplicates: true,
        }
    }
}

impl Filter {
    /// Whether anything is narrowed down (hiding duplicates does not count).
    pub fn is_active(&self) -> bool {
        Filter { hide_duplicates: true, text: self.text.trim().to_owned(), ..self.clone() } != Filter::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExamHit {
    pub exam: ExamIx,
    /// Questions that match, identical ones in other papers included.
    pub matched: u32,
    pub total: u32,
}

/// How many results choosing this value would give, with the other filter groups as they are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facet<T> {
    pub value: T,
    pub questions: u32,
    pub exams: u32,
}

/// Every value that exists, those with no results included.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facets {
    pub units: Vec<Facet<u8>>,
    pub codes: Vec<Facet<String>>,
    /// Newest first.
    pub years: Vec<Facet<u16>>,
    pub sittings: Vec<Facet<Sitting>>,
    /// Taxonomy order, as are `contents`.
    pub topics: Vec<Facet<String>>,
    pub contents: Vec<Facet<String>>,
    /// Easy to hard.
    pub levels: Vec<Facet<u8>>,
    pub needs_review: u32,
    pub has_solution: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchResults {
    /// Newest first. Includes exams without question data when no question filter is active.
    pub exams: Vec<ExamHit>,
    pub questions: Vec<QuestionIx>,
    pub facets: Facets,
    /// What was searched for instead of a misspelled text.
    pub corrected: Option<String>,
}

/// Filter groups 0-3 belong to the exam (units, code, year, sitting), 4 is topics, 5 is contents.
const CONTENTS: usize = 5;
const TEXT: u16 = 1 << 6;
const REVIEW: u16 = 1 << 7;
const SOLUTION: u16 = 1 << 8;
const LEVEL: usize = 9;

/// What the index needs to know about a question's current tags.
pub(crate) struct Tagged<'a> {
    pub topics: &'a [String],
    pub contents: &'a [String],
    pub summary: &'a str,
    pub difficulty: u8,
    pub needs_review: bool,
}

#[derive(Debug, Clone, Default)]
struct ExamRow {
    /// Value number in each of the four exam groups: units, code, year, sitting.
    values: [u16; 4],
    text: String,
    hidden: bool,
}

#[derive(Debug, Clone, Default)]
struct QuestionRow {
    topics: Vec<u16>,
    contents: Vec<u16>,
    /// Counted from 0; empty when it is not known.
    level: Option<u16>,
    text: String,
    /// The names of its tags in English.
    english: String,
    needs_review: bool,
    has_solution: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Index {
    units: Vec<u8>,
    codes: Vec<String>,
    years: Vec<u16>,
    topics: HashMap<String, u16>,
    contents: HashMap<String, u16>,
    exams: Vec<ExamRow>,
    questions: Vec<QuestionRow>,
    /// Made for the first search with words, and again after the words changed.
    words: OnceLock<Words>,
}

fn position<T: PartialEq>(list: &[T], v: &T) -> u16 {
    list.iter().position(|x| x == v).unwrap_or_default() as u16
}

fn sorted<T: Ord>(values: impl Iterator<Item = T>) -> Vec<T> {
    values.collect::<BTreeSet<_>>().into_iter().collect()
}

impl Index {
    pub fn new<'a>(c: &'a Catalog, tagged: impl Fn(QuestionIx) -> Tagged<'a>) -> Index {
        let numbered = |ids: Vec<&String>| ids.into_iter().enumerate().map(|(i, s)| (s.clone(), i as u16)).collect();
        let mut years = sorted(c.exams().iter().map(|e| e.year));
        years.reverse();
        let mut index = Index {
            units: sorted(c.exams().iter().map(|e| e.units)),
            codes: sorted(c.exams().iter().map(|e| e.code.clone())),
            years,
            topics: numbered(c.taxonomy().topics.iter().map(|t| &t.id).collect()),
            contents: numbered(c.taxonomy().contents.iter().map(|t| &t.id).collect()),
            exams: Vec::new(),
            questions: vec![QuestionRow::default(); c.questions().len()],
            words: OnceLock::new(),
        };
        for (i, e) in c.exams().iter().enumerate() {
            let sitting = Sitting::of(e);
            let moed = match sitting {
                _ if e.own.is_some() => "מבחנים שהוספתי",
                Sitting::SummerA => "מועד א",
                // What teachers call them.
                Sitting::WinterMissed => "מועד מיוחד, מועד נבצרים",
                Sitting::WinterLate => "מועד מיוחד, חורף מאוחר",
                Sitting::SummerSpecial => "מועד מיוחד, קיץ מיוחד, מועד ג",
                _ => "",
            };
            index.exams.push(ExamRow {
                values: [
                    position(&index.units, &e.units),
                    position(&index.codes, &e.code),
                    position(&index.years, &e.year),
                    position(&Sitting::ALL, &sitting),
                ],
                // "0" + code: the ministry prints codes with a leading zero.
                text: haystack(&[
                    &exam_label(e),
                    moed,
                    &if e.units > 0 { units_label(e.units) } else { String::new() },
                    if e.units > 0 { "יחידות" } else { "" },
                    if e.own.is_none() { "שאלון" } else { "" },
                    &if e.code.is_empty() { String::new() } else { format!("0{}", e.code) },
                    &e.id,
                ]),
                hidden: !c.is_listed(ExamIx(i as u32)),
            });
        }
        for i in 0..c.questions().len() {
            let ix = QuestionIx(i as u32);
            index.update(c, ix, tagged(ix));
        }
        index
    }

    pub fn update(&mut self, c: &Catalog, ix: QuestionIx, t: Tagged<'_>) {
        let slugs = |list: &[String], map: &HashMap<String, u16>| {
            let mut v: Vec<u16> = list.iter().filter_map(|s| map.get(s).copied()).collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        let mut parts = vec![t.summary];
        parts.extend(t.topics.iter().map(|s| c.topic_label(s)));
        parts.extend(t.contents.iter().map(|s| c.content_label(s)));
        self.words.take();
        self.questions[ix.0 as usize] = QuestionRow {
            topics: slugs(t.topics, &self.topics),
            contents: slugs(t.contents, &self.contents),
            level: (1..=LEVELS).contains(&t.difficulty).then(|| u16::from(t.difficulty) - 1),
            text: haystack(&parts),
            english: haystack(&t.topics.iter().chain(t.contents).map(String::as_str).collect::<Vec<_>>()),
            needs_review: t.needs_review,
            has_solution: c.question_solution(ix).is_some(),
        };
    }

    /// Every word there is. The summaries are read as they are written, for showing what was meant.
    fn words<'a>(&self, c: &'a Catalog, tagged: impl Fn(QuestionIx) -> Tagged<'a>) -> &Words {
        self.words.get_or_init(|| {
            let mut words = Words::default();
            // As they are written, before the normalised text of the exams.
            words.add("חורף קיץ מועד מיוחד מאוחר נבצרים שאלון יחידות");
            let tax = c.taxonomy();
            tax.topics.iter().for_each(|t| words.add(&t.he));
            tax.contents.iter().for_each(|t| words.add(&t.he));
            for row in &self.exams {
                words.add(&row.text);
            }
            for (i, row) in self.questions.iter().enumerate() {
                words.add(tagged(QuestionIx(i as u32)).summary);
                words.add(&row.english);
            }
            words
        })
    }

    fn values<'a>(&'a self, exam: usize, q: &'a QuestionRow, group: usize) -> &'a [u16] {
        match group {
            0..4 => &self.exams[exam].values[group..=group],
            4 => &q.topics,
            LEVEL => q.level.as_slice(),
            _ => &q.contents,
        }
    }

    pub fn search<'a>(
        &self,
        c: &'a Catalog,
        f: &Filter,
        tagged: impl Fn(QuestionIx) -> Tagged<'a>,
    ) -> SearchResults {
        let query = match f.text.trim() {
            "" => Query::default(),
            text => Query::parse(text, self.words(c, tagged)),
        };
        // Slugs that are not in the taxonomy can match nothing, but still count as a filter.
        let pick = |set: &BTreeSet<String>, map: &HashMap<String, u16>| -> Vec<u16> {
            set.iter().map(|s| map.get(s).copied().unwrap_or(u16::MAX)).collect()
        };
        let topics = pick(&f.topics, &self.topics);
        let contents = pick(&f.contents, &self.contents);

        // For each question, one bit per filter group that rejects it.
        let mut fail = vec![0u16; self.questions.len()];
        let mut bare = Vec::new();
        let mut in_exam = vec![false; query.terms().len()];
        for (e, row) in self.exams.iter().enumerate() {
            let ix = ExamIx(e as u32);
            let exam = c.exam(ix);
            let exam_fail = u16::from(!f.units.is_empty() && !f.units.contains(&exam.units))
                | u16::from(!f.codes.is_empty() && !f.codes.contains(&exam.code)) << 1
                | u16::from(!f.years.accepts(exam.year)) << 2
                | u16::from(
                    !f.sittings.is_empty()
                        && (exam.own.is_some() || !f.sittings.contains(&Sitting::ALL[row.values[3] as usize])),
                ) << 3;
            for (found, term) in in_exam.iter_mut().zip(query.terms()) {
                *found = term.is_in(&row.text);
            }
            let questions = c.questions_of(ix);
            if questions.len() == 0 && !row.hidden {
                let mut bits = exam_fail;
                bits |= u16::from(!f.levels.is_empty()) << LEVEL;
                bits |= u16::from(!topics.is_empty()) << 4 | u16::from(!contents.is_empty()) << 5;
                if !in_exam.iter().all(|&x| x) {
                    bits |= TEXT;
                }
                if f.needs_review {
                    bits |= REVIEW;
                }
                if f.has_solution && c.solved(ix) == Solved::No {
                    bits |= SOLUTION;
                }
                bare.push((e, bits));
            }
            for q in questions {
                let row = &self.questions[q.0 as usize];
                let mut bits = exam_fail;
                if !topics.is_empty() && !topics.iter().any(|t| row.topics.contains(t)) {
                    bits |= 1 << 4;
                }
                if !f.levels.is_empty() && !row.level.is_some_and(|l| f.levels.contains(&(l as u8 + 1))) {
                    bits |= 1 << LEVEL;
                }
                let has = |t: &u16| row.contents.contains(t);
                let ok = match f.contents_match {
                    _ if contents.is_empty() => true,
                    Match::Any => contents.iter().any(has),
                    Match::All => contents.iter().all(has),
                };
                if !ok {
                    bits |= 1 << CONTENTS;
                }
                if !query.is_empty() {
                    let number = c.question(q).number;
                    let here = |t: &Term| match t {
                        Term::Number(n) => *n == number,
                        t => t.is_in(&row.text) || t.is_in(&row.english),
                    };
                    if !query.terms().iter().zip(&in_exam).all(|(t, &e)| e || here(t)) {
                        bits |= TEXT;
                    }
                }
                if f.needs_review && !row.needs_review {
                    bits |= REVIEW;
                }
                if f.has_solution && !row.has_solution {
                    bits |= SOLUTION;
                }
                fail[q.0 as usize] = bits;
            }
        }

        // Of several identical questions, the first one that matches stands for the rest.
        let shadowed = |q: QuestionIx, matches: &dyn Fn(usize) -> bool| {
            f.hide_duplicates
                && c.question(q).canonical != q
                && c.twins(q).iter().take_while(|&&t| t != q).any(|t| matches(t.0 as usize))
        };

        let mut results = SearchResults { corrected: query.corrected.clone(), ..Default::default() };
        let mut matched = vec![0u32; self.exams.len()];
        // Small questions count as the one question that they make.
        let mut last = (None, 0);
        let mut counted = [last; 2];
        for (i, q) in c.questions().iter().enumerate() {
            if fail[i] == 0 {
                let this = (Some(q.exam), q.number);
                matched[q.exam.0 as usize] += u32::from(this != last);
                last = this;
                if !shadowed(QuestionIx(i as u32), &|t| fail[t] == 0) {
                    results.questions.push(QuestionIx(i as u32));
                }
            }
            for ((bit, has, total), counted) in [
                (REVIEW, (|r| r.needs_review) as fn(&QuestionRow) -> bool, &mut results.facets.needs_review),
                (SOLUTION, |r| r.has_solution, &mut results.facets.has_solution),
            ]
            .into_iter()
            .zip(&mut counted)
            {
                let matches = |t: usize| fail[t] & !bit == 0 && has(&self.questions[t]);
                let this = (Some(q.exam), q.number);
                if *counted != this && matches(i) && !shadowed(QuestionIx(i as u32), &matches) {
                    *total += 1;
                    *counted = this;
                }
            }
        }
        let mut listed: Vec<bool> = matched.iter().map(|&m| m > 0).collect();
        for &(e, bits) in &bare {
            listed[e] = bits == 0;
        }
        for (e, _) in listed.iter().enumerate().filter(|(_, l)| **l) {
            let exam = ExamIx(e as u32);
            results.exams.push(ExamHit { exam, matched: matched[e], total: c.question_count(exam) as u32 });
        }

        let count = |group: usize, len: usize| -> Vec<(u32, u32)> {
            // Under "all of", adding a content narrows the current selection instead of widening it.
            let ignore = if group == CONTENTS && f.contents_match == Match::All { 0 } else { 1u16 << group };
            let mut counts = vec![(0u32, 0u32); len];
            let mut last_exam = vec![usize::MAX; len];
            // Small questions of one question count once, as in the results.
            let mut counted = vec![(usize::MAX, 0); len];
            for (i, q) in c.questions().iter().enumerate() {
                if fail[i] & !ignore != 0 {
                    continue;
                }
                let exam = q.exam.0 as usize;
                for &v in self.values(exam, &self.questions[i], group) {
                    let slot = v as usize;
                    if last_exam[slot] != exam {
                        last_exam[slot] = exam;
                        counts[slot].1 += 1;
                    }
                    let matches = |t: usize| {
                        let e = c.questions()[t].exam.0 as usize;
                        fail[t] & !ignore == 0 && self.values(e, &self.questions[t], group).contains(&v)
                    };
                    if counted[slot] != (exam, q.number) && !shadowed(QuestionIx(i as u32), &matches) {
                        counted[slot] = (exam, q.number);
                        counts[slot].0 += 1;
                    }
                }
            }
            if group < 4 {
                for &(e, bits) in &bare {
                    if bits & !ignore == 0 {
                        counts[self.exams[e].values[group] as usize].1 += 1;
                    }
                }
            }
            counts
        };
        fn facets<T>(values: impl Iterator<Item = T>, counts: Vec<(u32, u32)>) -> Vec<Facet<T>> {
            values.zip(counts).map(|(value, (questions, exams))| Facet { value, questions, exams }).collect()
        }
        let tax = c.taxonomy();
        let r = &mut results.facets;
        r.units = facets(self.units.iter().copied(), count(0, self.units.len()));
        r.codes = facets(self.codes.iter().cloned(), count(1, self.codes.len()));
        r.years = facets(self.years.iter().copied(), count(2, self.years.len()));
        r.sittings = facets(Sitting::ALL.into_iter(), count(3, Sitting::ALL.len()));
        r.topics = facets(tax.topics.iter().map(|t| t.id.clone()), count(4, tax.topics.len()));
        r.contents = facets(tax.contents.iter().map(|t| t.id.clone()), count(CONTENTS, tax.contents.len()));
        r.levels = facets(1..=LEVELS, count(LEVEL, LEVELS.into()));
        results
    }
}
