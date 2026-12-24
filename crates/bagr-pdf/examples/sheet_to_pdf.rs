//! `cargo run --example sheet_to_pdf -- sheet.json out.pdf`
//!
//! Questions are looked up in `data/questions`, PDFs in `data/pdf`.

use bagr_core::geom::Segment;
use bagr_pdf::{BitmapCache, PdfStore, QuestionSource, export};
use serde_json::Value;
use std::path::Path;
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(input), Some(output)) = (args.first(), args.get(1)) else {
        return Err("usage: sheet_to_pdf sheet.json out.pdf".into());
    };
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let read = |p: &Path| -> Option<Value> { serde_json::from_slice(&std::fs::read(p).ok()?).ok() };
    let resolver = |id: &str| {
        let exam = id.rsplit_once("-q")?.0;
        let file = read(&data.join("questions").join(format!("{exam}.json")))?;
        let q = file["questions"]
            .as_array()?
            .iter()
            .find(|q| q["id"] == id)?;
        let segments: Vec<Segment> = serde_json::from_value(q["segments"].clone()).ok()?;
        Some(QuestionSource {
            pdf: data.join("pdf").join(format!("{exam}.pdf")),
            segments,
            label: exam.to_owned(),
        })
    };
    let mut sheet: bagr_core::sheet::Sheet = serde_json::from_slice(&std::fs::read(input)?)?;
    let store = PdfStore::new(16);

    let ms = |t: Instant| t.elapsed().as_secs_f32() * 1000.0;
    let t = Instant::now();
    let out = export(&sheet, &resolver, &store)?;
    println!(
        "first export {:.0} ms, {} pages, {} KB",
        ms(t),
        out.page_count(),
        out.pdf().len() / 1024
    );
    std::fs::write(output, out.pdf())?;
    if !out.layout.missing.is_empty() {
        println!("questions not found: {:?}", out.layout.missing);
    }

    let cache = BitmapCache::new(64 << 20);
    let draw = |e: &bagr_pdf::Exported| {
        (0..e.page_count()).for_each(|p| drop(cache.sheet_page(e, p, 1000)))
    };
    let t = Instant::now();
    draw(&out);
    println!(
        "all pages at 1000 px {:.0} ms, cache {} KB",
        ms(t),
        cache.bytes() / 1024
    );
    for item in sheet.items.iter_mut() {
        if let bagr_core::sheet::Item::Question { title, .. } = item {
            title.push_str(" (ב)");
            break;
        }
    }
    let t = Instant::now();
    let edited = export(&sheet, &resolver, &store)?;
    let exported = ms(t);
    draw(&edited);
    println!(
        "after a title edit: export {exported:.0} ms, with preview {:.0} ms",
        ms(t)
    );
    Ok(())
}
