//! Answers that the user attached to questions: `%LOCALAPPDATA%\Bagrut DB\own-answers\{question}.json`, and `{question}.pdf`
//! if there is more than words.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::geom::Segment;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OwnAnswer {
    pub schema: u32,
    pub question: String,
    #[serde(default)]
    pub text: String,
    /// What to show of the PDF; empty = there is none.
    #[serde(default)]
    pub segments: Vec<Segment>,
}

impl OwnAnswer {
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.segments.is_empty()
    }
    fn is_sound(&self) -> bool {
        let area = |r: &[f32; 4]| r.iter().all(|v| v.is_finite()) && r[0] < r[2] && r[1] < r[3];
        self.schema == 1 && !self.is_empty() && is_id(&self.question) && self.segments.iter().all(|s| area(&s.rect))
    }
}

/// It becomes the name of a file.
fn is_id(id: &str) -> bool {
    !id.is_empty() && id.len() < 80 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

#[derive(Debug, Clone)]
pub struct OwnAnswers {
    dir: PathBuf,
}

impl OwnAnswers {
    /// `root` is [`crate::pdfs::PdfFolders::download_root`].
    pub fn at(root: &Path) -> OwnAnswers {
        OwnAnswers { dir: root.join("own-answers") }
    }
    pub fn pdf(&self, question: &str) -> PathBuf {
        self.dir.join(format!("{question}.pdf"))
    }
    fn json(&self, question: &str) -> PathBuf {
        self.dir.join(format!("{question}.json"))
    }

    /// By question. A file that cannot be used is left where it is.
    pub fn load(&self) -> HashMap<String, OwnAnswer> {
        let Ok(files) = fs::read_dir(&self.dir) else { return HashMap::new() };
        let ids = files.flatten().filter_map(|f| Some(f.file_name().to_str()?.strip_suffix(".json")?.to_owned()));
        let read = |id: String| {
            let a = OwnAnswers::parse(&fs::read(self.json(&id)).ok()?)?;
            let whole = a.segments.is_empty() || self.pdf(&id).is_file();
            (a.question == id && whole).then_some((id, a))
        };
        ids.filter_map(read).collect()
    }
    pub fn parse(json: &[u8]) -> Option<OwnAnswer> {
        serde_json::from_slice(json).ok().filter(OwnAnswer::is_sound)
    }

    /// `pdf` when it is new. The words are written last: an answer is there only once they are.
    pub fn save(&self, answer: &OwnAnswer, pdf: Option<&[u8]>) -> io::Result<()> {
        if !answer.is_sound() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "an answer that could not be read again"));
        }
        fs::create_dir_all(&self.dir)?;
        if let Some(pdf) = pdf {
            crate::state::write_file(&self.pdf(&answer.question), pdf)?;
        }
        crate::state::write_file(&self.json(&answer.question), &serde_json::to_vec(answer)?)
    }
    /// The PDF stays until [`Self::sweep`], so that it can be undone by saving the answer again.
    pub fn remove(&self, question: &str) -> io::Result<()> {
        match fs::remove_file(self.json(question)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
    /// At the start of the program: PDFs that nothing refers to.
    pub fn sweep(&self) {
        let Ok(files) = fs::read_dir(&self.dir) else { return };
        for f in files.flatten() {
            if let Some(id) = f.file_name().to_str().and_then(|n| n.strip_suffix(".pdf"))
                && !self.json(id).exists()
            {
                let _ = fs::remove_file(f.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    #[test]
    fn words_and_pictures() {
        let t = TempDir::new();
        let all = OwnAnswers::at(t.path());
        assert!(all.load().is_empty());
        let words = OwnAnswer { schema: 1, question: "35582-2023-6-q1".into(), text: "x = 3".into(), segments: vec![] };
        all.save(&words, None).unwrap();
        let part = Segment { rect: [0.0, 0.0, 9.0, 9.0], ..Default::default() };
        let picture = OwnAnswer { question: "own-17-q2".into(), text: String::new(), segments: vec![part], ..words.clone() };
        all.save(&picture, Some(b"%PDF")).unwrap();
        assert_eq!(all.load().len(), 2);
        assert!(all.save(&OwnAnswer { question: "../x".into(), ..words.clone() }, None).is_err());
        assert!(all.save(&OwnAnswer { text: " ".into(), ..words.clone() }, None).is_err());
        all.remove("own-17-q2").unwrap();
        all.remove("own-17-q2").unwrap();
        assert_eq!(all.load().into_keys().collect::<Vec<_>>(), ["35582-2023-6-q1"]);
        all.save(&picture, None).unwrap();
        all.sweep();
        assert_eq!(all.load()["own-17-q2"], picture);
        all.remove("own-17-q2").unwrap();
        all.sweep();
        assert!(!all.pdf("own-17-q2").exists());
        // Without its PDF it is no answer.
        all.save(&picture, None).unwrap();
        assert_eq!(all.load().len(), 1);
    }
}
