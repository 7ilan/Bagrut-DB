//! Hebrew names for exams, papers and questions.

use serde::{Deserialize, Serialize};

use crate::data::{Exam, Moed, Season, Small};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sitting {
    Winter,
    SummerA,
    SummerB,
}

impl Sitting {
    pub const ALL: [Sitting; 3] = [Sitting::Winter, Sitting::SummerA, Sitting::SummerB];

    pub fn of(exam: &Exam) -> Sitting {
        match (exam.season, exam.moed) {
            (Season::Winter, _) => Sitting::Winter,
            (Season::Summer, Moed::A) => Sitting::SummerA,
            (Season::Summer, Moed::B) => Sitting::SummerB,
        }
    }

    /// For a filter button.
    pub fn label(self) -> &'static str {
        match self {
            Sitting::Winter => "חורף",
            Sitting::SummerA => "קיץ, מועד א",
            Sitting::SummerB => "קיץ, מועד ב",
        }
    }
}

/// `חורף 2006`, `קיץ 2023`, `קיץ 2023, מועד ב`
pub fn exam_label(exam: &Exam) -> String {
    sitting_label(exam.year, Sitting::of(exam))
}

/// As [`exam_label`], for a table row.
pub fn sitting_label(year: u16, sitting: Sitting) -> String {
    match sitting {
        Sitting::Winter => format!("חורף {year}"),
        Sitting::SummerA => format!("קיץ {year}"),
        Sitting::SummerB => format!("קיץ {year}, מועד ב"),
    }
}

/// `572` for 35572: the form everyone uses.
pub fn short_code(code: &str) -> &str {
    code.strip_prefix("35").filter(|c| c.len() == 3).unwrap_or(code)
}

/// `5 יח״ל`
pub fn units_label(units: u8) -> String {
    format!("{units} יח״ל")
}

/// `שאלון 35582, 5 יח״ל`
pub fn paper_label(code: &str, units: u8) -> String {
    format!("שאלון {code}, {}", units_label(units))
}

/// `שאלה 3`, or `שאלה 1, סעיף ב` for a small question.
pub fn question_label(number: impl std::fmt::Display, small: Option<Small>) -> String {
    match small {
        Some(s) => format!("שאלה {number}, סעיף {}", letter(s.n)),
        None => format!("שאלה {number}"),
    }
}

/// `קיץ 2023, מועד ב, שאלון 35582, שאלה 3`: for a source line.
pub fn source_label(exam: &Exam, number: u32, small: Option<Small>) -> String {
    format!("{}, שאלון {}, {}", exam_label(exam), exam.code, question_label(number, small))
}

/// The number `n` in Hebrew letters: א, ב, ... י, יא, ... טו, טז, ... כ, כא. 1 to 999.
pub fn letter(n: u32) -> String {
    const HUNDREDS: [&str; 10] = ["", "ק", "ר", "ש", "ת", "תק", "תר", "תש", "תת", "תתק"];
    const TENS: [&str; 10] = ["", "י", "כ", "ל", "מ", "נ", "ס", "ע", "פ", "צ"];
    const ONES: [&str; 10] = ["", "א", "ב", "ג", "ד", "ה", "ו", "ז", "ח", "ט"];
    let digit = |by: u32| (n / by % 10) as usize;
    let rest = match n % 100 {
        // Not written with the letters of the Name.
        15 => "טו".to_owned(),
        16 => "טז".to_owned(),
        _ => format!("{}{}", TENS[digit(10)], ONES[digit(1)]),
    };
    format!("{}{rest}", HUNDREDS[digit(100)])
}

/// `פרק ראשון`, `פרק שני`, ...
pub fn chapter_label(n: usize) -> String {
    const ORDINALS: [&str; 10] =
        ["ראשון", "שני", "שלישי", "רביעי", "חמישי", "שישי", "שביעי", "שמיני", "תשיעי", "עשירי"];
    match n.checked_sub(1).and_then(|i| ORDINALS.get(i)) {
        Some(o) => format!("פרק {o}"),
        None => format!("פרק {n}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::exam;

    #[test]
    fn labels() {
        assert_eq!(exam_label(&exam("35007", 2006, 1)), "חורף 2006");
        assert_eq!(exam_label(&exam("35582", 2023, 6)), "קיץ 2023");
        assert_eq!(exam_label(&exam("35582", 2023, 8)), "קיץ 2023, מועד ב");
        assert_eq!(paper_label("35582", 5), "שאלון 35582, 5 יח״ל");
        assert_eq!(source_label(&exam("35582", 2023, 8), 3, None), "קיץ 2023, מועד ב, שאלון 35582, שאלה 3");
        assert_eq!(chapter_label(2), "פרק שני");
        assert_eq!((short_code("35007"), short_code("35")), ("007", "35"));
        assert_eq!(chapter_label(11), "פרק 11");
    }

    #[test]
    fn letters() {
        let all = |r: std::ops::RangeInclusive<u32>| r.map(letter).collect::<Vec<_>>().join(" ");
        assert_eq!(all(1..=12), "א ב ג ד ה ו ז ח ט י יא יב");
        assert_eq!(all(13..=22), "יג יד טו טז יז יח יט כ כא כב");
        assert_eq!((letter(115), letter(60)), ("קטו".into(), "ס".into()));
    }
}
