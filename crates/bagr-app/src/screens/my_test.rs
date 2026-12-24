//! The test being built. STUB: its texts and the names of its questions.

use bagr_core::sheet::Item;
use slint::{ComponentHandle, SharedString, VecModel};

use crate::app::{App, Event};
use crate::tabs::TABLE;
use crate::words::num;
use crate::{TestItem, TestView};

pub fn wire(app: &App) {
    let ui = app.ui();
    let view = ui.global::<TestView>();
    let a = app.clone();
    view.on_set_title(move |t| a.edit_test(|test, _| test.set_title(t)));
    let a = app.clone();
    view.on_set_instructions(move |t| a.edit_test(|test, _| test.set_instructions(t)));
    let a = app.clone();
    view.on_end_typing(move || a.edit_test(|test, _| test.end_typing()));
    let a = app.clone();
    view.on_remove(move |uid| a.remove_item(uid.parse().unwrap_or(0)));
    let a = app.clone();
    view.on_to_table(move || a.activate(TABLE));
}

pub fn on_event(app: &App, event: &Event) {
    if !matches!(event, Event::Ready | Event::TestChanged) {
        return;
    }
    let test = app.test();
    let ui = app.ui();
    let view = ui.global::<TestView>();
    view.set_title(test.sheet().title.clone().into());
    view.set_instructions(test.sheet().instructions.clone().into());
    let items: Vec<_> = test
        .sheet()
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Question { uid, number, title, .. } => {
                Some(TestItem { uid: uid.to_string().into(), text: format!("{}. {title}", num(number)).into() })
            }
            _ => None,
        })
        .collect();
    view.set_items(VecModel::from_slice(&items));
}

pub fn on_key(_: &App, _: &SharedString, _ctrl: bool, _shift: bool, _alt: bool) -> bool {
    false
}
