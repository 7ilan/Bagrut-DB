//! Hebrew text folding for search.

/// Folds spelling and typing differences: niqqud, geresh and gershayim, maqaf and punctuation, final letters,
/// case, doubled yod and vav (`גאומטרייה` = `גאומטריה`), whitespace. Words come out separated by single spaces.
pub fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last = ' ';
    for c in s.chars() {
        let c = match c {
            // Quotes join (יח״ל = יחל); points, accents and invisible direction marks vanish.
            '\'' | '"' | '׳' | '״' | '‘' | '’' | '“' | '”' | '`' => continue,
            '\u{5be}' | '\u{5c0}' | '\u{5c3}' | '\u{5c6}' => ' ',
            '\u{591}'..='\u{5c7}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' => {
                continue;
            }
            'ך' => 'כ',
            'ם' => 'מ',
            'ן' => 'נ',
            'ף' => 'פ',
            'ץ' => 'צ',
            // Tested first because nearly all text is this; the general test is slow.
            'א'..='ת' => c,
            c if c.is_alphanumeric() => c,
            _ => ' ',
        };
        if c == last && matches!(c, ' ' | 'י' | 'ו') {
            continue;
        }
        last = c;
        if c.is_uppercase() {
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    // The older spelling גיאומטריה.
    if out.contains("גיאו") { out.replace("גיאו", "גאו") } else { out }
}

/// Normalised text padded with spaces, so that a query can ask for the start or end of a word.
pub(crate) fn haystack(parts: &[&str]) -> String {
    let mut s = String::from(" ");
    for p in parts {
        let n = normalize(p);
        if !n.is_empty() {
            s.push_str(&n);
            s.push(' ');
        }
    }
    s
}

/// All words that can be found, normalised, each with how it is written and how often it is there.
#[derive(Debug, Clone, Default)]
pub(crate) struct Words(std::collections::HashMap<String, (String, u32)>);

impl Words {
    pub fn add(&mut self, text: &str) {
        for raw in text.split(|c: char| c.is_whitespace() || matches!(c, '־' | '-' | '/' | ',' | '(' | ')' | ':' | '.')) {
            let word = normalize(raw);
            if !word.is_empty() && !word.contains(' ') {
                self.0.entry(word).or_insert_with(|| (raw.trim_matches(['"', '\'', ';', '!', '?']).to_owned(), 0)).1 += 1;
            }
        }
    }

    fn has(&self, word: &str) -> bool {
        self.0.contains_key(word)
    }

    /// Whether some word contains this.
    fn holds(&self, part: &str) -> bool {
        self.has(part) || self.0.keys().any(|w| w.contains(part))
    }

    /// The word that was probably meant: one letter wrong, two in a long word. The most common of the nearest.
    fn nearest(&self, word: &str) -> Option<&str> {
        let letters: Vec<char> = word.chars().collect();
        if letters.len() < 4 || !letters.iter().all(|c| c.is_alphabetic()) {
            return None;
        }
        let most = if letters.len() < 7 { 1 } else { 2 };
        let near = self.0.iter().filter_map(|(w, (written, count))| {
            let other: Vec<char> = w.chars().collect();
            if other.len() < 4 || other.len().abs_diff(letters.len()) > most {
                return None;
            }
            let d = distance(&letters, &other);
            (d <= most).then_some((d, std::cmp::Reverse(*count), w, written.as_str()))
        });
        near.min().map(|n| n.3)
    }
}

/// Letters to add, remove, change or swap with the next one.
fn distance(a: &[char], b: &[char]) -> usize {
    let mut rows = vec![vec![0; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            rows[i][j] = if i == 0 || j == 0 {
                i + j
            } else {
                let mut d = (rows[i - 1][j] + 1)
                    .min(rows[i][j - 1] + 1)
                    .min(rows[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]));
                if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    d = d.min(rows[i - 2][j - 2] + 1);
                }
                d
            };
        }
    }
    rows[a.len()][b.len()]
}

/// One thing that was asked for.
#[derive(Debug)]
pub(crate) enum Term {
    /// Any of these.
    Words(Vec<memchr::memmem::Finder<'static>>),
    /// `שאלה 3`
    Number(u32),
}

impl Term {
    pub fn is_in(&self, text: &str) -> bool {
        matches!(self, Term::Words(any) if any.iter().any(|f| f.find(text.as_bytes()).is_some()))
    }
}

/// A free-text query: every term has to appear somewhere.
#[derive(Debug, Default)]
pub(crate) struct Query {
    terms: Vec<Term>,
    /// The text with misspelled words put right, if there were any.
    pub corrected: Option<String>,
}

/// Other forms of a normalised Hebrew word: singular and plural, and without ה at the start.
fn forms(word: &str, words: &Words) -> Vec<String> {
    let mut out = vec![word.to_owned()];
    let len = |s: &str| s.chars().count();
    if !word.starts_with(|c| ('א'..='ת').contains(&c)) {
        return out;
    }
    // A prefix is one if a word is left.
    let bare = |w: &str| w.strip_prefix('ה').filter(|rest| len(rest) >= 3 && words.has(rest)).map(str::to_owned);
    out.extend(bare(word));
    for w in out.clone() {
        if let Some(stem) = w.strip_suffix("ימ").filter(|s| len(s) >= 3) {
            out.push(stem.into());
        } else if let Some(stem) = w.strip_suffix("ות").filter(|s| len(s) >= 3) {
            out.extend([format!("{stem}ה"), format!("{stem}ת")]);
            if len(stem) >= 4 {
                out.push(stem.into());
            }
        } else if let Some(stem) = w.strip_suffix(['ה', 'ת']).filter(|s| len(s) >= 3) {
            out.extend([format!("{stem}ות"), format!("{stem}ת")]);
        }
    }
    for w in out.clone() {
        out.extend(bare(&w));
    }
    out.sort();
    out.dedup();
    out
}

impl Query {
    pub fn parse(text: &str, vocabulary: &Words) -> Query {
        let finder = |s: &str| memchr::memmem::Finder::new(s.as_bytes()).into_owned();
        let normal = normalize(text);
        let words: Vec<&str> = normal.split(' ').filter(|w| !w.is_empty()).collect();
        let mut query = Query::default();
        let mut said = Vec::new();
        let mut at = 0;
        while let Some(&w) = words.get(at) {
            let next = words.get(at + 1).copied();
            at += 1;
            said.push(w.to_owned());
            let one = w.chars().count() == 1;
            if matches!(w, "שאלה" | "שאלות")
                && let Some(n) = next.and_then(|n| n.parse().ok()).filter(|n| (1..=20).contains(n))
            {
                at += 1;
                said.extend(next.map(str::to_owned));
                query.terms.push(Term::Number(n));
            } else if w == "מועד" && next.is_some_and(|n| n.chars().count() == 1) {
                at += 1;
                said.extend(next.map(str::to_owned));
                query.terms.push(Term::Words(vec![finder(&format!(" מועד {} ", next.unwrap_or_default()))]));
            } else if one {
                // One letter appears inside nearly everything; ask for a word that starts with it.
                query.terms.push(Term::Words(vec![finder(&format!(" {w}"))]));
            } else {
                let mut any = forms(w, vocabulary);
                if !any.iter().any(|f| vocabulary.holds(f)) {
                    // וקטורים, לאליפסה: a joined letter in front of a word that is there.
                    let rest = w.strip_prefix(['ו', 'ב', 'ל', 'מ', 'ש', 'כ']).unwrap_or(w);
                    let joined = forms(rest, vocabulary);
                    if rest.chars().count() >= 3 && joined.iter().any(|f| vocabulary.has(f)) {
                        any = joined;
                    } else if let Some(meant) = vocabulary.nearest(w) {
                        any = forms(&normalize(meant), vocabulary);
                        said.pop();
                        said.push(meant.to_owned());
                        query.corrected = Some(String::new());
                    }
                }
                query.terms.push(Term::Words(any.iter().map(|f| finder(f)).collect()));
            }
        }
        if query.corrected.is_some() {
            query.corrected = Some(said.join(" "));
        }
        query
    }
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }
    pub fn terms(&self) -> &[Term] {
        &self.terms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(q: &str, h: &str) -> bool {
        let mut words = Words::default();
        words.add(h);
        let h = haystack(&[h]);
        Query::parse(q, &words).terms().iter().all(|t| t.is_in(&h))
    }

    #[test]
    fn forms_of_a_word() {
        for (asked, there) in [
            ("אליפסות", "אליפסה"),
            ("פרבולה", "שתי פרבולות"),
            ("האליפסה", "אליפסה"),
            ("המעגלים", "מעגל"),
            ("וקטור", "וקטורים"),
            ("נגזרות", "גרף הנגזרת"),
            ("משוואות", "משוואה ריבועית"),
            ("לאליפסה", "אליפסה"),
            ("אליפסא", "אליפסה"),
            ("ליפסה", "אליפסה"),
            ("היפרבלוה", "היפרבולה"),
            ("אסימטוטות", "אסימפטוטות"),
        ] {
            assert!(hit(asked, there), "{asked} {there}");
        }
        for (asked, there) in [("2023", "2024"), ("שורש", "סדרה"), ("גדל", "גדר"), ("הסתברות", "סתיו")] {
            assert!(!hit(asked, there), "{asked} {there}");
        }
    }

    #[test]
    fn what_was_meant() {
        let mut words = Words::default();
        words.add("אליפסה מקום גאומטרי קיץ 2023");
        let meant = |q: &str| Query::parse(q, &words).corrected;
        assert_eq!(meant("אליפצה 2023").as_deref(), Some("אליפסה 2023"));
        assert_eq!((meant("אליפסה"), meant("אליפ"), meant("xyz")), (None, None, None));
        words.add("שורה שורש");
        let row = Query::parse("שורה", &words);
        assert!(row.corrected.is_none() && !row.terms()[0].is_in(" שורש "), "a word that is there is what is meant");
        assert!(matches!(Query::parse("שאלה 3", &words).terms(), [Term::Number(3)]));
        assert!(matches!(Query::parse("שאלות", &words).terms(), [Term::Words(_)]));
    }

    #[test]
    fn folding() {
        assert_eq!(normalize("  מָקוֹם   גֵּאוֹמֶטְרִי "), "מקומ גאומטרי");
        assert_eq!(normalize("5 יח״ל"), normalize("5 יח\"ל"));
        assert_eq!(normalize("דה־מואבר"), normalize("דה-מואבר"));
        assert_eq!(normalize("גאומטרייה"), normalize("גיאומטריה"));
        assert_eq!(normalize("שוויון"), normalize("שויון"));
        assert_eq!(normalize("חורף\u{200f} Sin(X)"), "חורפ sin x");
        assert_eq!(normalize("׳ ״ -"), "");
    }

    #[test]
    fn queries() {
        assert!(hit("אליפס", "מקום גאומטרי: אליפסה"));
        assert!(hit("אליפסה מקום", "מקום גאומטרי: אליפסה"));
        assert!(!hit("אליפסה מעגל", "מקום גאומטרי: אליפסה"));
        assert!(hit("מועד ב", "קיץ 2023, מועד ב"));
        assert!(!hit("מועד ב", "קיץ 2023, מועד א, בעיות"));
        assert!(!hit("ל", "אליפסה"));
        assert!(Query::parse(" - ", &Words::default()).is_empty());
    }
}
