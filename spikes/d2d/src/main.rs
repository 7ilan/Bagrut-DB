#![windows_subsystem = "windows"]
//! Win32 + Direct2D + DirectWrite spike: everything drawn by hand, the text field is a native EDIT child.
use std::cell::RefCell;
use windows::Win32::{
    Foundation::*,
    Graphics::{Direct2D::Common::*, Direct2D::*, DirectWrite::*, Dxgi::Common::*, Gdi::*},
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};
use windows::core::*;

const WM_PAGE: u32 = WM_APP + 1;
const LINES: [&str; 3] = [
    "שאלה 1: גאומטרייה אנליטית",
    "ענו על שלוש מן השאלות 1–5 (לכל שאלה – 33⅓ נקודות).",
    "פונקציה f(x)=e^x, חלק 2",
];

struct App {
    hwnd: HWND,
    edit: HWND,
    d2d: ID2D1Factory,
    text: IDWriteTextFormat,
    title: IDWriteTextFormat,
    target: Option<(ID2D1HwndRenderTarget, ID2D1SolidColorBrush)>,
    page: Vec<u8>,
    bitmap: Option<ID2D1Bitmap>,
    rows: Vec<Vec<u16>>,
    scroll: [f32; 2],
    dark: bool,
    scale: f32,
    edit_brush: HBRUSH,
}

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

fn rgb(v: u32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: (v >> 16 & 255) as f32 / 255., g: (v >> 8 & 255) as f32 / 255., b: (v & 255) as f32 / 255., a: 1. }
}
fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: l, top: t, right: r, bottom: b }
}
fn colorref(v: u32) -> COLORREF {
    COLORREF((v & 255) << 16 | v & 0xff00 | v >> 16)
}

impl App {
    fn colors(&self) -> (u32, u32, u32, u32) {
        if self.dark { (0x15171c, 0x1f2229, 0xeceef3, 0x7aa2ff) } else { (0xf3f4f7, 0xffffff, 0x1b1e25, 0x2f5fe0) }
    }
    /// Panel rectangles in DIPs: viewer, list, filter panel (right).
    fn layout(&self) -> [D2D_RECT_F; 3] {
        let mut r = RECT::default();
        unsafe { GetClientRect(self.hwnd, &mut r).unwrap() };
        let (w, h) = (r.right as f32 / self.scale, r.bottom as f32 / self.scale);
        let split = 14. + (w - 340. - 56.) * 0.6;
        [rect(14., 14., split, h - 14.), rect(split + 14., 14., w - 368., h - 14.), rect(w - 354., 14., w - 14., h - 14.)]
    }
    fn place_edit(&self) {
        let p = self.layout()[2];
        let s = |v: f32| (v * self.scale) as i32;
        unsafe { MoveWindow(self.edit, s(p.left + 28.), s(p.top + 98.), s(p.right - p.left - 56.), s(24.), true).unwrap() };
    }
    /// 60 sittings x 10 papers x 3 chips, visible rows only, sticky header.
    unsafe fn paint_table(&self, t: &ID2D1HwndRenderTarget, b: &ID2D1SolidColorBrush) -> Result<()> {
        unsafe {
            let (bg, surface, ink, accent) = self.colors();
            t.Clear(Some(&rgb(bg)));
            let size = t.GetSize();
            let cell = (size.width - 140.) / 10.;
            let text = |s: &str, r: D2D_RECT_F| {
                let s: Vec<u16> = s.encode_utf16().collect();
                t.DrawText(&s, &self.text, &r, b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
            };
            let first = (self.scroll[1] / 112.) as usize;
            for i in first..(first + (size.height / 112.) as usize + 2).min(60) {
                let y = 40. + i as f32 * 112. - self.scroll[1];
                b.SetColor(&rgb(ink));
                text(&format!("{} / {}", 2026 - i / 3, ["קיץ ב", "קיץ א", "חורף"][i % 3]), rect(size.width - 128., y, size.width - 8., y + 112.));
                for c in 0..10 {
                    let x = size.width - 120. - (c + 1) as f32 * cell + 4.;
                    let round = |r, rad, col, a| {
                        b.SetColor(&D2D1_COLOR_F { a, ..rgb(col) });
                        t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad }, b);
                    };
                    // Cheap stand-in for a blurred shadow: stacked translucent outlines.
                    for s in 0..4 {
                        let s = s as f32;
                        round(rect(x - s, y + 5. - s + 2., x + cell - 8. + s, y + 105. + s + 2.), 12. + s, 0, 0.02);
                    }
                    round(rect(x, y + 5., x + cell - 8., y + 105.), 12., surface, 1.);
                    if (i + c) % 7 != 0 {
                        for (n, label) in ["מבחן", "פתרון", "שאלה 1"].iter().enumerate() {
                            let cy = y + 14. + n as f32 * 29.;
                            let r = rect(x + 8., cy, x + cell - 16., cy + 24.);
                            round(r, 12., accent, if n == 0 { 0.85 } else { 0.12 });
                            b.SetColor(&rgb(if n == 0 { surface } else { accent }));
                            text(label, rect(r.left, r.top, r.right - 14., r.bottom));
                        }
                    }
                }
            }
            b.SetColor(&rgb(bg));
            t.FillRectangle(&rect(0., 0., size.width, 40.), b);
            b.SetColor(&rgb(ink));
            for c in 0..10 {
                let x = size.width - 120. - (c + 1) as f32 * cell;
                text(&format!("{} (5 יח׳)", 571 + c), rect(x, 0., x + cell - 14., 40.));
            }
        }
        Ok(())
    }
    fn paint(&mut self) -> Result<()> {
        unsafe {
            if self.target.is_none() {
                let mut r = RECT::default();
                GetClientRect(self.hwnd, &mut r)?;
                let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: self.hwnd, pixelSize: D2D_SIZE_U { width: r.right as u32, height: r.bottom as u32 }, ..Default::default() };
                let props = D2D1_RENDER_TARGET_PROPERTIES { dpiX: 96. * self.scale, dpiY: 96. * self.scale, ..Default::default() };
                let t = self.d2d.CreateHwndRenderTarget(&props, &hp)?;
                let b = t.CreateSolidColorBrush(&rgb(0), None)?;
                self.target = Some((t, b));
                self.bitmap = None;
            }
            let (t, b) = self.target.clone().unwrap();
            if self.bitmap.is_none() && !self.page.is_empty() {
                let p = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE }, dpiX: 96., dpiY: 96. };
                self.bitmap = Some(t.CreateBitmap(D2D_SIZE_U { width: 1200, height: 1700 }, Some(self.page.as_ptr().cast()), 4800, &p)?);
            }
            let (bg, surface, ink, accent) = self.colors();
            t.BeginDraw();
            t.Clear(Some(&rgb(bg)));
            let panels = self.layout();
            b.SetColor(&rgb(surface));
            for p in panels {
                t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: p, radiusX: 12., radiusY: 12. }, &b);
            }
            if std::env::var("SPIKE_TABLE").is_ok() {
                self.paint_table(&t, &b)?;
                b.SetColor(&rgb(0xc81e5a));
                t.FillRectangle(&rect(0., 0., 12., 12.), &b);
                return t.EndDraw(None, None);
            }
            let [v, l, p] = panels;
            t.PushAxisAlignedClip(&v, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            if let Some(bmp) = &self.bitmap {
                let (w, y) = (v.right - v.left - 16., v.top + 8. - self.scroll[0]);
                t.DrawBitmap(bmp, Some(&rect(v.left + 8., y, v.left + 8. + w, y + w * 1700. / 1200.)), 1., D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            }
            t.PopAxisAlignedClip();
            t.PushAxisAlignedClip(&l, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            b.SetColor(&rgb(ink));
            let first = (self.scroll[1] / 44.) as usize;
            for (i, row) in self.rows.iter().enumerate().skip(first).take(((l.bottom - l.top) / 44.) as usize + 2) {
                let y = l.top + i as f32 * 44. - self.scroll[1];
                t.DrawText(row, &self.text, &rect(l.left + 14., y, l.right - 14., y + 44.), &b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
            }
            t.PopAxisAlignedClip();
            let mut y = p.top + 18.;
            for (i, (s, h)) in [("מאגר הבגרויות", 34.), ("כותרת השאלה", 26.), ("", 54.), (LINES[0], 30.), (LINES[1], 48.), (LINES[2], 30.)].iter().enumerate() {
                let s: Vec<u16> = s.encode_utf16().collect();
                t.DrawText(&s, if i == 0 { &self.title } else { &self.text }, &rect(p.left + 18., y, p.right - 18., y + h), &b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                y += h;
            }
            b.SetColor(&rgb(accent));
            t.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(p.left + 18., p.top + 90., p.right - 18., p.top + 128.), radiusX: 8., radiusY: 8. }, &b, 1.5, None);
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(p.left + 18., y, p.right - 18., y + 38.), radiusX: 8., radiusY: 8. }, &b);
            b.SetColor(&rgb(0xc81e5a));
            t.FillRectangle(&rect(0., 0., 12., 12.), &b);
            if t.EndDraw(None, None).is_err() {
                self.target = None;
            }
        }
        if let (Ok(t0), Ok(path)) = (std::env::var("SPIKE_T0"), std::env::var("SPIKE_FRAMELOG")) {
            if !std::path::Path::new(&path).exists() {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_micros();
                let _ = std::fs::write(path, (now - t0.parse::<u128>().unwrap()).to_string());
            }
        }
        Ok(())
    }
}

fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                with(|a| a.paint());
                let _ = ValidateRect(Some(hwnd), None);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_SIZE => {
                let edit = with(|a| {
                    if let Some((t, _)) = &a.target {
                        let _ = t.Resize(&D2D_SIZE_U { width: l.0 as u32 & 0xffff, height: l.0 as u32 >> 16 });
                    }
                    a.place_edit();
                });
                if edit.is_some() { let _ = InvalidateRect(Some(hwnd), None, false); }
            }
            WM_MOUSEWHEEL => {
                let mut p = POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 };
                let _ = ScreenToClient(hwnd, &mut p);
                with(|a| {
                    let [v, list, _] = a.layout();
                    let i = (p.x as f32 / a.scale > v.right) as usize;
                    let max = if i == 0 { (v.right - v.left) * 1700. / 1200. - (v.bottom - v.top) } else { 300. * 44. - (list.bottom - list.top) };
                    a.scroll[i] = (a.scroll[i] - (w.0 >> 16) as i16 as f32 / 2.).clamp(0., max.max(0.));
                });
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            WM_LBUTTONDOWN => {
                let hit = with(|a| {
                    let p = a.layout()[2];
                    let (x, y) = (l.0 as i16 as f32 / a.scale, (l.0 >> 16) as i16 as f32 / a.scale);
                    let hit = x > p.left && y > p.top + 240. && y < p.top + 280.;
                    if hit { a.dark = !a.dark; a.edit_brush = CreateSolidBrush(colorref(a.colors().1)); }
                    hit
                });
                if hit == Some(true) { let _ = InvalidateRect(Some(hwnd), None, true); }
            }
            WM_CTLCOLOREDIT => {
                if let Some(b) = with(|a| {
                    let (_, surface, ink, _) = a.colors();
                    SetBkColor(HDC(w.0 as _), colorref(surface));
                    SetTextColor(HDC(w.0 as _), colorref(ink));
                    a.edit_brush
                }) { return LRESULT(b.0 as isize); }
            }
            WM_PAGE => {
                let px = Box::from_raw(l.0 as *mut Vec<u8>);
                with(|a| a.page = *px);
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(hwnd, msg, w, l),
        }
        LRESULT(0)
    }
}

fn main() -> Result<()> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst, lpszClassName: w!("spike"), hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
        RegisterClassW(&wc);
        let scale = GetDpiForSystem() as f32 / 96.;
        let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), w!("spike"), w!("Bagrut DB – D2D spike"), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, CW_USEDEFAULT, CW_USEDEFAULT, (1296. * scale) as i32, (839. * scale) as i32, None, None, Some(inst), None)?;
        let edit = CreateWindowExW(WS_EX_RTLREADING | WS_EX_RIGHT, w!("EDIT"), w!("שאלה 12: פונקציה f(x)=e^x, חלק 2"), WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32), 0, 0, 10, 10, Some(hwnd), None, Some(inst), None)?;
        let font = CreateFontW((-16. * scale) as i32, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
        SendMessageW(edit, WM_SETFONT, Some(WPARAM(font.0 as usize)), None);

        let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let format = |size: f32, weight| -> Result<IDWriteTextFormat> {
            let f = dw.CreateTextFormat(w!("Segoe UI"), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("he-IL"))?;
            f.SetReadingDirection(DWRITE_READING_DIRECTION_RIGHT_TO_LEFT)?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            Ok(f)
        };
        let app = App {
            hwnd, edit,
            d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
            text: format(14., DWRITE_FONT_WEIGHT_NORMAL)?,
            title: format(22., DWRITE_FONT_WEIGHT_BOLD)?,
            target: None, page: vec![], bitmap: None,
            rows: (0..300).map(|i| format!("בגרות {} · שאלון 35{:03} · שאלה {}: y=x²", 2004 + i % 22, 7 + i, i % 5 + 1).encode_utf16().collect()).collect(),
            scroll: [0.; 2], dark: false, scale,
            edit_brush: CreateSolidBrush(colorref(0xffffff)),
        };
        if std::env::var("SPIKE_TABLE").is_ok() { let _ = ShowWindow(edit, SW_HIDE); } else { app.place_edit(); }
        APP.with(|a| *a.borrow_mut() = Some(app));
        let _ = ShowWindow(hwnd, SW_SHOW);
        let raw = hwnd.0 as isize;
        std::thread::spawn(move || {
            let px: Vec<u8> = (0..1200 * 1700usize).flat_map(|i| {
                let (x, y) = (i % 1200, i / 1200);
                let ink = (100..1100).contains(&x) && (100..1600).contains(&y) && y % 34 < 12 && (x * 7 + y / 34 * 131) % 97 < 60;
                let v = if ink { 40 } else { 255 };
                [v, v, v, 255]
            }).collect();
            let _ = PostMessageW(Some(HWND(raw as _)), WM_PAGE, WPARAM(0), LPARAM(Box::into_raw(Box::new(px)) as isize));
        });
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    Ok(())
}
