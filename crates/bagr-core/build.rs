//! Packs data/*.json into one compact blob that the library embeds.

#[allow(dead_code)]
#[path = "src/data.rs"]
mod data;
#[path = "src/geom.rs"]
mod geom;

use std::path::Path;

fn main() {
    // Read when the script runs: `env!` would keep the old path in a cached script after the project folder moves.
    let root = Path::new(&std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR")).join("../../data");
    println!("cargo::rerun-if-changed=src/data.rs");
    println!("cargo::rerun-if-changed=src/geom.rs");
    // A path that does not exist yet makes cargo run this script on every build, which picks it up when it appears.
    for p in ["manifest.json", "taxonomy.json", "solutions.json", "questions", "tags"] {
        println!("cargo::rerun-if-changed={}", root.join(p).display());
    }
    let bundle = match data::load_dir(&root) {
        Ok(b) => b,
        Err(e) => {
            for line in e.to_string().lines() {
                println!("cargo::error={line}");
            }
            std::process::exit(1);
        }
    };
    if bundle.manifest.exams.is_empty() {
        println!("cargo::error=no exams found in {}", root.display());
        std::process::exit(1);
    }
    let out = Path::new(&std::env::var_os("OUT_DIR").expect("OUT_DIR")).join("bundle.json");
    std::fs::write(out, serde_json::to_vec(&bundle).expect("serialise")).expect("write bundle");
}
