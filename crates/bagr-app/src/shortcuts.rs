//! Keyboard shortcuts by physical key: Ctrl+W must also work when the Hebrew layout sends a different letter.

/// The Latin letter or digit on the key that typed this text, in the Israeli or the US layout.
pub fn latin(text: &str) -> Option<char> {
    let mut chars = text.chars();
    let c = chars.next().filter(|_| chars.next().is_none())?;
    const HEBREW: &str = "שנבגקכעיןחלךצמםפ/רדאוה'סטז";
    match HEBREW.chars().position(|h| h == c) {
        Some(i) => Some((b'a' + i as u8) as char),
        None => c.is_ascii_graphic().then(|| c.to_ascii_lowercase()),
    }
}

#[cfg(test)]
mod tests {
    use super::latin;

    #[test]
    fn both_layouts() {
        let pairs = [("ש", 'a'), ("ב", 'c'), ("ס", 'x'), ("ה", 'v'), ("ז", 'z'), ("ט", 'y'), ("כ", 'f'), ("ל", 'k')];
        for (h, l) in pairs.into_iter().chain([("ד", 's'), ("פ", 'p'), ("'", 'w'), ("א", 't'), ("מ", 'n')]) {
            assert_eq!(latin(h), Some(l));
            assert_eq!(latin(&l.to_uppercase().to_string()), Some(l));
        }
        assert_eq!((latin("9"), latin(""), latin("ab"), latin("\t")), (Some('9'), None, None, None));
    }
}
