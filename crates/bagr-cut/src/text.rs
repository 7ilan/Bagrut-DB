//! Hebrew words from positioned characters, and small helpers for looking into them.
//! Words are compared "tight", without spaces: the gaps in the files are not reliable.

use crate::page::Char;

pub fn is_heb(c: char) -> bool {
    ('\u{05d0}'..='\u{05ea}').contains(&c)
}

pub fn squeeze(t: &str) -> String {
    t.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Text in reading order from the characters of one line. Good for words; formulas stay approximate.
pub fn logical<'a>(chars: impl Iterator<Item = &'a Char>) -> String {
    let mut cs: Vec<&Char> = chars.collect();
    cs.sort_by(|a, b| (b.x0 + b.x1).total_cmp(&(a.x0 + a.x1)));
    let mut out: Vec<char> = Vec::with_capacity(cs.len() + 8);
    let mut ltr: Vec<char> = Vec::new();
    let mut prev: Option<&Char> = None;
    for c in cs {
        let gap = prev.is_some_and(|p| p.x0 - c.x1 > 0.16 * c.size.max(6.0));
        if c.c.is_ascii_alphanumeric() || (!ltr.is_empty() && matches!(c.c, '.' | ',') && !gap) {
            if gap {
                if ltr.is_empty() { &mut out } else { &mut ltr }.push(' ');
            }
            ltr.push(c.c);
        } else {
            out.extend(ltr.drain(..).rev());
            if gap {
                out.push(' ');
            }
            out.push(c.c);
        }
        prev = Some(c);
    }
    out.extend(ltr.drain(..).rev());
    // Some files name a bracket by its shape, some by its meaning. The first one read must open.
    if out.iter().find(|c| matches!(c, '(' | ')')) == Some(&')') && out.contains(&'(') {
        for c in &mut out {
            *c = match *c {
                '(' => ')',
                ')' => '(',
                c => c,
            };
        }
    }
    one_space(&out.into_iter().collect::<String>())
}

pub fn one_space(t: &str) -> String {
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn starts(t: &str, with: &[&str]) -> bool {
    with.iter().any(|w| t.starts_with(w))
}

pub fn has(t: &str, any: &[&str]) -> bool {
    any.iter().any(|w| t.contains(w))
}

/// The first digits after `word` in a tight text, e.g. the 3 of "תשובהלשאלה3".
pub fn digit_after(t: &str, word: &str) -> bool {
    t.match_indices(word).any(|(i, w)| t[i + w.len()..].starts_with(|c: char| c.is_ascii_digit()))
}

const DASH: [char; 2] = ['-', '–'];

/// Puts a line of instructions right: spaces before punctuation, numbers torn apart, and the small third,
/// which stands above the line and gets lost: "33 נקודות" -> "33⅓ נקודות".
pub fn clean(t: &str) -> String {
    let mut s: Vec<char> = Vec::new();
    for c in t.chars() {
        if ",.:;!)".contains(c) {
            while s.last() == Some(&' ') {
                s.pop();
            }
        }
        if c == ' ' && s.last() == Some(&'(') {
            continue;
        }
        s.push(c);
    }
    let digit = |s: &[char], i: usize| s.get(i).is_some_and(|c| c.is_ascii_digit());
    let skip = |s: &[char], mut i: usize| {
        while s.get(i) == Some(&' ') {
            i += 1;
        }
        i
    };
    // "1 - .5" and "1-.5" are "1-5.": the full stop of the line, read on the wrong side.
    let mut i = 0;
    while i < s.len() {
        if DASH.contains(&s[i]) {
            let before = s[..i].iter().rposition(|&c| c != ' ').filter(|&k| s[k].is_ascii_digit());
            let mut j = skip(&s, i + 1);
            let stop = s.get(j).copied().filter(|c| matches!(c, '.' | ',')).filter(|_| digit(&s, j + 1));
            if let Some(stop) = stop.filter(|_| before.is_some() || j == i + 1) {
                s.remove(j);
                let mut end = j;
                while digit(&s, end) {
                    end += 1;
                }
                s.insert(end, stop);
                j = skip(&s, i + 1);
            }
            if let Some(k) = before.filter(|_| digit(&s, j)) {
                s.drain(i + 1..j);
                s.drain(k + 1..i);
                i = k + 1;
            }
        }
        i += 1;
    }
    let mut t: String = s.into_iter().collect();
    for n in ["3 3", "6 6"] {
        t = t.replace(&format!(" {n} "), &format!(" {} ", n.replace(' ', "")));
    }
    // A "1" set apart from its zeros.
    t = t.replace(" 1 00", " 100").replace(" 1 20", " 120");
    t = t.replace("השאלות", "השאלות ").replace("השאלות  ", "השאלות ").replace("השאלות :", "השאלות:");
    for z in ["שים לב0", "שים לב 0"] {
        if let Some(rest) = t.strip_prefix(z) {
            t = format!("שים לב!{rest}");
        }
    }
    let cs: Vec<char> = t.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < cs.len() {
        let two: String = cs[i..(i + 2).min(cs.len())].iter().collect();
        let part = match two.as_str() {
            "33" => '⅓',
            "66" => '⅔',
            _ => ' ',
        };
        if part != ' ' && !digit(&cs, i + 2) && !matches!(cs.get(i + 2), Some('⅓' | '⅔')) {
            out += &two;
            out.push(part);
            i += 2;
        } else {
            out.push(cs[i]);
            i += 1;
        }
    }
    one_space(&out)
}

/// A chapter title without its points: "(33⅓ נקודות)" goes, spaces are put right.
pub fn title(t: &str) -> String {
    let mut out = t.to_string();
    while let Some(a) = out.find('(') {
        let rest = &out[a..];
        let end = rest.find(')').map_or(rest.len(), |i| i + 1);
        if !rest[..end].contains("קודות") {
            break;
        }
        out.replace_range(a..a + end, "");
    }
    one_space(&out).trim_matches([' ', ',']).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(words: &[(&str, f64)]) -> Vec<Char> {
        // Every word is given as it stands on the page, from its left edge, 5 points a letter.
        let mut out = Vec::new();
        for &(w, x) in words {
            for (i, c) in w.chars().enumerate() {
                let x0 = x + 5.0 * i as f64;
                out.push(Char { c, x0, y0: 0.0, x1: x0 + 4.5, y1: 6.0, base: 6.0, size: 10.0 });
            }
        }
        out
    }

    #[test]
    fn visual_order_becomes_reading_order() {
        let l = line(&[("תודוקנ", 0.0), ("25", 40.0), ("הלאש", 60.0)]);
        assert_eq!(logical(l.iter()), "שאלה 25 נקודות");
        // Brackets named by shape, and by meaning.
        assert_eq!(logical(line(&[("(25)", 0.0)]).iter()), "(25)");
        assert_eq!(logical(line(&[(")25(", 0.0)]).iter()), "(25)");
    }

    #[test]
    fn instructions_are_put_right() {
        assert_eq!(clean("ענו על שלוש מן השאלות1 – .5"), "ענו על שלוש מן השאלות 1–5.");
        assert_eq!(clean("( לכל שאלה – 33 נקודות )"), "(לכל שאלה – 33⅓ נקודות)");
        assert_eq!(clean("לכל שאלה – 33⅓ נקודות"), "לכל שאלה – 33⅓ נקודות");
        assert_eq!(clean("לא יעלה על 1 00."), "לא יעלה על 100.");
        assert_eq!(clean("133 336"), "133⅓ 336");
    }

    #[test]
    fn titles_lose_their_points() {
        assert_eq!(title("פרק ראשון – אלגברה (33⅓ נקודות)"), "פרק ראשון – אלגברה");
        assert_eq!(title("פרק שני – וקטורים (במרחב)"), "פרק שני – וקטורים (במרחב)");
    }
}
