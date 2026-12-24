//! Light, dark, or as in Windows.

use bagr_core::state::Theme as Choice;
use slint::ComponentHandle;

use crate::app::App;
use crate::{AppState, Theme, frame};

pub fn apply(app: &App) {
    let choice = app.settings().theme;
    let dark = match choice {
        Choice::Light => false,
        Choice::Dark => true,
        Choice::System => frame::system_is_dark(),
    };
    let ui = app.ui();
    ui.global::<Theme>().set_dark(dark);
    ui.global::<AppState>().set_theme_choice(match choice {
        Choice::System => 0,
        Choice::Light => 1,
        Choice::Dark => 2,
    });
    frame::set_dark(&ui, dark);
}

pub fn choose(app: &App, choice: Choice) {
    app.edit_settings(|s| s.theme = choice);
    apply(app);
}

pub fn toggle(app: &App) {
    let dark = app.ui().global::<Theme>().get_dark();
    choose(app, if dark { Choice::Light } else { Choice::Dark });
}
