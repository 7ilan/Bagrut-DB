//! The test sheet a user assembles. Everything printed on it is editable.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::instructions::{self, Found, Rule};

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
    /// What the instructions say. `None` only in a file from before there were rules, see [`Sheet::settle`].
    #[serde(default)]
    pub rule: Option<Rule>,
    /// The user wrote the instructions, so that they no longer follow the questions.
    #[serde(default)]
    pub by_hand: bool,
    /// Points that the user gave to a question, by its `uid`. The other questions share the rest.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub points: BTreeMap<u64, u32>,
    pub items: Vec<Item>,
    /// Large centred line at the bottom of the last page. Empty = none.
    pub closing: String,
    pub options: Options,
}

impl Sheet {
    /// Questions with their number.
    fn numbered(&self) -> impl Iterator<Item = (u64, u32)> {
        self.items.iter().filter_map(|i| match i {
            Item::Question { uid, number, .. } | Item::Small { uid, number, .. } => Some((*uid, *number)),
            _ => None,
        })
    }

    /// Ids of all questions in it, small ones too.
    pub fn question_ids(&self) -> impl Iterator<Item = String> {
        self.items.iter().flat_map(|i| i.questions()).map(|q| q.1.to_owned())
    }

    pub fn question_count(&self) -> usize {
        self.numbered().count()
    }

    /// Whether a heading is printed: a chapter without questions is not, unless there are no questions at all.
    pub fn is_printed(&self, chapter: usize) -> bool {
        let next = self.items[chapter + 1..].iter().find(|i| !matches!(i, Item::PageBreak { .. }));
        next.is_some_and(|i| i.number().is_some()) || self.question_count() == 0
    }

    /// Finds the rule of a test from before there were rules.
    pub fn settle(&mut self) {
        if self.rule.is_none() {
            self.rule = Rule::read(&self.instructions);
            self.by_hand = self.rule.is_none();
        }
    }

    pub fn write_instructions(&mut self) {
        if self.by_hand {
            return;
        }
        let Some(rule) = &self.rule else { return };
        let numbers = || self.numbered().map(|q| q.1);
        let printed = |(i, item): (usize, &Item)| matches!(item, Item::Chapter { .. }) && self.is_printed(i);
        self.instructions = rule.text(Found {
            questions: self.question_count() as u32,
            low: numbers().min().unwrap_or(1),
            high: numbers().max().unwrap_or(1),
            chapters: self.items.iter().enumerate().filter(|&i| printed(i)).count() as u32,
            own_points: self.options.points,
        });
    }

    /// How many of the questions are answered: all of them, if the instructions do not say it in the usual words.
    pub fn answered(&self) -> usize {
        let all = self.question_count();
        let n = match (&self.rule, self.by_hand) {
            (Some(rule), false) if rule.answers == 0 => all,
            (Some(rule), false) => rule.answered(all as u32) as usize,
            _ => instructions::answers(&self.instructions).unwrap_or(all),
        };
        n.min(all)
    }

    /// The points of every question by its `uid`, as text. When all are answered they make 100 together.
    pub fn points_of(&self) -> Vec<(u64, String)> {
        let all: Vec<u64> = self.numbered().map(|q| q.0).collect();
        let given = |uid: &u64| self.points.get(uid).copied();
        let open = all.iter().filter(|u| given(u).is_none()).count() as u32;
        if self.answered() < all.len() || self.rule.as_ref().is_some_and(|r| !self.by_hand && r.answers == 0) {
            let each = match &self.rule {
                Some(rule) if !self.by_hand => rule.points_each(all.len() as u32),
                _ => instructions::points(self.answered()),
            };
            return all.iter().map(|u| (*u, given(u).map_or_else(|| each.clone(), |p| p.to_string()))).collect();
        }
        let left = 100u32.saturating_sub(all.iter().filter_map(given).sum());
        let mut extra = if open == 0 { 0 } else { left % open };
        let share = |uid: &u64| {
            let points = given(uid).unwrap_or_else(|| {
                let one = u32::from(extra > 0);
                extra -= one;
                left / open + one
            });
            (*uid, points.to_string())
        };
        all.iter().map(share).collect()
    }

    /// What the points add up to, if every question is answered.
    pub fn points_total(&self) -> Option<u32> {
        (self.answered() == self.question_count() && self.rule.as_ref().is_none_or(|r| self.by_hand || r.answers > 0))
            .then(|| self.points_of().iter().filter_map(|p| p.1.parse::<u32>().ok()).sum())
    }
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
    const COUNTS: [&str; 10] = ["אחד", "שניים", "שלושה", "ארבעה", "חמישה", "שישה", "שבעה", "שמונה", "תשעה", "עשרה"];
    const FROM: [&str; 10] = ["", "משני", "משלושת", "מארבעת", "מחמשת", "מששת", "משבעת", "משמונת", "מתשעת", "מעשרת"];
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
    /// Print the points of every question beside its title.
    #[serde(default)]
    pub points: bool,
    /// A small line at the foot of every page that names this program.
    #[serde(default)]
    pub made_with: bool,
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
