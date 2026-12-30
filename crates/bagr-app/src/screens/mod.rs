//! One module per screen, each with its .slint file in ui/screens. A module has `wire`, which connects the callbacks
//! once, and `on_event`, which hears every [`Event`]. This file only passes things on.

pub mod changelog;
pub mod exam;
pub mod my_test;
pub mod own;
pub mod settings;
pub mod table;

use slint::SharedString;

use crate::app::{App, Event};
use crate::tabs::Content;

pub fn wire(app: &App) {
    table::wire(app);
    exam::wire(app);
    my_test::wire(app);
    settings::wire(app);
    changelog::wire(app);
    own::wire(app);
}

pub fn on_event(app: &App, event: &Event) {
    table::on_event(app, event);
    exam::on_event(app, event);
    my_test::on_event(app, event);
    settings::on_event(app, event);
    changelog::on_event(app, event);
    own::on_event(app, event);
}

/// For what is measured in Rust; the rest follows `Theme.scale` by itself.
pub fn text_size_changed(app: &App) {
    table::refit(app);
    my_test::text_size_changed(app);
}

/// A key that no field, button or window shortcut wanted, for the screen on show. True = used.
pub fn on_key(app: &App, text: &SharedString, ctrl: bool, shift: bool, alt: bool) -> bool {
    if own::is_open(app) {
        return own::on_key(app, text, ctrl, shift, alt);
    }
    let content = app.tabs().active().content;
    match content {
        Content::Table => table::on_key(app, text, ctrl, shift, alt),
        Content::Exam(_) | Content::Similar(_) | Content::Favourites => exam::on_key(app, text, ctrl, shift, alt),
        Content::Test => my_test::on_key(app, text, ctrl, shift, alt),
        Content::Settings | Content::Changelog => false,
    }
}
