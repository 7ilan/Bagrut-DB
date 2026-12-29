//! Reading the PDFs of new exams: the one place that connects `bagr-cut` and `bagr-pdf` with the watch in `bagr-core`.

use bagr_core::data::{QuestionFile, SolutionKind, Taxonomy};
use bagr_core::watch::{Answers, Divided, Reader};
use bagr_pdf::PdfFile;

pub struct Cutter;

impl Reader for Cutter {
    fn pages(&self, pdf: &[u8]) -> Result<Vec<(f32, f32)>, String> {
        let file = PdfFile::from_bytes(pdf.to_vec()).map_err(|e| e.to_string())?;
        let size = |page| file.page_size(page).filter(|(w, h)| *w >= 100.0 && *h >= 100.0);
        (0..file.page_count()).map(|p| size(p).ok_or_else(|| format!("page {p} has no size"))).collect()
    }

    fn divide(&self, pdf: &[u8], exam_id: &str, taxonomy: &Taxonomy) -> Result<Divided, String> {
        let c = bagr_cut::cut(pdf, exam_id, taxonomy).map_err(|e| e.to_string())?;
        // In a test, last year's paper stands for a new one.
        let as_printed = !cfg!(feature = "harness");
        Ok(Divided {
            questions: c.questions,
            tags: c.tags,
            text_layer: c.text_layer,
            code: c.code.filter(|_| as_printed),
            year: c.year.filter(|_| as_printed),
            month: c.month.filter(|_| as_printed),
        })
    }

    fn answers(&self, pdf: &[u8], questions: &QuestionFile) -> Result<Answers, String> {
        let a = bagr_cut::answers(pdf, questions).map_err(|e| e.to_string())?;
        // Worked solutions have not been published since 2014.
        Ok(Answers {
            kind: SolutionKind::FinalAnswers,
            parts: a.parts,
            small: a.small,
            show_pages: a.show_pages,
            show_bottom: None,
        })
    }
}
