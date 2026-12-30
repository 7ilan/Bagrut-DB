//! The test being built: `ui/screens/my-test*.slint`. The page shown is the PDF that would be saved now, made again after
//! every change; a text is changed in a field that lies over its place on the page.
//!
//! `my_test/list.rs` has the geometry of the list, `wording.rs` the texts, `preview.rs` the pages, `files.rs` saving and
//! opening, `output.rs` what goes out, `print.rs` the print screen and `saved.rs` the list of saved tests.

mod build;
pub mod files;
mod list;
mod output;
mod preview;
pub mod print;
mod saved;
mod wording;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use bagr_core::editor::item_uid;
use bagr_core::labels::{letter, question_label, short_exam};
use bagr_core::instructions;
use bagr_core::pdfs::PdfKind;
use bagr_core::sheet::{Item, Scaling, Sheet, auto_note};
use bagr_pdf::Part;
use slint::platform::Key;
use slint::{ComponentHandle, Model, SharedString, VecModel};

use crate::app::{App, Event};
use crate::tabs::{TABLE, TEST};
use crate::words::{num, questions};
use crate::{ItemKind, NoticeKind, PageEdit, TestItem, TestPage, TestView};

#[cfg(feature = "harness")]
pub use output::save_to;
#[cfg(feature = "harness")]
pub use preview::{PANICS, last_update, pages};

/// A text being changed on the page.
struct Editing {
    part: Part,
    /// What the field holds; `None` until the user types.
    typed: Option<String>,
}

#[derive(Default)]
struct State {
    items: Rc<VecModel<TestItem>>,
    pages: Rc<VecModel<TestPage>>,
    /// Of the test that is shown.
    sheet: String,
    selected: Option<u64>,
    /// Being dragged, and the place it would get.
    drag: Option<(u64, usize)>,
    editing: Option<Editing>,
    preview: preview::Preview,
    output: output::Output,
    print: print::Print,
    build: build::Build,
}

thread_local!(static STATE: RefCell<State> = RefCell::default());

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    STATE.with_borrow_mut(f)
}

pub fn wire(app: &App) {
    print::wire(app);
    build::wire(app);
    let ui = app.ui();
    let view = ui.global::<TestView>();
    with(|s| {
        view.set_items(s.items.clone().into());
        view.set_pages(s.pages.clone().into());
    });
    /// `on!(name(args) => |app| body)`: a callback with a handle of its own.
    macro_rules! on {
        ($name:ident, |$app:ident $(, $arg:ident)*| $body:expr) => {{
            let a = app.clone();
            view.$name(move |$($arg),*| {
                let $app = &a;
                $body;
            });
        }};
    }
    on!(on_select, |app, uid| {
        end_edit(app);
        app.ui().invoke_drop_focus();
        select(app, Some(uid as u64), true);
    });
    on!(on_edit_item, |app, uid| edit_item(app, uid as u64));
    on!(on_drag, |app, uid, y| drag(app, uid as u64, y));
    on!(on_step_choose, |app, uid, by| app.edit_test(|test, _| {
        let of = test.index_of(uid as u64).map(|i| test.sheet().items[i].questions().len() as i32).unwrap_or(0);
        let now = test.index_of(uid as u64).and_then(|i| chosen(&test.sheet().items[i])).map_or(of, |n| n as i32);
        test.set_choose(uid as u64, Some((now + by).clamp(1, of.max(1)) as u32));
    }));
    on!(on_drop, |app, uid| drop_item(app, uid as u64));
    on!(on_remove, |app, uid| remove(app, uid as u64));
    on!(on_set_number, |app, uid, text| {
        if let Some(n) = text.trim().parse().ok().filter(|n| (1..1000).contains(n)) {
            app.edit_test(|test, _| test.set_number(uid as u64, n));
        }
        app.edit_test(|test, _| test.end_typing());
    });
    on!(on_set_points, |app, uid, text| {
        let text = text.trim().to_owned();
        let points = text.parse::<u32>().ok().filter(|n| *n <= 100);
        // As it was calculated: that is not the user's number.
        let same = with(|s| s.items.iter().any(|i| i.uid == uid && !i.given && i.points == text.as_str()));
        if !same && (points.is_some() || text.is_empty()) {
            app.edit_test(|test, _| {
                test.set_points(uid as u64, points);
                test.end_typing();
            });
        }
    });
    on!(on_add_chapter, |app| insert(app, true));
    on!(on_add_page_break, |app| insert(app, false));
    on!(on_renumber, |app| {
        // The button goes away, and must not keep the keyboard.
        app.ui().invoke_drop_focus();
        app.edit_test(|test, _| test.renumber())
    });
    on!(on_seen, |app, width, offset, height| preview::seen(app, width, offset, height));
    on!(on_page_clicked, |app, page, x, y| page_clicked(app, page, x, y));
    on!(on_edit_spot, |app, id| if let Some(part) = part_of(&id) {
        edit(app, part)
    });
    on!(on_edited, |app, text| edited(app, &text));
    on!(on_edit_next, |app, forward| edit_next(app, forward));
    on!(on_end_typing, |app| app.edit_test(|test, _| test.end_typing()));
    on!(on_end_edit, |app| {
        end_edit(app);
        app.ui().invoke_drop_focus();
    });
    on!(on_zoom_by, |app, steps| preview::zoom(app, steps));

    on!(on_set_same_size, |app, on| {
        app.edit_test(|test, _| test.set_scaling(if on { Scaling::SameType } else { Scaling::FillWidth }))
    });
    on!(on_step_answers, |app, by| app.edit_test(|test, _| {
        if let Some(n) = answers(test.sheet()).and_then(|n| n.checked_add_signed(by as isize)).filter(|&n| n > 0) {
            test.set_answers(n);
        }
    }));
    on!(on_step_margin, |app, by| app.edit_test(|test, _| {
        let mut o = test.sheet().options.clone();
        o.margin_mm = (o.margin_mm.round() + 2.0 * by as f32).clamp(10.0, 40.0);
        test.set_options(o);
    }));
    on!(on_set_option, |app, name, on| set_option(app, &name, on));

    on!(on_undo, |app| app.undo());
    on!(on_redo, |app| app.redo());
    on!(on_save, |app| output::save(app));
    on!(on_print, |app| output::print(app));
    on!(on_notice_clicked, |app, first| {
        app.ui().invoke_drop_focus();
        output::notice_clicked(app, first);
    });
    on!(on_notice_closed, |app| {
        app.ui().invoke_drop_focus();
        output::notice_closed(app);
    });
    on!(on_show_saved, |app, on| saved::show(app, on));
    on!(on_new_test, |app| saved::new_test(app, None));
    on!(on_new_from, |app, code| saved::new_test(app, Some(&format!("35{code}"))));
    on!(on_open_test, |app, id| saved::open(app, &id));
    on!(on_rename_test, |app, id, name| saved::rename(app, &id, &name));
    on!(on_duplicate_test, |app, id| saved::duplicate(app, &id));
    on!(on_delete_test, |app, id| saved::delete(app, &id));
    on!(on_to_table, |app| app.activate(TABLE));
}

pub fn on_event(app: &App, event: &Event) {
    match event {
        Event::Ready => {
            fill(app);
            saved::show_templates(app);
            saved::look(app);
        }
        // A question of the test may have been unknown until now.
        Event::ArchiveChanged(_) => {
            output::archive_changed();
            fill(app);
            saved::show_templates(app);
        }
        Event::TestChanged => fill(app),
        Event::AnswerChanged(_) if app.test().sheet().options.answers => preview::refresh(app),
        Event::TabActivated(TEST) => preview::refresh(app),
        Event::TabActivated(_) => {
            end_edit(app);
            app.ui().global::<TestView>().invoke_show_saved(false);
            print::left(app);
        }
        Event::PdfArrived(kind, exam) if output::files(app).contains(&(*kind, *exam)) => {
            show_items(app);
            preview::refresh(app);
            output::arrived(app);
        }
        Event::PdfFailed(kind, exam, _) if output::files(app).contains(&(*kind, *exam)) => output::failed(app, *kind),
        _ => {}
    }
}

/// The rows of the list are as high as the text needs.
pub fn text_size_changed(app: &App) {
    if app.is_ready() {
        show_items(app);
    }
}

pub fn on_key(app: &App, text: &SharedString, ctrl: bool, shift: bool, alt: bool) -> bool {
    let is = |k: Key| *text == SharedString::from(k);
    let ui = app.ui();
    let view = ui.global::<TestView>();
    if print::is_open() {
        return !ctrl && !alt && print::on_key(app, text);
    }
    if build::is_open(app) {
        if is(Key::Escape) {
            build::show(app, false);
            return true;
        }
        return false;
    }
    if view.get_question_count() == 0 {
        return false;
    }
    if ctrl && !alt {
        match (crate::shortcuts::latin(text), shift) {
            (Some('s'), false) => output::save(app),
            (Some('p'), false) => output::print(app),
            (Some('+' | '='), _) => preview::zoom(app, 1),
            (Some('-'), _) => preview::zoom(app, -1),
            (Some('0'), false) => preview::zoom(app, 0),
            _ => return false,
        }
        return true;
    }
    if with(|s| s.editing.is_some()) {
        if is(Key::Escape) {
            end_edit(app);
            ui.invoke_drop_focus();
        }
        return is(Key::Escape);
    }
    if view.get_saved_open() {
        if is(Key::Escape) {
            view.invoke_show_saved(false);
        }
        return is(Key::Escape);
    }
    let selected = with(|s| s.selected);
    if is(Key::UpArrow) || is(Key::DownArrow) {
        let down = is(Key::DownArrow);
        if alt {
            if let Some(uid) = selected {
                app.edit_test(|test, _| {
                    let to = test.place_of(uid).and_then(|i| if down { Some(i + 1) } else { i.checked_sub(1) });
                    to.is_some_and(|to| test.move_past_numbers(uid, to))
                });
                select(app, Some(uid), true);
            }
        } else {
            let next = {
                let test = app.test();
                let items = list::uids(&test.sheet().items);
                let to = match selected.and_then(|uid| items.iter().position(|&u| u == uid)) {
                    Some(i) if down => (i + 1).min(items.len().saturating_sub(1)),
                    Some(i) => i.saturating_sub(1),
                    None if down => 0,
                    None => items.len().saturating_sub(1),
                };
                items.get(to).copied()
            };
            select(app, next, true);
        }
    } else if let (true, Some(uid)) = (is(Key::Delete), selected) {
        remove(app, uid);
    } else if let (true, Some(uid)) = (is(Key::Return), selected) {
        edit_item(app, uid);
    } else if is(Key::Escape) && selected.is_some() {
        select(app, None, false);
    } else if is(Key::PageDown) || is(Key::PageUp) {
        preview::turn_page(app, is(Key::PageDown));
    } else {
        return false;
    }
    true
}

// ---- showing ----

/// Everything, after the test changed or another one took its place.
fn fill(app: &App) {
    let ui = app.ui();
    let view = ui.global::<TestView>();
    let another = {
        let test = app.test();
        with(|s| {
            let another = s.sheet != test.sheet().id;
            if another {
                s.sheet = test.sheet().id.clone();
                (s.selected, s.editing) = (None, None);
            }
            s.selected = s.selected.filter(|&uid| test.index_of(uid).is_some());
            s.drag = None;
            another
        })
    };
    if another {
        close_editor(&view);
        view.set_offset(0.0);
        output::notice_closed(app);
    }
    {
        let test = app.test();
        let name = wording::plain(test.doc().display_name());
        view.set_name(if name.trim().is_empty() { "המבחן שלי" } else { name.trim() }.into());
        view.set_can_undo(test.can_undo());
        view.set_can_redo(test.can_redo());
        view.set_needs_renumbering(test.needs_renumbering());
        view.set_laid_out(test.doc().template.is_some());
    }
    view.set_selected(with(|s| s.selected.map_or(-1, |u| u as i32)));
    show_items(app);
    show_options(app);
    show_editor(app);
    preview::changed(app);
}

/// Changes `model` to `rows`, touching only what is different.
fn sync<T: Clone + PartialEq + 'static>(model: &VecModel<T>, rows: Vec<T>) {
    while model.row_count() > rows.len() {
        model.remove(model.row_count() - 1);
    }
    for (i, row) in rows.into_iter().enumerate() {
        if i == model.row_count() {
            model.push(row);
        } else if model.row_data(i).as_ref() != Some(&row) {
            model.set_row_data(i, row);
        }
    }
}

/// How many of the small questions are to be answered, if not all.
fn chosen(item: &Item) -> Option<u32> {
    if let Item::Small { choose, .. } = item { *choose } else { None }
}

/// Where a question comes from, and whether its exam is not here.
fn origin(app: &App, question_id: &str) -> (String, bool) {
    let lib = app.library();
    let c = lib.catalog();
    let Some(q) = c.question_by_id(question_id).map(|q| c.question(q)) else {
        return ("השאלה לא נמצאה".into(), true);
    };
    let exam = c.exam(q.exam);
    let number = question_label(num(q.number), q.small);
    let place = format!("{} • {number}", short_exam(exam, |c| num(c)));
    let missing = !app.has_pdf(PdfKind::Exam, q.exam);
    (if missing { format!("עוד לא הורדה: {place}") } else { place }, missing)
}

/// The rows of a question of small ones: itself, and then each of them.
fn describe_small(app: &App, item: &Item) -> Vec<TestItem> {
    let scale = app.settings().text_scale();
    let lib = app.library();
    let parts = item.questions();
    let of = parts.len() as i32;
    let small = |((uid, id), i): ((u64, &str), u32)| {
        let (source, missing) = origin(app, id);
        let title = lib.catalog().question_by_id(id).map(|q| lib.default_title(q)).unwrap_or_default();
        TestItem {
            uid: uid as i32,
            kind: ItemKind::Small,
            height: list::small_height(scale),
            letter: letter(i).into(),
            title: title.into(),
            source: source.into(),
            missing,
            ..Default::default()
        }
    };
    let whole = |title: &str| TestItem {
        uid: item_uid(item) as i32,
        kind: ItemKind::Question,
        height: list::head_height(item, scale),
        title: match wording::plain(title) {
            t if t.trim().is_empty() => "שאלות קצרות".into(),
            t => t.into(),
        },
        source: if of == 1 { "סעיף אחד".into() } else { format!("{} סעיפים", num(of)).into() },
        parts: of,
        choose: chosen(item).map_or(of, |n| n as i32),
        ..Default::default()
    };
    let title = if let Item::Small { title, .. } = item { title.as_str() } else { "" };
    std::iter::once(whole(title)).chain(parts.iter().copied().zip(1..).map(small)).collect()
}

fn describe(app: &App, item: &Item) -> TestItem {
    let uid = item_uid(item) as i32;
    let mut row = TestItem { uid, height: list::height(item, app.settings().text_scale()), ..Default::default() };
    match item {
        Item::Chapter { text, .. } => {
            row.kind = ItemKind::Chapter;
            row.title = wording::plain(text).into();
            let test = app.test();
            if test.index_of(item_uid(item)).is_some_and(|i| !test.sheet().is_printed(i)) {
                row.source = "ריק, לא יודפס".into();
            }
        }
        Item::PageBreak { .. } => {
            row.kind = ItemKind::PageBreak;
            row.title = "מכאן בעמוד חדש".into();
        }
        Item::Small { .. } => {}
        Item::Question { question_id, title, .. } => {
            row.kind = ItemKind::Question;
            row.title = match wording::plain(title) {
                t if t.trim().is_empty() => "ללא כותרת".into(),
                t => t.into(),
            };
            let (source, missing) = origin(app, question_id);
            (row.source, row.missing) = (source.into(), missing);
        }
    }
    row
}

/// The list. A row stays at its index of the model as long as its item exists, so that it can move there.
fn show_items(app: &App) {
    let (model, drag) = with(|s| (s.items.clone(), s.drag));
    let test = app.test();
    let items = &test.sheet().items;
    let points: HashMap<u64, String> = match test.sheet().options.points {
        true => test.sheet().points_of().into_iter().collect(),
        false => HashMap::new(),
    };
    let mut numbers = items.iter().filter_map(Item::number).collect::<Vec<_>>().into_iter();
    let count = numbers.len();
    let mut y = 0.0;
    let order = list::order(items, drag).into_iter();
    let mut rows: Vec<TestItem> = order
        .flat_map(|item| {
            // The numbers keep their places while the questions move.
            let number = if item.number().is_some() { numbers.next() } else { None };
            let mut rows = match &item {
                Item::Small { .. } => describe_small(app, &item),
                _ => vec![describe(app, &item)],
            };
            rows[0].number = number.unwrap_or_default() as i32;
            rows[0].points = points.get(&item_uid(&item)).map(|p| p.as_str().into()).unwrap_or_default();
            rows[0].given = test.sheet().points.contains_key(&item_uid(&item));
            rows
        })
        .enumerate()
        .map(|(place, row)| {
            let row = TestItem { place: place as i32, y, ..row };
            y += row.height;
            row
        })
        .collect();
    for i in (0..model.row_count()).rev() {
        let uid = model.row_data(i).map(|r| r.uid);
        match rows.iter().position(|r| Some(r.uid) == uid) {
            Some(at) => {
                let row = rows.remove(at);
                if model.row_data(i).as_ref() != Some(&row) {
                    model.set_row_data(i, row);
                }
            }
            None => drop(model.remove(i)),
        }
    }
    rows.into_iter().for_each(|r| model.push(r));
    let ui = app.ui();
    let view = ui.global::<TestView>();
    view.set_list_height(y);
    view.set_question_count(count as i32);
    show_summary(app);
}

fn show_summary(app: &App) {
    let ui = app.ui();
    let view = ui.global::<TestView>();
    let count = questions(view.get_question_count() as usize);
    let pages = with(|s| s.pages.row_count());
    if view.get_question_count() == 0 {
        return view.set_summary("עוד אין שאלות".into());
    }
    view.set_summary(match pages {
        0 => count.into(),
        1 => format!("{count}, עמוד אחד").into(),
        n => format!("{count}, {} עמודים", num(n)).into(),
    });
}

fn show_options(app: &App) {
    let ui = app.ui();
    let view = ui.global::<TestView>();
    let test = app.test();
    let sheet = test.sheet();
    let o = &sheet.options;
    view.set_same_size(o.scaling == Scaling::SameType);
    view.set_answers(answers(sheet).unwrap_or(0) as i32);
    let most = if sheet.by_hand { instructions::COUNTS.len() } else { sheet.question_count().clamp(1, 10) };
    view.set_answers_most(most as i32);
    view.set_automatic(!sheet.by_hand);
    view.set_margin(o.margin_mm.round() as i32);
    view.set_source(o.show_source);
    view.set_page_numbers(o.page_numbers);
    view.set_question_per_page(o.question_per_page);
    view.set_fields(!sheet.fields.is_empty());
    view.set_closing(!sheet.closing.trim().is_empty());
    view.set_answer_pages(o.answers);
    view.set_points(o.points);
    view.set_made_with(o.made_with);
    view.set_points_total(if o.points { sheet.points_total().map_or(-1, |n| n as i32) } else { -1 });
}

/// How many questions the instructions ask for, if they say it in words that can be changed.
fn answers(sheet: &Sheet) -> Option<usize> {
    match &sheet.rule {
        Some(rule) if !sheet.by_hand => Some(rule.answered(sheet.question_count() as u32) as usize).filter(|&n| n > 0),
        _ => instructions::answers(&sheet.instructions),
    }
}

fn set_option(app: &App, name: &str, on: bool) {
    app.edit_test(|test, _| {
        let mut o = test.sheet().options.clone();
        match name {
            "source" => o.show_source = on,
            "page-numbers" => o.page_numbers = on,
            "question-per-page" => o.question_per_page = on,
            "answers" => o.answers = on,
            "points" => o.points = on,
            "made-with" => o.made_with = on,
            "automatic" => return test.set_automatic(on),
            "fields" => test.set_fields(if on { vec!["שם:".into(), "תאריך:".into()] } else { Vec::new() }),
            "closing" => test.set_closing(if on { "בהצלחה!" } else { "" }),
            _ => {}
        }
        test.set_options(o);
        test.end_typing();
    });
    if name == "answers" {
        output::answers_wanted(app, on);
    }
}

// ---- the list ----

/// `scroll`: bring its place on the page into view. The list always shows it.
fn select(app: &App, uid: Option<u64>, scroll: bool) {
    with(|s| s.selected = uid);
    let ui = app.ui();
    let view = ui.global::<TestView>();
    view.set_selected(uid.map_or(-1, |u| u as i32));
    if let Some(row) = uid.and_then(|uid| with(|s| s.items.iter().find(|r| r.uid as u64 == uid))) {
        view.set_reveal_y(row.y);
        view.set_reveal_h(row.height);
        view.set_reveal_item(view.get_reveal_item() + 1);
    }
    preview::show_marks(app);
    if let (true, Some(uid)) = (scroll, uid) {
        preview::reveal(app, uid);
    }
}

fn drag(app: &App, uid: u64, y: f32) {
    let to = list::target(&app.test().sheet().items, uid, y, app.settings().text_scale());
    if with(|s| s.drag.replace((uid, to))) != Some((uid, to)) {
        show_items(app);
    }
}

fn drop_item(app: &App, uid: u64) {
    if let Some((_, to)) = with(|s| s.drag.take())
        && !app.edit_test(|test, _| test.move_past_numbers(uid, to))
    {
        show_items(app);
    }
    select(app, Some(uid), true);
}

fn remove(app: &App, uid: u64) {
    let what = {
        let test = app.test();
        let Some(i) = test.index_of(uid) else { return };
        match &test.sheet().items[i] {
            Item::Small { uid: whole, .. } if *whole != uid => "הסעיף הוסר מהמבחן",
            Item::Small { .. } => "השאלה הוסרה מהמבחן, עם כל הסעיפים שלה",
            Item::Question { .. } => "השאלה הוסרה מהמבחן",
            Item::Chapter { .. } => "כותרת הפרק הוסרה",
            Item::PageBreak { .. } => "מעבר העמוד הוסר",
        }
    };
    end_edit(app);
    app.ui().invoke_drop_focus();
    app.remove_item(uid, what);
}

/// A chapter heading or a page break before the selected item, else at the end.
fn insert(app: &App, chapter: bool) {
    let selected = with(|s| s.selected);
    let uid = app.edit_test(|test, _| {
        let end = test.sheet().items.len();
        let at = selected.and_then(|uid| test.index_of(uid)).unwrap_or(end);
        if chapter { test.insert_chapter(at, None) } else { test.insert_page_break(at) }
    });
    select(app, Some(uid), true);
}

// ---- texts on the page ----

fn id_of(part: Part) -> String {
    match part {
        Part::Title => "title".into(),
        Part::Subtitle => "subtitle".into(),
        Part::Instructions => "instructions".into(),
        Part::Closing => "closing".into(),
        Part::Field(i) => format!("field-{i}"),
        Part::Chapter(uid) => format!("chapter-{uid}"),
        Part::QuestionTitle(uid) | Part::Question(uid) => format!("question-{uid}"),
        Part::Note(uid) => format!("note-{uid}"),
        Part::Answer(uid) => format!("answer-{uid}"),
        Part::AnswersTitle => "answers-title".into(),
        Part::PageNumber => "page-number".into(),
        Part::MadeWith => "made-with".into(),
    }
}

fn part_of(id: &str) -> Option<Part> {
    Some(match id {
        "title" => Part::Title,
        "subtitle" => Part::Subtitle,
        "instructions" => Part::Instructions,
        "closing" => Part::Closing,
        _ => {
            let (kind, n) = id.split_once('-')?;
            let n: u64 = n.parse().ok()?;
            match kind {
                "field" => Part::Field(n as usize),
                "chapter" => Part::Chapter(n),
                "question" => Part::QuestionTitle(n),
                "note" => Part::Note(n),
                _ => return None,
            }
        }
    })
}

fn label_of(part: Part) -> &'static str {
    match part {
        Part::Title => "כותרת",
        Part::Subtitle => "כותרת משנה",
        Part::Field(_) => "שורה למילוי",
        Part::Instructions => "הוראות",
        Part::Chapter(_) => "כותרת פרק",
        Part::QuestionTitle(_) | Part::Question(_) => "כותרת השאלה",
        Part::Note(_) => "על כמה סעיפים עונים",
        Part::Closing => "סיום",
        Part::Answer(_) | Part::AnswersTitle => "תשובות",
        Part::PageNumber => "מספר עמוד",
        Part::MadeWith => "נוצר ב־Bagrut DB",
    }
}

/// The text in the markup of the sheet.
fn text_of(sheet: &Sheet, part: Part) -> Option<String> {
    let item = |uid| {
        sheet.items.iter().find(|i| item_uid(i) == uid).and_then(|i| match i {
            Item::Chapter { text, .. } | Item::Question { title: text, .. } | Item::Small { title: text, .. } => {
                Some(text.clone())
            }
            Item::PageBreak { .. } => None,
        })
    };
    match part {
        Part::Title => Some(sheet.title.clone()),
        Part::Subtitle => Some(sheet.subtitle.clone()),
        Part::Instructions => Some(sheet.instructions.clone()),
        Part::Closing => Some(sheet.closing.clone()),
        Part::Field(i) => sheet.fields.get(i).cloned(),
        Part::Chapter(uid) | Part::QuestionTitle(uid) => item(uid),
        Part::Note(uid) => sheet.items.iter().find_map(|i| match i {
            Item::Small { uid: u, choose, note, parts, .. } if *u == uid => {
                Some(note.clone().unwrap_or_else(|| auto_note(*choose, parts.len())))
            }
            _ => None,
        }),
        Part::Question(_) | Part::Answer(_) | Part::AnswersTitle | Part::PageNumber | Part::MadeWith => None,
    }
}

fn edit_item(app: &App, uid: u64) {
    let part = {
        let test = app.test();
        match test.index_of(uid).map(|i| &test.sheet().items[i]) {
            Some(Item::Question { .. }) => Part::QuestionTitle(uid),
            Some(Item::Small { uid: whole, .. }) if *whole == uid => Part::QuestionTitle(uid),
            Some(Item::Chapter { .. }) => Part::Chapter(uid),
            _ => return,
        }
    };
    edit(app, part);
}

fn edit(app: &App, part: Part) {
    end_edit(app);
    if text_of(app.test().sheet(), part).is_none() {
        return;
    }
    with(|s| s.editing = Some(Editing { part, typed: None }));
    let uid = match part {
        Part::Chapter(uid) | Part::QuestionTitle(uid) | Part::Note(uid) => Some(uid),
        _ => None,
    };
    select(app, uid, uid.is_some());
    show_editor(app);
}

/// Leaves the field where it was until it is gone: Slint would scroll after it.
fn close_editor(view: &TestView) {
    view.set_edit(PageEdit { open: false, ..view.get_edit() });
}

/// Puts the field where the text is now, which may have moved because of what was typed.
fn show_editor(app: &App) {
    let ui = app.ui();
    let view = ui.global::<TestView>();
    let old = view.get_edit();
    let Some((part, typed)) = with(|s| s.editing.as_ref().map(|e| (e.part, e.typed.clone()))) else {
        if old.open {
            close_editor(&view);
        }
        return;
    };
    let test = app.test();
    let Some(markup) = text_of(test.sheet(), part) else {
        with(|s| s.editing = None);
        close_editor(&view);
        return;
    };
    let id: SharedString = id_of(part).into();
    let mut e = PageEdit { open: true, id: id.clone(), label: label_of(part).into(), ..Default::default() };
    // What was typed stays as it is, unless the test changed in some other way, for example by undo.
    e.text = match typed.filter(|t| wording::from_field(t) == markup) {
        Some(t) => t,
        None => wording::to_field(&markup),
    }
    .into();
    (e.size, e.bold, e.centred) = match part {
        Part::Title => (23.0, true, true),
        Part::Subtitle => (14.0, false, true),
        Part::Chapter(_) => (17.0, true, true),
        Part::QuestionTitle(_) => (14.5, true, false),
        Part::Closing => (26.0, true, true),
        _ => (12.5, false, false),
    };
    e.multi_line = part == Part::Instructions;
    if let Part::QuestionTitle(uid) = part
        && let Some(number) = test.sheet().items.iter().find(|i| item_uid(i) == uid).and_then(Item::number)
    {
        e.prefix = format!("שאלה {}:", num(number)).into();
    }
    match preview::place(part) {
        Some((page, [x0, y0, x1, y1])) => {
            (e.page, e.x, e.y, e.w, e.h) = (page as i32, x0, y0, x1 - x0, y1 - y0);
        }
        // An empty text has no place on the page: leave the field where it was, or start at the top.
        None if old.open && old.id == id => (e.page, e.x, e.y, e.w, e.h) = (old.page, old.x, old.y, old.w, old.h),
        None => {
            let margin = test.sheet().options.margin_mm * 72.0 / 25.4;
            (e.x, e.y, e.w, e.h) = (margin, margin - e.size, 595.276 - 2.0 * margin, e.size);
        }
    }
    if e != old {
        view.set_edit(e);
    }
}

fn edited(app: &App, text: &str) {
    let Some(part) = with(|s| {
        s.editing.as_mut().map(|e| {
            e.typed = Some(text.into());
            e.part
        })
    }) else {
        return;
    };
    let markup = wording::from_field(text);
    app.edit_test(|test, _| match part {
        Part::Title => test.set_title(markup),
        Part::Subtitle => test.set_subtitle(markup),
        Part::Instructions => test.set_instructions(markup),
        Part::Closing => test.set_closing(markup),
        Part::Field(i) => {
            let mut fields = test.sheet().fields.clone();
            if let Some(f) = fields.get_mut(i) {
                *f = markup;
            }
            test.set_fields(fields);
        }
        Part::Chapter(uid) | Part::QuestionTitle(uid) => test.set_item_text(uid, markup),
        Part::Note(uid) => test.set_note(uid, markup),
        Part::Question(_) | Part::Answer(_) | Part::AnswersTitle | Part::PageNumber | Part::MadeWith => {}
    });
}

fn end_edit(app: &App) {
    let Some(e) = with(|s| s.editing.take()) else { return };
    app.edit_test(|test, _| {
        // A line without a label is of no use.
        if let Part::Field(i) = e.part
            && test.sheet().fields.get(i).is_some_and(|f| f.trim().is_empty())
        {
            let mut fields = test.sheet().fields.clone();
            fields.remove(i);
            test.set_fields(fields);
        }
        test.end_typing();
    });
    close_editor(&app.ui().global::<TestView>());
    preview::show_marks(app);
}

/// The next text of the page, in reading order.
fn edit_next(app: &App, forward: bool) {
    let Some(now) = with(|s| s.editing.as_ref().map(|e| e.part)) else { return };
    let texts = preview::texts();
    let at = texts.iter().position(|&p| p == now);
    let next = match at {
        Some(i) if forward => texts.get(i + 1),
        Some(i) => i.checked_sub(1).and_then(|i| texts.get(i)),
        None => texts.first(),
    };
    if let Some(&part) = next {
        edit(app, part);
        preview::reveal_part(app, part);
    }
}

fn page_clicked(app: &App, page: i32, x: f32, y: f32) {
    end_edit(app);
    app.ui().invoke_drop_focus();
    let uid = match usize::try_from(page).ok().and_then(|p| preview::hit(p, x, y)) {
        Some(
            Part::Question(uid) | Part::QuestionTitle(uid) | Part::Note(uid) | Part::Answer(uid) | Part::Chapter(uid),
        ) => Some(uid),
        _ => None,
    };
    select(app, uid, false);
}

/// Shows or takes away the message above the desk.
fn notice(app: &App, kind: NoticeKind, text: &str, first: &str, second: &str) {
    let ui = app.ui();
    let view = ui.global::<TestView>();
    view.set_notice_text(text.into());
    view.set_notice_a(first.into());
    view.set_notice_b(second.into());
    view.set_notice(kind);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_places() {
        for part in
            [Part::Title, Part::Closing, Part::Field(1), Part::Chapter(7), Part::QuestionTitle(12), Part::Note(3)]
        {
            assert_eq!(part_of(&id_of(part)), Some(part));
        }
        assert_eq!((part_of("page-number"), part_of("x")), (None, None));
    }

    #[test]
    fn sync_changes_what_is_different() {
        let m = VecModel::from(vec![1, 2, 3]);
        sync(&m, vec![1, 5]);
        assert_eq!(m.iter().collect::<Vec<_>>(), [1, 5]);
        sync(&m, vec![1, 5, 7, 8]);
        assert_eq!(m.iter().collect::<Vec<_>>(), [1, 5, 7, 8]);
    }
}
