//! Building a test sheet: every change goes through [`SheetEditor`], which can undo it.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::catalog::QuestionIx;
use crate::labels::chapter_label;
use crate::library::Library;
use crate::sheet::{Item, Options, Scaling, Sheet};

/// A sheet as it is saved: the printed content plus what only the editor needs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetDoc {
    #[serde(flatten)]
    pub sheet: Sheet,
    /// The user's name for the sheet in the list of saved sheets; not printed. Empty = use the title.
    #[serde(default)]
    pub name: String,
    /// Question numbers left out on purpose; renumbering jumps over them.
    #[serde(default)]
    pub skipped: BTreeSet<u32>,
}

impl SheetDoc {
    /// The default template: a two-chapter mock exam.
    pub fn new(units: u8, code: &str) -> SheetDoc {
        SheetDoc {
            sheet: Sheet {
                schema: 1,
                id: new_id(),
                title: "מתכונת במתמטיקה".into(),
                subtitle: paper_line(units, code),
                fields: vec!["שם:".into(), "תאריך:".into()],
                instructions: "ענו על __שלוש__ מן השאלות 1–5, על שאלה __אחת__ לפחות מכל פרק \
                               (לכל שאלה – {33 1/3} נקודות)."
                    .into(),
                items: vec![
                    Item::Chapter { uid: 1, text: chapter_label(1) },
                    Item::Chapter { uid: 2, text: chapter_label(2) },
                ],
                closing: "בהצלחה!".into(),
                options: Options {
                    show_source: false,
                    page_numbers: false,
                    question_per_page: false,
                    margin_mm: 20.0,
                    scaling: Scaling::SameType,
                    answers: false,
                },
            },
            name: String::new(),
            skipped: BTreeSet::new(),
        }
    }

    /// A copy to be saved as a sheet of its own.
    pub fn duplicate(&self) -> SheetDoc {
        let mut copy = self.clone();
        copy.sheet.id = new_id();
        copy
    }

    pub fn display_name(&self) -> &str {
        if self.name.trim().is_empty() { &self.sheet.title } else { &self.name }
    }
}

/// The line under the title that a new test starts with.
fn paper_line(units: u8, code: &str) -> String {
    format!("{units} יחידות לימוד, שאלון {code}")
}

fn new_id() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    format!("{:x}-{:x}-{:x}", now.as_micros(), std::process::id(), N.fetch_add(1, Ordering::Relaxed))
}

pub fn item_uid(item: &Item) -> u64 {
    match item {
        Item::Chapter { uid, .. } | Item::Question { uid, .. } | Item::PageBreak { uid } => *uid,
    }
}

/// Where a new question goes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Placement {
    /// At the end of the sheet's chapter with the same position as the question's chapter in its exam (first,
    /// second, ...); at the end of the sheet when there is no such chapter.
    #[default]
    Auto,
    End,
    /// Before the item now at this index.
    At(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Added {
    pub uid: u64,
    pub index: usize,
    pub number: u32,
}

/// The question, or an identical one from another paper, is already on the sheet as item `uid`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlreadyOnSheet {
    pub uid: u64,
}

impl std::fmt::Display for AlreadyOnSheet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the question is already on the sheet")
    }
}
impl std::error::Error for AlreadyOnSheet {}

/// Consecutive edits of one text field make one undo step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Typing {
    Name,
    Title,
    Subtitle,
    Fields,
    Instructions,
    Closing,
    Margin,
    ItemText(u64),
    Number(u64),
}

const MAX_UNDO: usize = 200;

#[derive(Debug, Clone)]
pub struct SheetEditor {
    doc: SheetDoc,
    undo: Vec<SheetDoc>,
    redo: Vec<SheetDoc>,
    typing: Option<Typing>,
    next_uid: u64,
    revision: u64,
}

impl SheetEditor {
    pub fn new(doc: SheetDoc) -> SheetEditor {
        let next_uid = doc.sheet.items.iter().map(item_uid).max().unwrap_or(0) + 1;
        SheetEditor { doc, undo: Vec::new(), redo: Vec::new(), typing: None, next_uid, revision: 0 }
    }

    pub fn sheet(&self) -> &Sheet {
        &self.doc.sheet
    }
    /// What to save.
    pub fn doc(&self) -> &SheetDoc {
        &self.doc
    }
    /// Grows with every change, undo and redo included. Compare it to know when to save or redraw.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn index_of(&self, uid: u64) -> Option<usize> {
        self.doc.sheet.items.iter().position(|i| item_uid(i) == uid)
    }

    // Undo

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    /// False when there was nothing to undo.
    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else { return false };
        self.redo.push(std::mem::replace(&mut self.doc, previous));
        self.typing = None;
        self.revision += 1;
        true
    }
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else { return false };
        self.undo.push(std::mem::replace(&mut self.doc, next));
        self.typing = None;
        self.revision += 1;
        true
    }
    /// Ends the current undo step; call when a text field loses focus.
    pub fn end_typing(&mut self) {
        self.typing = None;
    }

    /// Applies `f`; records an undo step unless nothing changed or it continues the same typing.
    fn change(&mut self, typing: Option<Typing>, f: impl FnOnce(&mut SheetDoc)) -> bool {
        let mut next = self.doc.clone();
        f(&mut next);
        if next == self.doc {
            return false;
        }
        let previous = std::mem::replace(&mut self.doc, next);
        if typing.is_none() || typing != self.typing {
            if self.undo.len() == MAX_UNDO {
                self.undo.remove(0);
            }
            self.undo.push(previous);
        }
        self.redo.clear();
        self.typing = typing;
        self.revision += 1;
        true
    }

    fn take_uid(&mut self) -> u64 {
        self.next_uid += 1;
        self.next_uid - 1
    }

    // Printed text

    pub fn set_name(&mut self, v: impl Into<String>) {
        self.change(Some(Typing::Name), |d| d.name = v.into());
    }
    pub fn set_title(&mut self, v: impl Into<String>) {
        self.change(Some(Typing::Title), |d| d.sheet.title = v.into());
    }
    pub fn set_subtitle(&mut self, v: impl Into<String>) {
        self.change(Some(Typing::Subtitle), |d| d.sheet.subtitle = v.into());
    }
    /// The name and date lines; add, remove or change any of them.
    pub fn set_fields(&mut self, v: Vec<String>) {
        self.change(Some(Typing::Fields), |d| d.sheet.fields = v);
    }
    pub fn set_instructions(&mut self, v: impl Into<String>) {
        self.change(Some(Typing::Instructions), |d| d.sheet.instructions = v.into());
    }
    pub fn set_closing(&mut self, v: impl Into<String>) {
        self.change(Some(Typing::Closing), |d| d.sheet.closing = v.into());
    }
    /// Dragging the margin makes one undo step; any other option makes one per change.
    pub fn set_options(&mut self, v: Options) {
        let old = &self.doc.sheet.options;
        let only_margin = Options { margin_mm: old.margin_mm, ..v.clone() } == *old;
        self.change(only_margin.then_some(Typing::Margin), |d| d.sheet.options = v);
    }
    /// Whether questions fill the width or share one type size.
    pub fn set_scaling(&mut self, v: Scaling) {
        self.change(None, |d| d.sheet.options.scaling = v);
    }
    /// The text of a chapter heading, or the title of a question.
    pub fn set_item_text(&mut self, uid: u64, v: impl Into<String>) {
        self.change(Some(Typing::ItemText(uid)), |d| {
            for item in &mut d.sheet.items {
                match item {
                    Item::Chapter { uid: u, text } | Item::Question { uid: u, title: text, .. } if *u == uid => {
                        *text = v.into();
                        return;
                    }
                    _ => {}
                }
            }
        });
    }

    /// The instructions with their `השאלות 1–5` range corrected to the numbers on the sheet. `None` when there is
    /// nothing to correct. Only a suggestion: offer it, and apply it with [`Self::set_instructions`].
    pub fn suggested_instructions(&self) -> Option<String> {
        let text = &self.doc.sheet.instructions;
        let start = text.find("השאלות ")? + "השאלות ".len();
        let digits = |s: &str| s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let first = digits(&text[start..]);
        let dash = text[start + first..].chars().next().filter(|c| matches!(c, '–' | '-' | '־'))?;
        let second = start + first + dash.len_utf8();
        let end = second + digits(&text[second..]);
        if first == 0 || end == second {
            return None;
        }
        let (low, high) = (self.numbers().min()?, self.numbers().max()?);
        let new = format!("{}{low}{dash}{high}{}", &text[..start], &text[end..]);
        (new != *text).then_some(new)
    }

    // Items

    fn numbers(&self) -> impl Iterator<Item = u32> {
        numbers(&self.doc.sheet)
    }

    /// The item holding this question or an identical one.
    pub fn find_question(&self, lib: &Library, q: QuestionIx) -> Option<u64> {
        let catalog = lib.catalog();
        let canonical = catalog.question(q).canonical;
        self.doc.sheet.items.iter().find_map(|item| match item {
            Item::Question { uid, question_id, .. } => {
                let ix = catalog.question_by_id(question_id)?;
                (catalog.question(ix).canonical == canonical).then_some(*uid)
            }
            _ => None,
        })
    }

    /// Adds a question titled after its primary topic. Its number follows that of the question before it; the ones after
    /// it move up only as far as they would collide.
    pub fn add_question(&mut self, lib: &Library, q: QuestionIx, at: Placement) -> Result<Added, AlreadyOnSheet> {
        match self.find_question(lib, q) {
            Some(uid) => Err(AlreadyOnSheet { uid }),
            None => Ok(self.add_question_anyway(lib, q, at)),
        }
    }

    /// Like [`Self::add_question`], without the check for duplicates.
    pub fn add_question_anyway(&mut self, lib: &Library, q: QuestionIx, at: Placement) -> Added {
        let items = &self.doc.sheet.items;
        let question = lib.catalog().question(q);
        // The first question names the paper, unless the line was already changed by hand.
        let paper = lib.catalog().exam(question.exam);
        let untouched = numbers_of(items).next().is_none()
            && lib.catalog().exams().iter().any(|e| paper_line(e.units, &e.code) == self.doc.sheet.subtitle);
        let subtitle = untouched.then(|| paper_line(paper.units, &paper.code));
        let index = match at {
            Placement::End => items.len(),
            Placement::At(i) => i.min(items.len()),
            Placement::Auto => auto_index(items, question.chapter),
        };
        let free = |after: u32| (after + 1..).find(|n| !self.doc.skipped.contains(n)).unwrap_or(after);
        let mut number = free(numbers_of(&items[..index]).last().unwrap_or(0));
        let mut later: Vec<u32> = numbers_of(&items[index..]).collect();
        if later.is_sorted() {
            let mut before = number;
            for n in &mut later {
                if *n > before {
                    break;
                }
                *n = free(before);
                before = *n;
            }
        }
        if numbers_of(&items[..index]).chain(later.iter().copied()).any(|n| n == number) {
            // The numbers are not in order, so there is no good place among them.
            number = free(self.numbers().max().unwrap_or(0));
            later = numbers_of(&items[index..]).collect();
        }
        let uid = self.take_uid();
        let item = Item::Question { uid, question_id: question.id.clone(), number, title: lib.default_title(q) };
        self.change(None, |d| {
            set_numbers(&mut d.sheet.items[index..], later);
            d.sheet.items.insert(index, item);
            if let Some(line) = subtitle {
                d.sheet.subtitle = line;
            }
        });
        Added { uid, index, number }
    }

    /// Inserts a heading before the item now at `index`, `פרק שלישי` and so on unless `text` is given.
    pub fn insert_chapter(&mut self, index: usize, text: Option<String>) -> u64 {
        let chapters = self.doc.sheet.items.iter().filter(|i| matches!(i, Item::Chapter { .. })).count();
        let text = text.unwrap_or_else(|| chapter_label(chapters + 1));
        let uid = self.take_uid();
        self.insert(index, Item::Chapter { uid, text });
        uid
    }
    pub fn insert_page_break(&mut self, index: usize) -> u64 {
        let uid = self.take_uid();
        self.insert(index, Item::PageBreak { uid });
        uid
    }
    fn insert(&mut self, index: usize, item: Item) {
        self.change(None, |d| d.sheet.items.insert(index.min(d.sheet.items.len()), item));
    }

    /// The other questions keep their numbers. False when there is no such item.
    pub fn remove(&mut self, uid: u64) -> bool {
        self.change(None, |d| d.sheet.items.retain(|i| item_uid(i) != uid))
    }

    /// Moves an item so that it ends up at `index`. Numbers stay as they are.
    pub fn move_item(&mut self, uid: u64, index: usize) -> bool {
        let Some(from) = self.index_of(uid) else { return false };
        self.change(None, |d| {
            let item = d.sheet.items.remove(from);
            d.sheet.items.insert(index.min(d.sheet.items.len()), item);
        })
    }

    /// Like [`Self::move_item`], but the numbers keep their places and the questions move past them: 1, 3, 4 stays
    /// 1, 3, 4. This is what dragging does.
    pub fn move_past_numbers(&mut self, uid: u64, index: usize) -> bool {
        let Some(from) = self.index_of(uid) else { return false };
        let numbers: Vec<u32> = self.numbers().collect();
        self.change(None, |d| {
            let item = d.sheet.items.remove(from);
            d.sheet.items.insert(index.min(d.sheet.items.len()), item);
            set_numbers(&mut d.sheet.items, numbers);
        })
    }

    // Numbers

    /// Sets a question's number by hand. A gap this opens before the question counts as skipped on purpose, and the
    /// questions right after it make room: 2 becomes 3 in 1, 2, 3, 4 and the sheet has 1, 3, 4, 5.
    /// Call it when the user finishes typing, not on every key.
    pub fn set_number(&mut self, uid: u64, number: u32) {
        self.change(Some(Typing::Number(uid)), |d| {
            let mut before = 0;
            let mut old = None;
            let mut taken = number;
            for item in &mut d.sheet.items {
                if let Item::Question { uid: u, number: n, .. } = item {
                    if old.is_some() {
                        if *n != taken || old == Some(number) {
                            break;
                        }
                        *n = n.saturating_add(1);
                        taken = *n;
                    } else if *u == uid {
                        old = Some(std::mem::replace(n, number));
                    } else {
                        before = *n;
                    }
                }
            }
            let Some(old) = old.filter(|&o| o != number) else { return };
            // Lowering a number takes back the gap that raising it had opened.
            d.skipped.retain(|&s| !(number..old).contains(&s));
            // A gap wider than this is a different numbering scheme, not a list of skipped questions.
            if number.saturating_sub(before) <= 100 {
                d.skipped.extend(before.saturating_add(1)..number);
            }
            for n in numbers(&d.sheet) {
                d.skipped.remove(&n);
            }
        });
    }

    /// Whether [`Self::renumber`] would change anything.
    pub fn needs_renumbering(&self) -> bool {
        !self.numbers().eq(self.fresh_numbers())
    }

    /// Numbers the questions 1, 2, 3... in sheet order, jumping over the ones skipped on purpose.
    pub fn renumber(&mut self) -> bool {
        let fresh: Vec<u32> = self.fresh_numbers().collect();
        self.change(None, |d| set_numbers(&mut d.sheet.items, fresh))
    }

    fn fresh_numbers(&self) -> impl Iterator<Item = u32> {
        (1..).filter(|n| !self.doc.skipped.contains(n)).take(self.numbers().count())
    }
}

fn numbers(sheet: &Sheet) -> impl Iterator<Item = u32> {
    numbers_of(&sheet.items)
}
fn numbers_of(items: &[Item]) -> impl Iterator<Item = u32> {
    items.iter().filter_map(|i| if let Item::Question { number, .. } = i { Some(*number) } else { None })
}
fn set_numbers(items: &mut [Item], new: impl IntoIterator<Item = u32>) {
    let numbers =
        items.iter_mut().filter_map(|i| if let Item::Question { number, .. } = i { Some(number) } else { None });
    numbers.zip(new).for_each(|(n, new)| *n = new);
}

fn auto_index(items: &[Item], chapter: Option<u32>) -> usize {
    let mut headings = items.iter().enumerate().filter(|(_, i)| matches!(i, Item::Chapter { .. })).map(|(i, _)| i);
    let Some(nth) = chapter.and_then(|c| c.checked_sub(1)) else { return items.len() };
    if headings.nth(nth as usize).is_none() {
        return items.len();
    }
    let Some(mut end) = headings.next() else { return items.len() };
    // A page break just before the next heading belongs to that heading.
    while end > 0 && matches!(items[end - 1], Item::PageBreak { .. }) {
        end -= 1;
    }
    end
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;
    use crate::testutil::small_bundle;

    fn lib() -> Library {
        Library::new(Catalog::new(small_bundle()), Default::default())
    }
    fn q(l: &Library, id: &str) -> QuestionIx {
        l.catalog().question_by_id(id).unwrap()
    }
    fn nums(e: &SheetEditor) -> Vec<u32> {
        e.numbers().collect()
    }
    fn plain() -> SheetEditor {
        let mut doc = SheetDoc::new(5, "35582");
        doc.sheet.items.clear();
        SheetEditor::new(doc)
    }
    fn filled(n: usize) -> (SheetEditor, Vec<u64>) {
        let l = lib();
        let mut e = plain();
        let uids = (0..n).map(|_| e.add_question_anyway(&l, q(&l, "35007-2006-1-q1"), Placement::End).uid).collect();
        (e, uids)
    }

    #[test]
    fn tests_saved_before_there_were_answers() {
        let mut doc = SheetDoc::new(5, "35582");
        assert!(!doc.sheet.options.answers);
        doc.sheet.options.answers = true;
        let json = serde_json::to_string(&doc).unwrap();
        assert!(serde_json::from_str::<SheetDoc>(&json).unwrap().sheet.options.answers);
        let old = json.replace(r#","answers":true"#, "");
        assert_ne!(old, json);
        assert!(!serde_json::from_str::<SheetDoc>(&old).unwrap().sheet.options.answers);
    }

    #[test]
    fn template_wording() {
        let s = SheetDoc::new(5, "35582").sheet;
        assert_eq!(s.title, "מתכונת במתמטיקה");
        assert_eq!(
            s.instructions,
            "ענו על __שלוש__ מן השאלות 1–5, על שאלה __אחת__ לפחות מכל פרק (לכל שאלה – {33 1/3} נקודות)."
        );
        assert!(matches!(&s.items[1], Item::Chapter { text, .. } if text == "פרק שני"));
        assert_eq!(s.closing, "בהצלחה!");
        assert!(!s.options.show_source);
        assert_ne!(s.id, SheetDoc::new(5, "35582").sheet.id);
    }

    #[test]
    fn saved_form_round_trips_and_stays_a_sheet() {
        let mut doc = SheetDoc::new(5, "35582");
        doc.skipped.insert(2);
        let json = serde_json::to_string(&doc).unwrap();
        assert_eq!(serde_json::from_str::<SheetDoc>(&json).unwrap(), doc);
        let bare = serde_json::to_string(&serde_json::from_str::<Sheet>(&json).unwrap()).unwrap();
        assert!(serde_json::from_str::<SheetDoc>(&bare).unwrap().skipped.is_empty());
    }

    #[test]
    fn adding_questions() {
        let l = lib();
        let mut e = SheetEditor::new(SheetDoc::new(5, "35582"));
        let exp = e.add_question(&l, q(&l, "35582-2023-8-q4"), Placement::Auto).unwrap();
        assert_eq!((exp.index, exp.number), (2, 1));
        let ana = e.add_question(&l, q(&l, "35572-2023-8-q1"), Placement::Auto).unwrap();
        assert_eq!((ana.index, ana.number), (1, 1), "goes under the first chapter");
        assert_eq!(nums(&e), [1, 2], "the other one makes way");
        assert!(matches!(&e.sheet().items[1], Item::Question { title, .. } if title == "גאומטרייה אנליטית"));
        // Same question, and the same question from the other paper.
        for id in ["35572-2023-8-q1", "35582-2023-8-q1"] {
            assert_eq!(e.add_question(&l, q(&l, id), Placement::End), Err(AlreadyOnSheet { uid: ana.uid }));
        }
        assert!(!e.needs_renumbering() && !e.renumber());
        e.move_item(exp.uid, 0);
        assert!(e.needs_renumbering());
        assert!(e.renumber());
        assert_eq!(nums(&e), [1, 2]);
        e.move_item(ana.uid, 0);
        let at = e.add_question(&l, q(&l, "35582-2023-6-q1"), Placement::At(0)).unwrap();
        assert_eq!((at.index, at.number), (0, 3), "2, 1 is not an order to join");
        assert!(matches!(&e.sheet().items[0], Item::Question { title, .. } if title.is_empty()));
    }

    #[test]
    fn the_first_question_names_the_paper() {
        let l = lib();
        let mut e = SheetEditor::new(SheetDoc::new(5, "35582"));
        e.add_question(&l, q(&l, "35572-2023-8-q1"), Placement::Auto).unwrap();
        assert_eq!(e.sheet().subtitle, paper_line(5, "35572"));
        e.add_question(&l, q(&l, "35582-2023-6-q1"), Placement::Auto).unwrap();
        assert_eq!(e.sheet().subtitle, paper_line(5, "35572"), "only the first one");
        let mut own = SheetDoc::new(5, "35582");
        own.sheet.subtitle = "כיתה י״ב 3".into();
        let mut e = SheetEditor::new(own);
        e.add_question(&l, q(&l, "35572-2023-8-q1"), Placement::Auto).unwrap();
        assert_eq!(e.sheet().subtitle, "כיתה י״ב 3");
    }

    #[test]
    fn auto_placement_without_matching_chapter() {
        let question = |uid| Item::Question { uid, question_id: String::new(), number: 1, title: String::new() };
        let chapter = |uid| Item::Chapter { uid, text: String::new() };
        assert_eq!(auto_index(&[question(1)], Some(1)), 1);
        assert_eq!(auto_index(&[chapter(1), question(2)], Some(2)), 2);
        assert_eq!(auto_index(&[chapter(1), question(2), Item::PageBreak { uid: 3 }, chapter(4)], Some(1)), 2);
        assert_eq!(auto_index(&[chapter(1), chapter(2)], None), 2);
    }

    #[test]
    fn move_remove_insert() {
        let (mut e, u) = filled(3);
        assert!(e.move_item(u[0], 2));
        assert_eq!(nums(&e), [2, 3, 1]);
        assert!(e.move_item(u[0], 99) || nums(&e) == [2, 3, 1]);
        assert!(e.remove(u[1]) && !e.remove(u[1]) && !e.move_item(u[1], 0));
        assert_eq!(nums(&e), [3, 1]);
        e.insert_chapter(0, None);
        let c = e.insert_chapter(99, None);
        assert!(matches!(e.sheet().items.last(), Some(Item::Chapter { text, .. }) if text == "פרק שני"));
        e.set_item_text(c, "אחר");
        assert!(matches!(e.sheet().items.last(), Some(Item::Chapter { text, .. }) if text == "אחר"));
        let b = e.insert_page_break(1);
        assert_eq!(e.index_of(b), Some(1));
        let uids: BTreeSet<_> = e.sheet().items.iter().map(item_uid).collect();
        assert_eq!(uids.len(), e.sheet().items.len());
    }

    #[test]
    fn new_and_moved_questions_respect_gaps() {
        let l = lib();
        let (mut e, u) = filled(3);
        e.set_number(u[1], 3);
        e.set_number(u[2], 7);
        assert_eq!(nums(&e), [1, 3, 7]);
        let add = |e: &mut SheetEditor, at| e.add_question_anyway(&l, q(&l, "35007-2006-1-q2"), Placement::At(at));
        let new = add(&mut e, 1);
        assert_eq!(nums(&e), [1, 3, 7, 8], "2, 4, 5 and 6 are skipped");
        assert!(e.undo() && nums(&e) == [1, 3, 7], "one step");
        e.redo();
        assert!(e.move_past_numbers(new.uid, 3) && nums(&e) == [1, 3, 7, 8]);
        assert_eq!(e.index_of(new.uid), Some(3));
        let (mut e, u) = filled(3);
        e.remove(u[1]);
        assert_eq!((add(&mut e, 1).number, nums(&e)), (2, vec![1, 2, 3]), "a number that is free again");
    }

    #[test]
    fn a_skipped_number_moves_the_ones_after_it() {
        let (mut e, u) = filled(4);
        e.set_number(u[1], 3);
        assert_eq!(nums(&e), [1, 3, 4, 5]);
        assert!(!e.needs_renumbering() && e.undo() && nums(&e) == [1, 2, 3, 4], "one step");
        e.set_number(u[0], 9);
        assert_eq!(nums(&e), [9, 2, 3, 4], "only those that are in the way");
        e.set_number(u[1], 2);
        assert_eq!(nums(&e), [9, 2, 3, 4], "no change");
    }

    #[test]
    fn renumbering_keeps_deliberate_gaps() {
        let l = lib();
        let (mut e, u) = filled(2);
        e.set_number(u[1], 3);
        let third = e.add_question_anyway(&l, q(&l, "35007-2006-1-q2"), Placement::End);
        let fourth = e.add_question_anyway(&l, q(&l, "35007-2006-1-q2"), Placement::End);
        assert_eq!(nums(&e), [1, 3, 4, 5]);
        assert!(!e.needs_renumbering());
        e.move_item(fourth.uid, 0);
        e.renumber();
        assert_eq!(nums(&e), [1, 3, 4, 5], "2 is still skipped");
        e.remove(third.uid);
        assert_eq!(nums(&e), [1, 3, 4], "that was the last one");
        e.remove(u[0]);
        assert_eq!(nums(&e), [1, 4], "a removed question leaves its gap until asked");
        e.renumber();
        assert_eq!(nums(&e), [1, 3]);
        e.set_number(u[1], 2);
        assert!(e.doc().skipped.is_empty(), "taking the skip back");
        e.set_number(u[1], 4_000_000_000);
        assert!(e.doc().skipped.is_empty());
    }

    #[test]
    fn undo_and_redo() {
        let (mut e, u) = filled(2);
        let before = e.doc().clone();
        for t in ["א", "אב", "אבג"] {
            e.set_title(t);
        }
        e.set_subtitle("x");
        e.set_subtitle("x");
        assert!(e.undo());
        assert_eq!(e.sheet().title, "אבג");
        assert!(e.undo());
        assert_eq!(*e.doc(), before, "typing is one step");
        assert!(e.redo() && e.redo() && !e.redo());
        assert_eq!(e.sheet().subtitle, "x");
        e.set_title("1");
        e.end_typing();
        e.set_title("2");
        e.undo();
        assert_eq!(e.sheet().title, "1");
        e.remove(u[0]);
        assert!(!e.can_redo());
        let r = e.revision();
        e.undo();
        assert!(e.revision() > r && nums(&e) == [1, 2]);
        while e.undo() {}
        assert!(!e.can_undo() && e.sheet().items.is_empty());
    }

    #[test]
    fn options_undo() {
        let mut e = plain();
        let start = e.sheet().options.clone();
        assert_eq!(start.scaling, Scaling::SameType);
        e.set_scaling(Scaling::FillWidth);
        e.set_scaling(Scaling::FillWidth);
        for margin_mm in [18.0, 16.0, 15.0] {
            e.set_options(Options { margin_mm, ..e.sheet().options.clone() });
        }
        e.set_options(Options { show_source: true, ..e.sheet().options.clone() });
        e.undo();
        assert_eq!(e.sheet().options, Options { margin_mm: 15.0, scaling: Scaling::FillWidth, ..start.clone() });
        e.undo();
        assert_eq!(e.sheet().options, Options { scaling: Scaling::FillWidth, ..start.clone() });
        e.undo();
        assert_eq!(e.sheet().options, start);
        assert!(!e.can_undo() && e.redo() && e.sheet().options.scaling == Scaling::FillWidth);
        // Files without the field were made when every question filled the width: they keep that look.
        let mut json = serde_json::to_value(e.doc()).unwrap();
        json["options"].as_object_mut().unwrap().remove("scaling");
        assert_eq!(
            serde_json::from_value::<SheetDoc>(json).unwrap().sheet.options,
            Options { scaling: Scaling::FillWidth, ..start }
        );
    }

    #[test]
    fn undo_history_is_bounded() {
        let mut e = plain();
        for _ in 0..MAX_UNDO + 20 {
            e.insert_page_break(0);
        }
        assert_eq!(e.undo.len(), MAX_UNDO);
    }

    #[test]
    fn instructions_change_only_on_request() {
        let (mut e, u) = filled(4);
        let original = e.sheet().instructions.clone();
        assert_eq!(original, SheetDoc::new(5, "x").sheet.instructions);
        assert_eq!(e.suggested_instructions().unwrap(), original.replace("1–5", "1–4"));
        e.set_number(u[3], 5);
        assert_eq!(e.suggested_instructions(), None);
        e.set_instructions("ענו על כל השאלות.");
        assert_eq!(e.suggested_instructions(), None);
        assert_eq!(plain().suggested_instructions(), None);
    }
}
