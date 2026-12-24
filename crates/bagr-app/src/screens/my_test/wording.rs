//! The texts of a test: from the markup it is saved in to what a field shows and back, and what depends on their words.

use crate::fields::{UNDERLINE, fraction};

const SLASH: char = '⁄';
const NARROW: char = '\u{202f}';

fn part(c: char) -> bool {
    c.is_ascii_alphanumeric()
}

/// `__שלוש__` and `{33 1/3}` become underlined text and a readable fraction, so that nobody has to know the markup.
pub fn to_field(markup: &str) -> String {
    let lines = markup.split('\n').map(|line| {
        let mut out = String::with_capacity(line.len() + 4);
        let mut on = false;
        let mut rest = line;
        while let Some(c) = rest.chars().next() {
            let run = rest.len() - rest.trim_start_matches('_').len();
            if run == 2 && (on || rest[2..].contains("__")) {
                out.push(UNDERLINE);
                on = !on;
                rest = &rest[2..];
            } else if run > 0 {
                out.push_str(&rest[..run]);
                rest = &rest[run..];
            } else if let Some((text, tail)) = stacked(rest) {
                out.push_str(&text);
                rest = tail;
            } else {
                if let Some((above, below)) = vulgar(c) {
                    let digits = out.len() - out.trim_end_matches(|c: char| c.is_ascii_digit()).len();
                    let whole = out.split_off(out.len() - digits);
                    out.push_str(&fraction(&whole, above, below));
                } else {
                    out.push(c);
                }
                rest = &rest[c.len_utf8()..];
            }
        }
        if on {
            out.push(UNDERLINE);
        }
        out
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// `{33 1/3}` at the start of `text`, and what follows it.
fn stacked(text: &str) -> Option<(String, &str)> {
    let (body, tail) = text.strip_prefix('{')?.split_once('}')?;
    let (left, below) = body.split_once('/')?;
    let (whole, above) = left.trim().rsplit_once(' ').unwrap_or(("", left.trim()));
    let ok = |s: &str| !s.is_empty() && s.chars().all(part);
    let fine = ok(above) && ok(below.trim()) && (whole.is_empty() || ok(whole.trim()));
    fine.then(|| (fraction(whole.trim(), above, below.trim()), tail))
}

fn vulgar(c: char) -> Option<(&'static str, &'static str)> {
    Some(match c {
        '½' => ("1", "2"),
        '⅓' => ("1", "3"),
        '⅔' => ("2", "3"),
        '¼' => ("1", "4"),
        '¾' => ("3", "4"),
        _ => return None,
    })
}

pub fn from_field(text: &str) -> String {
    // The markup ends with its line; an underlined part of a field may go on.
    let mut on = false;
    text.split('\n').map(|line| line_from_field(line, &mut on)).collect::<Vec<_>>().join("\n")
}

fn line_from_field(line: &str, on: &mut bool) -> String {
    let mut out = String::with_capacity(line.len() + 8);
    if *on {
        out.push_str("__");
    }
    let mut rest = line;
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        if c == UNDERLINE {
            *on = !*on;
            // Nothing in between.
            if !*on && out.ends_with("__") {
                out.truncate(out.len() - 2);
            } else {
                out.push_str("__");
            }
        } else if c == SLASH {
            let above = out.len() - out.trim_end_matches(part).len();
            let below = rest.len() - rest.trim_start_matches(part).len();
            if above == 0 || below == 0 {
                out.push(c);
                continue;
            }
            let above = out.split_off(out.len() - above);
            let whole = match out.strip_suffix(NARROW).map(|w| (w.trim_end_matches(part).len(), w.len())) {
                Some((from, to)) if from < to => {
                    let whole = format!("{} ", &out[from..to]);
                    out.truncate(from);
                    whole
                }
                _ => String::new(),
            };
            out.push_str(&format!("{{{whole}{above}/{}}}", &rest[..below]));
            rest = &rest[below..];
        } else {
            out.push(c);
        }
    }
    if *on {
        match out.strip_suffix("__") {
            Some(s) => out.truncate(s.len()),
            None => out.push_str("__"),
        }
    }
    out
}

/// Without any markup, for a list or a file name.
pub fn plain(markup: &str) -> String {
    to_field(markup).chars().filter(|&c| c != UNDERLINE).map(|c| if c == NARROW { ' ' } else { c }).collect()
}

const COUNTS: [&str; 8] = ["אחת", "שתיים", "שלוש", "ארבע", "חמש", "שש", "שבע", "שמונה"];

/// Where the instructions say how many questions to answer (`ענו על __שלוש__ מן`), and how many.
fn answers_at(instructions: &str) -> Option<(std::ops::Range<usize>, usize)> {
    let start = instructions.find("ענו על ")? + "ענו על ".len();
    let start = start + if instructions[start..].starts_with("__") { 2 } else { 0 };
    let rest = &instructions[start..];
    let end = rest.find(|c: char| !c.is_alphabetic()).unwrap_or(rest.len());
    let n = COUNTS.iter().position(|w| *w == &rest[..end])?;
    Some((start..start + end, n + 1))
}

/// How many questions the instructions ask for, when they say it in the usual words.
pub fn answers(instructions: &str) -> Option<usize> {
    answers_at(instructions).map(|a| a.1)
}

/// 100 points shared by `n` questions.
fn points(n: usize) -> String {
    let (whole, rest) = (100 / n, 100 % n);
    if rest == 0 {
        return whole.to_string();
    }
    let common = (1..=rest).rev().find(|d| rest.is_multiple_of(*d) && n.is_multiple_of(*d)).unwrap_or(1);
    format!("{{{whole} {}/{}}}", rest / common, n / common)
}

/// The instructions for another number of questions; the points of a question follow if they shared 100 before.
pub fn with_answers(instructions: &str, n: usize) -> Option<String> {
    let (at, old) = answers_at(instructions)?;
    let word = COUNTS.get(n.checked_sub(1)?)?;
    let (before, after) = (&instructions[..at.start], &instructions[at.end..]);
    let old = points(old);
    let after = match after.find("לכל שאלה").and_then(|i| Some(i + after[i..].find(&old)?)) {
        // Close behind the words, and not the start of a longer number.
        Some(i) if !after[i + old.len()..].starts_with(|c: char| c.is_ascii_digit()) => {
            format!("{}{}{}", &after[..i], points(n), &after[i + old.len()..])
        }
        _ => after.to_owned(),
    };
    Some(format!("{before}{word}{after}"))
}

/// A name for the PDF, which Windows accepts.
pub fn file_name(name: &str) -> String {
    let clean: String = plain(name)
        .chars()
        .map(|c| match c {
            '"' => '״',
            '/' | '\\' | ':' | '*' | '?' | '<' | '>' | '|' | '⁄' => '-',
            c if c.is_control() || c.is_whitespace() => ' ',
            c => c,
        })
        .filter(|c| !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .take(80)
        .collect();
    let words = clean.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let name = words.trim_matches(['.', ' ', '-']);
    let device = |n: &str| {
        let base = n.split('.').next().unwrap_or(n).trim().to_ascii_uppercase();
        let numbered = |p: &str| {
            base.strip_prefix(p).is_some_and(|d| d.len() == 1 && d != "0" && d.as_bytes()[0].is_ascii_digit())
        };
        matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT")
    };
    if name.is_empty() || device(name) { "מבחן במתמטיקה".into() } else { name.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    const USUAL: &str = "ענו על __שלוש__ מן השאלות 1–5, על שאלה __אחת__ לפחות מכל פרק (לכל שאלה – {33 1/3} נקודות).";

    #[test]
    fn markup_survives_the_field() {
        let field = to_field(USUAL);
        assert!(
            field.contains("\u{2060}שלוש\u{2060}")
                && field.contains("– 33\u{202f}1⁄3 נקודות")
                && !field.contains(['_', '{'])
        );
        for text in [USUAL, "", "פרק\n__א__ ב", "{1/2} ו־{x/2}", "f(x)={a+b/c}", "שם: ____", "a_b", "{no}", "__א", "7⁄"]
        {
            assert_eq!(from_field(&to_field(text)), text);
        }
        assert_eq!(to_field("33⅓"), "33\u{202f}1⁄3");
        assert_eq!(from_field("א\u{2060}\u{2060}ב"), "אב");
        assert_eq!(from_field("\u{2060}א\nב\u{2060}"), "__א__\n__ב__");
        assert_eq!(plain("__שלוש__ {33 1/3}"), "שלוש 33 1⁄3");
    }

    #[test]
    fn number_of_answers() {
        assert_eq!(answers(USUAL), Some(3));
        let four = with_answers(USUAL, 4).unwrap();
        assert!(
            four.starts_with("ענו על __ארבע__ מן") && four.contains("על שאלה __אחת__") && four.contains("– 25 נקודות")
        );
        assert_eq!(with_answers(&four, 3).unwrap(), USUAL);
        assert!(with_answers(USUAL, 6).unwrap().contains("{16 2/3}"));
        assert!(with_answers(USUAL, 0).is_none() && with_answers(USUAL, 9).is_none());
        assert_eq!(answers("ענו על כל השאלות."), None);
        assert_eq!(with_answers("ענו על שתיים (לכל שאלה 500 נק׳)", 1).unwrap(), "ענו על אחת (לכל שאלה 500 נק׳)");
    }

    #[test]
    fn file_names() {
        assert_eq!(file_name("מתכונת 1/2: \"ב\"?"), "מתכונת 1-2- ״ב״");
        assert_eq!(file_name("  __א__\n ב.. "), "א ב");
        for bad in ["", "...", "con", "NUL.x", "com1"] {
            assert_eq!(file_name(bad), "מבחן במתמטיקה");
        }
        assert_eq!(file_name(&"א".repeat(300)).chars().count(), 80);
    }
}
