//! Theme, downloads, and what the licences ask us to say.

use slint::ComponentHandle;

use crate::SettingsView;
use crate::app::{App, Event};
use crate::tabs::Content;
use crate::words::num;

pub fn wire(app: &App) {
    let ui = app.ui();
    let view = ui.global::<SettingsView>();
    view.set_font_licence(include_str!("../../../../design/fonts/OFL.txt").replace("\r\n", "\n").into());
    let a = app.clone();
    view.on_download_all(move || a.fetch_missing());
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
