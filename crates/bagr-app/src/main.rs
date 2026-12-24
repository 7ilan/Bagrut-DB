#![windows_subsystem = "windows"]
//! Bagrut DB, the window. README.md says how the parts fit together and where a screen's author works.

// The seams for the screens are wider than the stubs that use them. Remove this once all screens are written.
#![allow(dead_code)]

mod app;
mod clipboard;
mod downloads;
mod fields;
mod frame;
#[cfg(feature = "harness")]
mod harness;
mod pictures;
mod saver;
mod screens;
mod shell;
mod shortcuts;
mod tabs;
mod theme;
mod words;

slint::include_modules!();

fn main() {
    if let Err(e) = shell::run() {
        frame::fatal(&format!("Bagrut DB לא הצליחה לפתוח חלון.\n\n{e}"));
        std::process::exit(1);
    }
}
