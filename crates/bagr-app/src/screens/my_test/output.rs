//! What leaves the program: the PDF and the printed pages. Nothing goes out while a question is missing.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use bagr_core::catalog::ExamIx;
use bagr_core::labels::letter;
use bagr_core::pdfs::PdfKind;
use bagr_core::sheet::Item;
use bagr_pdf::{Exported, Part};
use slint::ComponentHandle;

use super::{end_edit, files, notice, preview, print, with, wording};
use crate::app::App;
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
    /// Answers that were asked for once by themselves; again only when the user says so.
    tried: HashSet<ExamIx>,
    /// The user closed the message about missing files.
    told: bool,
}

/// The files that the pages of the test are made from.
pub fn files(app: &App) -> Vec<(PdfKind, ExamIx)> {
    let (test, lib) = (app.test(), app.library());
    let mut out = Vec::new();
    for (_, id) in test.sheet().items.iter().flat_map(Item::questions) {
        if let Some(q) = lib.catalog().question_by_id(id) {
            let exam = Some((PdfKind::Exam, lib.catalog().question(q).exam));
            let answer = lib.catalog().question_solution(q).filter(|_| test.sheet().options.answers && app.own_answer(q).is_none());
            for file in exam.into_iter().chain(answer.map(|a| (PdfKind::Solution, a.exam))) {
                if !out.contains(&file) {
                    out.push(file);
                }
            }
        }
    }
    out
}

fn missing(app: &App) -> Vec<(PdfKind, ExamIx)> {
    files(app).into_iter().filter(|&(kind, e)| !app.has_pdf(kind, e)).collect()
}

/// How many exams and how many solutions.
fn count(missing: &[(PdfKind, ExamIx)]) -> (usize, usize) {
    let exams = missing.iter().filter(|f| f.0 == PdfKind::Exam).count();
    (exams, missing.len() - exams)
}

fn files_of(n: usize) -> String {
    if n == 1 {
        "הקובץ של בגרות אחת עוד לא הורד".into()
    } else {
        format!("הקבצים של {} בגרויות עוד לא הורדו", num(n))
    }
}

/// The user turned the pages of answers on or off.
pub fn answers_wanted(app: &App, on: bool) {
    with(|s| s.output.tried.clear());
    if on {
        preview::reveal_next(Part::AnswersTitle);
        fetch_answers(app);
    }
}

/// The exams have new numbers, and an answer may have come out.
pub fn archive_changed() {
    with(|s| s.output.tried.clear());
}

/// Answers that are not here come by themselves, as they do in the tab of an exam.
fn fetch_answers(app: &App) {
    for (kind, exam) in missing(app) {
        if kind == PdfKind::Solution && with(|s| s.output.tried.insert(exam)) {
            app.fetch(kind, exam);
        }
    }
}

/// After the pages were made: say so if something is missing on them.
pub fn look(app: &App) {
    fetch_answers(app);
    let (n, _) = count(&missing(app));
    let quiet = with(|s| s.output.told || s.output.waiting.is_some());
    let free = app.ui().global::<TestView>().get_notice() == NoticeKind::None;
    if n == 0 {
        with(|s| s.output.told = false);
        if missing(app).is_empty() && with(|s| matches!(s.output.asked, Asked::Download(_))) {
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
    let (n, answers) = count(&missing(app));
    if n + answers == 0 {
        return true;
    }
    if n == 0 {
        // The pages of answers were asked for, so there is nothing more to ask.
        download(app, goal);
        return false;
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
    let missing = missing(app);
    let what = if count(&missing).0 == 0 {
        "מורידים את התשובות החסרות…"
    } else {
        "מורידים את הבגרויות החסרות…"
    };
    notice(app, NoticeKind::Busy, what, "", "ביטול");
    for (kind, exam) in missing {
        app.fetch(kind, exam);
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

pub fn failed(app: &App, kind: PdfKind) {
    let waiting = with(|s| s.output.waiting.take());
    let free = app.ui().global::<TestView>().get_notice() == NoticeKind::None && app.tabs().active().id == TEST;
    let text = match kind {
        PdfKind::Solution => "הורדת התשובות נכשלה. בדקו את החיבור לאינטרנט.",
        PdfKind::Exam => "ההורדה נכשלה. בדקו את החיבור לאינטרנט.",
    };
    if waiting.is_some() || (kind == PdfKind::Solution && free) {
        with(|s| s.output.asked = Asked::Download(waiting.unwrap_or(Goal::See)));
        notice(app, NoticeKind::Error, text, "ניסיון נוסף", "");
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

pub fn notice_closed(app: &App) {
    with(|s| {
        let o = &mut s.output;
        o.told |= matches!(o.asked, Asked::Download(_));
        (o.asked, o.waiting) = (Asked::Nothing, None);
    });
    app.ui().global::<TestView>().set_notice(NoticeKind::None);
}

/// Makes the file of the test as it is now; the error is a sentence for the user.
fn maker(app: &App) -> impl FnOnce() -> Result<Exported, String> + Send + use<> {
    let (sources, sheet, store) = (app.test_sources(), app.test().sheet().clone(), app.pdf_files());
    move || {
        #[cfg(feature = "harness")]
        super::preview::maybe_panic();
        let out = bagr_pdf::export(&sheet, &sources, &store).map_err(|e| format!("לא הצלחנו להכין את הקובץ: {e}"))?;
        // Never a page with "not available" on it, even if a file went away or is damaged.
        let named = |among: &[u64]| -> Vec<String> {
            let name = |i: &Item, part: u32| match i {
                Item::Small { number, .. } => format!("{} סעיף {}", num(number), letter(part)),
                i => num(i.number().unwrap_or(0)),
            };
            let of = |i| Item::questions(i).into_iter().zip(1..).map(move |(q, part)| (q.0, i, part));
            let all = sheet.items.iter().flat_map(of).filter(|q| among.contains(&q.0));
            all.map(|(_, i, part)| name(i, part)).collect()
        };
        let gone = named(&out.layout.missing);
        let unread = named(&out.layout.missing_answers).into_iter().next();
        if let (true, Some(n)) = (gone.is_empty(), unread) {
            return Err(format!("אי אפשר לקרוא את הקובץ של התשובה לשאלה {n}. אפשר לכבות את התשובות בסוף ולנסות שוב."));
        }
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
            match answer.unwrap_or_else(|p| Err(p.into())) {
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

/// Says that the test is in this file now.
pub fn saved(app: &App, path: PathBuf) {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    app.edit_settings(|s| s.export_dir = path.parent().map(Path::to_owned));
    with(|s| s.output.asked = Asked::Saved(path));
    let text = format!("המבחן נשמר: \u{2068}{name}\u{2069}");
    notice(app, NoticeKind::Done, &text, "פתיחת הקובץ", "הצגה בתיקייה");
}

pub fn save_to(app: &App, path: PathBuf) {
    if !complete(app, Goal::Save) {
        return;
    }
    let make = maker(app);
    let target = path.clone();
    app.spawn(
        move || make().map_err(|e| (e, false)).and_then(|e| files::write(&target, e.pdf()).map_err(|e| (e, true))),
        move |app, result| match result.unwrap_or_else(|p| Err((p.into(), false))) {
            Ok(()) => saved(app, path),
            Err((e, elsewhere)) => fail(app, &e, if elsewhere { Asked::SaveAgain } else { Asked::Nothing }),
        },
    );
}

pub fn print(app: &App) {
    end_edit(app);
    if with(|s| s.output.dialog) || print::is_open() || !complete(app, Goal::Print) {
        return;
    }
    let title = wording::file_name(app.test().doc().display_name());
    print::open(app, title, maker(app));
}

/// For the print screen, when it is closed.
pub fn printed(app: &App, printer: &str, pages: usize, copies: usize) {
    let sent =
        if pages == 1 { "עמוד אחד נשלח".into() } else { format!("{} עמודים נשלחו", num(pages)) };
    let copies = if copies > 1 { format!(", {} עותקים", num(copies)) } else { String::new() };
    with(|s| s.output.asked = Asked::Nothing);
    notice(app, NoticeKind::Done, &format!("{sent} למדפסת \u{2068}{printer}\u{2069}{copies}."), "", "");
}

pub fn cannot(app: &App, text: &str) {
    fail(app, text, Asked::Nothing);
}
