//! The line of instructions of a test, written from what is in the test until the user writes it by hand.

use serde::{Deserialize, Serialize};

pub const COUNTS: [&str; 10] = ["אחת", "שתיים", "שלוש", "ארבע", "חמש", "שש", "שבע", "שמונה", "תשע", "עשר"];
const BEFORE: [&str; 10] = ["שאלה אחת", "שתי", "שלוש", "ארבע", "חמש", "שש", "שבע", "שמונה", "תשע", "עשר"];

/// What the instructions say, apart from the numbers of the questions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    /// How many questions are to be answered. 0 = as many as they like, up to 100 points.
    pub answers: u32,
    /// Points for each question, when they are not 100 shared by the answers: the exams give 22 for each of five.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<u32>,
    /// `על שאלה אחת לפחות מכל פרק`
    #[serde(default)]
    pub each_chapter: bool,
    /// How many questions there will be; stands in for them while there are none.
    pub of: u32,
}

impl Default for Rule {
    fn default() -> Rule {
        Rule { answers: 3, points: None, each_chapter: true, of: 5 }
    }
}

/// What is in the test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    pub questions: u32,
    pub low: u32,
    pub high: u32,
    /// Chapters that have questions.
    pub chapters: u32,
    /// Every question says its own points.
    pub own_points: bool,
}

/// 100 points shared by `n` questions, in the markup of a sheet.
pub fn points(n: usize) -> String {
    let n = n.max(1);
    let (whole, rest) = (100 / n, 100 % n);
    if rest == 0 {
        return whole.to_string();
    }
    let common = (1..=rest).rev().find(|d| rest.is_multiple_of(*d) && n.is_multiple_of(*d)).unwrap_or(1);
    format!("{{{whole} {}/{}}}", rest / common, n / common)
}

fn count(n: u32) -> String {
    COUNTS.get(n.wrapping_sub(1) as usize).map_or_else(|| n.to_string(), |w| (*w).into())
}

impl Rule {
    /// How many are answered when there are `questions`.
    pub fn answered(&self, questions: u32) -> u32 {
        if questions == 0 { self.answers } else { self.answers.min(questions) }
    }

    /// Points of a question as text, when there are `questions`.
    pub fn points_each(&self, questions: u32) -> String {
        match self.points {
            Some(p) if self.answers == 0 || questions == 0 || self.answers < questions => p.to_string(),
            _ => points(self.answered(questions) as usize),
        }
    }

    pub fn text(&self, found: Found) -> String {
        let (questions, low, high) = match found.questions {
            0 => (self.of, 1, self.of),
            n => (n, found.low, found.high),
        };
        let each = self.points_each(questions);
        if self.answers == 0 {
            let many = match BEFORE.get(questions as usize - 1) {
                Some(one) if questions == 1 => (*one).to_owned(),
                Some(word) => format!("{word} שאלות"),
                None => format!("{questions} שאלות"),
            };
            let points = match found.own_points {
                true => "הניקוד רשום ליד כל שאלה.".to_owned(),
                false => format!("תשובה מלאה על שאלה מזכה ב־{each} נקודות."),
            };
            return format!(
                "במבחן זה {many}. {points} מותר לענות, באופן מלא או חלקי, על מספר שאלות כרצונכם, אך סך הנקודות שתוכלו \
                 לצבור לא יעלה על 100."
            );
        }
        let points = match found.own_points {
            true => " (הניקוד רשום ליד כל שאלה)".to_owned(),
            false if questions == 1 => " (100 נקודות)".to_owned(),
            false => format!(" (לכל שאלה – {each} נקודות)"),
        };
        if questions == 1 {
            return format!("ענו על שאלה {low}{points}.");
        }
        if self.answers >= questions {
            return format!("ענו על __כל__ השאלות {low}–{high}{points}.");
        }
        let chapters = if found.questions == 0 { 2 } else { found.chapters };
        let each_chapter = match self.each_chapter && chapters > 1 && self.answers >= chapters {
            true => ", על שאלה __אחת__ לפחות מכל פרק",
            false => "",
        };
        format!("ענו על __{}__ מן השאלות {low}–{high}{each_chapter}{points}.", count(self.answers))
    }

    /// The rule behind a line of a test that was saved before there were rules, if it is the line the program wrote,
    /// whatever its numbers.
    pub fn read(text: &str) -> Option<Rule> {
        let bare = |s: &str| s.chars().filter(|c| !c.is_ascii_digit()).collect::<String>();
        (1..=8).map(|answers| Rule { answers, ..Rule::default() }).find(|rule| {
            let usual = format!(
                "ענו על __{}__ מן השאלות 1–5, על שאלה __אחת__ לפחות מכל פרק (לכל שאלה – {} נקודות).",
                count(rule.answers),
                points(rule.answers as usize)
            );
            bare(&usual) == bare(text)
        })
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    const USUAL: &str = "ענו על __שלוש__ מן השאלות 1–5, על שאלה __אחת__ לפחות מכל פרק (לכל שאלה – {33 1/3} נקודות).";

    #[test]
    fn number_of_answers() {
        assert_eq!(answers(USUAL), Some(3));
        let four = with_answers(USUAL, 4).unwrap();
        assert!(
            four.starts_with("ענו על __ארבע__ מן") && four.contains("על שאלה __אחת__") && four.contains("– 25 נקודות")
        );
        assert_eq!(with_answers(&four, 3).unwrap(), USUAL);
        assert!(with_answers(USUAL, 6).unwrap().contains("{16 2/3}"));
        assert!(with_answers(USUAL, 0).is_none() && with_answers(USUAL, 11).is_none());
        assert_eq!(answers("ענו על כל השאלות."), None);
        assert_eq!(with_answers("ענו על שתיים (לכל שאלה 500 נק׳)", 1).unwrap(), "ענו על אחת (לכל שאלה 500 נק׳)");
    }

    fn found(questions: u32, chapters: u32) -> Found {
        Found { questions, low: 1, high: questions, chapters, own_points: false }
    }

    #[test]
    fn follows_the_questions() {
        let rule = Rule::default();
        let usual = "ענו על __שלוש__ מן השאלות 1–5, על שאלה __אחת__ לפחות מכל פרק (לכל שאלה – {33 1/3} נקודות).";
        assert_eq!(rule.text(found(0, 0)), usual);
        assert_eq!(rule.text(found(5, 2)), usual);
        assert_eq!(rule.text(found(4, 1)), "ענו על __שלוש__ מן השאלות 1–4 (לכל שאלה – {33 1/3} נקודות).");
        assert_eq!(rule.text(found(3, 2)), "ענו על __כל__ השאלות 1–3 (לכל שאלה – {33 1/3} נקודות).");
        assert_eq!(rule.text(found(2, 2)), "ענו על __כל__ השאלות 1–2 (לכל שאלה – 50 נקודות).");
        assert_eq!(rule.text(found(1, 1)), "ענו על שאלה 1 (100 נקודות).");
        assert_eq!(rule.text(Found { own_points: true, ..found(3, 1) }), "ענו על __כל__ השאלות 1–3 (הניקוד רשום ליד כל שאלה).");
    }

    #[test]
    fn as_in_the_exams() {
        let five = Rule { answers: 5, points: Some(22), each_chapter: false, of: 8 };
        assert_eq!(five.text(found(0, 0)), "ענו על __חמש__ מן השאלות 1–8 (לכל שאלה – 22 נקודות).");
        assert_eq!(five.text(found(5, 3)), "ענו על __כל__ השאלות 1–5 (לכל שאלה – 20 נקודות).");
        let free = Rule { answers: 0, points: Some(25), each_chapter: false, of: 6 };
        assert!(free.text(found(0, 0)).starts_with("במבחן זה שש שאלות. תשובה מלאה על שאלה מזכה ב־25 נקודות. מותר"));
        assert!(free.text(found(2, 1)).starts_with("במבחן זה שתי שאלות."));
    }

    #[test]
    fn lines_of_older_tests() {
        let text = |n, range| {
            format!("ענו על __{n}__ מן השאלות {range}, על שאלה __אחת__ לפחות מכל פרק (לכל שאלה – {{33 1/3}} נקודות).")
        };
        assert_eq!(Rule::read(&text("שלוש", "1–4")), Some(Rule::default()));
        assert_eq!(Rule::read(&text("שלוש", "2–11")), Some(Rule::default()));
        assert_eq!(Rule::read("ענו על כל השאלות."), None);
        assert_eq!(Rule::read(""), None);
    }
}
