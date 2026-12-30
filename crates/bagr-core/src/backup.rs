//! Everything that is the user's in one file, to keep or to take to another computer. What can be downloaded again is not in
//! it, nor are the settings of this computer.

use std::fs;
use std::io::{self, BufWriter};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::editor::{SheetDoc, copy_name};
use crate::favourites::Favourites;
use crate::library::TagOverlay;
use crate::own::OwnExams;
use crate::own_answers::OwnAnswers;
use crate::state::{StateError, Store, replace};
use crate::zip;

/// Without the dot.
pub const ENDING: &str = "bagrutdb";
const ABOUT: &str = "about.json";
const TAGS: &str = "tag-edits.json";
const FAVOURITES: &str = "favourites.json";

#[derive(Debug, Serialize, Deserialize)]
struct About {
    format: String,
    schema: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Count {
    pub tests: usize,
    pub exams: usize,
    pub answers: usize,
    /// Questions in folders.
    pub favourites: usize,
    /// Questions whose tags the user changed.
    pub tags: usize,
}

#[derive(Debug)]
pub enum BackupError {
    /// Not a backup, or a damaged one.
    Unusable,
    /// Made by a later version of the program.
    Newer,
    Io(io::Error),
    State(StateError),
}

impl From<io::Error> for BackupError {
    fn from(e: io::Error) -> Self {
        BackupError::Io(e)
    }
}
impl From<StateError> for BackupError {
    fn from(e: StateError) -> Self {
        BackupError::State(e)
    }
}
impl std::fmt::Display for BackupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BackupError::Unusable => write!(f, "not a backup"),
            BackupError::Newer => write!(f, "a backup of a later version"),
            BackupError::Io(e) => write!(f, "{e}"),
            BackupError::State(e) => write!(f, "{e}"),
        }
    }
}

/// What is in the memory of the program after [`restore`].
#[derive(Debug, Clone, PartialEq)]
pub struct Restored {
    pub count: Count,
    pub tags: TagOverlay,
    pub favourites: Favourites,
}

/// `root` = where the user's exams and answers are, see [`crate::pdfs::PdfFolders::download_root`].
pub fn write(store: &Store, root: Option<&Path>, to: &Path) -> Result<Count, BackupError> {
    let tmp = to.with_extension(format!("tmp-{}", std::process::id()));
    let done = write_to(store, root, &tmp).and_then(|count| Ok(replace(&tmp, to).map(|()| count)?));
    done.inspect_err(|_| drop(fs::remove_file(&tmp)))
}

fn write_to(store: &Store, root: Option<&Path>, to: &Path) -> Result<Count, BackupError> {
    let mut z = zip::Writer::new(BufWriter::new(fs::File::create(to)?));
    let json = |v: serde_json::Result<Vec<u8>>| v.map_err(io::Error::from);
    z.add(ABOUT, &json(serde_json::to_vec(&About { format: "Bagrut DB".into(), schema: 1 }))?)?;
    let mut count = Count::default();
    for s in store.list_sheets()?.sheets {
        let doc = store.load_sheet(&s.id)?.value;
        z.add(&format!("sheets/{}.json", s.id), &json(serde_json::to_vec(&doc))?)?;
        count.tests += usize::from(s.questions > 0);
    }
    let tags = store.load_tag_edits()?.value;
    count.tags = tags.edits.len();
    z.add(TAGS, &json(serde_json::to_vec(&tags))?)?;
    let favourites = store.load_favourites()?.value;
    count.favourites = favourites.questions().count();
    z.add(FAVOURITES, &json(serde_json::to_vec(&favourites))?)?;
    if let Some(root) = root {
        let own = OwnExams::at(root);
        for (id, exam) in own.files() {
            z.add(&format!("own/{id}.pdf"), &fs::read(own.pdf(&id))?)?;
            z.add(&format!("own/{id}.json"), &exam)?;
            count.exams += 1;
        }
        let answers = OwnAnswers::at(root);
        for (id, answer) in answers.load() {
            if !answer.segments.is_empty() {
                z.add(&format!("own-answers/{id}.pdf"), &fs::read(answers.pdf(&id))?)?;
            }
            z.add(&format!("own-answers/{id}.json"), &json(serde_json::to_vec(&answer))?)?;
            count.answers += 1;
        }
    }
    let out = z.finish()?.into_inner().map_err(|e| e.into_error())?;
    out.sync_all()?;
    Ok(count)
}

/// Adds what is in the backup to what is here. Nothing here is lost: a test that is different in both is kept twice. Where
/// only one can be, the backup counts: tags and answers.
pub fn restore(store: &Store, root: Option<&Path>, from: &Path) -> Result<Restored, BackupError> {
    let bytes = fs::read(from)?;
    let files = zip::read(&bytes).ok_or(BackupError::Unusable)?;
    let file = |name: &str| files.iter().find(|f| f.0 == name).map(|f| f.1);
    let about: About = file(ABOUT).and_then(|b| serde_json::from_slice(b).ok()).ok_or(BackupError::Unusable)?;
    if about.format != "Bagrut DB" {
        return Err(BackupError::Unusable);
    }
    if about.schema != 1 {
        return Err(BackupError::Newer);
    }
    // All of it is read before anything is written.
    let mut tags = store.load_tag_edits()?.value;
    let mut favourites = store.load_favourites()?.value.settle();
    let bad = |_| BackupError::Unusable;
    let their_tags: TagOverlay = file(TAGS).map_or(Ok(Default::default()), serde_json::from_slice).map_err(bad)?;
    let theirs: Favourites = file(FAVOURITES).map_or(Ok(Default::default()), serde_json::from_slice).map_err(bad)?;
    let inside = |folder: &str| {
        let mut all = Vec::new();
        for (name, bytes) in &files {
            if let Some(id) = name.strip_prefix(folder).and_then(|n| n.strip_suffix(".json")) {
                all.push((id.to_owned(), *bytes));
            }
        }
        all
    };
    let sheets = inside("sheets/").into_iter().map(|(id, b)| Ok((id, serde_json::from_slice::<SheetDoc>(b).map_err(bad)?)));
    let sheets = sheets.collect::<Result<Vec<_>, BackupError>>()?;

    let mut count = Count { tags: their_tags.edits.len(), favourites: theirs.questions().count(), ..Default::default() };
    if let Some(root) = root {
        let own = OwnExams::at(root);
        for (id, json) in inside("own/") {
            let pdf = file(&format!("own/{id}.pdf")).ok_or(BackupError::Unusable)?;
            count.exams += usize::from(own.take_in(&id, json, pdf)?);
        }
        let answers = OwnAnswers::at(root);
        for (id, json) in inside("own-answers/") {
            let Some(answer) = OwnAnswers::parse(json).filter(|a| a.question == id) else { continue };
            let pdf = file(&format!("own-answers/{id}.pdf"));
            if answer.segments.is_empty() || pdf.is_some() {
                answers.save(&answer, pdf)?;
                count.answers += 1;
            }
        }
    }
    let mut names: Vec<String> = store.list_sheets()?.sheets.into_iter().map(|s| s.name).collect();
    for (id, mut doc) in sheets {
        let questions = doc.sheet.question_count();
        doc.sheet.id = id.clone();
        match store.load_sheet(&id) {
            Ok(here) if here.value == doc => {}
            Ok(here) if here.value.sheet.question_count() > 0 => {
                if questions == 0 {
                    continue;
                }
                let mut copy = doc.duplicate();
                copy.name = copy_name(doc.display_name(), &names);
                names.push(copy.name.clone());
                store.save_sheet(&copy)?;
            }
            Err(StateError::InvalidId(_)) => return Err(BackupError::Unusable),
            _ => store.save_sheet(&doc)?,
        }
        count.tests += usize::from(questions > 0);
    }
    tags.edits.extend(their_tags.edits);
    favourites.merge(&theirs);
    store.save_tag_edits(&tags)?;
    store.save_favourites(&favourites)?;
    Ok(Restored { count, tags, favourites })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::TagEdit;
    use crate::own_answers::OwnAnswer;
    use crate::sheet::Item;
    use crate::testutil::TempDir;

    fn test(name: &str, question: &str) -> SheetDoc {
        let mut doc = SheetDoc::new(5, "35572");
        doc.name = name.into();
        let title = String::new();
        doc.sheet.items.push(Item::Question { uid: 9, question_id: question.into(), number: 1, title });
        doc
    }

    #[test]
    fn to_another_computer_and_again() {
        let (a, b) = (TempDir::new(), TempDir::new());
        let (here, there) = (Store::at(a.path().join("s")), Store::at(b.path().join("s")));
        let mut doc = test("בוחן", "x-q1");
        here.save_sheet(&doc).unwrap();
        let mut tags = TagOverlay::default();
        tags.edits.insert("x-q1".into(), TagEdit { difficulty: Some(5), ..Default::default() });
        here.save_tag_edits(&tags).unwrap();
        let mut favourites = Favourites::default();
        favourites.set(0, &["x-q1".to_owned()], true);
        here.save_favourites(&favourites).unwrap();
        let answer = OwnAnswer { schema: 1, question: "x-q1".into(), text: "7".into(), segments: vec![] };
        OwnAnswers::at(a.path()).save(&answer, None).unwrap();
        crate::own::tests::save_one(a.path());

        let file = a.path().join("גיבוי.bagrutdb");
        let count = Count { tests: 1, exams: 1, answers: 1, favourites: 1, tags: 1 };
        assert_eq!(write(&here, Some(a.path()), &file).unwrap(), count);
        let r = restore(&there, Some(b.path()), &file).unwrap();
        assert_eq!(r, Restored { count, tags, favourites });
        assert_eq!(there.load_sheet(&doc.sheet.id).unwrap().value, doc);
        assert_eq!(OwnAnswers::at(b.path()).load()["x-q1"], answer);
        assert_eq!(OwnExams::at(b.path()).files().len(), 1);

        // Once more changes nothing.
        restore(&there, Some(b.path()), &file).unwrap();
        assert_eq!(there.list_sheets().unwrap().sheets.len(), 1);
        // A test that was changed since is kept beside the old one.
        doc.sheet.title = "אחר".into();
        there.save_sheet(&doc).unwrap();
        restore(&there, Some(b.path()), &file).unwrap();
        assert_eq!(there.list_sheets().unwrap().sheets.len(), 2);
        assert_eq!(there.load_sheet(&doc.sheet.id).unwrap().value, doc);
    }

    #[test]
    fn what_is_no_backup_changes_nothing() {
        let t = TempDir::new();
        let store = Store::at(t.path().join("s"));
        let file = t.path().join("x.bagrutdb");
        let try_it = |bytes: &[u8]| {
            fs::write(&file, bytes).unwrap();
            restore(&store, Some(t.path()), &file).unwrap_err()
        };
        assert!(matches!(try_it(b"PK"), BackupError::Unusable));
        let zip = |entries: &[(&str, &str)]| {
            let mut z = zip::Writer::new(Vec::new());
            entries.iter().for_each(|(n, b)| z.add(n, b.as_bytes()).unwrap());
            z.finish().unwrap()
        };
        let about = |n| format!(r#"{{"format":"Bagrut DB","schema":{n}}}"#);
        assert!(matches!(try_it(&zip(&[("a", "")])), BackupError::Unusable));
        assert!(matches!(try_it(&zip(&[(ABOUT, &about(2))])), BackupError::Newer));
        assert!(matches!(try_it(&zip(&[(ABOUT, &about(1)), ("sheets/x.json", "{")])), BackupError::Unusable));
        let doc = serde_json::to_string(&test("a", "b")).unwrap();
        let outside = zip(&[(ABOUT, &about(1)), ("sheets/../../x.json", &doc)]);
        assert!(matches!(try_it(&outside), BackupError::Unusable));
        assert!(!t.path().join("s").exists());
        assert!(matches!(restore(&store, None, Path::new("gone")), Err(BackupError::Io(_))));
    }
}
