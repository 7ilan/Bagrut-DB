//! What leaves the program: the PDF and the printed pages. Nothing goes out while a question is missing.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bagr_core::catalog::ExamIx;
use bagr_core::pdfs::PdfKind;
use bagr_core::sheet::Item;
use bagr_pdf::Exported;
use slint::ComponentHandle;

use super::{end_edit, files, notice, with, wording};
use crate::app::{App, on_ui};
use crate::tabs::TEST;
use crate::words::num;
use crate::{NoticeKind, TestView, frame};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Goal {
    See,
    Save,
    Print,
}

/// What the buttons of the message do.
#[derive(Default)]
enum Asked {
    #[default]
    Nothing,
    /// Download what is missing and go on.
    Download(Goal),
    Saved(PathBuf),
    SaveAgain,
}

#[derive(Default)]
pub struct Output {
    asked: Asked,
    /// Waiting for downloads, and then do this.
    waiting: Option<Goal>,
    /// A dialog of Windows is open.
    dialog: bool,
    stop: Arc<AtomicBool>,
    /// The user closed the message about missing files.
    told: bool,
}

/// The exams that the questions of the test come from.
pub fn exams(app: &App) -> Vec<ExamIx> {
    let (test, lib) = (app.test(), app.library());
    let mut out = Vec::new();
    for item in &test.sheet().items {
        if let Item::Question { question_id, .. } = item
            && let Some(q) = lib.catalog().question_by_id(question_id)
        {
            let exam = lib.catalog().question(q).exam;
            if !out.contains(&exam) {
                out.push(exam);
            }
        }
    }
    out
}

fn missing(app: &App) -> Vec<ExamIx> {
    exams(app).into_iter().filter(|&e| !app.has_pdf(PdfKind::Exam, e)).collect()
}

fn files_of(n: usize) -> String {
    if n == 1 {
        "הקובץ של בגרות אחת עוד לא הורד".into()
    } else {
        format!("הקבצים של {} בגרויות עוד לא הורדו", num(n))
    }
}

/// After the pages were made: say so if something is missing on them.
pub fn look(app: &App) {
    let n = missing(app).len();
    let quiet = with(|s| s.output.told || s.output.waiting.is_some());
    let free = app.ui().global::<TestView>().get_notice() == NoticeKind::None;
    if n == 0 {
        with(|s| s.output.told = false);
        if with(|s| matches!(s.output.asked, Asked::Download(_))) {
            notice_closed(app);
        }
    } else if !quiet && free {
        with(|s| s.output.asked = Asked::Download(Goal::See));
        let text = format!("{}, ולכן השאלות שלה חסרות בדף.", files_of(n));
        let text = if n == 1 { text } else { text.replace("שלה ", "שלהן ") };
        notice(app, NoticeKind::Info, &text, "הורדה", "");
    }
}

pub fn cannot_show(app: &App, reason: &str) {
    with(|s| s.output.asked = Asked::Nothing);
    notice(app, NoticeKind::Error, &format!("לא הצלחנו להציג את הדף: {reason}"), "", "");
}

/// True if everything that belongs on the pages can be put there; else it says what is wrong.
fn complete(app: &App, goal: Goal) -> bool {
    if app.ui().global::<TestView>().get_question_count() == 0 {
        return false;
    }
    let n = missing(app).len();
    if n == 0 {
        return true;
    }
    with(|s| s.output.asked = Asked::Download(goal));
    let (what, button) = match goal {
        Goal::Print => ("להדפיס", "הורדה והדפסה"),
        _ => ("לשמור", "הורדה ושמירה"),
    };
    notice(app, NoticeKind::Info, &format!("{}. צריך להוריד לפני שאפשר {what}.", files_of(n)), button, "ביטול");
    false
}

fn download(app: &App, goal: Goal) {
    with(|s| (s.output.waiting, s.output.asked) = (Some(goal), Asked::Nothing));
    notice(app, NoticeKind::Busy, "מורידים את הבגרויות החסרות…", "", "ביטול");
    for exam in missing(app) {
        app.fetch(PdfKind::Exam, exam);
    }
    arrived(app);
}

/// A file came: go on when it was the last one.
pub fn arrived(app: &App) {
    if !missing(app).is_empty() {
        return;
    }
    let Some(goal) = with(|s| s.output.waiting.take()) else { return };
    notice_closed(app);
    if app.tabs().active().id == TEST {
        match goal {
            Goal::See => {}
            Goal::Save => save(app),
            Goal::Print => print(app),
        }
    }
}

pub fn failed(app: &App) {
    if let Some(goal) = with(|s| s.output.waiting.take()) {
        with(|s| s.output.asked = Asked::Download(goal));
        notice(app, NoticeKind::Error, "ההורדה נכשלה. בדקו את החיבור לאינטרנט.", "ניסיון נוסף", "");
    }
}

pub fn notice_clicked(app: &App, first: bool) {
    let asked = with(|s| std::mem::take(&mut s.output.asked));
    match (asked, first) {
        (Asked::Download(goal), true) => download(app, goal),
        (Asked::SaveAgain, true) => {
            notice_closed(app);
            save(app);
        }
        (Asked::Saved(path), _) => {
            if !(if first { files::open(&path) } else { files::show_in_folder(&path) }) {
                let text = if path.exists() {
                    "לא נמצאה תוכנה שפותחת קובצי PDF."
                } else {
                    "הקובץ כבר לא נמצא שם."
                };
                notice(app, NoticeKind::Error, text, "", "");
            } else {
                with(|s| s.output.asked = Asked::Saved(path));
            }
        }
        _ => notice_closed(app),
    }
}

/// Also stops what is under way.
pub fn notice_closed(app: &App) {
    with(|s| {
        let o = &mut s.output;
        o.told |= matches!(o.asked, Asked::Download(_));
        (o.asked, o.waiting) = (Asked::Nothing, None);
        o.stop.store(true, Ordering::Relaxed);
    });
    app.ui().global::<TestView>().set_notice(NoticeKind::None);
}

/// Makes the file of the test as it is now; the error is a sentence for the user.
fn maker(app: &App) -> impl FnOnce() -> Result<Exported, String> + Send + use<> {
    let (sources, sheet, store) = (app.test_sources(), app.test().sheet().clone(), app.pdf_files());
    move || {
        let export = || bagr_pdf::export(&sheet, &sources, &store).map_err(|e| e.to_string());
        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(export)).unwrap_or_else(|_| Err("panic".into()));
        let out = result.map_err(|e| format!("לא הצלחנו להכין את הקובץ: {e}"))?;
        // Never a page with "not available" on it, even if a file went away or is damaged.
        let gone: Vec<String> = (sheet.items.iter())
            .filter_map(|i| match i {
                Item::Question { uid, number, .. } if out.layout.missing.contains(uid) => Some(num(number)),
                _ => None,
            })
            .collect();
        match gone.len() {
            0 => Ok(out),
            1 => Err(format!("אי אפשר לקרוא את הקובץ של שאלה {}. הסירו אותה או החליפו את הקובץ.", gone[0])),
            _ => Err(format!("אי אפשר לקרוא את הקבצים של שאלות {}. הסירו אותן או החליפו את הקבצים.", gone.join(", "))),
        }
    }
}

pub fn save(app: &App) {
    end_edit(app);
    if with(|s| s.output.dialog) || !complete(app, Goal::Save) {
        return;
    }
    with(|s| s.output.dialog = true);
    let dir = app.settings().export_dir.clone().filter(|d| d.is_dir());
    let name = files::free_name(dir.as_deref(), &wording::file_name(app.test().doc().display_name()));
    let owner = frame::handle();
    app.spawn(
        move || files::ask_where(owner, dir.as_deref(), &name),
        |app, answer| {
            with(|s| s.output.dialog = false);
            match answer {
                Ok(Some(path)) => save_to(app, path),
                Ok(None) => {}
                Err(e) => fail(app, &e, Asked::Nothing),
            }
        },
    );
}

fn fail(app: &App, text: &str, asked: Asked) {
    let button = if matches!(asked, Asked::SaveAgain) { "שמירה במקום אחר" } else { "" };
    with(|s| s.output.asked = asked);
    notice(app, NoticeKind::Error, text, button, "");
}

pub fn save_to(app: &App, path: PathBuf) {
    if !complete(app, Goal::Save) {
        return;
    }
    let make = maker(app);
    let target = path.clone();
    app.spawn(
        move || make().map_err(|e| (e, false)).and_then(|e| files::write(&target, e.pdf()).map_err(|e| (e, true))),
        move |app, result| match result {
            Ok(()) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                app.edit_settings(|s| s.export_dir = path.parent().map(Path::to_owned));
                with(|s| s.output.asked = Asked::Saved(path));
                let text = format!("המבחן נשמר: \u{2068}{name}\u{2069}");
                notice(app, NoticeKind::Done, &text, "פתיחת הקובץ", "הצגה בתיקייה");
            }
            Err((e, elsewhere)) => fail(app, &e, if elsewhere { Asked::SaveAgain } else { Asked::Nothing }),
        },
    );
}

pub fn print(app: &App) {
    end_edit(app);
    if with(|s| s.output.dialog) || !complete(app, Goal::Print) {
        return;
    }
    let stop = Arc::new(AtomicBool::new(false));
    with(|s| (s.output.dialog, s.output.stop) = (true, stop.clone()));
    let make = maker(app);
    let title = wording::file_name(app.test().doc().display_name());
    let owner = frame::handle();
    let work = move || -> Result<Option<usize>, String> {
        let file = make()?;
        let job = bagr_pdf::print::dialog(owner, file.page_count()).map_err(|e| format!("ההדפסה לא התחילה: {e}"))?;
        let Some(job) = job else { return Ok(None) };
        let all = job.len();
        let mut progress = |done: usize| {
            on_ui(move |app| {
                if with(|s| s.output.dialog && !s.output.stop.load(Ordering::Relaxed)) && done < all {
                    let text = format!("שולחים למדפסת עמוד {} מתוך {}", num(done + 1), num(all));
                    notice(app, NoticeKind::Busy, &text, "", "עצירה");
                }
            });
            !stop.load(Ordering::Relaxed)
        };
        let sent = job.run(file.pdf(), &title, None, &mut progress).map_err(|e| format!("ההדפסה נכשלה: {e}"))?;
        Ok(sent.then_some(all))
    };
    app.spawn(work, |app, result| {
        with(|s| s.output.dialog = false);
        match result {
            Ok(Some(n)) => {
                let text = if n == 1 {
                    "עמוד אחד נשלח למדפסת.".into()
                } else {
                    format!("{} עמודים נשלחו למדפסת.", num(n))
                };
                notice(app, NoticeKind::Done, &text, "", "");
            }
            Ok(None) => {}
            Err(e) => fail(app, &e, Asked::Nothing),
        }
    });
}
