//! A test put together by the program after what the user chose. It opens as a new test like any other.

use std::collections::BTreeSet;

use bagr_core::compose::{self, Wish};
use bagr_core::editor::SheetDoc;
use bagr_core::labels::{difficulty, short_code};
use bagr_core::library::LEVELS;
use bagr_core::template::templates;
use slint::{ComponentHandle, SharedString, VecModel};

use super::{end_edit, saved, with};
use crate::app::App;
use crate::words::{num, questions};
use crate::{BuildPaper, BuildTopic, BuildView, LevelStep};

const MOST: u32 = 20;

pub struct Build {
    wish: Wish,
    fresh: bool,
}

impl Default for Build {
    fn default() -> Self {
        let wish = Wish { code: "35571".into(), count: 8, ..Default::default() };
        Build { wish, fresh: true }
    }
}

pub fn wire(app: &App) {
    let ui = app.ui();
    let view = ui.global::<BuildView>();
    macro_rules! on {
        ($name:ident, |$app:ident $(, $arg:ident)*| $body:expr) => {{
            let a = app.clone();
            view.$name(move |$($arg),*| {
                let $app = &a;
                $body;
            });
        }};
    }
    on!(on_show, |app, on| show(app, on));
    on!(on_choose_paper, |app, code| choose_paper(app, &code));
    on!(on_set_count, |app, count| change(app, |b| b.wish.count = (count.max(1) as u32).min(MOST)));
    on!(on_toggle_topic, |app, id| change(app, |b| toggle(&mut b.wish.topics, id.to_string())));
    on!(on_toggle_level, |app, level| change(app, |b| toggle(&mut b.wish.levels, level as u8)));
    on!(on_set_with_solution, |app, on| change(app, |b| b.wish.with_solution = on));
    on!(on_set_fresh, |app, on| change(app, |b| b.fresh = on));
    on!(on_build, |app| build(app, None));
}

fn toggle<T: Ord>(set: &mut BTreeSet<T>, value: T) {
    if !set.remove(&value) {
        set.insert(value);
    }
}

fn change(app: &App, edit: impl FnOnce(&mut Build)) {
    with(|s| edit(&mut s.build));
    fill(app);
}

pub fn is_open(app: &App) -> bool {
    app.ui().global::<BuildView>().get_open()
}

pub fn show(app: &App, on: bool) {
    end_edit(app);
    app.ui().invoke_drop_focus();
    if on {
        fill(app);
    }
    app.ui().global::<BuildView>().set_open(on);
}

fn choose_paper(app: &App, short: &str) {
    let found = templates(app.library().catalog()).into_iter().find(|t| short_code(&t.code) == short);
    let Some(t) = found else { return };
    let topics = compose::topics(&app.library(), &t.code);
    change(app, |b| {
        b.wish.count = t.chapters.iter().map(|c| c.1).sum::<u32>().clamp(1, MOST);
        b.wish.code = t.code;
        b.wish.topics.retain(|id| topics.contains(id));
    });
}

fn fill(app: &App) {
    let ui = app.ui();
    let view = ui.global::<BuildView>();
    let lib = app.library();
    let all = templates(lib.catalog());
    let row = |units: u8| BuildPaper {
        units: format!("{} יחידות", num(units)).into(),
        codes: VecModel::from_slice(
            &all.iter().filter(|t| t.units == units).map(|t| short_code(&t.code).into()).collect::<Vec<SharedString>>(),
        ),
    };
    let papers: Vec<_> = [5, 4, 3].into_iter().filter(|u| all.iter().any(|t| t.units == *u)).map(row).collect();
    with(|s| {
        let (wish, fresh) = (&s.build.wish, s.build.fresh);
        let topic = |id: String| BuildTopic {
            name: lib.catalog().topic_label(&id).into(),
            on: wish.topics.contains(&id),
            id: id.into(),
        };
        let topics: Vec<_> = compose::topics(&lib, &wish.code).into_iter().map(topic).collect();
        let level = |n: u8| LevelStep {
            level: n.into(),
            text: difficulty(n).into(),
            on: wish.levels.contains(&n),
            ..Default::default()
        };
        view.set_papers(VecModel::from_slice(&papers));
        view.set_paper(short_code(&wish.code).into());
        view.set_count(wish.count as i32);
        view.set_most(MOST as i32);
        view.set_topics(VecModel::from_slice(&topics));
        view.set_levels(VecModel::from_slice(&(1..=LEVELS).map(level).collect::<Vec<_>>()));
        view.set_any_level(!wish.levels.is_empty());
        view.set_with_solution(wish.with_solution);
        view.set_fresh(fresh);
    });
}

/// `instead`: of this test, as it was built and at this revision.
fn build(app: &App, instead: Option<(String, u64)>) {
    let ui = app.ui();
    ui.global::<BuildView>().set_busy(true);
    // The saved tests are read on another thread.
    let except = instead.as_ref().map(|i| i.0.clone());
    app.with_store(
        move |store| {
            let ids = store.list_sheets().unwrap_or_default().sheets;
            let docs = ids.into_iter().filter(|s| Some(&s.id) != except.as_ref());
            let docs = docs.filter_map(|s| store.load_sheet(&s.id).ok());
            docs.flat_map(|d| d.value.sheet.question_ids().collect::<Vec<_>>()).collect()
        },
        move |app, used| {
            app.ui().global::<BuildView>().set_busy(false);
            let wish = with(|s| {
                s.build.wish.seed = std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_nanos() as u64;
                Wish { avoid: if s.build.fresh { used } else { Default::default() }, ..s.build.wish.clone() }
            });
            let Some(doc) = compose::compose(&app.library(), &wish) else {
                return app.toast("אין שאלות כאלה בשאלון הזה. נסו פחות תנאים.");
            };
            finish(app, doc, wish.count, instead);
        },
    );
}

fn finish(app: &App, doc: SheetDoc, wanted: u32, instead: Option<(String, u64)>) {
    let old = instead.filter(|(id, revision)| {
        app.test().sheet().id == *id && app.test().revision() == *revision
    });
    let count = doc.sheet.question_count();
    saved::open_new(app, doc, old.map(|o| o.0), move |app| {
        show(app, false);
        let made = (app.test().sheet().id.clone(), app.test().revision());
        let said = match count < wanted as usize {
            true => format!("נמצאו רק {} שמתאימות", questions(count)),
            false => format!("המבחן מוכן: {}", questions(count)),
        };
        app.toast_with(&said, "מבחן אחר", move |app| build(app, Some(made)));
    });
}
