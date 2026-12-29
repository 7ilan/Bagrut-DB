//! The print screen, `ui/screens/my-test-print.slint`. It works with the PDF as it was when it opened.
//!
//! Everything about printers runs on threads of its own, because one on the network can take seconds to answer. An answer
//! that comes after the user went on (`session`, `question`) is dropped.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use bagr_pdf::print::{self, Abilities, Choice, PrintError, PrintJob, Printer, Sides, Step, Trouble};
use bagr_pdf::{Exported, PdfFile};
use slint::platform::Key;
use slint::{ComponentHandle, Model, SharedString, VecModel};

use super::{files, output, sync, with};
use crate::app::{App, on_ui};
use crate::pictures::{Subject, Ticket};
use crate::words::num;
use crate::{PrintPage, PrintView, PrinterState, frame};

#[derive(Default)]
pub struct Print {
    open: bool,
    session: u64,
    exported: Option<Arc<Exported>>,
    title: String,
    printers: Vec<Printer>,
    printer: usize,
    /// Counts the times that a printer was asked what it can do.
    question: u64,
    /// `None` while it is being asked.
    abilities: Option<Abilities>,
    /// Is kept while the program runs, with the printer's name.
    choice: Option<Choice>,
    last: Option<(String, Abilities, Choice)>,
    /// 0 = not a number that is allowed.
    copies: u32,
    what: i32,
    some: bool,
    range: String,
    /// Those of the exported file that are shown, `None` = an empty back.
    shown: Vec<Option<usize>>,
    /// Of the rows seen: page, width and gray, and the ticket until the picture is there.
    asked: HashMap<usize, (usize, u32, bool, Option<Ticket>)>,
    /// First and last row, and the width of a page.
    seen: (usize, usize, f32),
    /// A window of Windows is open.
    dialog: bool,
    /// There while pages are being sent; true = stop.
    sending: Option<Arc<AtomicBool>>,
}

const ONE_SIDE: Choice = Choice { sides: Sides::One, gray: false, copies: 1 };

pub fn wire(app: &App) {
    let ui = app.ui();
    let view = ui.global::<PrintView>();
    macro_rules! on {
        ($name:ident, |$app:ident $(, $arg:ident)*| $body:expr) => {{
            let a = app.clone();
            view.$name(move |$($arg),*| {
                let $app = &a;
                $body;
            });
        }};
    }
    on!(on_choose_printer, |app, i| ask_printer(app, i.max(0) as usize));
    on!(on_look_again, |app| look_for_printers(app));
    on!(on_set_copies, |app, text| set_copies(app, text.trim().parse().ok()));
    on!(on_step_copies, |app, by| set_copies(
        app,
        Some(with(|s| s.print.copies.saturating_add_signed(by).clamp(1, 999)))
    ));
    on!(on_choose_what, |app, what| {
        with(|s| s.print.what = what);
        show(app)
    });
    on!(on_choose_some, |app, some| {
        with(|s| s.print.some = some);
        show(app)
    });
    on!(on_set_range, |app, text| {
        with(|s| s.print.range = text.into());
        show(app)
    });
    on!(on_choose_sides, |app, i| choose(app, |c| c.sides =
        [Sides::One, Sides::LongEdge, Sides::ShortEdge][i as usize]));
    on!(on_choose_gray, |app, gray| choose(app, |c| c.gray = gray));
    on!(on_more, |app| more(app));
    on!(on_print, |app| start(app));
    on!(on_cancel, |app| cancel(app));
    on!(on_save_instead, |app| {
        close(app);
        output::save(app)
    });
    on!(on_leave_field, |app| app.ui().invoke_drop_focus());
    on!(on_seen, |app, first, last, width| {
        with(|s| s.print.seen = (first.max(0) as usize, last.max(0) as usize, width));
        draw(app)
    });
}

pub fn is_open() -> bool {
    with(|s| s.print.open)
}

/// True = used. While the screen is open, no key reaches the test under it.
pub fn on_key(app: &App, text: &SharedString) -> bool {
    let is = |k: Key| *text == SharedString::from(k);
    if is(Key::Escape) {
        cancel(app);
    } else if is(Key::Return) {
        start(app);
    } else {
        return false;
    }
    true
}

/// `make` is the work that makes the file, for another thread.
pub fn open(app: &App, title: String, make: impl FnOnce() -> Result<Exported, String> + Send + 'static) {
    let session = with(|s| {
        let old = std::mem::take(&mut s.print);
        s.print = Print {
            open: true,
            session: old.session + 1,
            question: old.question,
            last: old.last,
            title,
            copies: 1,
            ..Default::default()
        };
        s.print.session
    });
    let ui = app.ui();
    let view = ui.global::<PrintView>();
    view.set_message("".into());
    view.set_printers(Default::default());
    view.set_copies("1".into());
    view.set_range("".into());
    view.set_open(true);
    ui.invoke_drop_focus();
    show(app);
    app.spawn(make, move |app, result| {
        if with(|s| s.print.session != session || !s.print.open) {
            return;
        }
        match result.unwrap_or_else(|p| Err(p.into())) {
            Ok(file) => {
                with(|s| s.print.exported = Some(Arc::new(file)));
                show(app);
            }
            Err(e) => {
                close(app);
                output::cannot(app, &e);
            }
        }
    });
    look_for_printers(app);
}

pub fn close(app: &App) {
    with(|s| {
        let p = &mut s.print;
        p.open = false;
        p.exported = None;
        p.asked.clear();
        p.shown.clear();
        p.sending = None;
    });
    let ui = app.ui();
    let view = ui.global::<PrintView>();
    view.set_open(false);
    view.set_pages(Default::default());
    ui.invoke_drop_focus();
}

/// Of the tab: pages that are being sent go on, and the screen is there again on return.
pub fn left(app: &App) {
    if is_open() && with(|s| s.print.sending.is_none()) {
        close(app);
    }
}

/// Stops the sending, or else closes the screen. A printer that does not even react to stopping is left alone.
fn cancel(app: &App) {
    let stop = with(|s| s.print.sending.clone());
    match stop {
        Some(stop) if !stop.swap(true, Ordering::Relaxed) => say(app, "עוצרים את ההדפסה…", false),
        _ => return close(app),
    }
    app.ui().global::<PrintView>().set_stopping(true);
}

fn say(app: &App, text: &str, error: bool) {
    let ui = app.ui();
    let view = ui.global::<PrintView>();
    view.set_message(text.into());
    view.set_error(error);
}

// ---- the printers ----

/// `BAGRUT_DB_PRINTERS=none|slow|fail` shows what cannot be had on every computer.
#[cfg(feature = "harness")]
fn pretend(what: &str) -> bool {
    std::env::var("BAGRUT_DB_PRINTERS").is_ok_and(|v| v.split(',').any(|v| v == what))
}

fn look_for_printers(app: &App) {
    let session = with(|s| {
        s.print.printers.clear();
        s.print.abilities = None;
        s.print.session
    });
    let ui = app.ui();
    let view = ui.global::<PrintView>();
    view.set_printers(Default::default());
    view.set_note("".into());
    view.set_state(PrinterState::Looking);
    show(app);
    let work = || {
        #[cfg(feature = "harness")]
        if pretend("slow") {
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
        #[cfg(feature = "harness")]
        if pretend("none") {
            return Ok(Vec::new());
        }
        print::printers()
    };
    app.spawn(work, move |app, result| {
        if with(|s| s.print.session != session || !s.print.open) {
            return;
        }
        let ui = app.ui();
        let view = ui.global::<PrintView>();
        let failed = |text: &str| {
            view.set_state(PrinterState::Failed);
            view.set_trouble(true);
            view.set_note(text.into());
        };
        let list = match result {
            Ok(Ok(list)) => list,
            Ok(Err(e)) => return failed(&explain(&e)),
            Err(p) => return failed(&String::from(p)),
        };
        if list.is_empty() {
            view.set_state(PrinterState::None);
            view.set_trouble(false);
            view.set_note("לא נמצאה מדפסת במחשב הזה. אפשר לשמור את המבחן כ־PDF ולהדפיס אותו במקום אחר.".into());
            return;
        }
        let name = |p: &Printer| {
            let name = format!("\u{2068}{}\u{2069}", p.name);
            if p.is_default { format!("{name} (ברירת המחדל)").into() } else { SharedString::from(name) }
        };
        view.set_printers(VecModel::from_slice(&list.iter().map(name).collect::<Vec<_>>()));
        let chosen = with(|s| {
            let last = s.print.last.as_ref().and_then(|l| list.iter().position(|p| p.name == l.0));
            s.print.printers = list;
            last.unwrap_or(0)
        });
        ask_printer(app, chosen);
    });
}

fn note(p: &Printer) -> &'static str {
    match p.trouble {
        Some(Trouble::Offline) => "המדפסת לא מחוברת כרגע. ההדפסה תתחיל כשהיא תתחבר.",
        Some(Trouble::Paused) => "המדפסת מושהית בהגדרות של Windows. ההדפסה תתחיל כשההשהיה תבוטל.",
        Some(Trouble::NoPaper) => "נגמר הנייר במדפסת.",
        Some(Trouble::Jam) => "יש נייר תקוע במדפסת.",
        Some(Trouble::DoorOpen) => "המכסה של המדפסת פתוח.",
        Some(Trouble::NoToner) => "נגמר הדיו או הטונר במדפסת.",
        Some(Trouble::Other) => "המדפסת מדווחת על תקלה.",
        None if p.makes_pdf => "המדפסת הזאת לא מדפיסה על נייר אלא יוצרת קובץ PDF.",
        None => "",
    }
}

fn ask_printer(app: &App, index: usize) {
    let Some((printer, question)) = with(|s| {
        let p = &mut s.print;
        let printer = p.printers.get(index)?.clone();
        (p.printer, p.abilities) = (index, None);
        p.question += 1;
        Some((printer, p.question))
    }) else {
        return;
    };
    let ui = app.ui();
    let view = ui.global::<PrintView>();
    view.set_printer(index as i32);
    view.set_state(PrinterState::Checking);
    view.set_note(note(&printer).into());
    view.set_trouble(printer.trouble.is_some());
    say(app, "", false);
    show(app);
    if let Some((name, abilities, choice)) = with(|s| s.print.last.clone())
        && name == printer.name
    {
        return know_printer(app, abilities, choice);
    }
    let name = printer.name;
    let work = move || {
        #[cfg(feature = "harness")]
        if pretend("slow") {
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
        print::abilities(&name)
    };
    app.spawn(work, move |app, result| {
        if with(|s| s.print.question != question || !s.print.open) {
            return;
        }
        match result {
            Ok(Ok(abilities)) => {
                let choice = Choice { copies: 1, ..abilities.settings.choice() };
                know_printer(app, abilities, choice);
            }
            other => {
                let text = match other {
                    Ok(Err(e)) => explain(&e),
                    _ => "משהו השתבש בתוכנה. אפשר לנסות שוב.".into(),
                };
                let ui = app.ui();
                let view = ui.global::<PrintView>();
                view.set_state(PrinterState::Failed);
                view.set_trouble(true);
                view.set_note(text.into());
            }
        }
    });
}

fn know_printer(app: &App, abilities: Abilities, choice: Choice) {
    let ui = app.ui();
    let view = ui.global::<PrintView>();
    view.set_two_sided(abilities.two_sided);
    view.set_color(abilities.color);
    with(|s| (s.print.abilities, s.print.choice) = (Some(abilities), Some(choice)));
    view.set_state(PrinterState::Ready);
    show(app);
}

fn choose(app: &App, change: impl FnOnce(&mut Choice)) {
    with(|s| s.print.choice.as_mut().map(change));
    show(app);
}

/// The window of the driver, for what only this printer has.
fn more(app: &App) {
    let Some((name, abilities, choice, question)) = with(|s| {
        let p = &mut s.print;
        if p.dialog || p.sending.is_some() {
            return None;
        }
        let out = (p.printers.get(p.printer)?.name.clone(), p.abilities.clone()?, p.choice?, p.question);
        p.dialog = true;
        Some(out)
    }) else {
        return;
    };
    let choice = Choice { copies: with(|s| s.print.copies).clamp(1, abilities.copies), ..choice };
    let owner = frame::handle();
    let work = move || print::more_settings(owner, &name, &abilities, choice);
    app.spawn(work, move |app, result| {
        with(|s| s.print.dialog = false);
        if with(|s| s.print.question != question || !s.print.open) {
            return;
        }
        match result {
            Ok(Ok(Some(settings))) => {
                let now = settings.choice();
                with(|s| {
                    // Unless the driver only said what it cannot do.
                    if now.copies != choice.copies {
                        s.print.copies = now.copies;
                    }
                    s.print.choice = Some(now);
                    if let Some(a) = &mut s.print.abilities {
                        a.settings = settings;
                    }
                });
                app.ui().global::<PrintView>().set_copies(with(|s| s.print.copies).to_string().into());
                show(app);
            }
            Ok(Ok(None)) => {}
            Ok(Err(e)) => say(app, &explain(&e), true),
            Err(p) => say(app, &String::from(p), true),
        }
    });
}

/// A sentence for the user.
fn explain(e: &PrintError) -> String {
    let what = match e.at {
        Step::List => "לא הצלחנו לקבל את רשימת המדפסות".into(),
        Step::Open => "לא הצלחנו להתחבר למדפסת".into(),
        Step::Settings => "לא הצלחנו לקבל את ההגדרות של המדפסת".into(),
        Step::Start => "ההדפסה לא התחילה".into(),
        Step::Page(n) => format!("ההדפסה נכשלה בעמוד {}", num(n + 1)),
        Step::Finish => "ההדפסה לא הושלמה".into(),
    };
    // Windows says 0 when the driver gave no reason.
    if e.reason.raw_os_error() == Some(0) {
        return format!("{what}.");
    }
    let reason = e.reason.to_string();
    let reason = reason.split(" (os error").next().unwrap_or_default().trim_end_matches('.');
    format!("{what}: \u{2068}{reason}\u{2069}")
}

// ---- what is printed ----

fn set_copies(app: &App, copies: Option<u32>) {
    let copies = copies.filter(|n| (1..=999).contains(n)).unwrap_or(0);
    with(|s| s.print.copies = copies);
    let ui = app.ui();
    let view = ui.global::<PrintView>();
    if copies > 0 {
        view.set_copies(copies.to_string().into());
    }
    show(app);
}

/// `1-3,5` with pages counted from 1, as places in the list; the error is for the user and empty for an empty text.
fn parse_range(text: &str, count: usize) -> Result<Vec<usize>, String> {
    const HOW: &str = "כותבים מספרי עמודים, למשל 1-3,5";
    let text: String = text.chars().map(|c| if matches!(c, '–' | '—' | '־') { '-' } else { c }).collect();
    let text = text.split('-').map(str::trim).collect::<Vec<_>>().join("-");
    let mut out = vec![false; count];
    let mut any = false;
    for part in text.split([',', ';', ' ']).filter(|p| !p.is_empty()) {
        let one = |t: &str, open: usize| {
            if t.is_empty() { Ok(open) } else { t.parse::<usize>().map_err(|_| HOW.to_owned()) }
        };
        let (from, to) = match part.split_once('-') {
            _ if part == "-" => return Err(HOW.into()),
            Some((a, b)) => (one(a, 1)?, one(b, count)?),
            None => (one(part, 0)?, one(part, 0)?),
        };
        let (from, to) = (from.min(to), from.max(to));
        if from == 0 || to > count {
            return Err(match count {
                1 => "יש רק עמוד אחד.".into(),
                n => format!("יש רק {} עמודים.", num(n)),
            });
        }
        out[from - 1..to].fill(true);
        any = true;
    }
    if !any {
        return Err(String::new());
    }
    Ok((0..count).filter(|&i| out[i]).collect())
}

/// The pages of the file that the settings ask for, in order, each with its number among those that could be chosen.
fn chosen(p: &Print) -> Result<Vec<(usize, usize)>, String> {
    let Some(file) = &p.exported else { return Err(String::new()) };
    let from = file.layout.answers_from.unwrap_or(file.page_count());
    let all: Vec<usize> = match p.what {
        1 => (0..from).collect(),
        2 => (from..file.page_count()).collect(),
        _ => (0..file.page_count()).collect(),
    };
    let places = if p.some { parse_range(&p.range, all.len())? } else { (0..all.len()).collect() };
    Ok(places.into_iter().map(|i| (all[i], i + 1)).collect())
}

fn summary(pages: usize, copies: usize, sheets: Option<usize>) -> String {
    let pages = if pages == 1 { "עמוד אחד".into() } else { format!("{} עמודים", num(pages)) };
    let mut out = if copies > 1 { format!("{pages}, {} עותקים", num(copies)) } else { pages };
    if let Some(n) = sheets {
        out += &if n == 1 { ", על נייר אחד".into() } else { format!(", על {} ניירות", num(n)) };
    }
    out
}

/// Everything that depends on the settings.
fn show(app: &App) {
    let ui = app.ui();
    let view = ui.global::<PrintView>();
    let rows = with(|s| {
        let p = &mut s.print;
        let answers = p.exported.as_ref().and_then(|e| e.layout.answers_from);
        let chosen = chosen(p);
        let choice = p.choice.filter(|_| p.abilities.is_some()).unwrap_or(ONE_SIDE);
        let two_sided = choice.sides != Sides::One && p.abilities.as_ref().is_some_and(|a| a.two_sided);
        view.set_made(p.exported.is_some());
        view.set_has_answers(answers.is_some());
        view.set_what(p.what);
        view.set_some_pages(p.some);
        view.set_copies_wrong(p.copies == 0);
        view.set_range_wrong(
            if p.exported.is_some() { chosen.as_ref().err().cloned().unwrap_or_default() } else { String::new() }
                .into(),
        );
        view.set_sides(choice.sides as i32);
        view.set_gray(choice.gray);

        let chosen = chosen.unwrap_or_default();
        let pages: Vec<usize> = chosen.iter().map(|c| c.0).collect();
        let sides = if two_sided { choice.sides } else { Sides::One };
        p.shown = print::order(&pages, answers, sides, 1);
        let makes_pdf = p.printers.get(p.printer).is_some_and(|p| p.makes_pdf);
        let copies = p.copies.max(1) as usize;
        let sheets = p.shown.len().div_ceil(2) * copies;
        let empty = pages.is_empty();
        view.set_summary(if empty {
            "".into()
        } else {
            summary(pages.len(), copies, two_sided.then_some(sheets)).into()
        });
        view.set_can_print(!empty && p.copies > 0 && p.abilities.is_some() && p.sending.is_none() && !p.dialog);

        let page = p.exported.as_ref().map_or((595.276, 841.89), |e| e.layout.page_size);
        let paper = p.abilities.as_ref().and_then(|a| a.settings.paper).unwrap_or(page);
        let fit = print::fit(page, paper);
        view.set_paper_ratio(paper.1 / paper.0);
        view.set_page_w(page.0 * fit / paper.0);
        view.set_page_h(page.1 * fit / paper.1);
        if p.abilities.is_some()
            && !makes_pdf
            && let Some(printer) = p.printers.get(p.printer)
        {
            let small =
                format!("הנייר במדפסת קטן מ־A4, ולכן העמודים יוקטנו ל־{}.", num(format!("{:.0}%", fit * 100.0)));
            view.set_note(if fit < 1.0 && printer.trouble.is_none() { small.into() } else { note(printer).into() });
        }

        let old: HashMap<String, PrintPage> = view.get_pages().iter().map(|r| (r.caption.to_string(), r)).collect();
        (p.shown.iter())
            .map(|&page| {
                let Some(page) = page else {
                    return PrintPage { blank: true, caption: "צד ריק".into(), ..Default::default() };
                };
                let place = chosen.iter().find(|c| c.0 == page).map_or(0, |c| c.1);
                let of = if answers.is_some_and(|from| page >= from && p.what != 2) { ", תשובות" } else { "" };
                let caption = format!("עמוד {}{of}", num(place));
                // The old picture stays until the new one is there.
                let old = old.get(&caption);
                PrintPage {
                    picture: old.map(|o| o.picture.clone()).unwrap_or_default(),
                    drawn: old.is_some_and(|o| o.drawn),
                    blank: false,
                    caption: caption.into(),
                }
            })
            .collect::<Vec<_>>()
    });
    match view.get_pages().as_any().downcast_ref::<VecModel<PrintPage>>() {
        Some(model) => sync(model, rows),
        None => view.set_pages(slint::ModelRc::new(VecModel::from(rows))),
    }
    draw(app);
}

/// Asks for the pictures of the pages in view and the next ones, and lets go of the others.
fn draw(app: &App) {
    let Some((exported, shown, (first, last, width), gray)) = with(|s| {
        let p = &s.print;
        let gray = p.choice.is_some_and(|c| c.gray) && p.abilities.as_ref().is_some_and(|a| a.color);
        Some((p.exported.clone()?, p.shown.clone(), p.seen, gray))
    }) else {
        return;
    };
    let pages = app.ui().global::<PrintView>().get_pages();
    if width <= 0.0 || shown.is_empty() {
        return;
    }
    let physical = app.physical(width);
    let near = first.saturating_sub(2)..=(last + 2).min(shown.len() - 1);
    with(|s| s.print.asked.retain(|i, a| near.contains(i) && shown[*i] == Some(a.0)));
    for i in (0..pages.row_count()).filter(|i| !near.contains(i)) {
        if let Some(row) = pages.row_data(i).filter(|r| r.drawn) {
            pages.set_row_data(i, PrintPage { picture: Default::default(), drawn: false, ..row });
        }
    }
    // The newest request is served first.
    for i in near.rev() {
        let Some(page) = shown[i] else { continue };
        // The row may have lost its picture in the meantime.
        let drawn = pages.row_data(i).is_some_and(|r| r.drawn);
        let asked = |a: &(usize, u32, bool, Option<Ticket>)| {
            (a.0, a.1, a.2) == (page, physical, gray) && (drawn || a.3.is_some())
        };
        if with(|s| s.print.asked.get(&i).is_some_and(asked)) {
            continue;
        }
        let ticket = app.picture(Subject::TestPage(exported.clone(), page), physical, move |app, picture| {
            with(|s| s.print.asked.get_mut(&i).map(|a| a.3 = None));
            let pages = app.ui().global::<PrintView>().get_pages();
            if let (Ok(p), Some(row)) = (picture, pages.row_data(i)) {
                let picture = if gray { in_gray(p.image) } else { p.image };
                pages.set_row_data(i, PrintPage { picture, drawn: true, ..row });
            }
        });
        with(|s| s.print.asked.insert(i, (page, physical, gray, Some(ticket))));
    }
}

fn in_gray(image: slint::Image) -> slint::Image {
    let Some(mut pixels) = image.to_rgb8() else { return image };
    for p in pixels.make_mut_slice() {
        let v = print::luma([p.r, p.g, p.b, 255]);
        (p.r, p.g, p.b) = (v, v, v);
    }
    slint::Image::from_rgb8(pixels)
}

// ---- printing ----

fn start(app: &App) {
    let ui = app.ui();
    if !ui.global::<PrintView>().get_can_print() {
        return;
    }
    let (title, makes_pdf) = with(|s| {
        let p = &s.print;
        (p.title.clone(), p.printers.get(p.printer).is_some_and(|p| p.makes_pdf))
    });
    if !makes_pdf {
        return send(app, None);
    }
    // A script cannot answer that window, and must not.
    #[cfg(feature = "harness")]
    if let Some(path) = std::env::var_os("BAGRUT_DB_PRINT_TO") {
        return send(app, Some(path.into()));
    }
    // Else Windows asks for the name in a window that may open behind this one.
    let session = with(|s| {
        s.print.dialog = true;
        s.print.session
    });
    let dir = app.settings().export_dir.clone().filter(|d| d.is_dir());
    let name = files::free_name(dir.as_deref(), &title);
    let owner = frame::handle();
    app.spawn(
        move || files::ask_where(owner, dir.as_deref(), &name),
        move |app, answer| {
            if with(|s| s.print.session != session || !s.print.open) {
                return;
            }
            with(|s| s.print.dialog = false);
            match answer.unwrap_or_else(|p| Err(p.into())) {
                Ok(Some(path)) => send(app, Some(path)),
                Ok(None) => {}
                Err(e) => say(app, &e, true),
            }
        },
    );
}

/// After the last page the file is written by another program.
fn wait_for(file: &std::path::Path) {
    for _ in 0..50 {
        if PdfFile::open(file).is_ok_and(|f| f.page_count() > 0) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

fn send(app: &App, target: Option<PathBuf>) {
    let stop = Arc::new(AtomicBool::new(false));
    let Some((session, file, title, printer, abilities, choice, pages)) = with(|s| {
        let p = &mut s.print;
        let pages: Vec<usize> = chosen(p).ok()?.into_iter().map(|c| c.0).collect();
        let printer = p.printers.get(p.printer)?.clone();
        let (abilities, choice) = (p.abilities.clone()?, Choice { copies: p.copies, ..p.choice? });
        p.sending = Some(stop.clone());
        p.last = Some((printer.name.clone(), abilities.clone(), Choice { copies: 1, ..choice }));
        Some((p.session, p.exported.clone()?, p.title.clone(), printer, abilities, choice, pages))
    }) else {
        return;
    };
    let ui = app.ui();
    let view = ui.global::<PrintView>();
    view.set_sending(true);
    view.set_stopping(false);
    view.set_sent(0.0);
    ui.invoke_drop_focus();
    say(app, "מתחברים למדפסת…", false);
    let (output, name) = (target.clone(), printer.name.clone());
    let count = pages.len();
    let work = move || {
        #[cfg(feature = "harness")]
        {
            // A script never prints on paper.
            let refused = |at| Err(PrintError { at, reason: std::io::Error::other("asked for by the script") });
            if pretend("fail") {
                return refused(Step::Page(2));
            }
            if output.is_none() {
                return refused(Step::Start);
            }
        }
        let job = PrintJob::new(&name, &abilities, choice, &pages, file.layout.answers_from)?;
        let all = job.len();
        let mut told = None;
        let done = job.run(file.pdf(), &title, output.as_deref(), &mut |done| {
            if told.replace(done) != Some(done) && done < all {
                on_ui(move |app| progress(app, session, done, all));
            }
            !stop.load(Ordering::Relaxed)
        })?;
        if let (true, Some(file)) = (done, &output) {
            wait_for(file);
        }
        Ok(done)
    };
    app.spawn(work, move |app, result| {
        if with(|s| s.print.session != session || !s.print.open) {
            return;
        }
        with(|s| s.print.sending = None);
        let ui = app.ui();
        let view = ui.global::<PrintView>();
        view.set_sending(false);
        view.set_stopping(false);
        match result {
            Ok(Ok(true)) => {
                close(app);
                match target {
                    Some(path) => output::saved(app, path),
                    None => output::printed(app, &printer.name, count, choice.copies as usize),
                }
                return;
            }
            Ok(Ok(false)) => say(app, "ההדפסה נעצרה.", false),
            Ok(Err(e)) => say(app, &explain(&e), true),
            Err(p) => say(app, &String::from(p), true),
        }
        show(app);
    });
}

/// The window is gone and the program is about to end: what is on its way to the printer gets there first, so that no half
/// of a test comes out. A printer that does not react is given up in the end.
pub fn finish() {
    let Some(stop) = with(|s| s.print.sending.take()) else { return };
    // The thread that prints holds the other one until it is done.
    let printing = |most: Duration| {
        let start = Instant::now();
        while Arc::strong_count(&stop) > 1 && start.elapsed() < most {
            std::thread::sleep(Duration::from_millis(50));
        }
        Arc::strong_count(&stop) > 1
    };
    if printing(Duration::from_secs(60)) {
        stop.store(true, Ordering::Relaxed);
        printing(Duration::from_secs(5));
    }
}

fn progress(app: &App, session: u64, done: usize, all: usize) {
    let going = with(|s| {
        let stopped = s.print.sending.as_ref().is_none_or(|stop| stop.load(Ordering::Relaxed));
        s.print.session == session && !stopped
    });
    if going {
        app.ui().global::<PrintView>().set_sent(done as f32 / all as f32);
        say(app, &format!("שולחים למדפסת עמוד {} מתוך {}", num(done + 1), num(all)), false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        let of = |t| parse_range(t, 6);
        assert_eq!(of("1-3,5").unwrap(), [0, 1, 2, 4]);
        assert_eq!(of(" 5 , 1 – 2 ").unwrap(), [0, 1, 4]);
        assert_eq!(of("3־1 6").unwrap(), [0, 1, 2, 5]);
        assert_eq!(of("5-").unwrap(), [4, 5]);
        assert_eq!(of("-2").unwrap(), [0, 1]);
        assert_eq!(of("2,2,1-2").unwrap(), [0, 1]);
        assert_eq!(of("  ").unwrap_err(), "");
        for wrong in ["א", "-", "1-2-3", "1.5", "99999999999999999999999"] {
            assert!(of(wrong).unwrap_err().contains("למשל"), "{wrong}");
        }
        for wrong in ["0", "7", "2-9"] {
            assert!(of(wrong).unwrap_err().contains("יש רק"), "{wrong}");
        }
    }

    #[test]
    fn what_comes_out() {
        let plain = |s: String| s.replace(['\u{2066}', '\u{2069}'], "");
        assert_eq!(plain(summary(1, 1, None)), "עמוד אחד");
        assert_eq!(plain(summary(4, 30, Some(60))), "4 עמודים, 30 עותקים, על 60 ניירות");
        assert_eq!(plain(summary(2, 1, Some(1))), "2 עמודים, על נייר אחד");
    }

    #[test]
    fn errors_are_sentences() {
        let e = PrintError { at: Step::Page(1), reason: std::io::Error::from_raw_os_error(5) };
        let text = explain(&e);
        assert!(text.starts_with("ההדפסה נכשלה בעמוד") && !text.contains("os error"), "{text}");
        let e = PrintError { at: Step::Start, reason: std::io::Error::from_raw_os_error(0) };
        assert_eq!(explain(&e), "ההדפסה לא התחילה.");
    }
}
