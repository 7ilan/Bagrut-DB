//! Guesses topics, contents and a summary from the words of a question. `model.bin` holds weights of single words and
//! word pairs, learned by `tools/train.py` from the questions that people tagged. It is a guess and says so.

use std::collections::{BTreeSet, HashMap};

use bagr_core::data::{Confidence, QuestionEntry, QuestionFile, TagEntry, TagFile, Taxonomy};

use crate::text::is_heb;

const NOTE: &str = "תיוג אוטומטי, עדיין לא נבדק";

/// Words that settle a content on their own, for contents too rare to learn. Checked against the tagged questions:
/// 48 of 50 right.
const SURE: [(&str, &str); 6] = [
    ("דלתון", "kite"),
    ("חרוט", "cone"),
    ("גליל", "cylinder"),
    ("רגרסיה", "regression"),
    ("הרגרסיה", "regression"),
    ("מתאם", "regression"),
];

/// What the weights look at: words, pairs of neighbours, the paper, and the place in the paper.
pub fn features(exam_id: &str, q: &QuestionEntry, text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for l in text.lines() {
        let ws = words(l);
        for p in ws.windows(2) {
            out.insert(format!("{} {}", p[0], p[1]));
        }
        out.extend(ws);
    }
    for w in words(q.chapter_title.as_deref().unwrap_or("")) {
        out.insert(format!("#{w}"));
    }
    let paper = exam_id.get(2..5).unwrap_or("");
    out.insert(format!("@{paper}"));
    out.insert(format!("@{paper}:{}", q.number));
    out
}

fn words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    // Vowel signs inside a word are dropped; the final forms of letters stay.
    let plain: String = line.chars().filter(|c| !('\u{0591}'..='\u{05c7}').contains(c)).collect();
    for t in plain.split(|c: char| !is_heb(c) && !c.is_ascii_alphabetic()) {
        if t.chars().all(is_heb) {
            let mut w: Vec<char> = t.chars().collect();
            // "and", "the", "in", "to", "that", "as" are written onto the word.
            while w.len() > 4 && "והבלשכ".contains(w[0]) {
                w.remove(0);
            }
            if w.len() > 1 {
                out.push(w.into_iter().collect());
            }
        } else if t.len() < 5 {
            out.push(t.to_ascii_lowercase());
        }
    }
    out
}

struct Label {
    id: String,
    /// Added up with the weights of the words found; above zero means yes.
    bias: f32,
    weights: Vec<(u16, i8)>,
    unit: f32,
}

struct Model {
    words: HashMap<String, u16>,
    /// One of them is the main topic: the highest score wins.
    main: Vec<Label>,
    /// Each may hold beside the others.
    also: Vec<Label>,
    contents: Vec<Label>,
}

/// Reads `model.bin`; `tools/train.py` describes the format. Letters are bytes: Hebrew from 0xE0, else ASCII.
struct Reader(&'static [u8]);

impl Reader {
    fn take(&mut self, n: usize) -> &'static [u8] {
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        a
    }
    fn u8(&mut self) -> u8 {
        self.take(1)[0]
    }
    fn u16(&mut self) -> u16 {
        u16::from_le_bytes([self.u8(), self.u8()])
    }
    fn f32(&mut self) -> f32 {
        f32::from_le_bytes([self.u8(), self.u8(), self.u8(), self.u8()])
    }
    fn word(&mut self) -> String {
        let n = self.u8() as usize;
        let letter = |&b: &u8| if b >= 0xe0 { char::from_u32(0x5d0 + b as u32 - 0xe0).unwrap() } else { b as char };
        self.take(n).iter().map(letter).collect()
    }
    fn labels(&mut self) -> Vec<Label> {
        (0..self.u16())
            .map(|_| Label {
                id: self.word(),
                bias: self.f32(),
                unit: self.f32(),
                weights: (0..self.u16()).map(|_| (self.u16(), self.u8() as i8)).collect(),
            })
            .collect()
    }
}

impl Model {
    fn load() -> Self {
        let mut r = Reader(include_bytes!("model.bin"));
        let words = (0..r.u16()).map(|i| (r.word(), i)).collect();
        Model { words, main: r.labels(), also: r.labels(), contents: r.labels() }
    }
}

impl Label {
    fn score(&self, seen: &[bool]) -> f32 {
        let sum: i32 = self.weights.iter().filter(|(i, _)| seen[*i as usize]).map(|(_, w)| *w as i32).sum();
        self.bias + self.unit * sum as f32
    }
}

pub fn guess(questions: &QuestionFile, texts: &[String], taxonomy: &Taxonomy) -> TagFile {
    let model = Model::load();
    let entries = questions.questions.iter().zip(texts).map(|(q, text)| {
        let mut seen = vec![false; model.words.len()];
        let found = features(&questions.exam_id, q, text);
        for f in &found {
            if let Some(&i) = model.words.get(f) {
                seen[i as usize] = true;
            }
        }
        // Yes-answers with their score, best first, as far as the taxonomy knows them.
        let pick = |labels: &[Label], known: &dyn Fn(&str) -> bool, least: f32| -> Vec<String> {
            let mut all: Vec<(f32, &str)> =
                labels.iter().filter(|l| known(&l.id)).map(|l| (l.score(&seen), l.id.as_str())).collect();
            all.retain(|a| a.0 > least);
            all.sort_by(|a, b| b.0.total_cmp(&a.0));
            all.into_iter().map(|a| a.1.to_string()).collect()
        };
        let is_topic = |id: &str| taxonomy.topics.iter().any(|t| t.id == id);
        let is_content = |id: &str| taxonomy.contents.iter().any(|t| t.id == id);
        let mut topics = pick(&model.main, &is_topic, f32::MIN);
        topics.truncate(1);
        for t in pick(&model.also, &is_topic, 0.0).into_iter().take(2) {
            if !topics.contains(&t) {
                topics.push(t);
            }
        }
        let mut contents: Vec<String> = pick(&model.contents, &is_content, 0.0).into_iter().take(8).collect();
        for (word, id) in SURE {
            if found.contains(word) && is_content(id) && !contents.iter().any(|c| c == id) {
                contents.push(id.into());
            }
        }
        TagEntry {
            id: q.id.clone(),
            summary: summary(&topics, &contents, taxonomy),
            topics,
            contents,
            confidence: Confidence::Low,
            note: NOTE.into(),
            difficulty: 0,
        }
    });
    TagFile { schema: 1, exam_id: questions.exam_id.clone(), questions: entries.collect() }
}

/// "וקטורים: פירמידה, מכפלה סקלרית". Only our own labels, never words of the exam.
fn summary(topics: &[String], contents: &[String], taxonomy: &Taxonomy) -> String {
    let topic = |id: &String| taxonomy.topics.iter().find(|t| t.id == *id).map(|t| t.he.as_str());
    let content = |id: &String| taxonomy.contents.iter().find(|t| t.id == *id).map(|t| t.he.as_str());
    let head = topics.iter().filter_map(topic).collect::<Vec<_>>().join(", ");
    let tail = contents.iter().take(4).filter_map(content).collect::<Vec<_>>().join(", ");
    if tail.is_empty() { head } else { format!("{head}: {tail}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bagr_core::data::{ContentLabel, Label as Topic};

    fn taxonomy() -> Taxonomy {
        let topic = |id: &str, he: &str| Topic { id: id.into(), he: he.into() };
        let content = |id: &str, he: &str| ContentLabel { id: id.into(), he: he.into(), group: String::new() };
        Taxonomy {
            topics: vec![
                topic("vectors", "וקטורים"),
                topic("probability", "הסתברות"),
                topic("statistics", "סטטיסטיקה"),
            ],
            contents: vec![
                content("pyramid", "פירמידה"),
                content("dot-product", "מכפלה סקלרית"),
                content("kite", "דלתון"),
                content("normal-distribution", "התפלגות נורמלית"),
            ],
            ..Default::default()
        }
    }

    fn question(text: &str, n: u32) -> TagEntry {
        let q = QuestionEntry {
            id: format!("35572-2027-1-q{n}"),
            number: n,
            chapter: None,
            chapter_title: Some("פרק ראשון – גאומטרייה אנליטית, וקטורים, מספרים מרוכבים".into()),
            points: None,
            segments: vec![],
            review: vec![],
            same_as: None,
            small: None,
        };
        let file =
            QuestionFile { schema: 1, exam_id: "35572-2027-1".into(), instructions: String::new(), questions: vec![q] };
        guess(&file, &[text.into()], &taxonomy()).questions.remove(0)
    }

    #[test]
    fn words_lose_what_is_written_onto_them() {
        assert_eq!(words("שבמשולש ABC, ln x והסתברות"), ["משולש", "abc", "ln", "x", "סתברות"]);
    }

    #[test]
    fn a_pyramid_with_vectors() {
        let t = question(
            "נתונה פירמידה SABCD שבסיסה דלתון.\nנסמן: u = AB , v = AD , w = AS . הביעו באמצעות u , v ו־ w את הווקטור SM .\nמצאו את משוואת המישור.",
            2,
        );
        assert_eq!(t.topics, ["vectors"]);
        assert!(t.contents.contains(&"pyramid".to_string()) && t.contents.contains(&"kite".to_string()), "{t:?}");
        assert!(t.summary.starts_with("וקטורים: "), "{t:?}");
        assert_eq!((t.confidence, t.note.as_str()), (Confidence::Low, NOTE));
    }

    #[test]
    fn a_question_without_words_still_gets_a_topic() {
        assert_eq!(question("", 1).topics.len(), 1);
    }

    #[test]
    fn the_weights_fit_the_words() {
        let m = Model::load();
        let all = m.main.iter().chain(&m.also).chain(&m.contents);
        assert!(all.flat_map(|l| &l.weights).all(|w| (w.0 as usize) < m.words.len()));
        assert!(m.words.len() > 500 && m.contents.len() > 50);
    }
}
