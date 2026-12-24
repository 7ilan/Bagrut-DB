//! One exam. The screen exists once; what it shows changes with the active tab. STUB: the questions and the button.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use bagr_core::catalog::QuestionIx;
use bagr_core::labels::exam_label;
use bagr_core::pdfs::PdfKind;
use slint::{ComponentHandle, Model, SharedString, VecModel};

use crate::app::{App, Event};
use crate::pictures::{NoPicture, Picture, Subject, Ticket};
use crate::tabs::{Content, TabId};
use crate::words::num;
use crate::{ExamView, QuestionBox};

#[derive(Default)]
struct State {
    /// The tab the screen was filled for.
    tab: TabId,
    questions: Vec<QuestionIx>,
    boxes: Rc<VecModel<QuestionBox>>,
    /// Width of a question in pixels of the screen.
    width: u32,
    /// Dropped, and so cancelled, when the tab or the width changes.
    tickets: Vec<Ticket>,
    /// Where each tab was scrolled to.
    offsets: HashMap<TabId, f32>,
}

thread_local!(static STATE: RefCell<State> = RefCell::default());

pub fn wire(app: &App) {
    let ui = app.ui();
    let view = ui.global::<ExamView>();
    let a = app.clone();
    view.on_resized(move |width| {
        let width = a.physical(width);
        if STATE.with_borrow_mut(|s| std::mem::replace(&mut s.width, width) != width) {
            draw(&a);
        }
    });
    let a = app.clone();
    view.on_toggle(move |id| {
        let Some(q) = a.library().catalog().question_by_id(&id) else { return };
        if a.in_test(q).is_some() { a.remove_from_test(q) } else { a.add_to_test(q) }
    });
}

pub fn on_event(app: &App, event: &Event) {
    match event {
        Event::TabActivated(id) => fill(app, *id),
        Event::TabClosed(id) => STATE.with_borrow_mut(|s| _ = s.offsets.remove(id)),
        Event::TestChanged => STATE.with_borrow(|s| {
            for (i, &q) in s.questions.iter().enumerate() {
                let mut b = s.boxes.row_data(i).unwrap_or_default();
                let added = app.in_test(q).is_some();
                if b.added != added {
                    b.added = added;
                    s.boxes.set_row_data(i, b);
                }
            }
        }),
        Event::PdfArrived(PdfKind::Exam, _) => draw(app),
        _ => {}
    }
}

pub fn on_key(_: &App, _: &SharedString, _ctrl: bool, _shift: bool, _alt: bool) -> bool {
    false
}

fn fill(app: &App, tab: TabId) {
    let ui = app.ui();
    let view = ui.global::<ExamView>();
    let content = app.tabs().get(tab).map(|t| t.content);
    let offset = STATE.with_borrow_mut(|s| {
        if s.tab != 0 {
            s.offsets.insert(s.tab, view.get_offset());
        }
        s.tickets.clear();
        s.tab = 0;
        s.offsets.get(&tab).copied().unwrap_or(0.0)
    });
    // Pictures of a tab that is not on show are given up; the cache keeps the recent ones.
    let Some(Content::Exam(exam)) = content else {
        view.set_boxes(Default::default());
        return;
    };
    let lib = app.library();
    let c = lib.catalog();
    let questions: Vec<_> = c.questions_of(exam).collect();
    let boxes: Vec<_> = questions
        .iter()
        .map(|&q| QuestionBox {
            id: c.question(q).id.clone().into(),
            title: format!("שאלה {} • {}", num(c.question(q).number), lib.default_title(q)).into(),
            added: app.in_test(q).is_some(),
            ..Default::default()
        })
        .collect();
    let boxes = Rc::new(VecModel::from(boxes));
    view.set_title(format!("בגרות {}", exam_label(c.exam(exam))).into());
    view.set_boxes(boxes.clone().into());
    view.set_offset(offset);
    STATE.with_borrow_mut(|s| {
        s.tab = tab;
        s.questions = questions;
        s.boxes = boxes;
    });
    if !app.has_pdf(PdfKind::Exam, exam) {
        app.fetch(PdfKind::Exam, exam);
    }
    draw(app);
}

fn draw(app: &App) {
    let (questions, boxes, width) = STATE.with_borrow_mut(|s| {
        s.tickets.clear();
        (if s.tab == 0 { Vec::new() } else { s.questions.clone() }, s.boxes.clone(), s.width)
    });
    if width == 0 {
        return;
    }
    // The newest request is served first, so the last question is asked for first.
    let tickets: Vec<_> = questions
        .iter()
        .enumerate()
        .rev()
        .map(|(i, &q)| {
            let boxes = boxes.clone();
            app.picture(Subject::Question(q), width, move |_, picture| show(&boxes, i, picture))
        })
        .collect();
    STATE.with_borrow_mut(|s| s.tickets = tickets);
}

fn show(boxes: &VecModel<QuestionBox>, i: usize, picture: Result<Picture, NoPicture>) {
    let Some(mut b) = boxes.row_data(i) else { return };
    match picture {
        Ok(p) => {
            b.ratio = p.height as f32 / p.width.max(1) as f32;
            b.picture = p.image;
            b.problem = "".into();
        }
        Err(NoPicture::NotHere) => b.problem = "הבגרות עדיין לא הורדה".into(),
        Err(NoPicture::Hidden | NoPicture::Broken(_)) => b.problem = "לא הצלחנו להציג את השאלה".into(),
    }
    boxes.set_row_data(i, b);
}
