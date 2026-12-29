//! Checks the files under `data/` against each other. For tests and `cargo run -p bagr-core --example validate`.

use std::collections::{HashMap, HashSet};

use crate::data::{Bundle, Moed, Season, question_id};
use crate::geom::{Rect, Segment};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Findings {
    /// Broken references and impossible values.
    pub errors: Vec<String>,
    /// Gaps that are normal while the data is being made.
    pub warnings: Vec<String>,
}

pub fn validate(b: &Bundle) -> Findings {
    let mut f = Findings::default();
    let mut err = |m: String| f.errors.push(m);

    let mut exams = HashMap::new();
    for e in &b.manifest.exams {
        if exams.insert(e.id.as_str(), e).is_some() {
            err(format!("manifest: {} is listed twice", e.id));
        }
        if e.id != format!("{}-{}-{}", e.code, e.year, e.month) {
            err(format!("manifest: id {} does not match its code, year and month", e.id));
        }
        let sitting = match e.month {
            1 => Some((Season::Winter, Moed::A)),
            6 => Some((Season::Summer, Moed::A)),
            8 => Some((Season::Summer, Moed::B)),
            _ => None,
        };
        if sitting != Some((e.season, e.moed)) {
            err(format!("manifest: {}: month, season and moed disagree", e.id));
        }
        if !e.url.starts_with("https://") {
            err(format!("manifest: {}: url is not https", e.id));
        }
        if !is_sha256(&e.sha256) {
            err(format!("manifest: {}: bad sha256", e.id));
        }
    }

    let mut questions = HashMap::new();
    let mut with_questions = HashSet::new();
    for file in &b.questions {
        let at = format!("questions/{}", file.exam_id);
        if !with_questions.insert(file.exam_id.as_str()) {
            err(format!("{at}: more than one file for this exam"));
        }
        let exam = exams.get(file.exam_id.as_str());
        if exam.is_none() {
            err(format!("{at}: exam is not in the manifest"));
        }
        for q in &file.questions {
            if let Some(s) = q.small {
                let all = file.questions.iter().filter(|o| o.number == q.number).count();
                if !(1..=s.of).contains(&s.n) || s.of < 2 || all != s.of as usize {
                    err(format!("{at}: {}: not one of {} small questions", q.id, s.of));
                }
            }
            if q.id != question_id(&file.exam_id, q.number, q.small.map(|s| s.n)) {
                err(format!("{at}: id {} does not match the exam and number {}", q.id, q.number));
            }
            if questions.insert(q.id.as_str(), q).is_some() {
                err(format!("{at}: {} is listed twice", q.id));
            }
            if q.segments.is_empty() {
                err(format!("{at}: {} has no segments", q.id));
            }
            for s in &q.segments {
                if exam.is_some_and(|e| s.page >= e.pages) {
                    err(format!("{at}: {}: page {} does not exist", q.id, s.page));
                }
                if s.column[1] - s.column[0] < 50.0 {
                    err(format!("{at}: {}: impossible column {:?}", q.id, s.column));
                }
                if let Some(r) = std::iter::once(&s.rect).chain(&s.masks).find(|r| !is_area(r)) {
                    err(format!("{at}: {}: empty rectangle {r:?}", q.id));
                }
            }
        }
    }
    for q in questions.values() {
        let Some(same) = &q.same_as else { continue };
        let sitting = |id: &str| id.split_once('-').and_then(|(_, r)| r.rsplit_once('-')).map(|(s, _)| s.to_owned());
        match questions.get(same.as_str()) {
            None => err(format!("{}: same_as {same} does not exist", q.id)),
            Some(c) if c.same_as.is_some() => err(format!("{}: same_as {same} is not canonical", q.id)),
            Some(_) if sitting(same) != sitting(&q.id) => err(format!("{}: same_as {same} is another sitting", q.id)),
            Some(_) => {}
        }
    }

    let topics: HashSet<_> = b.taxonomy.topics.iter().map(|t| t.id.as_str()).collect();
    let contents: HashSet<_> = b.taxonomy.contents.iter().map(|t| t.id.as_str()).collect();
    if topics.len() != b.taxonomy.topics.len() || contents.len() != b.taxonomy.contents.len() {
        err("taxonomy: an id is listed twice".into());
    }
    for c in &b.taxonomy.contents {
        if !b.taxonomy.groups.iter().any(|g| g.id == c.group) {
            err(format!("taxonomy: {}: unknown group {}", c.id, c.group));
        }
    }
    let mut tagged = HashSet::new();
    for file in &b.tags {
        let at = format!("tags/{}", file.exam_id);
        for t in &file.questions {
            if !tagged.insert(t.id.as_str()) {
                err(format!("{at}: {} is tagged twice", t.id));
            }
            if !t.id.starts_with(&format!("{}-q", file.exam_id)) {
                err(format!("{at}: {} belongs to another exam", t.id));
            }
            if !questions.contains_key(t.id.as_str()) {
                err(format!("{at}: question {} does not exist", t.id));
            }
            if t.topics.is_empty() {
                err(format!("{at}: {} has no topic", t.id));
            }
            for x in t.topics.iter().filter(|x| !topics.contains(x.as_str())) {
                err(format!("{at}: {}: unknown topic {x}", t.id));
            }
            for x in t.contents.iter().filter(|x| !contents.contains(x.as_str())) {
                err(format!("{at}: {}: unknown content {x}", t.id));
            }
            if t.summary.trim().is_empty() {
                f.warnings.push(format!("{at}: {} has no summary", t.id));
            }
        }
    }

    let mut solved = HashSet::new();
    for s in &b.solutions.solutions {
        let at = format!("solutions: {}", s.exam_id);
        if !solved.insert(s.exam_id.as_str()) {
            err(format!("{at}: listed twice"));
        }
        if !exams.contains_key(s.exam_id.as_str()) {
            err(format!("{at}: exam is not in the manifest"));
        }
        if !s.url.starts_with("https://") {
            err(format!("{at}: url is not https"));
        }
        if !is_sha256(&s.sha256) {
            err(format!("{at}: bad sha256"));
        }
        let [first, last] = s.show_pages;
        if first > last || last >= s.pages {
            err(format!("{at}: show_pages {:?} of {} pages", s.show_pages, s.pages));
        }
        if s.show_bottom.is_some_and(|y| !y.is_finite() || y <= 0.0) {
            err(format!("{at}: impossible show_bottom"));
        }
        for (n, page) in &s.questions {
            if !(first..=last).contains(page) {
                err(format!("{at}: question {n} starts on page {page}, which is not shown"));
            }
            if with_questions.contains(s.exam_id.as_str())
                && !questions.contains_key(question_id(&s.exam_id, *n, None).as_str())
                && !questions.contains_key(question_id(&s.exam_id, *n, Some(1)).as_str())
            {
                err(format!("{at}: the exam has no question {n}"));
            }
        }
        if !s.parts.keys().eq(s.questions.keys()) {
            err(format!("{at}: parts for {:?}, solutions for {:?}", s.parts.keys(), s.questions.keys()));
        }
        for (n, all) in &s.small {
            let of = questions.get(question_id(&s.exam_id, *n, Some(1)).as_str()).and_then(|q| q.small).map(|s| s.of);
            let known = with_questions.contains(s.exam_id.as_str());
            if !s.parts.contains_key(n) || known && of != Some(all.len() as u32) {
                err(format!("{at}: answers to small questions that question {n} does not have"));
            }
        }
        let small = s.small.iter().flat_map(|(n, all)| all.iter().map(move |p| (n, p)));
        for (n, parts) in s.parts.iter().chain(small) {
            let good = |p: &Segment| {
                let [x0, y0, x1, y1] = p.rect;
                (first..=last).contains(&p.page) && x0 < x1 && y0 < y1 && p.column[0] <= x0 && x1 <= p.column[1]
            };
            if parts.is_empty() || !parts.iter().all(good) {
                err(format!("{at}: impossible part for question {n}"));
            }
        }
        for q in b.questions.iter().filter(|f| f.exam_id == s.exam_id).flat_map(|f| &f.questions) {
            if !s.questions.contains_key(&q.number) {
                f.warnings.push(format!("{at}: no page for question {}", q.number));
            }
        }
    }
    for id in b.solutions.missing.iter().filter(|id| solved.contains(id.as_str())) {
        err(format!("solutions: {id} is both listed and missing"));
    }

    for e in &b.manifest.exams {
        if e.problem.is_none() && !with_questions.contains(e.id.as_str()) {
            f.warnings.push(format!("{}: no questions yet", e.id));
        }
    }
    for q in b.questions.iter().flat_map(|x| &x.questions) {
        let same = q.same_as.as_deref().unwrap_or(&q.id);
        if !tagged.contains(q.id.as_str()) && !tagged.contains(same) {
            f.warnings.push(format!("{}: no tags yet", q.id));
        }
    }
    f.errors.sort();
    f
}

fn is_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit())
}

fn is_area(r: &Rect) -> bool {
    r.iter().all(|v| v.is_finite()) && r[0] < r[2] && r[1] < r[3]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::*;

    #[test]
    fn shipped_data_has_no_errors() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let f = validate(&crate::data::load_dir(&dir).unwrap());
        assert!(f.errors.is_empty(), "{}", f.errors.join("\n"));
    }

    #[test]
    fn good_data() {
        let mut b = small_bundle();
        b.solutions.solutions[0].questions.remove(&5);
        b.solutions.solutions[0].parts.remove(&5);
        let f = validate(&b);
        assert_eq!(f.errors, Vec::<String>::new());
        assert_eq!(f.warnings, ["35007-2005-1: no questions yet", "35582-2023-6-q1: no tags yet"]);
        assert_eq!(validate(&big_bundle(24, 5)).errors, Vec::<String>::new());
    }

    #[test]
    fn bad_references_are_found() {
        let mut b = small_bundle();
        b.manifest.exams[0].month = 6;
        b.questions[0].questions[0].same_as = Some("nope".into());
        b.questions[0].questions[1].segments[0].page = 99;
        b.questions[1].exam_id = "35582-1999-6".into();
        b.tags[0].questions[0].contents.push("elipse".into());
        b.tags[0].questions[1].id = "35007-2006-1-q9".into();
        b.solutions.missing.push("35582-2023-8".into());
        b.solutions.solutions[0].parts.remove(&4);
        let all = validate(&b).errors.join("\n");
        for part in [
            "id 35007-2005-1 does not match",
            "solutions: 35582-2023-8: parts for",
            "month, season and moed disagree",
            "same_as nope does not exist",
            "page 99 does not exist",
            "questions/35582-1999-6: exam is not in the manifest",
            "unknown content elipse",
            "question 35007-2006-1-q9 does not exist",
            "35582-2023-8: question 5 starts on page 5, which is not shown",
            "35582-2023-8: the exam has no question 5",
            "35582-2023-8 is both listed and missing",
        ] {
            assert!(all.contains(part), "{part} missing from\n{all}");
        }
    }
}
