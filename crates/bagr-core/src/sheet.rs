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
    PageBreak {
        uid: u64,
    },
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
