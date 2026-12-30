//! Theme, downloads, and what the licences ask us to say.

use std::path::{Path, PathBuf};

use bagr_core::backup::{self, BackupError, Count};
use slint::ComponentHandle;

use crate::SettingsView;
use crate::app::{App, Event};
use crate::tabs::Content;
use crate::screens::my_test::files;
use crate::words::{num, questions};
use crate::frame;

pub fn wire(app: &App) {
    let ui = app.ui();
    let view = ui.global::<SettingsView>();
    view.set_font_licence(include_str!("../../../../design/fonts/OFL.txt").replace("\r\n", "\n").into());
    let a = app.clone();
    view.on_download_all(move || a.fetch_missing());
    let a = app.clone();
    view.on_save_backup(move || save_backup(&a));
    let a = app.clone();
    view.on_read_backup(move || read_backup(&a));
    let a = app.clone();
    view.on_open_changelog(move || a.show(Content::Changelog, false));
    let a = app.clone();
    view.on_check_now(move || crate::updates::check_now(&a));
    let a = app.clone();
    view.on_install_now(move || crate::updates::install_now(&a));
    view.set_automatic(app.settings().automatic_updates);
    let a = app.clone();
    view.on_set_automatic(move |on| {
        a.edit_settings(|s| s.automatic_updates = on);
        crate::updates::switched(&a);
    });
}

pub fn on_event(app: &App, event: &Event) {
    let relevant = matches!(event, Event::TabActivated(_) | Event::PdfArrived(..) | Event::ArchiveChanged(_));
    // Looking for the files takes a moment, so only while somebody looks.
    if !relevant || app.tabs().active().content != Content::Settings {
        return;
    }
    crate::updates::describe(app);
    let missing = app.missing();
    let megabytes = missing.iter().map(|r| r.bytes()).sum::<u64>() as f64 / 1e6;
    let ui = app.ui();
    let view = ui.global::<SettingsView>();
    view.set_missing(missing.len() as i32);
    view.set_missing_text(match missing.len() {
        0 => "כל הבגרויות והפתרונות נמצאים במחשב.".into(),
        n => format!("{} קבצים עוד לא הורדו ({} מגה־בייט). בגרות שפותחים יורדת לבד.", num(n), num(megabytes.ceil()))
            .into(),
    });
}

// ---- backup ----

fn busy(app: &App, on: bool) {
    app.ui().global::<SettingsView>().set_backing_up(on);
}

fn say(app: &App, text: &str, failed: bool) {
    let ui = app.ui();
    let view = ui.global::<SettingsView>();
    view.set_backing_up(false);
    view.set_backup_failed(failed);
    view.set_backup_news(text.into());
}

/// Asks for a file beside the program's own work, and goes on with it.
fn ask(
    app: &App,
    ask: impl FnOnce(isize) -> Result<Option<PathBuf>, String> + Send + 'static,
    then: impl FnOnce(&App, PathBuf) + 'static,
) {
    busy(app, true);
    say_nothing(app);
    let owner = frame::handle();
    app.spawn(move || ask(owner), move |app, chosen| match chosen {
        Ok(Ok(Some(path))) => then(app, path),
        Ok(Ok(None)) => busy(app, false),
        Ok(Err(why)) => say(app, &why, true),
        Err(_) => say(app, "החלון לבחירת קובץ לא נפתח.", true),
    });
}

fn say_nothing(app: &App) {
    app.ui().global::<SettingsView>().set_backup_news("".into());
}

const KIND: &str = "גיבוי של Bagrut DB";

fn save_backup(app: &App) {
    let [y, m, d] = files::local_day(std::time::SystemTime::now());
    let name = format!("Bagrut DB {y}-{m:02}-{d:02}.{}", backup::ENDING);
    let title = "שמירת גיבוי";
    ask(app, move |owner| files::ask_where_of(owner, None, &name, title, (KIND, backup::ENDING)), write_backup);
}

pub fn write_backup(app: &App, to: PathBuf) {
    busy(app, true);
    let root = app.root();
    app.with_store(
        move |store| backup::write(store, root.as_deref(), &to),
        |app, done| match done {
            Ok(count) => say(app, &format!("הגיבוי נשמר: {}.", what(&count)), false),
            Err(e) => say(app, &why(&e, "הגיבוי לא נשמר"), true),
        },
    );
}

fn read_backup(app: &App) {
    let filter = format!("{KIND}\0*.{}\0", backup::ENDING);
    ask(
        app,
        move |owner| Ok(files::ask_which_of(owner, "פתיחת גיבוי", &filter, false)?.into_iter().next()),
        restore_backup,
    );
}

pub fn restore_backup(app: &App, from: PathBuf) {
    busy(app, true);
    let root = app.root();
    app.with_store(
        move |store| {
            // As it was, in the folder of the program, in case that somebody regrets it.
            let before: &Path = &store.dir().join(format!("before-restore.{}", backup::ENDING));
            if from != before {
                backup::write(store, root.as_deref(), before)?;
            }
            backup::restore(store, root.as_deref(), &from)
        },
        |app, done| match done {
            Ok(r) => {
                app.take_restored(r.tags, r.favourites);
                say(app, &format!("הגיבוי נוסף: {}.", what(&r.count)), false);
            }
            Err(e) => say(app, &why(&e, "הגיבוי לא נקרא"), true),
        },
    );
}

/// `3 מבחנים, 2 מבחנים שהוספתם`
fn what(c: &Count) -> String {
    let one = |n: usize, one: &str, many: &str| match n {
        0 => None,
        1 => Some(one.to_owned()),
        n => Some(format!("{} {many}", num(n))),
    };
    let parts = [
        one(c.tests, "מבחן אחד", "מבחנים"),
        one(c.exams, "מבחן אחד שהוספתם", "מבחנים שהוספתם"),
        one(c.answers, "תשובה אחת שלכם", "תשובות שלכם"),
        (c.favourites > 0).then(|| format!("{} ששמרתם", questions(c.favourites))),
        one(c.tags, "שינוי אחד בתגיות", "שינויים בתגיות"),
    ];
    let parts: Vec<_> = parts.into_iter().flatten().collect();
    if parts.is_empty() { "אין בו כלום עדיין".into() } else { parts.join(", ") }
}

fn why(e: &BackupError, what: &str) -> String {
    match e {
        BackupError::Unusable => "הקובץ הזה אינו גיבוי של Bagrut DB, או שהוא פגום.".into(),
        BackupError::Newer => "הגיבוי נשמר בגרסה חדשה יותר. מעדכנים את התוכנה ומנסים שוב.".into(),
        BackupError::Io(e) => format!("{what}: {e}"),
        BackupError::State(e) => format!("{what}: {e}"),
    }
}
