//! Divides the questions in `data/` that consist of small ones, and their answers. Needs the exam PDFs. Run it after
//! `tools/cut/cut.py` or `answers.py` made the files of an exam anew; `tools/cut/small.py` puts the result in place.
//!
//!     cargo run --release -p bagr-cut --example small -- [exam ids]

use std::path::PathBuf;

use bagr_core::data::load_dir;

fn main() {
    let ids: Vec<String> = std::env::args().skip(1).collect();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let pdfs = std::env::var_os("BAGRUT_DB_DATA").map_or(root.clone(), PathBuf::from);
    let data = load_dir(&root).expect("data");
    let mut out = Vec::new();
    for file in data.questions.iter().filter(|f| ids.contains(&f.exam_id)) {
        let id = &file.exam_id;
        let read = |folder: &str| std::fs::read(pdfs.join(folder).join(format!("{id}.pdf")));
        let questions = bagr_cut::check::divided(&read("pdf").expect("exam"), file).expect("exam");
        let answers = data.solutions.solutions.iter().find(|s| s.exam_id == *id).map(|s| {
            let pdf = read("solutions").expect("solution");
            bagr_cut::check::small_answers(&pdf, &questions, &s.parts).expect("solution")
        });
        // Straight to text: a `Value` would make long numbers of these short ones.
        let text = |x: serde_json::Result<String>| x.unwrap();
        let (questions, answers) = (text(serde_json::to_string(&questions)), text(serde_json::to_string(&answers)));
        out.push(format!("{{\"questions\":{questions},\"small\":{answers}}}"));
    }
    println!("[{}]", out.join(",\n"));
}
