//! HTTP as far as the program needs it: one GET or HEAD at a time, over https, with what Windows brings along.

use crate::download::{DownloadError, Sink};

/// Says which program asks, and nothing about who uses it.
pub const USER_AGENT: &str = concat!("Bagrut-DB/", env!("CARGO_PKG_VERSION"));

#[derive(Debug, Clone, Copy, Default)]
pub struct Query<'a> {
    pub url: &'a str,
    /// Only ask about it.
    pub head: bool,
    /// Answer 304 if it is still this one.
    pub etag: Option<&'a str>,
}

/// An answer without its body.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Head {
    pub status: u32,
    /// Without parameters, in small letters.
    pub content_type: String,
    pub length: Option<u64>,
    pub etag: Option<String>,
    pub location: Option<String>,
}

/// Replaced in tests.
pub trait Web {
    /// The body of a 200 answer goes to `sink`; one that breaks off is an error. Redirects are not followed.
    fn send(&self, query: Query<'_>, sink: &mut Sink<'_>) -> Result<Head, DownloadError>;
}

/// The whole body in memory, `None` unless the answer is 200. Longer than `limit` is an error.
pub fn read(web: &dyn Web, query: Query<'_>, limit: usize) -> Result<(Head, Option<Vec<u8>>), DownloadError> {
    let mut body = Vec::new();
    let head = web.send(query, &mut |part| {
        if body.len() + part.len() > limit {
            return Err(DownloadError::Mismatch);
        }
        body.extend_from_slice(part);
        Ok(())
    })?;
    let found = head.status == 200;
    Ok((head, found.then_some(body)))
}

#[cfg(windows)]
pub use winhttp::WinHttp;

/// The HTTP client that comes with Windows: its TLS, certificates and proxy settings, and no extra code to ship.
#[cfg(windows)]
mod winhttp {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Networking::WinHttp::*;

    use super::{Head, Query, USER_AGENT, Web};
    use crate::download::{DownloadError, Sink, Transport};

    #[derive(Debug, Default)]
    pub struct WinHttp {
        /// Tests talk to a plain server on this computer.
        #[cfg(any(test, feature = "harness"))]
        pub local: bool,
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

    /// A header of the answer, if it is there.
    fn header(request: &Handle, which: u32) -> Option<String> {
        let mut text = vec![0u16; 4096];
        let mut size = (text.len() * 2) as u32;
        // SAFETY: the handle is alive and `size` is that of the buffer in bytes.
        let ok =
            unsafe { WinHttpQueryHeaders(request.0, which, null(), text.as_mut_ptr().cast(), &mut size, null_mut()) };
        // Without the 0 at the end.
        (ok != 0).then(|| String::from_utf16_lossy(&text[..size as usize / 2]))
    }

    impl WinHttp {
        fn plain_allowed(&self, _host: &str) -> bool {
            #[cfg(any(test, feature = "harness"))]
            return self.local && _host.starts_with("127.0.0.1:");
            #[cfg(not(any(test, feature = "harness")))]
            false
        }
    }

    impl Web for WinHttp {
        fn send(&self, query: Query<'_>, sink: &mut Sink<'_>) -> Result<Head, DownloadError> {
            let (secure, rest) = match (query.url.strip_prefix("https://"), query.url.strip_prefix("http://")) {
                (Some(rest), _) => (true, rest),
                (_, Some(rest)) if self.plain_allowed(rest) => (false, rest),
                _ => return Err(DownloadError::NotHttps),
            };
            let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
            let (host, port) = match host.rsplit_once(':') {
                Some((h, p)) => (h, p.parse().map_err(|_| DownloadError::Network("bad port".into()))?),
                None => (host, if secure { 443 } else { 80 }),
            };
            let (agent, host, path) = (wide(USER_AGENT), wide(host), wide(path));
            let verb = wide(if query.head { "HEAD" } else { "GET" });
            let flags = if secure { WINHTTP_FLAG_SECURE } else { 0 };
            // One header, so a line break in a tag from a server cannot smuggle in another.
            let tag = query.etag.filter(|t| t.bytes().all(|b| (b' '..=b'~').contains(&b)));
            let extra: Vec<u16> =
                tag.map(|t| format!("If-None-Match: {t}").encode_utf16().collect()).unwrap_or_default();
            let extra_at = if extra.is_empty() { null() } else { extra.as_ptr() };

            // SAFETY: strings are NUL-terminated or passed with their length, and outlive the calls; buffers are passed
            // with their real sizes, and the handles are used while alive and closed in reverse order of creation.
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
                check(WinHttpSendRequest(request.0, extra_at, extra.len() as u32, null(), 0, 0, 0))?;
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
                let kind = header(&request, WINHTTP_QUERY_CONTENT_TYPE).unwrap_or_default();
                let head = Head {
                    status,
                    content_type: kind.split(';').next().unwrap_or_default().trim().to_ascii_lowercase(),
                    length: header(&request, WINHTTP_QUERY_CONTENT_LENGTH).and_then(|l| l.trim().parse().ok()),
                    etag: header(&request, WINHTTP_QUERY_ETAG),
                    location: header(&request, WINHTTP_QUERY_LOCATION),
                };
                if status != 200 || query.head {
                    return Ok(head);
                }
                let mut buffer = vec![0u8; 32 * 1024];
                let mut total = 0u64;
                loop {
                    let mut read = 0u32;
                    check(WinHttpReadData(request.0, buffer.as_mut_ptr().cast(), buffer.len() as u32, &mut read))?;
                    if read == 0 {
                        break;
                    }
                    total += u64::from(read);
                    sink(&buffer[..read as usize])?;
                }
                if head.length.is_some_and(|l| l != total) {
                    return Err(DownloadError::Network("the file broke off".into()));
                }
                Ok(head)
            }
        }
    }

    impl Transport for WinHttp {
        fn get(&self, url: &str, sink: &mut Sink<'_>) -> Result<(), DownloadError> {
            match self.send(Query { url, ..Default::default() }, sink)?.status {
                200 => Ok(()),
                status => Err(DownloadError::Status(status)),
            }
        }
    }
}
