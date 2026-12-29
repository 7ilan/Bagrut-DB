//! What Windows knows about the printers, and the settings a job is sent with.
//!
//! Every function here may take seconds when a printer is on the network: never call one on the UI thread.

use crate::print::{PrintError, Step, wide};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::Printing::*;
use windows_sys::Win32::Storage::Xps::*;

/// Why a printer may not print now. It can be chosen anyway: Windows keeps the job until the printer is back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    Offline,
    Paused,
    NoPaper,
    Jam,
    DoorOpen,
    NoToner,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Printer {
    pub name: String,
    pub is_default: bool,
    pub trouble: Option<Trouble>,
    /// It has no paper but makes a PDF file, and would ask for its name in a window of its own. Give the file to
    /// [`PrintJob::run`](crate::print::PrintJob::run) instead.
    pub makes_pdf: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sides {
    #[default]
    One,
    /// Turned like a book.
    LongEdge,
    /// Turned like a notepad.
    ShortEdge,
}

/// What a printer can do.
#[derive(Debug, Clone, PartialEq)]
pub struct Abilities {
    pub two_sided: bool,
    pub color: bool,
    /// As many copies as the printer makes in order (1 2 3, 1 2 3) by itself. More are sent as more pages.
    pub copies: u32,
    /// The settings to start from: those of the user for this printer, with A4 paper if it has that.
    pub settings: Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    pub sides: Sides,
    pub gray: bool,
    /// Made by the printer.
    pub copies: u32,
}

/// The driver's own structure, a `DEVMODEW` and what the driver keeps behind it.
#[derive(Clone, PartialEq)]
pub struct Settings {
    /// u64 for the alignment.
    data: Vec<u64>,
    /// Of the paper as it is printed on, in points. `None` if the printer does not say.
    pub paper: Option<(f32, f32)>,
}

impl std::fmt::Debug for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Settings({:?}, {:?})", self.choice(), self.paper)
    }
}

impl Settings {
    pub(crate) fn mode(&self) -> *const DEVMODEW {
        self.data.as_ptr().cast()
    }

    fn get(&self) -> &DEVMODEW {
        // SAFETY: `data` is never shorter than a DEVMODEW, is aligned, and any bits are valid in it.
        unsafe { &*self.mode() }
    }

    fn get_mut(&mut self) -> &mut DEVMODEW {
        // SAFETY: as above.
        unsafe { &mut *self.data.as_mut_ptr().cast() }
    }

    /// What these settings say.
    pub fn choice(&self) -> Choice {
        let m = self.get();
        // SAFETY: the union holds plain numbers.
        let copies = unsafe { m.Anonymous1.Anonymous1.dmCopies };
        let has = |field| m.dmFields & field != 0;
        Choice {
            sides: match m.dmDuplex {
                DMDUP_VERTICAL if has(DM_DUPLEX) => Sides::LongEdge,
                DMDUP_HORIZONTAL if has(DM_DUPLEX) => Sides::ShortEdge,
                _ => Sides::One,
            },
            gray: has(DM_COLOR) && m.dmColor == DMCOLOR_MONOCHROME,
            copies: if has(DM_COPIES) {
                copies.max(1) as u32
            } else {
                1
            },
        }
    }

    fn set(&mut self, c: Choice, a: &Abilities) {
        let m = self.get_mut();
        m.Anonymous1.Anonymous1.dmCopies = c.copies.clamp(1, i16::MAX as u32) as i16;
        m.Anonymous1.Anonymous1.dmOrientation = DMORIENT_PORTRAIT as i16;
        m.dmFields |= DM_COPIES | DM_ORIENTATION;
        if c.copies > 1 {
            m.dmCollate = DMCOLLATE_TRUE;
            m.dmFields |= DM_COLLATE;
        }
        if a.two_sided {
            m.dmDuplex = match c.sides {
                Sides::One => DMDUP_SIMPLEX,
                Sides::LongEdge => DMDUP_VERTICAL,
                Sides::ShortEdge => DMDUP_HORIZONTAL,
            };
            m.dmFields |= DM_DUPLEX;
        }
        // `print` also draws in gray, for drivers that ignore this.
        if a.color {
            m.dmColor = if c.gray {
                DMCOLOR_MONOCHROME
            } else {
                DMCOLOR_COLOR
            };
            m.dmFields |= DM_COLOR;
        }
    }
}

/// SAFETY: `p` is null or a string that ends in 0.
unsafe fn text(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe {
        let len = (0..).take_while(|&i| *p.add(i) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
    }
}

fn trouble(status: u32, attributes: u32) -> Option<Trouble> {
    const OFFLINE: u32 =
        PRINTER_STATUS_OFFLINE | PRINTER_STATUS_NOT_AVAILABLE | PRINTER_STATUS_SERVER_OFFLINE;
    const OTHER: u32 = PRINTER_STATUS_ERROR
        | PRINTER_STATUS_PAPER_PROBLEM
        | PRINTER_STATUS_USER_INTERVENTION
        | PRINTER_STATUS_OUTPUT_BIN_FULL;
    let all = [
        (PRINTER_STATUS_PAUSED, Trouble::Paused),
        (PRINTER_STATUS_PAPER_JAM, Trouble::Jam),
        (PRINTER_STATUS_PAPER_OUT, Trouble::NoPaper),
        (PRINTER_STATUS_DOOR_OPEN, Trouble::DoorOpen),
        (PRINTER_STATUS_NO_TONER, Trouble::NoToner),
        (OTHER, Trouble::Other),
    ];
    if status & OFFLINE != 0 || attributes & PRINTER_ATTRIBUTE_WORK_OFFLINE != 0 {
        return Some(Trouble::Offline);
    }
    all.into_iter().find(|a| status & a.0 != 0).map(|a| a.1)
}

fn default_printer() -> Option<String> {
    let mut len = 0;
    // SAFETY: the first call only asks for the length, the second gets a buffer of that length.
    unsafe {
        GetDefaultPrinterW(null_mut(), &mut len);
        let mut name = vec![0u16; len as usize + 1];
        (GetDefaultPrinterW(name.as_mut_ptr(), &mut len) != 0).then(|| text(name.as_ptr()))
    }
}

/// All printers of this user, the default one first and the others by name.
pub fn printers() -> Result<Vec<Printer>, PrintError> {
    const FLAGS: u32 = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
    let default = default_printer();
    let mut buffer: Vec<u64> = Vec::new();
    let (mut needed, mut count) = (0, 0);
    // A printer may be added between asking for the size and for the list.
    for _ in 0..5 {
        let bytes = (buffer.len() * 8) as u32;
        // SAFETY: the buffer has the size that is given; Windows writes nothing if it is too small.
        let ok = unsafe {
            EnumPrintersW(
                FLAGS,
                null(),
                2,
                buffer.as_mut_ptr().cast(),
                bytes,
                &mut needed,
                &mut count,
            )
        };
        if ok != 0 {
            break;
        }
        let error = std::io::Error::last_os_error();
        if needed <= bytes {
            return Err(PrintError {
                at: Step::List,
                reason: error,
            });
        }
        buffer = vec![0; (needed as usize).div_ceil(8)];
        count = 0;
    }
    let mut out: Vec<Printer> = (0..count as usize)
        .map(|i| {
            // SAFETY: Windows put `count` structures at the start of the buffer, and their strings behind them.
            let (info, name, driver) = unsafe {
                let info = &*buffer.as_ptr().cast::<PRINTER_INFO_2W>().add(i);
                (info, text(info.pPrinterName), text(info.pDriverName))
            };
            Printer {
                is_default: default.as_ref() == Some(&name),
                trouble: trouble(info.Status, info.Attributes),
                makes_pdf: driver.eq_ignore_ascii_case("Microsoft Print To PDF"),
                name,
            }
        })
        .collect();
    out.sort_by_key(|p| (!p.is_default, p.name.to_lowercase()));
    Ok(out)
}

struct Handle(PRINTER_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: opened by `open`.
        unsafe { ClosePrinter(self.0) };
    }
}

fn open(name: &[u16]) -> Result<Handle, PrintError> {
    // SAFETY: `name` ends in 0.
    unsafe {
        let mut handle = std::mem::zeroed();
        match OpenPrinterW(name.as_ptr(), &mut handle, null()) {
            0 => Err(PrintError::last(Step::Open)),
            _ => Ok(Handle(handle)),
        }
    }
}

/// `DocumentPropertiesW` with `from` as the settings to start with. `None` = the user cancelled.
fn ask_driver(
    owner: isize,
    name: &[u16],
    from: Option<&Settings>,
    prompt: bool,
) -> Result<Option<Settings>, PrintError> {
    let printer = open(name)?;
    // SAFETY: `name` ends in 0, and the output has the size that the driver asked for.
    unsafe {
        let call = |out: *mut DEVMODEW, flags| {
            let input = from.map_or(null(), Settings::mode);
            DocumentPropertiesW(owner as HWND, printer.0, name.as_ptr(), out, input, flags)
        };
        let size = call(null_mut(), 0);
        if size <= 0 {
            return Err(PrintError::last(Step::Settings));
        }
        let size = (size as usize).max(size_of::<DEVMODEW>());
        let mut data = vec![0u64; size.div_ceil(8)];
        let mut flags = DM_OUT_BUFFER;
        flags |= if from.is_some() { DM_IN_BUFFER } else { 0 };
        flags |= if prompt { DM_IN_PROMPT } else { 0 };
        const CANCELLED: i32 = 2;
        match call(data.as_mut_ptr().cast(), flags) {
            CANCELLED if prompt => return Ok(None),
            r if r < 0 => return Err(PrintError::last(Step::Settings)),
            _ => {}
        }
        let paper = paper(name, data.as_ptr().cast());
        Ok(Some(Settings { data, paper }))
    }
}

/// SAFETY: `mode` is a valid structure for this printer.
unsafe fn paper(name: &[u16], mode: *const DEVMODEW) -> Option<(f32, f32)> {
    unsafe {
        // An information context cannot print.
        let ic = CreateICW(null(), name.as_ptr(), null(), mode);
        if ic.is_null() {
            return None;
        }
        let cap = |index| GetDeviceCaps(ic, index as i32) as f32;
        let (x, y) = (cap(LOGPIXELSX), cap(LOGPIXELSY));
        let size = (
            cap(PHYSICALWIDTH) / x * 72.0,
            cap(PHYSICALHEIGHT) / y * 72.0,
        );
        DeleteDC(ic);
        (size.0 > 0.0 && size.1 > 0.0 && size.0.is_finite() && size.1.is_finite()).then_some(size)
    }
}

/// What the printer can do, and its settings.
pub fn abilities(printer: &str) -> Result<Abilities, PrintError> {
    let name = wide(printer);
    let start = ask_driver(0, &name, None, false)?.ok_or(PrintError::last(Step::Settings))?;
    // SAFETY: `name` ends in 0; without a buffer the driver only answers with a number.
    let ask = |what| unsafe {
        DeviceCapabilitiesW(name.as_ptr(), null(), what, null_mut(), start.mode())
    };
    let papers = {
        let mut list = vec![0u16; ask(DC_PAPERS).max(0) as usize];
        if !list.is_empty() {
            // SAFETY: the driver just said how many there are.
            unsafe {
                DeviceCapabilitiesW(
                    name.as_ptr(),
                    null(),
                    DC_PAPERS,
                    list.as_mut_ptr(),
                    start.mode(),
                )
            };
        }
        list
    };
    let mut out = Abilities {
        two_sided: ask(DC_DUPLEX) == 1,
        color: ask(DC_COLORDEVICE) == 1,
        copies: if ask(DC_COLLATE) == 1 {
            ask(DC_COPIES).max(1) as u32
        } else {
            1
        },
        settings: start.clone(),
    };
    if papers.contains(&(DMPAPER_A4 as u16)) {
        let mut a4 = start;
        let m = a4.get_mut();
        m.Anonymous1.Anonymous1.dmPaperSize = DMPAPER_A4 as i16;
        // A size in millimetres would win over the name.
        m.dmFields = (m.dmFields | DM_PAPERSIZE) & !(DM_PAPERLENGTH | DM_PAPERWIDTH);
        let choice = Choice {
            copies: 1,
            ..a4.choice()
        };
        a4.set(choice, &out);
        if let Some(settings) = ask_driver(0, &name, Some(&a4), false)? {
            out.settings = settings;
        }
    }
    Ok(out)
}

/// The settings for a job, checked by the driver.
pub(crate) fn settle(name: &[u16], a: &Abilities, choice: Choice) -> Result<Settings, PrintError> {
    let mut wanted = a.settings.clone();
    wanted.set(choice, a);
    Ok(ask_driver(0, name, Some(&wanted), false)?.unwrap_or(wanted))
}

/// The window of the driver with all its settings. Blocks until it is closed; `None` = cancelled.
///
/// `owner` is the window's `HWND` as a number, or 0.
pub fn more_settings(
    owner: isize,
    printer: &str,
    a: &Abilities,
    choice: Choice,
) -> Result<Option<Settings>, PrintError> {
    let mut from = a.settings.clone();
    from.set(choice, a);
    ask_driver(owner, &wide(printer), Some(&from), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn why_it_does_not_print() {
        assert_eq!(trouble(0, 0), None);
        assert_eq!(
            trouble(PRINTER_STATUS_PRINTING | PRINTER_STATUS_TONER_LOW, 0),
            None
        );
        assert_eq!(
            trouble(0, PRINTER_ATTRIBUTE_WORK_OFFLINE),
            Some(Trouble::Offline)
        );
        let both = PRINTER_STATUS_PAPER_OUT | PRINTER_STATUS_ERROR;
        assert_eq!(trouble(both, 0), Some(Trouble::NoPaper));
    }

    /// Asks the printers of this computer; nothing is sent to them.
    #[test]
    fn the_driver_takes_the_choices() {
        let all = printers().unwrap();
        assert!(all.iter().filter(|p| p.is_default).count() <= 1);
        for p in all {
            let a = match abilities(&p.name) {
                Ok(a) => a,
                Err(e) => {
                    eprintln!("{}: {e}", p.name);
                    continue;
                }
            };
            eprintln!("{p:?}\n  {a:?}");
            for sides in [Sides::One, Sides::LongEdge, Sides::ShortEdge] {
                for gray in [false, true] {
                    let wanted = Choice {
                        sides,
                        gray,
                        copies: a.copies.min(3),
                    };
                    let got = settle(&wide(&p.name), &a, wanted).unwrap().choice();
                    assert_eq!(got.copies, wanted.copies, "{}", p.name);
                    if a.two_sided {
                        assert_eq!(got.sides, sides, "{}", p.name);
                    }
                    // Some drivers ignore it, Microsoft Print to PDF for one; the pages are drawn gray anyway.
                    if a.color && got.gray != gray {
                        eprintln!("  gray: asked for {gray}, got {}", got.gray);
                    }
                }
            }
        }
        assert_eq!(abilities("no such printer").unwrap_err().at, Step::Open);
    }
}
