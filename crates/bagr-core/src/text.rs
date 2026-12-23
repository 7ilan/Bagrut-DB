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

/// A free-text query: every term has to appear somewhere.
#[derive(Debug)]
pub(crate) struct Query(Vec<memchr::memmem::Finder<'static>>);

impl Query {
    pub fn parse(text: &str) -> Query {
        let normal = normalize(text);
        let mut words = normal.split(' ').filter(|w| !w.is_empty()).peekable();
        let mut terms = Vec::new();
        while let Some(w) = words.next() {
            let term = if w == "מועד" && words.peek().is_some_and(|n| n.chars().count() == 1) {
                format!(" מועד {} ", words.next().unwrap_or_default())
            } else if w.chars().count() == 1 {
                // One letter appears inside nearly everything; ask for a word that starts with it.
                format!(" {w}")
            } else {
                w.to_owned()
            };
            terms.push(memchr::memmem::Finder::new(term.as_bytes()).into_owned());
        }
        Query(terms)
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn terms(&self) -> &[memchr::memmem::Finder<'static>] {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(q: &str, h: &str) -> bool {
        let h = haystack(&[h]);
        Query::parse(q).terms().iter().all(|t| t.find(h.as_bytes()).is_some())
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
        assert!(Query::parse(" - ").is_empty());
    }
}
