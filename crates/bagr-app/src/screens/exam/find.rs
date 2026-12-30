//! What in a question is what the user searched for, and which tags fit what is being typed.

use bagr_core::catalog::{Catalog, ExamIx, QuestionIx};
use bagr_core::labels::{exam_label, units_label};
use bagr_core::library::Library;
use bagr_core::search::{Filter, SearchResults};
use bagr_core::text::normalize;

/// The words of a search that are about questions of this exam. Those that name the exam itself are left out: `קיץ 2008`
/// asks for a sitting, although `קיץ` is also in `נקודות קיצון`.
pub fn words_about_questions(c: &Catalog, exam: ExamIx, text: &str) -> Vec<String> {
    let e = c.exam(exam);
    let name = normalize(&format!("{} 0{} {}", exam_label(e), e.code, units_label(e.units)));
    words(text).into_iter().filter(|w| !contains(&name, w)).collect()
}

fn words(text: &str) -> Vec<String> {
    normalize(text).split(' ').filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

/// One letter counts only at the start of a word, as in the search itself.
fn contains(text: &str, word: &str) -> bool {
    if word.chars().count() > 1 { text.contains(word) } else { text.split(' ').any(|w| w.starts_with(word)) }
}

/// Whether a tag is one of those that were searched for.
pub fn tag_matches(chosen: bool, label: &str, words: &[String]) -> bool {
    let label = normalize(label);
    chosen || words.iter().any(|w| contains(&label, w))
}

/// Whether to mark this question. A search only for years or papers says nothing about one question over another, so
/// then none is marked.
pub fn question_matches(lib: &Library, filter: &Filter, results: &SearchResults, q: QuestionIx) -> bool {
    let c = lib.catalog();
    let found = |q: &QuestionIx| results.questions.contains(q);
    // A twin may be hidden behind its counterpart.
    if !found(&q) && !c.twins(q).iter().any(found) {
        return false;
    }
    if !filter.topics.is_empty() || !filter.contents.is_empty() || !filter.levels.is_empty() || filter.needs_review {
        return true;
    }
    let tags = lib.tags(q);
    let topics = tags.topics.iter().map(|t| c.topic_label(t));
    let contents = tags.contents.iter().map(|t| c.content_label(t));
    let texts: Vec<_> = topics.chain(contents).chain([tags.summary]).map(normalize).collect();
    words_about_questions(c, c.question(q).exam, &filter.text).iter().any(|w| texts.iter().any(|t| contains(t, w)))
}

const MOST: usize = 6;

/// Tags from the taxonomy for what is typed, best first, without those that the question has.
pub fn suggest(c: &Catalog, topic: bool, typed: &str, has: &dyn Fn(&str) -> bool) -> Vec<(String, String)> {
    let words = words(typed);
    let Some(first) = words.first() else { return Vec::new() };
    let t = c.taxonomy();
    let all: Vec<(&str, &str)> = if topic {
        t.topics.iter().map(|l| (&*l.id, &*l.he)).collect()
    } else {
        t.contents.iter().map(|l| (&*l.id, &*l.he)).collect()
    };
    let mut fit: Vec<_> = all
        .into_iter()
        .filter(|(id, _)| !has(id))
        .map(|(id, he)| (normalize(he), id, he))
        .filter(|(n, ..)| words.iter().all(|w| contains(n, w)))
        .collect();
    // What was typed in full, then what begins with it, then a word that does, then the rest; otherwise as in the taxonomy.
    let whole = words.join(" ");
    fit.sort_by_key(|(n, ..)| {
        (*n != whole, !n.starts_with(&whole), !n.split(' ').any(|w| w.starts_with(first.as_str())))
    });
    fit.into_iter().take(MOST).map(|(_, id, he)| (id.to_owned(), he.to_owned())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bagr_core::library::TagOverlay;

    fn search(f: &Filter, exam: &str) -> Vec<u32> {
        let lib = Library::new(Catalog::embedded(), TagOverlay::default());
        let r = lib.search(f);
        let c = lib.catalog();
        let all = c.questions_of(c.exam_by_id(exam).unwrap());
        all.filter(|&q| question_matches(&lib, f, &r, q)).map(|q| c.question(q).number).collect()
    }

    #[test]
    fn marks_what_was_asked_for() {
        let text = |t: &str| Filter { text: t.into(), hide_duplicates: false, ..Default::default() };
        assert_eq!(search(&text("אליפסה"), "35007-2008-6"), [1, 2]);
        // Both twins, also when the search hides one of them.
        for hide_duplicates in [false, true] {
            let f = Filter { contents: ["ellipse".to_owned()].into(), hide_duplicates, ..Default::default() };
            assert_eq!(search(&f, "35582-2023-8"), [1]);
            assert_eq!(search(&f, "35572-2023-8"), [1]);
        }
        assert!(search(&text(""), "35007-2008-6").is_empty());
        assert!(search(&text("קיץ 2008"), "35007-2008-6").is_empty(), "that is every question of the exam");
        assert_eq!(search(&text("קיץ 2008 אליפסה"), "35007-2008-6"), [1, 2]);
    }

    #[test]
    fn tags() {
        assert!(tag_matches(false, "אליפסה", &words("אליפס מעגל")));
        assert!(!tag_matches(false, "אליפסה", &words("ל")));
        assert!(!tag_matches(false, "אליפסה", &words("")));
        assert!(tag_matches(true, "אליפסה", &[]));
    }

    #[test]
    fn suggestions() {
        let c = Catalog::embedded();
        let ids = |topic, typed: &str, has: &str| -> Vec<String> {
            suggest(&c, topic, typed, &|t| t == has).into_iter().map(|(id, _)| id).collect()
        };
        assert_eq!(ids(false, "אליפס", ""), ["ellipse"]);
        assert!(ids(false, "אליפס", "ellipse").is_empty());
        assert!(ids(false, " ", "").is_empty() && ids(false, "אין כזה", "").is_empty());
        assert_eq!(ids(true, "וקט", ""), ["vectors"]);
        let many = ids(false, "מ", "");
        assert_eq!(many.len(), MOST);
        assert_eq!(ids(false, "מעגל", "")[0], "circle");
    }
}
