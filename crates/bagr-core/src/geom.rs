//! Page regions. Points, origin at the top left of the displayed page, y down.

use serde::{Deserialize, Serialize};

/// `[x0, y0, x1, y1]`
pub type Rect = [f32; 4];

/// One part of a question on one page. See `docs/PLAN.md` for the exact meaning.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub page: u32,
    /// Left and right edge of the exam's text column; the only basis for scaling.
    pub column: [f32; 2],
    pub rect: Rect,
    #[serde(default)]
    pub masks: Vec<Rect>,
    /// The letter that a small question has here, tightly around its ink with the full stop. It stands on the bottom of
    /// this box. A test covers it and prints its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letter: Option<Rect>,
}
