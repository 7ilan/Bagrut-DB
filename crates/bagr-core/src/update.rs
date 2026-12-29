//! Newer versions of the program, from the releases of its GitHub page.
//!
//! [`check`] looks for one and downloads its installer; [`take`] hands it out when the program closes. What arrives must
//! have the size and the SHA-256 that GitHub's API states, and addresses outside GitHub are never contacted.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::clock::{DAY, HOUR};
use crate::download::{DownloadError, hex, matches_hash};
use crate::web::{Query, Web, read};

pub const LATEST: &str = "https://api.github.com/repos/7ilan/Bagrut-DB/releases/latest";
/// The same about the latest release, as a file in the repository (`tools/release_file.py`). The API answers a network 60
/// times an hour, which a school uses up in a minute; this has no such limit, but may be some minutes behind.
pub const FILE: &str = "https://raw.githubusercontent.com/7ilan/Bagrut-DB/main/data/release.json";
/// Every release must have its installer under this name.
pub const ASSET: &str = "Bagrut-DB-Setup.exe";
const DOWNLOADS: &str = "https://github.com/7ilan/Bagrut-DB/releases/download/";
/// Between two checks; no wait is longer than [`LONGEST`].
const EVERY: i64 = 6 * HOUR;
pub const LONGEST: i64 = DAY;
/// An installer that failed this often is not started again; the next version gets its own chances.
const ATTEMPTS: u32 = 4;
const LIMIT: u64 = 300 << 20;

/// `1.2.0`
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub [u32; 3]);

impl Version {
    /// With or without a `v`. Anything else than three numbers is no release for everyone.
    pub fn parse(s: &str) -> Option<Version> {
        let mut parts = s.strip_prefix('v').unwrap_or(s).split('.').map(|p| {
            let digits = !p.is_empty() && p.len() <= 6 && p.bytes().all(|b| b.is_ascii_digit());
            digits.then(|| p.parse::<u32>().ok()).flatten()
        });
        let v = [parts.next()??, parts.next()??, parts.next()??];
        parts.next().is_none().then_some(Version(v))
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [a, b, c] = self.0;
        write!(f, "{a}.{b}.{c}")
    }
}

/// `update/state.json`
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub schema: u32,
    /// Last time that GitHub answered.
    pub checked: Option<i64>,
    /// Not before this.
    pub next: i64,
    /// Of the last answer that was dealt with completely.
    etag: Option<String>,
    ready: Option<Ready>,
    /// How often the installer of a version was started.
    attempts: BTreeMap<String, u32>,
}

/// An installer that is waiting on the disk.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Ready {
    version: String,
    sha256: String,
}

impl Ready {
    fn path(&self, dir: &Path) -> Option<PathBuf> {
        Some(dir.join(file_name(Version::parse(&self.version)?)))
    }
}

fn file_name(v: Version) -> String {
    format!("Bagrut-DB-Setup-{v}.exe")
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    #[serde(default)]
    digest: Option<String>,
    browser_download_url: String,
}

/// Where updates come from.
#[derive(Debug, Clone)]
pub struct Source {
    latest: String,
    file: String,
    downloads: String,
    #[cfg(any(test, feature = "harness"))]
    local: bool,
}

impl Default for Source {
    fn default() -> Self {
        Source {
            latest: LATEST.into(),
            file: FILE.into(),
            downloads: DOWNLOADS.into(),
            #[cfg(any(test, feature = "harness"))]
            local: false,
        }
    }
}

impl Source {
    /// A server on this computer, `http://127.0.0.1:1234`, with `/latest`, `/release.json` and `/download/…`.
    #[cfg(any(test, feature = "harness"))]
    pub fn local(base: &str) -> Source {
        Source {
            latest: format!("{base}/latest"),
            file: format!("{base}/release.json"),
            downloads: format!("{base}/download/"),
            local: true,
        }
    }

    /// Whether a redirect may lead there: to GitHub, or the servers on which it keeps the files.
    fn trusts(&self, url: &str) -> bool {
        #[cfg(any(test, feature = "harness"))]
        if self.local && url.starts_with("http://127.0.0.1:") {
            return true;
        }
        let Some(rest) = url.strip_prefix("https://") else { return false };
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        // No port, no user name.
        host == "github.com" || host.strip_suffix(".githubusercontent.com").is_some_and(plain_name)
    }
}

fn plain_name(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

pub fn load(dir: &Path) -> State {
    serde_json::from_slice(&fs::read(dir.join("state.json")).unwrap_or_default()).unwrap_or_default()
}

fn save(dir: &Path, state: &State) -> Result<(), DownloadError> {
    let write = || {
        fs::create_dir_all(dir)?;
        let tmp = dir.join(format!("state.tmp-{}", std::process::id()));
        fs::write(&tmp, serde_json::to_vec(state)?)?;
        crate::state::replace(&tmp, &dir.join("state.json"))
    };
    write().map_err(|e: std::io::Error| DownloadError::Disk(e.to_string()))
}

/// Asks once and downloads what is newer than `current`. Only one program at a time may do this in the same `dir`.
pub fn check(
    web: &dyn Web,
    source: &Source,
    dir: &Path,
    current: Version,
    now: i64,
    cancel: &AtomicBool,
) -> Result<(), DownloadError> {
    let mut state = load(dir);
    state.schema = 1;
    tidy(dir, &mut state, current);
    let result = look(web, source, dir, current, &mut state, cancel);
    match &result {
        Ok(()) => (state.checked, state.next) = (Some(now), now + EVERY),
        Err(DownloadError::Network(_)) => state.next = now + HOUR / 2,
        Err(DownloadError::Cancelled) => {}
        Err(_) => state.next = now + EVERY,
    }
    save(dir, &state).and(result)
}

fn look(
    web: &dyn Web,
    source: &Source,
    dir: &Path,
    current: Version,
    state: &mut State,
    cancel: &AtomicBool,
) -> Result<(), DownloadError> {
    let query = Query { url: &source.latest, etag: state.etag.as_deref(), ..Default::default() };
    let (mut head, mut body) = read(web, query, 4 << 20)?;
    // Too many questions from this network.
    if matches!(head.status, 403 | 429) {
        (head, body) = read(web, Query { url: &source.file, ..Default::default() }, 1 << 20)?;
        // The API is asked in full next time.
        head.etag = None;
        if body.is_none() {
            return Err(DownloadError::Status(head.status));
        }
    }
    if head.status == 304 {
        return Ok(());
    }
    // 404 = there is no release.
    let Some(body) = body else {
        return if head.status == 404 { Ok(()) } else { Err(DownloadError::Status(head.status)) };
    };
    let release: Release = serde_json::from_slice(&body).map_err(|_| DownloadError::Mismatch)?;
    if let Some((version, asset, sha256)) = wanted(&release, source, current) {
        let tried = state.attempts.get(&version.to_string()).copied().unwrap_or(0);
        let here = state.ready.as_ref().is_some_and(|r| r.version == version.to_string() && r.sha256 == sha256);
        if tried < ATTEMPTS && !here {
            fetch(web, source, asset, &sha256, &dir.join(file_name(version)), cancel)?;
            state.ready = Some(Ready { version: version.to_string(), sha256 });
            tidy(dir, state, current);
        }
    }
    // Only now, so that a download that failed is tried again.
    state.etag = head.etag;
    Ok(())
}

/// The installer of the release, if it is newer and says what it must contain.
fn wanted<'a>(r: &'a Release, source: &Source, current: Version) -> Option<(Version, &'a Asset, String)> {
    let version = Version::parse(&r.tag_name).filter(|v| *v > current && !r.draft && !r.prerelease)?;
    let asset = r.assets.iter().find(|a| a.name == ASSET)?;
    let sha256 = asset.digest.as_deref()?.strip_prefix("sha256:")?.to_ascii_lowercase();
    let good = sha256.len() == 64
        && sha256.bytes().all(|b| b.is_ascii_hexdigit())
        && (1..=LIMIT).contains(&asset.size)
        && asset.browser_download_url.starts_with(&source.downloads);
    good.then_some((version, asset, sha256))
}

fn fetch(
    web: &dyn Web,
    source: &Source,
    asset: &Asset,
    sha256: &str,
    to: &Path,
    cancel: &AtomicBool,
) -> Result<(), DownloadError> {
    let disk = |e: std::io::Error| DownloadError::Disk(e.to_string());
    fs::create_dir_all(to.parent().unwrap_or(to)).map_err(disk)?;
    let part = to.with_extension("part");
    let run = || {
        let mut file = fs::File::create(&part).map_err(disk)?;
        let mut hash = Sha256::new();
        let mut total = 0u64;
        let mut url = asset.browser_download_url.clone();
        for _ in 0..5 {
            let head = web.send(Query { url: &url, ..Default::default() }, &mut |chunk| {
                if cancel.load(Ordering::Relaxed) {
                    return Err(DownloadError::Cancelled);
                }
                total += chunk.len() as u64;
                if total > asset.size {
                    return Err(DownloadError::Mismatch);
                }
                hash.update(chunk);
                file.write_all(chunk).map_err(disk)
            })?;
            match (head.status, head.location) {
                (200, _) => {
                    if total != asset.size || hex(&hash.finalize()) != sha256 {
                        return Err(DownloadError::Mismatch);
                    }
                    file.sync_all().map_err(disk)?;
                    drop(file);
                    return crate::state::replace(&part, to).map_err(disk);
                }
                (301 | 302 | 303 | 307 | 308, Some(next)) if source.trusts(&next) => url = next,
                (status, _) => return Err(DownloadError::Status(status)),
            }
        }
        Err(DownloadError::Status(310))
    };
    let result = run();
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}

/// Deletes installers that are of no use any more.
fn tidy(dir: &Path, state: &mut State, current: Version) {
    let newer = |v: &str| Version::parse(v).is_some_and(|v| v > current);
    state.attempts.retain(|v, _| newer(v));
    let tried = |r: &Ready| state.attempts.get(&r.version).copied().unwrap_or(0);
    let of_use = |r: &Ready| newer(&r.version) && tried(r) < ATTEMPTS && r.path(dir).is_some_and(|p| p.is_file());
    let ready = state.ready.take().filter(of_use);
    let keep = ready.as_ref().and_then(|r| r.path(dir));
    for path in fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path()) {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let ours = name.starts_with("Bagrut-DB-Setup-") && (name.ends_with(".exe") || name.ends_with(".part"));
        if ours && Some(&path) != keep.as_ref() {
            let _ = fs::remove_file(&path);
        }
    }
    if state.ready != ready {
        // The file went missing: the answer about it is needed again.
        state.etag = None;
    }
    state.ready = ready;
}

/// The newer version whose installer is on the disk, if it may still be tried.
pub fn waiting(dir: &Path, current: Version) -> Option<Version> {
    let state = load(dir);
    let ready = state.ready.as_ref()?;
    let version = Version::parse(&ready.version).filter(|v| *v > current)?;
    let tried = state.attempts.get(&version.to_string()).copied().unwrap_or(0);
    (tried < ATTEMPTS && ready.path(dir)?.is_file()).then_some(version)
}

/// The installer to start now, while the program closes; that counts as an attempt. It is checked once more.
pub fn take(dir: &Path, current: Version) -> Option<PathBuf> {
    let mut state = load(dir);
    let ready = state.ready.clone()?;
    let version = Version::parse(&ready.version).filter(|v| *v > current)?;
    let tried = state.attempts.entry(version.to_string()).or_default();
    if *tried >= ATTEMPTS {
        return None;
    }
    *tried += 1;
    let path = ready.path(dir)?;
    if !matches_hash(&path, &ready.sha256) {
        let _ = fs::remove_file(&path);
        (state.ready, state.etag) = (None, None);
        let _ = save(dir, &state);
        return None;
    }
    // Without the count on the disk it could go on for ever.
    save(dir, &state).ok()?;
    Some(path)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::download::Sink;
    use crate::testutil::TempDir;
    use crate::web::Head;

    const NOW: i64 = 1_800_000_000;
    const V1: Version = Version([1, 1, 0]);

    /// GitHub: the answer about the latest release, and a redirect to the file.
    struct Hub {
        latest: RefCell<String>,
        /// The API has had enough; this is the file in the repository instead.
        full: Option<String>,
        file: &'static [u8],
        to: &'static str,
        log: RefCell<Vec<String>>,
    }

    impl Web for Hub {
        fn send(&self, q: Query<'_>, sink: &mut Sink<'_>) -> Result<Head, DownloadError> {
            self.log.borrow_mut().push(q.url.into());
            let head = |status| Head { status, ..Default::default() };
            if q.url == FILE {
                let Some(body) = self.full.as_ref().filter(|b| !b.is_empty()) else { return Ok(head(404)) };
                sink(body.as_bytes())?;
                return Ok(Head { etag: Some("\"file\"".into()), ..head(200) });
            }
            if q.url == LATEST && self.full.is_some() {
                return Ok(head(403));
            }
            if q.url == LATEST {
                let latest = self.latest.borrow();
                if latest.is_empty() {
                    return Err(DownloadError::Network("down".into()));
                }
                let tag = format!("\"{}\"", latest.len());
                if q.etag == Some(&tag) {
                    return Ok(head(304));
                }
                sink(latest.as_bytes())?;
                return Ok(Head { etag: Some(tag), ..head(200) });
            }
            if q.url.starts_with(DOWNLOADS) {
                return Ok(Head { location: Some(self.to.into()), ..head(302) });
            }
            self.file.chunks(3).try_for_each(sink)?;
            Ok(head(200))
        }
    }

    fn release(tag: &str, sha: Option<&[u8]>, size: usize) -> String {
        serde_json::json!({ "tag_name": tag, "assets": [
            { "name": "other.zip", "size": 1, "browser_download_url": "https://github.com/x" },
            { "name": ASSET, "size": size, "browser_download_url": format!("{DOWNLOADS}{tag}/{ASSET}"),
              "digest": sha.map(|s| format!("sha256:{}", hex(&Sha256::digest(s)))) } ] })
        .to_string()
    }

    fn hub(latest: String) -> Hub {
        let to = "https://release-assets.githubusercontent.com/a/b?c=d";
        Hub { latest: RefCell::new(latest), full: None, file: b"installer", to, log: RefCell::default() }
    }
    fn run(h: &Hub, dir: &Path) -> Result<(), DownloadError> {
        check(h, &Source::default(), dir, V1, NOW, &AtomicBool::new(false))
    }
    fn installers(dir: &Path) -> Vec<String> {
        let names = fs::read_dir(dir).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap());
        names.filter(|n| n != "state.json").collect()
    }

    #[test]
    fn versions() {
        let v = |s| Version::parse(s);
        assert!(v("v1.10.0") > v("1.9.9") && v("1.2.0") == v("v1.2.0"));
        for bad in ["", "v1", "1.2", "1.2.3.4", "1.2.0-beta", "1..2", "+1.2.3", "1.2.99999999"] {
            assert_eq!(v(bad), None, "{bad}");
        }
    }

    #[test]
    fn downloads_once_and_hands_out_a_few_times() {
        let t = TempDir::new();
        let h = hub(release("v1.2.0", Some(b"installer"), 9));
        run(&h, t.path()).unwrap();
        run(&h, t.path()).unwrap();
        assert_eq!(h.log.borrow().len(), 4, "the second time only an unchanged answer");
        assert_eq!((load(t.path()).checked, load(t.path()).next), (Some(NOW), NOW + EVERY));
        for _ in 0..ATTEMPTS {
            assert_eq!(take(t.path(), V1).unwrap(), t.path().join("Bagrut-DB-Setup-1.2.0.exe"));
        }
        assert_eq!(take(t.path(), V1), None, "it does not go on for ever");
        run(&h, t.path()).unwrap();
        assert!(installers(t.path()).is_empty() && h.log.borrow().len() == 5 + 0, "nor is it downloaded again");
        // The next version has its own chances, and once it runs nothing is left.
        h.latest.replace(release("v1.10.0", Some(b"installer"), 9));
        run(&h, t.path()).unwrap();
        assert_eq!(installers(t.path()), ["Bagrut-DB-Setup-1.10.0.exe"]);
        let new = Version([1, 10, 0]);
        assert_eq!(take(t.path(), new), None);
        check(&h, &Source::default(), t.path(), new, NOW, &AtomicBool::new(false)).unwrap();
        assert!(installers(t.path()).is_empty() && load(t.path()).attempts.is_empty());
    }

    #[test]
    fn what_is_refused() {
        let good: Option<&[u8]> = Some(b"installer");
        let bad = [
            (release("v1.1.0", good, 9), "the same version"),
            (release("v1.0.9", good, 9), "an older one"),
            (release("v1.2.0", None, 9), "no digest"),
            (release("v1.2.0", Some(b"another"), 9), "other content"),
            (release("v1.2.0", good, 8), "longer"),
            (release("v1.2.0", good, 10), "shorter"),
            (release("v1.2.0", good, 9).replace("\"assets\"", "\"prerelease\":true,\"assets\""), "not for everyone"),
            (release("v1.2.0", good, 9).replace(DOWNLOADS, "https://github.com/evil/"), "another place"),
            ("<html>".into(), "not an answer"),
            (String::new(), "offline"),
        ];
        for (latest, why) in bad {
            let t = TempDir::new();
            let _ = run(&hub(latest), t.path());
            assert!(installers(t.path()).is_empty() && take(t.path(), V1).is_none(), "{why}");
        }
        for to in [
            "http://release-assets.githubusercontent.com/a",
            "https://evil.test/a",
            "https://github.com.evil.test/a",
            "https://github.com@evil.test/a",
            "https://evil.test/.githubusercontent.com/a",
            "https://evil.test?.githubusercontent.com",
            "http://127.0.0.1:80/a",
        ] {
            let t = TempDir::new();
            let h = Hub { to, ..hub(release("v1.2.0", good, 9)) };
            assert_eq!(run(&h, t.path()), Err(DownloadError::Status(302)), "{to}");
            assert_eq!(h.log.borrow().len(), 2);
        }
    }

    #[test]
    fn a_file_changed_on_the_disk_is_not_started() {
        let t = TempDir::new();
        let h = hub(release("v1.2.0", Some(b"installer"), 9));
        run(&h, t.path()).unwrap();
        fs::write(t.path().join("Bagrut-DB-Setup-1.2.0.exe"), "something").unwrap();
        assert_eq!(take(t.path(), V1), None);
        run(&h, t.path()).unwrap();
        assert!(take(t.path(), V1).is_some(), "it is downloaded again");
        // Damaged notes only cost another look.
        fs::write(t.path().join("state.json"), "{").unwrap();
        assert_eq!(take(t.path(), V1), None);
        run(&h, t.path()).unwrap();
        assert!(take(t.path(), V1).is_some());
    }

    #[test]
    fn a_network_that_asked_too_often_reads_the_file() {
        let t = TempDir::new();
        let good = release("v1.2.0", Some(b"installer"), 9);
        let mut h = Hub { full: Some(good.clone()), ..hub(good) };
        run(&h, t.path()).unwrap();
        assert_eq!((waiting(t.path(), V1), load(t.path()).etag), (Some(Version([1, 2, 0])), None));
        // Nor is it downloaded again.
        run(&h, t.path()).unwrap();
        assert_eq!(h.log.borrow().len(), 6);

        // It is trusted no more than the API.
        let t = TempDir::new();
        h.full = Some(release("v1.2.0", Some(b"another"), 9));
        assert_eq!(run(&h, t.path()), Err(DownloadError::Mismatch));
        assert!(installers(t.path()).is_empty());
        h.full = Some(String::new());
        assert_eq!(run(&h, t.path()), Err(DownloadError::Status(404)));
        assert_eq!(load(t.path()).checked, None);
    }

    /// `data/release.json` can be read by the program.
    #[test]
    fn the_file_in_the_repository() {
        let r: Release = serde_json::from_str(include_str!("../../../data/release.json")).unwrap();
        assert!(wanted(&r, &Source::default(), V1).is_some());
    }

    #[test]
    fn offline_is_harmless() {
        let t = TempDir::new();
        assert!(matches!(run(&hub(String::new()), t.path()), Err(DownloadError::Network(_))));
        assert_eq!((load(t.path()).checked, load(t.path()).next), (None, NOW + HOUR / 2));
    }
}
