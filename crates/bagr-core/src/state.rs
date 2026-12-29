//! The user's own files: settings, tag edits and saved sheets, as JSON under one folder.
//!
//! Files are replaced atomically. One that cannot be understood is renamed to `*.corrupt-N`, never overwritten.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::editor::SheetDoc;
use crate::library::TagOverlay;
use crate::sheet::Item;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub schema: u32,
    pub theme: Theme,
    /// The sheet to reopen at the next start.
    pub last_sheet: Option<String>,
    pub export_dir: Option<PathBuf>,
    /// Of the interface, in percent. Pages, exams and what is printed do not follow it.
    pub text_size: u32,
    /// Of the table of all exams, 1 = 100%.
    pub table_zoom: f32,
    /// The table is as large as lets every paper fit the window, instead of `table_zoom`.
    pub table_fit: bool,
    /// The program looks for new versions and new exams by itself.
    pub automatic_updates: bool,
    /// Anything else the window wants to remember; keys from other versions are kept too.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            schema: 1,
            theme: Theme::default(),
            last_sheet: None,
            export_dir: None,
            text_size: 100,
            table_zoom: 1.0,
            table_fit: false,
            automatic_updates: true,
            extra: Default::default(),
        }
    }
}

impl Settings {
    /// What the settings screen offers, in percent.
    pub const TEXT_SIZES: [u32; 4] = [100, 115, 130, 150];

    /// 1 = 100%. A number written into the file by hand cannot make the window unusable.
    pub fn text_scale(&self) -> f32 {
        self.text_size.clamp(100, 150) as f32 / 100.0
    }
}

#[derive(Debug)]
pub enum StateError {
    Io {
        path: PathBuf,
        error: io::Error,
    },
    /// The file could not be understood and now lives at `kept_at`.
    Corrupt {
        kept_at: PathBuf,
        reason: String,
    },
    NotFound(String),
    InvalidId(String),
}

impl std::fmt::Display for StateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StateError::Io { path, error } => write!(f, "{}: {error}", path.display()),
            StateError::Corrupt { kept_at, reason } => {
                write!(f, "damaged file kept as {}: {reason}", kept_at.display())
            }
            StateError::NotFound(id) => write!(f, "no saved sheet {id}"),
            StateError::InvalidId(id) => write!(f, "invalid sheet id {id:?}"),
        }
    }
}
impl std::error::Error for StateError {}

/// A loaded value; `set_aside` names the damaged file it could not be read from, if any.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded<T> {
    pub value: T,
    pub set_aside: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SheetSummary {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub questions: usize,
    pub modified: SystemTime,
}

#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    /// `$BAGRUT_DB_STATE`, else `%APPDATA%\Bagrut DB`. `None` when neither variable is set.
    pub fn from_env() -> Option<Store> {
        let var = |n| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
        var("BAGRUT_DB_STATE").or_else(|| Some(var("APPDATA")?.join("Bagrut DB"))).map(Store::at)
    }
    /// Nothing is created until something is saved.
    pub fn at(dir: impl Into<PathBuf>) -> Store {
        Store { dir: dir.into() }
    }
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Defaults when there is no file or it is damaged. An error means the file exists but could not be read or
    /// moved: do not save over it.
    pub fn load_settings(&self) -> Result<Loaded<Settings>, StateError> {
        load_or_default(&self.dir.join("settings.json"))
    }
    pub fn save_settings(&self, s: &Settings) -> Result<(), StateError> {
        save(&self.dir.join("settings.json"), s)
    }
    /// See [`Self::load_settings`] about errors.
    pub fn load_tag_edits(&self) -> Result<Loaded<TagOverlay>, StateError> {
        load_or_default(&self.dir.join("tag-edits.json"))
    }
    pub fn save_tag_edits(&self, o: &TagOverlay) -> Result<(), StateError> {
        save(&self.dir.join("tag-edits.json"), o)
    }

    fn sheet_path(&self, id: &str, deleted: bool) -> Result<PathBuf, StateError> {
        let ok =
            !id.is_empty() && id.len() <= 100 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b));
        if !ok {
            return Err(StateError::InvalidId(id.to_owned()));
        }
        let folder = if deleted { "deleted-sheets" } else { "sheets" };
        Ok(self.dir.join(folder).join(format!("{id}.json")))
    }

    /// Saved sheets, last changed first. Damaged files are skipped here and set aside when opened.
    pub fn list_sheets(&self) -> Result<Vec<SheetSummary>, StateError> {
        let dir = self.dir.join("sheets");
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(StateError::Io { path: dir, error }),
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let (Some(id), Some("json")) =
                (path.file_stem().and_then(|s| s.to_str()), path.extension().and_then(|s| s.to_str()))
            else {
                continue;
            };
            let Some(Ok(doc)) = fs::read(&path).ok().map(|b| parse::<SheetDoc>(&b)) else { continue };
            out.push(SheetSummary {
                id: id.to_owned(),
                name: doc.display_name().to_owned(),
                questions: doc.sheet.items.iter().filter(|i| matches!(i, Item::Question { .. })).count(),
                modified: entry.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH),
                subtitle: doc.sheet.subtitle,
            });
        }
        out.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| b.id.cmp(&a.id)));
        Ok(out)
    }
    pub fn load_sheet(&self, id: &str) -> Result<SheetDoc, StateError> {
        let path = self.sheet_path(id, false)?;
        let mut doc: SheetDoc = load(&path)?.ok_or_else(|| StateError::NotFound(id.to_owned()))?;
        // The file name decides, so that a file copied by hand does not save over the original.
        doc.sheet.id = id.to_owned();
        Ok(doc)
    }
    pub fn save_sheet(&self, doc: &SheetDoc) -> Result<(), StateError> {
        save(&self.sheet_path(&doc.sheet.id, false)?, doc)
    }
    /// Moves the sheet to `deleted-sheets`, from where [`Self::restore_sheet`] brings it back.
    pub fn delete_sheet(&self, id: &str) -> Result<(), StateError> {
        self.relocate(id, false)
    }
    pub fn restore_sheet(&self, id: &str) -> Result<(), StateError> {
        self.relocate(id, true)
    }
    fn relocate(&self, id: &str, restore: bool) -> Result<(), StateError> {
        let (from, to) = (self.sheet_path(id, restore)?, self.sheet_path(id, !restore)?);
        if !from.exists() {
            return Err(StateError::NotFound(id.to_owned()));
        }
        let moved = to.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| replace(&from, &to));
        moved.map_err(|error| StateError::Io { path: from, error })
    }
}

fn parse<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    #[derive(Deserialize)]
    struct Head {
        schema: u32,
    }
    let head: Head = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if head.schema != 1 {
        return Err(format!("unsupported schema {}", head.schema));
    }
    serde_json::from_slice(bytes).map_err(|e| e.to_string())
}

/// `None` when there is no file.
fn load<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, StateError> {
    let io = |error| StateError::Io { path: path.to_owned(), error };
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io(e)),
    };
    match parse(&bytes) {
        Ok(v) => Ok(Some(v)),
        Err(reason) => {
            let mut n = 1;
            let kept_at = loop {
                let p = path.with_extension(format!("json.corrupt-{n}"));
                if !p.exists() {
                    break p;
                }
                n += 1;
            };
            fs::rename(path, &kept_at).map_err(io)?;
            Err(StateError::Corrupt { kept_at, reason })
        }
    }
}

fn load_or_default<T: DeserializeOwned + Default>(path: &Path) -> Result<Loaded<T>, StateError> {
    match load(path) {
        Ok(v) => Ok(Loaded { value: v.unwrap_or_default(), set_aside: None }),
        Err(StateError::Corrupt { kept_at, .. }) => Ok(Loaded { value: T::default(), set_aside: Some(kept_at) }),
        Err(e) => Err(e),
    }
}

fn save<T: Serialize>(path: &Path, value: &T) -> Result<(), StateError> {
    let write = || -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension(format!("json.tmp-{}", std::process::id()));
        let mut file = fs::File::create(&tmp)?;
        file.write_all(&serde_json::to_vec_pretty(value)?)?;
        file.sync_all()?;
        drop(file);
        replace(&tmp, path).inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })
    };
    write().map_err(|error| StateError::Io { path: path.to_owned(), error })
}

/// Rename over the target. Virus scanners and indexers hold new files open for a moment, so try a few times.
pub(crate) fn replace(from: &Path, to: &Path) -> io::Result<()> {
    for wait in [10, 40, 150] {
        match fs::rename(from, to) {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => std::thread::sleep(Duration::from_millis(wait)),
            result => return result,
        }
    }
    fs::rename(from, to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::TagEdit;
    use crate::testutil::TempDir;

    fn store() -> (TempDir, Store) {
        let t = TempDir::new();
        let s = Store::at(t.path().join("state"));
        (t, s)
    }

    #[test]
    fn settings_and_tag_edits() {
        let (_t, s) = store();
        assert_eq!(s.load_settings().unwrap(), Loaded { value: Settings::default(), set_aside: None });
        assert!(!s.dir().exists(), "reading creates nothing");
        let mut settings = Settings { theme: Theme::Dark, last_sheet: Some("a".into()), ..Default::default() };
        settings.extra.insert("window".into(), serde_json::json!([800, 600]));
        (settings.text_size, settings.table_zoom, settings.table_fit) = (130, 0.35, true);
        s.save_settings(&settings).unwrap();
        s.save_settings(&settings).unwrap();
        assert_eq!(s.load_settings().unwrap().value, settings);

        let mut edits = TagOverlay::default();
        edits.edits.insert("q".into(), TagEdit { summary: Some("x".into()), ..Default::default() });
        s.save_tag_edits(&edits).unwrap();
        assert_eq!(s.load_tag_edits().unwrap().value, edits);
        let names: Vec<_> = fs::read_dir(s.dir()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names.len(), 2, "no temporary files left: {names:?}");
    }

    /// What the first version wrote has no sizes in it.
    #[test]
    fn settings_of_an_older_version() {
        let (_t, s) = store();
        fs::create_dir_all(s.dir()).unwrap();
        let old =
            r#"{"schema":1,"theme":"dark","last_sheet":"a","export_dir":null,"tabs":[1],"window":{"rect":[0,0,9,9]}}"#;
        fs::write(s.dir().join("settings.json"), old).unwrap();
        let l = s.load_settings().unwrap();
        assert_eq!((l.set_aside, l.value.theme, l.value.extra.len()), (None, Theme::Dark, 2));
        assert_eq!((l.value.text_size, l.value.table_zoom, l.value.table_fit), (100, 1.0, false));
        assert_eq!(l.value.text_scale(), 1.0);
        let wild = |text_size| Settings { text_size, ..Default::default() }.text_scale();
        assert_eq!((wild(0), wild(115), wild(9000)), (1.0, 1.15, 1.5));
    }

    #[test]
    fn damaged_files_are_kept() {
        let (_t, s) = store();
        fs::create_dir_all(s.dir()).unwrap();
        let path = s.dir().join("tag-edits.json");
        for (n, content) in ["{ broken", "{\"schema\":99,\"edits\":{}}"].iter().enumerate() {
            fs::write(&path, content).unwrap();
            let l = s.load_tag_edits().unwrap();
            assert_eq!(l.value, TagOverlay::default());
            let kept = l.set_aside.unwrap();
            assert!(kept.to_string_lossy().ends_with(&format!("tag-edits.json.corrupt-{}", n + 1)));
            s.save_tag_edits(&TagOverlay::default()).unwrap();
            assert_eq!(fs::read_to_string(kept).unwrap(), *content);
        }
    }

    #[test]
    fn sheets() {
        let (_t, s) = store();
        assert!(s.list_sheets().unwrap().is_empty());
        let mut a = SheetDoc::new(5, "35582");
        a.name = "כיתה יב".into();
        let b = a.duplicate();
        assert_ne!(a.sheet.id, b.sheet.id);
        s.save_sheet(&a).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        s.save_sheet(&b).unwrap();
        let list = s.list_sheets().unwrap();
        assert_eq!(list.iter().map(|x| &x.id).collect::<Vec<_>>(), [&b.sheet.id, &a.sheet.id]);
        assert_eq!(list[0].name, "כיתה יב");
        assert_eq!(s.load_sheet(&a.sheet.id).unwrap(), a);

        s.delete_sheet(&a.sheet.id).unwrap();
        assert!(matches!(s.load_sheet(&a.sheet.id), Err(StateError::NotFound(_))));
        assert!(matches!(s.delete_sheet(&a.sheet.id), Err(StateError::NotFound(_))));
        s.restore_sheet(&a.sheet.id).unwrap();
        assert_eq!(s.load_sheet(&a.sheet.id).unwrap(), a);

        fs::write(s.dir().join("sheets/bad.json"), "nope").unwrap();
        assert_eq!(s.list_sheets().unwrap().len(), 2);
        assert!(matches!(s.load_sheet("bad"), Err(StateError::Corrupt { kept_at, .. }) if kept_at.exists()));
        for id in ["", "../x", "a/b", "c:x"] {
            assert!(matches!(s.load_sheet(id), Err(StateError::InvalidId(_))), "{id}");
        }
    }
}
