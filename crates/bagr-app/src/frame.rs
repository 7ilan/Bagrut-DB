//! The window frame: our own title bar on a normal Windows window.
//!
//! The window keeps its system frame, so moving, resizing, snapping, the shadow, the snap menu over the maximise button
//! and the keyboard (Win+arrows, Alt+Space) are all done by Windows. Only the height of the caption is given to the
//! client area, and `WM_NCHITTEST` tells Windows which parts of our bar are caption. `BAGRUT_DB_FRAME=system` brings
//! the ordinary title bar back.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering::Relaxed};

use serde::{Deserialize, Serialize};
use slint::ComponentHandle;
use slint::winit_030::{WinitWindowAccessor, winit};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::app::{App, on_ui};
use crate::{Frame, MainWindow, screens, theme};

/// Heights and places in the bar, in logical pixels, as in ui/components/tabs.slint.
const BAR: i32 = 44;
const BUTTON: i32 = 40;
/// Above the tabs everything right of the buttons drags the window.
const ABOVE_TABS: i32 = 4;
const BUTTONS_END: i32 = 192;
/// Set in a wheel message while Ctrl is down, or for a pinch.
const MK_CONTROL: usize = 8;

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static CUSTOM: AtomicBool = AtomicBool::new(true);
static DRAG_FROM: AtomicI32 = AtomicI32::new(0);
static DRAG_TO: AtomicI32 = AtomicI32::new(0);
static LOGO_FROM: AtomicI32 = AtomicI32::new(i32::MAX);
static MAX_DOWN: AtomicBool = AtomicBool::new(false);
static MAX_HOVER: AtomicBool = AtomicBool::new(false);
static TABLE: AtomicBool = AtomicBool::new(true);

fn hwnd() -> HWND {
    WINDOW.load(Relaxed) as HWND
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Where the window was, in the terms of `GetWindowPlacement`, so that a maximised one remembers its normal size.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub rect: [i32; 4],
    pub maximized: bool,
}

/// A saved place that is no longer on any screen, or is nonsense, is not used.
fn usable(p: &Place) -> bool {
    let [l, t, r, b] = p.rect;
    let sane = |v: i32| (-100_000..100_000).contains(&v);
    if !p.rect.iter().all(|&v| sane(v)) || r - l < 300 || b - t < 200 {
        return false;
    }
    // Part of the bar has to be reachable.
    let bar = RECT { left: l + 40, top: t, right: r - 40, bottom: t + BAR };
    // SAFETY: plain call with a valid rectangle.
    !unsafe { MonitorFromRect(&bar, MONITOR_DEFAULTTONULL) }.is_null()
}

fn placement() -> Option<WINDOWPLACEMENT> {
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    // SAFETY: `p` is a valid structure with its length set.
    (unsafe { GetWindowPlacement(hwnd(), &mut p) } != 0).then_some(p)
}

pub fn place() -> Option<Place> {
    let p = placement()?;
    let r = p.rcNormalPosition;
    let maximized = p.showCmd == SW_SHOWMAXIMIZED as u32
        || (p.showCmd == SW_SHOWMINIMIZED as u32 && p.flags & WPF_RESTORETOMAXIMIZED != 0);
    Some(Place { rect: [r.left, r.top, r.right, r.bottom], maximized })
}

/// Called with the finished but still hidden window.
pub fn install(ui: &MainWindow, saved: Option<Place>, custom: bool) {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = ui.window().with_winit_window(|w| match w.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        _ => 0,
    });
    let handle = handle.unwrap_or(0);
    WINDOW.store(handle, Relaxed);
    if handle == 0 {
        ui.global::<Frame>().set_custom(false);
        return;
    }
    CUSTOM.store(custom, Relaxed);
    ui.global::<Frame>().set_custom(custom);
    let h = handle as HWND;
    // SAFETY: `h` is our own live window on this thread. The procedure is static and removes itself at the end.
    unsafe {
        SetWindowSubclass(h, Some(procedure), 1, 0);
        EnumThreadWindows(GetWindowThreadProcessId(h, std::ptr::null_mut()), Some(keep_messenger), 0);
        SetWindowPos(h, std::ptr::null_mut(), 0, 0, 0, 0, KEEP | SWP_FRAMECHANGED);
        // The icon from the exe, which has a drawing of its own for every size.
        let module = GetModuleHandleW(std::ptr::null());
        for (which, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
            let size = GetSystemMetricsForDpi(metric, GetDpiForWindow(h));
            let icon = LoadImageW(module, std::ptr::without_provenance(1), IMAGE_ICON, size, size, LR_SHARED);
            if !icon.is_null() {
                SendMessageW(h, WM_SETICON, which as usize, icon as isize);
            }
        }
    }

    let scale = scale();
    let rect = match saved.filter(usable) {
        Some(p) => p.rect,
        None => centred((1440.0 * scale) as i32, (900.0 * scale) as i32),
    };
    // Tells Slint that the size is ours to choose; the exact frame is set after it.
    let size = slint::PhysicalSize::new((rect[2] - rect[0]) as u32, (rect[3] - rect[1]) as u32);
    ui.window().set_size(size);
    // SAFETY: as above.
    unsafe {
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        GetWindowPlacement(h, &mut p);
        p.showCmd = SW_HIDE as u32;
        p.rcNormalPosition = RECT { left: rect[0], top: rect[1], right: rect[2], bottom: rect[3] };
        SetWindowPlacement(h, &p);
    }
    if saved.is_some_and(|p| p.maximized) {
        ui.window().set_maximized(true);
    }

    let f = ui.global::<Frame>();
    let weak = ui.as_weak();
    f.on_minimize(|| show(SW_MINIMIZE));
    f.on_maximize(toggle_maximized);
    f.on_close(move || {
        if let Some(ui) = weak.upgrade() {
            let _ = ui.hide();
        }
    });
}

/// The height of the part above the client area that windows usually have.
fn caption(h: HWND) -> i32 {
    // SAFETY: plain calls with our own window.
    unsafe {
        let dpi = GetDpiForWindow(h);
        [SM_CYCAPTION, SM_CYSIZEFRAME, SM_CXPADDEDBORDER].into_iter().map(|m| GetSystemMetricsForDpi(m, dpi)).sum()
    }
}

const KEEP: u32 = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;

/// The bar tells where it is empty.
pub fn set_drag_area(from: f32, to: f32, logo_from: f32) {
    DRAG_FROM.store(from as i32, Relaxed);
    DRAG_TO.store(to as i32, Relaxed);
    LOGO_FROM.store(logo_from as i32, Relaxed);
}

/// In the middle of the main screen, no larger than fits; `[left, top, right, bottom]`.
fn centred(w: i32, h: i32) -> [i32; 4] {
    // SAFETY: the monitor handle comes from the system and the structure has its size set.
    let area = unsafe {
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(monitor, &mut info);
        info.rcWork
    };
    let (aw, ah) = (area.right - area.left, area.bottom - area.top);
    let (w, h) = (w.min(aw), h.min(ah));
    let (l, t) = (area.left + (aw - w) / 2, area.top + (ah - h) / 2);
    [l, t, l + w, t + h]
}

fn scale() -> f32 {
    // SAFETY: our own window.
    unsafe { GetDpiForWindow(hwnd()) as f32 / 96.0 }
}

fn show(command: SHOW_WINDOW_CMD) {
    // SAFETY: our own window.
    unsafe { ShowWindow(hwnd(), command) };
}

fn is_maximized() -> bool {
    // SAFETY: our own window.
    unsafe { IsZoomed(hwnd()) != 0 }
}

fn toggle_maximized() {
    show(if is_maximized() { SW_RESTORE } else { SW_MAXIMIZE });
}

fn set_hover(hover: bool, down: bool) {
    let was = (MAX_HOVER.swap(hover, Relaxed), MAX_DOWN.swap(down, Relaxed));
    if was != (hover, down) {
        on_ui(move |app| {
            let ui = app.ui();
            ui.global::<Frame>().set_max_hover(hover);
            ui.global::<Frame>().set_max_down(down);
        });
    }
}

/// Whether the table of all exams is on show: there Ctrl and the wheel zoom.
pub fn set_table(shown: bool) {
    TABLE.store(shown, Relaxed);
}

/// Which part of the frame a point of the client area is, in logical pixels from its top left; `None` = ours.
fn hit(x: i32, y: i32, width: i32, maximized: bool) -> Option<u32> {
    if !maximized && y < 5 {
        return Some(match x {
            _ if x < 10 => HTTOPLEFT,
            _ if x >= width - 10 => HTTOPRIGHT,
            _ => HTTOP,
        });
    }
    if y >= BAR {
        return None;
    }
    if (BUTTON..2 * BUTTON).contains(&x) {
        return Some(HTMAXBUTTON);
    }
    let empty = (DRAG_FROM.load(Relaxed)..DRAG_TO.load(Relaxed)).contains(&x) || x >= LOGO_FROM.load(Relaxed);
    (empty || (y < ABOVE_TABS && x >= BUTTONS_END)).then_some(HTCAPTION)
}

/// winit has an invisible window that wakes its event loop. An installer sends `WM_CLOSE` to every window of the program,
/// and without this one the program would never notice that its own window is closed, and go on unseen.
unsafe extern "system" fn keep_messenger(h: HWND, _: LPARAM) -> windows_sys::core::BOOL {
    let mut class = [0u16; 64];
    // SAFETY: the buffer has the length that is given.
    let n = unsafe { GetClassNameW(h, class.as_mut_ptr(), class.len() as i32) } as usize;
    if String::from_utf16_lossy(&class[..n]) == "Winit Thread Event Target" {
        unsafe { SetWindowSubclass(h, Some(messenger), 2, 0) };
    }
    1
}

unsafe extern "system" fn messenger(h: HWND, msg: u32, w: WPARAM, l: LPARAM, id: usize, _: usize) -> LRESULT {
    match msg {
        WM_CLOSE => return 0,
        WM_NCDESTROY => {
            unsafe { RemoveWindowSubclass(h, Some(messenger), id) };
        }
        _ => {}
    }
    // SAFETY: called by Windows with the parameters that belong to each message, passed on unchanged.
    unsafe { DefSubclassProc(h, msg, w, l) }
}

unsafe extern "system" fn procedure(h: HWND, msg: u32, w: WPARAM, l: LPARAM, id: usize, _: usize) -> LRESULT {
    // SAFETY: called by Windows with the parameters that belong to each message; `next` passes them on unchanged.
    let next = || unsafe { DefSubclassProc(h, msg, w, l) };
    if msg == crate::single::show_message() {
        crate::single::come_forward(h);
        return 0;
    }
    match msg {
        WM_NCDESTROY => {
            unsafe { RemoveWindowSubclass(h, Some(procedure), id) };
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED => on_ui(theme::apply),
        WM_EXITSIZEMOVE => on_ui(remember),
        // An installer that wants to replace this program asks like this, and so does Windows when it shuts down. The
        // event loop of the toolkit does not listen to it.
        WM_ENDSESSION if w != 0 => {
            crate::updates::leave_alone();
            unsafe { PostMessageW(h, WM_CLOSE, 0, 0) };
        }
        // Taken here because a list that is still gliding would keep the wheel for itself, and because a pinch on a
        // touchpad comes as this message without any key.
        WM_MOUSEWHEEL if w & MK_CONTROL != 0 && TABLE.load(Relaxed) => {
            let mut at = POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 };
            // SAFETY: our own window and a valid point.
            unsafe { ScreenToClient(h, &mut at) };
            let notches = (w >> 16) as i16 as f32 / WHEEL_DELTA as f32;
            let s = scale();
            on_ui(move |app| screens::table::wheel(app, notches, at.x as f32 / s, at.y as f32 / s));
            return 0;
        }
        WM_SIZE => {
            let maximized = w == SIZE_MAXIMIZED as usize;
            if w != SIZE_MINIMIZED as usize {
                on_ui(move |app| {
                    app.ui().global::<Frame>().set_maximized(maximized);
                    remember(app);
                });
            }
        }
        _ => {}
    }
    if !CUSTOM.load(Relaxed) {
        return next();
    }
    match msg {
        WM_NCCALCSIZE if w != 0 => {
            // SAFETY: with a true `wparam`, `lparam` points to NCCALCSIZE_PARAMS.
            let p = unsafe { &mut *(l as *mut NCCALCSIZE_PARAMS) };
            let top = p.rgrc[0].top;
            let result = next();
            let dpi = unsafe { GetDpiForWindow(h) };
            // A maximised window reaches past the screen by the width of its frame.
            let hidden = if unsafe { IsZoomed(h) } != 0 {
                unsafe { GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) }
            } else {
                0
            };
            p.rgrc[0].top = top + hidden;
            result
        }
        WM_GETMINMAXINFO => {
            let result = next();
            // winit adds a caption of Windows to the smallest height, which this window does not have.
            // SAFETY: `lparam` of this message points to MINMAXINFO.
            let limits = unsafe { &mut *(l as *mut MINMAXINFO) };
            limits.ptMinTrackSize.y -= caption(h);
            result
        }
        WM_NCHITTEST => {
            let result = next();
            if result != HTCLIENT as LRESULT {
                return result;
            }
            let mut at = POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 };
            let mut client = RECT::default();
            unsafe {
                ScreenToClient(h, &mut at);
                GetClientRect(h, &mut client);
            }
            let s = scale();
            let logical = |v: i32| (v as f32 / s) as i32;
            hit(logical(at.x), logical(at.y), logical(client.right), is_maximized()).map_or(result, |c| c as LRESULT)
        }
        // Windows shows the snap menu because of HTMAXBUTTON, and in return the button gets these messages only.
        WM_NCMOUSEMOVE => {
            let over = w == HTMAXBUTTON as usize;
            if over && !MAX_HOVER.load(Relaxed) {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE | TME_NONCLIENT,
                    hwndTrack: h,
                    dwHoverTime: 0,
                };
                unsafe { TrackMouseEvent(&mut track) };
            }
            set_hover(over, over && MAX_DOWN.load(Relaxed));
            next()
        }
        WM_NCMOUSELEAVE | WM_MOUSELEAVE => {
            set_hover(false, false);
            next()
        }
        WM_MOUSEMOVE => {
            set_hover(false, false);
            next()
        }
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if w == HTMAXBUTTON as usize => {
            set_hover(true, true);
            0
        }
        WM_NCLBUTTONUP if w == HTMAXBUTTON as usize => {
            if MAX_DOWN.load(Relaxed) {
                set_hover(false, false);
                toggle_maximized();
            }
            0
        }
        _ => next(),
    }
}

fn remember(app: &App) {
    let Some(place) = place().filter(usable) else { return };
    let value = serde_json::to_value(place).unwrap_or_default();
    if app.is_ready() && app.settings().extra.get("window") != Some(&value) {
        app.edit_settings(|s| drop(s.extra.insert("window".into(), value)));
    }
}

/// Light or dark, as chosen for apps in the Windows settings.
pub fn system_is_dark() -> bool {
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let name = wide("AppsUseLightTheme");
    let (mut value, mut size) = (1u32, 4u32);
    // SAFETY: strings end in 0 and `size` is that of `value`.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut value).cast(),
            &mut size,
        )
    };
    read == 0 && value == 0
}

/// The border, the snap menu and the system title bar follow the theme.
pub fn set_dark(_: &MainWindow, dark: bool) {
    let on = i32::from(dark);
    // SAFETY: a BOOL of four bytes, as this attribute wants. Without a window it fails harmlessly.
    unsafe { DwmSetWindowAttribute(hwnd(), DWMWA_USE_IMMERSIVE_DARK_MODE as u32, (&raw const on).cast(), 4) };
}

/// For the dialogs of `bagr_pdf::print` and for saving.
pub fn handle() -> isize {
    WINDOW.load(Relaxed)
}

/// When there is no window to say it in.
pub fn fatal(text: &str) {
    let (text, title) = (wide(text), wide("Bagrut DB"));
    // SAFETY: both strings end in 0.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR | MB_RTLREADING | MB_RIGHT,
        )
    };
}

#[cfg(feature = "harness")]
pub mod probe {
    //! What the harness asks Windows about our own window.
    use super::*;

    /// The smallest client area that the user can drag the window to, in logical pixels.
    pub fn smallest() -> (f32, f32) {
        let mut limits = MINMAXINFO::default();
        // SAFETY: our own window and valid structures.
        unsafe {
            let (mut outer, mut inner) = (RECT::default(), RECT::default());
            GetWindowRect(hwnd(), &mut outer);
            GetClientRect(hwnd(), &mut inner);
            SendMessageW(hwnd(), WM_GETMINMAXINFO, 0, &raw mut limits as LPARAM);
            let frame = (outer.right - outer.left - inner.right, outer.bottom - outer.top - inner.bottom);
            let min = limits.ptMinTrackSize;
            ((min.x - frame.0) as f32 / scale(), (min.y - frame.1) as f32 / scale())
        }
    }

    /// `Window::set_size` makes room for the caption that this window does not have.
    pub fn set_client_size(w: f32, h: f32) {
        // SAFETY: our own window and valid structures.
        unsafe {
            let (mut outer, mut inner) = (RECT::default(), RECT::default());
            GetWindowRect(hwnd(), &mut outer);
            GetClientRect(hwnd(), &mut inner);
            let w = (w * scale()).round() as i32 + (outer.right - outer.left) - inner.right;
            let h = (h * scale()).round() as i32 + (outer.bottom - outer.top) - inner.bottom;
            SetWindowPos(hwnd(), std::ptr::null_mut(), 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    /// The answer to WM_NCHITTEST at a logical point of the client area.
    pub fn hit_test(x: f32, y: f32) -> isize {
        let mut at = POINT { x: (x * scale()) as i32, y: (y * scale()) as i32 };
        // SAFETY: our own window; the message carries screen coordinates.
        unsafe {
            ClientToScreen(hwnd(), &mut at);
            SendMessageW(hwnd(), WM_NCHITTEST, 0, (at.y << 16 | at.x & 0xffff) as isize)
        }
    }
    /// Ctrl and the wheel at a logical point of the client area; parts of a notch are what a pinch sends.
    pub fn ctrl_wheel(x: f32, y: f32, notches: f32) {
        let mut at = POINT { x: (x * scale()) as i32, y: (y * scale()) as i32 };
        let delta = (notches * WHEEL_DELTA as f32) as i16 as u16 as usize;
        // SAFETY: our own window; the message carries screen coordinates.
        unsafe {
            ClientToScreen(hwnd(), &mut at);
            SendMessageW(hwnd(), WM_MOUSEWHEEL, delta << 16 | MK_CONTROL, (at.y << 16 | at.x & 0xffff) as isize);
        }
    }
    pub fn nc_click(code: u32) {
        // SAFETY: our own window.
        unsafe {
            SendMessageW(hwnd(), WM_NCLBUTTONDOWN, code as usize, 0);
            SendMessageW(hwnd(), WM_NCLBUTTONUP, code as usize, 0);
        }
    }
    /// Presses OK or Cancel in the dialog of Windows that this program has open.
    pub fn answer_dialog(ok: bool) -> Result<(), String> {
        unsafe extern "system" fn find(window: HWND, found: LPARAM) -> windows_sys::core::BOOL {
            let mut class = [0u16; 16];
            let mut process = 0;
            // SAFETY: called by EnumWindows with a live window and the address of `found` below.
            unsafe {
                let n = GetClassNameW(window, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
                GetWindowThreadProcessId(window, &mut process);
                if process == std::process::id()
                    && String::from_utf16_lossy(&class[..n]) == "#32770"
                    && IsWindowVisible(window) != 0
                {
                    *(found as *mut HWND) = window;
                    return 0;
                }
            }
            1
        }
        let mut found: HWND = std::ptr::null_mut();
        // SAFETY: `found` outlives the call; the message goes to a dialog of this process.
        unsafe {
            EnumWindows(Some(find), &raw mut found as LPARAM);
            if found.is_null() {
                return Err("no dialog is open".into());
            }
            let mut title = [0u16; 100];
            let n = GetWindowTextW(found, title.as_mut_ptr(), 100).max(0) as usize;
            println!("dialog: {}", String::from_utf16_lossy(&title[..n]));
            PostMessageW(found, WM_COMMAND, if ok { IDOK } else { IDCANCEL } as usize, 0);
        }
        Ok(())
    }
    /// Behind every other window and never active, so that a test does not get in the user's way.
    pub fn send_to_back() {
        // SAFETY: our own window.
        unsafe {
            let style = GetWindowLongPtrW(hwnd(), GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd(), GWL_EXSTYLE, style | WS_EX_NOACTIVATE as isize);
            SetWindowPos(hwnd(), HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_of_the_bar() {
        set_drag_area(400.0, 700.0, 1290.0);
        let at = |x, y| hit(x, y, 1440, false);
        assert_eq!((at(3, 2), at(700, 2), at(1438, 2)), (Some(HTTOPLEFT), Some(HTTOP), Some(HTTOPRIGHT)));
        assert_eq!((at(20, 20), at(60, 20), at(100, 20)), (None, Some(HTMAXBUTTON), None), "close, maximise, minimise");
        assert_eq!((at(500, 30), at(1400, 30)), (Some(HTCAPTION), Some(HTCAPTION)));
        assert_eq!(
            (at(800, 30), hit(800, 3, 1440, true), at(150, 8)),
            (None, Some(HTCAPTION), None),
            "a tab, above it, a button"
        );
        assert_eq!(at(60, 42), Some(HTMAXBUTTON));
        assert_eq!((at(500, 60), hit(700, 2, 1440, true)), (None, Some(HTCAPTION)));
    }

    #[test]
    fn places() {
        let p = |rect| Place { rect, maximized: false };
        assert!(usable(&p([100, 100, 1500, 1000])));
        assert!(!usable(&p([100, 100, 150, 1000])));
        assert!(!usable(&p([50_000, 100, 51_500, 1000])), "on a screen that is gone");
        assert!(!usable(&p([i32::MIN, 0, i32::MAX, 900])));
    }
}
