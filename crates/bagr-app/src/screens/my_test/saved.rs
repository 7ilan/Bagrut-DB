//! The saved tests. Files are read and written on the saving thread, after everything that was changed before.

use bagr_core::editor::{SheetDoc, copy_name, free_name, is_free_name};
use bagr_core::state::{Loaded, SheetList, StateError, Store};
use bagr_core::template::templates;
use slint::{ComponentHandle, VecModel};

use bagr_core::labels::short_code;

use super::{end_edit, files, wording};
use crate::app::{App, DEFAULT_CODE};
use crate::words::{num, questions};
use crate::{SavedTest, TemplateRow, TestView};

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

/// A test nobody named.
fn is_unnamed(name: &str) -> bool {
    name.trim().is_empty() || is_free_name(name)
}

/// No questions and no name: not worth keeping.
fn is_blank(app: &App) -> bool {
    app.test().sheet().question_count() == 0 && is_unnamed(&app.test().doc().name)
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

fn fill(app: &App, found: SheetList) {
    tell(app, &found);
    let ui = app.ui();
    let view = ui.global::<TestView>();
    let current = app.test().sheet().id.clone();
    let rows: Vec<_> = found
        .sheets
        .into_iter()
        .filter(|s| s.questions > 0 || s.id == current || !is_unnamed(&s.name))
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

/// What became of damaged files.
fn tell(app: &App, found: &SheetList) {
    match found.restored.as_slice() {
        [] if found.lost > 0 => app.toast("קובץ של מבחן שמור נפגם ואין לו עותק. הקובץ הפגום נשמר בתיקייה של התוכנה."),
        [] => {}
        [one] => app.toast(format!("הקובץ של \"{}\" נפגם, והמבחן חזר מהעותק השמור.", wording::plain(one).trim())),
        all => app.toast(format!("הקבצים של {} מבחנים נפגמו, והמבחנים חזרו מהעותקים השמורים.", num(all.len()))),
    }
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

/// Names of the saved tests, except for `but` and a blank one that is about to go away.
fn with_names(app: &App, but: Option<String>, then: impl FnOnce(&App, Vec<String>) + 'static) {
    app.with_store(Store::list_sheets, move |app, found| {
        let blank = is_blank(app).then(|| app.test().sheet().id.clone());
        let found = found.unwrap_or_default().sheets.into_iter();
        let other = |id: &String| Some(id) != but.as_ref() && Some(id) != blank.as_ref();
        then(app, found.filter(|s| other(&s.id)).map(|s| s.name).collect());
    });
}

/// `code`: laid out like the exams of this paper.
pub fn new_test(app: &App, code: Option<&str>) {
    if code.is_none() && is_blank(app) && app.test().doc().template.is_none() {
        return show(app, false);
    }
    let template = code.and_then(|c| templates(app.library().catalog()).into_iter().find(|t| t.code == c));
    let mut doc = template.map_or_else(|| SheetDoc::new(5, DEFAULT_CODE), |t| t.sheet());
    with_names(app, None, move |app, names| {
        doc.name = free_name(&names);
        replace(app, doc, true);
        show(app, false);
    });
}

/// A test that the program put together, under a free name. The one that it takes the place of is let go.
pub fn open_new(app: &App, mut doc: SheetDoc, instead: Option<String>, then: impl FnOnce(&App) + 'static) {
    with_names(app, instead.clone(), move |app, names| {
        doc.name = free_name(&names);
        replace(app, doc, true);
        show(app, false);
        if let Some(id) = instead {
            app.with_store(move |store| drop(store.delete_sheet(&id)), |app, ()| list(app));
        }
        then(app);
    });
}

/// The papers a new test can be laid out after, for the panel.
pub fn show_templates(app: &App) {
    let all = templates(app.library().catalog());
    let row = |units: u8| TemplateRow {
        units: format!("{} יחידות", num(units)).into(),
        codes: VecModel::from_slice(
            &all.iter().filter(|t| t.units == units).map(|t| short_code(&t.code).into()).collect::<Vec<_>>(),
        ),
    };
    let rows: Vec<_> = [5, 4, 3].into_iter().filter(|u| all.iter().any(|t| t.units == *u)).map(row).collect();
    app.ui().global::<TestView>().set_templates(VecModel::from_slice(&rows));
}

pub fn open(app: &App, id: &str) {
    if id == app.test().sheet().id {
        return show(app, false);
    }
    let id = id.to_owned();
    app.with_store(
        move |store| store.load_sheet(&id),
        |app, doc| match doc {
            Ok(Loaded { value, set_aside }) => {
                let name = value.display_name().to_owned();
                replace(app, value, false);
                show(app, false);
                if set_aside.is_some() {
                    tell(app, &SheetList { restored: vec![name], ..Default::default() });
                }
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
        let mut doc = store.load_sheet(&id)?.value;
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
        move |store| Ok((store.load_sheet(&id)?.value, store.list_sheets()?)),
        |app, found: Result<_, StateError>| match found {
            Ok((doc, all)) => {
                let names: Vec<_> = all.sheets.iter().map(|s| wording::plain(&s.name)).collect();
                let mut copy = doc.duplicate();
                copy.name = copy_name(&wording::plain(doc.display_name()), &names);
                replace(app, copy, true);
            }
            Err(e) => say(app, &e),
        },
    );
}

/// The file goes to a folder of deleted tests, from where `ביטול` brings it back.
pub fn delete(app: &App, id: &str) {
    let id = id.to_owned();
    if id != app.test().sheet().id {
        return delete_file(app, id, false);
    }
    with_names(app, Some(id.clone()), move |app, names| {
        // Another one may have been opened by now.
        let current = id == app.test().sheet().id;
        if current {
            let mut doc = SheetDoc::new(5, DEFAULT_CODE);
            doc.name = free_name(&names);
            app.open_test(doc, false);
        }
        delete_file(app, id, current);
    });
}

fn delete_file(app: &App, id: String, current: bool) {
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
