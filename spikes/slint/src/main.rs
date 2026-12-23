#![windows_subsystem = "windows"]
//! Slint spike. Env: SPIKE_PAGES=n bitmaps, SPIKE_RAW=1 disables the Hebrew key patch,
//! SPIKE_SELFTEST=file writes caret positions for a scripted editing session, SPIKE_DARK=1.
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel};
use std::fmt::Write;

slint::include_modules!();

const SAMPLE: &str = "שאלה 12: פונקציה f(x)=e^x, חלק 2";

const RLM: char = '\u{200f}';

/// Caret movement for a right-to-left paragraph: Left goes forward in the text, Home is the right edge.
fn move_caret(text: &str, anchor: usize, cursor: usize, key: &str, shift: bool, ctrl: bool) -> usize {
    let is = |k: Key| key == SharedString::from(k).as_str();
    if is(Key::Home) {
        return if text.starts_with(RLM) { RLM.len_utf8() } else { 0 };
    }
    if is(Key::End) {
        return text.len();
    }
    let forward = is(Key::LeftArrow);
    if !shift && anchor != cursor {
        return if forward { anchor.max(cursor) } else { anchor.min(cursor) };
    }
    let word = |c: char| c.is_alphanumeric();
    if forward {
        let mut it = text[cursor..].char_indices().map(|(i, c)| (cursor + i, c)).peekable();
        if ctrl {
            while it.next_if(|&(_, c)| word(c)).is_some() {}
            while it.next_if(|&(_, c)| !word(c)).is_some() {}
        } else {
            it.next();
        }
        it.peek().map_or(text.len(), |&(i, _)| i)
    } else {
        let mut it = text[..cursor].char_indices().rev().peekable();
        let mut at = cursor;
        if ctrl {
            while let Some((i, _)) = it.next_if(|&(_, c)| !word(c)) { at = i }
            while let Some((i, _)) = it.next_if(|&(_, c)| word(c)) { at = i }
        } else if let Some((i, _)) = it.next() {
            at = i
        }
        if text.starts_with(RLM) { at.max(RLM.len_utf8()) } else { at }
    }
}

fn fake_page(n: usize) -> SharedPixelBuffer<Rgba8Pixel> {
    let mut b = SharedPixelBuffer::<Rgba8Pixel>::new(1200, 1700);
    for (i, p) in b.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = (i % 1200, i / 1200);
        let ink = (100..1100).contains(&x) && (100..1600).contains(&y) && y % 34 < 12 && (x * 7 + y / 34 * 131 + n * 53) % 97 < 60;
        let v = if ink { 40 } else { 255 };
        *p = Rgba8Pixel { r: v, g: v, b: v, a: 255 };
    }
    b
}

/// Writes microseconds since the measuring script started us, once.
fn log_first_frame() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if let (Ok(t0), Ok(path)) = (std::env::var("SPIKE_T0"), std::env::var("SPIKE_FRAMELOG")) {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_micros();
            let _ = std::fs::write(path, (now - t0.parse::<u128>().unwrap()).to_string());
        }
    });
}

/// SPIKE_FPS=file: median interval between rendered frames, rewritten every 200 frames.
fn count_frame() {
    thread_local!(static LAST: std::cell::RefCell<(Option<std::time::Instant>, Vec<f32>)> = const { std::cell::RefCell::new((None, Vec::new())) });
    let Ok(path) = std::env::var("SPIKE_FPS") else { return };
    LAST.with_borrow_mut(|(last, gaps)| {
        let now = std::time::Instant::now();
        gaps.extend(last.replace(now).map(|l| (now - l).as_secs_f32() * 1e3));
        if gaps.len() == 200 {
            gaps.sort_by(f32::total_cmp);
            let _ = std::fs::write(path, format!("frame gap median {:.1} p95 {:.1} max {:.1} ms", gaps[100], gaps[190], gaps[199]));
            gaps.clear();
        }
    });
}

fn main() {
    let app = App::new().unwrap();
    // The software renderer has no rendering notifier; there the script's marker time is the number.
    let _ = app.window().set_rendering_notifier(|state, _| {
        if matches!(state, slint::RenderingState::AfterRendering) {
            log_first_frame();
            count_frame();
        }
    });
    let env = |k: &str| std::env::var(k).ok();
    let raw = env("SPIKE_RAW").is_some();
    let editing = app.global::<Editing>();
    let strip = |t: &str| t.replace(RLM, "");
    editing.on_strip(move |t| strip(&t).into());
    editing.on_mark(move |t| if raw { t } else { format!("{RLM}{}", strip(&t)).into() });
    editing.on_marked_caret(move |t, c| (RLM.len_utf8() + strip(&t[..c as usize]).len()) as i32);
    app.set_patched(!raw);
    app.set_field_text(env("SPIKE_TEXT").unwrap_or(SAMPLE.into()).into());
    app.global::<Theme>().set_dark(env("SPIKE_DARK").is_some());
    let rows: Vec<SharedString> = (0..300)
        .map(|i| format!("בגרות {} · שאלון 35{:03} · שאלה {}: y=x²", 2004 + i % 22, 7 + i, i % 5 + 1).into())
        .collect();
    app.set_rows(ModelRc::new(VecModel::from(rows)));
    app.global::<Editing>().on_move(|t, a, c, k, s, ctrl| {
        move_caret(&t, a as usize, c as usize, &k, s, ctrl) as i32
    });

    // Bitmaps come from a worker thread; SharedPixelBuffer is Send, Image is not.
    let n = env("SPIKE_PAGES").and_then(|v| v.parse().ok()).unwrap_or(1);
    let weak = app.as_weak();
    std::thread::spawn(move || {
        let bufs: Vec<_> = (0..n).map(fake_page).collect();
        let _ = weak.upgrade_in_event_loop(move |app| {
            let v: Vec<Image> = bufs.into_iter().map(Image::from_rgba8).collect();
            app.set_pages(ModelRc::new(VecModel::from(v)));
        });
    });

    app.set_table(env("SPIKE_TABLE").is_some());
    app.set_flat(env("SPIKE_FLAT").is_some());
    app.set_cached(env("SPIKE_CACHED").is_some());
    let sittings: Vec<SharedString> = (0..60).map(|i| format!("{} / {}", 2026 - i / 3, ["קיץ ב", "קיץ א", "חורף"][i % 3]).into()).collect();
    app.set_sittings(ModelRc::new(VecModel::from(sittings)));
    app.set_panel_open(env("SPIKE_PANEL").is_some());
    // SPIKE_ANIM=file: toggle the card 10 times, then write the frame intervals seen by the animated property.
    let toggle = slint::Timer::default();
    if let Some(path) = env("SPIKE_ANIM") {
        let stamps = std::rc::Rc::new(std::cell::RefCell::new(Vec::<std::time::Instant>::new()));
        let s = stamps.clone();
        app.on_anim_frame(move || s.borrow_mut().push(std::time::Instant::now()));
        let (weak, left) = (app.as_weak(), std::cell::Cell::new(10));
        toggle.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(450), move || {
            let app = weak.unwrap();
            if left.get() > 0 {
                left.set(left.get() - 1);
                app.set_panel_open(!app.get_panel_open());
            } else if left.replace(-1) == 0 {
                let mut gaps: Vec<f64> = stamps.borrow().windows(2).map(|w| (w[1] - w[0]).as_secs_f64() * 1e3).filter(|&g| g < 150.).collect();
                gaps.sort_by(f64::total_cmp);
                let _ = std::fs::write(&path, format!("frames {} median {:.1} ms p95 {:.1} ms max {:.1} ms", gaps.len(), gaps[gaps.len() / 2], gaps[gaps.len() * 95 / 100], gaps[gaps.len() - 1]));
            }
        });
    }

    if env("SPIKE_FOCUS").is_some() || env("SPIKE_SELFTEST").is_some() {
        app.invoke_focus_field();
    }
    if let Some(path) = env("SPIKE_SELFTEST") {
        let weak = app.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(600), move || {
            std::fs::write(path, selftest(&weak.unwrap())).unwrap();
        });
    }
    app.run().unwrap();
}

/// Drives the field through the same event entry point the winit backend uses.
fn selftest(app: &App) -> String {
    let mut out = String::new();
    let press = |k: SharedString| {
        app.window().dispatch_event(WindowEvent::KeyPressed { text: k.clone() });
        app.window().dispatch_event(WindowEvent::KeyReleased { text: k });
    };
    let mut show = |what: &str| {
        let (t, a, c) = (app.get_field_text(), app.get_field_anchor(), app.get_field_cursor());
        writeln!(out, "{what:<18} anchor={a:<3} cursor={c:<3} {t}").unwrap();
    };
    app.invoke_select_field(0, 0);
    show("start");
    for (name, k) in [("Left", Key::LeftArrow), ("Left", Key::LeftArrow), ("Right", Key::RightArrow), ("End", Key::End), ("Left at end", Key::LeftArrow), ("Backspace", Key::Backspace), ("Home", Key::Home), ("Delete", Key::Delete)] {
        press(k.into());
        show(name);
    }
    for ch in ["ש", "ל", "7", "x", " "] {
        press(ch.into());
        show(&format!("type {ch}"));
    }
    app.window().dispatch_event(WindowEvent::KeyPressed { text: Key::Shift.into() });
    for _ in 0..4 { press(Key::LeftArrow.into()) }
    app.window().dispatch_event(WindowEvent::KeyReleased { text: Key::Shift.into() });
    show("shift+Left x4");
    press("ב".into());
    show("replace by ב");
    press(Key::Home.into());
    press(Key::Backspace.into());
    show("Home, Backspace");
    press("f".into());
    show("type f first");
    app.invoke_select_field(0, 0);
    press("g".into());
    show("type g before mark");
    out
}
