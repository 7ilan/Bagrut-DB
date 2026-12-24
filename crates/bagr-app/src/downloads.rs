//! Fetching missing PDFs one after the other, on one thread that exists only while there is work.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bagr_core::download::{DownloadError, POLITE_DELAY, Progress, Request, Transport, download};
use bagr_core::pdfs::PdfKind;

/// What the user interface is told, on the downloading thread.
#[derive(Debug, Clone, PartialEq)]
pub enum News {
    /// At most four times a second.
    Progress(Status),
    Arrived(PdfKind, String),
    Failed(PdfKind, String, DownloadError),
    /// Nothing left to do. `gave_up` = the network failed several times in a row and the rest was dropped.
    Idle {
        gave_up: bool,
    },
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Status {
    /// The one being fetched.
    pub current: Option<(PdfKind, String)>,
    /// 0 to 1.
    pub part: f32,
    /// Finished and in all since the queue was last empty.
    pub done: usize,
    pub total: usize,
}

#[derive(Default)]
struct State {
    queue: VecDeque<Request>,
    status: Status,
    running: bool,
}

type Tell = Arc<dyn Fn(News) + Send + Sync>;
type MakeTransport = Arc<dyn Fn() -> Result<Box<dyn Transport>, DownloadError> + Send + Sync>;

pub struct Downloads {
    state: Arc<Mutex<State>>,
    cancel: Arc<AtomicBool>,
    root: Option<PathBuf>,
    delay: Duration,
    transport: MakeTransport,
    tell: Tell,
}

const GIVE_UP_AFTER: u32 = 3;
const TELL_EVERY: Duration = Duration::from_millis(250);

fn same(r: &Request, of: &Option<(PdfKind, String)>) -> bool {
    of.as_ref().is_some_and(|(kind, id)| *kind == r.kind() && id == r.exam_id())
}

impl Downloads {
    pub fn new(root: Option<PathBuf>, tell: impl Fn(News) + Send + Sync + 'static) -> Downloads {
        Downloads {
            state: Arc::default(),
            cancel: Arc::default(),
            root,
            delay: POLITE_DELAY,
            transport: Arc::new(|| Ok(Box::new(bagr_core::download::WinHttp::default()) as Box<dyn Transport>)),
            tell: Arc::new(tell),
        }
    }

    pub fn status(&self) -> Status {
        self.state.lock().unwrap().status.clone()
    }
    pub fn is_busy(&self) -> bool {
        self.state.lock().unwrap().running
    }
    /// Being fetched or in the queue.
    pub fn is_coming(&self, kind: PdfKind, id: &str) -> bool {
        let s = self.state.lock().unwrap();
        s.status.current.as_ref().is_some_and(|(k, i)| *k == kind && i == id)
            || s.queue.iter().any(|r| r.kind() == kind && r.exam_id() == id)
    }

    /// `urgent` goes to the front: the user is waiting for it.
    pub fn add(&self, requests: impl IntoIterator<Item = Request>, urgent: bool) {
        let Some(root) = self.root.clone() else {
            for r in requests {
                (self.tell)(News::Failed(r.kind(), r.exam_id().into(), DownloadError::Disk("no folder".into())));
            }
            return;
        };
        let mut s = self.state.lock().unwrap();
        for r in requests {
            if same(&r, &s.status.current) {
                continue;
            }
            let queued = s.queue.iter().position(|q| q.kind() == r.kind() && q.exam_id() == r.exam_id());
            match (queued, urgent) {
                (Some(_), false) => continue,
                (Some(at), true) => drop(s.queue.remove(at)),
                (None, _) => s.status.total += 1,
            }
            if urgent { s.queue.push_front(r) } else { s.queue.push_back(r) }
        }
        if s.running || s.queue.is_empty() {
            return;
        }
        s.running = true;
        self.cancel.store(false, Ordering::Relaxed);
        let worker = Worker {
            state: self.state.clone(),
            cancel: self.cancel.clone(),
            root,
            delay: self.delay,
            tell: self.tell.clone(),
        };
        let transport = self.transport.clone();
        let started = std::thread::Builder::new().name("downloads".into()).spawn(move || worker.run(transport));
        if started.is_err() {
            s.running = false;
        }
    }

    pub fn stop(&self) {
        self.state.lock().unwrap().queue.clear();
        self.cancel.store(true, Ordering::Relaxed);
    }
}

struct Worker {
    state: Arc<Mutex<State>>,
    cancel: Arc<AtomicBool>,
    root: PathBuf,
    delay: Duration,
    tell: Tell,
}

impl Worker {
    fn run(self, transport: MakeTransport) {
        let transport = transport();
        let mut errors = 0;
        let mut first = true;
        loop {
            let gave_up = errors >= GIVE_UP_AFTER;
            let next = {
                let mut s = self.state.lock().unwrap();
                if gave_up || self.cancel.load(Ordering::Relaxed) {
                    s.queue.clear();
                }
                let next = s.queue.pop_front();
                s.status.current = next.as_ref().map(|r| (r.kind(), r.exam_id().to_owned()));
                s.status.part = 0.0;
                if next.is_none() {
                    // Under the same lock as the check, so that a request added now starts a new thread.
                    *s = State::default();
                }
                next
            };
            let Some(request) = next else {
                (self.tell)(News::Idle { gave_up });
                return;
            };
            self.progress();
            if !std::mem::take(&mut first) {
                self.pause();
            }
            let result = match &transport {
                Ok(t) => self.fetch(t.as_ref(), &request),
                Err(e) => Err(e.clone()),
            };
            let (kind, id) = (request.kind(), request.exam_id().to_owned());
            errors = if matches!(result, Err(DownloadError::Network(_))) { errors + 1 } else { 0 };
            {
                let mut s = self.state.lock().unwrap();
                s.status.current = None;
                s.status.done += 1;
            }
            match result {
                Ok(()) => (self.tell)(News::Arrived(kind, id)),
                Err(DownloadError::Cancelled) => {}
                Err(e) => (self.tell)(News::Failed(kind, id, e)),
            }
        }
    }

    fn fetch(&self, transport: &dyn Transport, request: &Request) -> Result<(), DownloadError> {
        let mut told = Instant::now();
        let mut report =
            download(transport, std::slice::from_ref(request), &self.root, Duration::ZERO, &self.cancel, &mut |p| {
                if let Progress::Received { bytes, of, .. } = p {
                    self.state.lock().unwrap().status.part = bytes as f32 / of.max(1) as f32;
                    if told.elapsed() >= TELL_EVERY {
                        told = Instant::now();
                        self.progress();
                    }
                }
            });
        match (report.done.is_empty(), report.failed.pop()) {
            (false, _) => Ok(()),
            (_, Some((_, e))) => Err(e),
            _ => Err(DownloadError::Cancelled),
        }
    }

    fn progress(&self) {
        let status = self.state.lock().unwrap().status.clone();
        (self.tell)(News::Progress(status));
    }

    fn pause(&self) {
        let end = Instant::now() + self.delay;
        while Instant::now() < end && !self.cancel.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(20).min(self.delay));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, channel};

    use bagr_core::catalog::{Catalog, ExamIx};
    use bagr_core::download::Sink;

    use super::*;

    /// Every address answers with the same bytes, or an error.
    struct Fake(Result<&'static [u8], DownloadError>);
    impl Transport for Fake {
        fn get(&self, _: &str, sink: &mut Sink<'_>) -> Result<(), DownloadError> {
            sink(self.0.clone()?)
        }
    }

    fn service(answer: Result<&'static [u8], DownloadError>) -> (Downloads, Receiver<News>, PathBuf) {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("bagrut-db-downloads-{}-{n}", std::process::id()));
        let (tell, news) = channel();
        let tell = Mutex::new(tell);
        let mut d = Downloads::new(Some(root.clone()), move |n| drop(tell.lock().unwrap().send(n)));
        d.delay = Duration::ZERO;
        d.transport = Arc::new(move || Ok(Box::new(Fake(answer.clone())) as Box<dyn Transport>));
        (d, news, root)
    }

    fn requests(n: u32) -> Vec<Request> {
        let c = Catalog::embedded();
        (0..n).map(|i| Request::from(c.exam(ExamIx(i)))).collect()
    }

    fn until_idle(news: &Receiver<News>) -> Vec<News> {
        let mut all = Vec::new();
        while !matches!(all.last(), Some(News::Idle { .. })) {
            all.push(news.recv_timeout(Duration::from_secs(20)).expect("no news"));
        }
        all.retain(|n| !matches!(n, News::Progress(_)));
        all
    }

    #[test]
    fn a_wrong_file_is_refused_and_the_rest_goes_on() {
        let (d, news, root) = service(Ok(b"not the exam"));
        d.add(requests(5), false);
        let all = until_idle(&news);
        assert_eq!(all.len(), 6);
        assert!(all[..5].iter().all(|n| matches!(n, News::Failed(_, _, DownloadError::Mismatch))), "{all:?}");
        assert_eq!(all[5], News::Idle { gave_up: false });
        assert!(!d.is_busy() && d.status() == Status::default());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn no_network_gives_up_and_can_be_tried_again() {
        let (d, news, root) = service(Err(DownloadError::Network("down".into())));
        for _ in 0..2 {
            d.add(requests(9), false);
            let all = until_idle(&news);
            assert_eq!((all.len(), all.last()), (4, Some(&News::Idle { gave_up: true })));
        }
        let _ = std::fs::remove_dir_all(root);
    }
}
