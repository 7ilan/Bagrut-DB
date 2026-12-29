//! Printing through Windows: pages drawn at the printer's own resolution.
//!
//! No other software is needed. Pages are drawn in bands, so 600 dpi does not need a 140 MB bitmap.

pub use crate::printers::*;

use crate::Bitmap;
use crate::pdf::PdfFile;
use std::path::Path;
use std::ptr::null;
use windows_sys::Win32::Foundation::{ERROR_CANCELLED, ERROR_PRINT_CANCELLED};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Storage::Xps::*;

/// Finer than this is not visible in print and only makes the job bigger.
const MAX_DPI: f32 = 600.0;
const BAND: u32 = 512;

/// Where it went wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Asking for the list of printers.
    List,
    Open,
    Settings,
    Start,
    /// This page of the job, counted from 0. Those before it may come out.
    Page(usize),
    Finish,
}

#[derive(Debug)]
pub struct PrintError {
    pub at: Step,
    /// In the language of Windows.
    pub reason: std::io::Error,
}

impl PrintError {
    pub(crate) fn last(at: Step) -> PrintError {
        let reason = std::io::Error::last_os_error();
        PrintError { at, reason }
    }
}

impl std::fmt::Display for PrintError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "printing failed ({:?}): {}", self.at, self.reason)
    }
}

impl std::error::Error for PrintError {}

/// The pages of a job in the order they are sent, `None` = an empty one.
///
/// On two-sided paper the answers (pages from `answers_from` on) begin on a new sheet, so that they can be kept back,
/// and so does every copy. The printer sees to the copies it makes itself.
pub fn order(
    pages: &[usize],
    answers_from: Option<usize>,
    sides: Sides,
    copies: usize,
) -> Vec<Option<usize>> {
    let from = answers_from.unwrap_or(usize::MAX);
    let (test, answers): (Vec<usize>, Vec<usize>) = pages.iter().partition(|&&p| p < from);
    let two_sided = sides != Sides::One;
    let mut one: Vec<Option<usize>> = test.into_iter().map(Some).collect();
    if two_sided && one.len() % 2 == 1 && !answers.is_empty() {
        one.push(None);
    }
    one.extend(answers.into_iter().map(Some));
    let mut out = Vec::with_capacity((one.len() + 1) * copies);
    for _ in 0..copies {
        if two_sided && out.len() % 2 == 1 {
            out.push(None);
        }
        out.extend(&one);
    }
    out
}

/// How much of its size a page keeps: all of it, unless the paper is smaller. Any unit.
pub fn fit(page: (f32, f32), paper: (f32, f32)) -> f32 {
    let fit = (paper.0 / page.0).min(paper.1 / page.1);
    if fit > 0.98 { 1.0 } else { fit }
}

/// An opened printer, and what to print on it.
pub struct PrintJob {
    dc: HDC,
    pages: Vec<Option<usize>>,
    gray: bool,
}

// A device context may be used from any thread, one at a time; the job owns it alone.
unsafe impl Send for PrintJob {}

impl Drop for PrintJob {
    fn drop(&mut self) {
        unsafe { DeleteDC(self.dc) };
    }
}

pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().filter(|&c| c != 0).chain([0]).collect()
}

impl PrintJob {
    /// `choice.copies` = all copies that are wanted. Nothing is printed until [`PrintJob::run`].
    pub fn new(
        printer: &str,
        abilities: &Abilities,
        choice: Choice,
        pages: &[usize],
        answers_from: Option<usize>,
    ) -> Result<PrintJob, PrintError> {
        let name = wide(printer);
        // All by the printer or all by us: a mixture would come out in a wrong order.
        let by_printer = choice.copies <= abilities.copies;
        let (theirs, ours) = if by_printer {
            (choice.copies, 1)
        } else {
            (1, choice.copies)
        };
        let settings = settle(
            &name,
            abilities,
            Choice {
                copies: theirs,
                ..choice
            },
        )?;
        // SAFETY: the name ends in 0 and the settings are those of this printer.
        let dc = unsafe { CreateDCW(null(), name.as_ptr(), null(), settings.mode()) };
        if dc.is_null() {
            return Err(PrintError::last(Step::Open));
        }
        let sides = if abilities.two_sided {
            choice.sides
        } else {
            Sides::One
        };
        Ok(PrintJob {
            dc,
            pages: order(pages, answers_from, sides, ours as usize),
            gray: choice.gray,
        })
    }

    /// How many pages are sent.
    pub fn len(&self) -> usize {
        self.pages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }

    /// Draws and sends the pages; call it on a background thread. `progress` gets the number of finished pages, often
    /// more than once, and returns false to cancel. `output` is for printers that write a file, such as Microsoft Print
    /// to PDF.
    ///
    /// Returns false if it was cancelled, here or in a window that the printer itself opened.
    pub fn run(
        self,
        pdf: &[u8],
        title: &str,
        output: Option<&Path>,
        progress: &mut dyn FnMut(usize) -> bool,
    ) -> Result<bool, PrintError> {
        let file = PdfFile::from_bytes(pdf.to_vec()).map_err(|e| PrintError {
            at: Step::Start,
            reason: std::io::Error::other(e),
        })?;
        let title = wide(title);
        let output = output.map(|p| wide(&p.to_string_lossy()));
        let info = DOCINFOW {
            cbSize: size_of::<DOCINFOW>() as i32,
            lpszDocName: title.as_ptr(),
            lpszOutput: output.as_ref().map_or(null(), |o| o.as_ptr()),
            lpszDatatype: null(),
            fwType: 0,
        };
        unsafe {
            if StartDocW(self.dc, &info) <= 0 {
                let e = PrintError::last(Step::Start);
                let code = e.reason.raw_os_error().unwrap_or(0) as u32;
                let cancelled = matches!(code, ERROR_CANCELLED | ERROR_PRINT_CANCELLED);
                return if cancelled { Ok(false) } else { Err(e) };
            }
            for (done, &page) in self.pages.iter().enumerate() {
                let mut go_on = || progress(done);
                let drawn = if !go_on() {
                    Some(false)
                } else if StartPage(self.dc) <= 0 {
                    None
                } else {
                    match page {
                        Some(page) => self.draw(&file, page, &mut go_on),
                        None => Some(true),
                    }
                };
                match drawn {
                    Some(true) if EndPage(self.dc) > 0 => {}
                    Some(false) => {
                        AbortDoc(self.dc);
                        return Ok(false);
                    }
                    _ => {
                        let e = PrintError::last(Step::Page(done));
                        AbortDoc(self.dc);
                        return Err(e);
                    }
                }
            }
            if EndDoc(self.dc) <= 0 {
                return Err(PrintError::last(Step::Finish));
            }
        }
        progress(self.pages.len());
        Ok(true)
    }

    /// `None` = it failed, false = `go_on` said to stop.
    fn draw(&self, file: &PdfFile, page: usize, go_on: &mut dyn FnMut() -> bool) -> Option<bool> {
        let Some((w, h)) = file.page_size(page) else {
            return Some(true);
        };
        let cap = |index| unsafe { GetDeviceCaps(self.dc, index as i32) } as f32;
        let dpi = (cap(LOGPIXELSX), cap(LOGPIXELSY));
        let paper = (cap(PHYSICALWIDTH), cap(PHYSICALHEIGHT));
        let offset = (cap(PHYSICALOFFSETX), cap(PHYSICALOFFSETY));
        if dpi.0 <= 0.0 || dpi.1 <= 0.0 {
            return None;
        }
        // True size, centred; made smaller only when the paper is smaller than the page.
        let inch = (w / 72.0, h / 72.0);
        let have = if paper.0 > 0.0 {
            (paper.0 / dpi.0, paper.1 / dpi.1)
        } else {
            inch
        };
        let fit = fit(inch, have);
        let left = (have.0 - inch.0 * fit) / 2.0 * dpi.0 - offset.0;
        let top = (have.1 - inch.1 * fit) / 2.0 * dpi.1 - offset.1;

        let scale = dpi.0.max(dpi.1).min(MAX_DPI) / 72.0 * fit;
        let (pw, ph) = ((w * scale).round() as u32, (h * scale).round() as u32);
        // Device pixels per bitmap pixel.
        let k = (
            inch.0 * fit * dpi.0 / pw as f32,
            inch.1 * fit * dpi.1 / ph as f32,
        );
        let mut y = 0;
        while y < ph {
            if y > 0 && !go_on() {
                return Some(false);
            }
            let mut rows = BAND.min(ph - y);
            let mut band = file.render_area(page, (0.0, y as f32 / scale), scale, pw, rows);
            if y + rows < ph {
                rows = cut(&band);
                band.rgba.truncate((rows * band.width * 4) as usize);
                band.height = rows;
            }
            // Both edges are rounded, so neighbouring bands meet exactly.
            let edge = |row: u32| (top + row as f32 * k.1).round() as i32;
            let x = (left.round() as i32, (left + pw as f32 * k.0).round() as i32);
            if !blit(self.dc, &band, self.gray, x, (edge(y), edge(y + rows))) {
                return None;
            }
            y += rows;
        }
        Some(true)
    }
}

/// How many rows of the band to use, so that it ends between two lines: a "printer" that makes a PDF keeps the bands as
/// separate pictures, and small on a screen their edges would show in the middle of a line.
fn cut(band: &Bitmap) -> u32 {
    const GAP: usize = 16;
    let row = band.width as usize * 4;
    let mut white = 0;
    for (i, r) in band.rgba.chunks_exact(row).enumerate().rev() {
        white = if r.iter().all(|&b| b == 255) {
            white + 1
        } else {
            0
        };
        if white == GAP {
            // Not for the price of many more bands.
            let rows = (i + GAP / 2) as u32;
            return if rows >= band.height / 3 {
                rows
            } else {
                band.height
            };
        }
    }
    band.height
}

/// How bright a colour looks, 0 to 255.
pub fn luma([r, g, b, _]: [u8; 4]) -> u8 {
    ((r as u32 * 299 + g as u32 * 587 + b as u32 * 114 + 500) / 1000) as u8
}

#[repr(C)]
struct GrayInfo {
    header: BITMAPINFOHEADER,
    palette: [RGBQUAD; 256],
}

/// Sends a band, as 8 bit gray when it has no colour or shall have none (a quarter of the data). White bands are skipped.
fn blit(dc: HDC, band: &Bitmap, gray: bool, x: (i32, i32), y: (i32, i32)) -> bool {
    if band.rgba.iter().all(|&b| b == 255) {
        return true;
    }
    let colourless = |p: &[u8; 4]| p[0] == p[1] && p[1] == p[2];
    let gray = gray || band.rgba.as_chunks::<4>().0.iter().all(colourless);
    let bytes = if gray { 1 } else { 3 };
    let width = band.width as usize;
    let stride = (width * bytes).next_multiple_of(4);
    let mut bits = vec![0u8; stride * band.height as usize];
    for (src, dst) in band
        .rgba
        .chunks_exact(width * 4)
        .zip(bits.chunks_exact_mut(stride))
    {
        if gray {
            src.as_chunks::<4>()
                .0
                .iter()
                .zip(dst)
                .for_each(|(p, d)| *d = luma(*p));
        } else {
            let pairs = src
                .as_chunks::<4>()
                .0
                .iter()
                .zip(dst.as_chunks_mut::<3>().0);
            pairs.for_each(|(p, d)| *d = [p[2], p[1], p[0]]);
        }
    }
    let info = GrayInfo {
        header: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: band.width as i32,
            // Negative: rows from the top.
            biHeight: -(band.height as i32),
            biPlanes: 1,
            biBitCount: 8 * bytes as u16,
            biCompression: BI_RGB,
            ..Default::default()
        },
        palette: std::array::from_fn(|i| {
            let v = i as u8;
            RGBQUAD {
                rgbBlue: v,
                rgbGreen: v,
                rgbRed: v,
                rgbReserved: 0,
            }
        }),
    };
    unsafe {
        SetStretchBltMode(dc, HALFTONE);
        let (w, h) = (band.width as i32, band.height as i32);
        let done = StretchDIBits(
            dc,
            x.0,
            y.0,
            x.1 - x.0,
            y.1 - y.0,
            0,
            0,
            w,
            h,
            bits.as_ptr().cast(),
            (&raw const info).cast(),
            DIB_RGB_COLORS,
            SRCCOPY,
        );
        // Drivers report 0 for a band entirely outside the printable area, which is not a failure.
        done != -1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_and_copies_begin_on_a_new_sheet() {
        let p = Some;
        let one = |n, sides, copies| order(&[0, 1, 2, 3], n, sides, copies);
        assert_eq!(one(Some(3), Sides::One, 1), [p(0), p(1), p(2), p(3)]);
        assert_eq!(
            one(Some(3), Sides::LongEdge, 1),
            [p(0), p(1), p(2), None, p(3)]
        );
        assert_eq!(one(Some(2), Sides::LongEdge, 1), [p(0), p(1), p(2), p(3)]);
        assert_eq!(one(None, Sides::ShortEdge, 2).len(), 8);
        assert_eq!(order(&[4], Some(2), Sides::LongEdge, 1), [p(4)]);
        let three = [p(0), None, p(0), None, p(0)];
        assert_eq!(order(&[0], None, Sides::LongEdge, 3), three);
        assert_eq!(order(&[0], None, Sides::One, 2), [p(0), p(0)]);
    }

    #[test]
    fn smaller_only_for_smaller_paper() {
        let a4 = (595.0, 842.0);
        assert_eq!(
            (
                fit(a4, a4),
                fit(a4, (842.0, 1191.0)),
                fit(a4, (590.0, 840.0))
            ),
            (1.0, 1.0, 1.0)
        );
        assert!((fit(a4, (420.0, 595.0)) - 0.7059).abs() < 1e-3);
    }

    #[test]
    fn gray() {
        assert_eq!(
            [luma([255; 4]), luma([0; 4]), luma([77, 77, 77, 9])],
            [255, 0, 77]
        );
        assert!(luma([0, 0, 255, 0]) < luma([0, 255, 0, 0]));
    }

    #[test]
    fn bands_end_between_lines() {
        // Rows of one pixel; `ink` says which are not white.
        let band = |ink: &dyn Fn(u32) -> bool| {
            let rgba = (0..90).flat_map(|y| [if ink(y) { 0 } else { 255 }, 255, 255, 255]);
            cut(&Bitmap {
                width: 1,
                height: 90,
                rgba: rgba.collect(),
            })
        };
        assert_eq!(band(&|y| (80..90).contains(&y)), 72);
        assert_eq!(band(&|y| y < 40), 82);
        assert_eq!(band(&|_| true), 90);
        assert_eq!(band(&|y| y >= 20), 90);
        assert_eq!(band(&|y| y % 10 == 0), 90);
    }
}
