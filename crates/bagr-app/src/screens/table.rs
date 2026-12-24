//! The table of all exams and the search. STUB: a list of the exams, newest first.

use bagr_core::catalog::ExamIx;
use bagr_core::labels::exam_label;
use slint::{ComponentHandle, SharedString, VecModel};

use crate::app::{App, Event};
use crate::words::{exams, num, questions};
use crate::{StubRow, TableView};

pub fn wire(app: &App) {
    let ui = app.ui();
    let view = ui.global::<TableView>();
    let a = app.clone();
    view.on_open(move |id, background| {
        let exam = a.library().catalog().exam_by_id(&id);
        if let Some(exam) = exam {
            a.open_exam(exam, background);
        }
    });
    let a = app.clone();
    view.on_search(move |text| a.edit_filter(|f| f.text = text.into()));
}

pub fn on_event(app: &App, event: &Event) {
    if matches!(event, Event::Ready | Event::FilterChanged) {
        refresh(app);
    }
}

pub fn on_key(_: &App, _: &SharedString, _ctrl: bool, _shift: bool, _alt: bool) -> bool {
    false
}

fn refresh(app: &App) {
    let (lib, results) = (app.library(), app.results());
    let c = lib.catalog();
    let mut hits: Vec<_> = results.exams.iter().filter(|h| h.total > 0).collect();
    hits.sort_by_key(|h| {
        let e = c.exam(h.exam);
        (std::cmp::Reverse((e.year, e.month)), e.code.clone())
    });
    let row = |h: &&bagr_core::search::ExamHit| {
        let e = c.exam(ExamIx(h.exam.0));
        StubRow {
            exam: e.id.clone().into(),
            title: format!("{} • {} • {}", num(&e.code), exam_label(e), questions(h.matched as usize)).into(),
            matched: h.matched as i32,
            total: h.total as i32,
        }
    };
    let rows: Vec<_> = hits.iter().map(row).collect();
    let ui = app.ui();
    let view = ui.global::<TableView>();
    let found: u32 = hits.iter().map(|h| h.matched).sum();
    view.set_answer(format!("{} ב־{}", questions(found as usize), exams(rows.len())).into());
    view.set_rows(VecModel::from_slice(&rows));
    view.set_search_text(app.filter().text.clone().into());
}
