//! Windows: where to save, writing the file, opening it.

use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::ptr::null;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Time::*;
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// `name.pdf`, or `name (2).pdf` if there is one already.
pub fn free_name(dir: Option<&Path>, name: &str) -> String {
    let taken = |n: &str| dir.is_some_and(|d| d.join(n).exists());
    let mut out = format!("{name}.pdf");
    for i in 2..100 {
        if !taken(&out) {
            break;
        }
        out = format!("{name} ({i}).pdf");
    }
    out
}

/// The save dialog of Windows. Blocks until it is closed, so not for the UI thread. `Ok(None)` = cancelled.
pub fn ask_where(owner: isize, dir: Option<&Path>, name: &str) -> Result<Option<PathBuf>, String> {
    ask_where_of(owner, dir, name, "שמירת המבחן כ־PDF", ("קובץ PDF", "pdf"))
}

/// `kind`: what such files are called, and their ending.
pub fn ask_where_of(
    owner: isize,
    dir: Option<&Path>,
    name: &str,
    title: &str,
    (kind, ending): (&str, &str),
) -> Result<Option<PathBuf>, String> {
    let filter = wide(&format!("{kind}\0*.{ending}\0"));
    let (title, extension) = (wide(title), wide(ending));
    // The folder goes in with the name: `lpstrInitialDir` gives way to the last folder that Windows remembers for a program
    // of this name. Slashes are not understood.
    let path = dir.map_or(name.into(), |d| d.join(name));
    let mut file = wide(&path.to_string_lossy().replace('/', "\\"));
    file.resize(2048, 0);
    // SAFETY: the structure is plain data for which zero is valid; every pointer in it outlives the call.
    unsafe {
        let mut o: OPENFILENAMEW = std::mem::zeroed();
        o.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        o.hwndOwner = owner as HWND;
        o.lpstrFilter = filter.as_ptr();
        o.lpstrFile = file.as_mut_ptr();
        o.nMaxFile = file.len() as u32;
        o.lpstrTitle = title.as_ptr();
        o.lpstrDefExt = extension.as_ptr();
        o.Flags = OFN_EXPLORER | OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR;
        if GetSaveFileNameW(&mut o) == 0 {
            return match CommDlgExtendedError() {
                0 => Ok(None),
                code => Err(format!("חלון השמירה של Windows לא נפתח ({code:#x}).")),
            };
        }
    }
    let end = file.iter().position(|&c| c == 0).unwrap_or(file.len());
    Ok(Some(PathBuf::from(String::from_utf16_lossy(&file[..end]))))
}

/// Windows' dialog for choosing a PDF or photos; none = cancelled. Blocks like [`ask_where`].
pub fn ask_which(owner: isize, title: &str) -> Result<Vec<PathBuf>, String> {
    ask_which_of(owner, title, "PDF או תמונות\0*.pdf;*.jpg;*.jpeg;*.png\0", true)
}

/// `filter` as Windows wants it: a name, a zero, patterns, a zero.
pub fn ask_which_of(owner: isize, title: &str, filter: &str, several: bool) -> Result<Vec<PathBuf>, String> {
    let filter = wide(filter);
    let title = wide(title);
    let mut file = vec![0u16; 32 * 1024];
    // SAFETY: as in `ask_where`.
    unsafe {
        let mut o: OPENFILENAMEW = std::mem::zeroed();
        o.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        o.hwndOwner = owner as HWND;
        o.lpstrFilter = filter.as_ptr();
        o.lpstrFile = file.as_mut_ptr();
        o.nMaxFile = file.len() as u32;
        o.lpstrTitle = title.as_ptr();
        o.Flags = OFN_EXPLORER
            | if several { OFN_ALLOWMULTISELECT } else { 0 }
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR;
        if GetOpenFileNameW(&mut o) == 0 {
            return match CommDlgExtendedError() {
                0 => Ok(Vec::new()),
                FNERR_BUFFERTOOSMALL => Err("נבחרו יותר מדי קבצים.".into()),
                code => Err(format!("החלון לבחירת קובץ לא נפתח ({code:#x}).")),
            };
        }
    }
    Ok(chosen(&file))
}

/// One path, or a folder and the names in it, each with a zero behind it. In the order of their names, "2" before "10": that
/// is how photos of pages follow each other, while Windows puts the one that was clicked last first.
fn chosen(buffer: &[u16]) -> Vec<PathBuf> {
    let parts: Vec<String> = buffer.split(|&c| c == 0).take_while(|p| !p.is_empty()).map(String::from_utf16_lossy).collect();
    match parts.as_slice() {
        [] => Vec::new(),
        [one] => vec![one.into()],
        [folder, names @ ..] => {
            let mut names = names.to_vec();
            names.sort_by_cached_key(|n| natural(n));
            names.iter().map(|n| Path::new(folder).join(n)).collect()
        }
    }
}

/// Runs of digits count as numbers.
fn natural(name: &str) -> Vec<(u64, String)> {
    let mut out = vec![(0u64, String::new())];
    let mut in_number = false;
    for c in name.to_lowercase().chars() {
        if let Some(d) = c.to_digit(10) {
            if !in_number {
                out.push((0, String::new()));
            }
            let n = &mut out.last_mut().expect("never empty").0;
            *n = n.saturating_mul(10).saturating_add(d as u64);
        } else {
            out.last_mut().expect("never empty").1.push(c);
        }
        in_number = c.is_ascii_digit();
    }
    out
}

/// Writes beside the target and then takes its place, so that a failure never leaves half a file or destroys the old
/// one. The error is a sentence for the user.
pub fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let folder =
        || path.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let say = |e: &std::io::Error| match e.kind() {
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => {
            format!("אין הרשאה לשמור בתיקייה \"{}\". בחרו תיקייה אחרת.", folder())
        }
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => "אין מספיק מקום פנוי בכונן.".into(),
        ErrorKind::NotFound => format!("התיקייה \"{}\" לא נמצאה. בחרו תיקייה אחרת.", folder()),
        _ => format!("הקובץ לא נשמר: {e}"),
    };
    let temporary = path.with_extension(format!("pdf.tmp-{}", std::process::id()));
    let written = std::fs::File::create(&temporary).and_then(|mut f| {
        f.write_all(bytes)?;
        f.sync_all()
    });
    if let Err(e) = written {
        let _ = std::fs::remove_file(&temporary);
        return Err(say(&e));
    }
    let mut moved = std::fs::rename(&temporary, path);
    // A virus scanner may hold it for a moment.
    for wait in [40, 200] {
        if moved.is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(wait));
        moved = std::fs::rename(&temporary, path);
    }
    moved.map_err(|e| {
        let _ = std::fs::remove_file(&temporary);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        match e.kind() {
            // The folder let us write, so it is the file itself.
            _ if path.is_dir() => format!("יש כבר תיקייה בשם \"{name}\". בחרו שם אחר."),
            ErrorKind::PermissionDenied | ErrorKind::ResourceBusy => {
                format!("הקובץ \"{name}\" פתוח בתוכנה אחרת או מוגן מפני שינוי. סגרו אותו ונסו שוב, או בחרו שם אחר.")
            }
            _ if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) => {
                format!("הקובץ \"{name}\" פתוח בתוכנה אחרת. סגרו אותו ונסו שוב, או בחרו שם אחר.")
            }
            _ => say(&e),
        }
    })
}

fn shell(file: &str, parameters: Option<&str>) -> bool {
    let (verb, file) = (wide("open"), wide(file));
    let parameters = parameters.map(wide);
    let p = parameters.as_ref().map_or(null(), |p| p.as_ptr());
    // SAFETY: all strings end in 0 and outlive the call.
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), p, null(), SW_SHOWNORMAL) };
    r as isize > 32
}

/// In the program that opens PDFs.
pub fn open(path: &Path) -> bool {
    path.exists() && shell(&path.to_string_lossy(), None)
}

/// Its folder, with the file selected.
pub fn show_in_folder(path: &Path) -> bool {
    // A path cannot contain quotation marks.
    path.exists() && shell("explorer.exe", Some(&format!("/select,\"{}\"", path.display())))
}

/// `[year, month, day]` where the user is.
pub fn local_day(t: std::time::SystemTime) -> [u16; 3] {
    let since = t.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    // Windows counts tenths of a microsecond from 1601.
    let ticks = since.as_nanos() as u64 / 100 + 116_444_736_000_000_000;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: all pointers are to live structures.
    unsafe {
        FileTimeToSystemTime(&file, &mut utc);
        if SystemTimeToTzSpecificLocalTime(null(), &utc, &mut local) == 0 {
            local = utc;
        }
    }
    [local.wYear, local.wMonth, local.wDay]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    #[test]
    fn writing_explains_what_went_wrong() {
        let dir = std::env::temp_dir().join(format!("bagrut-db-write-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("מבחן.pdf");
        write(&path, b"one").unwrap();
        write(&path, b"two").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"two");

        // As a PDF reader holds it.
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
        assert!(write(&path, b"three").unwrap_err().contains("פתוח בתוכנה אחרת"));
        drop(held);
        assert_eq!(std::fs::read(&path).unwrap(), b"two", "the old file is whole");
        assert!(write(&dir.join("no/x.pdf"), b"x").unwrap_err().contains("לא נמצאה"));
        std::fs::create_dir(dir.join("d.pdf")).unwrap();
        assert!(write(&dir.join("d.pdf"), b"x").unwrap_err().contains("תיקייה בשם"));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "nothing is left behind");

        assert_eq!(free_name(Some(&dir), "מבחן"), "מבחן (2).pdf");
        assert_eq!((free_name(None, "מבחן"), free_name(Some(&dir), "א")), ("מבחן.pdf".into(), "א.pdf".into()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn several_files_come_in_the_order_of_their_names() {
        let of = |s: &str| chosen(&s.encode_utf16().collect::<Vec<_>>());
        assert_eq!(of("C:\\a b\\x.pdf\0\0\0"), [PathBuf::from("C:\\a b\\x.pdf")]);
        let photos = of("C:\\p\0עמוד 10.jpg\0עמוד 2.jpg\0IMG_1.png\0\0");
        assert_eq!(photos, ["C:\\p\\IMG_1.png", "C:\\p\\עמוד 2.jpg", "C:\\p\\עמוד 10.jpg"].map(PathBuf::from));
        assert!(of("\0").is_empty());
    }

    #[test]
    fn days() {
        let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_798_113_600);
        assert_eq!(local_day(t), [2026, 12, 24]);
    }
}
