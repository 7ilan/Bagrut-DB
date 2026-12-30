//! Light, dark, or as in Windows, and the size of the text.

use std::time::Duration;

use bagr_core::state::{Settings, Theme as Choice};
use slint::{ComponentHandle, Timer, TimerMode};

use crate::app::App;
use crate::{AppState, Before, Splash, Theme, frame, screens};

thread_local! {
    static STILL: Timer = Timer::default();
    static FADE: Timer = Timer::default();
}

/// Lays a picture of the window as it is now over everything, and lets it fade once the new colours are drawn below it.
/// During such a fade the picture has the fade in it, so another change goes on from there.
fn fade_from_here(app: &App) {
    let ui = app.ui();
    if !ui.window().is_visible() || ui.window().is_minimized() || ui.global::<Splash>().get_open() {
        return;
    }
    // Without a picture the change is only sudden.
    let Ok(picture) = ui.window().take_snapshot() else { return };
    let before = ui.global::<Before>();
    before.set_picture(slint::Image::from_rgba8(picture));
    before.set_leaving(false);
    before.set_shown(true);
    let app = app.clone();
    let start = move || {
        app.ui().global::<Before>().set_leaving(true);
        let app = app.clone();
        let end = move || {
            let ui = app.ui();
            let before = ui.global::<Before>();
            before.set_shown(false);
            before.set_picture(Default::default());
        };
        FADE.with(|t| t.start(TimerMode::SingleShot, Duration::from_millis(340), end));
    };
    // The first frame in new colours takes the longest and is still hidden.
    FADE.with(|t| t.start(TimerMode::SingleShot, Duration::from_millis(40), start));
}

/// The next frame shows all colours at once, without the short animations of hovered things. Otherwise every button would
/// start one when the theme changes, and one on a hidden screen would do it later, when that screen is shown again.
pub fn hold_still(app: &App) {
    app.ui().global::<Theme>().set_still(true);
    let app = app.clone();
    let end = move || app.ui().global::<Theme>().set_still(false);
    STILL.with(|t| t.start(TimerMode::SingleShot, Duration::from_millis(150), end));
}

pub fn apply(app: &App) {
    let choice = app.settings().theme;
    let dark = match choice {
        Choice::Light => false,
        Choice::Dark => true,
        Choice::System => frame::system_is_dark(),
    };
    let ui = app.ui();
    if ui.global::<Theme>().get_dark() != dark {
        fade_from_here(app);
        hold_still(app);
    }
    ui.global::<Theme>().set_dark(dark);
    ui.global::<AppState>().set_theme_choice(match choice {
        Choice::System => 0,
        Choice::Light => 1,
        Choice::Dark => 2,
    });
    frame::set_dark(&ui, dark);
}

/// The text size of the interface.
pub fn apply_text_size(app: &App) {
    let (scale, percent) = (app.settings().text_scale(), app.settings().text_size);
    let ui = app.ui();
    ui.global::<Theme>().set_scale(scale);
    let at = Settings::TEXT_SIZES.iter().rposition(|s| *s <= percent).unwrap_or(0);
    ui.global::<AppState>().set_text_size(at as i32);
}

/// `index` in [`Settings::TEXT_SIZES`].
pub fn choose_text_size(app: &App, index: usize) {
    let size = Settings::TEXT_SIZES[index.min(Settings::TEXT_SIZES.len() - 1)];
    app.edit_settings(|s| s.text_size = size);
    apply_text_size(app);
    screens::text_size_changed(app);
}

pub fn choose(app: &App, choice: Choice) {
    app.edit_settings(|s| s.theme = choice);
    apply(app);
}

pub fn toggle(app: &App) {
    let dark = app.ui().global::<Theme>().get_dark();
    choose(app, if dark { Choice::Light } else { Choice::Dark });
}
