//! Reading the PDFs of new exams: the one place that connects `bagr-cut` and `bagr-pdf` with the watch in `bagr-core`.

use bagr_core::data::{QuestionFile, Taxonomy};
use bagr_core::watch::{Answers, Divided, Reader};
use bagr_pdf::PdfFile;

pub struct Cutter;

impl Reader for Cutter {
    fn pages(&self, pdf: &[u8]) -> Result<Vec<(f32, f32)>, String> {
        let file = PdfFile::from_bytes(pdf.to_vec()).map_err(|e| e.to_string())?;
        let size = |page| file.page_size(page).filter(|(w, h)| *w >= 100.0 && *h >= 100.0);
        (0..file.page_count()).map(|p| size(p).ok_or_else(|| format!("page {p} has no size"))).collect()
    }

    // Until `bagr-cut` is connected, new exams are shown page by page, and solutions wait.
    fn divide(&self, _pdf: &[u8], _exam_id: &str, _taxonomy: &Taxonomy) -> Result<Divided, String> {
        Err("bagr-cut is not connected".into())
    }

    fn answers(&self, _pdf: &[u8], _questions: &QuestionFile) -> Result<Answers, String> {
        Err("bagr-cut is not connected".into())
    }
}
