//! Building a test sheet: every change goes through [`SheetEditor`], which can undo it.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::catalog::{Catalog, QuestionIx};
use crate::labels::chapter_label;
use crate::instructions::{self, Rule};
use crate::library::Library;
use crate::sheet::{Item, Options, Scaling, Sheet, SmallPart, auto_note};

pub const DEFAULT_TITLE: &str = "מתכונת במתמטיקה";

/// `מבחן 4`: the lowest number that no other test has.
pub fn free_name(taken: &[String]) -> String {
    let name = |n: u32| format!("מבחן {n}");
    let free = |n: &u32| !taken.iter().any(|t| t.trim() == name(*n));
    name((1..).find(free).unwrap_or(1))
}

/// Whether a name was given by [`free_name`].
pub fn is_free_name(name: &str) -> bool {
    name.trim().strip_prefix("מבחן ").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The name of a copy: `עותק של כיתה יב`, then `עותק של כיתה יב (2)`, also when what is copied is a copy.
pub fn copy_name(of: &str, taken: &[String]) -> String {
    const COPY: &str = "עותק של ";
    let mut base = of.trim();
    if let Some(rest) = base.strip_prefix(COPY) {
        base = rest.trim_start_matches(COPY);
        let number = base.rsplit_once(" (").filter(|(_, n)| {
            n.strip_suffix(')').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        });
        base = number.map_or(base, |(name, _)| name);
    }
    let name = |n: u32| if n == 1 { format!("{COPY}{base}") } else { format!("{COPY}{base} ({n})") };
    let free = |n: &u32| !taken.iter().any(|t| t.trim() == name(*n));
    name((1..).find(free).unwrap_or(1))
}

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
    /// The paper this test was laid out after, if the user chose one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
}

impl SheetDoc {
    /// The default template: a two-chapter mock exam.
    pub fn new(units: u8, code: &str) -> SheetDoc {
        let mut doc = SheetDoc {
            sheet: Sheet {
                schema: 1,
                id: new_id(),
                title: DEFAULT_TITLE.into(),
                subtitle: paper_line(units, code),
                fields: vec!["שם:".into(), "תאריך:".into()],
                instructions: String::new(),
                rule: Some(Rule::default()),
                by_hand: false,
                points: Default::default(),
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
                    points: false,
                    made_with: false,
                },
            },
            name: String::new(),
            skipped: BTreeSet::new(),
            template: None,
        };
        doc.sheet.write_instructions();
        doc
    }

    /// A copy to be saved as a sheet of its own.
    pub fn duplicate(&self) -> SheetDoc {
        let mut copy = self.clone();
        copy.sheet.id = new_id();
        copy
    }

    /// A test from before the small questions: a question that is now divided into them becomes all of them.
    pub fn divide(&mut self, catalog: &Catalog) {
        let mut next = max_uid(&self.sheet) + 1;
        for item in &mut self.sheet.items {
            let Item::Question { uid, question_id, number, title } = item else { continue };
            if catalog.question_by_id(question_id).is_some() {
                continue;
            }
            let small: Vec<_> = catalog.small_questions(question_id).collect();
            let Some(first) = small.first() else { continue };
            let part = |ix: &QuestionIx| {
                next += 1;
                SmallPart { uid: next - 1, question_id: catalog.question(*ix).id.clone() }
            };
            // The title was that of an arbitrary one of them, unless the user wrote it.
            let own = !catalog.taxonomy().topics.iter().any(|t| t.he == *title);
            *item = Item::Small {
                uid: *uid,
                number: *number,
                title: if own { std::mem::take(title) } else { String::new() },
                choose: catalog.question(*first).small.and_then(|s| s.choose),
                note: None,
                parts: small.iter().map(part).collect(),
            };
        }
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
        Item::Chapter { uid, .. } | Item::Question { uid, .. } | Item::Small { uid, .. } | Item::PageBreak { uid } => {
            *uid
        }
    }
}

fn max_uid(sheet: &Sheet) -> u64 {
    let parts = sheet.items.iter().flat_map(|i| i.questions()).map(|q| q.0);
    sheet.items.iter().map(item_uid).chain(parts).max().unwrap_or(0)
}

/// The item with this `uid`, or the question of which this small one is a part.
fn holds(item: &Item, uid: u64) -> bool {
    item_uid(item) == uid || item.questions().iter().any(|q| q.0 == uid)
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
    Note(u64),
    Number(u64),
    Points(u64),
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
    pub fn new(mut doc: SheetDoc) -> SheetEditor {
        doc.sheet.settle();
        let next_uid = max_uid(&doc.sheet) + 1;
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
    /// For a small question, that of the question it is in.
    pub fn index_of(&self, uid: u64) -> Option<usize> {
        self.doc.sheet.items.iter().position(|i| holds(i, uid))
    }

    /// Its place among the items, or among the small questions of its question.
    pub fn place_of(&self, uid: u64) -> Option<usize> {
        let item = &self.doc.sheet.items[self.index_of(uid)?];
        if item_uid(item) == uid { self.index_of(uid) } else { item.questions().iter().position(|q| q.0 == uid) }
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
        let kept: BTreeSet<u64> = next.sheet.items.iter().map(item_uid).collect();
        next.sheet.points.retain(|uid, _| kept.contains(uid));
        next.sheet.write_instructions();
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
        let v = v.into();
        self.change(Some(Typing::Instructions), |d| {
            d.sheet.by_hand |= d.sheet.instructions != v;
            d.sheet.instructions = v;
        });
    }
    /// Whether the instructions follow the questions.
    pub fn set_automatic(&mut self, on: bool) {
        self.change(None, |d| {
            d.sheet.by_hand = !on;
            d.sheet.rule.get_or_insert_default();
        });
    }
    /// How many questions are answered, in the usual words of the instructions.
    pub fn set_answers(&mut self, n: usize) {
        self.change(None, |d| {
            if d.sheet.by_hand {
                if let Some(text) = instructions::with_answers(&d.sheet.instructions, n) {
                    d.sheet.instructions = text;
                }
            } else if let Some(rule) = &mut d.sheet.rule {
                (rule.answers, rule.points) = (n as u32, None);
            }
        });
    }
    /// Points of one question; `None` = its share of what the others leave.
    pub fn set_points(&mut self, uid: u64, points: Option<u32>) {
        self.change(Some(Typing::Points(uid)), |d| {
            match points {
                Some(p) => d.sheet.points.insert(uid, p.min(100)),
                None => d.sheet.points.remove(&uid),
            };
        });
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
                    Item::Chapter { uid: u, text }
                    | Item::Question { uid: u, title: text, .. }
                    | Item::Small { uid: u, title: text, .. }
                        if *u == uid =>
                    {
                        *text = v.into();
                        return;
                    }
                    _ => {}
                }
            }
        });
    }

    /// The line under the title of small questions. Written as it would be by itself, it follows their number again.
    pub fn set_note(&mut self, uid: u64, v: impl Into<String>) {
        let v = v.into();
        self.change(Some(Typing::Note(uid)), |d| {
            for item in &mut d.sheet.items {
                if let Item::Small { uid: u, choose, note, parts, .. } = item
                    && *u == uid
                {
                    *note = (v != auto_note(*choose, parts.len())).then_some(v);
                    return;
                }
            }
        });
    }
    /// How many of the small questions are to be answered; `None` = all. A line written by hand gives way to it.
    pub fn set_choose(&mut self, uid: u64, v: Option<u32>) {
        self.change(None, |d| {
            for item in &mut d.sheet.items {
                if let Item::Small { uid: u, choose, note, parts, .. } = item
                    && *u == uid
                {
                    *choose = v.filter(|&n| n > 0 && (n as usize) < parts.len());
                    *note = None;
                }
            }
        });
    }

    // Items

    fn numbers(&self) -> impl Iterator<Item = u32> {
        numbers(&self.doc.sheet)
    }

    /// The item holding this question or an identical one.
    pub fn find_question(&self, lib: &Library, q: QuestionIx) -> Option<u64> {
        let catalog = lib.catalog();
        let canonical = catalog.question(q).canonical;
        self.doc.sheet.items.iter().flat_map(Item::questions).find_map(|(uid, id)| {
            let ix = catalog.question_by_id(id)?;
            (catalog.question(ix).canonical == canonical).then_some(uid)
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
        if question.small.is_some()
            && let Some(index) = items.iter().position(|i| matches!(i, Item::Small { .. }))
        {
            return self.add_small(index, question.id.clone());
        }
        // The first question names the paper, unless the line was already changed by hand.
        let paper = lib.catalog().exam(question.exam);
        let untouched = numbers_of(items).next().is_none()
            && paper.own.is_none()
            && self.doc.template.is_none()
            && lib.catalog().exams().iter().any(|e| paper_line(e.units, &e.code) == self.doc.sheet.subtitle);
        let subtitle = untouched.then(|| paper_line(paper.units, &paper.code));
        let index = match at {
            Placement::End => items.len(),
            Placement::At(i) => i.min(items.len()),
            // Small questions come first, as in the exams that have them.
            Placement::Auto if question.small.is_some() => {
                let own = |i: &Item| matches!(i, Item::Chapter { text, .. } if is_of_small(text));
                items.iter().position(own).map_or_else(|| first_index(items), |i| i + 1)
            }
            Placement::Auto => auto_index(items, self.chapter_here(lib, q)),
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
        let item = match question.small {
            None => Item::Question { uid, question_id: question.id.clone(), number, title: lib.default_title(q) },
            Some(_) => Item::Small {
                uid: self.take_uid(),
                number,
                title: String::new(),
                choose: None,
                note: None,
                parts: vec![SmallPart { uid, question_id: question.id.clone() }],
            },
        };
        self.change(None, |d| {
            set_numbers(&mut d.sheet.items[index..], later);
            d.sheet.items.insert(index, item);
            if let Some(line) = subtitle {
                d.sheet.subtitle = line;
            }
        });
        Added { uid, index, number }
    }

    /// The chapter of the question, counted as in the paper that this test was laid out after: the papers that begin
    /// with a chapter of small questions have the others one place later.
    fn chapter_here(&self, lib: &Library, q: QuestionIx) -> Option<u32> {
        let c = lib.catalog();
        let question = c.question(q);
        let chapter = question.chapter?;
        if self.doc.template.is_none() {
            return Some(chapter);
        }
        let first = c.questions_of(question.exam).next().and_then(|q| c.question(q).chapter_title.as_deref());
        let here = self.doc.sheet.items.iter().any(|i| matches!(i, Item::Chapter { text, .. } if is_of_small(text)));
        match (here, first.is_some_and(is_of_small)) {
            (true, false) => Some(chapter + 1),
            (false, true) => Some(chapter.saturating_sub(1).max(1)),
            _ => Some(chapter),
        }
    }

    /// At the end of the small questions that are item `index`.
    fn add_small(&mut self, index: usize, question_id: String) -> Added {
        let uid = self.take_uid();
        self.change(None, |d| {
            if let Item::Small { parts, .. } = &mut d.sheet.items[index] {
                parts.push(SmallPart { uid, question_id });
            }
        });
        Added { uid, index, number: self.doc.sheet.items[index].number().unwrap_or(0) }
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

    /// The other questions keep their numbers. The last small question takes the question it is in along. False when
    /// there is no such item.
    pub fn remove(&mut self, uid: u64) -> bool {
        self.change(None, |d| {
            d.sheet.items.retain_mut(|i| match i {
                Item::Small { uid: whole, choose, parts, .. } if *whole != uid => {
                    parts.retain(|p| p.uid != uid);
                    *choose = choose.filter(|&n| (n as usize) < parts.len());
                    !parts.is_empty()
                }
                i => item_uid(i) != uid,
            })
        })
    }

    /// Moves a small question to place `index` among the others of its question. False when `uid` is none.
    fn move_small(&mut self, uid: u64, index: usize) -> bool {
        self.change(None, |d| {
            for item in &mut d.sheet.items {
                if let Item::Small { parts, .. } = item
                    && let Some(from) = parts.iter().position(|p| p.uid == uid)
                {
                    let part = parts.remove(from);
                    parts.insert(index.min(parts.len()), part);
                }
            }
        })
    }

    fn is_small(&self, uid: u64) -> bool {
        self.index_of(uid).is_some_and(|i| item_uid(&self.doc.sheet.items[i]) != uid)
    }

    /// Moves an item so that it ends up at `index`. Numbers stay as they are. A small question moves among the others
    /// of its question.
    pub fn move_item(&mut self, uid: u64, index: usize) -> bool {
        if self.is_small(uid) {
            return self.move_small(uid, index);
        }
        let Some(from) = self.index_of(uid) else { return false };
        self.change(None, |d| {
            let item = d.sheet.items.remove(from);
            d.sheet.items.insert(index.min(d.sheet.items.len()), item);
        })
    }

    /// Like [`Self::move_item`], but the numbers keep their places and the questions move past them: 1, 3, 4 stays
    /// 1, 3, 4. This is what dragging does.
    pub fn move_past_numbers(&mut self, uid: u64, index: usize) -> bool {
        if self.is_small(uid) {
            return self.move_small(uid, index);
        }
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
                if let Item::Question { uid: u, number: n, .. } | Item::Small { uid: u, number: n, .. } = item {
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
    items.iter().filter_map(Item::number)
}
fn set_numbers(items: &mut [Item], new: impl IntoIterator<Item = u32>) {
    let numbers = items.iter_mut().filter_map(|i| match i {
        Item::Question { number, .. } | Item::Small { number, .. } => Some(number),
        _ => None,
    });
    numbers.zip(new).for_each(|(n, new)| *n = new);
}

/// A chapter of small questions, by its heading.
pub(crate) fn is_of_small(title: &str) -> bool {
    title.contains("שאלות קצרות")
}

/// Before the first question, under the headings above it.
fn first_index(items: &[Item]) -> usize {
    let question = items.iter().position(|i| i.number().is_some());
    let heading = items.iter().position(|i| matches!(i, Item::Chapter { .. })).map(|i| i + 1);
    question.or(heading).unwrap_or(items.len())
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
    fn names() {
        let taken = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        assert_eq!(free_name(&[]), "מבחן 1");
        assert_eq!(free_name(&taken(&["מבחן 1", "מבחן 3", "מתכונת", "מבחן 2 ב"])), "מבחן 2");
        assert!(is_free_name("מבחן 12") && !is_free_name("מבחן ") && !is_free_name("מבחן 1 ב"));
        assert_eq!(copy_name("א", &taken(&["א"])), "עותק של א");
        assert_eq!(copy_name("א", &taken(&["א", "עותק של א"])), "עותק של א (2)");
        assert_eq!(copy_name("עותק של א", &taken(&["עותק של א"])), "עותק של א (2)");
        assert_eq!(copy_name("עותק של א (2)", &taken(&["עותק של א", "עותק של א (2)"])), "עותק של א (3)");
        assert_eq!(copy_name("עותק של עותק של א", &[]), "עותק של א");
        assert_eq!(copy_name("א (2)", &[]), "עותק של א (2)");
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
    fn instructions_follow_until_written_by_hand() {
        let (mut e, u) = filled(4);
        assert_eq!(e.sheet().instructions, "ענו על __שלוש__ מן השאלות 1–4 (לכל שאלה – {33 1/3} נקודות).");
        e.set_number(u[3], 5);
        assert!(e.sheet().instructions.contains("1–5"));
        e.remove(u[0]);
        assert!(e.sheet().instructions.starts_with("ענו על __כל__ השאלות 2–5"));
        assert!(e.undo() && e.sheet().instructions.contains("מן השאלות 1–5"), "one step");
        e.set_answers(2);
        assert!(e.sheet().instructions.contains("__שתיים__") && e.sheet().instructions.contains("50 נקודות"));
        e.set_instructions("ענו על שתיים מן השאלות 1–5.");
        e.remove(u[0]);
        assert_eq!(e.sheet().instructions, "ענו על שתיים מן השאלות 1–5.");
        e.set_answers(1);
        assert_eq!(e.sheet().instructions, "ענו על אחת מן השאלות 1–5.");
        e.set_automatic(true);
        assert!(e.sheet().instructions.starts_with("ענו על __שתיים__ מן השאלות 2–5"));
    }

    #[test]
    fn instructions_of_tests_from_before_there_were_rules() {
        let old = |text: &str| {
            let mut json = serde_json::to_value(filled(4).0.doc()).unwrap();
            let map = json.as_object_mut().unwrap();
            map.insert("instructions".into(), text.into());
            map.remove("rule");
            map.remove("by_hand");
            SheetEditor::new(serde_json::from_value(json).unwrap())
        };
        let usual = "ענו על __שלוש__ מן השאלות 1–5, על שאלה __אחת__ לפחות מכל פרק (לכל שאלה – {33 1/3} נקודות).";
        let mut e = old(usual);
        assert_eq!(e.sheet().instructions, usual, "nothing changes by opening it");
        e.insert_page_break(0);
        assert!(e.sheet().instructions.contains("1–4"));
        let mut e = old("ענו על הכול.");
        e.insert_page_break(0);
        assert_eq!(e.sheet().instructions, "ענו על הכול.");
    }

    #[test]
    fn points_make_a_hundred() {
        let (mut e, u) = filled(3);
        let points = |e: &SheetEditor| e.sheet().points_of().into_iter().map(|p| p.1).collect::<Vec<_>>();
        assert_eq!(points(&e), ["34", "33", "33"]);
        e.set_points(u[1], Some(50));
        assert_eq!((points(&e), e.sheet().points_total()), (vec!["25".into(), "50".into(), "25".into()], Some(100)));
        e.set_answers(2);
        assert_eq!((points(&e), e.sheet().points_total()), (vec!["50".into(), "50".into(), "50".into()], None));
        e.set_answers(3);
        e.remove(u[1]);
        assert_eq!(points(&e), ["50", "50"]);
        assert!(e.sheet().points.is_empty());
        e.set_options(Options { points: true, ..e.sheet().options.clone() });
        assert!(e.sheet().instructions.ends_with("(הניקוד רשום ליד כל שאלה)."));
    }

    // Small questions. Question 1 of exam 35007-2006-1 and question 4 of 35582-2023-8 are divided for these.

    fn small_lib() -> Library {
        let mut b = small_bundle();
        for (exam, number) in [("35007-2006-1", 1), ("35582-2023-8", 4)] {
            let file = b.questions.iter_mut().find(|f| f.exam_id == exam).unwrap();
            let whole = file.questions.iter().position(|q| q.number == number).unwrap();
            let whole = file.questions.remove(whole);
            file.questions.extend((1..=4).map(|n| crate::data::QuestionEntry {
                id: crate::data::question_id(exam, number, Some(n)),
                small: Some(crate::data::Small { n, of: 4, choose: Some(2) }),
                ..whole.clone()
            }));
        }
        Library::new(Catalog::new(b), Default::default())
    }

    fn small(e: &SheetEditor) -> (u32, Vec<String>, String) {
        let found = e.sheet().items.iter().find_map(|i| match i {
            Item::Small { number, choose, note, parts, .. } => {
                let ids = parts.iter().map(|p| p.question_id.clone()).collect();
                Some((*number, ids, note.clone().unwrap_or_else(|| auto_note(*choose, parts.len()))))
            }
            _ => None,
        });
        found.unwrap()
    }

    #[test]
    fn small_questions_of_any_exam_make_one_question() {
        let l = small_lib();
        let q = |id: &str| l.catalog().question_by_id(id).unwrap();
        let mut e = SheetEditor::new(SheetDoc::new(5, "35571"));
        let ordinary = e.add_question(&l, q("35582-2023-6-q1"), Placement::Auto).unwrap();
        assert_eq!(ordinary.number, 1);
        let a = e.add_question(&l, q("35582-2023-8-q4-3"), Placement::Auto).unwrap();
        // It comes first, under the heading, and the other question makes room.
        assert_eq!((a.index, a.number), (1, 1));
        assert_eq!(e.sheet().items[2].number(), Some(2));
        let b = e.add_question(&l, q("35007-2006-1-q1-1"), Placement::Auto).unwrap();
        let c = e.add_question(&l, q("35007-2006-1-q1-2"), Placement::Auto).unwrap();
        assert_eq!((b.number, c.number, b.index, c.index), (1, 1, 1, 1));
        let (number, ids, note) = small(&e);
        assert_eq!((number, ids.len(), note.as_str()), (1, 3, "ענו על כל הסעיפים א–ג."));
        assert_eq!(e.find_question(&l, q("35007-2006-1-q1-1")), Some(b.uid));
        assert!(e.add_question(&l, q("35007-2006-1-q1-1"), Placement::Auto).is_err());

        // Moving one keeps it in the question.
        assert_eq!((e.place_of(c.uid), e.index_of(c.uid)), (Some(2), Some(1)));
        assert!(e.move_past_numbers(c.uid, 0));
        assert_eq!(small(&e).1, ["35007-2006-1-q1-2", "35582-2023-8-q4-3", "35007-2006-1-q1-1"]);
        assert!(!e.move_past_numbers(c.uid, 0));

        let whole = item_uid(&e.sheet().items[1]);
        e.set_choose(whole, Some(2));
        assert_eq!(small(&e).2, "ענו על __שניים__ משלושת הסעיפים א–ג.");
        assert!(e.remove(a.uid));
        assert_eq!(small(&e).2, "ענו על כל הסעיפים א–ב.", "two of two is all of them");
        e.set_note(whole, "בחרו אחד.");
        assert_eq!(small(&e).2, "בחרו אחד.");
        e.set_note(whole, "ענו על כל הסעיפים א–ב.");
        assert!(matches!(&e.sheet().items[1], Item::Small { note: None, .. }));

        // The last one takes the question along, and undo brings all back.
        assert!(e.remove(b.uid) && e.remove(c.uid));
        assert_eq!(e.sheet().items.iter().filter(|i| i.number().is_some()).count(), 1);
        assert!(e.undo() && e.undo());
        assert_eq!(small(&e).1.len(), 2);
        assert!(e.remove(whole));
        assert!(!e.sheet().items.iter().any(|i| matches!(i, Item::Small { .. })));

        // Saved and opened again, new uids stay apart from those of the small questions.
        e.undo();
        let text = serde_json::to_string(e.doc()).unwrap();
        let mut again = SheetEditor::new(serde_json::from_str(&text).unwrap());
        assert_eq!(again.doc(), e.doc());
        let new = again.add_question(&l, q("35007-2006-1-q1-4"), Placement::Auto).unwrap();
        assert!(new.uid > c.uid);
    }

    #[test]
    fn an_old_test_gets_the_small_questions_of_its_question() {
        let l = small_lib();
        let mut doc = SheetDoc::new(5, "35571");
        let item = |uid, id: &str, title: &str| Item::Question {
            uid,
            question_id: id.into(),
            number: uid as u32,
            title: title.into(),
        };
        doc.sheet.items =
            vec![item(1, "35007-2006-1-q1", "וקטורים"), item(2, "35007-2006-1-q2", ""), item(3, "gone-q1", "x")];
        doc.divide(l.catalog());
        let e = SheetEditor::new(doc.clone());
        let (number, ids, note) = small(&e);
        assert_eq!((number, ids.len(), note.as_str()), (1, 4, "ענו על __שניים__ מארבעת הסעיפים א–ד."));
        assert!(matches!(&e.sheet().items[0], Item::Small { title, .. } if title.is_empty()));
        assert!(matches!(&e.sheet().items[1], Item::Question { uid: 2, .. }));
        assert!(matches!(&e.sheet().items[2], Item::Question { uid: 3, .. }), "unknown ones stay as they are");
        let before = doc.clone();
        doc.divide(l.catalog());
        assert_eq!(doc, before);
    }

    #[test]
    fn notes_for_any_number() {
        assert_eq!(auto_note(None, 1), "");
        assert_eq!(auto_note(Some(1), 2), "ענו על __אחד__ משני הסעיפים א–ב.");
        assert_eq!(auto_note(Some(11), 20), "ענו על __11__ מ־20 הסעיפים א–כ.");
        assert_eq!(auto_note(Some(9), 4), "ענו על כל הסעיפים א–ד.");
    }
}
