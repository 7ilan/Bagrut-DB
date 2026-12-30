//! What the program finds in somebody's own PDF: `cargo run --release -p bagr-cut --example own -- file.pdf…`

use std::path::Path;

fn main() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let taxonomy = bagr_core::data::load_dir(&data).unwrap().taxonomy;
    for path in std::env::args().skip(1) {
        println!("== {path}");
        match bagr_cut::cut_whole(&std::fs::read(&path).unwrap(), "own-0", &taxonomy) {
            Err(e) => println!("{e}"),
            Ok(c) => {
                for q in &c.questions.questions {
                    let s: Vec<_> = q.segments.iter().map(|s| (s.page, s.rect.map(|v| v as i32))).collect();
                    println!("{} {s:?}", q.number);
                }
            }
        }
    }
}
