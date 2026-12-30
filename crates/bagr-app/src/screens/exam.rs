//! One exam: a box per question, tag editing, solutions, and beside it what is in the test. The screen exists once;
//! what it shows changes with the active tab, and what a tab has to remember is in [`Memory`]. It also shows questions of
//! many exams: those like another one, and those that the user kept.

mod extras;
mod find;
mod geometry;
mod solution;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use bagr_core::catalog::{ExamIx, QuestionIx, Small};
use bagr_core::data::Exam;
use bagr_core::download::DownloadError;
use bagr_core::labels::{chapter_label, difficulty, exam_label, letter, question_label, short_code, short_exam};
use bagr_core::library::{LEVELS, Library, ReviewReason};
use bagr_core::pdfs::PdfKind;
use bagr_core::search::Filter;
use bagr_core::sheet::Item;
use slint::platform::Key;
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, Timer, VecModel};

use crate::app::{App, Event, Renumbered};
use crate::pictures::{NoPicture, Picture, Subject, Ticket};
use crate::shortcuts::latin;
use crate::tabs::{Content, TEST, TabId};
use crate::words::{num, questions};
use crate::{ExamBox, ExamFile, ExamNotice, ExamPage, ExamSideItem, ExamSolution, ExamTag, ExamView, LevelStep};
use geometry::Column;
use solution::Plan;

/// The row number of the solution of the whole exam, and of the exam's own PDF.
const WHOLE: i32 = -1;
const EXAM_FILE: i32 = -2;
/// The pages of the user's own answer are counted from here.
const MINE: i32 = 1000;
/// How many similar questions are shown.
const SIMILAR: usize = 24;
const UNDIVIDED: &str = "לא חולקה לשאלות, לכן מוצגים העמודים כמו שהם";
const NOT_DIVIDED: &str = "לא הצלחנו לחלק את הבגרות הזאת לשאלות, לכן מוצגים העמודים שלה כמו שהם.";
/// Tags in the head of a box before "ועוד 3".
const TAGS: usize = 5;
/// How long the window must keep its size before pictures are drawn again.
const SETTLED: Duration = Duration::from_millis(140);

/// What a tab remembers while another one is on show.
#[derive(Default)]
struct Memory {
    offset: f32,
    all_tags: HashSet<usize>,
    /// Open solutions by row, with the last page that is shown.
    solutions: HashMap<i32, u32>,
    editing: Option<usize>,
    /// Boxes in which folders are being chosen.
    keeping: HashSet<usize>,
    /// Boxes in which the user's own answer is open.
    answers: HashSet<usize>,
}

/// A solution that is open.
struct Open {
    plan: Plan,
    pages: Rc<VecModel<ExamPage>>,
    slots: Vec<Slot>,
}

/// Something that is drawn only while it is near the visible part.
#[derive(Default)]
struct Slot {
    near: bool,
    ticket: Option<Ticket>,
}

struct Row {
    q: QuestionIx,
    picture: Slot,
    solution: Option<Open>,
    mine: Option<extras::Mine>,
}

#[derive(Default)]
struct State {
    /// The tab the screen was filled for; 0 when no exam is on show.
    tab: TabId,
    exam: Option<ExamIx>,
    /// Or these are questions of many exams.
    list: Option<Content>,
    /// The folder on show, and the one that a question was put into last.
    folder: usize,
    last_folder: usize,
    /// Words of an own answer that are not written yet.
    typed: Option<(QuestionIx, String)>,
    typing: Timer,
    dialog: bool,
    rows: Vec<Row>,
    boxes: Rc<VecModel<ExamBox>>,
    whole: Option<Open>,
    /// Of a box, in logical pixels.
    box_width: f32,
    scale: f32,
    column: Column,
    side: Rc<VecModel<ExamSideItem>>,
    tabs: HashMap<TabId, Memory>,
    /// The question to go to in the tab that is about to be filled.
    wanted: Option<QuestionIx>,
    /// This tab was just asked for from the table, so it starts at the first match.
    asked: Option<TabId>,
    /// Downloads that failed, until they are tried again.
    failed: HashMap<(PdfKind, ExamIx), String>,
    /// Counts changes of the size, to act on the last one.
    resizes: u64,
    /// The box that N last went to, until the user scrolls.
    at: Option<usize>,
}

impl State {
    fn memory(&mut self) -> &mut Memory {
        self.tabs.entry(self.tab).or_default()
    }
    fn open(&mut self, row: i32) -> Option<&mut Open> {
        if row == WHOLE { self.whole.as_mut() } else { self.rows.get_mut(row as usize)?.solution.as_mut() }
    }
    fn slot(&mut self, row: i32, page: i32) -> Option<&mut Slot> {
        if page < 0 {
            self.rows.get_mut(row as usize).map(|r| &mut r.picture)
        } else if page >= MINE {
            self.rows.get_mut(row as usize)?.mine.as_mut()?.slots.get_mut((page - MINE) as usize)
        } else {
            self.open(row)?.slots.get_mut(page as usize)
        }
    }
    fn question(&self, row: i32) -> Option<QuestionIx> {
        self.rows.get(row as usize).map(|r| r.q)
    }
    /// Pixels of the screen inside the border of a box.
    fn inside(&self) -> u32 {
        ((self.box_width - 2.0) * self.scale).round().max(1.0) as u32
    }
    /// Width of a solution page: a margin of 16 and a border of 1 at each side, see `SolutionPanel`.
    fn page_width(&self) -> u32 {
        ((self.box_width - 2.0 - 34.0) * self.scale).round().max(1.0) as u32
    }
}

thread_local!(static STATE: RefCell<State> = RefCell::default());

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    STATE.with_borrow_mut(f)
}

pub fn wire(app: &App) {
    let ui = app.ui();
    let view = ui.global::<ExamView>();
    view.set_side(with(|s| s.side.clone()).into());
    macro_rules! on {
        ($setter:ident, |$a:ident $(, $arg:ident)*| $body:expr) => {{
            let $a = app.clone();
            view.$setter(move |$($arg),*| $body);
        }};
    }
    on!(on_resized, |a, width| resized(&a, width));
    on!(on_near, |a, row, page, near| came_near(&a, row, page, near));
    on!(on_retry, |a, row, page| retry(&a, row, page));
    on!(on_change_own, |a| {
        if let Some(exam) = with(|s| s.exam) {
            super::own::change(&a, exam);
        }
    });
    on!(on_delete_own, |a| {
        if let Some(exam) = with(|s| s.exam) {
            super::own::remove(&a, exam);
        }
    });
    on!(on_add, |a, row| {
        if let Some(q) = with(|s| s.question(row)) {
            a.add_to_test(q);
        }
    });
    on!(on_remove, |a, row| {
        if let Some(q) = with(|s| s.question(row)) {
            // The button that was clicked is about to go, and must not take the keyboard with it.
            a.ui().invoke_drop_focus();
            a.remove_from_test(q);
        }
    });
    on!(on_more_tags, |a, row| {
        with(|s| s.memory().all_tags.insert(row as usize));
        refresh(&a);
    });
    on!(on_to_test, |a| a.activate(TEST));
    on!(on_leave_field, |a| a.ui().invoke_drop_focus());
    view.on_scrolled(|| with(|s| s.at = None));

    extras::wire(app);
    on!(on_solution, |a, row| toggle_solution(&a, row));
    on!(on_more_pages, |a, row| more_pages(&a, row));
    on!(on_file_action, |a, row| file_action(&a, row));

    on!(on_edit, |a, row, on| edit(&a, on.then_some(row as usize)));
    on!(on_confirm, |a, row| with_question(row, |q| a.edit_tags(q, |lib| lib.confirm_tags(q))));
    on!(on_revert, |a, row| with_question(row, |q| a.edit_tags(q, |lib| lib.revert_tags(q))));
    let step = |level: u8| LevelStep { level: level.into(), text: difficulty(level).into(), ..Default::default() };
    view.set_levels(ModelRc::new(VecModel::from_iter((1..=LEVELS).map(step))));
    on!(on_set_level, |a, row, level| {
        with_question(row, |q| a.edit_tags(q, |lib| lib.set_difficulty(q, level as u8)));
    });
    on!(on_set_summary, |a, row, text| {
        with_question(row, |q| a.edit_tags(q, |lib| lib.set_summary(q, text.into())));
    });
    on!(on_add_tag, |a, row, topic, id| change_tags(&a, row, topic, |tags| {
        if !tags.iter().any(|t| *t == id.as_str()) {
            tags.push(id.into());
        }
    }));
    on!(on_remove_tag, |a, row, topic, id| change_tags(&a, row, topic, |tags| {
        if !topic || tags.len() > 1 {
            tags.retain(|t| *t != id.as_str());
        }
    }));
    on!(on_main_topic, |a, row, id| change_tags(&a, row, true, |tags| {
        if let Some(at) = tags.iter().position(|t| *t == id.as_str()) {
            tags[..=at].rotate_right(1);
        }
    }));
    on!(on_suggest, |a, _row, topic, text, now| {
        let has = |id: &str| now.iter().any(|t| t.id == id);
        let found = find::suggest(a.library().catalog(), topic, &text, &has);
        let tag = |(id, text): (String, String)| ExamTag { id: id.into(), text: text.into(), r#match: false };
        ModelRc::new(VecModel::from_iter(found.into_iter().map(tag)))
    });
}

pub fn on_event(app: &App, event: &Event) {
    match event {
        Event::ExamOpened(id) => with(|s| s.asked = Some(*id)),
        Event::TabActivated(id) => {
            extras::flush(app);
            fill(app, *id);
        }
        Event::FavouritesChanged => {
            extras::show_folders(app);
            refresh(app);
        }
        Event::AnswerChanged(q) => {
            let (lib, c) = (app.library(), with(|s| s.rows.iter().map(|r| r.q).collect::<Vec<_>>()));
            let first = |q: QuestionIx| lib.catalog().question(q).canonical;
            let same: Vec<_> = (0..c.len()).filter(|&i| first(c[i]) == first(*q)).collect();
            for i in same {
                let open = with(|s| s.memory().answers.contains(&i));
                extras::update(app, i, open, app.own_answer(*q).as_ref(), true);
            }
            refresh(app);
        }
        Event::TabClosed(id) => with(|s| _ = s.tabs.remove(id)),
        Event::Ready => fill_side(app),
        Event::TestChanged => {
            fill_side(app);
            refresh(app);
        }
        Event::ArchiveChanged(moved) => renumber(app, moved),
        // Tag edits are followed by it too.
        Event::FilterChanged => refresh(app),
        Event::PdfArrived(kind, exam) => {
            with(|s| s.failed.remove(&(*kind, *exam)));
            show_files(app);
            draw_all(app);
        }
        Event::PdfFailed(kind, exam, error) => {
            with(|s| s.failed.insert((*kind, *exam), explain(error)));
            show_files(app);
        }
        Event::DownloadsChanged => show_files(app),
        Event::TagsChanged(_) => {}
    }
}

pub fn on_key(app: &App, text: &SharedString, ctrl: bool, shift: bool, alt: bool) -> bool {
    let is = |k: Key| *text == SharedString::from(k);
    let ui = app.ui();
    let view = ui.global::<ExamView>();
    if alt || ctrl {
        return false;
    }
    if latin(text) == Some('n') {
        next_box(app, !shift);
        return true;
    }
    if is(Key::Escape) {
        if with(|s| s.memory().editing.is_some()) {
            edit(app, None);
        } else if app.filter().is_active() {
            app.edit_filter(|f| *f = Filter { hide_duplicates: f.hide_duplicates, ..Default::default() });
        } else {
            return false;
        }
        return true;
    }
    let (page, bottom, offset) = (view.get_page(), view.get_bottom(), view.get_offset());
    let step = page - 60.0;
    let to = if is(Key::PageDown) || (text == " " && !shift) {
        offset + step
    } else if is(Key::PageUp) || text == " " {
        offset - step
    } else if is(Key::DownArrow) {
        offset + 60.0
    } else if is(Key::UpArrow) {
        offset - 60.0
    } else if is(Key::Home) {
        0.0
    } else if is(Key::End) {
        bottom
    } else {
        return false;
    };
    with(|s| s.at = None);
    view.set_offset(to.clamp(0.0, bottom.max(0.0)));
    true
}

// ---- filling ----

fn fill(app: &App, tab: TabId) {
    let ui = app.ui();
    let view = ui.global::<ExamView>();
    let content = app.tabs().get(tab).map(|t| t.content);
    let asked = with(|s| s.asked.take()) == Some(tab);
    if with(|s| s.tab) == tab && !asked {
        return; // It is on show already.
    }
    // Pictures of a tab that is not on show are given up; the cache keeps the recent ones.
    let known = with(|s| {
        if s.tab != 0 {
            s.memory().offset = view.get_offset();
        }
        s.tab = 0;
        s.exam = None;
        s.rows.clear();
        s.whole = None;
        s.at = None;
        s.tabs.contains_key(&tab)
    });
    with(|s| s.list = None);
    let exam = match content {
        Some(Content::Exam(exam)) => Some(exam),
        Some(Content::Similar(_) | Content::Favourites) => None,
        _ => {
            view.set_boxes(Default::default());
            view.set_whole(Default::default());
            return;
        }
    };
    let list = content.filter(|_| exam.is_none());
    view.set_list(list.is_some());
    view.set_kept(list == Some(Content::Favourites));
    {
        let lib = app.library();
        let c = lib.catalog();
        let rows = on_show(app, content);
        with(|s| {
            s.tab = tab;
            s.exam = exam;
            s.list = list;
            if list.is_some() {
                // They may be others than before.
                *s.memory() = Memory { offset: s.memory().offset, ..Default::default() };
            }
            let row = |q| Row { q, picture: Slot::default(), solution: None, mine: None };
            s.rows = rows.into_iter().map(row).collect();
            s.boxes = Rc::new(VecModel::from(vec![ExamBox::default(); s.rows.len()]));
            let (plans, whole): (Vec<_>, _) =
                (s.rows.iter().map(|r| solution::of_question(c, r.q)).collect(), exam.and_then(|e| solution::of_exam(c, e)));
            let open = s.memory().solutions.clone();
            let again = |row: i32, plan: Option<Plan>| Some(Open::new(plan?, *open.get(&row)?));
            s.whole = again(WHOLE, whole);
            for (i, plan) in plans.into_iter().enumerate() {
                s.rows[i].solution = again(i as i32, plan);
            }
            for i in 0..s.side.row_count() {
                if let Some(item) = s.side.row_data(i).filter(|i| i.fresh) {
                    s.side.set_row_data(i, ExamSideItem { fresh: false, ..item });
                }
            }
        });
        view.set_own(exam.is_some_and(|e| c.exam(e).own.is_some()));
        if let Some(Content::Similar(q)) = list {
            view.set_title("שאלות דומות".into());
            view.set_subtitle(format!("דומות ל: {}", lib.source_label(q)).into());
        } else if list.is_some() {
            view.set_title("שאלות ששמרתי".into());
        }
    }
    if let Some(exam) = exam {
        let lib = app.library();
        let c = lib.catalog();
        let e = c.exam(exam);
        view.set_title(if e.own.is_some() { sitting(e) } else { format!("בגרות {}", sitting(e)) }.into());
        let count = c.question_count(exam);
        let pages = c.questions_of(exam).next().is_some_and(|q| c.question(q).is_page());
        let count = if pages { UNDIVIDED.into() } else { questions(count) };
        let sub = match (&e.own, e.units) {
            (None, units) => format!("שאלון {} • {} יחידות לימוד • {}", num(short_code(&e.code)), num(units), count),
            (_, 0) => format!("מבחן שהוספתי • {count}"),
            (_, units) => format!("מבחן שהוספתי • {} יחידות לימוד • {count}", num(units)),
        };
        view.set_subtitle(sub.into());
    }
    extras::show_folders(app);
    measure(app);
    refresh(app);
    view.set_wanted(-1);
    view.set_top(-1);
    view.set_boxes(with(|s| s.boxes.clone()).into());
    view.set_offset(with(|s| s.memory().offset));
    if let Some(q) = with(|s| s.wanted.take()) {
        let row = with(|s| s.rows.iter().position(|r| r.q == q));
        if let Some(i) = row {
            go_to(app, i, false);
        }
    } else if (asked || !known) && exam.is_some() {
        let first = with(|s| s.boxes.iter().position(|b| b.r#match));
        if let Some(i) = first {
            go_to(app, i, false);
        }
    }
    // One that failed waits for the user to try again.
    if let Some(exam) = exam.filter(|e| !with(|s| s.failed.contains_key(&(PdfKind::Exam, *e)))) {
        app.fetch(PdfKind::Exam, exam);
    }
    show_files(app);
}

/// The questions of the tab, in order.
fn on_show(app: &App, content: Option<Content>) -> Vec<QuestionIx> {
    let lib = app.library();
    let c = lib.catalog();
    match content {
        Some(Content::Exam(exam)) => c.questions_of(exam).collect(),
        Some(Content::Similar(q)) => lib.similar(q, SIMILAR),
        Some(Content::Favourites) => {
            let favourites = app.favourites();
            let folder = with(|s| {
                s.folder = s.folder.min(favourites.folders.len() - 1);
                s.folder
            });
            // The last one kept comes first.
            favourites.folders[folder].questions.iter().rev().filter_map(|id| c.question_by_id(id)).collect()
        }
        _ => Vec::new(),
    }
}

/// Reads the questions of the tab on show again.
fn refill(app: &App) {
    let tab = with(|s| std::mem::take(&mut s.tab));
    if tab != 0 {
        fill(app, tab);
    }
}

/// After its exam was opened, or while it is being opened.
fn go_to_question(app: &App, q: QuestionIx) {
    let row = with(|s| s.rows.iter().position(|r| r.q == q).filter(|_| s.exam.is_some()));
    match row {
        Some(i) => go_to(app, i, false),
        None => with(|s| s.wanted = Some(q)),
    }
}

/// The archive changed. What is on show stays as it is, unless this exam itself is another one now.
fn renumber(app: &App, moved: &Renumbered) {
    let count = |exam| app.library().catalog().questions_of(exam).len();
    let offset = app.ui().global::<ExamView>().get_offset();
    let refill = with(|s| {
        s.failed = s.failed.drain().filter_map(|((k, e), why)| Some(((k, moved.exam(e)?), why))).collect();
        s.typed = s.typed.take().and_then(|(q, text)| Some((moved.question(q)?, text)));
        if s.list.is_some() {
            return Some(std::mem::take(&mut s.tab));
        }
        let old = s.exam?;
        let mut same = true;
        let mut open = |o: &mut Option<Open>| {
            if let Some(o) = o {
                moved.exam(o.plan.exam).map_or_else(|| same = false, |e| o.plan.exam = e);
            }
        };
        open(&mut s.whole);
        s.rows.iter_mut().for_each(|r| open(&mut r.solution));
        for r in &mut s.rows {
            moved.question(r.q).map_or_else(|| same = false, |q| r.q = q);
        }
        s.exam = moved.exam(old);
        if same && s.exam.is_some_and(|e| count(e) == s.rows.len()) {
            return None;
        }
        // It was divided into other questions: what was remembered about its rows is wrong now.
        let tab = std::mem::take(&mut s.tab);
        s.tabs.insert(tab, Memory { offset, ..Default::default() });
        Some(tab)
    });
    if let Some(tab) = refill {
        fill(app, tab);
    }
}

/// `קיץ 2023, מועד ב׳`
fn sitting(e: &Exam) -> String {
    let mut label = exam_label(e);
    if label.ends_with("מועד ב") {
        label.push('׳');
    }
    label
}

/// `פרק ראשון` and what it is about. The papers write it in several ways, or only what it is about.
fn chapter(number: Option<u32>, title: Option<&str>) -> (String, String) {
    let title = title.unwrap_or_default().trim();
    let (name, about) = match title.split_once(['–', '—']) {
        Some((name, about)) => (name.trim(), about.trim()),
        None if title.starts_with("פרק") => (title, ""),
        None => ("", title),
    };
    match (name, number) {
        ("", Some(n)) => (chapter_label(n as usize), about.into()),
        ("", None) => (about.into(), String::new()),
        _ => (name.into(), about.into()),
    }
}

/// The old model if nothing changed, so that what is on screen stays.
fn keep(old: &ModelRc<ExamTag>, new: Vec<ExamTag>) -> ModelRc<ExamTag> {
    if old.row_count() == new.len() && old.iter().eq(new.iter().cloned()) {
        old.clone()
    } else {
        ModelRc::new(VecModel::from(new))
    }
}

/// Everything but pictures and downloads, from the archive, the search and the test.
fn refresh(app: &App) {
    if with(|s| s.tab) == 0 {
        return;
    }
    let (exam, in_list) = with(|s| (s.exam, s.list.is_some()));
    let ui = app.ui();
    let view = ui.global::<ExamView>();
    let (lib, filter, results) = (app.library(), app.filter(), app.results());
    let c = lib.catalog();
    let words = exam.map(|e| find::words_about_questions(c, e, &filter.text)).unwrap_or_default();
    let count = with(|s| s.rows.len());
    let mut matches = 0;
    let (mut last_chapter, mut last_match) = (None, None);
    for i in 0..count {
        let (q, all_tags, editing, open, old) = with(|s| {
            let m = s.memory();
            let (all, editing) = (m.all_tags.contains(&i), m.editing == Some(i));
            (s.rows[i].q, all, editing, s.rows[i].solution.is_some(), s.boxes.row_data(i).unwrap_or_default())
        });
        let question = c.question(q);
        let tags = lib.tags(q);
        let is_match = !in_list && filter.is_active() && find::question_matches(&lib, &filter, &results, q);
        // Small questions count as the one question that they make.
        if is_match && question.small.is_none_or(|_| last_match != Some(question.number)) {
            matches += 1;
            last_match = Some(question.number);
        }

        let topic_tag = |t: &String| {
            let text = c.topic_label(t);
            let hit = is_match && find::tag_matches(filter.topics.contains(t), text, &words);
            ExamTag { id: t.into(), text: text.into(), r#match: hit }
        };
        let content_tag = |t: &String| {
            let text = c.content_label(t);
            let hit = is_match && find::tag_matches(filter.contents.contains(t), text, &words);
            ExamTag { id: t.into(), text: text.into(), r#match: hit }
        };
        let topics: Vec<_> = tags.topics.iter().map(topic_tag).collect();
        let contents: Vec<_> = tags.contents.iter().map(content_tag).collect();
        let mut shown = contents.clone();
        shown.sort_by_key(|t| !t.r#match);
        let fold = !all_tags && shown.len() > TAGS;
        if fold {
            shown.truncate(TAGS);
        }

        let here = (question.chapter, question.chapter_title.as_deref());
        let (name, about) = if last_chapter == Some(here) { Default::default() } else { chapter(here.0, here.1) };
        last_chapter = Some(here);
        let (name, about) = if in_list { source(&lib, q) } else { (name, about) };
        let about = match question.small.filter(|_| !in_list) {
            Some(Small { n: 1, of, choose: Some(choose) }) => {
                let about = if about.is_empty() { about } else { about + " • " };
                format!("{about}בשאלה {} עונים על {} מתוך {} סעיפים", num(question.number), num(choose), num(of))
            }
            _ => about,
        };

        let doubt = lib.review_reasons(q).into_iter().find_map(|r| match r {
            ReviewReason::Tags(note) => Some(note),
            ReviewReason::Untagged if question.is_page() => Some(NOT_DIVIDED.into()),
            ReviewReason::Untagged => Some("לשאלה הזאת עוד אין תגיות.".into()),
            ReviewReason::Cut(_) => None,
        });
        let ids = app.same_questions(q);
        let folders = extras::folders_of(app, &ids);
        let answer = app.own_answer(q);
        let (keeping, answering) =
            with(|s| (s.memory().keeping.contains(&i), s.memory().answers.contains(&i)));
        extras::update(app, i, answering, answer.as_ref(), false);
        let typed = with(|s| s.typed.as_ref().filter(|t| t.0 == q).map(|t| t.1.clone()));
        let new = ExamBox {
            similar: !question.is_page() && !tags.topics.is_empty() && with(|s| s.list) != Some(Content::Similar(q)),
            kept: folders.iter().any(|f| f.on),
            keeping,
            folders: match old.folders.iter().eq(folders.iter().cloned()) {
                true => old.folders.clone(),
                false => ModelRc::new(VecModel::from(folders)),
            },
            answered: answer.is_some(),
            answering,
            answer_text: typed.or(answer.map(|a| a.text)).unwrap_or_default().into(),
            answer_pages: with(|s| s.rows[i].mine.as_ref().map(|m| m.pages.clone().into())).unwrap_or_default(),
            number: match question.is_page() {
                true => format!("עמוד {}", num(question.number)),
                false => question_label(num(question.number), question.small),
            }
            .into(),
            topic: topics.iter().map(|t| t.text.as_str()).collect::<Vec<_>>().join(" • ").into(),
            topic_match: topics.iter().any(|t| t.r#match),
            chapter: name.into(),
            chapter_about: about.into(),
            level: tags.difficulty.into(),
            level_text: difficulty(tags.difficulty).into(),
            level_match: is_match && filter.levels.contains(&tags.difficulty),
            hidden_tags: if fold { contents.len() - TAGS } else { 0 } as i32,
            tags: keep(&old.tags, shown),
            r#match: is_match,
            added: app.in_test(q).is_some(),
            solution_label: solution::of_question(c, q).map(|p| p.button(open)).unwrap_or_default().into(),
            editing,
            edited: tags.edited,
            doubtful: doubt.is_some(),
            note: doubt.unwrap_or_default().into(),
            topics: keep(&old.topics, topics),
            contents: keep(&old.contents, contents),
            summary: tags.summary.into(),
            ..old.clone()
        };
        if new != old {
            with(|s| s.boxes.clone()).set_row_data(i, new);
        }
    }
    view.set_found(match matches {
        0 => "".into(),
        1 => "שאלה אחת מתאימה לחיפוש".into(),
        n => format!("{} שאלות מתאימות לחיפוש", num(n)).into(),
    });
    let whole = exam.and_then(|e| solution::of_exam(c, e)).map(|p| p.button(with(|s| s.whole.is_some())));
    view.set_whole_label(whole.unwrap_or_default().into());
}

/// Over a question in a list: where it is from.
fn source(lib: &Library, q: QuestionIx) -> (String, String) {
    let c = lib.catalog();
    let e = c.exam(c.question(q).exam);
    let about = match (&e.own, e.units) {
        (None, units) => format!("שאלון {} • {} יחידות לימוד", num(short_code(&e.code)), num(units)),
        _ => "מבחן שהוספתי".into(),
    };
    (sitting(e), about)
}

/// `572 • קיץ 2023 ב׳`
fn short_source(lib: &Library, id: &str) -> String {
    let c = lib.catalog();
    let Some(q) = c.question_by_id(id) else { return String::new() };
    let e = c.exam(c.question(q).exam);
    short_exam(e, |c| num(c))
}

fn fill_side(app: &App) {
    let model = with(|s| s.side.clone());
    let first = app.ui().global::<ExamView>().get_side_count().is_empty();
    let (lib, test) = (app.library(), app.test());
    let items: Vec<_> = test
        .sheet()
        .items
        .iter()
        .flat_map(|item| {
            let title = |id: &str| match item {
                Item::Question { title, .. } => title.clone(),
                _ => lib.catalog().question_by_id(id).map(|q| lib.default_title(q)).unwrap_or_default(),
            };
            let number = |i: u32| match (item, item.number()) {
                (Item::Small { .. }, Some(n)) => format!("{} {}", num(n), letter(i)),
                (_, n) => num(n.unwrap_or(0)),
            };
            let side = |((uid, id), i): ((u64, &str), u32)| ExamSideItem {
                uid: uid.to_string().into(),
                number: number(i).into(),
                title: title(id).into(),
                source: short_source(&lib, id).into(),
                fresh: !first,
            };
            item.questions().into_iter().zip(1..).map(side).collect::<Vec<_>>()
        })
        .collect();
    let count = test.sheet().items.iter().filter(|i| i.number().is_some()).count();
    let view_count = if items.is_empty() { "עוד לא נוספו שאלות".into() } else { questions(count) };
    app.ui().global::<ExamView>().set_side_count(view_count.into());
    for i in (0..model.row_count()).rev() {
        if model.row_data(i).is_some_and(|old| !items.iter().any(|n| n.uid == old.uid)) {
            model.remove(i);
        }
    }
    for (i, mut item) in items.into_iter().enumerate() {
        match model.row_data(i) {
            Some(old) if old.uid == item.uid => {
                item.fresh = old.fresh;
                if old != item {
                    model.set_row_data(i, item);
                }
            }
            _ => {
                // It moved, or is new.
                if let Some(at) = model.iter().position(|old| old.uid == item.uid) {
                    model.remove(at);
                    item.fresh = false;
                }
                app.ui().global::<ExamView>().set_side_newest(i as i32);
                model.insert(i, item);
            }
        }
    }
}

// ---- size and pictures ----

fn resized(app: &App, width: f32) {
    let scale = app.ui().window().scale_factor();
    let turn = with(|s| {
        if (s.box_width, s.scale) == (width, scale) {
            return None;
        }
        s.box_width = width;
        s.scale = scale;
        s.resizes += 1;
        Some(s.resizes)
    });
    let Some(turn) = turn else { return };
    if measure(app) {
        // While the edge of the window is dragged, the old pictures are stretched.
        let app = app.clone();
        Timer::single_shot(SETTLED, move || {
            if with(|s| s.resizes) == turn {
                draw_all(&app);
            }
        });
    } else {
        draw_all(app);
    }
}

/// Places the text column and sets the heights of all boxes. True if there was a size before.
fn measure(app: &App) -> bool {
    if with(|s| s.tab) == 0 {
        return false;
    }
    let lib = app.library();
    let c = lib.catalog();
    let rows: Vec<_> = with(|s| s.rows.iter().map(|r| r.q).collect());
    let (column, scale, before) = with(|s| {
        if s.box_width <= 0.0 {
            return (Column::default(), 1.0, s.column);
        }
        let over = geometry::overhang(rows.iter().flat_map(|q| &c.question(*q).segments));
        let before = s.column;
        s.column = geometry::column(s.inside(), s.scale, over);
        (s.column, s.scale, before)
    });
    if column.width == 0 {
        return false;
    }
    let ui = app.ui();
    let view = ui.global::<ExamView>();
    view.set_column_x(column.x as i32);
    view.set_column_w(column.width as i32);
    let boxes = with(|s| s.boxes.clone());
    for (i, q) in rows.into_iter().enumerate() {
        let height = geometry::height(&c.question(q).segments, column.width, scale) as i32;
        if let Some(b) = boxes.row_data(i).filter(|b| b.height != height) {
            boxes.set_row_data(i, ExamBox { height, ..b });
        }
    }
    before.width > 0
}

fn came_near(app: &App, row: i32, page: i32, near: bool) {
    let known = with(|s| {
        s.slot(row, page).map(|slot| {
            slot.near = near;
            slot.ticket = None;
        })
    });
    match (known, near) {
        (None, _) => {}
        (_, true) => draw(app, row, page),
        (_, false) => forget(row, page),
    }
}

/// Draws one picture, if it is near.
fn draw(app: &App, row: i32, page: i32) {
    let wanted = with(|s| {
        if s.box_width <= 0.0 {
            return None;
        }
        let (question_width, page_width, tab) = (s.column.width, s.page_width(), s.tab);
        if page < 0 {
            let r = s.rows.get(row as usize).filter(|r| r.picture.near)?;
            return Some((Subject::Question(r.q), question_width, tab));
        }
        if page >= MINE {
            s.slot(row, page).filter(|slot| slot.near)?;
            let r = &s.rows[row as usize];
            let mine = r.mine.as_ref()?;
            let at = (page - MINE) as usize;
            let subject = Subject::OwnAnswer(r.q, at as u32, mine.pdf.clone()?, mine.answer.segments.get(at)?.clone());
            return Some((subject, page_width, tab));
        }
        let o = s.open(row)?;
        o.slots.get(page as usize).filter(|slot| slot.near)?;
        let subject = match o.plan.number {
            Some(n) => Subject::Answer(o.plan.exam, n, o.plan.small),
            None => Subject::SolutionPage(o.plan.exam, o.plan.pages.start() + page as u32),
        };
        Some((subject, page_width, tab))
    });
    let Some((subject, width, tab)) = wanted else { return };
    let ticket = app.picture(subject, width, move |app, result| {
        if with(|s| s.tab) == tab {
            if page < 0 && matches!(result, Err(NoPicture::NotHere)) {
                fetch_for(app, row);
            }
            if page < 0 { show_question(row, result) } else { show_page(row, page, result) }
        }
    });
    with(|s| {
        if let Some(slot) = s.slot(row, page) {
            slot.ticket = Some(ticket);
        }
    });
}

/// In a list every question may need another exam. It is downloaded when the question comes near.
fn fetch_for(app: &App, row: i32) {
    let Some(q) = with(|s| s.question(row).filter(|_| s.list.is_some())) else { return };
    let exam = app.library().catalog().question(q).exam;
    if !with(|s| s.failed.contains_key(&(PdfKind::Exam, exam))) {
        app.fetch(PdfKind::Exam, exam);
        show_files(app);
    }
}

/// The first question near the visible part whose exam is not here.
fn waiting(app: &App) -> Option<ExamIx> {
    let near: Vec<_> = with(|s| s.rows.iter().filter(|r| r.picture.near).map(|r| r.q).collect());
    let lib = app.library();
    near.into_iter().map(|q| lib.catalog().question(q).exam).find(|&e| !app.has_pdf(PdfKind::Exam, e))
}

/// After a change of the size, or when a file has arrived.
fn draw_all(app: &App) {
    let (rows, (pages, mine)) = with(|s| {
        let pages = |o: &Option<Open>| o.as_ref().map_or(0, |o| o.slots.len());
        let mut all = vec![(WHOLE, pages(&s.whole))];
        all.extend(s.rows.iter().enumerate().map(|(i, r)| (i as i32, pages(&r.solution))));
        let mine = |(i, r): (usize, &Row)| (i as i32, r.mine.as_ref().map_or(0, |m| m.slots.len()));
        (s.rows.len() as i32, (all, s.rows.iter().enumerate().map(mine).collect::<Vec<_>>()))
    });
    for (row, count) in pages {
        for page in 0..count as i32 {
            again(app, row, page);
        }
    }
    for (row, count) in mine {
        for page in 0..count as i32 {
            again(app, row, MINE + page);
        }
    }
    for row in 0..rows {
        again(app, row, -1);
    }
}

fn again(app: &App, row: i32, page: i32) {
    let near = with(|s| s.slot(row, page).is_some_and(|slot| slot.near));
    if near { draw(app, row, page) } else { forget(row, page) }
}

/// The pages that this one is among, and its place there.
fn page_model(row: i32, page: i32) -> Option<(Rc<VecModel<ExamPage>>, usize)> {
    with(|s| match page {
        MINE.. => Some((s.rows.get(row as usize)?.mine.as_ref()?.pages.clone(), (page - MINE) as usize)),
        _ => s.open(row).map(|o| (o.pages.clone(), page as usize)),
    })
}

/// Gives the memory of a picture back.
fn forget(row: i32, page: i32) {
    if page < 0 {
        let boxes = with(|s| s.boxes.clone());
        if let Some(b) = boxes.row_data(row as usize).filter(|b| b.loaded) {
            boxes.set_row_data(row as usize, ExamBox { loaded: false, picture: Image::default(), ..b });
        }
    } else if let Some((pages, at)) = page_model(row, page)
        && let Some(p) = pages.row_data(at).filter(|p| p.loaded)
    {
        pages.set_row_data(at, ExamPage { loaded: false, picture: Image::default(), ..p });
    }
}

fn show_question(row: i32, result: Result<Picture, NoPicture>) {
    let boxes = with(|s| s.boxes.clone());
    let Some(old) = boxes.row_data(row as usize) else { return };
    let new = match result {
        Ok(p) => ExamBox {
            picture: p.image,
            loaded: true,
            pic_x: p.column_x as i32,
            pic_w: p.width as i32,
            pic_h: p.height as i32,
            column: p.column_width as i32,
            problem: "".into(),
            ..old
        },
        // The line above the desk says that the exam is not here yet.
        Err(NoPicture::NotHere) => ExamBox { loaded: false, problem: "".into(), ..old },
        Err(NoPicture::Hidden | NoPicture::Broken(_)) => ExamBox {
            loaded: false,
            picture: Image::default(),
            problem: "לא הצלחנו להציג את השאלה הזאת.".into(),
            ..old
        },
    };
    boxes.set_row_data(row as usize, new);
}

fn show_page(row: i32, page: i32, result: Result<Picture, NoPicture>) {
    let Some((pages, at)) = page_model(row, page) else { return };
    let Some(old) = pages.row_data(at) else { return };
    let new = match result {
        Ok(p) => ExamPage {
            ratio: p.height as f32 / p.width.max(1) as f32,
            picture: p.image,
            loaded: true,
            problem: "".into(),
        },
        Err(NoPicture::NotHere) => ExamPage { loaded: false, problem: "".into(), ..old },
        Err(NoPicture::Hidden | NoPicture::Broken(_)) => ExamPage {
            loaded: false,
            picture: Image::default(),
            problem: "לא הצלחנו להציג את העמוד הזה.".into(),
            ..old
        },
    };
    pages.set_row_data(at, new);
}

fn retry(app: &App, row: i32, page: i32) {
    app.ui().invoke_drop_focus();
    if page < 0 {
        let boxes = with(|s| s.boxes.clone());
        if let Some(b) = boxes.row_data(row as usize) {
            boxes.set_row_data(row as usize, ExamBox { problem: "".into(), ..b });
        }
    } else if let Some((pages, at)) = page_model(row, page)
        && let Some(p) = pages.row_data(at)
    {
        pages.set_row_data(at, ExamPage { problem: "".into(), ..p });
    }
    draw(app, row, page);
}

// ---- solutions and files ----

impl Open {
    /// `end` = the last page to show; it cannot go beyond what may be shown.
    fn new(plan: Plan, end: u32) -> Open {
        let mut open = Open { plan, pages: Rc::default(), slots: Vec::new() };
        open.grow(end);
        open
    }

    fn grow(&mut self, end: u32) {
        let start = *self.plan.pages.start();
        let end = end.clamp(start, self.plan.last);
        self.plan.pages = start..=end;
        while self.slots.len() < (end - start + 1) as usize {
            self.slots.push(Slot::default());
            // Until it is known better.
            self.pages.push(ExamPage { ratio: self.plan.ratio, ..Default::default() });
        }
    }

    fn describe(&self, app: &App) -> ExamSolution {
        let lib = app.library();
        ExamSolution {
            shown: true,
            heading: self.plan.heading().into(),
            twin: self.plan.twin_line(lib.catalog()).into(),
            notice: notice(app, PdfKind::Solution, self.plan.exam),
            pages: self.pages.clone().into(),
            more: *self.plan.pages.end() < self.plan.last,
        }
    }
}

fn plan(app: &App, row: i32) -> Option<Plan> {
    let lib = app.library();
    let c = lib.catalog();
    if row == WHOLE {
        solution::of_exam(c, with(|s| s.exam)?)
    } else {
        solution::of_question(c, with(|s| s.question(row))?)
    }
}

fn toggle_solution(app: &App, row: i32) {
    let Some(plan) = plan(app, row) else { return };
    let exam = plan.exam;
    let opened = with(|s| {
        let slot = if row == WHOLE { &mut s.whole } else { &mut s.rows[row as usize].solution };
        if slot.take().is_some() {
            s.memory().solutions.remove(&row);
            return false;
        }
        let end = *plan.pages.end();
        *slot = Some(Open::new(plan, end));
        s.memory().solutions.insert(row, end);
        true
    });
    app.ui().global::<ExamView>().set_reveal(opened);
    if opened {
        with(|s| s.failed.remove(&(PdfKind::Solution, exam)));
        app.fetch(PdfKind::Solution, exam);
    }
    refresh(app);
    show_files(app);
}

fn more_pages(app: &App, row: i32) {
    with(|s| {
        let Some(o) = s.open(row) else { return };
        o.grow(*o.plan.pages.end() + 1);
        let end = *o.plan.pages.end();
        s.memory().solutions.insert(row, end);
    });
    app.ui().invoke_drop_focus();
    show_files(app);
}

fn explain(e: &DownloadError) -> String {
    match e {
        DownloadError::Network(_) => "ההורדה נכשלה: אין חיבור לאתר משרד החינוך. כדאי לבדוק את החיבור לאינטרנט.".into(),
        DownloadError::Status(code) => format!("ההורדה נכשלה: אתר משרד החינוך החזיר שגיאה {}.", num(code)),
        DownloadError::Mismatch => "ההורדה נכשלה: הקובץ באתר משרד החינוך השתנה, ולכן לא נשמר.".into(),
        DownloadError::Disk(_) => "לא הצלחנו לשמור את הקובץ במחשב. כדאי לבדוק שיש מקום בדיסק.".into(),
        DownloadError::NotHttps | DownloadError::Cancelled => "ההורדה נכשלה.".into(),
    }
}

fn notice(app: &App, kind: PdfKind, exam: ExamIx) -> ExamNotice {
    let line = |file, part, text: String| ExamNotice { file, part, text: text.into() };
    if app.has_pdf(kind, exam) {
        return line(ExamFile::Here, 1.0, String::new());
    }
    let id = app.library().catalog().exam(exam).id.clone();
    let what = if kind == PdfKind::Exam { "הבגרות" } else { "הפתרון" };
    if app.downloads().is_coming(kind, &id) {
        let status = app.downloads().status();
        let now = status.current == Some((kind, id));
        let text = if now {
            format!("מורידים את {what} מאתר משרד החינוך")
        } else {
            format!("{what} בתור להורדה")
        };
        return line(ExamFile::Coming, if now { status.part } else { 0.0 }, text);
    }
    match with(|s| s.failed.get(&(kind, exam)).cloned()) {
        Some(why) => line(ExamFile::Failed, 0.0, why),
        None => line(ExamFile::Absent, 0.0, format!("{what} עוד לא במחשב.")),
    }
}

/// Where the exam and the open solutions are: here, on their way, failed or not asked for.
fn show_files(app: &App) {
    if with(|s| s.tab) == 0 {
        return;
    }
    let ui = app.ui();
    let view = ui.global::<ExamView>();
    let file = with(|s| s.exam).or_else(|| waiting(app));
    view.set_notice(file.map(|e| notice(app, PdfKind::Exam, e)).unwrap_or_default());
    // `describe` asks the state itself, so the solutions are taken out for a moment.
    let whole = with(|s| s.whole.take());
    view.set_whole(whole.as_ref().map(|o| o.describe(app)).unwrap_or_default());
    with(|s| s.whole = whole);
    let boxes = with(|s| s.boxes.clone());
    for i in 0..boxes.row_count() {
        let open = with(|s| s.rows[i].solution.take());
        let solution = open.as_ref().map(|o| o.describe(app)).unwrap_or_default();
        with(|s| s.rows[i].solution = open);
        if let Some(b) = boxes.row_data(i).filter(|b| b.solution != solution) {
            boxes.set_row_data(i, ExamBox { solution, ..b });
        }
    }
}

fn file_action(app: &App, row: i32) {
    let file = if row == EXAM_FILE {
        with(|s| s.exam).or_else(|| waiting(app)).map(|e| (PdfKind::Exam, e))
    } else {
        with(|s| s.open(row).map(|o| (PdfKind::Solution, o.plan.exam)))
    };
    let Some((kind, exam)) = file else { return };
    if notice(app, kind, exam).file == ExamFile::Coming {
        app.stop_downloads();
    } else {
        with(|s| s.failed.remove(&(kind, exam)));
        app.fetch(kind, exam);
        if with(|s| s.list.is_some()) && kind == PdfKind::Exam {
            // The others failed for the same reason.
            with(|s| s.failed.retain(|(k, _), _| *k != PdfKind::Exam));
            draw_all(app);
        }
    }
    show_files(app);
}

/// Before the program ends.
pub fn finish(app: &App) {
    extras::flush(app);
}

#[cfg(feature = "harness")]
pub use extras::attach as attach_answer;

// ---- tags ----

fn with_question(row: i32, f: impl FnOnce(QuestionIx)) {
    if let Some(q) = with(|s| s.question(row)) {
        f(q);
    }
}

fn edit(app: &App, row: Option<usize>) {
    with(|s| s.memory().editing = row);
    let ui = app.ui();
    ui.global::<ExamView>().set_reveal(row.is_some());
    ui.invoke_drop_focus();
    refresh(app);
}

fn change_tags(app: &App, row: i32, topic: bool, change: impl FnOnce(&mut Vec<String>)) {
    with_question(row, |q| {
        let mut tags = {
            let lib = app.library();
            let t = lib.tags(q);
            if topic { t.topics.to_vec() } else { t.contents.to_vec() }
        };
        change(&mut tags);
        // Every tag comes from the taxonomy, so this cannot fail.
        let _ = app.edit_tags(q, |lib| if topic { lib.set_topics(q, tags) } else { lib.set_contents(q, tags) });
    });
}

// ---- moving ----

fn go_to(app: &App, row: usize, focus: bool) {
    with(|s| s.at = Some(row));
    let ui = app.ui();
    let view = ui.global::<ExamView>();
    view.set_wanted_focus(focus);
    view.set_wanted(row as i32);
}

/// The next or previous question; with a search on, the next match.
fn next_box(app: &App, forward: bool) {
    let top = app.ui().global::<ExamView>().get_top();
    let to = with(|s| {
        let from = s.at.map_or(top, |i| i as i32);
        let searching = s.boxes.iter().any(|b| b.r#match);
        let mut fit = (0..s.rows.len()).filter(|&i| !searching || s.boxes.row_data(i).is_some_and(|b| b.r#match));
        if forward { fit.find(|&i| i as i32 > from) } else { fit.rfind(|&i| (i as i32) < from) }
    });
    if let Some(i) = to {
        go_to(app, i, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chapters() {
        let of = |n, t| chapter(n, t);
        let s = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(of(Some(1), Some("פרק ראשון – וקטורים")), s("פרק ראשון", "וקטורים"));
        assert_eq!(of(Some(2), Some("פרק שני — גדילה ודעיכה, פונקציות")), s("פרק שני", "גדילה ודעיכה, פונקציות"));
        assert_eq!(of(Some(2), Some("וקטורים")), s("פרק שני", "וקטורים"));
        assert_eq!(of(Some(1), Some("פרק ראשון")), s("פרק ראשון", ""));
        assert_eq!((of(Some(3), None), of(None, None)), (s("פרק שלישי", ""), s("", "")));
    }

    #[test]
    fn notes_are_in_hebrew() {
        let lib = Library::new(bagr_core::catalog::Catalog::embedded(), Default::default());
        for (i, q) in lib.catalog().questions().iter().enumerate() {
            for r in lib.review_reasons(bagr_core::catalog::QuestionIx(i as u32)) {
                if let ReviewReason::Tags(note) = r {
                    assert!(note.chars().any(|c| ('א'..='ת').contains(&c)), "{}: {note}", q.id);
                }
            }
        }
    }

    #[test]
    fn a_solution_never_grows_beyond_its_last_page() {
        let lib = Library::new(bagr_core::catalog::Catalog::embedded(), Default::default());
        let c = lib.catalog();
        let q = solution::of_question(c, c.question_by_id("35582-2022-6-q1").unwrap()).unwrap();
        let mut open = Open::new(q, 1);
        open.grow(2);
        assert_eq!((open.plan.pages.clone(), open.slots.len()), (1..=1, 1), "an answer is one picture");
        let mut open = Open::new(solution::of_exam(c, c.exam_by_id("35582-2022-6").unwrap()).unwrap(), 1);
        assert_eq!((open.plan.pages.clone(), open.slots.len()), (1..=1, 1));
        open.grow(2);
        open.grow(3);
        assert_eq!((open.plan.pages.clone(), open.slots.len(), open.pages.row_count()), (1..=2, 2, 2));
    }
}
