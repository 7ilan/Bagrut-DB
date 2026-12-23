//! Renders exam pages and questions, lays out a [`Sheet`](bagr_core::sheet::Sheet) and exports it as a vector PDF.
//!
//! ```no_run
//! # use bagr_pdf::*; use std::path::PathBuf; use std::sync::Arc;
//! # fn sources(_: &str) -> Option<QuestionSource> { None }
//! # let sheet: bagr_core::sheet::Sheet = todo!();
//! let store = PdfStore::new(16);
//! let out = export(&sheet, &sources, &store)?;           // bytes + layout
//! let cache = BitmapCache::new(64 << 20);
//! let first = cache.sheet_page(&out, 0, 900);            // Arc<Bitmap>, unchanged pages come from the cache
//! std::fs::write("sheet.pdf", out.pdf())?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Everything is `Send + Sync` and may be called from background threads.

mod cache;
mod export;
mod layout;
mod pdf;
#[cfg(windows)]
pub mod print;
mod text;

pub use cache::BitmapCache;
pub use export::{Exported, export};
pub use layout::{Layout, PageLayout, Part, PlacedItem, QuestionSource, Resolver, layout};
pub use pdf::{Bitmap, PdfFile, PdfStore, QuestionBitmap, render_question};

/// What can go wrong. A question that cannot be found or opened is not an error here: it is drawn as a
/// placeholder and listed in [`Layout::missing`].
#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    /// The file is not a readable PDF.
    InvalidPdf(String),
    Export(String),
    Print(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::InvalidPdf(e) => write!(f, "invalid PDF: {e}"),
            Error::Export(e) => write!(f, "PDF export failed: {e}"),
            Error::Print(e) => write!(f, "printing failed: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}
