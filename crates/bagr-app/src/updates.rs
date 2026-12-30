//! Looks for new versions of the program and new exams, and installs a new version after the program closes.
//!
//! Nothing here speaks up: without a connection, or when something fails, it is tried again another time. A timer wakes
//! up every few minutes only to compare two times; the work itself is on a thread that exists while there is some.
//!
//! Several copies of the program may be open. `updates.lock` lets one of them work at a time, and `running.lock`, which
//! every installed copy shares, tells the last one that closes that it may install.

use std::cell::RefCell;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use bagr_core::clock::{self, DAY, Date};
use bagr_core::download::DownloadError;
use bagr_core::supplement::Supplement;
use bagr_core::update::{self, Source, Version};
use bagr_core::watch::{self, Watch};
use bagr_core::web::WinHttp;
use slint::{ComponentHandle, Timer, TimerMode};

use crate::SettingsView;
use crate::app::{App, Archive, on_ui};
use crate::cutter::Cutter;
use crate::words::num;

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Of installer/bagrut-db.iss. Windows keeps where the program was installed under this name.
#[cfg_attr(feature = "harness", allow(dead_code))]
const APP_ID: &str = "{6E0B4B0C-5F0D-4C0E-9A53-7C1B2D8E4F61}";
/// Until the program is loaded.
const FIRST: Duration = Duration::from_millis(100);
const EVERY: Duration = Duration::from_secs(5 * 60);

#[derive(Default)]
struct State {
    timer: Timer,
    /// Nothing may be looked for: a test, or a round that broke off with a panic.
    off: bool,
    busy: bool,
    /// The program was not looked for since it was opened: do it now, whenever the last time was.
    opened: bool,
    /// What came of the button in the settings.
    asked: Asked,
    /// Close, install and open again.
    install: bool,
    cancel: Arc<AtomicBool>,
    /// This copy was installed by our installer.
    installed: bool,
    /// Held while the program runs, if it is installed.
    running: Option<File>,
    /// Of the supplement that is on show.
    stamp: u64,
}

/// The button "check now".
#[derive(Default, Clone, Copy, PartialEq)]
enum Asked {
    #[default]
    No,
    /// Looking for a new version.
    Program,
    /// The version is settled; looking for new exams.
    Exams,
    Done {
        exams: usize,
    },
    NoAnswer,
    /// There is a connection, but the answer was no use.
    Refused,
}

/// How a round of [`work`] went.
#[derive(Default, Clone, Copy)]
struct Went {
    exams: usize,
    failed: bool,
    /// Because nothing could be reached.
    offline: bool,
}

thread_local!(static STATE: RefCell<State> = RefCell::default());

/// A server on this computer that stands for GitHub and the Ministry, `http://127.0.0.1:1234`. In a build for tests nothing
/// is looked for without it.
#[cfg(feature = "harness")]
fn test_server() -> Option<String> {
    std::env::var("BAGRUT_DB_SERVER").ok().filter(|s| s.starts_with("http://127.0.0.1:"))
}

/// `BAGRUT_DB_TODAY=2027-03-22` moves the clock of a test.
pub fn now() -> i64 {
    #[cfg(feature = "harness")]
    if let Some(day) = std::env::var("BAGRUT_DB_TODAY").ok().and_then(|d| bagr_core::changelog::date_of(&d)) {
        return day.seconds() + clock::now().rem_euclid(DAY);
    }
    clock::now()
}

fn update_dir(root: &Path) -> PathBuf {
    root.join("update")
}

fn version() -> Version {
    Version::parse(VERSION).expect("the version of the program")
}

pub fn start(app: &App) {
    let Some(root) = app.root() else { return };
    #[cfg(feature = "harness")]
    let off = test_server().is_none();
    #[cfg(not(feature = "harness"))]
    let off = false;
    let installed = is_installed();
    let running = installed.then(|| lock_file(&update_dir(&root), "running.lock")).flatten();
    let running = running.filter(|f| f.try_lock_shared().is_ok());
    let app = app.clone();
    STATE.with_borrow_mut(|s| {
        (s.off, s.installed, s.running, s.opened) = (off, installed, running, true);
        // From before the archive is read, so that nothing is missed.
        s.stamp = Supplement::at(&root).stamp();
        if !off {
            s.timer.start(TimerMode::Repeated, FIRST, move || {
                if !app.is_ready() {
                    return;
                }
                tick(&app);
                let a = app.clone();
                STATE.with_borrow_mut(|s| s.timer = Timer::default());
                STATE.with_borrow(|s| s.timer.start(TimerMode::Repeated, EVERY, move || tick(&a)));
            });
        }
    });
}

fn lock_file(dir: &Path, name: &str) -> Option<File> {
    std::fs::create_dir_all(dir).ok()?;
    File::options().create(true).truncate(false).write(true).read(true).open(dir.join(name)).ok()
}

fn tick(app: &App) {
    let Some(root) = app.root().filter(|_| app.is_ready()) else { return };
    let supplement = Supplement::at(&root);
    // Another copy of the program found something.
    let stamp = supplement.stamp();
    if STATE.with_borrow_mut(|s| std::mem::replace(&mut s.stamp, stamp)) != stamp {
        app.reload_archive();
    }
    let (installed, idle, opened) = STATE.with_borrow(|s| (s.installed, !s.busy && !s.off, s.opened));
    if !idle || !app.settings().automatic_updates {
        return;
    }
    let now = now();
    let update = installed && (opened || clock::due(update::load(&update_dir(&root)).next, now, update::LONGEST));
    let exams = clock::due(supplement.rounds().next, now, watch::LONGEST);
    if !update && !exams {
        return;
    }
    begin(app, root, update, exams, opened);
}

fn begin(app: &App, root: PathBuf, update: bool, exams: bool, now: bool) {
    let cancel = STATE.with_borrow_mut(|s| {
        (s.busy, s.opened) = (true, false);
        s.cancel.clone()
    });
    cancel.store(false, Ordering::Relaxed);
    if update {
        app.ui().global::<crate::Splash>().set_status("מחפשים עדכונים…".into());
    }
    app.spawn(
        move || work(&root, update, exams, now, &cancel),
        |app, result| {
            STATE.with_borrow_mut(|s| {
                s.busy = false;
                s.off |= result.is_err();
                if s.asked != Asked::No {
                    s.asked = match result {
                        Ok(Went { exams, failed: false, .. }) => Asked::Done { exams },
                        Ok(Went { offline: false, .. }) => Asked::Refused,
                        _ => Asked::NoAnswer,
                    };
                }
            });
            describe(app);
        },
    );
}

/// The button in the settings: looks for a new version and new exams now, also when that is not automatic.
pub fn check_now(app: &App) {
    let Some(root) = app.root().filter(|_| app.is_ready()) else { return };
    let (installed, busy, off) = STATE.with_borrow_mut(|s| {
        s.asked = if s.off { Asked::NoAnswer } else { Asked::Program };
        (s.installed, s.busy, s.off)
    });
    // A round that is on its way is as good as a new one.
    if !busy && !off {
        begin(app, root, installed, true, true);
    }
    describe(app);
}

/// The other button there: closes the program, installs the version that is waiting and opens the program again.
pub fn install_now(app: &App) {
    let Some(root) = app.root() else { return };
    let dir = update_dir(&root);
    let alone = STATE.with_borrow_mut(|s| {
        // Our own share would be in the way of the question.
        s.running = None;
        let alone = lock_file(&dir, "running.lock").is_some_and(|f| f.try_lock().is_ok());
        s.running = lock_file(&dir, "running.lock").filter(|f| f.try_lock_shared().is_ok());
        alone
    });
    if !alone {
        return app.toast("Bagrut DB פתוחה בעוד חלון. סוגרים אותו ומנסים שוב.");
    }
    STATE.with_borrow_mut(|s| s.install = true);
    app.ui().global::<crate::Frame>().invoke_close();
}

/// On a thread of its own.
fn work(root: &Path, update: bool, exams: bool, at_once: bool, cancel: &AtomicBool) -> Went {
    let mut went = Went::default();
    // Another copy of the program is at it.
    let Some(_lock) = lock_file(root, "updates.lock").filter(|f| f.try_lock().is_ok()) else {
        return Went { failed: true, ..went };
    };
    let now = now();
    #[cfg(feature = "harness")]
    let (web, site, source) = {
        let server = test_server().unwrap_or_default();
        (WinHttp { local: true }, server.clone(), Source::local(&server))
    };
    #[cfg(not(feature = "harness"))]
    let (web, site, source) = (WinHttp::default(), watch::SITE, Source::default());

    // It may have been done while this one waited for its turn.
    if update && (at_once || clock::due(update::load(&update_dir(root)).next, now, update::LONGEST)) {
        let result = update::check(&web, &source, &update_dir(root), version(), now, cancel);
        went.failed = result.is_err();
        went.offline = matches!(result, Err(DownloadError::Network(_)));
    }
    let failed = went.failed;
    on_ui(move |app| {
        if update {
            let ready = app.root().and_then(|r| update::waiting(&update_dir(&r), version()));
            let status = match ready {
                Some(v) => format!("גרסה {} תותקן כשסוגרים את התוכנה", num(v)),
                None if failed => String::new(),
                None => "התוכנה מעודכנת".into(),
            };
            app.ui().global::<crate::Splash>().set_status(status.into());
        }
        STATE.with_borrow_mut(|s| {
            if s.asked == Asked::Program {
                s.asked = Asked::Exams;
            }
        });
        describe(app);
    });
    let supplement = Supplement::at(root);
    if exams && (at_once || clock::due(supplement.rounds().next, now, watch::LONGEST)) {
        let archive = Archive::read(Some(root));
        let watch = Watch {
            web: &web,
            site: &site,
            reader: &Cutter,
            supplement: &supplement,
            taxonomy: archive.catalog.taxonomy(),
            root,
            now,
            pause: if cfg!(feature = "harness") { Duration::from_millis(20) } else { watch::PAUSE },
            cancel,
            version: VERSION,
        };
        let found = watch.round(&archive.catalog, &mut |_| on_ui(changed));
        if cfg!(feature = "harness") {
            println!("round: {found:?}");
        }
        went.exams = found.exams.len();
        went.failed |= found.stopped.is_some();
        went.offline |= matches!(found.stopped, Some(DownloadError::Network(_)));
    }
    went
}

/// Something was added to the supplement.
fn changed(app: &App) {
    if let Some(root) = app.root() {
        STATE.with_borrow_mut(|s| s.stamp = Supplement::at(&root).stamp());
    }
    app.reload_archive();
}

/// The file on the Ministry's site is not the one that this new exam was read from: forget the exam and look again.
/// Exams that are built into the program stay as they are.
pub fn read_again(app: &App, id: &str) {
    let ours = app.supplement().iter().any(|e| e.id == id && e.exam.is_some());
    let Some(root) = app.root().filter(|_| ours && app.settings().automatic_updates) else { return };
    let supplement = Supplement::at(&root);
    let mut rounds = supplement.rounds();
    // Once a day is enough if it goes on.
    if rounds.later.contains_key(id) {
        return;
    }
    supplement.remove(id);
    STATE.with_borrow_mut(|s| s.stamp = supplement.stamp());
    rounds.next = 0;
    let _ = supplement.save_rounds(&rounds);
    tick(app);
}

/// The switch in the settings.
pub fn switched(app: &App) {
    if app.settings().automatic_updates {
        tick(app);
    } else {
        STATE.with_borrow(|s| s.cancel.store(true, Ordering::Relaxed));
    }
    describe(app);
}

// ---- in the settings ----

/// Seconds that the time zone of the computer adds to UTC at that moment.
pub fn time_zone(at: i64) -> i64 {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let ticks = ((at + 11_644_473_600) * 10_000_000) as u64;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    // SAFETY: plain structures of numbers that live during the calls; null means the time zone in use.
    let local = unsafe {
        let (mut utc, mut local): (SYSTEMTIME, SYSTEMTIME) = (std::mem::zeroed(), std::mem::zeroed());
        let ok = FileTimeToSystemTime(&file, &mut utc) != 0
            && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) != 0;
        ok.then_some(local)
    };
    local.map_or(0, |l| {
        let day = Date::new(l.wYear.into(), l.wMonth.into(), l.wDay.into()).seconds();
        day + i64::from(l.wHour) * 3600 + i64::from(l.wMinute) * 60 + i64::from(l.wSecond) - at
    })
}

/// `26.12.2026`
pub fn date(d: Date) -> String {
    num(format!("{}.{}.{}", d.day, d.month, d.year))
}

/// `היום ב־14:05`; both in local time.
fn moment(at: i64, now: i64) -> String {
    let time = num(format!("{}:{:02}", at.rem_euclid(DAY) / 3600, at.rem_euclid(3600) / 60));
    match now.div_euclid(DAY) - at.div_euclid(DAY) {
        0 => format!("היום ב־{time}"),
        1 => format!("אתמול ב־{time}"),
        _ => format!("{} ב־{time}", date(Date::of(at))),
    }
}

/// The quiet line under the switch.
pub fn describe(app: &App) {
    let Some(root) = app.root() else { return };
    let installed = STATE.with_borrow(|s| s.installed);
    let exams = Supplement::at(&root).rounds().checked;
    let checked = match (installed, update::load(&update_dir(&root)).checked) {
        // The one that was longer ago.
        (true, Some(u)) => Some(exams.map_or(u, |e| e.min(u))),
        _ => exams,
    };
    let mut text = match checked {
        Some(at) => format!("נבדק לאחרונה: {}.", moment(at + time_zone(at), now() + time_zone(now()))),
        None => "עוד לא נבדק.".into(),
    };
    if !installed {
        text += " העותק הזה לא הותקן עם קובץ ההתקנה, ולכן רק הבגרויות מתעדכנות לבד.";
    }
    let asked = STATE.with_borrow(|s| s.asked);
    let waiting = update::waiting(&update_dir(&root), version()).filter(|_| installed);
    let news = match (asked, &waiting) {
        (Asked::Program, _) => "מחפשים גרסה חדשה…".into(),
        (_, Some(v)) => format!("גרסה {} מוכנה להתקנה.", num(v)),
        (Asked::Exams, _) => "מחפשים בגרויות חדשות…".into(),
        (Asked::Done { exams: 0 }, _) => "הכול מעודכן.".into(),
        (Asked::Done { exams }, _) => format!("בגרויות חדשות שנוספו לטבלה: {}.", num(exams)),
        (Asked::NoAnswer, _) => "הבדיקה לא הצליחה. כדאי לבדוק את החיבור לאינטרנט ולנסות שוב.".into(),
        (Asked::Refused, _) => "האתר לא ענה כמו שצריך. כדאי לנסות שוב בעוד כמה דקות.".into(),
        (Asked::No, _) => String::new(),
    };
    let ui = app.ui();
    let view = ui.global::<SettingsView>();
    view.set_checking(matches!(asked, Asked::Program | Asked::Exams));
    view.set_update_ready(waiting.is_some());
    view.set_news(news.into());
    view.set_checked_text(text.into());
}

// ---- installing ----

/// Whether this program is the one that the installer put on the computer, and not a copy or a build of a developer.
fn is_installed() -> bool {
    #[cfg(feature = "harness")]
    let Ok(id) = std::env::var("BAGRUT_DB_APP_ID") else { return false };
    #[cfg(not(feature = "harness"))]
    let id = APP_ID;
    let folder = install_folder(&id).and_then(|f| f.canonicalize().ok());
    let here = std::env::current_exe().ok().and_then(|e| e.parent()?.canonicalize().ok());
    folder.is_some() && folder == here
}

fn install_folder(app_id: &str) -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let key = wide(&format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{app_id}_is1"));
    let name = wide("InstallLocation");
    let mut text = vec![0u16; 2048];
    let mut size = (text.len() * 2) as u32;
    // SAFETY: strings end in 0 and `size` is that of the buffer in bytes.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let end = text.iter().position(|c| *c == 0)?;
    (read == 0 && end > 0).then(|| String::from_utf16_lossy(&text[..end]).into())
}

/// Set when Windows or an installer closes the program: that is no time to start an installer.
static LEAVE: AtomicBool = AtomicBool::new(false);

pub fn leave_alone() {
    LEAVE.store(true, Ordering::Relaxed);
}

/// After everything is saved and the window is gone: starts the installer of a newer version, if one is waiting. It waits
/// for this program to end, shows nothing, and does not start the program again.
pub fn finish(app: &App) {
    let (installed, running, now) = STATE.with_borrow_mut(|s| {
        s.timer = Timer::default();
        s.cancel.store(true, Ordering::Relaxed);
        (s.installed, s.running.take(), s.install)
    });
    let installed = installed && !LEAVE.load(Ordering::Relaxed);
    let Some(root) = app.root().filter(|_| installed && (now || app.settings().automatic_updates)) else { return };
    let dir = update_dir(&root);
    let Some(mine) = running else { return };
    drop(mine);
    // Another copy is still open: the last one that closes installs. Held until this program ends.
    let Some(_alone) = lock_file(&dir, "running.lock").filter(|f| f.try_lock().is_ok()) else { return };
    if let Some(installer) = update::take(&dir, version()) {
        let mut log = std::ffi::OsString::from("/LOG=");
        log.push(dir.join("install.log"));
        let _ = std::process::Command::new(installer)
            .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-", "/NOCANCEL", "/NOCLOSEAPPLICATIONS"])
            .arg("/AUTOUPDATE=1")
            .args(now.then_some("/REOPEN=1"))
            .arg(log)
            .current_dir(&dir)
            .spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_installer_has_the_same_name() {
        let script = include_str!("../../../installer/bagrut-db.iss");
        assert!(script.contains(&format!("{{{APP_ID}")), "AppId");
        assert!(script.contains("OutputBaseFilename=Bagrut-DB-Setup") && update::ASSET == "Bagrut-DB-Setup.exe");
        assert!(!is_installed(), "a test is not installed");
    }

    #[test]
    fn times() {
        let now = Date::new(2026, 12, 29).seconds() + 50_000;
        let plain = |s: String| s.replace(['\u{2066}', '\u{2069}'], "");
        assert_eq!(plain(moment(now - 50_000 + 14 * 3600 + 300, now)), "היום ב־14:05");
        assert_eq!(plain(moment(now - 50_000 - 60, now)), "אתמול ב־23:59");
        assert_eq!(plain(moment(now - 3 * DAY, now)), "26.12.2026 ב־13:53");
        assert!(time_zone(now).abs() <= 14 * 3600);
    }
}
