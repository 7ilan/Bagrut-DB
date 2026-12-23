//! Fetching missing PDFs of exams and solutions, one at a time.
//!
//! [`download`] blocks, so run it on a thread of its own. Requests can only be made from the catalog, so no
//! other address is ever contacted; redirects are not followed.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::catalog::Solution;
use crate::data::Exam;
use crate::pdfs::PdfKind;

/// What to fetch and what has to arrive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    kind: PdfKind,
    exam_id: String,
    url: String,
    sha256: String,
    bytes: u64,
}

impl Request {
    pub fn kind(&self) -> PdfKind {
        self.kind
    }
    pub fn exam_id(&self) -> &str {
        &self.exam_id
    }
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}

impl From<&Exam> for Request {
    fn from(e: &Exam) -> Self {
        Request {
            kind: PdfKind::Exam,
            exam_id: e.id.clone(),
            url: e.url.clone(),
            sha256: e.sha256.clone(),
            bytes: e.bytes,
        }
    }
}

impl From<&Solution> for Request {
    fn from(s: &Solution) -> Self {
        let e = s.entry();
        Request {
            kind: PdfKind::Solution,
            exam_id: e.exam_id.clone(),
            url: e.url.clone(),
            sha256: e.sha256.clone(),
            bytes: e.bytes,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadError {
    NotHttps,
    Network(String),
    Status(u32),
    /// What arrived is not the file the manifest describes.
    Mismatch,
    Disk(String),
    Cancelled,
}

impl std::fmt::Display for DownloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DownloadError::NotHttps => f.write_str("the address is not https"),
            DownloadError::Network(e) => write!(f, "network: {e}"),
            DownloadError::Status(s) => write!(f, "the server answered {s}"),
            DownloadError::Mismatch => f.write_str("the file differs from the expected one"),
            DownloadError::Disk(e) => write!(f, "disk: {e}"),
            DownloadError::Cancelled => f.write_str("cancelled"),
        }
    }
}
impl std::error::Error for DownloadError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress<'a> {
    /// `index` counts from 0.
    Started {
        index: usize,
        count: usize,
        exam_id: &'a str,
    },
    Received {
        index: usize,
        bytes: u64,
        of: u64,
    },
    Finished {
        index: usize,
        exam_id: &'a str,
    },
    Failed {
        index: usize,
        exam_id: &'a str,
        error: &'a DownloadError,
    },
}

/// Positions in the list of requests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// Now on disk and verified, including those that already were.
    pub done: Vec<usize>,
    pub failed: Vec<(usize, DownloadError)>,
    /// Not attempted: cancelled, or given up after repeated network errors.
    pub not_tried: Vec<usize>,
}

/// Receives a piece of the body; an error stops the transfer.
pub type Sink<'a> = dyn FnMut(&[u8]) -> Result<(), DownloadError> + 'a;

/// How bytes are fetched; replaced in tests.
pub trait Transport {
    /// GETs `url` and passes the body of a 200 answer to `sink`.
    fn get(&self, url: &str, sink: &mut Sink<'_>) -> Result<(), DownloadError>;
}

/// Pause between two files, to go easy on the server.
pub const POLITE_DELAY: Duration = Duration::from_millis(1500);
/// After this many network errors in a row the rest is not tried.
const GIVE_UP_AFTER: u32 = 3;

/// Downloads to `pdf/{exam_id}.pdf` and `solutions/{exam_id}.pdf` under `root`, normally
/// [`crate::pdfs::PdfFolders::download_root`]; one list may mix both kinds. A file appears there only once it is complete and its hash is right.
pub fn download(
    transport: &dyn Transport,
    requests: &[Request],
    root: &Path,
    delay: Duration,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress<'_>),
) -> Report {
    let mut report = Report::default();
    let mut contacted = false;
    let mut network_errors = 0;
    for (index, r) in requests.iter().enumerate() {
        let dir = &root.join(r.kind.folder());
        let present = matches_hash(&dir.join(format!("{}.pdf", r.exam_id)), &r.sha256);
        if !present && contacted {
            pause(delay, cancel);
        }
        if cancel.load(Ordering::Relaxed) || network_errors >= GIVE_UP_AFTER {
            report.not_tried.extend(index..requests.len());
            break;
        }
        progress(Progress::Started { index, count: requests.len(), exam_id: &r.exam_id });
        let result = if present {
            Ok(())
        } else {
            contacted = true;
            fetch(transport, r, dir, cancel, &mut |bytes| progress(Progress::Received { index, bytes, of: r.bytes }))
        };
        network_errors = if matches!(result, Err(DownloadError::Network(_))) { network_errors + 1 } else { 0 };
        match result {
            Ok(()) => {
                progress(Progress::Finished { index, exam_id: &r.exam_id });
                report.done.push(index);
            }
            Err(DownloadError::Cancelled) => {
                report.not_tried.extend(index..requests.len());
                break;
            }
            Err(error) => {
                progress(Progress::Failed { index, exam_id: &r.exam_id, error: &error });
                report.failed.push((index, error));
            }
        }
    }
    report
}

fn pause(delay: Duration, cancel: &AtomicBool) {
    let end = std::time::Instant::now() + delay;
    while !cancel.load(Ordering::Relaxed) {
        let left = end.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            break;
        }
        std::thread::sleep(left.min(Duration::from_millis(50)));
    }
}

fn fetch(
    transport: &dyn Transport,
    r: &Request,
    dir: &Path,
    cancel: &AtomicBool,
    received: &mut dyn FnMut(u64),
) -> Result<(), DownloadError> {
    if !r.url.starts_with("https://") {
        return Err(DownloadError::NotHttps);
    }
    let disk = |e: std::io::Error| DownloadError::Disk(e.to_string());
    fs::create_dir_all(dir).map_err(disk)?;
    let part = dir.join(format!("{}.pdf.part-{}", r.exam_id, std::process::id()));
    let mut run = || {
        let mut file = fs::File::create(&part).map_err(disk)?;
        let mut hash = Sha256::new();
        let mut total = 0u64;
        transport.get(&r.url, &mut |chunk| {
            if cancel.load(Ordering::Relaxed) {
                return Err(DownloadError::Cancelled);
            }
            total += chunk.len() as u64;
            if total > r.bytes {
                return Err(DownloadError::Mismatch);
            }
            hash.update(chunk);
            file.write_all(chunk).map_err(disk)?;
            received(total);
            Ok(())
        })?;
        if !hex(&hash.finalize()).eq_ignore_ascii_case(&r.sha256) {
            return Err(DownloadError::Mismatch);
        }
        file.sync_all().map_err(disk)?;
        drop(file);
        crate::state::replace(&part, &dir.join(format!("{}.pdf", r.exam_id))).map_err(disk)
    };
    let result = run();
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}

/// Whether the file exists and has this SHA-256.
pub fn matches_hash(path: &Path, sha256: &str) -> bool {
    fs::read(path).is_ok_and(|b| hex(&Sha256::digest(&b)).eq_ignore_ascii_case(sha256))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(windows)]
pub use winhttp::WinHttp;

/// The HTTP client that comes with Windows: its TLS, certificates and proxy settings, and no extra code to ship.
#[cfg(windows)]
mod winhttp {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Networking::WinHttp::*;

    use super::{DownloadError, Sink, Transport};

    #[derive(Debug, Default)]
    pub struct WinHttp {
        /// Tests talk to a plain local server.
        #[cfg(test)]
        pub allow_http: bool,
    }

    struct Handle(*mut c_void);

    impl Handle {
        fn new(h: *mut c_void) -> Result<Handle, DownloadError> {
            if h.is_null() { Err(last_error()) } else { Ok(Handle(h)) }
        }
    }
    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: a non-null handle from WinHTTP, closed exactly once.
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }

    fn last_error() -> DownloadError {
        let e = std::io::Error::last_os_error();
        // WinHTTP's own codes have no text in the system table.
        DownloadError::Network(match e.raw_os_error().unwrap_or(0) as u32 {
            ERROR_WINHTTP_NAME_NOT_RESOLVED => "server name not found".into(),
            ERROR_WINHTTP_CANNOT_CONNECT => "cannot connect".into(),
            ERROR_WINHTTP_CONNECTION_ERROR => "connection lost".into(),
            ERROR_WINHTTP_TIMEOUT => "timed out".into(),
            ERROR_WINHTTP_SECURE_FAILURE => "secure connection failed".into(),
            code => format!("WinHTTP error {code}"),
        })
    }

    fn check(ok: i32) -> Result<(), DownloadError> {
        if ok == 0 { Err(last_error()) } else { Ok(()) }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    impl WinHttp {
        fn plain_allowed(&self) -> bool {
            #[cfg(test)]
            return self.allow_http;
            #[cfg(not(test))]
            false
        }
    }

    impl Transport for WinHttp {
        fn get(&self, url: &str, sink: &mut Sink<'_>) -> Result<(), DownloadError> {
            let (secure, rest) = match (url.strip_prefix("https://"), url.strip_prefix("http://")) {
                (Some(rest), _) => (true, rest),
                (_, Some(rest)) if self.plain_allowed() => (false, rest),
                _ => return Err(DownloadError::NotHttps),
            };
            let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
            let (host, port) = match host.rsplit_once(':') {
                Some((h, p)) => (h, p.parse().map_err(|_| DownloadError::Network("bad port".into()))?),
                None => (host, if secure { 443 } else { 80 }),
            };
            let agent = wide("Mozilla/5.0 (compatible; pdf-fetcher/1.0)");
            let (host, path, verb) = (wide(host), wide(path), wide("GET"));
            let flags = if secure { WINHTTP_FLAG_SECURE } else { 0 };

            // SAFETY: strings are NUL-terminated and outlive the calls, buffers are passed with their real sizes,
            // and the handles are used while alive and closed in reverse order of creation.
            unsafe {
                let session =
                    Handle::new(WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0))?;
                check(WinHttpSetTimeouts(session.0, 15_000, 15_000, 15_000, 30_000))?;
                let connection = Handle::new(WinHttpConnect(session.0, host.as_ptr(), port, 0))?;
                let request = Handle::new(WinHttpOpenRequest(
                    connection.0,
                    verb.as_ptr(),
                    path.as_ptr(),
                    null(),
                    null(),
                    null(),
                    flags,
                ))?;
                let disable = WINHTTP_DISABLE_REDIRECTS;
                check(WinHttpSetOption(
                    request.0,
                    WINHTTP_OPTION_DISABLE_FEATURE,
                    (&raw const disable).cast(),
                    size_of::<u32>() as u32,
                ))?;
                check(WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0))?;
                check(WinHttpReceiveResponse(request.0, null_mut()))?;

                let mut status = 0u32;
                let mut size = size_of::<u32>() as u32;
                check(WinHttpQueryHeaders(
                    request.0,
                    WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                    null(),
                    (&raw mut status).cast(),
                    &mut size,
                    null_mut(),
                ))?;
                if status != 200 {
                    return Err(DownloadError::Status(status));
                }
                let mut buffer = vec![0u8; 32 * 1024];
                loop {
                    let mut read = 0u32;
                    check(WinHttpReadData(request.0, buffer.as_mut_ptr().cast(), buffer.len() as u32, &mut read))?;
                    if read == 0 {
                        return Ok(());
                    }
                    sink(&buffer[..read as usize])?;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{TempDir, exam};
    use std::cell::RefCell;

    /// Answers from a list, one entry per request.
    struct Mock(RefCell<Vec<Result<&'static [u8], DownloadError>>>, RefCell<Vec<String>>);

    impl Transport for Mock {
        fn get(&self, url: &str, sink: &mut Sink<'_>) -> Result<(), DownloadError> {
            self.1.borrow_mut().push(url.to_owned());
            let body = self.0.borrow_mut().remove(0)?;
            body.chunks(2).try_for_each(sink)
        }
    }

    fn mock(answers: Vec<Result<&'static [u8], DownloadError>>) -> Mock {
        Mock(RefCell::new(answers), RefCell::new(vec![]))
    }
    fn request(year: u16, body: &[u8]) -> Request {
        let mut e = exam("35007", year, 1);
        e.bytes = body.len() as u64;
        e.sha256 = hex(&Sha256::digest(body)).to_uppercase();
        Request::from(&e)
    }
    fn run(t: &dyn Transport, r: &[Request], dir: &Path) -> Report {
        download(t, r, dir, Duration::ZERO, &AtomicBool::new(false), &mut |_| {})
    }
    fn files(dir: &Path) -> usize {
        fs::read_dir(dir).map_or(0, |d| d.count())
    }

    #[test]
    fn downloads_verifies_and_skips_present() {
        let t = TempDir::new();
        let root = t.path().join("root");
        let dir = root.join("pdf");
        let m = mock(vec![Ok(b"hello"), Ok(b"wrong"), Ok(b"far too long"), Err(DownloadError::Status(404))]);
        let r = [request(2001, b"hello"), request(2002, b"right"), request(2003, b"abc"), request(2004, b"x")];
        let mut log = Vec::new();
        let report =
            download(&m, &r, &root, Duration::ZERO, &AtomicBool::new(false), &mut |p| log.push(format!("{p:?}")));
        assert_eq!(report.done, [0]);
        let errors: Vec<_> = report.failed.iter().map(|f| f.1.clone()).collect();
        assert_eq!(errors, [DownloadError::Mismatch, DownloadError::Mismatch, DownloadError::Status(404)]);
        assert_eq!(fs::read(dir.join("35007-2001-1.pdf")).unwrap(), b"hello");
        assert_eq!(files(&dir), 1, "nothing half-finished is left");
        assert!(
            log[0].starts_with("Started") && log[1].contains("bytes: 2") && log[4].starts_with("Finished"),
            "{log:?}"
        );
        assert_eq!(run(&m, &r[..1], &root).done.len(), 1);
        assert_eq!(m.1.borrow().len(), 4, "a verified file is not fetched again");
    }

    #[test]
    fn solutions_go_to_their_own_folder() {
        let t = TempDir::new();
        let mut b = crate::testutil::small_bundle();
        let hash = |b: &[u8]| hex(&Sha256::digest(b));
        b.solutions.solutions[0].sha256 = hash(b"sol");
        b.manifest.exams[3].sha256 = hash(b"exm");
        let c = crate::catalog::Catalog::new(b);
        let ix = c.exam_by_id("35582-2023-8").unwrap();
        let r = [c.exam(ix).into(), c.exam_solution(ix).unwrap().into()];
        assert_eq!(run(&mock(vec![Ok(b"exm"), Ok(b"sol")]), &r, t.path()).done, [0, 1]);
        let folders = crate::pdfs::PdfFolders::new(Some(t.path().into()), None, None);
        let read = |kind| fs::read(folders.find(kind, "35582-2023-8").unwrap()).unwrap();
        assert_eq!((read(PdfKind::Exam), read(PdfKind::Solution)), (b"exm".to_vec(), b"sol".to_vec()));
    }

    #[test]
    fn https_only() {
        let t = TempDir::new();
        let m = mock(vec![]);
        let mut r = request(2001, b"x");
        r.url = "http://example.test/a.pdf".into();
        assert_eq!(run(&m, &[r], t.path()).failed[0].1, DownloadError::NotHttps);
        assert!(m.1.borrow().is_empty());
    }

    #[test]
    fn gives_up_when_offline() {
        let t = TempDir::new();
        let m = mock(vec![Err(DownloadError::Network("x".into())); 3]);
        let r: Vec<_> = (0..5).map(|i| request(2001 + i, b"x")).collect();
        let report = run(&m, &r, t.path());
        assert_eq!((report.failed.len(), report.not_tried.len()), (3, 2));
    }

    #[test]
    fn cancelling() {
        let t = TempDir::new();
        let m = mock(vec![Ok(b"hello"), Ok(b"hello")]);
        let r = [request(2001, b"hello"), request(2002, b"hello"), request(2003, b"hello")];
        let cancel = AtomicBool::new(false);
        // In the middle of the second file.
        let report = download(&m, &r, t.path(), Duration::ZERO, &cancel, &mut |p| {
            if matches!(p, Progress::Received { index: 1, .. }) {
                cancel.store(true, Ordering::Relaxed);
            }
        });
        assert_eq!((report.done.len(), report.not_tried.len(), report.failed.len()), (1, 2, 0));
        assert_eq!(files(&t.path().join("pdf")), 1);
        // During the pause, which must not be waited out.
        let m = mock(vec![Ok(b"hello")]);
        cancel.store(false, Ordering::Relaxed);
        let start = std::time::Instant::now();
        let report = download(&m, &r[1..], t.path(), Duration::from_secs(60), &cancel, &mut |p| {
            if matches!(p, Progress::Finished { .. }) {
                cancel.store(true, Ordering::Relaxed);
            }
        });
        assert_eq!((report.done.len(), report.not_tried.len()), (1, 1));
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn waits_between_files() {
        let t = TempDir::new();
        let m = mock(vec![Ok(b"a"), Ok(b"b")]);
        let r = [request(2001, b"a"), request(2002, b"b")];
        let start = std::time::Instant::now();
        download(&m, &r, t.path(), Duration::from_millis(120), &AtomicBool::new(false), &mut |_| {});
        assert!(start.elapsed() >= Duration::from_millis(120));
    }

    #[cfg(windows)]
    #[test]
    fn winhttp_against_a_local_server() {
        use std::io::Read;
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        let body: Vec<u8> = (0..200_000u32).map(|i| i as u8).collect();
        let sent = body.clone();
        std::thread::spawn(move || {
            for stream in server.incoming() {
                let mut s = stream.unwrap();
                let mut head = Vec::new();
                let mut byte = [0];
                while !head.ends_with(b"\r\n\r\n") && s.read(&mut byte).is_ok_and(|n| n == 1) {
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).into_owned();
                let _ = if head.starts_with("GET /ok.PDF ") {
                    let h = format!("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", sent.len());
                    s.write_all(h.as_bytes()).and_then(|()| s.write_all(&sent))
                } else if head.starts_with("GET /moved ") {
                    s.write_all(
                        b"HTTP/1.1 302 F\r\nConnection: close\r\nLocation: /ok.PDF\r\nContent-Length: 0\r\n\r\n",
                    )
                } else {
                    s.write_all(b"HTTP/1.1 404 N\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
                };
            }
        });
        let client = WinHttp { allow_http: true };
        let get = |path: &str| {
            let mut got = Vec::new();
            client.get(&format!("{base}{path}"), &mut |b| {
                got.extend_from_slice(b);
                Ok(())
            })?;
            Ok(got)
        };
        assert!(get("/ok.PDF").unwrap() == body);
        assert_eq!(get("/none"), Err(DownloadError::Status(404)));
        assert_eq!(get("/moved"), Err(DownloadError::Status(302)));
        let stop = client.get(&format!("{base}/ok.PDF"), &mut |_| Err(DownloadError::Cancelled));
        assert_eq!(stop, Err(DownloadError::Cancelled));
        assert_eq!(WinHttp::default().get(&base, &mut |_| Ok(())), Err(DownloadError::NotHttps));
    }
}
