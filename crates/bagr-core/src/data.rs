//! The files under `data/`, exactly as `docs/PLAN.md` describes them. Also compiled into `build.rs`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::geom::Segment;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Season {
    Winter,
    Summer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Moed {
    A,
    B,
    /// Winter for those who missed it (month 2), late winter (3), special summer (9).
    Special,
}

impl Season {
    /// Season and moed by the month in the exam's id. `None` = there is no such sitting.
    pub fn of_month(month: u8) -> Option<(Season, Moed)> {
        Some(match month {
            1 => (Season::Winter, Moed::A),
            2 | 3 => (Season::Winter, Moed::Special),
            6 => (Season::Summer, Moed::A),
            8 => (Season::Summer, Moed::B),
            9 => (Season::Summer, Moed::Special),
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextLayer {
    Full,
    Partial,
    #[default]
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Exam {
    pub id: String,
    pub code: String,
    pub units: u8,
    pub paper: u8,
    pub year: u16,
    pub month: u8,
    pub season: Season,
    pub moed: Moed,
    pub url: String,
    pub bytes: u64,
    pub sha256: String,
    pub pages: u32,
    #[serde(default)]
    pub text_layer: TextLayer,
    /// Set when the PDF is not what its URL says.
    #[serde(default)]
    pub problem: Option<String>,
    /// The name of an exam that the user added, see [`crate::own`]. It has no sitting and no address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub schema: u32,
    pub exams: Vec<Exam>,
    /// Sittings that were looked for and not found.
    #[serde(default)]
    pub missing: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuestionFile {
    pub schema: u32,
    pub exam_id: String,
    #[serde(default)]
    pub instructions: String,
    pub questions: Vec<QuestionEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuestionEntry {
    pub id: String,
    pub number: u32,
    #[serde(default)]
    pub chapter: Option<u32>,
    #[serde(default)]
    pub chapter_title: Option<String>,
    #[serde(default)]
    pub points: Option<String>,
    pub segments: Vec<Segment>,
    /// Why a person should look at the cut. Empty = confident.
    #[serde(default)]
    pub review: Vec<String>,
    /// The canonical question, when this one is identical to it.
    #[serde(default)]
    pub same_as: Option<String>,
    /// Set for one of the small questions that together make a question of which the pupil answers some, such as
    /// question 1 of paper 35571. They have the same `number`, and stand here instead of the question as a whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub small: Option<Small>,
}

/// The place of a small question in its question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Small {
    /// 1 for א.
    pub n: u32,
    /// How many there are.
    pub of: u32,
    /// How many of them the exam asks to answer, if that was read.
    #[serde(default)]
    pub choose: Option<u32>,
}

/// The id of a question, or of small question `small` of it.
pub fn question_id(exam_id: &str, number: u32, small: Option<u32>) -> String {
    match small {
        Some(n) => format!("{exam_id}-q{number}-{n}"),
        None => format!("{exam_id}-q{number}"),
    }
}

/// The id of the question that a small question is a part of.
pub fn whole_id(id: &str) -> Option<&str> {
    let (whole, n) = id.rsplit_once('-')?;
    let (_, q) = whole.rsplit_once("-q")?;
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    (number(n) && number(q)).then_some(whole)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    High,
    Low,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TagFile {
    pub schema: u32,
    pub exam_id: String,
    pub questions: Vec<TagEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TagEntry {
    pub id: String,
    /// The first is the primary topic.
    pub topics: Vec<String>,
    #[serde(default)]
    pub contents: Vec<String>,
    #[serde(default)]
    pub summary: String,
    pub confidence: Confidence,
    #[serde(default)]
    pub note: String,
    /// How hard it is beside the other questions of its paper, 1 (easy) to 5 (hard); 0 = not known. An estimate, see
    /// `tools/difficulty`.
    #[serde(default, skip_serializing_if = "no_level")]
    pub difficulty: u8,
}

fn no_level(n: &u8) -> bool {
    *n == 0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Label {
    pub id: String,
    pub he: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContentLabel {
    pub id: String,
    pub he: String,
    pub group: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Taxonomy {
    pub schema: u32,
    pub topics: Vec<Label>,
    #[serde(default)]
    pub groups: Vec<Label>,
    pub contents: Vec<ContentLabel>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SolutionKind {
    /// Only the results.
    FinalAnswers,
    /// Worked out in full.
    Full,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SolutionEntry {
    pub exam_id: String,
    pub url: String,
    pub bytes: u64,
    pub sha256: String,
    pub pages: u32,
    pub kind: SolutionKind,
    /// Question number to the page its solution starts on, counted from 0.
    pub questions: BTreeMap<u32, u32>,
    /// First and last page that may be shown; the others answer other versions of the exam.
    pub show_pages: [u32; 2],
    /// Where to cut the last shown page, in points from its top.
    #[serde(default)]
    pub show_bottom: Option<f32>,
    /// Question number to the regions that answer it and nothing else, in reading order. `tools/cut/answers.py` finds them.
    #[serde(default)]
    pub parts: BTreeMap<u32, Vec<Segment>>,
    /// The same for small questions, by the number of the question and then by their own. Missing where they could
    /// not be told apart; then no small question has an answer.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub small: BTreeMap<u32, Vec<Vec<Segment>>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SolutionFile {
    pub schema: u32,
    pub solutions: Vec<SolutionEntry>,
    #[serde(default)]
    pub missing: Vec<String>,
}

/// Everything under `data/` that the app needs.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Bundle {
    pub manifest: Manifest,
    pub taxonomy: Taxonomy,
    pub questions: Vec<QuestionFile>,
    pub tags: Vec<TagFile>,
    #[serde(default)]
    pub solutions: SolutionFile,
}

/// One line per bad file, each naming the file.
#[derive(Debug)]
pub struct LoadError(pub Vec<String>);

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.join("\n"))
    }
}
impl std::error::Error for LoadError {}

/// Reads a `data/` directory. Missing files and folders are fine; unreadable or malformed ones are errors.
pub fn load_dir(dir: &Path) -> Result<Bundle, LoadError> {
    let mut errors = Vec::new();
    let bundle = Bundle {
        manifest: read(&dir.join("manifest.json"), &mut errors).unwrap_or_default(),
        taxonomy: read(&dir.join("taxonomy.json"), &mut errors).unwrap_or_default(),
        questions: read_all(&dir.join("questions"), &mut errors),
        tags: read_all(&dir.join("tags"), &mut errors),
        solutions: read(&dir.join("solutions.json"), &mut errors).unwrap_or_default(),
    };
    if errors.is_empty() { Ok(bundle) } else { Err(LoadError(errors)) }
}

fn read<T: DeserializeOwned>(path: &Path, errors: &mut Vec<String>) -> Option<T> {
    #[derive(Deserialize)]
    struct Head {
        schema: u32,
    }
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            errors.push(format!("{}: {e}", path.display()));
            return None;
        }
    };
    let text = text.trim_start_matches('\u{feff}');
    let parsed = serde_json::from_str::<Head>(text).and_then(|h| Ok((h.schema, serde_json::from_str(text)?)));
    match parsed {
        Ok((1, value)) => Some(value),
        Ok((n, _)) => {
            errors.push(format!("{}: unsupported schema {n}", path.display()));
            None
        }
        Err(e) => {
            errors.push(format!("{}: {e}", path.display()));
            None
        }
    }
}

fn read_all<T: DeserializeOwned>(dir: &Path, errors: &mut Vec<String>) -> Vec<T> {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(e) => {
            errors.push(format!("{}: {e}", dir.display()));
            return Vec::new();
        }
    };
    let mut paths: Vec<PathBuf> =
        entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    paths.sort();
    paths.iter().filter_map(|p| read(p, errors)).collect()
}
