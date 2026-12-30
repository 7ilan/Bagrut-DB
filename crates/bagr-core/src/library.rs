//! The catalog together with the user's own tag edits, kept searchable.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::catalog::{Catalog, Confidence, QuestionIx};
use crate::labels;
use crate::search::{Filter, Index, SearchResults, Tagged};

/// How many steps the scale of difficulty has.
pub const LEVELS: u8 = 5;

/// The user's replacement for some of a question's shipped tags. `None` = as shipped.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TagEdit {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub topics: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contents: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub difficulty: Option<u8>,
    /// The user looked at doubtful tags and found them right.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub confirmed: bool,
}

/// All tag edits, by question id. Edits to questions this build does not know are kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TagOverlay {
    pub schema: u32,
    pub edits: BTreeMap<String, TagEdit>,
}

impl Default for TagOverlay {
    fn default() -> Self {
        TagOverlay { schema: 1, edits: BTreeMap::new() }
    }
}

/// A question's tags with the user's edits applied.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EffectiveTags<'a> {
    /// The first is the primary topic.
    pub topics: &'a [String],
    pub contents: &'a [String],
    pub summary: &'a str,
    /// 1 (easy) to 5 (hard), 0 = not known.
    pub difficulty: u8,
    pub edited: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewReason {
    /// The cut is doubtful, in the cutter's words.
    Cut(String),
    /// The shipped tags are doubtful, with the note explaining why. Goes away once the user edits the tags.
    Tags(String),
    Untagged,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownTag(pub String);

impl std::fmt::Display for UnknownTag {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unknown tag {:?}", self.0)
    }
}
impl std::error::Error for UnknownTag {}

#[derive(Debug, Clone)]
pub struct Library {
    catalog: Catalog,
    overlay: TagOverlay,
    index: Index,
}

impl Library {
    pub fn new(catalog: Catalog, overlay: TagOverlay) -> Library {
        let index = Index::new(&catalog, |q| tagged(&catalog, &overlay, q));
        Library { catalog, overlay, index }
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }
    /// To be saved after an edit; see [`crate::state::Store::save_tag_edits`].
    pub fn overlay(&self) -> &TagOverlay {
        &self.overlay
    }
    pub fn set_overlay(&mut self, overlay: TagOverlay) {
        let catalog = std::mem::take(&mut self.catalog);
        *self = Library::new(catalog, overlay);
    }
    pub fn search(&self, filter: &Filter) -> SearchResults {
        self.index.search(&self.catalog, filter, |q| tagged(&self.catalog, &self.overlay, q))
    }
    pub fn tags(&self, q: QuestionIx) -> EffectiveTags<'_> {
        effective(&self.catalog, &self.overlay, q)
    }
    pub fn review_reasons(&self, q: QuestionIx) -> Vec<ReviewReason> {
        let question = self.catalog.question(q);
        let mut out: Vec<_> = question.review.iter().cloned().map(ReviewReason::Cut).collect();
        if tagged(&self.catalog, &self.overlay, q).needs_review {
            match &question.tags {
                None => out.push(ReviewReason::Untagged),
                Some(t) if t.confidence == Confidence::Low => out.push(ReviewReason::Tags(t.note.clone())),
                Some(_) => {}
            }
        }
        out
    }
    /// Label of the primary topic; empty when there is none.
    pub fn default_title(&self, q: QuestionIx) -> String {
        self.tags(q).topics.first().map(|t| self.catalog.topic_label(t).to_owned()).unwrap_or_default()
    }
    /// `קיץ 2023, מועד ב, שאלון 35582, שאלה 3`
    pub fn source_label(&self, q: QuestionIx) -> String {
        let question = self.catalog.question(q);
        let label = labels::source_label(self.catalog.exam(question.exam), question.number, question.small);
        if question.is_page() { label.replace("שאלה", "עמוד") } else { label }
    }

    /// Edits apply to every identical copy of the question.
    pub fn set_topics(&mut self, q: QuestionIx, topics: Vec<String>) -> Result<(), UnknownTag> {
        let known = &self.catalog.taxonomy().topics;
        if let Some(bad) = topics.iter().find(|t| !known.iter().any(|k| k.id == **t)) {
            return Err(UnknownTag(bad.clone()));
        }
        self.edit(q, |e| e.topics = Some(topics));
        Ok(())
    }
    pub fn set_contents(&mut self, q: QuestionIx, contents: Vec<String>) -> Result<(), UnknownTag> {
        let known = &self.catalog.taxonomy().contents;
        if let Some(bad) = contents.iter().find(|t| !known.iter().any(|k| k.id == **t)) {
            return Err(UnknownTag(bad.clone()));
        }
        self.edit(q, |e| e.contents = Some(contents));
        Ok(())
    }
    pub fn set_summary(&mut self, q: QuestionIx, summary: String) {
        self.edit(q, |e| e.summary = Some(summary));
    }
    /// 1 (easy) to 5 (hard).
    pub fn set_difficulty(&mut self, q: QuestionIx, level: u8) {
        self.edit(q, |e| e.difficulty = Some(level.clamp(1, LEVELS)));
    }
    /// The tags are right as they are: they are no longer doubtful.
    pub fn confirm_tags(&mut self, q: QuestionIx) {
        self.edit(q, |e| e.confirmed = true);
    }
    /// Back to the shipped tags.
    pub fn revert_tags(&mut self, q: QuestionIx) {
        self.edit(q, |e| *e = TagEdit::default());
    }

    fn edit(&mut self, q: QuestionIx, change: impl FnOnce(&mut TagEdit)) {
        let canonical = self.catalog.question(q).canonical;
        let question = self.catalog.question(canonical);
        let mut edit = self.overlay.edits.remove(&question.id).unwrap_or_default();
        change(&mut edit);
        // A value equal to the shipped one is not an edit.
        if let Some(t) = &question.tags {
            edit.topics = edit.topics.filter(|v| *v != t.topics);
            edit.contents = edit.contents.filter(|v| *v != t.contents);
            edit.summary = edit.summary.filter(|v| *v != t.summary);
            edit.difficulty = edit.difficulty.filter(|v| *v != t.difficulty);
        }
        if edit != TagEdit::default() {
            self.overlay.edits.insert(question.id.clone(), edit);
        }
        let twins = self.catalog.twins(canonical);
        let group = if twins.is_empty() { std::slice::from_ref(&canonical) } else { twins };
        for &q in group {
            self.index.update(&self.catalog, q, tagged(&self.catalog, &self.overlay, q));
        }
    }
}

fn effective<'a>(catalog: &'a Catalog, overlay: &'a TagOverlay, q: QuestionIx) -> EffectiveTags<'a> {
    let question = catalog.question(q);
    let shipped = question.tags.as_ref();
    let edit = overlay.edits.get(&catalog.question(question.canonical).id);
    let topics = edit.and_then(|e| e.topics.as_deref()).or(shipped.map(|t| &t.topics[..])).unwrap_or_default();
    let contents = edit.and_then(|e| e.contents.as_deref()).or(shipped.map(|t| &t.contents[..])).unwrap_or_default();
    let summary = edit.and_then(|e| e.summary.as_deref()).or(shipped.map(|t| &t.summary[..])).unwrap_or_default();
    let difficulty = edit.and_then(|e| e.difficulty).or(shipped.map(|t| t.difficulty)).unwrap_or_default();
    EffectiveTags { topics, contents, summary, difficulty, edited: edit.is_some() }
}

fn tagged<'a>(catalog: &'a Catalog, overlay: &'a TagOverlay, q: QuestionIx) -> Tagged<'a> {
    let t = effective(catalog, overlay, q);
    let question = catalog.question(q);
    // Another difficulty says nothing about the topics.
    let looked_at = overlay.edits.get(&catalog.question(question.canonical).id);
    let looked_at = looked_at.is_some_and(|e| *e != TagEdit { difficulty: e.difficulty, ..Default::default() });
    let doubtful = !looked_at && question.tags.as_ref().is_none_or(|t| t.confidence == Confidence::Low);
    Tagged {
        topics: t.topics,
        contents: t.contents,
        summary: t.summary,
        difficulty: t.difficulty,
        needs_review: doubtful,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::labels::Sitting;
    use crate::search::{Match, YearFilter};
    use crate::testutil::*;

    fn lib() -> Library {
        Library::new(Catalog::new(small_bundle()), TagOverlay::default())
    }
    fn ids(l: &Library, f: &Filter) -> Vec<String> {
        l.search(f).questions.iter().map(|&q| l.catalog().question(q).id.clone()).collect()
    }
    fn set<const N: usize>(v: [&str; N]) -> std::collections::BTreeSet<String> {
        v.map(String::from).into()
    }

    #[test]
    fn unfiltered() {
        let l = lib();
        let r = l.search(&Filter::default());
        assert_eq!(r.exams.len(), 5, "an exam without question data is listed too");
        assert_eq!(r.questions.len(), l.catalog().questions().len() - 1, "one twin hidden");
        let all = l.search(&Filter { hide_duplicates: false, ..Default::default() });
        assert_eq!(all.questions.len(), l.catalog().questions().len());
        assert!(!Filter::default().is_active());
    }

    #[test]
    fn exam_filters() {
        let l = lib();
        let code = Filter { codes: set(["35007"]), ..Default::default() };
        assert_eq!(ids(&l, &code), ["35007-2006-1-q1", "35007-2006-1-q2"]);
        assert_eq!(l.search(&code).exams.len(), 2);
        let y = |years| l.search(&Filter { years, ..Default::default() }).exams.len();
        assert_eq!(y(YearFilter::Range { from: Some(2006), to: None }), 4);
        assert_eq!(y(YearFilter::Range { from: Some(2005), to: Some(2006) }), 2);
        assert_eq!(y(YearFilter::Set([2005, 2023].into())), 4);
        let s = Filter { sittings: [Sitting::SummerB].into(), ..Default::default() };
        assert_eq!(l.search(&s).exams.len(), 2);
        let u = Filter { units: [4].into(), ..Default::default() };
        assert!(l.search(&u).exams.is_empty() && u.is_active());
    }

    #[test]
    fn contents_any_and_all() {
        let l = lib();
        let mut f = Filter { contents: set(["ellipse", "locus"]), ..Default::default() };
        assert_eq!(ids(&l, &f), ["35572-2023-8-q1", "35007-2006-1-q1"]);
        f.contents_match = Match::All;
        assert_eq!(ids(&l, &f), ["35007-2006-1-q1"]);
        f.topics = set(["vectors"]);
        assert!(ids(&l, &f).is_empty());
        assert!(ids(&l, &Filter { contents: set(["no-such"]), ..Default::default() }).is_empty());
    }

    #[test]
    fn duplicates_only_hide_behind_a_visible_twin() {
        let l = lib();
        let f = Filter { codes: set(["35582"]), contents: set(["ellipse"]), ..Default::default() };
        assert_eq!(ids(&l, &f), ["35582-2023-8-q1"]);
        // Both papers stay in the exam list although one copy of the question is hidden.
        let r = l.search(&Filter { contents: set(["ellipse"]), ..Default::default() });
        assert_eq!((r.questions.len(), r.exams.len()), (2, 3));
    }

    #[test]
    fn free_text() {
        let l = lib();
        let t = |s: &str| ids(&l, &Filter { text: s.into(), ..Default::default() });
        assert_eq!(t("אליפסה חורף"), ["35007-2006-1-q1"]);
        assert_eq!(t("חורף 2006"), ["35007-2006-1-q1", "35007-2006-1-q2"]);
        assert_eq!(t("גיאומטריה אנליטית 035007"), ["35007-2006-1-q1"]);
        assert_eq!(t("קיץ 2023 מועד א"), ["35582-2023-6-q1"]);
        assert_eq!(t("אמצעי קטעים"), ["35007-2006-1-q1"]);
        assert!(t("אין דבר כזה").is_empty());
        let bare = l.search(&Filter { text: "חורף 2005".into(), ..Default::default() });
        assert_eq!((bare.exams.len(), bare.questions.len()), (1, 0));
    }

    #[test]
    fn review() {
        let l = lib();
        let f = Filter { needs_review: true, ..Default::default() };
        // A remark about the cut of 35007-2006-1-q2 says nothing about its tags.
        assert_eq!(ids(&l, &f), ["35582-2023-6-q1"]);
        let q = l.catalog().question_by_id("35582-2023-6-q1").unwrap();
        assert_eq!(l.review_reasons(q), [ReviewReason::Untagged]);
        assert_eq!(l.search(&Filter::default()).facets.needs_review, 1);
    }

    #[test]
    fn doubtful_tags_can_be_confirmed() {
        let mut bundle = small_bundle();
        let tags = bundle.tags.iter_mut().flat_map(|f| &mut f.questions).find(|q| q.id == "35007-2006-1-q1").unwrap();
        tags.confidence = Confidence::Low;
        let mut l = Library::new(Catalog::new(bundle), TagOverlay::default());
        let doubtful = l.search(&Filter::default()).facets.needs_review;
        let q = l.catalog().question_by_id("35007-2006-1-q1").unwrap();
        let shipped = l.tags(q).topics.to_vec();
        assert!(!l.review_reasons(q).is_empty());
        l.confirm_tags(q);
        assert!(l.review_reasons(q).is_empty() && l.tags(q).topics == shipped);
        assert_eq!(l.search(&Filter::default()).facets.needs_review, doubtful - 1);
        let saved = serde_json::to_string(l.overlay()).unwrap();
        assert_eq!(serde_json::from_str::<TagOverlay>(&saved).unwrap(), *l.overlay());
        l.revert_tags(q);
        assert!(!l.review_reasons(q).is_empty() && l.overlay().edits.is_empty());
    }

    #[test]
    fn has_solution() {
        let l = lib();
        let f = Filter { has_solution: true, ..Default::default() };
        assert_eq!(ids(&l, &f), ["35572-2023-8-q1", "35582-2023-8-q4"]);
        assert!(f.is_active());
        assert!(!l.search(&f).exams.iter().any(|e| l.catalog().exam(e.exam).id == "35007-2005-1"));
        // Saved filters from before the option existed still load.
        assert_eq!(serde_json::from_str::<Filter>("{}").unwrap(), Filter::default());
    }

    /// Every count must equal what a search with that value chosen really returns.
    #[test]
    fn facets_agree_with_searches() {
        let mut bundle = big_bundle(24, 5);
        for i in [0, 3, 8] {
            let mut s = small_bundle().solutions.solutions.remove(0);
            s.exam_id = bundle.manifest.exams[i].id.clone();
            bundle.solutions.solutions.push(s);
        }
        let l = Library::new(Catalog::new(bundle), TagOverlay::default());
        assert!(l.search(&Filter::default()).facets.has_solution > 3);
        let bases = [
            Filter::default(),
            Filter { hide_duplicates: false, text: "חורף".into(), ..Default::default() },
            Filter { topics: set(["vectors"]), years: YearFilter::Set([2004].into()), ..Default::default() },
            Filter { contents: set(["ellipse"]), contents_match: Match::All, ..Default::default() },
            Filter { levels: [1, 4].into(), ..Default::default() },
            Filter { contents: set(["ellipse"]), codes: set(["35007"]), needs_review: true, ..Default::default() },
        ];
        for base in bases {
            let facets = l.search(&base).facets;
            let check = |questions: u32, exams: u32, f: Filter| {
                let r = l.search(&f);
                assert_eq!((questions, exams), (r.questions.len() as u32, r.exams.len() as u32), "{f:?}");
            };
            for x in facets.units {
                check(x.questions, x.exams, Filter { units: [x.value].into(), ..base.clone() });
            }
            for x in facets.codes {
                check(x.questions, x.exams, Filter { codes: [x.value].into(), ..base.clone() });
            }
            for x in facets.years {
                check(x.questions, x.exams, Filter { years: YearFilter::Set([x.value].into()), ..base.clone() });
            }
            for x in facets.sittings {
                check(x.questions, x.exams, Filter { sittings: [x.value].into(), ..base.clone() });
            }
            for x in facets.topics {
                check(x.questions, x.exams, Filter { topics: [x.value].into(), ..base.clone() });
            }
            for x in facets.contents {
                let mut f = base.clone();
                if f.contents_match == Match::Any {
                    f.contents.clear();
                }
                f.contents.insert(x.value);
                check(x.questions, x.exams, f);
            }
            for x in facets.levels {
                check(x.questions, x.exams, Filter { levels: [x.value].into(), ..base.clone() });
            }
            let r = l.search(&Filter { needs_review: true, ..base.clone() });
            assert_eq!(facets.needs_review, r.questions.len() as u32);
            let r = l.search(&Filter { has_solution: true, ..base.clone() });
            assert_eq!(facets.has_solution, r.questions.len() as u32);
        }
    }

    #[test]
    fn tag_edits_overlay_and_revert() {
        let mut l = lib();
        let twin = l.catalog().question_by_id("35582-2023-8-q1").unwrap();
        let canon = l.catalog().question(twin).canonical;
        let ellipse = Filter { contents: set(["ellipse"]), ..Default::default() };
        l.set_contents(twin, vec!["circle".into()]).unwrap();
        assert_eq!(l.tags(canon).contents, ["circle"], "identical questions are edited together");
        assert!(l.tags(canon).edited);
        assert_eq!(l.catalog().question(canon).tags.as_ref().unwrap().contents, ["ellipse"]);
        assert_eq!(ids(&l, &ellipse), ["35007-2006-1-q1"]);
        assert_eq!(l.set_topics(twin, vec!["zzz".into()]), Err(UnknownTag("zzz".into())));

        // Survives a round trip and a restart.
        let json = serde_json::to_string(l.overlay()).unwrap();
        let again = Library::new(Catalog::new(small_bundle()), serde_json::from_str(&json).unwrap());
        assert_eq!(again.tags(twin).contents, ["circle"]);

        l.revert_tags(canon);
        assert!(l.overlay().edits.is_empty() && !l.tags(twin).edited);
        assert_eq!(ids(&l, &ellipse).len(), 2);

        l.set_summary(canon, "מילה מיוחדת".into());
        assert_eq!(ids(&l, &Filter { text: "מיוחדת".into(), ..Default::default() }).len(), 1);
        let shipped = l.catalog().question(canon).tags.clone().unwrap().summary;
        l.set_summary(canon, shipped);
        assert!(l.overlay().edits.is_empty(), "typing the shipped value back is not an edit");
    }

    #[test]
    fn editing_settles_doubtful_tags() {
        let mut l = lib();
        let q = l.catalog().question_by_id("35582-2023-6-q1").unwrap();
        l.set_topics(q, vec!["vectors".into()]).unwrap();
        assert!(l.review_reasons(q).is_empty());
        assert_eq!(l.default_title(q), "וקטורים");
        assert_eq!(l.source_label(q), "קיץ 2023, שאלון 35582, שאלה 1");
    }

    #[test]
    fn another_difficulty() {
        let mut bundle = small_bundle();
        let tags = bundle.tags.iter_mut().flat_map(|f| &mut f.questions).find(|q| q.id == "35007-2006-1-q1").unwrap();
        tags.confidence = Confidence::Low;
        let mut l = Library::new(Catalog::new(bundle), TagOverlay::default());
        let q = l.catalog().question_by_id("35007-2006-1-q1").unwrap();
        let (doubtful, shipped) = (l.review_reasons(q), l.tags(q).difficulty);
        l.set_difficulty(q, shipped % 5 + 1);
        assert_eq!((l.tags(q).difficulty, l.tags(q).edited), (shipped % 5 + 1, true));
        assert_eq!(l.review_reasons(q), doubtful, "it says nothing about the topics");
        let only = Filter { levels: [shipped % 5 + 1].into(), ..Default::default() };
        assert!(l.search(&only).questions.contains(&q));
        l.set_difficulty(q, shipped);
        assert!(l.tags(q).difficulty == shipped);
        l.revert_tags(q);
        assert!(l.overlay().edits.is_empty());
    }

    #[test]
    fn every_question_has_a_difficulty() {
        let l = Library::new(Catalog::embedded(), TagOverlay::default());
        assert!((0..l.catalog().questions().len()).all(|i| (1..=5).contains(&l.tags(QuestionIx(i as u32)).difficulty)));
    }

    #[test]
    fn search_is_fast() {
        let l = Library::new(Catalog::new(big_bundle(834, 6)), TagOverlay::default());
        assert!(l.catalog().questions().len() >= 5000);
        let filters = [
            Filter::default(),
            Filter { text: "אליפסה מקום גאומטרי".into(), ..Default::default() },
            Filter {
                topics: set(["vectors", "analytic-geometry"]),
                contents: set(["ellipse", "locus"]),
                text: "חורף א".into(),
                needs_review: true,
                ..Default::default()
            },
        ];
        for f in filters {
            let best = best_of(20, || l.search(&f));
            eprintln!("search in 5000: {best:?}");
            // Unoptimised builds get slack; the target is for the release build.
            assert!(best.as_millis() < if cfg!(debug_assertions) { 50 } else { 5 }, "{best:?}");
        }
    }
}
