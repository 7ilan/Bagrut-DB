//! The list beside the page: how high its rows are, and where a dragged one would land.

use bagr_core::editor::item_uid;
use bagr_core::sheet::Item;

/// `scale` is the text size of the interface. In whole pixels, as `Theme.u` does it.
pub fn height(item: &Item, scale: f32) -> f32 {
    let height: f32 = match item {
        Item::Question { .. } => 52.0,
        Item::Chapter { .. } => 36.0,
        Item::PageBreak { .. } => 32.0,
    };
    (height * scale).round()
}

/// The order to show, from the top: the items, or what they become if `dragged` is dropped now at an index.
pub fn order(items: &[Item], dragged: Option<(u64, usize)>) -> Vec<&Item> {
    let mut out: Vec<&Item> = items.iter().collect();
    if let Some((uid, to)) = dragged
        && let Some(from) = items.iter().position(|i| item_uid(i) == uid)
    {
        let item = out.remove(from);
        out.insert(to.min(out.len()), item);
    }
    out
}

/// Where a row dragged so that its top is at `y` belongs: the place whose top is nearest.
pub fn target(items: &[Item], uid: u64, y: f32, scale: f32) -> usize {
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
    use super::*;

    #[test]
    fn a_dragged_row_lands_at_the_nearest_place() {
        let q = |uid| Item::Question { uid, question_id: String::new(), number: 1, title: String::new() };
        let items = [Item::Chapter { uid: 1, text: String::new() }, q(2), q(3), q(4)];
        let at = |uid, y| target(&items, uid, y, 1.0);
        assert_eq!((at(2, 36.0), at(2, 60.0), at(2, 64.0), at(2, 900.0)), (1, 1, 2, 3));
        assert_eq!((at(4, 36.0), at(4, 10.0), at(4, -50.0)), (1, 0, 0));
        let uids = |o: Vec<&Item>| o.into_iter().map(item_uid).collect::<Vec<_>>();
        assert_eq!(uids(order(&items, Some((2, 3)))), [1, 3, 4, 2]);
        assert_eq!(uids(order(&items, None)), [1, 2, 3, 4]);
    }
}
