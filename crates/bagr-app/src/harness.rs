//! Drives the running app from a text file, see "Testing" in README.md. Everything is sent inside this process, so the
//! user's mouse, keyboard, clipboard and other windows are never involved.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use bagr_core::state::{Settings, Theme as Choice};
use i_slint_backend_testing::{ElementHandle, ElementQuery};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, SharedString, Timer};

use crate::app::App;
use crate::tabs::Content;
use crate::{clipboard, frame, theme};

const HELP: &str = "wait MS | theme light|dark | size W H | open EXAM_ID | bg EXAM_ID | tab N | settings | changelog | close-tab | \
search TEXT | click ID | middle-click ID | double-click ID | hover ID | click-at X Y | drag X1 Y1 X2 Y2 | scroll ID DY | \
type TEXT | key ctrl+shift+Left | clip TEXT | expect ID TEXT | expect-clip TEXT | gone ID | hit X Y CODE | nc-click CODE | \
frame-time COMMAND | frames MS COMMAND | panic N | panic-export N | place | smallest | ids [PART] | stats | shot FILE.png | press X Y | move X Y | release X Y | add QUESTION_ID | \
export FILE.pdf | latency | dialog ok|cancel | text-size PERCENT | zoom PERCENT|fit | ctrl-wheel X Y NOTCHES | paint-time table|zoom | view | archive FILE.json | quit";

/// The start and the end of every frame since a command, for `frames`.
struct Watch {
    from: Instant,
    handled: Duration,
    started: Option<Instant>,
    drawn: Vec<(Instant, Instant)>,
}

impl Watch {
    fn report(&self) -> String {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        let list = |v: Vec<f64>| v.iter().map(|t| format!("{t:.0}")).collect::<Vec<_>>().join(" ");
        let draw: Vec<f64> = self.drawn.iter().map(|(a, b)| ms(*b - *a)).collect();
        let gaps = self.drawn.windows(2).map(|w| ms(w[1].0 - w[0].0)).collect();
        format!(
            "handled {:.1} ms, first frame ready after {:.1}, {} frames, worst {:.1}, all done after {:.1}\n       draw {}\n       apart {}",
            ms(self.handled),
            self.drawn.first().map_or(0.0, |f| ms(f.1 - self.from)),
            draw.len(),
            draw.iter().copied().fold(0.0, f64::max),
            self.drawn.last().map_or(0.0, |f| ms(f.1 - self.from)),
            list(draw),
            list(gaps),
        )
    }
}

thread_local!(static WATCH: std::cell::RefCell<Option<Watch>> = const { std::cell::RefCell::new(None) });
thread_local!(static ASKED: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) });

/// Prints how long it took from the input to the end of the next frame, for `frame-time`.
fn watch_frames(app: &App) {
    let notifier = |state: slint::RenderingState, _: &slint::GraphicsAPI| {
        WATCH.with_borrow_mut(|w| match (w, &state) {
            (Some(w), slint::RenderingState::BeforeRendering) => w.started = Some(Instant::now()),
            (Some(w), slint::RenderingState::AfterRendering) => {
                w.drawn.extend(w.started.take().map(|from| (from, Instant::now())));
            }
            _ => {}
        });
        if !matches!(state, slint::RenderingState::AfterRendering) {
            return;
        }
        if let Some(asked) = ASKED.take() {
            println!("drawn after {:.1} ms", asked.elapsed().as_secs_f64() * 1000.0);
        }
    };
    if let Err(e) = app.ui().window().set_rendering_notifier(notifier) {
        println!("frame-time cannot see frames: {e}");
    }
}

pub fn start(app: &App) {
    let Ok(file) = std::env::var("BAGRUT_DB_SCRIPT") else { return };
    if std::env::var_os("BAGRUT_DB_STATE").is_none() {
        eprintln!("a script needs BAGRUT_DB_STATE, so that it never changes the user's own work");
        std::process::exit(2);
    }
    clipboard::use_fake();
    watch_frames(app);
    frame::probe::send_to_back();
    let text = std::fs::read_to_string(&file).unwrap_or_else(|e| {
        eprintln!("{file}: {e}");
        std::process::exit(2);
    });
    let lines = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(Into::into).collect();
    app.ui().window().dispatch_event(WindowEvent::WindowActiveChanged(true));
    next(app.clone(), lines, 0);
}

fn next(app: App, mut lines: VecDeque<String>, failed: u32) {
    if !app.is_ready() {
        Timer::single_shot(Duration::from_millis(10), move || next(app, lines, failed));
        return;
    }
    if let Some(w) = WATCH.take() {
        println!("       {}", w.report());
    }
    let Some(line) = lines.pop_front() else { return finish(app, failed) };
    if line == "quit" {
        return finish(app, failed);
    }
    let (command, rest) = line.split_once(' ').unwrap_or((&line, ""));
    let (wait, failed) = match run(&app, command, rest.trim()) {
        Ok(wait) => (wait, failed),
        Err(e) => {
            println!("FAILED {line}\n       {e}");
            (30, failed + 1)
        }
    };
    Timer::single_shot(Duration::from_millis(wait), move || next(app, lines, failed));
}

fn finish(app: App, failed: u32) {
    println!("{}", if failed == 0 { "ok".into() } else { format!("{failed} failed") });
    if failed == 0 {
        let _ = app.ui().hide();
    } else {
        app.finish();
        std::process::exit(1);
    }
}

fn visible(app: &App) -> Vec<ElementHandle> {
    let has_id = |e: &ElementHandle| e.accessible_id().is_some_and(|id| !id.is_empty());
    let shown = |e: &ElementHandle| e.size().width > 0.0 && e.computed_opacity() > 0.0;
    let mut seen = std::collections::HashSet::new();
    let all = ElementQuery::from_root(&app.ui()).match_descendants().match_predicate(has_id).find_all();
    // An element comes once for each component that it is the root of.
    all.into_iter().filter(shown).filter(|e| seen.insert(describe(e))).collect()
}

fn find(app: &App, id: &str) -> Result<ElementHandle, String> {
    let e = visible(app).into_iter().find(|e| e.accessible_id().as_deref() == Some(id));
    e.ok_or_else(|| "no such element on screen".into())
}

/// Without the invisible direction marks.
fn plain(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, '\u{200e}' | '\u{200f}' | '\u{2060}' | '\u{2066}'..='\u{2069}')).collect()
}

fn describe(e: &ElementHandle) -> String {
    let (at, size) = (e.absolute_position(), e.size());
    let mut s = format!(
        "{}  [{:.0} {:.0} {:.0}x{:.0}]  {}",
        e.accessible_id().unwrap_or_default(),
        at.x,
        at.y,
        size.width,
        size.height,
        plain(&e.accessible_label().unwrap_or_default())
    );
    if let Some(v) = e.accessible_value().filter(|v| !v.is_empty()) {
        s += &format!(" = {}", plain(&v));
    }
    if e.accessible_checked() == Some(true) {
        s += " (checked)";
    }
    s
}

fn numbers<const N: usize>(s: &str) -> Result<[f32; N], String> {
    let v: Vec<f32> = s.split_whitespace().filter_map(|w| w.parse().ok()).collect();
    v.try_into().map_err(|_| format!("{N} numbers expected"))
}

fn send(app: &App, event: WindowEvent) {
    app.ui().window().dispatch_event(event);
}

fn mouse(app: &App, at: LogicalPosition, button: PointerEventButton, times: u32) {
    send(app, WindowEvent::PointerMoved { position: at });
    for _ in 0..times {
        send(app, WindowEvent::PointerPressed { position: at, button });
        send(app, WindowEvent::PointerReleased { position: at, button });
    }
}

fn centre(e: &ElementHandle) -> LogicalPosition {
    let (at, size) = (e.absolute_position(), e.size());
    LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0)
}

fn press(app: &App, text: impl Into<SharedString>) {
    let text = text.into();
    send(app, WindowEvent::KeyPressed { text: text.clone() });
    send(app, WindowEvent::KeyReleased { text });
}

fn key(app: &App, chord: &str) -> Result<(), String> {
    let (mods, name) = chord.rsplit_once('+').map_or(("", chord), |(m, n)| (m, n));
    let mut held = Vec::new();
    for m in mods.split('+').filter(|m| !m.is_empty()) {
        held.push(SharedString::from(match m {
            "ctrl" => Key::Control,
            "shift" => Key::Shift,
            "alt" => Key::Alt,
            _ => return Err("ctrl, shift or alt expected".into()),
        }));
    }
    let shift = mods.contains("shift");
    let text: SharedString = match name {
        "Left" => Key::LeftArrow.into(),
        "Right" => Key::RightArrow.into(),
        "Up" => Key::UpArrow.into(),
        "Down" => Key::DownArrow.into(),
        "Home" => Key::Home.into(),
        "End" => Key::End.into(),
        "PageUp" => Key::PageUp.into(),
        "PageDown" => Key::PageDown.into(),
        "Enter" => Key::Return.into(),
        "Escape" => Key::Escape.into(),
        "Tab" if shift => Key::Backtab.into(),
        "Tab" => Key::Tab.into(),
        "Space" => " ".into(),
        "Backspace" => Key::Backspace.into(),
        "Delete" => Key::Delete.into(),
        one if one.chars().count() == 1 => one.into(),
        _ => return Err("unknown key".into()),
    };
    for m in &held {
        send(app, WindowEvent::KeyPressed { text: m.clone() });
    }
    press(app, text);
    for m in held.into_iter().rev() {
        send(app, WindowEvent::KeyReleased { text: m });
    }
    Ok(())
}

/// Returns how long to wait before the next command, in milliseconds.
fn run(app: &App, command: &str, rest: &str) -> Result<u64, String> {
    let (first, tail) = rest.split_once(' ').unwrap_or((rest, ""));
    let exam = || app.library().catalog().exam_by_id(rest).ok_or("no such exam");
    let compare = |found: &str, wanted: &str| {
        if plain(found) == wanted || (!wanted.is_empty() && plain(found).contains(wanted)) {
            Ok(30)
        } else {
            Err(format!("found: {}", plain(found)))
        }
    };
    Ok(match command {
        "wait" => rest.parse().map_err(|_| "milliseconds expected")?,
        "theme" => {
            theme::choose(app, if rest == "dark" { Choice::Dark } else { Choice::Light });
            250
        }
        "text-size" => {
            let at = Settings::TEXT_SIZES.iter().position(|s| s.to_string() == rest);
            theme::choose_text_size(app, at.ok_or("no such text size")?);
            250
        }
        // The table, as its buttons do it, or at any percentage.
        "zoom" => {
            let percent = if rest == "fit" { None } else { Some(rest.parse::<f32>().map_err(|_| "percent or fit")?) };
            crate::screens::table::set_zoom(app, percent.map(|p| p / 100.0));
            250
        }
        "ctrl-wheel" => {
            let [x, y, notches] = numbers(rest)?;
            frame::probe::ctrl_wheel(x, y, notches);
            30
        }
        // Milliseconds to lay out and draw the table, on average, while it scrolls by a part of a row or zooms a little.
        "paint-time" => {
            let ui = app.ui();
            let view = ui.global::<crate::TableView>();
            let mut times = Vec::new();
            for i in 0..40 {
                let asked = Instant::now();
                if first == "zoom" {
                    crate::screens::table::set_zoom(
                        app,
                        Some(view.get_zoom() * if i < 20 { 1.01 } else { 1.0 / 1.01 }),
                    );
                } else {
                    view.set_offset(37.0 * (i + 1) as f32);
                }
                app.ui().window().take_snapshot().map_err(|e| e.to_string())?;
                times.push(asked.elapsed().as_secs_f32() * 1000.0);
            }
            times.sort_by(f32::total_cmp);
            println!("paint-time {first}: median {:.1} ms, worst {:.1} ms", times[20], times[39]);
            100
        }
        // Another archive while the program runs, in the format of BAGRUT_DB_BUNDLE.
        "archive" => {
            let text = std::fs::read_to_string(rest).map_err(|e| e.to_string())?;
            app.swap_archive(serde_json::from_str(&text).map_err(|e| e.to_string())?);
            100
        }
        // Zoom and scroll of the table.
        "view" => {
            println!("{}", crate::screens::table::describe_view(app));
            0
        }
        "size" => {
            let [w, h] = numbers(rest)?;
            frame::probe::set_client_size(w, h);
            200
        }
        "open" | "bg" => {
            let exam = exam()?;
            app.open_exam(exam, command == "bg");
            250
        }
        "tab" => {
            app.activate(rest.parse().map_err(|_| "tab id expected")?);
            250
        }
        "settings" => {
            app.show(Content::Settings, false);
            250
        }
        "changelog" => {
            app.show(Content::Changelog, false);
            250
        }
        "close-tab" => {
            let id = app.tabs().active().id;
            app.close_tab(id);
            250
        }
        "search" => {
            app.edit_filter(|f| f.text = rest.into());
            60
        }
        "backup" | "restore" => {
            use crate::screens::settings::{restore_backup, write_backup};
            if command == "backup" { write_backup(app, rest.into()) } else { restore_backup(app, rest.into()) }
            1200
        }
        // The same for an own answer: the question, then the files.
        "add-answer" => {
            let (id, paths) = rest.split_once(' ').ok_or("question and file expected")?;
            crate::screens::exam::attach_answer(app, id, paths.split('|').map(Into::into).collect());
            1500
        }
        // As after the dialog for choosing a file.
        "add-own" => {
            crate::screens::own::open_files(app, rest.split('|').map(Into::into).collect());
            2500
        }
        "click" | "middle-click" | "double-click" => {
            let at = centre(&find(app, rest)?);
            let button = if command == "middle-click" { PointerEventButton::Middle } else { PointerEventButton::Left };
            mouse(app, at, button, if command == "double-click" { 2 } else { 1 });
            120
        }
        "hover" => {
            send(app, WindowEvent::PointerMoved { position: centre(&find(app, rest)?) });
            150
        }
        "click-at" => {
            let [x, y] = numbers(rest)?;
            mouse(app, LogicalPosition::new(x, y), PointerEventButton::Left, 1);
            120
        }
        "drag" => {
            let [x1, y1, x2, y2] = numbers(rest)?;
            let button = PointerEventButton::Left;
            let at = |t: f32| LogicalPosition::new(x1 + (x2 - x1) * t, y1 + (y2 - y1) * t);
            send(app, WindowEvent::PointerMoved { position: at(0.0) });
            send(app, WindowEvent::PointerPressed { position: at(0.0), button });
            for step in 1..=8 {
                send(app, WindowEvent::PointerMoved { position: at(step as f32 / 8.0) });
            }
            send(app, WindowEvent::PointerReleased { position: at(1.0), button });
            120
        }
        // A drag in steps, to look at it in between.
        "press" | "move" | "release" => {
            let [x, y] = numbers(rest)?;
            let (position, button) = (LogicalPosition::new(x, y), PointerEventButton::Left);
            match command {
                "press" => send(app, WindowEvent::PointerPressed { position, button }),
                "move" => send(app, WindowEvent::PointerMoved { position }),
                _ => send(app, WindowEvent::PointerReleased { position, button }),
            }
            30
        }
        "add" => {
            let q = app.library().catalog().question_by_id(rest).ok_or("no such question")?;
            app.add_to_test(q);
            30
        }
        // As after the save dialog; the message on the screen says how it went.
        "export" => {
            crate::screens::my_test::save_to(app, rest.into());
            700
        }
        // From the last change of the test to its pages on the screen.
        "latency" => {
            let took = crate::screens::my_test::last_update().ok_or("the pages were not changed yet")?;
            println!("preview {:.0} ms, {} pages", took.as_secs_f32() * 1000.0, crate::screens::my_test::pages());
            0
        }
        "dialog" => {
            frame::probe::answer_dialog(rest == "ok")?;
            700
        }
        "scroll" => {
            let position = centre(&find(app, first)?);
            let delta_y = tail.parse().map_err(|_| "a distance expected")?;
            send(app, WindowEvent::PointerScrolled { position, delta_x: 0.0, delta_y });
            250
        }
        "type" => {
            for c in rest.replace("\\n", "\n").replace("\\s", " ").chars() {
                press(app, c);
            }
            60
        }
        "key" => {
            key(app, rest)?;
            60
        }
        "clip" => {
            clipboard::set(&rest.replace("\\n", "\n"));
            0
        }
        "expect-clip" => compare(&clipboard::get().unwrap_or_default().replace('\n', "\\n"), rest)?,
        "expect" => {
            let e = find(app, first)?;
            let value = e.accessible_value().filter(|v| !v.is_empty());
            let text = value.or_else(|| e.accessible_label()).unwrap_or_default();
            let checked = if e.accessible_checked() == Some(true) { " (checked)" } else { "" };
            compare(&format!("{}{checked}", text.replace('\n', "\\n")), tail)?
        }
        // The value to the letter: an empty field, or no more than this.
        "exact" => {
            let found = plain(&find(app, first)?.accessible_value().unwrap_or_default()).replace('\n', "\\n");
            if found != tail {
                return Err(format!("found: {found}"));
            }
            30
        }
        "gone" => match find(app, rest) {
            Ok(e) => return Err(format!("still there: {}", describe(&e))),
            Err(_) => 0,
        },
        // 1 client, 2 caption, 9 maximise button, 12 top edge.
        "hit" => {
            let [x, y, code] = numbers(rest)?;
            let found = frame::probe::hit_test(x, y);
            if found != code as isize {
                return Err(format!("found: {found}"));
            }
            0
        }
        "nc-click" => {
            frame::probe::nc_click(rest.parse().map_err(|_| "code expected")?);
            400
        }
        // The time from an input to the frame that shows it.
        "frame-time" => {
            let asked = Instant::now();
            let wait = run(app, first, tail)?;
            println!("handled in {:.1} ms", asked.elapsed().as_secs_f64() * 1000.0);
            ASKED.set(Some(asked));
            app.ui().window().request_redraw();
            wait.max(100)
        }
        // Every frame that a command causes within so many milliseconds. "draw" is the time on the processor, "apart"
        // the time from one frame to the next as it reaches the screen.
        "frames" => {
            let wait = first.parse().map_err(|_| "milliseconds expected")?;
            let (command, rest) = tail.split_once(' ').unwrap_or((tail, ""));
            println!("frames {tail}");
            let from = Instant::now();
            WATCH.set(Some(Watch { from, handled: Duration::ZERO, started: None, drawn: Vec::new() }));
            run(app, command, rest)?;
            WATCH.with_borrow_mut(|w| w.iter_mut().for_each(|w| w.handled = from.elapsed()));
            wait
        }
        // The next pictures that are drawn fail with a panic.
        "panic" => {
            let n = rest.parse().map_err(|_| "how many expected")?;
            crate::pictures::PANICS.store(n, std::sync::atomic::Ordering::Relaxed);
            0
        }
        // The next exports, of the preview or to a file, fail with a panic.
        "panic-export" => {
            let n = rest.parse().map_err(|_| "how many expected")?;
            crate::screens::my_test::PANICS.store(n, std::sync::atomic::Ordering::Relaxed);
            0
        }
        "smallest" => {
            println!("{:?}", frame::probe::smallest());
            0
        }
        "place" => {
            println!("{:?}", frame::place());
            0
        }
        "ids" => {
            for e in visible(app) {
                let line = describe(&e);
                if line.contains(rest) {
                    println!("{line}");
                }
            }
            0
        }
        "stats" => {
            println!(
                "tabs {}, pictures waiting {}, cached {} KB, test {} items",
                app.tabs().open().len(),
                app.pictures().waiting(),
                app.pictures().cached_bytes() / 1024,
                app.test().sheet().items.len()
            );
            0
        }
        "shot" => {
            shot(app, rest)?;
            0
        }
        _ => return Err(HELP.into()),
    })
}

fn shot(app: &App, file: &str) -> Result<(), String> {
    let picture = app.ui().window().take_snapshot().map_err(|e| e.to_string())?;
    let out = std::fs::File::create(file).map_err(|e| e.to_string())?;
    let mut png = png::Encoder::new(std::io::BufWriter::new(out), picture.width(), picture.height());
    png.set_color(png::ColorType::Rgba);
    png.set_compression(png::Compression::Fast);
    let mut writer = png.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(picture.as_bytes()).map_err(|e| e.to_string())
}
