//! One window for one folder of the user's files: two would save over each other. A second start brings the first
//! window to the front and ends.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::frame::wide;

/// How long the first one may take to close, or to come up, before the second start gives up.
const PATIENCE: Duration = Duration::from_secs(20);

fn name(dir: &Path) -> String {
    let mut h = DefaultHasher::new();
    dir.to_string_lossy().to_lowercase().hash(&mut h);
    format!("BagrutDB-{:016x}", h.finish())
}

/// Asks the window that has the mark to come to the front.
pub fn show_message() -> u32 {
    static ID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    // SAFETY: a constant name, ending in 0.
    *ID.get_or_init(|| unsafe { RegisterWindowMessageW(wide("BagrutDB.Show").as_ptr()) })
}

/// Marks the window as the one of this folder.
pub fn mark(window: HWND, dir: &Path) {
    // SAFETY: our own window; the name is copied.
    unsafe { SetPropW(window, wide(&name(dir)).as_ptr(), std::ptr::without_provenance_mut(1)) };
}

/// The marked window, if it is on the screen or minimised.
fn marked(mark: &[u16]) -> Option<HWND> {
    struct Search<'a> {
        mark: &'a [u16],
        found: HWND,
    }
    unsafe extern "system" fn look(window: HWND, search: LPARAM) -> i32 {
        // SAFETY: `search` is the structure below, which outlives the enumeration.
        unsafe {
            let search = &mut *(search as *mut Search);
            if IsWindowVisible(window) != 0 && !GetPropW(window, search.mark.as_ptr()).is_null() {
                search.found = window;
                return 0;
            }
        }
        1
    }
    let mut search = Search { mark, found: std::ptr::null_mut() };
    // SAFETY: the procedure only gets the pointer to `search`, during this call.
    unsafe { EnumWindows(Some(look), &raw mut search as LPARAM) };
    (!search.found.is_null()).then_some(search.found)
}

/// False when another window has this folder; it is in front now. The first one that is still closing is waited for.
pub fn claim(dir: &Path) -> bool {
    let name = name(dir);
    // SAFETY: the name ends in 0. The handle is kept until the process ends, which is what frees the name.
    let mutex = unsafe { CreateMutexW(std::ptr::null(), 0, wide(&format!("Local\\{name}")).as_ptr()) };
    if mutex.is_null() {
        return true;
    }
    let mark = wide(&name);
    let start = Instant::now();
    loop {
        // SAFETY: our own handle.
        if matches!(unsafe { WaitForSingleObject(mutex, 60) }, WAIT_OBJECT_0 | WAIT_ABANDONED) {
            return true;
        }
        if let Some(window) = marked(&mark) {
            // SAFETY: plain calls; a window that is gone by now does no harm.
            unsafe {
                // This process was started by the user, so it may hand the front to the other one.
                let mut process = 0;
                GetWindowThreadProcessId(window, &mut process);
                AllowSetForegroundWindow(process);
                PostMessageW(window, show_message(), 0, 0);
            }
            return false;
        }
        if start.elapsed() > PATIENCE {
            return false;
        }
    }
}

/// What the first window does when it is asked.
pub fn come_forward(window: HWND) {
    // SAFETY: our own window.
    unsafe {
        if IsIconic(window) != 0 {
            ShowWindow(window, SW_RESTORE);
        }
        SetForegroundWindow(window);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_is_of_the_folder() {
        assert_eq!(name(Path::new("C:/A/Bagrut DB")), name(Path::new("c:/a/bagrut db")));
        assert_ne!(name(Path::new("C:/A")), name(Path::new("C:/B")));
        let dir = std::env::temp_dir().join(format!("bagrut-db-single-{}", std::process::id()));
        assert!(claim(&dir));
    }
}
