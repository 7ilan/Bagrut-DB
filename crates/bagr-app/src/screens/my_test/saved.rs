//! The saved tests. Files are read and written on the saving thread, after everything that was changed before.

use bagr_core::editor::SheetDoc;
use bagr_core::state::{SheetSummary, StateError, Store};
use slint::{ComponentHandle, VecModel};

use super::{end_edit, files, wording};
use crate::app::{App, DEFAULT_CODE};
use crate::words::{num, questions};
use crate::{SavedTest, TestView};

/// Whether there is anything to choose from, for the empty screen.
pub fn look(app: &App) {
    list(app);
}

pub fn show(app: &App, on: bool) {
    let ui = app.ui();
    let view = ui.global::<TestView>();
    if view.get_saved_open() == on {
        return;
    }
    end_edit(app);
    ui.invoke_drop_focus();
    view.set_saved_open(on);
    list(app);
}

/// No questions and no name: not worth keeping.
fn is_blank(app: &App) -> bool {
    app.ui().global::<TestView>().get_question_count() == 0 && app.test().doc().name.trim().is_empty()
}

fn day(t: std::time::SystemTime) -> String {
    let now = std::time::SystemTime::now();
    let date = files::local_day(t);
    let yesterday = now - std::time::Duration::from_secs(86_400);
    if date == files::local_day(now) {
        "היום".into()
    } else if date == files::local_day(yesterday) {
        "אתמול".into()
    } else {
        num(format!("{}.{}.{}", date[2], date[1], date[0]))
    }
}

fn list(app: &App) {
    app.with_store(Store::list_sheets, |app, found| match found {
        Ok(found) => fill(app, found),
        Err(e) => app.toast(format!("לא הצלחנו לקרוא את המבחנים השמורים: {e}")),
    });
}

fn fill(app: &App, found: Vec<SheetSummary>) {
    let ui = app.ui();
    let view = ui.global::<TestView>();
    let current = app.test().sheet().id.clone();
    let keep = |s: &SheetSummary| s.questions > 0 || s.id == current;
    let rows: Vec<_> = found
        .into_iter()
        .filter(keep)
        .map(|s| SavedTest {
            current: s.id == current,
            id: s.id.into(),
            name: wording::plain(&s.name).trim().into(),
            detail: match s.questions {
                0 => "עוד ריק".into(),
                n => format!("{}, {}", questions(n), day(s.modified)).into(),
            },
        })
        .collect();
    view.set_has_saved(rows.iter().any(|r| !r.current));
    view.set_saved(VecModel::from_slice(&rows));
}

fn say(app: &App, e: &StateError) {
    app.toast(match e {
        StateError::Corrupt { .. } => "הקובץ של המבחן פגום. עותק שלו נשמר.".into(),
        e => format!("זה לא הצליח: {e}"),
    });
}

/// Puts `doc` on the desk and lets go of a blank one.
fn replace(app: &App, doc: SheetDoc, save: bool) {
    let old = is_blank(app).then(|| app.test().sheet().id.clone()).filter(|id| *id != doc.sheet.id);
    app.open_test(doc, save);
    if let Some(id) = old {
        app.with_store(move |store| drop(store.delete_sheet(&id)), |_, ()| ());
    }
    list(app);
}

pub fn new_test(app: &App) {
    if !is_blank(app) {
        replace(app, SheetDoc::new(5, DEFAULT_CODE), true);
    }
    show(app, false);
}

pub fn open(app: &App, id: &str) {
    if id == app.test().sheet().id {
        return show(app, false);
    }
    let id = id.to_owned();
    app.with_store(
        move |store| store.load_sheet(&id),
        |app, doc| match doc {
            Ok(doc) => {
                replace(app, doc, false);
                show(app, false);
            }
            Err(e) => {
                say(app, &e);
                list(app);
            }
        },
    );
}

pub fn rename(app: &App, id: &str, name: &str) {
    let name = name.trim().to_owned();
    if id == app.test().sheet().id {
        let same = wording::plain(app.test().doc().display_name()).trim() == name;
        if !same {
            app.edit_test(|test, _| {
                test.set_name(name);
                test.end_typing();
            });
        }
        return list(app);
    }
    let id = id.to_owned();
    let work = move |store: &Store| {
        let mut doc = store.load_sheet(&id)?;
        if wording::plain(doc.display_name()).trim() == name {
            return Ok(());
        }
        doc.name = name;
        store.save_sheet(&doc)
    };
    app.with_store(work, |app, result| {
        if let Err(e) = result {
            say(app, &e);
        }
        list(app);
    });
}

pub fn duplicate(app: &App, id: &str) {
    let id = id.to_owned();
    app.with_store(
        move |store| store.load_sheet(&id),
        |app, doc| match doc {
            Ok(doc) => {
                let mut copy = doc.duplicate();
                copy.name = format!("עותק של {}", wording::plain(doc.display_name()).trim());
                replace(app, copy, true);
            }
            Err(e) => say(app, &e),
        },
    );
}

/// The file goes to a folder of deleted tests, from where `ביטול` brings it back.
pub fn delete(app: &App, id: &str) {
    let current = id == app.test().sheet().id;
    if current {
        app.open_test(SheetDoc::new(5, DEFAULT_CODE), false);
    }
    let id = id.to_owned();
    let again = id.clone();
    app.with_store(
        move |store| store.delete_sheet(&id),
        move |app, result| {
            list(app);
            if let Err(e) = result {
                return say(app, &e);
            }
            app.toast_with("המבחן נמחק", "ביטול", move |app| {
                let id = again.clone();
                app.with_store(
                    move |store| store.restore_sheet(&id),
                    move |app, result| match result {
                        Ok(()) if current && is_blank(app) => open(app, &again),
                        Ok(()) => list(app),
                        Err(e) => say(app, &e),
                    },
                );
            });
        },
    );
}
