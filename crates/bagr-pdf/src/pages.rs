//! Pages out of photos, turned pages, and pages made flat: for the user's own exams. The result is always a new PDF, so that
//! the rest of the program knows nothing of photos.

use std::fmt::Write as _;
use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader, RgbImage};
use krilla::geom::{Size, Transform};
use krilla::page::PageSettings;

use crate::Error;
use crate::pdf::PdfFile;

/// Width of a page that was a photo, that of A4.
const WIDTH: f32 = 595.0;
/// Pixels of a photo along its longer side. A phone gives twice as many, which nobody would see on paper.
const LONGEST: u32 = 2400;
/// Pixels per point for a page that is made flat: 200 in an inch.
const FLAT: f32 = 2.8;
const QUALITY: u8 = 86;
const MAX_PIXELS: u32 = 20_000;

/// Whether the bytes are a picture that [`from_photo`] reads.
pub fn is_photo(bytes: &[u8]) -> bool {
    image::guess_format(bytes).is_ok()
}

/// One page with the photo, the right way up and with white paper.
pub fn from_photo(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    let bad = |e: image::ImageError| Error::InvalidPdf(e.to_string());
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?.into_decoder().map_err(bad)?;
    let (w, h) = decoder.dimensions();
    if w < 20 || h < 20 || w.max(h) > MAX_PIXELS {
        return Err(Error::InvalidPdf("size of the picture".into()));
    }
    let turn = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut photo = DynamicImage::from_decoder(decoder).map_err(bad)?;
    if photo.width().max(photo.height()) > LONGEST {
        photo = photo.resize(LONGEST, LONGEST, image::imageops::FilterType::Triangle);
    }
    photo.apply_orientation(turn);
    let mut photo = on_white(photo);
    whiten(&mut photo);
    let height = WIDTH * photo.height() as f32 / photo.width() as f32;
    picture_page(&photo, WIDTH, height)
}

fn on_white(photo: DynamicImage) -> RgbImage {
    if !photo.color().has_alpha() {
        return photo.into_rgb8();
    }
    let photo = photo.into_rgba8();
    RgbImage::from_fn(photo.width(), photo.height(), |x, y| {
        let [r, g, b, a] = photo.get_pixel(x, y).0;
        let over = |v: u8| ((v as u32 * a as u32 + 255 * (255 - a as u32)) / 255) as u8;
        image::Rgb([over(r), over(g), over(b)])
    })
}

/// Paper in a photo is grey, and darker in one corner. Divides by how bright the paper is around each pixel.
fn whiten(p: &mut RgbImage) {
    const CELL: u32 = 32;
    let (w, h) = p.dimensions();
    let (cols, rows) = (w.div_ceil(CELL) as usize, h.div_ceil(CELL) as usize);
    // The brightness that nine of ten pixels of a cell stay under.
    let mut paper = vec![[255f32; 3]; cols * rows];
    for (i, cell) in paper.iter_mut().enumerate() {
        let (cx, cy) = ((i % cols) as u32 * CELL, (i / cols) as u32 * CELL);
        for (k, v) in cell.iter_mut().enumerate() {
            let mut count = [0u32; 256];
            let mut n = 0;
            for y in (cy..(cy + CELL).min(h)).step_by(2) {
                for x in (cx..(cx + CELL).min(w)).step_by(2) {
                    count[p.get_pixel(x, y).0[k] as usize] += 1;
                    n += 1;
                }
            }
            let mut above = 0;
            *v = (0..256).rev().find(|&b| {
                above += count[b];
                above * 10 > n
            }).unwrap_or(255) as f32;
        }
    }
    // A cell inside a dark figure goes by its neighbours, and there are no steps between cells.
    let bright = |c: &[f32; 3]| c.iter().sum::<f32>();
    let around = |from: &[[f32; 3]], i: usize| -> Vec<[f32; 3]> {
        let (x, y) = ((i % cols) as i32, (i / cols) as i32);
        let near = (-2..=2).flat_map(|dy| (-2..=2).map(move |dx| (x + dx, y + dy)));
        near.filter(|(x, y)| (0..cols as i32).contains(x) && (0..rows as i32).contains(y))
            .map(|(x, y)| from[y as usize * cols + x as usize])
            .collect()
    };
    let filled: Vec<[f32; 3]> = (0..paper.len())
        .map(|i| around(&paper, i).into_iter().max_by(|a, b| bright(a).total_cmp(&bright(b))).unwrap_or([255.0; 3]))
        .collect();
    let smooth: Vec<[f32; 3]> = (0..filled.len())
        .map(|i| {
            let near = around(&filled, i);
            std::array::from_fn(|k| near.iter().map(|c| c[k]).sum::<f32>() / near.len() as f32)
        })
        .collect();
    let at = |v: u32, n: usize| {
        let f = ((v as f32 + 0.5) / CELL as f32 - 0.5).clamp(0.0, (n - 1) as f32);
        (f as usize, (f as usize + 1).min(n - 1), f.fract())
    };
    for y in 0..h {
        let (y0, y1, fy) = at(y, rows);
        for x in 0..w {
            let (x0, x1, fx) = at(x, cols);
            let px = &mut p.get_pixel_mut(x, y).0;
            for (k, v) in px.iter_mut().enumerate() {
                let mix = |r: usize| smooth[r * cols + x0][k] * (1.0 - fx) + smooth[r * cols + x1][k] * fx;
                // Not brighter than four times: what is black all around was no paper.
                let white = (mix(y0) * (1.0 - fy) + mix(y1) * fy).max(64.0);
                *v = (*v as f32 * 262.0 / white).min(255.0) as u8;
            }
        }
    }
}

/// A PDF of one page that is all picture.
fn picture_page(p: &RgbImage, w: f32, h: f32) -> Result<Vec<u8>, Error> {
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, QUALITY).encode_image(p).map_err(|e| Error::Export(e.to_string()))?;
    let mut out: Vec<u8> = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut places = Vec::new();
    let draw = format!("q {w} 0 0 {h} 0 0 cm /P Do Q");
    let objects: [(String, &[u8]); 5] = [
        ("<</Type/Catalog/Pages 2 0 R>>".into(), b""),
        ("<</Type/Pages/Kids[3 0 R]/Count 1>>".into(), b""),
        (
            format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 {w} {h}]/Contents 4 0 R/Resources<</XObject<</P 5 0 R>>>>>>"),
            b"",
        ),
        (format!("<</Length {}>>", draw.len()), draw.as_bytes()),
        (
            format!(
                "<</Type/XObject/Subtype/Image/Width {}/Height {}/ColorSpace/DeviceRGB/BitsPerComponent 8/Filter/DCTDecode/Length {}>>",
                p.width(),
                p.height(),
                jpeg.len()
            ),
            &jpeg,
        ),
    ];
    for (i, (dictionary, stream)) in objects.iter().enumerate() {
        places.push(out.len());
        out.extend(format!("{} 0 obj\n{dictionary}\n", i + 1).bytes());
        if !stream.is_empty() {
            out.extend(b"stream\n");
            out.extend(*stream);
            out.extend(b"\nendstream\n");
        }
        out.extend(b"endobj\n");
    }
    let start = out.len();
    let mut end = format!("xref\n0 {}\n0000000000 65535 f \n", places.len() + 1);
    for p in &places {
        let _ = write!(end, "{p:010} 00000 n \n");
    }
    let _ = write!(end, "trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{start}\n%%EOF\n", places.len() + 1);
    out.extend(end.bytes());
    Ok(out)
}

/// A page of the new file: which file and page it is, and by how many quarters it is turned to the right.
#[derive(Clone)]
pub struct Leaf {
    pub file: PdfFile,
    pub page: usize,
    pub quarters: u8,
}

/// All pages of a file as they are.
pub fn leaves(file: &PdfFile) -> Vec<Leaf> {
    (0..file.page_count()).map(|page| Leaf { file: file.clone(), page, quarters: 0 }).collect()
}

/// One PDF of all these pages. Words stay words and pictures stay as sharp as they were.
pub fn bind(leaves: &[Leaf]) -> Result<Vec<u8>, Error> {
    let settings = || crate::export::settings(krilla::configure::PdfVersion::Pdf17);
    bind_with(leaves, settings()?).or_else(|_| bind_with(leaves, crate::export::settings(krilla::configure::PdfVersion::Pdf20)?))
}

fn bind_with(leaves: &[Leaf], settings: krilla::SerializeSettings) -> Result<Vec<u8>, Error> {
    let odd = || Error::Export("page size".into());
    let mut doc = krilla::Document::new_with(settings);
    for l in leaves {
        let (w, h) = l.file.page_size(l.page).ok_or_else(odd)?;
        let pdf = l.file.embeddable().ok_or_else(|| Error::InvalidPdf("cannot be copied".into()))?;
        let size = Size::from_wh(w, h).ok_or_else(odd)?;
        let (page, to) = match l.quarters % 4 {
            0 => ((w, h), Transform::from_row(1.0, 0.0, 0.0, 1.0, 0.0, 0.0)),
            1 => ((h, w), Transform::from_row(0.0, 1.0, -1.0, 0.0, h, 0.0)),
            2 => ((w, h), Transform::from_row(-1.0, 0.0, 0.0, -1.0, w, h)),
            _ => ((h, w), Transform::from_row(0.0, -1.0, 1.0, 0.0, 0.0, w)),
        };
        let mut out = doc.start_page_with(PageSettings::from_wh(page.0, page.1).ok_or_else(odd)?);
        let mut surface = out.surface();
        surface.push_transform(&to);
        surface.draw_pdf_page(pdf, size, l.page);
        surface.pop();
        surface.finish();
        out.finish();
    }
    doc.finish().map_err(|e| Error::Export(format!("{e:?}")))
}

/// Four corners on a page, in points: top left, top right, bottom right, bottom left.
pub type Corners = [[f32; 2]; 4];

/// From a place in the flat picture, 0 to 1 each way, to the place on the page, for a camera that stood anywhere.
#[derive(Clone, Copy)]
pub struct Flat([f32; 8]);

impl Flat {
    /// `None` = the corners make no shape that a sheet of paper can have.
    pub fn new(c: &Corners) -> Option<Flat> {
        // All four turn the same way.
        let turn = |i: usize| {
            let [a, b, d] = [c[i], c[(i + 1) % 4], c[(i + 2) % 4]];
            (b[0] - a[0]) * (d[1] - b[1]) - (b[1] - a[1]) * (d[0] - b[0])
        };
        if !(0..4).all(|i| turn(i) > 1.0) {
            return None;
        }
        let [p0, p1, p2, p3] = *c;
        let (dx1, dx2, sx) = (p1[0] - p2[0], p3[0] - p2[0], p0[0] - p1[0] + p2[0] - p3[0]);
        let (dy1, dy2, sy) = (p1[1] - p2[1], p3[1] - p2[1], p0[1] - p1[1] + p2[1] - p3[1]);
        let d = dx1 * dy2 - dx2 * dy1;
        let (g, h) = ((sx * dy2 - dx2 * sy) / d, (dx1 * sy - sx * dy1) / d);
        let out = [
            p1[0] - p0[0] + g * p1[0],
            p3[0] - p0[0] + h * p3[0],
            p0[0],
            p1[1] - p0[1] + g * p1[1],
            p3[1] - p0[1] + h * p3[1],
            p0[1],
            g,
            h,
        ];
        out.iter().all(|v| v.is_finite()).then_some(Flat(out))
    }

    pub fn at(&self, u: f32, v: f32) -> [f32; 2] {
        let [a, b, c, d, e, f, g, h] = self.0;
        let w = g * u + h * v + 1.0;
        [(a * u + b * v + c) / w, (d * u + e * v + f) / w]
    }

    /// The other way round.
    pub fn back(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        let [a, b, c, d, e, f, g, h] = self.0;
        // (a - g x) u + (b - h x) v = x - c, and the same for y.
        let (m, n, r) = (a - g * x, b - h * x, x - c);
        let (p, q, s) = (d - g * y, e - h * y, y - f);
        let det = m * q - n * p;
        [(r * q - n * s) / det, (m * s - r * p) / det]
    }
}

/// Width and height in points of what lies between the corners.
pub fn flat_size(c: &Corners) -> (f32, f32) {
    let long = |a: usize, b: usize| (c[a][0] - c[b][0]).hypot(c[a][1] - c[b][1]);
    (long(0, 1).max(long(3, 2)), long(0, 3).max(long(1, 2)))
}

/// What lies between the four corners as a page of its own, a PDF of one page.
pub fn flatten(file: &PdfFile, page: usize, corners: &Corners) -> Result<Vec<u8>, Error> {
    let odd = || Error::Export("corners".into());
    let (flat, (w, h)) = (Flat::new(corners).ok_or_else(odd)?, flat_size(corners));
    let (pw, ph) = file.page_size(page).ok_or_else(odd)?;
    let scale = FLAT.min(LONGEST as f32 * 1.25 / pw.max(ph));
    let from = file.render_page(page, (pw * scale).round() as u32).ok_or_else(odd)?;
    let scale = from.width as f32 / pw;
    let (nw, nh) = ((w * scale).round().max(8.0) as u32, (h * scale).round().max(8.0) as u32);
    let dot = |x: i32, y: i32, k: usize| match (0..from.width as i32).contains(&x) && (0..from.height as i32).contains(&y) {
        true => from.rgba[(y as usize * from.width as usize + x as usize) * 4 + k] as f32,
        false => 255.0,
    };
    let mut out = RgbImage::from_fn(nw, nh, |x, y| {
        let [px, py] = flat.at((x as f32 + 0.5) / nw as f32, (y as f32 + 0.5) / nh as f32).map(|v| v * scale - 0.5);
        let (x0, y0) = (px.floor(), py.floor());
        let (fx, fy, x0, y0) = (px - x0, py - y0, x0 as i32, y0 as i32);
        image::Rgb(std::array::from_fn(|k| {
            let row = |y: i32| dot(x0, y, k) * (1.0 - fx) + dot(x0 + 1, y, k) * fx;
            (row(y0) * (1.0 - fy) + row(y0 + 1) * fy).round() as u8
        }))
    });
    whiten(&mut out);
    picture_page(&out, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grey(w: u32, h: u32) -> RgbImage {
        // A sheet that is darker to the right, with a black square a quarter in from the left and top.
        RgbImage::from_fn(w, h, |x, y| {
            let paper = 200 - (x * 60 / w) as u8;
            let ink = (w / 4..w / 4 + 20).contains(&x) && (h / 4..h / 4 + 20).contains(&y);
            image::Rgb([if ink { 20 } else { paper }; 3])
        })
    }
    fn jpeg(p: &RgbImage) -> Vec<u8> {
        let mut out = Vec::new();
        JpegEncoder::new(&mut out).encode_image(p).unwrap();
        out
    }
    fn dark(f: &PdfFile, page: usize, x: f32, y: f32) -> bool {
        let b = f.render_page(page, 300).unwrap();
        let (x, y) = ((x * b.width as f32) as usize, (y * b.height as f32) as usize);
        let v = b.rgba[(y * b.width as usize + x) * 4];
        assert!(!(120..=235).contains(&v), "neither ink nor white paper: {v}");
        v < 120
    }

    #[test]
    fn a_photo_becomes_a_page_that_can_be_turned() {
        let photo = jpeg(&grey(400, 600));
        assert!(is_photo(&photo) && !is_photo(b"%PDF-1.7") && from_photo(&photo[..200]).is_err());
        let f = PdfFile::from_bytes(from_photo(&photo).unwrap()).unwrap();
        assert_eq!(f.page_size(0), Some((595.0, 892.5)));
        assert!(dark(&f, 0, 0.27, 0.265) && !dark(&f, 0, 0.73, 0.265) && !dark(&f, 0, 0.95, 0.95));

        let mut pages = leaves(&f);
        for quarters in 1..4 {
            pages.push(Leaf { quarters, ..pages[0].clone() });
        }
        let turned = PdfFile::from_bytes(bind(&pages).unwrap()).unwrap();
        assert_eq!((turned.page_count(), turned.page_size(1)), (4, Some((892.5, 595.0))));
        assert!(dark(&turned, 0, 0.27, 0.265));
        assert!(dark(&turned, 1, 1.0 - 0.265, 0.27));
        assert!(dark(&turned, 2, 0.73, 1.0 - 0.265));
        assert!(dark(&turned, 3, 0.265, 0.73));
    }

    #[test]
    fn four_corners_become_a_flat_page() {
        let c: Corners = [[100.0, 80.0], [420.0, 120.0], [500.0, 700.0], [60.0, 640.0]];
        let flat = Flat::new(&c).unwrap();
        for (i, (u, v)) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].into_iter().enumerate() {
            let at = flat.at(u, v);
            assert!((at[0] - c[i][0]).abs() < 0.01 && (at[1] - c[i][1]).abs() < 0.01, "{at:?}");
            let back = flat.back(at);
            assert!((back[0] - u).abs() < 0.001 && (back[1] - v).abs() < 0.001, "{back:?}");
        }
        // Crossed, and folded in.
        assert!(Flat::new(&[c[0], c[2], c[1], c[3]]).is_none());
        assert!(Flat::new(&[c[0], c[1], [120.0, 130.0], c[3]]).is_none());

        let f = PdfFile::from_bytes(from_photo(&jpeg(&grey(400, 600))).unwrap()).unwrap();
        // Half the sheet around the square.
        let area: Corners = [[0.0, 0.0], [297.5, 0.0], [297.5, 446.0], [0.0, 446.0]];
        let out = PdfFile::from_bytes(flatten(&f, 0, &area).unwrap()).unwrap();
        assert_eq!(out.page_size(0), Some((297.5, 446.0)));
        assert!(dark(&out, 0, 0.54, 0.53) && !dark(&out, 0, 0.27, 0.27));
    }
}
