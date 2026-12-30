//! Writes a laid out sheet as a vector PDF.

use crate::Error;
use crate::layout::{Layout, Op, Resolver, layout};
use crate::pdf::{Bitmap, PdfFile, PdfStore};
use crate::text::Line;
use bagr_core::geom::Segment;
use bagr_core::sheet::Sheet;
use krilla::color::luma;
use krilla::configure::{ConfigurationBuilder, PdfVersion};
use krilla::geom::{Path, PathBuilder, Point, Rect, Size, Transform};
use krilla::metadata::{Metadata, TextDirection};
use krilla::page::PageSettings;
use krilla::paint::{Fill, FillRule};
use krilla::surface::Surface;
use krilla::text::{GlyphId, KrillaGlyph};
use krilla::{Document, SerializeSettings};

/// A finished sheet.
pub struct Exported {
    pub layout: Layout,
    file: PdfFile,
    pub(crate) fingerprints: Vec<u64>,
}

impl Exported {
    /// The PDF, ready to be written to a file or printed.
    pub fn pdf(&self) -> &[u8] {
        self.file.bytes()
    }

    pub fn page_count(&self) -> usize {
        self.layout.pages.len()
    }

    /// Draws a page from the PDF itself, so it shows exactly what will be printed.
    /// [`BitmapCache::sheet_page`](crate::BitmapCache::sheet_page) does the same and remembers the result.
    pub fn render_page(&self, page: usize, width: u32) -> Option<Bitmap> {
        self.file.render_page(page, width)
    }
}

/// Lays out the sheet and writes the PDF.
pub fn export(sheet: &Sheet, resolver: &dyn Resolver, store: &PdfStore) -> Result<Exported, Error> {
    let layout = layout(sheet, resolver, store);
    let bytes = write(sheet, &layout, PdfVersion::Pdf17)
        .or_else(|_| write(sheet, &layout, PdfVersion::Pdf20))?;
    let fingerprints = layout.pages.iter().map(|p| p.fingerprint()).collect();
    Ok(Exported {
        layout,
        file: PdfFile::from_bytes(bytes)?,
        fingerprints,
    })
}

pub(crate) fn settings(version: PdfVersion) -> Result<SerializeSettings, Error> {
    Ok(SerializeSettings {
        configuration: ConfigurationBuilder::new()
            .with_version(version)
            .finish()
            .map_err(|e| Error::Export(format!("{e:?}")))?,
        enable_tagging: false,
        ..Default::default()
    })
}

fn write(sheet: &Sheet, layout: &Layout, version: PdfVersion) -> Result<Vec<u8>, Error> {
    let fail = |e: &dyn std::fmt::Debug| Error::Export(format!("{e:?}"));
    let mut doc = Document::new_with(settings(version)?);
    doc.set_metadata(
        Metadata::new()
            .title(sheet.title.replace("__", ""))
            .language("he".into())
            .creator("Bagrut DB".into())
            .text_direction(TextDirection::RightToLeft),
    );
    let (w, h) = layout.page_size;
    for page in &layout.pages {
        let settings =
            PageSettings::from_wh(w, h).ok_or_else(|| Error::Export("page size".into()))?;
        let mut out = doc.start_page_with(settings);
        let mut surface = out.surface();
        for op in &page.ops {
            match op {
                Op::Text { line, x, y, gray } => draw_line(&mut surface, line, *x, *y, *gray),
                Op::Exam {
                    file,
                    segment,
                    x,
                    y,
                    scale,
                } => draw_exam(&mut surface, file, segment, *x, *y, *scale),
            }
        }
        surface.finish();
        out.finish();
    }
    doc.finish().map_err(|e| fail(&e))
}

fn draw_line(surface: &mut Surface, line: &Line, x: f32, y: f32, gray: f32) {
    let color: krilla::color::Color = if gray > 0.0 {
        luma::Color::new((gray * 255.0) as u8).into()
    } else {
        luma::Color::black().into()
    };
    surface.set_fill(Some(Fill {
        paint: color.into(),
        ..Default::default()
    }));
    for run in &line.runs {
        let Some(font) = run.font.data() else {
            continue;
        };
        let glyphs: Vec<_> = run
            .glyphs
            .iter()
            .map(|g| {
                KrillaGlyph::new(
                    GlyphId::new(g.id),
                    g.advance,
                    g.dx,
                    g.dy,
                    0.0,
                    g.range.clone(),
                    None,
                )
            })
            .collect();
        let start = Point::from_xy(x + run.x, y + run.y);
        surface.draw_glyphs(
            start,
            &glyphs,
            font.krilla.clone(),
            &run.text,
            run.size,
            false,
        );
    }
    for r in &line.rules {
        let half = r.thickness / 2.0;
        if let Some(path) = rects(&[[x + r.x0, y + r.y - half, x + r.x1, y + r.y + half]]) {
            surface.draw_path(&path);
        }
    }
}

fn rects(list: &[bagr_core::geom::Rect]) -> Option<Path> {
    let mut b = PathBuilder::new();
    for r in list {
        b.push_rect(Rect::from_ltrb(r[0], r[1], r[2], r[3])?);
    }
    b.finish()
}

/// Embeds the exam page and shows only the segment, without its masks.
fn draw_exam(surface: &mut Surface, file: &PdfFile, seg: &Segment, x: f32, y: f32, scale: f32) {
    let page = seg.page as usize;
    let (Some(pdf), Some((w, h))) = (file.embeddable(), file.page_size(page)) else {
        return;
    };
    let Some(size) = Size::from_wh(w, h) else {
        return;
    };
    let r = seg.rect;
    surface.push_transform(&Transform::from_row(
        scale,
        0.0,
        0.0,
        scale,
        x - r[0] * scale,
        y - r[1] * scale,
    ));
    let mut clips = 0;
    if let Some(path) = rects(&[r]) {
        surface.push_clip_path(&path, &FillRule::NonZero);
        clips += 1;
    }
    // One clip per mask, "everything but the mask", so overlapping masks work as well.
    for m in &seg.masks {
        if m[2] <= r[0] || m[0] >= r[2] || m[3] <= r[1] || m[1] >= r[3] {
            continue;
        }
        // Past the edge that it reaches: two edges on one line would leave a hair of what lies between them.
        let low = |m: f32, r: f32| if m <= r { r - 0.5 } else { m };
        let high = |m: f32, r: f32| if m >= r { r + 0.5 } else { m };
        let hole = [
            low(m[0], r[0]),
            low(m[1], r[1]),
            high(m[2], r[2]),
            high(m[3], r[3]),
        ];
        let around = [r[0] - 1.0, r[1] - 1.0, r[2] + 1.0, r[3] + 1.0];
        if let Some(path) = rects(&[around, hole]) {
            surface.push_clip_path(&path, &FillRule::EvenOdd);
            clips += 1;
        }
    }
    surface.draw_pdf_page(pdf, size, page);
    for _ in 0..clips {
        surface.pop();
    }
    surface.pop();
}
