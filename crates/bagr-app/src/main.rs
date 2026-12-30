#![windows_subsystem = "windows"]
//! Bagrut DB, the window. README.md says how the parts fit together and where a screen's author works.

mod app;
mod clipboard;
mod cutter;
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
mod single;
mod tabs;
mod theme;
mod updates;
mod words;

slint::include_modules!();

fn main() {
    if let Err(e) = shell::run() {
        frame::fatal(&format!("Bagrut DB לא הצליחה לפתוח חלון.\n\n{e}"));
        std::process::exit(1);
    }
}
