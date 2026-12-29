//! Adding an exam of the user's own, `ui/screens/own.slint`: choosing the PDF, the boxes around its questions, saving.
//!
//! `bagr-cut` looks for the questions; what it does not find, or finds wrongly, the user draws. `own/boxes.rs` has
//! everything about the boxes that needs no window.

mod boxes;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use bagr_core::catalog::ExamIx;
use bagr_core::clock::{Date, now};
use bagr_core::data::{QuestionFile, TagEntry, Taxonomy};
use bagr_core::download::hash_of;
use bagr_core::geom::Segment;
use bagr_core::own::{OwnExam, OwnExams, OwnQuestion, is_own};
use bagr_core::watch::paper_of;
use bagr_pdf::{Bitmap, PdfFile};
use slint::platform::Key;
use slint::{ComponentHandle, Image, Model, Rgb8Pixel, SharedPixelBuffer, SharedString, VecModel};

use super::my_test::files;
use crate::app::{App, Event};
use crate::tabs::{Content, TABLE, TabId};
use crate::words::{num, questions};
use crate::{OwnBox, OwnCursor, OwnPage, OwnRow, OwnView, frame};
use boxes::{Boxes, Ink, Reach};

const MAX_BYTES: u64 = 80 << 20;
const MAX_PAGES: usize = 60;
/// How near to an edge the mouse takes hold of it, in pixels of the page on the screen.
const REACH: f32 = 8.0;
/// Pages further away than this give their pictures back.
const KEEP: usize = 4;
/// Pages drawn at the same time.
const AT_ONCE: usize = 2;
/// In the order of the buttons.
const UNITS: [u8; 4] = [0, 5, 4, 3];

/// What was read from a file.
struct Read {
    bytes: Arc<Vec<u8>>,
    file: PdfFile,
    sizes: Vec<(f32, f32)>,
    sha256: String,
    code: String,
    year: Option<u16>,
    /// Empty = not found.
    found: Vec<Vec<Segment>>,
}

#[derive(Default)]
struct State {
    open: bool,
    /// The tab it was opened in. In another one it waits, out of sight.
    tab: TabId,
    /// Counts the times that the screen was opened; what comes back late is dropped.
    session: u64,
    dialog: bool,
    read: Option<Read>,
    /// The exam that is being changed. `None` = a new one.
    old: Option<OwnExam>,
    name: String,
    units: u8,
    boxes: Boxes,
    saving: bool,
    pages: Rc<VecModel<OwnPage>>,
    shown: Rc<VecModel<OwnBox>>,
    rows: Rc<VecModel<OwnRow>>,
    inks: HashMap<usize, Ink>,
    /// Pages with a picture, and those being drawn, with their width.
    drawn: HashMap<usize, u32>,
    drawing: HashSet<usize>,
    /// First and last page on show, and the width of a page in pixels of the screen.
    seen: (usize, usize, u32),
    /// Width of a page as Slint counts it.
    width: f32,
    /// Shall be opened once the archive has been read again.
    then: Option<String>,
}

thread_local!(static STATE: RefCell<State> = RefCell::default());

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    STATE.with_borrow_mut(f)
}

pub fn wire(app: &App) {
    let ui = app.ui();
    let view = ui.global::<OwnView>();
    with(|s| {
        view.set_pages(s.pages.clone().into());
        view.set_boxes(s.shown.clone().into());
        view.set_rows(s.rows.clone().into());
    });
    macro_rules! on {
        ($name:ident, |$app:ident $(, $arg:ident)*| $body:expr) => {{
            let a = app.clone();
            view.$name(move |$($arg),*| {
                let $app = &a;
                $body;
            });
        }};
    }
    on!(on_set_name, |app, text| {
        with(|s| s.name = text.into());
        app.ui().global::<OwnView>().set_message("".into())
    });
    on!(on_set_units, |_app, i| with(|s| s.units = UNITS[i.clamp(0, 3) as usize]));
    on!(on_leave_field, |app| app.ui().invoke_drop_focus());
    on!(on_press, |app, page, x, y| {
        app.ui().invoke_drop_focus();
        with(|s| {
            let Some((page, at, reach)) = s.place(page, x, y) else { return };
            s.boxes.press(page, at, reach)
        });
        show(app)
    });
    on!(on_drag, |app, page, x, y| {
        let changed = with(|s| {
            let Some((page, at, reach)) = s.place(page, x, y) else { return false };
            let size = s.size(page as usize);
            s.boxes.drag(page, at, reach, size)
        });
        if changed {
            show(app)
        }
    });
    on!(on_release, |app| {
        with(|s| {
            let State { boxes, inks, .. } = s;
            boxes.release(|page| inks.get(&(page as usize)))
        });
        show(app)
    });
    on!(on_hover, |app, page, x, y| hover(app, page, x, y));
    on!(on_select, |app, row| select(app, row.max(0) as usize));
    on!(on_join_or_part, |app| edit(app, Boxes::join_or_part));
    on!(on_shift, |app, by| edit(app, |b| b.shift(by)));
    on!(on_remove, |app| edit(app, Boxes::remove));
    on!(on_undo, |app| edit(app, Boxes::undo));
    on!(on_save, |app| save(app));
    on!(on_cancel, |app| close(app));
    on!(on_seen, |app, offset, height, width| {
        let pixels = app.physical(width);
        with(|s| {
            s.width = width.max(1.0);
            let mut top = 20.0;
            let (mut first, mut last) = (usize::MAX, 0);
            for (i, p) in s.pages.iter().enumerate() {
                let bottom = top + p.ratio * width;
                if bottom >= offset && top <= offset + height {
                    (first, last) = (first.min(i), i);
                }
                top = bottom + 24.0;
            }
            s.seen = (first.min(last), last, pixels);
        });
        draw(app)
    });
}

pub fn on_event(app: &App, event: &Event) {
    match event {
        Event::ArchiveChanged(_) => {
            let id = with(|s| s.then.take());
            let exam = id.and_then(|id| app.library().catalog().exam_by_id(&id));
            if let Some(exam) = exam {
                app.open_exam(exam, false);
            }
        }
        Event::TabActivated(id) => app.ui().global::<OwnView>().set_open(with(|s| s.open && s.tab == *id)),
        // Work that nobody could get back to.
        Event::TabClosed(id) if with(|s| s.open && !s.saving && s.tab == *id) => close(app),
        _ => {}
    }
}

pub fn is_open(app: &App) -> bool {
    app.ui().global::<OwnView>().get_open()
}

/// True = used. While the screen is open, no key reaches what is under it.
pub fn on_key(app: &App, text: &SharedString, ctrl: bool, shift: bool, alt: bool) -> bool {
    let is = |k: Key| *text == SharedString::from(k);
    if with(|s| s.saving) {
        return true;
    }
    match crate::shortcuts::latin(text) {
        Some('z') if ctrl && !shift && !alt => edit(app, Boxes::undo),
        Some('s') if ctrl && !shift && !alt => save(app),
        _ if ctrl || alt => return false,
        _ if is(Key::Delete) || is(Key::Backspace) => edit(app, Boxes::remove),
        _ if is(Key::Escape) => match with(|s| s.boxes.unselect()) {
            true => show(app),
            false => close(app),
        },
        _ => return false,
    }
    true
}

// ---- opening ----

/// Asks for a PDF and opens it.
pub fn add(app: &App) {
    if !app.is_ready() || with(|s| std::mem::replace(&mut s.dialog, true)) {
        return;
    }
    let owner = frame::handle();
    app.spawn(
        move || files::ask_which(owner),
        |app, chosen| {
            with(|s| s.dialog = false);
            match chosen {
                Ok(Ok(Some(path))) => open_file(app, path),
                Ok(Ok(None)) => {}
                Ok(Err(why)) => app.toast(why),
                Err(_) => app.toast("החלון לבחירת קובץ לא נפתח."),
            }
        },
    );
}

pub fn open_file(app: &App, path: PathBuf) {
    let name = path.file_stem().map(|n| n.to_string_lossy().trim().to_owned()).unwrap_or_default();
    begin(app, None, name, 0);
    let (session, taxonomy) = (with(|s| s.session), app.library().catalog().taxonomy().clone());
    app.spawn(
        move || read(&path, Some(&taxonomy)),
        move |app, read| {
            if with(|s| s.session != session || !s.open) {
                return;
            }
            let read = match read {
                Ok(Ok(r)) => r,
                Ok(Err(why)) => return give_up(app, why),
                Err(_) => return give_up(app, NOT_A_PDF),
            };
            // The same file again: go to what is there.
            let known = {
                let lib = app.library();
                let same = |e: &bagr_core::data::Exam| e.sha256.eq_ignore_ascii_case(&read.sha256);
                lib.catalog().exams().iter().position(same).map(|i| ExamIx(i as u32))
            };
            if let Some(exam) = known {
                give_up(app, "המבחן הזה כבר נמצא בתוכנה.");
                return app.open_exam(exam, false);
            }
            let found = read.found.len();
            with(|s| {
                s.boxes = Boxes::new(read.found.iter().map(|q| (None, q.clone())).collect());
                s.units = paper_of(&read.code).map_or(0, |(units, _)| units);
                s.read = Some(read);
            });
            let hint = match found {
                0 => "השאלות לא זוהו לבד. גוררים עם העכבר מסגרת סביב כל שאלה, בלי המספר שלה.".into(),
                n => format!(
                    "מצאנו {}. עוברים על המסגרות, ואם צריך מתקנים: גוררים קצה, או מסמנים שאלה חסרה.",
                    questions(n)
                ),
            };
            started(app, &hint);
        },
    );
}

/// The boxes of an exam that was added before.
pub fn change(app: &App, exam: ExamIx) {
    let id = app.library().catalog().exam(exam).id.clone();
    let Some(own) = app.own_exams().iter().find(|e| e.id == id).cloned() else { return };
    let Some(root) = app.root() else { return };
    begin(app, Some(own.clone()), own.name.clone(), own.units);
    let session = with(|s| s.session);
    app.spawn(
        move || read(&OwnExams::at(&root).pdf(&own.id), None),
        move |app, read| {
            if with(|s| s.session != session || !s.open) {
                return;
            }
            match read {
                Ok(Ok(r)) => with(|s| {
                    let old = s.old.as_ref().map(|o| o.questions.as_slice()).unwrap_or_default();
                    s.boxes = Boxes::new(old.iter().map(|q| (Some(q.id.clone()), q.segments.clone())).collect());
                    s.read = Some(r);
                }),
                Ok(Err(why)) => return give_up(app, why),
                Err(_) => return give_up(app, NOT_A_PDF),
            }
            started(app, "גוררים מסגרת סביב כל שאלה. מבחנים שכבר השתמשתם בהם בשאלות האלה מתעדכנים.");
        },
    );
}

/// Can be undone.
pub fn remove(app: &App, exam: ExamIx) {
    let id = app.library().catalog().exam(exam).id.clone();
    let Some(root) = app.root().filter(|_| is_own(&id)) else { return };
    let own = OwnExams::at(&root);
    if let Err(e) = own.remove(&id) {
        return app.toast(format!("המבחן לא נמחק: {e}"));
    }
    app.reload_archive();
    app.toast_with("המבחן נמחק מהתוכנה", "ביטול", move |app| match own.restore(&id) {
        Ok(()) => {
            with(|s| s.then = Some(id.clone()));
            app.reload_archive();
        }
        Err(e) => app.toast(format!("המבחן לא הוחזר: {e}")),
    });
}

fn begin(app: &App, old: Option<OwnExam>, name: String, units: u8) {
    app.ui().invoke_drop_focus();
    let again = old.is_some();
    let tab = if again { app.tabs().active().id } else { TABLE };
    if !again {
        app.activate(TABLE);
    }
    with(|s| {
        (s.open, s.tab) = (true, tab);
        s.session += 1;
        (s.old, s.name, s.units, s.read) = (old, name, units, None);
        (s.boxes, s.saving, s.seen) = (Boxes::default(), false, (0, 0, 0));
        s.inks.clear();
        s.drawn.clear();
        s.drawing.clear();
        s.pages.set_vec(Vec::new());
    });
    let ui = app.ui();
    let view = ui.global::<OwnView>();
    view.set_again(again);
    view.set_reading(true);
    view.set_saving(false);
    view.set_message("".into());
    view.set_hint("קוראים את הקובץ ומחפשים את השאלות…".into());
    view.set_wanted(-1.0);
    view.set_open(true);
    show(app);
}

fn started(app: &App, hint: &str) {
    let total = with(|s| {
        let mut above = 0.0;
        let sizes = s.read.as_ref().map(|r| r.sizes.clone()).unwrap_or_default();
        let pages = sizes.iter().map(|(w, h)| {
            let page = OwnPage { picture: Image::default(), drawn: false, ratio: h / w, above };
            above += h / w;
            page
        });
        let pages: Vec<_> = pages.collect();
        s.pages.set_vec(pages);
        above
    });
    let ui = app.ui();
    let view = ui.global::<OwnView>();
    view.set_total(total);
    view.set_hint(hint.into());
    view.set_reading(false);
    show(app);
    // Past the cover.
    let first = with(|s| {
        let piece = s.boxes.questions().first()?.pieces.first()?;
        Some(piece.page as f32 + (piece.rect[1] / s.size(piece.page as usize).1).clamp(0.0, 0.99))
    });
    // The pages appear on the screen only now, so not at once.
    if let Some(first) = first {
        let (app, session) = (app.clone(), with(|s| s.session));
        slint::Timer::single_shot(std::time::Duration::from_millis(60), move || {
            if with(|s| s.open && s.session == session) {
                app.ui().global::<OwnView>().set_wanted(first);
            }
        });
    }
}

fn give_up(app: &App, why: &str) {
    close(app);
    app.toast(why);
}

fn close(app: &App) {
    with(|s| {
        s.open = false;
        s.session += 1;
        s.read = None;
        s.boxes = Boxes::default();
        s.inks.clear();
        s.drawn.clear();
        s.pages.set_vec(Vec::new());
    });
    app.ui().global::<OwnView>().set_open(false);
    app.ui().invoke_drop_focus();
}

const NOT_A_PDF: &str = "לא הצלחנו לקרוא את הקובץ. הוא צריך להיות PDF תקין, בלי סיסמה.";

/// Reads the file and, with a taxonomy, looks for its questions.
fn read(path: &Path, look: Option<&Taxonomy>) -> Result<Read, &'static str> {
    let size = std::fs::metadata(path).map_err(|_| "הקובץ לא נמצא.")?.len();
    if size > MAX_BYTES {
        return Err("הקובץ גדול מדי. אפשר להוסיף PDF של עד 80 מגה.");
    }
    let bytes = std::fs::read(path).map_err(|_| "לא הצלחנו לפתוח את הקובץ. אולי הוא פתוח בתוכנה אחרת.")?;
    let file = PdfFile::from_bytes(bytes.clone()).map_err(|_| NOT_A_PDF)?;
    let sizes = (0..file.page_count()).map(|p| file.page_size(p).filter(|(w, h)| *w >= 20.0 && *h >= 20.0));
    let sizes: Vec<_> = sizes.collect::<Option<_>>().ok_or(NOT_A_PDF)?;
    if sizes.is_empty() {
        return Err(NOT_A_PDF);
    }
    if sizes.len() > MAX_PAGES {
        return Err("בקובץ יש יותר מ־60 עמודים. כדאי לשמור רק את העמודים של המבחן בקובץ נפרד.");
    }
    let cut = look.and_then(|taxonomy| bagr_cut::cut_whole(&bytes, "own-0", taxonomy).ok());
    let (code, year) = cut.as_ref().map(|c| (c.code.clone().unwrap_or_default(), c.year)).unwrap_or_default();
    let found = cut.map(|c| c.questions.questions.into_iter().map(|q| q.segments).collect()).unwrap_or_default();
    Ok(Read { sha256: hash_of(&bytes), bytes: Arc::new(bytes), file, sizes, code, year, found })
}

// ---- the boxes ----

impl State {
    fn size(&self, page: usize) -> (f32, f32) {
        self.read.as_ref().and_then(|r| r.sizes.get(page).copied()).unwrap_or((1.0, 1.0))
    }

    /// A place on the page in points, and how far a hand reaches there.
    fn place(&self, page: i32, x: f32, y: f32) -> Option<(u32, [f32; 2], f32)> {
        let page = u32::try_from(page).ok().filter(|_| self.open && !self.saving && self.read.is_some())?;
        let (w, h) = self.size(page as usize);
        Some((page, [x.clamp(0.0, 1.0) * w, y.clamp(0.0, 1.0) * h], REACH * w / self.width.max(1.0)))
    }
}

fn edit(app: &App, change: impl FnOnce(&mut Boxes)) {
    if with(|s| s.saving) {
        return;
    }
    with(|s| change(&mut s.boxes));
    show(app);
}

fn select(app: &App, row: usize) {
    let to = with(|s| {
        s.boxes.select(row);
        let (page, rect) = s.boxes.selected_place()?;
        let (_, h) = s.size(page as usize);
        Some(page as f32 + (rect[1] / h).clamp(0.0, 0.99))
    });
    show(app);
    if let Some(to) = to {
        app.ui().global::<OwnView>().set_wanted(to);
    }
}

fn hover(app: &App, page: i32, x: f32, y: f32) {
    let reach = with(|s| s.place(page, x, y).map(|(page, at, reach)| s.boxes.reach(page, at, reach)));
    let cursor = match reach {
        Some(Reach::Edges([l, t, r, b])) => match (l || r, t || b) {
            (true, true) if l == t => OwnCursor::CornerA,
            (true, true) => OwnCursor::CornerB,
            (true, false) => OwnCursor::Across,
            _ => OwnCursor::Down,
        },
        Some(Reach::Inside(..)) => OwnCursor::Move,
        _ => OwnCursor::Draw,
    };
    app.ui().global::<OwnView>().set_cursor(cursor);
}

/// Changes only the rows that differ.
fn sync<T: Clone + PartialEq + 'static>(model: &VecModel<T>, new: Vec<T>) {
    while model.row_count() > new.len() {
        model.remove(model.row_count() - 1);
    }
    for (i, v) in new.into_iter().enumerate() {
        match model.row_data(i) {
            None => model.push(v),
            Some(old) if old != v => model.set_row_data(i, v),
            _ => {}
        }
    }
}

fn show(app: &App) {
    let ui = app.ui();
    let view = ui.global::<OwnView>();
    with(|s| {
        let place = |page: u32, [x0, y0, x1, y1]: [f32; 4], text: String, selected| {
            let (w, h) = s.size(page as usize);
            let (x, y) = (x0 / w, y0 / h);
            OwnBox { page: page as i32, x, y, w: x1 / w - x, h: y1 / h - y, text: text.into(), selected }
        };
        let chosen = s.boxes.selected();
        let mut shown = Vec::new();
        let mut rows = Vec::new();
        for (i, q) in s.boxes.questions().iter().enumerate() {
            for (k, p) in q.pieces.iter().enumerate() {
                let text = if k == 0 { num(i + 1) } else { format!("{} המשך", num(i + 1)) };
                shown.push(place(p.page, p.rect, text, chosen == Some((i, k))));
            }
            let (first, last) = (q.pieces[0].page + 1, q.pieces[q.pieces.len() - 1].page + 1);
            let note = match first == last {
                true => format!("עמוד {}", num(first)),
                false => format!("עמודים {}", num(format!("{first}–{last}"))),
            };
            rows.push(OwnRow {
                title: format!("שאלה {}", num(i + 1)).into(),
                note: note.into(),
                selected: chosen.is_some_and(|(c, _)| c == i),
            });
        }
        if let Some((page, rect)) = s.boxes.being_drawn() {
            shown.push(place(page, rect, num(s.boxes.questions().len() + 1), true));
        }
        let count = rows.len();
        sync(&s.shown, shown);
        sync(&s.rows, rows);
        view.set_name(s.name.as_str().into());
        view.set_units(UNITS.iter().position(|&u| u == s.units).unwrap_or(0) as i32);
        view.set_selected(chosen.is_some());
        view.set_first(chosen.is_none_or(|(q, _)| q == 0));
        view.set_last(chosen.is_none_or(|(q, _)| q + 1 == count));
        view.set_can_undo(s.boxes.can_undo());
        view.set_join(match chosen {
            Some((q, 0)) if q > 0 => format!("זה המשך של שאלה {}", num(q)).into(),
            Some((_, k)) if k > 0 => "זו שאלה נפרדת".into(),
            _ => "".into(),
        });
    });
}

// ---- the pages ----

fn draw(app: &App) {
    let jobs = with(|s| {
        let State { read: Some(read), pages, drawn, drawing, seen: (first, last, width), .. } = s else {
            return Vec::new();
        };
        if *width < 16 {
            return Vec::new();
        }
        let far = |i: usize| i + KEEP < *first || i > *last + KEEP;
        for i in drawn.keys().copied().filter(|&i| far(i)).collect::<Vec<_>>() {
            drawn.remove(&i);
            if let Some(p) = pages.row_data(i) {
                pages.set_row_data(i, OwnPage { picture: Image::default(), drawn: false, ..p });
            }
        }
        let wanted = (*first..=*last).chain(*last + 1..=*last + 1).chain(first.checked_sub(1));
        let mut jobs = Vec::new();
        for i in wanted.filter(|&i| i < read.sizes.len()) {
            if drawing.len() < AT_ONCE && drawn.get(&i) != Some(width) && drawing.insert(i) {
                jobs.push((i, *width, read.file.clone(), read.sizes[i].0));
            }
        }
        jobs
    });
    let session = with(|s| s.session);
    for (page, width, file, points) in jobs {
        app.spawn(
            move || {
                let b = file.render_page(page, width)?;
                let ink = Ink::of(&b.rgba, b.width, b.width as f32 / points);
                Some((pixels(&b), ink))
            },
            move |app, done| {
                let go_on = with(|s| {
                    if s.session != session || !s.open {
                        return false;
                    }
                    s.drawing.remove(&page);
                    // One that cannot be drawn stays white, and is not tried again at this size.
                    s.drawn.insert(page, width);
                    if let Ok(Some((pixels, ink))) = done
                        && let Some(p) = s.pages.row_data(page)
                    {
                        s.inks.insert(page, ink);
                        s.pages.set_row_data(page, OwnPage { picture: Image::from_rgb8(pixels), drawn: true, ..p });
                    }
                    true
                });
                if go_on {
                    draw(app);
                }
            },
        );
    }
}

fn pixels(b: &Bitmap) -> SharedPixelBuffer<Rgb8Pixel> {
    let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(b.width, b.height);
    for (to, from) in buffer.make_mut_slice().iter_mut().zip(b.rgba.as_chunks::<4>().0) {
        *to = Rgb8Pixel { r: from[0], g: from[1], b: from[2] };
    }
    buffer
}

// ---- saving ----

fn save(app: &App) {
    let say = |why: &str| app.ui().global::<OwnView>().set_message(why.into());
    let Some(root) = app.root() else {
        return say("אין איפה לשמור: לא נמצאה תיקיית הנתונים של Windows.");
    };
    let made = with(|s| {
        if s.saving {
            return Err("");
        }
        let read = s.read.as_ref().ok_or("")?;
        if s.boxes.questions().is_empty() {
            return Err("מסמנים לפחות שאלה אחת.");
        }
        if s.name.trim().is_empty() {
            return Err("כותבים שם למבחן.");
        }
        let millis = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let mut exam = s.old.clone().unwrap_or_else(|| OwnExam {
            schema: 1,
            id: OwnExam::new_id(millis),
            name: String::new(),
            units: 0,
            code: read.code.clone(),
            year: read.year.unwrap_or_else(|| Date::of(now()).year.try_into().unwrap_or(0)),
            added: now(),
            bytes: read.bytes.len() as u64,
            sha256: read.sha256.clone(),
            pages: read.sizes.len() as u32,
            questions: Vec::new(),
            next: 1,
        });
        let before = std::mem::take(&mut exam.questions);
        for q in s.boxes.questions() {
            let old = q.id.as_ref().and_then(|id| before.iter().find(|b| b.id == *id));
            let segments = q.segments();
            let id = old.map(|o| o.id.clone()).unwrap_or_else(|| {
                exam.next += 1;
                format!("{}-q{}", exam.id, exam.next - 1)
            });
            // The words are the same, so the guess is too.
            let tags = old.filter(|o| o.segments == segments).and_then(|o| o.tags.clone());
            exam.questions.push(OwnQuestion { id, segments, tags });
        }
        exam.name = s.name.trim().to_owned();
        exam.units = s.units;
        s.saving = true;
        Ok((exam, read.bytes.clone(), s.old.is_none(), s.session))
    });
    let (exam, pdf, new, session) = match made {
        Ok(m) => m,
        Err(why) => return say(why),
    };
    say("");
    app.ui().global::<OwnView>().set_saving(true);
    let taxonomy = app.library().catalog().taxonomy().clone();
    app.spawn(
        move || {
            let exam = with_tags(exam, &pdf, &taxonomy);
            OwnExams::at(&root).save(&exam, new.then_some(pdf.as_slice())).map(|()| exam.id)
        },
        move |app, saved| {
            let here = with(|s| std::mem::take(&mut s.saving) && s.session == session);
            app.ui().global::<OwnView>().set_saving(false);
            match saved {
                Ok(Ok(id)) => {
                    if here {
                        close(app);
                    }
                    // Its pictures are of the old boxes.
                    let open = app.library().catalog().exam_by_id(&id).and_then(|e| app.tabs().find(Content::Exam(e)));
                    if let Some(tab) = open {
                        app.close_tab(tab);
                    }
                    with(|s| s.then = Some(id));
                    app.reload_archive();
                }
                Ok(Err(e)) => app.ui().global::<OwnView>().set_message(format!("המבחן לא נשמר: {e}").into()),
                Err(_) => app.ui().global::<OwnView>().set_message("המבחן לא נשמר. נסו שוב.".into()),
            }
        },
    );
}

/// Guesses topics for the questions that have none.
fn with_tags(mut exam: OwnExam, pdf: &[u8], taxonomy: &Taxonomy) -> OwnExam {
    let mut file: QuestionFile = exam.question_file();
    file.questions.retain(|q| exam.questions.iter().any(|o| o.id == q.id && o.tags.is_none()));
    if file.questions.is_empty() {
        return exam;
    }
    let guessed = bagr_cut::guess(pdf, &file, &exam.code, taxonomy).unwrap_or_default();
    let mut guessed: HashMap<String, TagEntry> = guessed.into_iter().map(|t| (t.id.clone(), t)).collect();
    for q in exam.questions.iter_mut().filter(|q| q.tags.is_none()) {
        q.tags = guessed.remove(&q.id);
    }
    exam
}
