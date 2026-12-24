//! Plain text on the Windows clipboard. Slint's own copy would include the invisible marks of `HebrewField`.

use std::cell::RefCell;

thread_local!(static FAKE: RefCell<Option<String>> = const { RefCell::new(None) });

/// Tests keep their hands off the user's clipboard.
#[cfg(any(test, feature = "harness"))]
pub fn use_fake() {
    FAKE.set(Some(String::new()));
}

fn on_fake<T>(f: impl FnOnce(&mut String) -> T) -> Option<T> {
    FAKE.with_borrow_mut(|c| c.as_mut().map(f))
}

pub fn get() -> Option<String> {
    on_fake(|c| c.clone()).or_else(windows::get)
}

pub fn set(text: &str) {
    if on_fake(|c| *c = text.into()).is_none() {
        windows::set(text);
    }
}

mod windows {
    use std::ptr::null_mut;

    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::*;
    use windows_sys::Win32::System::Memory::*;

    const CF_UNICODETEXT: u32 = 13;

    struct Open;
    impl Open {
        fn new() -> Option<Open> {
            // Another program may hold the clipboard for a moment.
            (0..5).find_map(|i| {
                std::thread::sleep(std::time::Duration::from_millis(i * 5));
                // SAFETY: no window handle is needed to open the clipboard.
                (unsafe { OpenClipboard(null_mut()) } != 0).then_some(Open)
            })
        }
    }
    impl Drop for Open {
        fn drop(&mut self) {
            // SAFETY: an `Open` exists only while the clipboard is open.
            unsafe { CloseClipboard() };
        }
    }

    pub fn get() -> Option<String> {
        let _open = Open::new()?;
        // SAFETY: the clipboard is open, and owns the memory until it is closed. The size bounds the read.
        unsafe {
            let handle = GetClipboardData(CF_UNICODETEXT);
            if handle.is_null() {
                return None;
            }
            let data = GlobalLock(handle) as *const u16;
            if data.is_null() {
                return None;
            }
            let text = std::slice::from_raw_parts(data, GlobalSize(handle) / 2);
            let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
            let out = String::from_utf16_lossy(&text[..end]);
            GlobalUnlock(handle);
            Some(out)
        }
    }

    pub fn set(text: &str) {
        let wide: Vec<u16> = text.replace('\n', "\r\n").encode_utf16().chain([0]).collect();
        let Some(_open) = Open::new() else { return };
        // SAFETY: the block is as large as what is copied into it. The clipboard owns it once SetClipboardData succeeds.
        unsafe {
            EmptyClipboard();
            let handle = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
            if handle.is_null() {
                return;
            }
            let to = GlobalLock(handle) as *mut u16;
            if to.is_null() {
                GlobalFree(handle);
                return;
            }
            to.copy_from_nonoverlapping(wide.as_ptr(), wide.len());
            GlobalUnlock(handle);
            if SetClipboardData(CF_UNICODETEXT, handle).is_null() {
                GlobalFree(handle);
            }
        }
    }
}
