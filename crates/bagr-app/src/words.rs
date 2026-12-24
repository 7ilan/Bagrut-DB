//! Hebrew wording with numbers in it.

use std::fmt::Display;

/// A number, code or range inside Hebrew text, isolated so that it is never reordered: `33⅓`, `1–5`, `2004–2026`.
pub fn num(n: impl Display) -> String {
    format!("\u{2066}{n}\u{2069}")
}

/// `שאלה אחת`, `2 שאלות`.
pub fn questions(n: usize) -> String {
    if n == 1 { "שאלה אחת".into() } else { format!("{} שאלות", num(n)) }
}

/// `בגרות אחת`, `2 בגרויות`.
pub fn exams(n: usize) -> String {
    if n == 1 { "בגרות אחת".into() } else { format!("{} בגרויות", num(n)) }
}
