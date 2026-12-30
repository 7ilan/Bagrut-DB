//! New tests laid out like a real exam: its chapters, and its instructions.

use crate::catalog::{Catalog, ExamIx};
use crate::data::Exam;
use crate::editor::SheetDoc;
use crate::instructions::Rule;
use crate::sheet::Item;

/// Papers that are held now, in the order of the table, with what their instructions say: how many questions are
/// answered (0 = any number, up to 100 points) and the points of each.
const RULES: [(&str, u32, Option<u32>); 14] = [
    ("35571", 5, Some(22)),
    ("35572", 3, None),
    ("35581", 5, Some(22)),
    ("35582", 3, None),
    ("35471", 5, Some(22)),
    ("35472", 3, None),
    ("35481", 5, Some(22)),
    ("35482", 3, None),
    ("35172", 0, Some(23)),
    ("35371", 0, Some(25)),
    ("35372", 4, Some(27)),
    ("35182", 0, Some(28)),
    ("35381", 0, Some(30)),
    ("35382", 4, Some(29)),
];

#[derive(Debug, Clone, PartialEq)]
pub struct Template {
    pub code: String,
    pub units: u8,
    /// The headings, and how many questions each has.
    pub chapters: Vec<(String, u32)>,
    pub rule: Rule,
}

/// One for every paper of which the archive has an exam with chapters; the newest one decides.
pub fn templates(catalog: &Catalog) -> Vec<Template> {
    RULES.iter().filter_map(|&(code, answers, points)| of(catalog, code, answers, points)).collect()
}

fn of(catalog: &Catalog, code: &str, answers: u32, points: Option<u32>) -> Option<Template> {
    let when = |e: &Exam| (e.year, e.month);
    let exams = (0..catalog.exams().len() as u32).map(ExamIx).filter(|&ix| catalog.exam(ix).code == code && catalog.exam(ix).own.is_none());
    let newest = exams.max_by_key(|&ix| when(catalog.exam(ix)))?;
    let mut chapters: Vec<(String, u32)> = Vec::new();
    let mut last = None;
    for ix in catalog.questions_of(newest) {
        let q = catalog.question(ix);
        if last == Some(q.number) {
            // Another small question of the same one.
            continue;
        }
        last = Some(q.number);
        let title = q.chapter_title.clone()?;
        match chapters.last_mut() {
            Some((t, n)) if *t == title => *n += 1,
            _ => chapters.push((title, 1)),
        }
    }
    let of = chapters.iter().map(|c| c.1).sum();
    let rule = Rule { answers, points, each_chapter: false, of };
    (!chapters.is_empty()).then(|| Template { code: code.into(), units: catalog.exam(newest).units, chapters, rule })
}

impl Template {
    pub fn sheet(&self) -> SheetDoc {
        let mut doc = SheetDoc::new(self.units, &self.code);
        let chapter = |((text, _), uid): (&(String, u32), u64)| Item::Chapter { uid, text: text.clone() };
        doc.sheet.items = self.chapters.iter().zip(1..).map(chapter).collect();
        doc.template = Some(self.code.clone());
        doc.sheet.rule = Some(self.rule.clone());
        doc.sheet.write_instructions();
        doc
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_paper_that_is_held_now() {
        let catalog = Catalog::embedded();
        let all = templates(&catalog);
        assert_eq!(all.len(), RULES.len());
        let of = |code: &str| all.iter().find(|t| t.code == code).unwrap();
        let shape = |code| of(code).chapters.iter().map(|c| c.1).collect::<Vec<_>>();
        assert_eq!((shape("35571"), shape("35572"), shape("35371")), (vec![1, 2, 2, 3], vec![3, 2], vec![2, 2, 2]));
        let doc = of("35571").sheet();
        assert_eq!(doc.sheet.items.len(), 4);
        assert!(matches!(&doc.sheet.items[0], Item::Chapter { text, .. } if text == "פרק ראשון – שאלות קצרות"));
        assert_eq!(doc.sheet.instructions, "ענו על __חמש__ מן השאלות 1–8 (לכל שאלה – 22 נקודות).");
        let lib = crate::library::Library::new(catalog, Default::default());
        let mut e = crate::editor::SheetEditor::new(doc.clone());
        let mut place = |id: &str| {
            let q = lib.catalog().question_by_id(id).unwrap();
            let uid = e.add_question(&lib, q, Default::default()).unwrap().uid;
            let at = e.index_of(uid).unwrap();
            e.sheet().items[..at].iter().filter(|i| matches!(i, Item::Chapter { .. })).count()
        };
        // The first chapter of 581 is the second one here.
        assert_eq!((place("35581-2022-6-q1"), place("35581-2022-6-q8"), place("35571-2024-6-q1-1")), (2, 4, 1));
        assert_eq!(doc.sheet.subtitle, "5 יחידות לימוד, שאלון 35571");
    }
}
