//! `cargo run -p bagr-core --example validate [data-dir]`: exit code 1 when there are errors.

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let default = || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let dir = std::env::args_os().nth(1).map_or_else(default, PathBuf::from);
    let bundle = match bagr_core::data::load_dir(&dir) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let found = bagr_core::validate::validate(&bundle);
    for w in &found.warnings {
        println!("warning: {w}");
    }
    for e in &found.errors {
        println!("error: {e}");
    }
    println!(
        "{} exams, {} questions, {} warnings, {} errors",
        bundle.manifest.exams.len(),
        bundle.questions.iter().map(|q| q.questions.len()).sum::<usize>(),
        found.warnings.len(),
        found.errors.len(),
    );
    if found.errors.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
