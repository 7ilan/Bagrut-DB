//! The one place that owns the user's work and everything that runs in the background.
//!
//! [`App`] is a cheap handle and lives on the UI thread. Screens read through the getters, change things only through
//! the `edit_*` methods, and hear about changes in `on_event`. An event is delivered after the change is complete and
//! no borrow is held; one that is emitted while another is being delivered waits its turn.

use std::any::Any;
use std::cell::{Cell, Ref, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bagr_core::catalog::{Bundle, Catalog, ExamIx, QuestionIx, embedded_bundle};
use bagr_core::download::{DownloadError, Request};
use bagr_core::editor::{Placement, SheetDoc, SheetEditor, free_name};
use bagr_core::favourites::Favourites;
use bagr_core::labels::{exam_label, question_label, short_exam};
use bagr_core::library::{Library, TagOverlay};
use bagr_core::own::{self, OwnExam, OwnExams};
use bagr_core::own_answers::{OwnAnswer, OwnAnswers};
use bagr_core::pdfs::{PdfFolders, PdfKind};
use bagr_core::search::{Filter, SearchResults};
use bagr_core::sheet::Item;
use bagr_core::state::{Loaded, Settings, StateError, Store};
use bagr_core::supplement::{Entry, Supplement, merge};
use bagr_pdf::{AnswerSource, PdfStore, QuestionSource, Resolver};
use slint::{ComponentHandle, Model, Timer, TimerMode, VecModel};

use crate::downloads::{Downloads, News};
use crate::pictures::{NoPicture, Picture, Pictures, Subject, Ticket};
use crate::saver::{Job, Saver};
use crate::tabs::{Content, TabId, Tabs};
use crate::words::num;
use crate::{AppState, MainWindow, Overlay, TabInfo, TabKind, screens};

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The archive, tag edits and the last test are loaded; sent once. Before it the archive is empty.
    Ready,
    /// This tab is now the one on screen; also sent when the user clicks the tab that already is.
    TabActivated(TabId),
    TabClosed(TabId),
    /// This exam tab was opened, or asked for again, from outside the tab strip. `TabActivated` follows.
    ExamOpened(TabId),
    /// The search changed, or its results did.
    FilterChanged,
    /// Any change of the test being built, undo included.
    TestChanged,
    /// Tags of this question, and of its identical twins.
    TagsChanged(QuestionIx),
    /// Questions were put into folders or taken out, or the folders changed.
    FavouritesChanged,
    /// The user's own answer to this question, or to its twins, is another one now.
    AnswerChanged(QuestionIx),
    PdfArrived(PdfKind, ExamIx),
    PdfFailed(PdfKind, ExamIx, DownloadError),
    /// Exams or solutions were added, and exams and questions have new numbers. `FilterChanged` follows.
    ArchiveChanged(Rc<Renumbered>),
    /// A download started, moved on or ended: `App::downloads` has the details. At most four times a second.
    DownloadsChanged,
}

/// The new number of each old one, `None` = no longer there.
#[derive(Debug, Clone, PartialEq)]
pub struct Renumbered {
    exams: Vec<Option<ExamIx>>,
    questions: Vec<Option<QuestionIx>>,
}

impl Renumbered {
    fn new(old: &Catalog, new: &Catalog) -> Renumbered {
        Renumbered {
            exams: old.exams().iter().map(|e| new.exam_by_id(&e.id)).collect(),
            questions: old.questions().iter().map(|q| new.question_by_id(&q.id)).collect(),
        }
    }
    pub fn exam(&self, old: ExamIx) -> Option<ExamIx> {
        self.exams[old.0 as usize]
    }
    pub fn question(&self, old: QuestionIx) -> Option<QuestionIx> {
        self.questions[old.0 as usize]
    }
}

type Undo = Box<dyn FnOnce(&App)>;
type Finished = Box<dyn FnOnce(&App, Box<dyn Any>)>;

#[derive(Clone, Copy, Default)]
struct Dirty {
    settings: bool,
    tags: bool,
    test: bool,
    favourites: bool,
    since: Option<Instant>,
}

pub struct Inner {
    ui: slint::Weak<MainWindow>,
    library: RefCell<Library>,
    filter: RefCell<Filter>,
    results: RefCell<SearchResults>,
    test: RefCell<SheetEditor>,
    settings: RefCell<Settings>,
    tabs: RefCell<Tabs>,
    tab_model: Rc<VecModel<TabInfo>>,
    folders: PdfFolders,
    files: Arc<PdfStore>,
    pictures: Pictures,
    downloads: Downloads,
    store: Option<Store>,
    saver: RefCell<Option<Saver>>,
    save_timer: Timer,
    dirty: Cell<Dirty>,
    /// False when a file could not be read: writing would destroy what is there.
    may_save_tags: Cell<bool>,
    may_save_favourites: Cell<bool>,
    may_save_settings: Cell<bool>,
    ready: Cell<bool>,
    toast_action: RefCell<Option<Undo>>,
    events: RefCell<VecDeque<Event>>,
    delivering: Cell<bool>,
    jobs: RefCell<HashMap<u64, Finished>>,
    next_job: Cell<u64>,
    /// What came after this version of the program and is part of `library`.
    supplement: RefCell<Vec<Entry>>,
    own: RefCell<Vec<OwnExam>>,
    favourites: RefCell<Favourites>,
    /// By the id of the first of identical questions.
    answers: RefCell<HashMap<String, OwnAnswer>>,
    reload: Cell<Reload>,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Reload {
    #[default]
    No,
    Running,
    /// Something was added after it had begun.
    Again,
}

#[derive(Clone)]
pub struct App(Rc<Inner>);

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

const SAVE_AFTER: Duration = Duration::from_millis(700);
/// Someone who keeps typing still gets saved.
const SAVE_AT_LEAST: Duration = Duration::from_secs(5);
/// The paper that a new test is headed with.
pub const DEFAULT_CODE: &str = "35572";

/// Runs `f` on the UI thread, from any thread.
pub fn on_ui(f: impl FnOnce(&App) + Send + 'static) {
    // Fails only while the program is closing.
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(app) = APP.with_borrow(Clone::clone) {
            f(&app);
        }
    });
}

/// The archive of the program with what was added to it since.
pub struct Archive {
    pub catalog: Catalog,
    pub supplement: Vec<Entry>,
    pub own: Vec<OwnExam>,
}

impl Archive {
    /// Takes about a tenth of a second.
    pub fn read(root: Option<&Path>) -> Archive {
        let mut bundle = bundle();
        let supplement = root.map(|r| Supplement::at(r).load(&bundle.taxonomy)).unwrap_or_default();
        merge(&mut bundle, &supplement);
        let own = root.map(|r| OwnExams::at(r).load(&bundle.taxonomy)).unwrap_or_default();
        own::merge(&mut bundle, &own);
        Archive { catalog: Catalog::new(bundle), supplement, own }
    }
}

/// What is read from disk after the window is up.
struct Start {
    library: Library,
    supplement: Vec<Entry>,
    own: Vec<OwnExam>,
    test: SheetDoc,
    may_save_tags: bool,
    favourites: Favourites,
    may_save_favourites: bool,
    answers: HashMap<String, OwnAnswer>,
    /// Something to tell the user.
    note: Option<String>,
}

/// `BAGRUT_DB_BUNDLE` is an archive to test with instead of the real one, in the format of bagr-core's build.rs.
#[cfg(feature = "harness")]
fn bundle() -> Bundle {
    let Some(file) = std::env::var_os("BAGRUT_DB_BUNDLE") else { return embedded_bundle() };
    let text = std::fs::read_to_string(file).expect("BAGRUT_DB_BUNDLE");
    serde_json::from_str(&text).expect("BAGRUT_DB_BUNDLE")
}
#[cfg(not(feature = "harness"))]
fn bundle() -> Bundle {
    embedded_bundle()
}

fn start(store: Option<&Store>, root: Option<&Path>, last_test: Option<&str>) -> Start {
    let mut notes = Vec::new();
    let mut may_save_tags = true;
    let overlay = match store.map(Store::load_tag_edits) {
        None => TagOverlay::default(),
        Some(Ok(Loaded { value, set_aside })) => {
            if set_aside.is_some() {
                notes.push("קובץ התגיות היה פגום. עותק שלו נשמר והתגיות המקוריות חזרו.");
            }
            value
        }
        Some(Err(_)) => {
            may_save_tags = false;
            notes.push("לא הצלחנו לקרוא את התגיות שלך. שינויים בתגיות לא יישמרו.");
            TagOverlay::default()
        }
    };
    let (favourites, may_save_favourites) = match store.map(Store::load_favourites) {
        None => (Favourites::default(), true),
        Some(Ok(Loaded { value, set_aside })) => {
            if set_aside.is_some() {
                notes.push("קובץ השאלות ששמרת היה פגום. עותק שלו נשמר, והרשימה התחילה מחדש.");
            }
            (value.settle(), true)
        }
        Some(Err(_)) => {
            notes.push("לא הצלחנו לקרוא את השאלות ששמרת. שינויים בהן לא יישמרו.");
            (Favourites::default(), false)
        }
    };
    let saved = store.and_then(|s| s.name_old_sheets().or_else(|_| s.list_sheets()).ok());
    let saved = saved.unwrap_or_default();
    let told = notes.len();
    match saved.restored.len() {
        0 => {}
        1 => notes.push("הקובץ של מבחן אחד נפגם, והמבחן חזר מהעותק השמור."),
        _ => notes.push("הקבצים של כמה מבחנים נפגמו, והמבחנים חזרו מהעותקים השמורים."),
    }
    if saved.lost > 0 {
        notes.push("קובץ של מבחן שמור נפגם ואין לו עותק. הקובץ הפגום נשמר בתיקייה של התוכנה.");
    }
    // Unknown after the settings were damaged; then it is the one that was changed last.
    let newest = || saved.sheets.first().map(|s| s.id.clone());
    let last_test = last_test.map(str::to_owned).or_else(newest);
    let test = match (store, &last_test) {
        (Some(store), Some(id)) => match store.load_sheet(id) {
            Ok(doc) => Some(doc.value),
            Err(StateError::NotFound(_) | StateError::InvalidId(_)) => None,
            Err(_) => {
                notes.truncate(told);
                notes.push("לא הצלחנו לפתוח את המבחן האחרון. הקובץ שלו נשמר, ונפתח מבחן חדש.");
                None
            }
        },
        _ => None,
    };
    if let Some(root) = root {
        OwnExams::at(root).sweep();
        OwnAnswers::at(root).sweep();
    }
    let archive = Archive::read(root);
    let test = test.map(|mut t| {
        t.divide(&archive.catalog);
        t
    });
    Start {
        library: Library::new(archive.catalog, overlay),
        supplement: archive.supplement,
        own: archive.own,
        test: test.unwrap_or_else(|| {
            let mut doc = SheetDoc::new(5, DEFAULT_CODE);
            doc.name = free_name(&saved.sheets.into_iter().map(|s| s.name).collect::<Vec<_>>());
            doc
        }),
        may_save_tags,
        favourites,
        may_save_favourites,
        answers: root.map(|r| OwnAnswers::at(r).load()).unwrap_or_default(),
        note: (!notes.is_empty()).then(|| notes.join(" ")),
    }
}

struct TestSources {
    questions: HashMap<String, QuestionSource>,
    answers: HashMap<String, AnswerSource>,
}

impl Resolver for TestSources {
    fn resolve(&self, id: &str) -> Option<QuestionSource> {
        self.questions.get(id).cloned()
    }
    fn answer(&self, id: &str) -> AnswerSource {
        self.answers.get(id).cloned().unwrap_or(AnswerSource::None)
    }
}

/// The work on another thread broke off; the text is for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Panicked;

impl From<Panicked> for String {
    fn from(_: Panicked) -> String {
        "משהו השתבש בתוכנה. אפשר לנסות שוב.".into()
    }
}

fn caught<T>(work: impl FnOnce() -> T) -> Result<T, Panicked> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).map_err(|_| Panicked)
}

impl App {
    pub fn new(ui: &MainWindow, store: Option<Store>, settings: Option<Settings>) -> App {
        let folders = PdfFolders::from_env();
        // A test with answers opens two for each question.
        let files = Arc::new(PdfStore::new(24));
        let downloads = Downloads::new(folders.download_root().map(Into::into), |news| on_ui(|app| app.hear(news)));
        let library = Library::new(Catalog::new(Default::default()), TagOverlay::default());
        // Identical questions in two papers are counted in both, so that the title is the sum of the cells.
        let filter = Filter { hide_duplicates: false, ..Default::default() };
        let tab_model = Rc::new(VecModel::default());
        let saver = store.clone().map(|store| {
            Saver::new(store, |e| {
                let text = format!("השמירה נכשלה: {e}");
                on_ui(move |app| app.toast(text));
            })
        });
        let app = App(Rc::new(Inner {
            ui: ui.as_weak(),
            results: RefCell::new(library.search(&filter)),
            library: RefCell::new(library),
            filter: RefCell::new(filter),
            test: RefCell::new(SheetEditor::new(SheetDoc::new(5, DEFAULT_CODE))),
            may_save_settings: Cell::new(settings.is_some()),
            settings: RefCell::new(settings.unwrap_or_default()),
            tabs: Default::default(),
            tab_model,
            pictures: Pictures::new(folders.clone(), files.clone()),
            folders,
            files,
            downloads,
            store,
            saver: RefCell::new(saver),
            save_timer: Timer::default(),
            dirty: Default::default(),
            may_save_tags: Cell::new(false),
            may_save_favourites: Cell::new(false),
            ready: Cell::new(false),
            toast_action: Default::default(),
            events: Default::default(),
            delivering: Cell::new(false),
            jobs: Default::default(),
            next_job: Cell::new(0),
            supplement: Default::default(),
            own: Default::default(),
            favourites: Default::default(),
            answers: Default::default(),
            reload: Default::default(),
        }));
        APP.set(Some(app.clone()));
        ui.global::<crate::Tabs>().set_open(app.0.tab_model.clone().into());
        app
    }

    /// Reads the archive and the saved work on another thread, then sends [`Event::Ready`].
    pub fn load(&self) {
        let store = self.0.store.clone();
        let last = self.settings().last_sheet.clone();
        let root = self.root();
        self.spawn(
            move || start(store.as_ref(), root.as_deref(), last.as_deref()),
            |app, s| {
                let Ok(s) = s else {
                    return app.toast("לא הצלחנו לטעון את המאגר. סגרו את התוכנה ופתחו אותה שוב.");
                };
                app.0.library.replace(s.library);
                app.0.supplement.replace(s.supplement);
                app.0.own.replace(s.own);
                app.0.test.replace(SheetEditor::new(s.test));
                app.0.may_save_tags.set(s.may_save_tags);
                app.0.favourites.replace(s.favourites);
                app.0.may_save_favourites.set(s.may_save_favourites);
                app.0.answers.replace(s.answers);
                app.0.ready.set(true);
                app.0.results.replace(app.library().search(&app.filter()));
                app.ui().global::<AppState>().set_ready(true);
                app.show_test_count();
                app.restore_tabs();
                app.emit(Event::Ready);
                app.emit(Event::TabActivated(app.tabs().active().id));
                if let Some(note) = s.note {
                    app.toast(note);
                }
            },
        );
    }

    /// For the harness: other exams while the program runs.
    #[cfg(feature = "harness")]
    pub fn swap_archive(&self, bundle: bagr_core::data::Bundle) {
        let overlay = self.library().overlay().clone();
        self.replace_library(Library::new(Catalog::new(bundle), overlay));
    }

    /// Reads the archive again, after something was added to the supplement, and puts it in the place of the old one.
    pub fn reload_archive(&self) {
        if !self.is_ready() || self.0.reload.get() != Reload::No {
            // Before the start is complete everything is read anyway.
            return self.0.reload.set(if self.is_ready() { Reload::Again } else { Reload::No });
        }
        self.0.reload.set(Reload::Running);
        let (root, overlay) = (self.root(), self.library().overlay().clone());
        self.spawn(
            move || {
                let archive = Archive::read(root.as_deref());
                (Library::new(archive.catalog, overlay), archive.supplement, archive.own)
            },
            |app, new| {
                let again = app.0.reload.take() == Reload::Again;
                let Ok((library, supplement, own)) = new else { return };
                // The user changed tags in the meantime, or more was added.
                if again || library.overlay() != app.library().overlay() {
                    return app.reload_archive();
                }
                app.0.supplement.replace(supplement);
                app.0.own.replace(own);
                app.replace_library(library);
            },
        );
    }

    fn replace_library(&self, new: Library) {
        let moved = Rc::new(Renumbered::new(self.library().catalog(), new.catalog()));
        let gone = |t: &crate::tabs::Tab| match t.content {
            Content::Exam(ix) => moved.exam(ix).is_none(),
            Content::Similar(q) => moved.question(q).is_none(),
            _ => false,
        };
        for tab in self.tabs().open().iter().filter(|t| gone(t)) {
            self.close_tab(tab.id);
        }
        self.0.tabs.borrow_mut().renumber(|ix| moved.exam(ix), |q| moved.question(q));
        self.0.library.replace(new);
        self.0.pictures.renumbered();
        let results = self.library().search(&self.filter());
        self.0.results.replace(results);
        self.emit(Event::ArchiveChanged(moved));
        self.emit(Event::FilterChanged);
    }

    pub fn ui(&self) -> MainWindow {
        self.0.ui.upgrade().expect("the window lives as long as the event loop")
    }

    // ---- reading ----

    /// The archive with the user's tag edits. Do not hold the borrow while calling something that edits.
    pub fn library(&self) -> Ref<'_, Library> {
        self.0.library.borrow()
    }
    pub fn filter(&self) -> Ref<'_, Filter> {
        self.0.filter.borrow()
    }
    /// Of the current filter.
    pub fn results(&self) -> Ref<'_, SearchResults> {
        self.0.results.borrow()
    }
    /// Exams and solutions that are newer than the program, as they were added.
    pub fn supplement(&self) -> Ref<'_, Vec<Entry>> {
        self.0.supplement.borrow()
    }
    /// Exams that the user added, newest first.
    pub fn own_exams(&self) -> Ref<'_, Vec<OwnExam>> {
        self.0.own.borrow()
    }
    /// `%LOCALAPPDATA%\Bagrut DB`
    pub fn root(&self) -> Option<PathBuf> {
        self.0.folders.download_root().map(Into::into)
    }
    /// The file of an exam of the user's own was written anew.
    pub fn forget_pdf(&self, id: &str) {
        if let Some(root) = self.root() {
            self.0.files.forget(&OwnExams::at(&root).pdf(id));
        }
    }
    pub fn favourites(&self) -> Ref<'_, Favourites> {
        self.0.favourites.borrow()
    }
    /// Ids of the question and its identical twins. What belongs to all of them is kept under the first.
    pub fn same_questions(&self, q: QuestionIx) -> Vec<String> {
        let lib = self.library();
        let c = lib.catalog();
        let mut all = vec![c.question(c.question(q).canonical).id.clone()];
        for t in c.twins(q).iter().chain([&q]) {
            let id = &c.question(*t).id;
            if !all.contains(id) {
                all.push(id.clone());
            }
        }
        all
    }
    /// The answer that the user gave to the question or to an identical one.
    pub fn own_answer(&self, q: QuestionIx) -> Option<OwnAnswer> {
        let answers = self.0.answers.borrow();
        self.same_questions(q).iter().find_map(|id| answers.get(id).cloned())
    }
    pub fn own_answer_pdf(&self, answer: &OwnAnswer) -> Option<PathBuf> {
        (!answer.segments.is_empty()).then(|| Some(OwnAnswers::at(&self.root()?).pdf(&answer.question)))?
    }
    /// Ids of the questions in the user's tests, the open one too, and of those in folders.
    pub fn used_questions(&self) -> Result<HashSet<String>, StateError> {
        let mut used = self.0.store.as_ref().map_or(Ok(HashSet::new()), |s| s.used_questions())?;
        used.extend(self.test().doc().sheet.question_ids());
        used.extend(self.favourites().questions().cloned());
        Ok(used)
    }
    /// The test being built.
    pub fn test(&self) -> Ref<'_, SheetEditor> {
        self.0.test.borrow()
    }
    pub fn settings(&self) -> Ref<'_, Settings> {
        self.0.settings.borrow()
    }
    /// A copy.
    pub fn tabs(&self) -> Tabs {
        self.0.tabs.borrow().clone()
    }
    pub fn is_ready(&self) -> bool {
        self.0.ready.get()
    }
    pub fn downloads(&self) -> &Downloads {
        &self.0.downloads
    }
    #[cfg(feature = "harness")]
    pub fn pictures(&self) -> &Pictures {
        &self.0.pictures
    }
    pub fn has_pdf(&self, kind: PdfKind, exam: ExamIx) -> bool {
        self.0.folders.find(kind, &self.library().catalog().exam(exam).id).is_some()
    }

    // ---- changing ----

    pub fn edit_filter(&self, edit: impl FnOnce(&mut Filter)) {
        let mut filter = self.filter().clone();
        edit(&mut filter);
        if filter != *self.filter() {
            self.0.filter.replace(filter);
            self.search_again();
        }
    }

    fn search_again(&self) {
        let results = self.library().search(&self.filter());
        self.0.results.replace(results);
        self.emit(Event::FilterChanged);
    }

    /// Every change of the test goes through here: it is saved, and undoable with [`App::undo`].
    pub fn edit_test<T>(&self, edit: impl FnOnce(&mut SheetEditor, &Library) -> T) -> T {
        let before = self.test().revision();
        let out = edit(&mut self.0.test.borrow_mut(), &self.0.library.borrow());
        if self.test().revision() != before {
            self.show_test_count();
            self.mark_dirty(|d| d.test = true);
            self.emit(Event::TestChanged);
        }
        out
    }

    /// Tags of one question, for example `lib.set_contents(q, ..)`.
    pub fn edit_tags<T>(&self, q: QuestionIx, edit: impl FnOnce(&mut Library) -> T) -> T {
        let before = self.library().overlay().clone();
        let out = edit(&mut self.0.library.borrow_mut());
        if *self.library().overlay() != before {
            self.mark_dirty(|d| d.tags = true);
            self.emit(Event::TagsChanged(q));
            self.search_again();
        }
        out
    }

    pub fn edit_favourites<T>(&self, edit: impl FnOnce(&mut Favourites) -> T) -> T {
        let before = self.favourites().clone();
        let out = edit(&mut self.0.favourites.borrow_mut());
        if *self.favourites() != before {
            self.mark_dirty(|d| d.favourites = true);
            self.emit(Event::FavouritesChanged);
        }
        out
    }

    /// Writes the user's own answer to a question, or takes it away when nothing is in it. `pdf` when it is a new one.
    pub fn set_own_answer(&self, q: QuestionIx, mut answer: OwnAnswer, pdf: Option<Vec<u8>>) {
        let Some(root) = self.root() else { return };
        let store = OwnAnswers::at(&root);
        // One that hangs on a twin stays there.
        let id = self.own_answer(q).map_or_else(|| self.same_questions(q).remove(0), |a| a.question);
        (answer.schema, answer.question) = (1, id.clone());
        let done = if answer.is_empty() { store.remove(&id) } else { store.save(&answer, pdf.as_deref()) };
        if let Err(e) = done {
            return self.toast(format!("השמירה נכשלה: {e}"));
        }
        if pdf.is_some() {
            self.0.files.forget(&store.pdf(&id));
            self.0.pictures.answer_changed();
        }
        if answer.is_empty() {
            self.0.answers.borrow_mut().remove(&id);
        } else {
            self.0.answers.borrow_mut().insert(id, answer);
        }
        self.emit(Event::AnswerChanged(q));
    }

    /// After a backup was read: what it brought is on disk, and takes the place of what is in memory.
    pub fn take_restored(&self, tags: TagOverlay, favourites: Favourites) {
        self.0.library.borrow_mut().set_overlay(tags);
        self.0.may_save_tags.set(true);
        self.0.favourites.replace(favourites);
        self.0.may_save_favourites.set(true);
        self.0.answers.replace(self.root().map(|r| OwnAnswers::at(&r).load()).unwrap_or_default());
        self.0.files.forget_all();
        self.emit(Event::FavouritesChanged);
        self.reload_archive();
    }

    pub fn edit_settings(&self, edit: impl FnOnce(&mut Settings)) {
        edit(&mut self.0.settings.borrow_mut());
        self.mark_dirty(|d| d.settings = true);
    }

    /// The item of the test that is this question or an identical one.
    pub fn in_test(&self, q: QuestionIx) -> Option<u64> {
        self.test().find_question(&self.library(), q)
    }

    pub fn add_to_test(&self, q: QuestionIx) {
        // An error means that it is already there, which is what was asked for.
        let _ = self.edit_test(|test, lib| test.add_question(lib, q, Placement::Auto));
    }

    /// Removes the question, or an identical one, and offers to undo it.
    pub fn remove_from_test(&self, q: QuestionIx) {
        if let Some(uid) = self.in_test(q) {
            self.remove_item(uid, "השאלה הוסרה מהמבחן");
        }
    }

    /// `message` says what was removed.
    pub fn remove_item(&self, uid: u64, message: &str) {
        if self.edit_test(|test, _| test.remove(uid)) {
            let after = self.test().revision();
            self.toast_with(message, "ביטול", move |app| {
                // Something else may have been changed since; then undo would take that back instead.
                if app.test().revision() == after {
                    app.undo();
                }
            });
        }
    }

    /// Puts another test in the place of the one being built, which is saved first. `save` writes the new one as well.
    pub fn open_test(&self, mut doc: SheetDoc, save: bool) {
        doc.divide(self.library().catalog());
        self.save_now();
        // Its undo would now change the wrong test.
        self.end_toast(false);
        self.0.test.replace(SheetEditor::new(doc));
        self.show_test_count();
        self.mark_dirty(|d| d.test = save);
        self.0.settings.borrow_mut().last_sheet = Some(self.test().sheet().id.clone());
        self.edit_settings(|_| ());
        self.emit(Event::TestChanged);
    }

    /// Works with the saved tests on the thread that saves, after everything that was changed until now is written.
    /// Without a folder for the user's files nothing happens.
    pub fn with_store<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Store) -> T + Send + 'static,
        done: impl FnOnce(&App, T) + 'static,
    ) {
        self.save_now();
        let id = self.job(done);
        if let Some(saver) = self.0.saver.borrow().as_ref() {
            saver.save(Job::Run(Box::new(move |store| {
                let out = work(store);
                on_ui(move |app| app.finish_job(id, out));
            })));
        }
    }

    pub fn undo(&self) -> bool {
        self.edit_test(|test, _| test.undo())
    }
    pub fn redo(&self) -> bool {
        self.edit_test(|test, _| test.redo())
    }

    // ---- tabs ----

    pub fn open_exam(&self, exam: ExamIx, background: bool) {
        self.show(Content::Exam(exam), background);
    }

    /// Goes to the tab with this content, opening it if needed.
    pub fn show(&self, content: Content, background: bool) {
        let id = self.0.tabs.borrow_mut().show(content, background);
        self.sync_tabs();
        if !background {
            if matches!(content, Content::Exam(_)) {
                self.emit(Event::ExamOpened(id));
            }
            self.emit(Event::TabActivated(id));
        }
    }

    pub fn activate(&self, id: TabId) {
        self.0.tabs.borrow_mut().activate(id);
        self.sync_tabs();
        self.emit(Event::TabActivated(id));
    }

    pub fn close_tab(&self, id: TabId) {
        let before = self.tabs().active().id;
        if self.0.tabs.borrow_mut().close(id) {
            self.sync_tabs();
            self.emit(Event::TabClosed(id));
            let now = self.tabs().active().id;
            if now != before {
                self.emit(Event::TabActivated(now));
            }
        }
    }

    pub fn reopen_tab(&self) {
        let id = self.0.tabs.borrow_mut().reopen();
        if let Some(id) = id {
            self.sync_tabs();
            self.emit(Event::TabActivated(id));
        }
    }

    pub fn next_tab(&self, forward: bool) {
        let id = self.tabs().neighbour(forward);
        self.activate(id);
    }

    fn describe(&self, tab: crate::tabs::Tab) -> TabInfo {
        match tab.content {
            Content::Exam(ix) => {
                let lib = self.library();
                let exam = lib.catalog().exam(ix);
                TabInfo {
                    id: tab.id,
                    kind: TabKind::Exam,
                    title: short_exam(exam, |c| num(c)).into(),
                    tip: match exam.own {
                        Some(_) => exam_label(exam).into(),
                        None => format!("{}, שאלון {}", exam_label(exam), num(&exam.code)).into(),
                    },
                }
            }
            Content::Similar(q) => {
                let lib = self.library();
                let question = lib.catalog().question(q);
                let label = question_label(num(question.number), question.small);
                TabInfo {
                    id: tab.id,
                    kind: TabKind::Exam,
                    title: format!("דומות ל{label}").into(),
                    tip: format!("שאלות דומות: {}", lib.source_label(q)).into(),
                }
            }
            Content::Favourites => {
                TabInfo { id: tab.id, kind: TabKind::Favourites, title: "שאלות ששמרתי".into(), tip: "".into() }
            }
            Content::Changelog => {
                TabInfo { id: tab.id, kind: TabKind::Changelog, title: "מה חדש".into(), tip: "".into() }
            }
            _ => TabInfo { id: tab.id, kind: TabKind::Settings, title: "הגדרות".into(), tip: "".into() },
        }
    }

    /// Brings the strip up to date with as few changes as possible, so that tabs which stay can slide.
    fn sync_tabs(&self) {
        let tabs = self.tabs();
        let model = &self.0.tab_model;
        let mut removed = false;
        for i in (0..model.row_count()).rev() {
            if model.row_data(i).is_some_and(|t| tabs.get(t.id).is_none()) {
                model.remove(i);
                removed = true;
            }
        }
        for (i, &tab) in tabs.open().iter().enumerate() {
            if model.row_data(i).is_none_or(|t| t.id != tab.id) {
                model.insert(i, self.describe(tab));
            }
        }
        let active = tabs.active();
        let ui = self.ui();
        let global = ui.global::<crate::Tabs>();
        let changed = global.get_active() != active.id;
        if changed {
            crate::theme::hold_still(self);
        }
        global.set_active(active.id);
        global.set_active_kind(match active.content {
            Content::Table => TabKind::Table,
            Content::Exam(_) | Content::Similar(_) => TabKind::Exam,
            Content::Favourites => TabKind::Favourites,
            Content::Test => TabKind::Test,
            Content::Settings => TabKind::Settings,
            Content::Changelog => TabKind::Changelog,
        });
        ui.global::<Overlay>().set_tip_text("".into());
        if changed || removed {
            // A field or button that went away must not keep the keyboard.
            ui.invoke_drop_focus();
        }
        if self.is_ready() {
            self.remember_tabs(&tabs);
        }
    }

    fn remember_tabs(&self, tabs: &Tabs) {
        let ids: Vec<String> = {
            let lib = self.library();
            let exams = tabs.open().iter().filter_map(|t| match t.content {
                Content::Exam(ix) => Some(lib.catalog().exam(ix).id.clone()),
                _ => None,
            });
            exams.collect()
        };
        let active = match tabs.active().content {
            Content::Exam(ix) => self.library().catalog().exam(ix).id.clone(),
            Content::Test => "test".into(),
            _ => "table".into(),
        };
        let value = serde_json::json!({ "open": ids, "active": active });
        if self.settings().extra.get("tabs") != Some(&value) {
            self.edit_settings(|s| drop(s.extra.insert("tabs".into(), value)));
        }
    }

    fn restore_tabs(&self) {
        let saved = self.settings().extra.get("tabs").cloned().unwrap_or_default();
        let exam = |id: &serde_json::Value| self.library().catalog().exam_by_id(id.as_str()?);
        {
            // Tabs opened while loading (there are none yet in practice) stay.
            let mut tabs = self.tabs();
            for ix in saved["open"].as_array().into_iter().flatten().filter_map(exam) {
                tabs.show(Content::Exam(ix), true);
            }
            if tabs.active().content == Content::Table {
                match exam(&saved["active"]) {
                    Some(ix) => drop(tabs.show(Content::Exam(ix), false)),
                    None if saved["active"] == "test" => drop(tabs.show(Content::Test, false)),
                    None => {}
                }
            }
            self.0.tabs.replace(tabs);
        }
        self.sync_tabs();
    }

    // ---- background work ----

    /// Asks for a picture, see [`crate::pictures`]. Keep the ticket for as long as the picture is wanted.
    pub fn picture(
        &self,
        subject: Subject,
        width: u32,
        done: impl FnOnce(&App, Result<Picture, NoPicture>) + 'static,
    ) -> Ticket {
        let app = self.clone();
        self.0.pictures.request(self.library().catalog(), subject, width, move |p| done(&app, p))
    }

    /// Logical pixels of the window to pixels of the screen, for [`App::picture`].
    pub fn physical(&self, length: f32) -> u32 {
        (length * self.ui().window().scale_factor()).round().max(1.0) as u32
    }

    /// Runs `work` on a thread of its own and hands the result to `done` on this one. `done` always comes: after a panic
    /// with [`Panicked`].
    pub fn spawn<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
        done: impl FnOnce(&App, Result<T, Panicked>) + 'static,
    ) {
        let id = self.job(done);
        std::thread::spawn(move || {
            let out = caught(work);
            on_ui(move |app| app.finish_job(id, out));
        });
    }

    fn job<T: 'static>(&self, done: impl FnOnce(&App, T) + 'static) -> u64 {
        let id = self.0.next_job.get();
        self.0.next_job.set(id + 1);
        let finished: Finished = Box::new(move |app, out| {
            if let Ok(out) = out.downcast::<T>() {
                done(app, *out);
            }
        });
        self.0.jobs.borrow_mut().insert(id, finished);
        id
    }

    fn finish_job<T: 'static>(&self, id: u64, out: T) {
        let finished = self.0.jobs.borrow_mut().remove(&id);
        if let Some(f) = finished {
            f(self, Box::new(out));
        }
    }

    /// Open PDFs, shared with the pictures; `bagr_pdf::export` wants it.
    pub fn pdf_files(&self) -> Arc<PdfStore> {
        self.0.files.clone()
    }

    /// Where the questions of the test and their answers are, as `bagr_pdf::export` wants it, to be moved to another thread.
    pub fn test_sources(&self) -> impl Resolver + Send + use<> {
        let (test, lib) = (self.test(), self.library());
        let c = lib.catalog();
        let (mut map, mut answers) = (HashMap::new(), HashMap::new());
        for (_, question) in test.sheet().items.iter().flat_map(Item::questions) {
            let Some(ix) = c.question_by_id(question) else { continue };
            if let Some(own) = self.own_answer(ix) {
                let pdf = self.own_answer_pdf(&own);
                let answer = AnswerSource::Own { text: own.text, pdf, segments: own.segments };
                answers.insert(question.to_owned(), answer);
            } else if let Some(s) = c.question_solution(ix)
                && let Some(segments) = s.solution.answer_without_number(s.number, s.small)
            {
                let answer = match self.0.folders.find(PdfKind::Solution, &c.exam(s.exam).id) {
                    Some(pdf) => AnswerSource::Here { pdf, segments },
                    None => AnswerSource::Missing,
                };
                answers.insert(question.to_owned(), answer);
            }
            let Some(pdf) = self.0.folders.find(PdfKind::Exam, &c.exam(c.question(ix).exam).id) else { continue };
            let segments = c.question(ix).segments.clone();
            map.insert(question.to_owned(), QuestionSource { pdf, segments, label: lib.source_label(ix) });
        }
        TestSources { questions: map, answers }
    }

    /// Downloads the PDF unless it is here or on its way. [`Event::PdfArrived`] or `PdfFailed` follows.
    pub fn fetch(&self, kind: PdfKind, exam: ExamIx) {
        if !self.has_pdf(kind, exam) {
            let request = self.request(kind, exam);
            self.0.downloads.add(request, true);
        }
    }

    fn request(&self, kind: PdfKind, exam: ExamIx) -> Option<Request> {
        let lib = self.library();
        match kind {
            // Nobody else has those of the user.
            PdfKind::Exam => Some(lib.catalog().exam(exam)).filter(|e| e.own.is_none()).map(Request::from),
            PdfKind::Solution => lib.catalog().exam_solution(exam).map(Request::from),
        }
    }

    /// Everything in the archive that is not on this computer.
    pub fn missing(&self) -> Vec<Request> {
        let count = self.library().catalog().exams().len() as u32;
        let all = (0..count).map(ExamIx).flat_map(|e| [(PdfKind::Exam, e), (PdfKind::Solution, e)]);
        all.filter(|&(k, e)| k == PdfKind::Exam || self.library().catalog().exam_solution(e).is_some())
            .filter(|&(k, e)| !self.has_pdf(k, e))
            .filter_map(|(k, e)| self.request(k, e))
            .collect()
    }

    pub fn fetch_missing(&self) {
        self.0.downloads.add(self.missing(), false);
    }

    pub fn stop_downloads(&self) {
        self.0.downloads.stop();
    }

    fn hear(&self, news: News) {
        let ui = self.ui();
        let state = ui.global::<AppState>();
        match news {
            News::Progress(s) => {
                state.set_downloading(true);
                state.set_download_part(((s.done as f32 + s.part) / s.total.max(1) as f32).clamp(0.0, 1.0));
                let at = (s.done + 1).min(s.total);
                state.set_download_text(match s.total {
                    1 => "מורידים קובץ אחד".into(),
                    n => format!("מורידים קובץ {} מתוך {}", num(at), num(n)).into(),
                });
                self.emit(Event::DownloadsChanged);
            }
            News::Arrived(kind, id) => {
                let ix = self.library().catalog().exam_by_id(&id);
                if let Some(ix) = ix {
                    self.emit(Event::PdfArrived(kind, ix));
                }
            }
            News::Failed(kind, id, error) => {
                if error == DownloadError::Mismatch {
                    // The Ministry replaced the file: a new exam can be read again.
                    crate::updates::read_again(self, &id);
                }
                let ix = self.library().catalog().exam_by_id(&id);
                if let Some(ix) = ix {
                    self.emit(Event::PdfFailed(kind, ix, error));
                }
            }
            News::Idle { gave_up } => {
                // A new one may have started in the meantime.
                state.set_downloading(self.0.downloads.is_busy());
                if gave_up {
                    self.toast("ההורדה נעצרה: אין חיבור לאתר משרד החינוך.");
                }
                self.emit(Event::DownloadsChanged);
            }
        }
    }

    // ---- messages ----

    pub fn toast(&self, text: impl Into<slint::SharedString>) {
        self.show_toast(text.into(), "".into(), None);
    }

    /// With a button, for example `ביטול`.
    pub fn toast_with(&self, text: &str, action: &str, run: impl FnOnce(&App) + 'static) {
        self.show_toast(text.into(), action.into(), Some(Box::new(run)));
    }

    fn show_toast(&self, text: slint::SharedString, action: slint::SharedString, run: Option<Undo>) {
        self.0.toast_action.replace(run);
        let ui = self.ui();
        let o = ui.global::<Overlay>();
        // Off and on again restarts the time of the message that is replaced.
        o.set_toast_shown(false);
        o.set_toast_text(text);
        o.set_toast_action(action);
        Timer::single_shot(Duration::ZERO, move || ui.global::<Overlay>().set_toast_shown(true));
    }

    pub fn end_toast(&self, run_action: bool) {
        self.ui().global::<Overlay>().set_toast_shown(false);
        let action = self.0.toast_action.take();
        if let (true, Some(run)) = (run_action, action) {
            run(self);
        }
    }

    // ---- events and saving ----

    pub fn emit(&self, event: Event) {
        self.0.events.borrow_mut().push_back(event);
        if self.0.delivering.replace(true) {
            return;
        }
        loop {
            let next = self.0.events.borrow_mut().pop_front();
            let Some(event) = next else { break };
            screens::on_event(self, &event);
        }
        self.0.delivering.set(false);
    }

    fn show_test_count(&self) {
        let count = self.test().sheet().items.iter().filter(|i| i.number().is_some()).count();
        self.ui().global::<crate::Tabs>().set_test_count(count as i32);
    }

    fn mark_dirty(&self, what: impl FnOnce(&mut Dirty)) {
        let mut d = self.0.dirty.get();
        what(&mut d);
        let since = *d.since.get_or_insert_with(Instant::now);
        self.0.dirty.set(d);
        let wait = SAVE_AFTER.min(SAVE_AT_LEAST.saturating_sub(since.elapsed()));
        let app = self.clone();
        self.0.save_timer.start(TimerMode::SingleShot, wait, move || app.save_now());
    }

    pub fn save_now(&self) {
        let dirty = self.0.dirty.take();
        let saver = self.0.saver.borrow();
        let Some(saver) = saver.as_ref() else { return };
        if dirty.test && self.is_ready() {
            let doc = self.test().doc().clone();
            if self.settings().last_sheet.as_ref() != Some(&doc.sheet.id) {
                self.0.settings.borrow_mut().last_sheet = Some(doc.sheet.id.clone());
                if self.0.may_save_settings.get() {
                    saver.save(Job::Settings(self.settings().clone()));
                }
            }
            saver.save(Job::Sheet(Box::new(doc)));
        }
        if dirty.tags && self.0.may_save_tags.get() {
            saver.save(Job::Tags(self.library().overlay().clone()));
        }
        if dirty.favourites && self.0.may_save_favourites.get() {
            saver.save(Job::Favourites(self.favourites().clone()));
        }
        if dirty.settings && self.0.may_save_settings.get() {
            saver.save(Job::Settings(self.settings().clone()));
        }
    }

    /// The last thing before the program ends.
    pub fn finish(&self) {
        self.0.save_timer.stop();
        self.save_now();
        self.0.downloads.stop();
        if let Some(mut saver) = self.0.saver.take() {
            saver.finish();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_work_does_not_stop_the_start() {
        let dir = std::env::temp_dir().join(format!("bagrut-db-start-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sheets")).unwrap();
        let store = Store::at(&dir);
        let fresh = start(Some(&store), None, Some("gone"));
        assert!(fresh.note.is_none() && fresh.may_save_tags && fresh.library.catalog().exams().len() > 50);

        std::fs::write(dir.join("tag-edits.json"), "{ no").unwrap();
        std::fs::write(dir.join("sheets/x.json"), "[]").unwrap();
        let s = start(Some(&store), None, Some("x"));
        assert!(s.note.is_some() && s.may_save_tags, "the damaged files were set aside, so saving is safe");
        assert_ne!(s.test.sheet.id, "x");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);

        // Something that cannot be read at all is left alone.
        let _ = std::fs::remove_file(dir.join("tag-edits.json"));
        std::fs::create_dir(dir.join("tag-edits.json")).unwrap();
        assert!(!start(Some(&store), None, None).may_save_tags);
        let _ = std::fs::remove_dir_all(dir);
    }
}
