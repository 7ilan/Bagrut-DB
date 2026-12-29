//! The list beside the page: how high its rows are, and where a dragged one would land.

use bagr_core::editor::item_uid;
use bagr_core::sheet::Item;

/// `scale` is the text size of the interface. In whole pixels, as `Theme.u` does it. With its small questions.
pub fn height(item: &Item, scale: f32) -> f32 {
    let height: f32 = match item {
        Item::Question { .. } => 52.0,
        Item::Small { parts, .. } => return head_height(item, scale) + parts.len() as f32 * small_height(scale),
        Item::Chapter { .. } => 36.0,
        Item::PageBreak { .. } => 32.0,
    };
    (height * scale).round()
}

/// Of the row above the small questions. It asks how many to answer when there is a choice.
pub fn head_height(item: &Item, scale: f32) -> f32 {
    (if item.questions().len() > 1 { 84.0 * scale } else { 52.0 * scale }).round()
}

pub fn small_height(scale: f32) -> f32 {
    (46.0 * scale).round()
}

/// The rows from the top.
pub fn uids(items: &[Item]) -> Vec<u64> {
    let mut out = Vec::new();
    for item in items {
        out.push(item_uid(item));
        if let Item::Small { parts, .. } = item {
            out.extend(parts.iter().map(|p| p.uid));
        }
    }
    out
}

/// The items, or what they become if `dragged` is dropped now at an index. A small question moves among the others of
/// its question.
pub fn order(items: &[Item], dragged: Option<(u64, usize)>) -> Vec<Item> {
    fn moved<T>(all: &mut Vec<T>, from: usize, to: usize) {
        let one = all.remove(from);
        all.insert(to.min(all.len()), one);
    }
    let mut out = items.to_vec();
    let Some((uid, to)) = dragged else { return out };
    if let Some(from) = items.iter().position(|i| item_uid(i) == uid) {
        moved(&mut out, from, to);
    }
    for item in &mut out {
        if let Item::Small { parts, .. } = item
            && let Some(from) = parts.iter().position(|p| p.uid == uid)
        {
            moved(parts, from, to);
        }
    }
    out
}

/// Where a row dragged so that its top is at `y` belongs: the place whose top is nearest.
pub fn target(items: &[Item], uid: u64, y: f32, scale: f32) -> usize {
    let mut start = 0.0;
    for item in items {
        if let Item::Small { parts, .. } = item
            && parts.iter().any(|p| p.uid == uid)
        {
            let place = (y - start - head_height(item, scale)) / small_height(scale);
            return (place.round().max(0.0) as usize).min(parts.len() - 1);
        }
        start += height(item, scale);
    }
    let mut top = 0.0;
    let mut best = (y.abs(), 0);
    for (i, item) in items.iter().filter(|i| item_uid(i) != uid).enumerate() {
        top += height(item, scale);
        if (y - top).abs() < best.0 {
            best = ((y - top).abs(), i + 1);
        }
    }
    best.1
}

#[cfg(test)]
mod tests {
    use bagr_core::sheet::SmallPart;

    use super::*;

    #[test]
    fn a_dragged_row_lands_at_the_nearest_place() {
        let q = |uid| Item::Question { uid, question_id: String::new(), number: 1, title: String::new() };
        let items = [Item::Chapter { uid: 1, text: String::new() }, q(2), q(3), q(4)];
        let at = |uid, y| target(&items, uid, y, 1.0);
        assert_eq!((at(2, 36.0), at(2, 60.0), at(2, 64.0), at(2, 900.0)), (1, 1, 2, 3));
        assert_eq!((at(4, 36.0), at(4, 10.0), at(4, -50.0)), (1, 0, 0));
        assert_eq!(uids(&order(&items, Some((2, 3)))), [1, 3, 4, 2]);
        assert_eq!(uids(&order(&items, None)), [1, 2, 3, 4]);
    }

    #[test]
    fn small_questions_move_inside_their_question() {
        let part = |uid| SmallPart { uid, question_id: String::new() };
        let parts = vec![part(3), part(4), part(5)];
        let small = Item::Small { uid: 2, number: 1, title: String::new(), choose: None, note: None, parts };
        let items = [Item::Chapter { uid: 1, text: String::new() }, small, Item::PageBreak { uid: 6 }];
        assert_eq!(uids(&items), [1, 2, 3, 4, 5, 6]);
        let first = 36.0 + 84.0;
        let at = |uid, y| target(&items, uid, y, 1.0);
        assert_eq!((at(3, first + 50.0), at(5, 0.0), at(3, 900.0)), (1, 0, 2));
        // The question itself goes past other items as a whole.
        assert_eq!((at(2, 0.0), at(6, 36.0), at(6, 300.0)), (0, 1, 2));
        assert_eq!(uids(&order(&items, Some((5, 0)))), [1, 2, 5, 3, 4, 6]);
        assert_eq!(uids(&order(&items, Some((2, 0)))), [2, 3, 4, 5, 1, 6]);
    }
}
