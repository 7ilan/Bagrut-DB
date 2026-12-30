//! Questions like a given one, by what they have in common.

use std::collections::HashMap;

use crate::catalog::QuestionIx;
use crate::library::Library;

impl Library {
    /// The most similar first, each question once, without the question itself.
    pub fn similar(&self, to: QuestionIx, most: usize) -> Vec<QuestionIx> {
        let c = self.catalog();
        let mut common: HashMap<&str, f32> = HashMap::new();
        for i in 0..c.questions().len() {
            for id in self.tags(QuestionIx(i as u32)).contents {
                *common.entry(id).or_default() += 1.0;
            }
        }
        // That two questions both have an ellipse says more than that both have a line.
        let all = c.questions().len() as f32;
        let weight = |id: &String| (all / common.get(id.as_str()).copied().unwrap_or(1.0)).ln();
        let me = self.tags(to);
        let (mine, my_exam) = (c.question(to), c.exam(c.question(to).exam));
        let mut found: Vec<(f32, QuestionIx)> = Vec::new();
        for (i, q) in c.questions().iter().enumerate() {
            let ix = QuestionIx(i as u32);
            let exam = c.exam(q.exam);
            if q.canonical != ix || q.canonical == mine.canonical || !c.is_listed(q.exam) || q.is_page() {
                continue;
            }
            let it = self.tags(ix);
            // Almost the same question in the other paper of the sitting is no news.
            let sitting = (exam.year, exam.month) == (my_exam.year, my_exam.month) && exam.own.is_none();
            if sitting && exam.id != my_exam.id && it.topics == me.topics && it.contents == me.contents {
                continue;
            }
            let shared: f32 = it.contents.iter().filter(|x| me.contents.contains(x)).map(weight).sum();
            let any: f32 = me.contents.iter().chain(it.contents.iter().filter(|x| !me.contents.contains(x))).map(weight).sum();
            let topics = it.topics.iter().filter(|x| me.topics.contains(x)).count();
            if topics == 0 && (shared == 0.0 || !me.topics.is_empty()) {
                continue;
            }
            let mut score = if any > 0.0 { 6.0 * shared / any } else { 0.0 };
            score += if it.topics.first() == me.topics.first() { 2.0 } else { 0.0 } + topics.min(2) as f32 * 0.5;
            score += match (exam.units == my_exam.units, exam.paper == my_exam.paper) {
                (true, true) => 3.6,
                (true, false) => 2.9,
                _ => 0.0,
            };
            if it.difficulty > 0 && me.difficulty > 0 {
                score -= 0.35 * f32::from(it.difficulty.abs_diff(me.difficulty));
            }
            found.push((score, ix));
        }
        // Newer ones first among equals.
        let date = |q: QuestionIx| {
            let e = c.exam(c.question(q).exam);
            (e.year, e.month)
        };
        found.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| date(b.1).cmp(&date(a.1))).then(a.1.0.cmp(&b.1.0)));
        found.into_iter().take(most).map(|(_, q)| q).collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::catalog::Catalog;
    use crate::library::Library;

    #[test]
    fn like_this_one() {
        let l = Library::new(Catalog::embedded(), Default::default());
        let c = l.catalog();
        for id in ["35582-2022-6-q1", "35571-2022-1-q8", "35182-2020-1-q1"] {
            let q = c.question_by_id(id).unwrap();
            let found = l.similar(q, 20);
            assert_eq!(found.len(), 20);
            assert!(found.iter().all(|&f| c.question(f).canonical == f && f != c.question(q).canonical));
            let same = |f: &&_| l.tags(**f).topics.first() == l.tags(q).topics.first();
            assert!(found.iter().filter(same).count() >= 15, "{id}");
            assert!(found[..5].iter().all(|&f| c.exam(c.question(f).exam).units == c.exam(c.question(q).exam).units));
        }
    }
}
