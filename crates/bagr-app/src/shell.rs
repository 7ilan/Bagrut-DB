//! Start, the connections of the shell, and the end.

use std::cell::RefCell;
use std::rc::Rc;

use bagr_core::state::{Settings, Store, Theme as Choice};
use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, PlatformError, SharedString};

use crate::app::App;
use crate::tabs::{Content, TABLE, TEST};
use crate::{AppState, Frame, MainWindow, Overlay, Tabs, fields, frame, screens, shortcuts, theme};

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// The window comes up hidden, gets its frame and place, is drawn once, and only then appears.
fn select_backend(renderer: Option<&str>) -> Result<(), PlatformError> {
    let quiet = cfg!(feature = "harness") && env("BAGRUT_DB_SCRIPT").is_some();
    let mut selector = slint::BackendSelector::new().backend_name("winit".into());
    if let Some(r) = renderer {
        selector = selector.renderer_name(r.into());
    }
    selector.with_winit_window_attributes_hook(move |a| a.with_active(!quiet)).select()
}

pub fn run() -> Result<(), PlatformError> {
    let store = Store::from_env();
    // Scripts have folders of their own, and are not to wait for each other.
    let scripted = cfg!(feature = "harness") && env("BAGRUT_DB_SCRIPT").is_some();
    if let Some(store) = store.as_ref().filter(|_| !scripted)
        && !crate::single::claim(store.dir())
    {
        return Ok(());
    }
    let dir = store.as_ref().map(|s| s.dir().to_owned());
    let settings = match store.as_ref().map(Store::load_settings) {
        Some(Ok(loaded)) => Some(loaded.value),
        // Unreadable: start with the defaults and leave the file alone.
        Some(Err(_)) => None,
        None => Some(Default::default()),
    };
    let extra = |name: &str| settings.as_ref().and_then(|s| s.extra.get(name)).cloned();

    // `"renderer": "software"` in settings.json, or the environment, is the way out for a broken graphics driver.
    let renderer = env("BAGRUT_DB_RENDERER").or_else(|| extra("renderer")?.as_str().map(str::to_owned));
    select_backend(renderer.as_deref())?;
    let ui = MainWindow::new()?;

    let place = extra("window").and_then(|v| serde_json::from_value(v).ok());
    let custom = env("BAGRUT_DB_FRAME").as_deref() != Some("system");

    let app = App::new(&ui, store, settings);
    wire(&app, &ui);
    fields::wire(&ui);
    screens::wire(&app);
    theme::apply(&app);
    theme::apply_text_size(&app);

    let failure = Rc::new(RefCell::new(None));
    let (start, failed, weak) = (app.clone(), failure.clone(), ui.as_weak());
    let ready = slint::spawn_local(async move {
        let Some(ui) = weak.upgrade() else { return };
        let shown = match ui.window().winit_window().await {
            Ok(_) => {
                frame::install(&ui, place, custom);
                if let Some(dir) = &dir {
                    crate::single::mark(frame::handle() as _, dir);
                }
                theme::apply(&start);
                if opening() {
                    ui.global::<crate::Splash>().set_covers(true);
                    ui.global::<crate::Splash>().set_open(true);
                }
                ui.show()
            }
            Err(e) => Err(e),
        };
        if let Err(e) = shown {
            failed.replace(Some(e));
            let _ = slint::quit_event_loop();
            return;
        }
        #[cfg(feature = "harness")]
        crate::harness::start(&start);
        start.load();
        crate::updates::start(&start);
    });
    ready.map_err(|e| PlatformError::Other(e.to_string()))?;

    slint::run_event_loop()?;
    screens::exam::finish(&app);
    app.finish();
    screens::my_test::print::finish();
    crate::updates::finish(&app);
    match failure.take() {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// Whether to show the animation of the start: not to somebody who turned animations off in Windows. A build for tests
/// shows it only with `BAGRUT_DB_SPLASH`.
fn opening() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};
    let mut on: i32 = 1;
    // SAFETY: this question writes one BOOL.
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
    on != 0 && (!cfg!(feature = "harness") || env("BAGRUT_DB_SPLASH").is_some())
}

fn wire(app: &App, ui: &MainWindow) {
    let tabs = ui.global::<Tabs>();
    let a = app.clone();
    tabs.on_activate(move |id| a.activate(id));
    let a = app.clone();
    tabs.on_close(move |id| a.close_tab(id));
    let a = app.clone();
    tabs.on_open_settings(move || a.show(Content::Settings, false));

    let a = app.clone();
    tabs.on_open_favourites(move || a.show(Content::Favourites, false));

    let state = ui.global::<AppState>();
    state.set_version(format!("גרסה {}", crate::words::num(env!("CARGO_PKG_VERSION"))).into());
    let a = app.clone();
    state.on_choose_theme(move |i| {
        theme::choose(
            &a,
            match i {
                1 => Choice::Light,
                2 => Choice::Dark,
                _ => Choice::System,
            },
        )
    });
    let sizes: Vec<SharedString> =
        Settings::TEXT_SIZES.iter().map(|s| crate::words::num(format!("{s}%")).into()).collect();
    state.set_text_sizes(slint::ModelRc::new(slint::VecModel::from(sizes)));
    let a = app.clone();
    state.on_choose_text_size(move |i| theme::choose_text_size(&a, i.max(0) as usize));
    let a = app.clone();
    state.on_toggle_theme(move || theme::toggle(&a));
    let a = app.clone();
    state.on_stop_downloads(move || a.stop_downloads());
    state.on_open_link(|url| open_link(&url));
    let a = app.clone();
    state.on_shortcut(move |text, ctrl, shift, alt| shortcut(&a, &text, ctrl, shift, alt));

    let overlay = ui.global::<Overlay>();
    let a = app.clone();
    overlay.on_toast_clicked(move || a.end_toast(true));
    let a = app.clone();
    overlay.on_toast_done(move || a.end_toast(false));

    ui.global::<Frame>().on_drag_area(frame::set_drag_area);
}

/// Shortcuts of the whole window. The rest is offered to the screen on show, see `screens::on_key`.
fn shortcut(app: &App, text: &SharedString, ctrl: bool, shift: bool, alt: bool) -> bool {
    use slint::platform::Key;
    let is = |k: Key| *text == SharedString::from(k);
    if !app.is_ready() {
        return false;
    }
    // The undo of that screen, not of the test behind it.
    if screens::own::is_open(app) && screens::own::on_key(app, text, ctrl, shift, alt) {
        return true;
    }
    if ctrl && !alt {
        // Shift+Tab arrives as a key of its own.
        if is(Key::Tab) || is(Key::Backtab) {
            app.next_tab(!shift && is(Key::Tab));
            return true;
        }
        match (shortcuts::latin(text), shift) {
            (Some('f' | 'k'), false) => {
                app.activate(TABLE);
                app.ui().invoke_focus_search();
            }
            (Some('w'), false) => app.close_tab(app.tabs().active().id),
            (Some('t'), true) => app.reopen_tab(),
            (Some('1'), false) => app.activate(TABLE),
            (Some('9'), false) => app.activate(TEST),
            (Some('z'), false) => drop(app.undo()),
            (Some('y'), false) | (Some('z'), true) => drop(app.redo()),
            _ => return screens::on_key(app, text, ctrl, shift, alt),
        }
        return true;
    }
    screens::on_key(app, text, ctrl, shift, alt)
}

/// Only addresses that are written in this program get here.
fn open_link(url: &str) {
    if url.starts_with("https://") {
        let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
    }
}
