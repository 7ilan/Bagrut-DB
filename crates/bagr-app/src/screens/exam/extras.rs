//! What a question box has besides the exam: the user's folders, their own answer, and questions like it.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use bagr_core::catalog::QuestionIx;
use bagr_core::favourites::Folder;
use bagr_core::own_answers::OwnAnswer;
use slint::{ComponentHandle, Model, ModelRc, TimerMode, VecModel};

use super::{MINE, Slot, again, go_to_question, refill, refresh, with, with_question};
use crate::app::App;
use crate::screens::{my_test::files, own};
use crate::tabs::Content;
use crate::words::{num, questions};
use crate::{ExamFolder, ExamPage, ExamView, frame};

/// Typed words are written this long after the last key.
const TYPED: Duration = Duration::from_millis(600);

/// The user's own answer, open in its box.
pub struct Mine {
    pub answer: OwnAnswer,
    pub pdf: Option<PathBuf>,
    pub pages: Rc<VecModel<ExamPage>>,
    pub(super) slots: Vec<Slot>,
}

impl Mine {
    fn new(app: &App, answer: OwnAnswer) -> Mine {
        let page = |s: &bagr_core::geom::Segment| ExamPage {
            ratio: (s.rect[3] - s.rect[1]) / (s.column[1] - s.column[0]).max(1.0),
            ..Default::default()
        };
        Mine {
            pdf: app.own_answer_pdf(&answer),
            pages: Rc::new(VecModel::from_iter(answer.segments.iter().map(page))),
            slots: answer.segments.iter().map(|_| Slot::default()).collect(),
            answer,
        }
    }
}

pub fn wire(app: &App) {
    let ui = app.ui();
    let view = ui.global::<ExamView>();
    macro_rules! on {
        ($setter:ident, |$a:ident $(, $arg:ident)*| $body:expr) => {{
            let $a = app.clone();
            view.$setter(move |$($arg),*| $body);
        }};
    }
    on!(on_similar, |a, row| with_question(row, |q| a.show(Content::Similar(q), false)));
    on!(on_open_source, |a, row| with_question(row, |q| {
        let exam = a.library().catalog().question(q).exam;
        a.open_exam(exam, false);
        go_to_question(&a, q);
    }));
    on!(on_keep, |a, row| with_question(row, |q| keep(&a, row as usize, q)));
    on!(on_folder_toggle, |a, row, folder, on| with_question(row, |q| {
        let ids = a.same_questions(q);
        with(|s| s.last_folder = folder as usize);
        a.edit_favourites(|f| f.set(folder as usize, &ids, on));
    }));
    on!(on_folder_with, |a, row, name| {
        a.ui().invoke_drop_focus();
        with_question(row, |q| {
            let ids = a.same_questions(q);
            let at = a.edit_favourites(|f| {
                let at = f.add_folder(&name)?;
                f.set(at, &ids, true);
                Some(at)
            });
            if let Some(at) = at {
                with(|s| s.last_folder = at);
            }
        });
    });
    on!(on_keep_done, |a, row| {
        a.ui().invoke_drop_focus();
        with(|s| s.memory().keeping.remove(&(row as usize)));
        refresh(&a);
    });

    on!(on_folder_chosen, |a, folder| show_folder(&a, folder as usize));
    on!(on_folder_add, |a, name| {
        a.ui().invoke_drop_focus();
        if let Some(at) = a.edit_favourites(|f| f.add_folder(&name)) {
            show_folder(&a, at);
        }
    });
    on!(on_folder_rename, |a, name| {
        a.ui().invoke_drop_focus();
        let folder = with(|s| s.folder);
        if !name.trim().is_empty() && !a.edit_favourites(|f| f.rename(folder, &name)) {
            a.toast("כבר יש תיקייה בשם הזה.");
        }
    });
    on!(on_folder_delete, |a| delete_folder(&a));

    on!(on_answer, |a, row| {
        flush(&a);
        a.ui().invoke_drop_focus();
        with(|s| {
            let open = &mut s.memory().answers;
            if !open.remove(&(row as usize)) {
                open.insert(row as usize);
            }
        });
        refresh(&a);
    });
    on!(on_answer_typed, |a, row, text| with_question(row, |q| {
        let app = a.clone();
        with(|s| {
            s.typed = Some((q, text.into()));
            s.typing.start(TimerMode::SingleShot, TYPED, move || flush(&app));
        });
    }));
    on!(on_answer_typed_all, |a| flush(&a));
    on!(on_answer_file, |a, row| with_question(row, |q| choose_answer(&a, q)));
    on!(on_answer_without_file, |a, row| with_question(row, |q| without_file(&a, q)));
}

/// One click keeps it, in the folder that was used last. The strip that opens is for other folders.
fn keep(app: &App, row: usize, q: QuestionIx) {
    let ids = app.same_questions(q);
    let folders = app.favourites().folders.len();
    let kept = (0..folders).any(|f| app.favourites().is_in(f, &ids));
    let (opened, folder) = with(|s| {
        s.last_folder = s.last_folder.min(folders - 1);
        let folder = s.last_folder;
        let open = &mut s.memory().keeping;
        let opened = !open.remove(&row) && open.insert(row);
        (opened, folder)
    });
    if !kept && opened {
        app.edit_favourites(|f| f.set(folder, &ids, true));
    }
    refresh(app);
}

fn show_folder(app: &App, folder: usize) {
    if with(|s| std::mem::replace(&mut s.folder, folder)) != folder {
        app.ui().global::<ExamView>().set_offset(0.0);
        refill(app);
    }
    show_folders(app);
}

fn delete_folder(app: &App) {
    app.ui().invoke_drop_focus();
    let before = app.favourites().clone();
    let folder = with(|s| s.folder);
    if !app.edit_favourites(|f| f.remove(folder)) {
        return;
    }
    let after = app.favourites().clone();
    // Whatever is on show is of another folder now.
    let show = |app: &App, folder| {
        with(|s| (s.folder, s.last_folder) = (usize::MAX, 0));
        show_folder(app, folder);
    };
    show(app, folder.saturating_sub(1));
    app.toast_with("התיקייה נמחקה", "ביטול", move |app| {
        if *app.favourites() == after {
            app.edit_favourites(|f| *f = before);
            show(app, folder);
        }
    });
}

/// The folders over the list.
pub fn show_folders(app: &App) {
    let ui = app.ui();
    let view = ui.global::<ExamView>();
    let favourites = app.favourites();
    let on = with(|s| s.folder.min(favourites.folders.len() - 1));
    let folder = |(i, f): (usize, &Folder)| ExamFolder {
        name: f.name.as_str().into(),
        count: num(f.questions.len()).into(),
        on: i == on,
    };
    let new: Vec<_> = favourites.folders.iter().enumerate().map(folder).collect();
    if !view.get_folders().iter().eq(new.iter().cloned()) {
        view.set_folders(ModelRc::new(VecModel::from(new)));
    }
    view.set_folder_name(favourites.folders[on].name.as_str().into());
    if with(|s| s.list == Some(Content::Favourites)) {
        let count = favourites.folders[on].questions.len();
        view.set_subtitle(if count == 0 { "עוד אין כאן שאלות".into() } else { questions(count).into() });
    }
}

/// The folders in the strip of one box.
pub fn folders_of(app: &App, ids: &[String]) -> Vec<ExamFolder> {
    let f = app.favourites();
    let folder =
        |(i, x): (usize, &Folder)| ExamFolder { name: x.name.as_str().into(), count: "".into(), on: f.is_in(i, ids) };
    f.folders.iter().enumerate().map(folder).collect()
}

// ---- own answers ----

/// Writes the words that were typed last.
pub fn flush(app: &App) {
    let typed = with(|s| {
        s.typing.stop();
        s.typed.take()
    });
    if let Some((q, text)) = typed {
        let old = app.own_answer(q).unwrap_or_default();
        if old.text != text {
            app.set_own_answer(q, OwnAnswer { text, ..old }, None);
        }
    }
}

fn without_file(app: &App, q: QuestionIx) {
    flush(app);
    app.ui().invoke_drop_focus();
    let Some(old) = app.own_answer(q) else { return };
    app.set_own_answer(q, OwnAnswer { segments: Vec::new(), ..old.clone() }, None);
    let (id, after) = (app.library().catalog().question(q).id.clone(), app.own_answer(q));
    app.toast_with("הקובץ הוסר מהתשובה", "ביטול", move |app| {
        // The PDF is on disk until the next start.
        let q = app.library().catalog().question_by_id(&id);
        if let Some(q) = q.filter(|q| app.own_answer(*q) == after) {
            app.set_own_answer(q, old, None);
        }
    });
}

fn choose_answer(app: &App, q: QuestionIx) {
    if with(|s| std::mem::replace(&mut s.dialog, true)) {
        return;
    }
    flush(app);
    let id = app.library().catalog().question(q).id.clone();
    let owner = frame::handle();
    app.spawn(
        move || files::ask_which(owner, "בחירת התשובה: קובץ PDF או צילום"),
        move |app, chosen| {
            with(|s| s.dialog = false);
            match chosen {
                Ok(Ok(paths)) if paths.is_empty() => {}
                Ok(Ok(paths)) => attach(app, &id, paths),
                Ok(Err(why)) => app.toast(why),
                Err(_) => app.toast("החלון לבחירת קובץ לא נפתח."),
            }
        },
    );
}

pub fn attach(app: &App, id: &str, paths: Vec<PathBuf>) {
    let id = id.to_owned();
    app.spawn(
        move || own::read_answer(&paths),
        move |app, read| match read {
            Ok(Ok((pdf, segments))) => {
                let q = app.library().catalog().question_by_id(&id);
                if let Some(q) = q {
                    flush(app);
                    let old = app.own_answer(q).unwrap_or_default();
                    app.set_own_answer(q, OwnAnswer { segments, ..old }, Some(pdf));
                }
            }
            Ok(Err(why)) => app.toast(why),
            Err(e) => app.toast(String::from(e)),
        },
    );
}

/// The panel of a row was opened or closed, or its answer may be another one. `anew`: its file certainly is.
pub fn update(app: &App, row: usize, open: bool, answer: Option<&OwnAnswer>, anew: bool) {
    if !open {
        with(|s| s.rows[row].mine = None);
        return;
    }
    let answer = answer.cloned().unwrap_or_default();
    let same = |m: &Mine| m.answer.segments == answer.segments;
    if anew || !with(|s| s.rows[row].mine.as_ref().is_some_and(same)) {
        let mine = Mine::new(app, answer);
        let count = mine.slots.len();
        with(|s| s.rows[row].mine = Some(mine));
        (0..count).for_each(|i| again(app, row as i32, MINE + i as i32));
    }
}
