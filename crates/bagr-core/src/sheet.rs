//! The test sheet a user assembles. Everything printed on it is editable.

use serde::{Deserialize, Serialize};

/// Inline markup in every text field: `__text__` underlines, and `{33 1/3}` or `{1/3}` is a stacked fraction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sheet {
    pub schema: u32,
    pub id: String,
    pub title: String,
    pub subtitle: String,
    /// Labels followed by a blank to fill in (name, date).
    pub fields: Vec<String>,
    pub instructions: String,
    pub items: Vec<Item>,
    /// Large centred line at the bottom of the last page. Empty = none.
    pub closing: String,
    pub options: Options,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Item {
    Chapter {
        uid: u64,
        text: String,
    },
    Question {
        uid: u64,
        question_id: String,
        /// Printed number. Free: the user may skip one.
        number: u32,
        /// Text after the number: `שאלה {number}: {title}`. Empty = `שאלה {number}`.
        title: String,
    },
    /// Small questions, each from any exam, that make one question. They are lettered א, ב, ג... in their order.
    Small {
        uid: u64,
        number: u32,
        title: String,
        /// How many of them the pupil answers. `None` = all.
        #[serde(default)]
        choose: Option<u32>,
        /// The line under the title. `None` = [`auto_note`], which follows the number of small questions.
        #[serde(default)]
        note: Option<String>,
        parts: Vec<SmallPart>,
    },
    PageBreak {
        uid: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SmallPart {
    pub uid: u64,
    pub question_id: String,
}

impl Item {
    /// The printed number of a question.
    pub fn number(&self) -> Option<u32> {
        match self {
            Item::Question { number, .. } | Item::Small { number, .. } => Some(*number),
            Item::Chapter { .. } | Item::PageBreak { .. } => None,
        }
    }
    /// The questions of the archive in it, with the `uid` of each.
    pub fn questions(&self) -> Vec<(u64, &str)> {
        match self {
            Item::Question { uid, question_id, .. } => vec![(*uid, question_id)],
            Item::Small { parts, .. } => parts.iter().map(|p| (p.uid, p.question_id.as_str())).collect(),
            Item::Chapter { .. } | Item::PageBreak { .. } => Vec::new(),
        }
    }
}

/// What a question of `of` small ones says about them: `ענו על __שניים__ מארבעת הסעיפים א–ד.` Nothing for a single one.
pub fn auto_note(choose: Option<u32>, of: usize) -> String {
    const COUNTS: [&str; 10] =
        ["אחד", "שניים", "שלושה", "ארבעה", "חמישה", "שישה", "שבעה", "שמונה", "תשעה", "עשרה"];
    const FROM: [&str; 10] =
        ["", "משני", "משלושת", "מארבעת", "מחמשת", "מששת", "משבעת", "משמונת", "מתשעת", "מעשרת"];
    let last = crate::labels::letter(of as u32);
    let pick = |names: [&'static str; 10], n: usize| names.get(n.wrapping_sub(1)).copied();
    match choose.map(|n| n as usize).filter(|&n| n > 0 && n < of) {
        _ if of < 2 => String::new(),
        None => format!("ענו על כל הסעיפים א–{last}."),
        Some(n) => {
            let count = pick(COUNTS, n).map_or_else(|| n.to_string(), Into::into);
            let from = pick(FROM, of).map_or_else(|| format!("מ־{of}"), Into::into);
            format!("ענו על __{count}__ {from} הסעיפים א–{last}.")
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Options {
    /// Print a small source line (year, sitting, paper) under each question title. Off by default.
    pub show_source: bool,
    pub page_numbers: bool,
    /// Start every question on a new page.
    pub question_per_page: bool,
    pub margin_mm: f32,
    #[serde(default)]
    pub scaling: Scaling,
    /// Extra pages at the end with the official answer to every question.
    #[serde(default)]
    pub answers: bool,
}

/// Exams of different eras have text columns of 371 to 487 pt set in the same type size, so a sheet mixing them
/// cannot both fill the width and keep one type size.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scaling {
    /// Every question fills the text width.
    #[default]
    FillWidth,
    /// One scale for the whole sheet, chosen so that its widest column fills the text width.
    SameType,
}
