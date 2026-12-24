//! Moving between the cells of a table with holes in it.

/// From `(row, column)` in `grid[row][column]` (true = there is an exam). Columns count from the right. Rows are never
/// empty. `None` for `from` begins at the top.
pub fn step(grid: &[Vec<bool>], from: Option<(usize, usize)>, what: &str, page: usize) -> Option<(usize, usize)> {
    let first = |r: usize| Some((r, grid.get(r)?.iter().position(|&x| x)?));
    let last = |r: usize| Some((r, grid.get(r)?.iter().rposition(|&x| x)?));
    let Some((r, c)) = from else { return first(0) };
    let has = |r: usize| grid[r].get(c) == Some(&true);
    let nearest = |r: usize| {
        let there = (0..grid[r].len()).filter(|&x| grid[r][x]);
        there.min_by_key(|&x| x.abs_diff(c)).map(|x| (r, x))
    };
    let end = grid.len().checked_sub(1)?;
    let to = match what {
        "left" => (c + 1..grid[r].len()).find(|&x| grid[r][x]).map(|x| (r, x)),
        "right" => (0..c).rev().find(|&x| grid[r][x]).map(|x| (r, x)),
        // The next one in this column, over a gap if need be. Below the last one, a neighbour.
        "down" => {
            (r + 1..=end).find(|&x| has(x)).map(|x| (x, c)).or_else(|| nearest(Some(r + 1).filter(|&x| x <= end)?))
        }
        "up" => (0..r).rev().find(|&x| has(x)).map(|x| (x, c)).or_else(|| nearest(r.checked_sub(1)?)),
        "page-down" => nearest((r + page).min(end)),
        "page-up" => nearest(r.saturating_sub(page)),
        "home" => first(r),
        "end" => last(r),
        "first" => first(0),
        "last" => last(end),
        _ => None,
    };
    to.or(from)
}

#[cfg(test)]
mod tests {
    use super::step;

    #[test]
    fn over_holes() {
        let g: Vec<Vec<bool>> =
            ["xx..", "xx..", ".x..", "..x.", ".xx.", "..xx"].map(|r| r.chars().map(|c| c == 'x').collect()).into();
        let go = |from, what| step(&g, Some(from), what, 3).unwrap();
        assert_eq!(step(&g, None, "down", 3), Some((0, 0)));
        assert_eq!((go((0, 0), "left"), go((0, 1), "left"), go((0, 1), "right")), ((0, 1), (0, 1), (0, 0)));
        assert_eq!(go((1, 0), "down"), (2, 1), "the column ended");
        assert_eq!(go((2, 1), "down"), (4, 1), "a gap in the column");
        assert_eq!((go((5, 3), "up"), go((3, 2), "up")), ((4, 2), (2, 1)));
        assert_eq!((go((5, 2), "down"), go((0, 0), "up")), ((5, 2), (0, 0)));
        assert_eq!((go((1, 0), "page-down"), go((5, 3), "page-up")), ((4, 1), (2, 1)));
        assert_eq!((go((4, 2), "home"), go((4, 1), "end"), go((4, 1), "last")), ((4, 1), (4, 2), (5, 3)));
        assert_eq!(step(&[], Some((0, 0)), "down", 3), None);
    }
}
