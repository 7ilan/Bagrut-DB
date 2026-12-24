//! Printing through Windows: the system dialog, then pages drawn at the printer's own resolution.
//!
//! No other software is needed. Pages are drawn in bands, so 600 dpi does not need a 140 MB bitmap.

use crate::pdf::PdfFile;
use crate::{Bitmap, Error};
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{GlobalFree, HGLOBAL, HWND};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::Printing::{ClosePrinter, DocumentPropertiesW, OpenPrinterW};
use windows_sys::Win32::Storage::Xps::*;
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows_sys::Win32::UI::Controls::Dialogs::*;

/// Finer than this is not visible in print and only makes the job bigger.
const MAX_DPI: f32 = 600.0;
const BAND: u32 = 512;

/// A printer the user picked, and what to print on it.
pub struct PrintJob {
    dc: HDC,
    /// Pages in printing order, copies included.
    pages: Vec<usize>,
}

// A device context may be used from any thread, one at a time; the job owns it alone.
unsafe impl Send for PrintJob {}

impl Drop for PrintJob {
    fn drop(&mut self) {
        unsafe { DeleteDC(self.dc) };
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().filter(|&c| c != 0).chain([0]).collect()
}

fn fail(what: &str) -> Error {
    Error::Print(format!("{what}: {}", std::io::Error::last_os_error()))
}

/// Shows the Windows print dialog, preset to A4 and the default printer. Blocks until it is closed; `None` = cancelled.
///
/// `owner` is the window's `HWND` as a number, or 0. Nothing is printed until [`PrintJob::run`].
pub fn dialog(owner: isize, page_count: usize) -> Result<Option<PrintJob>, Error> {
    let last = page_count.clamp(1, u16::MAX as usize) as u16;
    unsafe {
        let mut d: PRINTDLGW = std::mem::zeroed();
        d.lStructSize = size_of::<PRINTDLGW>() as u32;
        // Ask for the default printer's settings first, to preset A4 in them. Without a default printer the dialog
        // still opens.
        d.Flags = PD_RETURNDEFAULT;
        if PrintDlgW(&mut d) != 0 && !d.hDevMode.is_null() {
            let mode = GlobalLock(d.hDevMode) as *mut DEVMODEW;
            if !mode.is_null() {
                set_a4(&mut *mode);
                GlobalUnlock(d.hDevMode);
            }
        }
        d.hwndOwner = owner as HWND;
        d.Flags = PD_RETURNDC | PD_NOSELECTION | PD_USEDEVMODECOPIESANDCOLLATE | PD_HIDEPRINTTOFILE;
        (d.nMinPage, d.nMaxPage, d.nFromPage, d.nToPage) = (1, last, 1, last);
        d.nCopies = 1;
        let ok = PrintDlgW(&mut d);
        let free = |h: HGLOBAL| {
            if !h.is_null() {
                GlobalFree(h);
            }
        };
        free(d.hDevMode);
        free(d.hDevNames);
        if ok == 0 {
            return match CommDlgExtendedError() {
                0 => Ok(None),
                code => Err(Error::Print(format!("print dialog error {code:#x}"))),
            };
        }
        if d.hDC.is_null() {
            return Err(Error::Print("the printer could not be opened".into()));
        }
        let (from, to) = match d.Flags & PD_PAGENUMS {
            0 => (1, last),
            _ => (
                d.nFromPage.min(d.nToPage).max(1),
                d.nToPage.max(d.nFromPage).min(last),
            ),
        };
        let range: Vec<usize> = (from as usize - 1..to as usize).collect();
        // More than 1 only when the driver cannot make copies itself.
        let copies = d.nCopies.max(1) as usize;
        Ok(Some(PrintJob {
            dc: d.hDC,
            pages: range.repeat(copies),
        }))
    }
}

fn set_a4(mode: &mut DEVMODEW) {
    mode.Anonymous1.Anonymous1.dmPaperSize = DMPAPER_A4 as i16;
    mode.dmFields |= DM_PAPERSIZE;
}

/// A job for a printer known by name, without a dialog. It starts printing at once when run.
pub fn printer(name: &str, page_count: usize) -> Result<PrintJob, Error> {
    let name = wide(name);
    unsafe {
        let mut handle = std::mem::zeroed();
        if OpenPrinterW(name.as_ptr(), &mut handle, null()) == 0 {
            return Err(fail("the printer was not found"));
        }
        let size = DocumentPropertiesW(null_mut(), handle, name.as_ptr(), null_mut(), null(), 0);
        // u64 keeps the buffer aligned for DEVMODEW.
        let mut buffer = vec![
            0u64;
            (size.max(0) as usize)
                .max(size_of::<DEVMODEW>())
                .div_ceil(8)
        ];
        let mode = buffer.as_mut_ptr() as *mut DEVMODEW;
        let mut ok = size > 0
            && DocumentPropertiesW(
                null_mut(),
                handle,
                name.as_ptr(),
                mode,
                null(),
                DM_OUT_BUFFER,
            ) >= 0;
        if ok {
            set_a4(&mut *mode);
            ok = DocumentPropertiesW(
                null_mut(),
                handle,
                name.as_ptr(),
                mode,
                mode,
                DM_OUT_BUFFER | DM_IN_BUFFER,
            ) >= 0;
        }
        ClosePrinter(handle);
        let dc = CreateDCW(
            null(),
            name.as_ptr(),
            null(),
            if ok { mode } else { null() },
        );
        if dc.is_null() {
            return Err(fail("the printer could not be opened"));
        }
        Ok(PrintJob {
            dc,
            pages: (0..page_count).collect(),
        })
    }
}

impl PrintJob {
    /// How many sheets of paper sides will come out.
    pub fn len(&self) -> usize {
        self.pages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }

    /// Draws and sends the pages; call it on a background thread. `progress` gets the number of finished pages and
    /// returns false to cancel. `output` is for printers that write a file, such as Microsoft Print to PDF.
    ///
    /// Returns false if it was cancelled.
    pub fn run(
        self,
        pdf: &[u8],
        title: &str,
        output: Option<&Path>,
        progress: &mut dyn FnMut(usize) -> bool,
    ) -> Result<bool, Error> {
        let file = PdfFile::from_bytes(pdf.to_vec())?;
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
                return Err(fail("the print job could not start"));
            }
            for (done, &page) in self.pages.iter().enumerate() {
                if !progress(done) {
                    AbortDoc(self.dc);
                    return Ok(false);
                }
                let sent = StartPage(self.dc) > 0 && self.draw(&file, page) && EndPage(self.dc) > 0;
                if !sent {
                    let e = fail("a page could not be printed");
                    AbortDoc(self.dc);
                    return Err(e);
                }
            }
            if EndDoc(self.dc) <= 0 {
                return Err(fail("the print job could not finish"));
            }
        }
        progress(self.pages.len());
        Ok(true)
    }

    fn draw(&self, file: &PdfFile, page: usize) -> bool {
        let Some((w, h)) = file.page_size(page) else {
            return true;
        };
        let cap = |index| unsafe { GetDeviceCaps(self.dc, index as i32) } as f32;
        let dpi = (cap(LOGPIXELSX), cap(LOGPIXELSY));
        let paper = (cap(PHYSICALWIDTH), cap(PHYSICALHEIGHT));
        let offset = (cap(PHYSICALOFFSETX), cap(PHYSICALOFFSETY));
        if dpi.0 <= 0.0 || dpi.1 <= 0.0 {
            return false;
        }
        // True size, centred; made smaller only when the paper is smaller than the page.
        let inch = (w / 72.0, h / 72.0);
        let have = if paper.0 > 0.0 {
            (paper.0 / dpi.0, paper.1 / dpi.1)
        } else {
            inch
        };
        let mut fit = (have.0 / inch.0).min(have.1 / inch.1);
        if fit > 0.98 {
            fit = 1.0;
        }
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
            let rows = BAND.min(ph - y);
            let band = file.render_area(page, (0.0, y as f32 / scale), scale, pw, rows);
            // Both edges are rounded, so neighbouring bands meet exactly.
            let edge = |row: u32| (top + row as f32 * k.1).round() as i32;
            let x = (left.round() as i32, (left + pw as f32 * k.0).round() as i32);
            if !blit(self.dc, &band, x, (edge(y), edge(y + rows))) {
                return false;
            }
            y += rows;
        }
        true
    }
}

#[repr(C)]
struct GrayInfo {
    header: BITMAPINFOHEADER,
    palette: [RGBQUAD; 256],
}

/// Sends a band, as 8 bit gray when it has no colour (a quarter of the data). White bands are skipped.
fn blit(dc: HDC, band: &Bitmap, x: (i32, i32), y: (i32, i32)) -> bool {
    if band.rgba.iter().all(|&b| b == 255) {
        return true;
    }
    let gray = band
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .all(|p| p[0] == p[1] && p[1] == p[2]);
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
                .for_each(|(p, d)| *d = p[0]);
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
