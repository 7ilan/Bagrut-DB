//! A test put together by the program: as many questions as asked for, spread over the chapters of a real paper, over
//! its topics and over the scale of difficulty.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::catalog::{Catalog, ExamIx, QuestionIx};
use crate::editor::{Placement, SheetDoc, SheetEditor, is_of_small};
use crate::library::Library;
use crate::sheet::Item;
use crate::template::templates;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Wish {
    /// `35571`, one of [`templates`].
    pub code: String,
    pub count: u32,
    /// Empty = any.
    pub topics: BTreeSet<String>,
    /// 1 to 5; empty = any.
    pub levels: BTreeSet<u8>,
    pub with_solution: bool,
    /// Ids of questions to take only when there are not enough others.
    pub avoid: HashSet<String>,
    /// Another number, another test.
    pub seed: u64,
}

/// Exams from before are of another syllabus. They are looked at only when there is too little else.
const RECENT: u16 = 2015;
/// Small questions in the chapter that has them.
const SMALL: usize = 5;

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

/// The topics of a paper by the chapter in which they usually are, counted from 0.
struct Shape {
    of_topic: BTreeMap<String, usize>,
    /// The chapter of small questions.
    small: Option<usize>,
}

impl Shape {
    fn new(lib: &Library, code: &str, chapters: &[(String, u32)]) -> Shape {
        let c = lib.catalog();
        let mut seen: BTreeMap<(String, usize), u32> = BTreeMap::new();
        for q in exams(c).filter(|&e| c.exam(e).code == code).flat_map(|e| c.questions_of(e)) {
            let question = c.question(q);
            let chapter = chapters.iter().position(|ch| Some(&ch.0) == question.chapter_title.as_ref());
            if let (Some(ch), Some(t), None) = (chapter, lib.tags(q).topics.first(), question.small) {
                *seen.entry((t.clone(), ch)).or_default() += 1;
            }
        }
        let mut best: BTreeMap<String, (u32, usize)> = BTreeMap::new();
        for ((topic, ch), n) in seen {
            let b = best.entry(topic).or_insert((0, ch));
            if n > b.0 {
                *b = (n, ch);
            }
        }
        let of_topic = best.into_iter().map(|(t, (_, ch))| (t, ch)).collect();
        Shape { of_topic, small: chapters.iter().position(|ch| is_of_small(&ch.0)) }
    }
}

fn exams(c: &Catalog) -> impl Iterator<Item = ExamIx> {
    (0..c.exams().len() as u32).map(ExamIx).filter(|&e| c.is_listed(e) && c.exam(e).own.is_none())
}

/// The topics that questions of this paper are about, the most frequent first.
pub fn topics(lib: &Library, code: &str) -> Vec<String> {
    let c = lib.catalog();
    let mut count: BTreeMap<&String, u32> = BTreeMap::new();
    for q in exams(c).filter(|&e| c.exam(e).code == code).flat_map(|e| c.questions_of(e)) {
        if let Some(t) = lib.tags(q).topics.first() {
            *count.entry(t).or_default() += 1;
        }
    }
    let mut all: Vec<_> = count.into_iter().collect();
    all.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    all.into_iter().map(|(t, _)| t.clone()).collect()
}

/// The questions that fit, by chapter.
fn candidates(lib: &Library, wish: &Wish, shape: &Shape, chapters: usize, from: u16) -> Vec<Vec<QuestionIx>> {
    let c = lib.catalog();
    let mut out = vec![Vec::new(); chapters];
    let Some(like) = exams(c).map(|e| c.exam(e)).find(|e| e.code == wish.code) else { return out };
    let mut taken = HashSet::new();
    let same = |&e: &ExamIx| (c.exam(e).units, c.exam(e).paper) == (like.units, like.paper) && c.exam(e).year >= from;
    for q in exams(c).filter(same).flat_map(|e| c.questions_of(e)) {
        let question = c.question(q);
        let tags = lib.tags(q);
        let Some(topic) = tags.topics.first() else { continue };
        let chapter = match question.small {
            Some(_) => shape.small,
            None => shape.of_topic.get(topic).copied(),
        };
        let fits = (wish.topics.is_empty() || wish.topics.contains(topic))
            && (wish.levels.is_empty() || wish.levels.contains(&tags.difficulty))
            && (!wish.with_solution || c.question_solution(q).is_some())
            && !question.is_page();
        if let Some(ch) = chapter.filter(|_| fits && taken.insert(question.canonical)) {
            out[ch].push(q);
        }
    }
    out
}

/// How many questions each chapter gets: as in the real exam, but no more than there are.
fn share(real: &[u32], there: &[u32], count: u32) -> Vec<u32> {
    let mut out = vec![0; real.len()];
    for _ in 0..count {
        let room = (0..real.len()).filter(|&i| out[i] < there[i]);
        // The one that is furthest behind its share; the first among equals.
        let behind = |i: usize| (out[i] as f32 + 0.5) / real[i].max(1) as f32;
        let Some(i) = room.min_by(|&a, &b| behind(a).total_cmp(&behind(b))) else { break };
        out[i] += 1;
    }
    out
}

/// The test, with fewer questions than asked for if there are no more. `None` if there is none, or no such paper.
pub fn compose(lib: &Library, wish: &Wish) -> Option<SheetDoc> {
    let c = lib.catalog();
    let template = templates(c).into_iter().find(|t| t.code == wish.code)?;
    let shape = Shape::new(lib, &wish.code, &template.chapters);
    let chapters = template.chapters.len();
    let there = |pool: &[Vec<QuestionIx>]| -> Vec<u32> {
        // The small questions make one question.
        pool.iter().enumerate().map(|(i, p)| if shape.small == Some(i) { p.len().min(1) as u32 } else { p.len() as u32 }).collect()
    };
    let fresh = |pool: &[Vec<QuestionIx>]| -> Vec<Vec<QuestionIx>> {
        let is_fresh = |q: &&QuestionIx| {
            let twins = c.twins(**q);
            !wish.avoid.contains(&c.question(**q).id) && !twins.iter().any(|t| wish.avoid.contains(&c.question(*t).id))
        };
        pool.iter().map(|p| p.iter().filter(is_fresh).copied().collect()).collect()
    };
    let real: Vec<u32> = template.chapters.iter().map(|ch| ch.1).collect();
    let enough = |pool: &[Vec<QuestionIx>]| there(pool).iter().sum::<u32>() >= wish.count.saturating_mul(2);
    let mut pool = candidates(lib, wish, &shape, chapters, RECENT);
    if !enough(&fresh(&pool)) {
        pool = candidates(lib, wish, &shape, chapters, 0);
    }
    let unused = fresh(&pool);
    let shares = share(&real, &there(&pool), wish.count);

    let mut random = Random(wish.seed);
    let mut topics: BTreeMap<&str, u32> = BTreeMap::new();
    let mut contents: BTreeMap<&str, u32> = BTreeMap::new();
    let mut levels: BTreeMap<u8, u32> = BTreeMap::new();
    let mut chosen: Vec<Vec<QuestionIx>> = Vec::new();
    for (ch, &n) in shares.iter().enumerate() {
        let small = shape.small == Some(ch);
        let n = if small { n as usize * SMALL } else { n as usize };
        let mut mine: Vec<QuestionIx> = Vec::new();
        while mine.len() < n {
            let left = |from: &[QuestionIx]| from.iter().filter(|q| !mine.contains(q)).copied().collect::<Vec<_>>();
            let from = Some(left(&unused[ch])).filter(|l| !l.is_empty()).unwrap_or_else(|| left(&pool[ch]));
            // Not a topic twice before all were there, nor the same things in two questions, nor all of one difficulty.
            let best = from.into_iter().min_by_key(|&q| {
                let t = lib.tags(q);
                let topic = t.topics.first().and_then(|t| topics.get(t.as_str())).copied().unwrap_or(0);
                let known: u32 = t.contents.iter().filter_map(|x| contents.get(x.as_str())).sum();
                let level = levels.get(&t.difficulty).copied().unwrap_or(0);
                (topic, known.min(3) + level, random.next())
            });
            let Some(q) = best else { break };
            let t = lib.tags(q);
            t.topics.first().map(|t| *topics.entry(t).or_default() += 1);
            t.contents.iter().for_each(|x| *contents.entry(x).or_default() += 1);
            *levels.entry(t.difficulty).or_default() += 1;
            mine.push(q);
        }
        if small {
            // The easy ones first.
            mine.sort_by_key(|&q| lib.tags(q).difficulty);
        } else {
            // In the order in which exams have such questions.
            mine.sort_by_key(|&q| (c.question(q).number, q.0));
        }
        chosen.push(mine);
    }
    let count = shares.iter().sum::<u32>();
    if count == 0 {
        return None;
    }

    let mut doc = template.sheet();
    let is_empty = |i: &Item| matches!(i, Item::Chapter { text, .. } if template.chapters.iter().zip(&chosen).any(|(c, q)| c.0 == *text && q.is_empty()));
    doc.sheet.items.retain(|i| !is_empty(i));
    let all = real.iter().sum::<u32>();
    if let Some(rule) = doc.sheet.rule.as_mut().filter(|_| count != all) {
        rule.answers = match rule.answers {
            0 => count,
            n => ((count * n) as f32 / all as f32).round().clamp(1.0, count as f32) as u32,
        };
        (rule.points, rule.of) = (None, count);
    }
    let mut editor = SheetEditor::new(doc);
    let mut at = 0;
    for mine in chosen.into_iter().filter(|m| !m.is_empty()) {
        at += 1;
        for q in mine {
            let before = editor.sheet().items.len();
            // A small one goes to those that are there.
            editor.add_question_anyway(lib, q, Placement::At(at));
            at += editor.sheet().items.len() - before;
        }
    }
    let small = editor.sheet().items.iter().find_map(|i| match i {
        Item::Small { uid, parts, .. } if parts.len() > 2 => Some((*uid, parts.len() as u32)),
        _ => None,
    });
    if let Some((uid, n)) = small {
        // Four of five, as in the exams.
        editor.set_choose(uid, Some(n - 1));
    }
    Some(editor.doc().clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lib() -> Library {
        Library::new(Catalog::embedded(), Default::default())
    }
    fn questions(lib: &Library, doc: &SheetDoc) -> Vec<QuestionIx> {
        doc.sheet.question_ids().map(|id| lib.catalog().question_by_id(&id).unwrap()).collect()
    }

    #[test]
    fn like_every_paper() {
        let lib = lib();
        for t in templates(lib.catalog()) {
            let all = t.chapters.iter().map(|c| c.1).sum();
            for count in [1, 4, all, 12] {
                let wish = Wish { code: t.code.clone(), count, seed: u64::from(count), ..Default::default() };
                let doc = compose(&lib, &wish).unwrap();
                assert_eq!(doc.sheet.question_count() as u32, count, "{} {count}", t.code);
                let numbers: Vec<_> = doc.sheet.items.iter().filter_map(Item::number).collect();
                assert_eq!(numbers, (1..=count).collect::<Vec<_>>(), "{}", t.code);
                let qs = questions(&lib, &doc);
                let once: HashSet<_> = qs.iter().map(|&q| lib.catalog().question(q).canonical).collect();
                assert_eq!(once.len(), qs.len());
                // No heading without a question under it.
                let is_heading = |i: &Item| matches!(i, Item::Chapter { .. });
                assert!(doc.sheet.items.windows(2).all(|w| !is_heading(&w[0]) || !is_heading(&w[1])));
                assert!(!is_heading(doc.sheet.items.last().unwrap()));
                if count == all {
                    assert_eq!(doc.sheet.instructions, t.sheet().sheet.instructions);
                }
            }
        }
    }

    #[test]
    fn what_was_asked_for() {
        let lib = lib();
        let topic = topics(&lib, "35582").remove(0);
        let mut wish = Wish {
            code: "35582".into(),
            count: 3,
            topics: [topic.clone()].into(),
            levels: [4, 5].into(),
            with_solution: true,
            ..Default::default()
        };
        let one = compose(&lib, &wish).unwrap();
        assert_eq!(compose(&lib, &wish).unwrap().sheet.items, one.sheet.items, "the same number, the same test");
        for q in questions(&lib, &one) {
            assert_eq!(lib.tags(q).topics[0], topic);
            assert!(lib.tags(q).difficulty >= 4 && lib.catalog().question_solution(q).is_some());
        }
        wish.avoid = one.sheet.question_ids().collect();
        let other = compose(&lib, &wish).unwrap();
        assert!(other.sheet.question_ids().all(|id| !wish.avoid.contains(&id)));
        // All of them were used: then they are taken again.
        let all = (0..lib.catalog().questions().len()).map(|i| lib.catalog().question(QuestionIx(i as u32)).id.clone());
        wish.avoid = all.collect();
        assert_eq!(compose(&lib, &wish).unwrap().sheet.question_count(), 3);
        assert!(compose(&lib, &Wish { code: "1".into(), ..wish.clone() }).is_none());
        assert!(compose(&lib, &Wish { topics: ["nothing".into()].into(), ..wish }).is_none());
    }

    #[test]
    fn many_topics() {
        let lib = lib();
        let wish = Wish { code: "35571".into(), count: 8, seed: 3, ..Default::default() };
        let doc = compose(&lib, &wish).unwrap();
        let topics: HashSet<_> = questions(&lib, &doc).iter().map(|&q| lib.tags(q).topics[0].clone()).collect();
        assert!(topics.len() >= 5, "{topics:?}");
        assert!(matches!(&doc.sheet.items[1], Item::Small { parts, choose: Some(4), .. } if parts.len() == 5));
    }
}
