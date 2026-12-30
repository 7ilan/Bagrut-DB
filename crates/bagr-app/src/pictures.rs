//! Pictures of questions, solutions and test pages, drawn on background threads.
//!
//! Ask with [`crate::app::App::picture`] and keep the [`Ticket`]. Dropping it cancels, so a row that scrolls away
//! drops its ticket and the work is skipped. The newest request is served first.

use std::cell::RefCell;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use bagr_core::catalog::{Catalog, ExamIx, QuestionIx, Small};
use bagr_core::geom::Segment;
use bagr_core::pdfs::{PdfFolders, PdfKind};
use bagr_pdf::{Bitmap, BitmapCache, Exported, PdfStore, QuestionBitmap, render_question};
use slint::{Image, Rgb8Pixel, SharedPixelBuffer};

#[derive(Clone)]
pub enum Subject {
    /// The cut question. `width` is that of its text column.
    Question(QuestionIx),
    /// A page of the official solution, counted from 0. Pages that must stay hidden give [`NoPicture::Hidden`]; the last page is cut
    /// off where it has to be.
    SolutionPage(ExamIx, u32),
    /// The official answer to the question with this number in that exam, without the answers beside it. Hidden if there is
    /// none.
    Answer(ExamIx, u32, Option<Small>),
    /// One part of the user's own answer to a question, counted from 0: the file and the place in it.
    OwnAnswer(QuestionIx, u32, PathBuf, Segment),
    /// A page of the test as it will be printed.
    TestPage(Arc<Exported>, usize),
}

/// A finished picture. `image` is cheap to clone; the pixels are shared with the cache.
#[derive(Clone)]
pub struct Picture {
    pub image: Image,
    pub width: u32,
    pub height: u32,
    /// Where the text column lies in the picture: something may stick out beside it.
    pub column_x: u32,
    pub column_width: u32,
}

impl From<&Pixels> for Picture {
    fn from(p: &Pixels) -> Picture {
        Picture {
            width: p.buffer.width(),
            height: p.buffer.height(),
            column_x: p.column_x,
            column_width: p.column_width,
            image: Image::from_rgb8(p.buffer.clone()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoPicture {
    /// The PDF is not on this computer; `App::fetch` downloads it.
    NotHere,
    /// No such page, or one that may not be shown.
    Hidden,
    Broken(String),
}

/// Keeps a request alive.
#[must_use = "dropping the ticket cancels the request"]
pub struct Ticket {
    id: u64,
    cancelled: Arc<AtomicBool>,
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
        // Tickets in thread locals go when the program ends, perhaps after `WAITING`.
        let _ = WAITING.try_with(|w| w.borrow_mut().remove(&self.id));
    }
}

type Done = Box<dyn FnOnce(Result<Picture, NoPicture>)>;
thread_local!(static WAITING: RefCell<HashMap<u64, Done>> = RefCell::default());

/// Opaque pixels, a quarter smaller than with alpha.
#[derive(Clone)]
struct Pixels {
    buffer: SharedPixelBuffer<Rgb8Pixel>,
    column_x: u32,
    column_width: u32,
}

impl Pixels {
    fn new(b: &QuestionBitmap, height: u32) -> Pixels {
        let Bitmap { width, rgba, .. } = &b.bitmap;
        let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(*width, height);
        for (to, from) in buffer.make_mut_slice().iter_mut().zip(rgba.as_chunks::<4>().0) {
            *to = Rgb8Pixel { r: from[0], g: from[1], b: from[2] };
        }
        Pixels { buffer, column_x: b.column_x, column_width: b.column_width }
    }
    fn bytes(&self) -> usize {
        self.buffer.width() as usize * self.buffer.height() as usize * 3
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Key {
    /// Of the archive that the numbers belong to.
    archive: u32,
    kind: u8,
    of: u32,
    page: u32,
    width: u32,
}

/// Least recently used pictures go first.
struct Cache {
    limit: usize,
    bytes: usize,
    clock: u64,
    entries: HashMap<Key, (u64, Pixels)>,
}

impl Cache {
    fn get(&mut self, key: &Key) -> Option<Pixels> {
        self.clock += 1;
        let (used, pixels) = self.entries.get_mut(key)?;
        *used = self.clock;
        Some(pixels.clone())
    }
    fn put(&mut self, key: Key, pixels: Pixels) {
        if pixels.bytes() > self.limit {
            return;
        }
        self.clock += 1;
        self.bytes += pixels.bytes();
        if let Some((_, old)) = self.entries.insert(key, (self.clock, pixels)) {
            self.bytes -= old.bytes();
        }
        while self.bytes > self.limit {
            let Some(oldest) = self.entries.iter().min_by_key(|(_, (used, _))| *used).map(|(k, _)| k.clone()) else {
                break;
            };
            if let Some((_, old)) = self.entries.remove(&oldest) {
                self.bytes -= old.bytes();
            }
        }
    }
}

enum What {
    Question(Vec<Segment>),
    /// Page and, for the last page of some solutions, how much of it may be shown, in points.
    Page(u32, Option<f32>),
    Test(Arc<Exported>, usize),
}

struct Job {
    id: u64,
    cancelled: Arc<AtomicBool>,
    key: Option<Key>,
    pdf: Option<(PdfKind, String)>,
    /// The file itself, when it is none of the archive.
    path: Option<PathBuf>,
    what: What,
    width: u32,
}

struct Shared {
    folders: PdfFolders,
    files: Arc<PdfStore>,
    cache: Mutex<Cache>,
    /// Test pages are recognised by their content, so an edit draws only the pages that changed.
    test_pages: BitmapCache,
    queue: Mutex<Vec<Job>>,
    wake: Condvar,
}

pub struct Pictures {
    shared: Arc<Shared>,
    next: std::cell::Cell<u64>,
    archive: std::cell::Cell<u32>,
}

/// How many of the next drawings should panic, for tests.
#[cfg(any(test, feature = "harness"))]
pub static PANICS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

const CACHE_BYTES: usize = 72 << 20;
const TEST_BYTES: usize = 24 << 20;

impl Pictures {
    pub fn new(folders: PdfFolders, files: Arc<PdfStore>) -> Pictures {
        let shared = Arc::new(Shared {
            folders,
            files,
            cache: Mutex::new(Cache { limit: CACHE_BYTES, bytes: 0, clock: 0, entries: HashMap::new() }),
            test_pages: BitmapCache::new(TEST_BYTES),
            queue: Mutex::default(),
            wake: Condvar::new(),
        });
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 4);
        for n in 0..threads {
            let shared = shared.clone();
            let run = move || shared.work();
            let _ = std::thread::Builder::new().name(format!("pictures-{n}")).spawn(run);
        }
        Pictures { shared, next: Default::default(), archive: Default::default() }
    }

    /// The archive changed, and with it the numbers of exams and questions.
    pub fn renumbered(&self) {
        self.archive.set(self.archive.get() + 1);
        let mut cache = self.shared.cache.lock().unwrap();
        cache.entries.clear();
        cache.bytes = 0;
    }

    /// The pictures of own answers are of files that are not the same any more.
    pub fn answer_changed(&self) {
        let mut cache = self.shared.cache.lock().unwrap();
        let gone: usize = cache.entries.iter().filter(|(k, _)| k.kind == 4).map(|(_, (_, p))| p.bytes()).sum();
        cache.entries.retain(|k, _| k.kind != 4);
        cache.bytes -= gone;
    }

    /// `width` in pixels of the screen. `done` is called at once if the picture is in the cache, else later, on this
    /// thread; it is not called if the ticket is dropped first.
    pub fn request(
        &self,
        catalog: &Catalog,
        subject: Subject,
        width: u32,
        done: impl FnOnce(Result<Picture, NoPicture>) + 'static,
    ) -> Ticket {
        let id = self.next.get();
        self.next.set(id + 1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let ticket = Ticket { id, cancelled: cancelled.clone() };
        let width = width.clamp(16, 4096);
        let archive = self.archive.get();
        let key = |kind, of, page| Some(Key { archive, kind, of, page, width });
        let exam_pdf = |kind, exam: ExamIx| Some((kind, catalog.exam(exam).id.clone()));
        let mut path = None;
        let (key, pdf, what) = match subject {
            Subject::OwnAnswer(q, part, file, segment) => {
                path = Some(file);
                (key(4, q.0, part), None, What::Question(vec![segment]))
            }
            Subject::Question(q) => {
                let question = catalog.question(q);
                (key(0, q.0, 0), exam_pdf(PdfKind::Exam, question.exam), What::Question(question.segments.clone()))
            }
            Subject::SolutionPage(e, page) => {
                let Some(s) = catalog.exam_solution(e).filter(|s| s.show_pages().contains(&page)) else {
                    done(Err(NoPicture::Hidden));
                    return ticket;
                };
                let bottom = s.show_bottom().filter(|_| page == *s.show_pages().end());
                (key(2, e.0, page), exam_pdf(PdfKind::Solution, e), What::Page(page, bottom))
            }
            Subject::Answer(e, number, small) => {
                let Some(parts) = catalog.exam_solution(e).and_then(|s| s.answer(number, small)) else {
                    done(Err(NoPicture::Hidden));
                    return ticket;
                };
                (
                    key(3, e.0, number + 1000 * small.map_or(0, |s| s.n)),
                    exam_pdf(PdfKind::Solution, e),
                    What::Question(parts.to_vec()),
                )
            }
            Subject::TestPage(test, page) => (None, None, What::Test(test, page)),
        };
        if let Some(p) = key.as_ref().and_then(|k| self.shared.cache.lock().unwrap().get(k)) {
            done(Ok(Picture::from(&p)));
            return ticket;
        }
        WAITING.with_borrow_mut(|w| w.insert(id, Box::new(done)));
        self.shared.queue.lock().unwrap().push(Job { id, cancelled, key, pdf, path, what, width });
        self.shared.wake.notify_one();
        ticket
    }

    /// How many requests nobody has started on; for tests.
    #[cfg(feature = "harness")]
    pub fn waiting(&self) -> usize {
        self.shared.queue.lock().unwrap().len()
    }
    #[cfg(feature = "harness")]
    pub fn cached_bytes(&self) -> usize {
        self.shared.cache.lock().unwrap().bytes
    }
}

impl Shared {
    fn work(&self) {
        loop {
            let job = {
                let mut queue = self.queue.lock().unwrap();
                loop {
                    queue.retain(|j| !j.cancelled.load(Ordering::Relaxed));
                    match queue.pop() {
                        Some(j) => break j,
                        None => queue = self.wake.wait(queue).unwrap(),
                    }
                }
            };
            let result = self.draw_safely(&job);
            let id = job.id;
            // Fails only while the program is closing.
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(done) = WAITING.with_borrow_mut(|w| w.remove(&id)) {
                    done(result.as_ref().map(Picture::from).map_err(Clone::clone));
                }
            });
        }
    }

    /// The PDF reader may panic on an odd file. Then this picture fails, and the thread goes on with the next.
    fn draw_safely(&self, job: &Job) -> Result<Pixels, NoPicture> {
        let drawn = catch_unwind(AssertUnwindSafe(|| {
            #[cfg(any(test, feature = "harness"))]
            if PANICS.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1)).is_ok() {
                panic!("asked for by a test");
            }
            self.draw(job)
        }));
        drawn.unwrap_or_else(|_| Err(NoPicture::Broken("the renderer panicked".into())))
    }

    fn draw(&self, job: &Job) -> Result<Pixels, NoPicture> {
        // The same picture may have been asked for twice.
        if let Some(p) = job.key.as_ref().and_then(|k| self.cache.lock().unwrap().get(k)) {
            return Ok(p);
        }
        let file = || {
            if let Some(path) = &job.path {
                return self.files.open(path).map_err(|e| NoPicture::Broken(e.to_string()));
            }
            let (kind, id) = job.pdf.as_ref().ok_or(NoPicture::NotHere)?;
            let path: PathBuf = self.folders.find(*kind, id).ok_or(NoPicture::NotHere)?;
            self.files.open(&path).map_err(|e| NoPicture::Broken(e.to_string()))
        };
        let whole = |b: Bitmap| QuestionBitmap { column_x: 0, column_width: b.width, bitmap: b };
        let pixels = match &job.what {
            What::Question(segments) => {
                let b = render_question(&file()?, segments, job.width);
                Pixels::new(&b, b.bitmap.height)
            }
            What::Page(page, bottom) => {
                let file = file()?;
                let (w, _) = file.page_size(*page as usize).ok_or(NoPicture::Hidden)?;
                let b = file.render_page(*page as usize, job.width).ok_or(NoPicture::Hidden)?;
                let cut = bottom.map_or(b.height, |y| (y * job.width as f32 / w).ceil() as u32);
                let height = cut.clamp(1, b.height);
                Pixels::new(&whole(b), height)
            }
            What::Test(test, page) => {
                let b = self.test_pages.sheet_page(test, *page, job.width).ok_or(NoPicture::Hidden)?;
                return Ok(Pixels::new(&b, b.bitmap.height));
            }
        };
        if let Some(k) = &job.key {
            self.cache.lock().unwrap().put(k.clone(), pixels.clone());
        }
        Ok(pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixels(w: u32, h: u32) -> Pixels {
        let bitmap = Bitmap { width: w, height: h, rgba: vec![7; (w * h * 4) as usize] };
        Pixels::new(&QuestionBitmap { bitmap, column_x: 0, column_width: w }, h)
    }
    fn key(of: u32) -> Key {
        Key { archive: 0, kind: 0, of, page: 0, width: 10 }
    }

    #[test]
    fn cache_is_bounded_and_forgets_the_oldest() {
        let mut c = Cache { limit: 700, bytes: 0, clock: 0, entries: HashMap::new() };
        c.put(key(1), pixels(10, 10));
        c.put(key(2), pixels(10, 10));
        assert!(c.get(&key(1)).is_some());
        c.put(key(3), pixels(10, 10));
        assert!(c.get(&key(2)).is_none() && c.get(&key(1)).is_some() && c.get(&key(3)).is_some());
        c.put(key(3), pixels(10, 5));
        assert_eq!(c.bytes, 450);
        c.put(key(4), pixels(100, 100));
        assert!(c.get(&key(4)).is_none() && c.bytes == 450, "too large to keep");
    }

    #[test]
    fn a_panic_costs_one_picture() {
        let shared = Shared {
            folders: PdfFolders::new(None, None, None),
            files: Arc::new(PdfStore::new(1)),
            cache: Mutex::new(Cache {
                limit: 700,
                bytes: 0,
                clock: 0,
                entries: HashMap::from([(key(1), (0, pixels(2, 2)))]),
            }),
            test_pages: BitmapCache::new(1),
            queue: Mutex::default(),
            wake: Condvar::new(),
        };
        let what = What::Question(Vec::new());
        let job = Job { id: 0, cancelled: Arc::default(), key: Some(key(1)), pdf: None, path: None, what, width: 10 };
        PANICS.store(1, Ordering::Relaxed);
        assert!(matches!(shared.draw_safely(&job), Err(NoPicture::Broken(_))));
        assert!(shared.draw_safely(&job).is_ok(), "the next one is drawn, and no lock is poisoned");
    }

    #[test]
    fn cut_pages_lose_their_bottom() {
        let bitmap = Bitmap { width: 2, height: 3, rgba: (0..24).collect() };
        let p = Pixels::new(&QuestionBitmap { bitmap, column_x: 0, column_width: 2 }, 2);
        assert_eq!((p.buffer.height(), p.buffer.as_slice()[3]), (2, Rgb8Pixel { r: 12, g: 13, b: 14 }));
    }
}
