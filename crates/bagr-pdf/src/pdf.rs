//! Reading and rasterising PDFs.

use crate::Error;
use bagr_core::geom::{Rect, Segment};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_syntax::Pdf;
use hayro::kurbo::Affine;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::{Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{RenderCache, RenderSettings, render_into};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// Opaque RGBA, 4 bytes per pixel, rows from the top, no padding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Bitmap {
    fn white(width: u32, height: u32) -> Self {
        Bitmap {
            width,
            height,
            rgba: vec![255; width as usize * height as usize * 4],
        }
    }

    fn fill_white(&mut self, x: std::ops::Range<u32>, y: std::ops::Range<u32>) {
        let (x0, x1) = (
            x.start.min(self.width) as usize,
            x.end.min(self.width) as usize,
        );
        for row in y.start..y.end.min(self.height) {
            let start = row as usize * self.width as usize;
            self.rgba[(start + x0) * 4..(start + x1.max(x0)) * 4].fill(255);
        }
    }
}

struct Inner {
    data: Arc<Vec<u8>>,
    pdf: Pdf,
    id: u64,
    embed: OnceLock<Option<krilla::pdf::PdfDocument>>,
}

/// An open PDF. Cheap to clone.
#[derive(Clone)]
pub struct PdfFile(Arc<Inner>);

impl PdfFile {
    pub fn open(path: &Path) -> Result<Self, Error> {
        Self::from_bytes(std::fs::read(path)?)
    }

    pub fn from_bytes(data: Vec<u8>) -> Result<Self, Error> {
        let mut h = DefaultHasher::new();
        data.hash(&mut h);
        let data = Arc::new(data);
        let pdf = Pdf::new(data.clone()).map_err(|e| Error::InvalidPdf(e.to_string()))?;
        Ok(PdfFile(Arc::new(Inner {
            data,
            pdf,
            id: h.finish(),
            embed: OnceLock::new(),
        })))
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0.data
    }

    pub fn page_count(&self) -> usize {
        self.0.pdf.pages().len()
    }

    /// Width and height of a page as displayed, in points.
    pub fn page_size(&self, page: usize) -> Option<(f32, f32)> {
        self.0.pdf.pages().get(page).map(|p| p.render_dimensions())
    }

    /// The whole page, `width` pixels wide. `None` if there is no such page.
    pub fn render_page(&self, page: usize, width: u32) -> Option<Bitmap> {
        let (w, h) = self.page_size(page)?;
        let scale = width as f32 / w;
        Some(self.render_area(page, (0.0, 0.0), scale, width, (h * scale).round() as u32))
    }

    /// `width` x `height` pixels of a page, with `origin` (points) at the top left.
    /// Lets a caller render a very large image in bands.
    pub(crate) fn render_area(
        &self,
        page: usize,
        origin: (f32, f32),
        scale: f32,
        width: u32,
        height: u32,
    ) -> Bitmap {
        let (w, h) = (
            width.clamp(1, u16::MAX as u32) as u16,
            height.clamp(1, u16::MAX as u32) as u16,
        );
        let Some(page) = self.0.pdf.pages().get(page) else {
            return Bitmap::white(w as u32, h as u32);
        };
        let transform = Affine::scale(scale as f64)
            * Affine::translate((-origin.0 as f64, -origin.1 as f64))
            * page.initial_transform(true).to_kurbo();
        let mut ctx = RenderContext::new(w, h);
        render_into(
            page,
            &RenderCache::new(),
            &InterpreterSettings::default(),
            &RenderSettings::default(),
            &mut ctx,
            transform,
        );
        ctx.flush();
        let mut pixmap = Pixmap::new(w, h);
        ctx.render_with(
            &mut pixmap,
            &mut Resources::default(),
            RasterizerSettings {
                target_init: TargetInit::Clear(WHITE),
                ..Default::default()
            },
        );
        Bitmap {
            width: w as u32,
            height: h as u32,
            rgba: pixmap.data_as_u8_slice().to_vec(),
        }
    }

    /// A segment at `scale` pixels per point, masks blanked.
    pub(crate) fn render_segment(&self, seg: &Segment, scale: f32) -> Bitmap {
        let [x0, y0, x1, y1] = seg.rect;
        let px = |v: f32| (v * scale).round().max(1.0) as u32;
        let mut bmp =
            self.render_area(seg.page as usize, (x0, y0), scale, px(x1 - x0), px(y1 - y0));
        for m in &seg.masks {
            let at = |v: f32| ((v) * scale).round().max(0.0) as u32;
            bmp.fill_white(at(m[0] - x0)..at(m[2] - x0), at(m[1] - y0)..at(m[3] - y0));
        }
        bmp
    }

    /// Vertical stretches of a segment without any ink, top to bottom, in page points.
    pub(crate) fn white_gaps(&self, seg: &Segment) -> Vec<(f32, f32)> {
        const SCALE: f32 = 2.0;
        let bmp = self.render_segment(seg, SCALE);
        let row = bmp.width as usize * 4;
        let mut gaps = Vec::new();
        let mut start = None;
        for (i, r) in bmp.rgba.chunks_exact(row).enumerate() {
            match (r.iter().all(|&b| b > 250), start) {
                (true, None) => start = Some(i),
                (false, Some(s)) => {
                    gaps.push((s, i));
                    start = None;
                }
                _ => {}
            }
        }
        if let Some(s) = start {
            gaps.push((s, bmp.height as usize));
        }
        gaps.into_iter()
            .map(|(a, b)| {
                (
                    seg.rect[1] + a as f32 / SCALE,
                    seg.rect[1] + b as f32 / SCALE,
                )
            })
            .collect()
    }

    /// Identifies the content, for cache keys.
    pub(crate) fn id(&self) -> u64 {
        self.0.id
    }

    pub(crate) fn embeddable(&self) -> Option<&krilla::pdf::PdfDocument> {
        self.0
            .embed
            .get_or_init(|| {
                let pdf = krilla::pdf::Pdf::new(self.0.data.clone()).ok()?;
                Some(krilla::pdf::PdfDocument::new(Arc::new(pdf)))
            })
            .as_ref()
    }
}

/// Keeps the most recently used exam PDFs open.
pub struct PdfStore {
    limit: usize,
    files: Mutex<Vec<(PathBuf, PdfFile)>>,
}

impl PdfStore {
    /// `limit` = how many files stay open. An exam takes 0.1 to 2 MB.
    pub fn new(limit: usize) -> Self {
        PdfStore {
            limit: limit.max(1),
            files: Mutex::new(Vec::new()),
        }
    }

    /// The file at this path has changed.
    pub fn forget(&self, path: &Path) {
        self.files.lock().unwrap().retain(|(p, _)| p != path);
    }

    /// Any file may have changed.
    pub fn forget_all(&self) {
        self.files.lock().unwrap().clear();
    }

    pub fn open(&self, path: &Path) -> Result<PdfFile, Error> {
        {
            let mut files = self.files.lock().unwrap();
            if let Some(i) = files.iter().position(|(p, _)| p == path) {
                let hit = files.remove(i);
                files.push(hit);
                return Ok(files[files.len() - 1].1.clone());
            }
        }
        let file = PdfFile::open(path)?;
        let mut files = self.files.lock().unwrap();
        files.retain(|(p, _)| p != path);
        files.push((path.to_owned(), file.clone()));
        if files.len() > self.limit {
            files.remove(0);
        }
        Ok(file)
    }
}

/// A rendered question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionBitmap {
    pub bitmap: Bitmap,
    /// Left edge of the text column in the bitmap; more than 0 when something sticks out on the left.
    pub column_x: u32,
    pub column_width: u32,
}

/// White space between two stacked segments, as a part of the column width.
pub(crate) const SEGMENT_GAP: f32 = 0.016;

pub(crate) fn is_usable(seg: &Segment, file: &PdfFile) -> bool {
    let ok = |r: &Rect| r.iter().all(|v| v.is_finite()) && r[2] > r[0] && r[3] > r[1];
    ok(&seg.rect)
        && seg.column.iter().all(|v| v.is_finite())
        && seg.column[1] - seg.column[0] > 10.0
        && (seg.page as usize) < file.page_count()
}

/// Draws the segments under each other so that every text column is `column_width` pixels wide.
pub fn render_question(file: &PdfFile, segments: &[Segment], column_width: u32) -> QuestionBitmap {
    let column_width = column_width.clamp(16, 16_000);
    let segs: Vec<_> = segments.iter().filter(|s| is_usable(s, file)).collect();
    let scale = |s: &Segment| column_width as f32 / (s.column[1] - s.column[0]);
    let over = |f: &dyn Fn(&Segment) -> f32| {
        segs.iter()
            .map(|s| f(s).max(0.0).round())
            .fold(0.0, f32::max) as u32
    };
    let left = over(&|s| (s.column[0] - s.rect[0]) * scale(s));
    let right = over(&|s| (s.rect[2] - s.column[1]) * scale(s));
    let gap = (column_width as f32 * SEGMENT_GAP).round() as u32;

    let width = left + column_width + right;
    let mut out = Bitmap::white(width, 0);
    for (i, s) in segs.iter().enumerate() {
        let part = file.render_segment(s, scale(s));
        let top = out.height + if i > 0 { gap } else { 0 };
        out.height = top + part.height;
        out.rgba
            .resize(out.height as usize * width as usize * 4, 255);
        let x = (left as f32 + (s.rect[0] - s.column[0]) * scale(s))
            .round()
            .max(0.0) as usize;
        let n = (part.width as usize).min((width as usize).saturating_sub(x));
        for (row, src) in part.rgba.chunks_exact(part.width as usize * 4).enumerate() {
            let at = ((top as usize + row) * width as usize + x) * 4;
            out.rgba[at..at + n * 4].copy_from_slice(&src[..n * 4]);
        }
    }
    QuestionBitmap {
        bitmap: out,
        column_x: left,
        column_width,
    }
}
