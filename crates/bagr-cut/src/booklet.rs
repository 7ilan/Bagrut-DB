//! The 3-unit exams are answer booklets: patterned strips at the edge and squared paper to write on.

use std::collections::BTreeMap;

use crate::ink::{Box4, Ink, SCALE, px};
use crate::page::Char;
use crate::text::{has, is_heb};

struct Rule {
    y0: usize,
    y1: usize,
    x0: usize,
    x1: usize,
}

/// Takes strips and squared paper out of the ink and returns their boxes.
pub fn take_out(ink: &mut Ink, chars: &[Char], w: f64, h: f64) -> Vec<Box4> {
    let k = SCALE;
    let mut boxes: Vec<Box4> = Vec::new();
    let share = ink.column_share(0, ink.h);
    let n = share.len();
    for left in [true, false] {
        let at = |i: usize| if left { share[i] } else { share[n - 1 - i] };
        let on: Vec<usize> = (0..n.min(px(90.0))).filter(|&i| at(i) > 0.22).collect();
        if (on.len() as f64) < 0.3 * 90.0 * k {
            continue;
        }
        // The pattern, then two long lines beside it.
        let mut end = on.windows(2).find(|p| p[1] - p[0] > px(4.0)).map_or(on[on.len() - 1], |p| p[0]);
        end = (end..n.min(end + px(14.0))).rfind(|&i| at(i) > 0.9).unwrap_or(end) + px(1.5);
        boxes.push(if left { [0.0, 0.0, end as f64 / k, h] } else { [n.saturating_sub(end) as f64 / k, 0.0, w, h] });
    }
    for b in &boxes {
        ink.erase([b[0], 0.0, b[2], h + 1.0]);
    }
    let chars: Vec<&Char> =
        chars.iter().filter(|c| !boxes.iter().any(|b| b[0] <= c.mid().0 && c.mid().0 <= b[2])).collect();

    // Squared paper: long horizontal lines at an even distance, crossed by many upright ones.
    let mut rules: Vec<Rule> = Vec::new();
    for y in 0..ink.h {
        if ink.row_count(y) <= px(150.0) {
            continue;
        }
        let mut best = (0, 0);
        let mut now: Option<(usize, usize)> = None;
        for (a, b) in ink.runs(y) {
            now = match now {
                Some((s, e)) if a + 1 - e <= px(18.0) => Some((s, b)),
                _ => Some((a, b)),
            };
            if let Some((s, e)) = now.filter(|(s, e)| e - s > best.1 - best.0) {
                best = (s, e);
            }
        }
        let (x0, x1) = (best.0, best.1.saturating_sub(1));
        if x1.saturating_sub(x0) < px(330.0) {
            continue;
        }
        match rules.last_mut() {
            Some(r) if y - r.y1 <= 3 => (r.y1, r.x0, r.x1) = (y, r.x0.min(x0), r.x1.max(x1)),
            _ => rules.push(Rule { y0: y, y1: y, x0, x1 }),
        }
    }
    let mut run: Vec<usize> = Vec::new();
    for i in 0..rules.len() {
        if let Some(&last) = run.last() {
            let step = (rules[i].y0 - rules[last].y0) as f64;
            let near = 7.0 * k < step && step < 22.0 * k;
            let uneven = run.len() > 1 && {
                let before = (rules[last].y0 - rules[run[run.len() - 2]].y0) as f64;
                (step - before).abs() > 1.2 * k
            };
            if !near || uneven {
                boxes.extend(paper(ink, &rules, &run, &chars, h));
                run = if near { vec![last] } else { Vec::new() };
            }
        }
        run.push(i);
    }
    boxes.extend(paper(ink, &rules, &run, &chars, h));
    for b in &boxes {
        ink.erase([b[0] - 3.0, b[1], b[2] + 3.0, b[3] + 2.0]);
    }
    boxes
}

fn paper(ink: &Ink, rules: &[Rule], run: &[usize], chars: &[&Char], h: f64) -> Option<Box4> {
    if run.len() < 3 {
        return None;
    }
    let k = SCALE;
    let mine = || run.iter().map(|&i| &rules[i]);
    let (first, last) = (&rules[run[0]], &rules[run[run.len() - 1]]);
    let (mut y0, y1) = (first.y0, last.y1);
    let (x0, x1) = (mine().map(|r| r.x0).min()?, mine().map(|r| r.x1).max()?);
    let share = ink.column_share(y0, y1);
    let upright: Vec<bool> = share[x0..=x1.min(share.len() - 1)].iter().map(|&s| s > 0.3).collect();
    if upright.windows(2).filter(|p| !p[0] && p[1]).count() < 18 {
        return None;
    }
    // Words below it other than the foot of the page: it is the graph of a question, not paper to write on.
    let bottom = y1 as f64 / k;
    let mut low: BTreeMap<i64, Vec<&Char>> = BTreeMap::new();
    for c in chars.iter().filter(|c| c.y0 > bottom + 2.0 && c.y1 < 0.9 * h && is_heb(c.c)) {
        low.entry(c.base.round() as i64).or_default().push(c);
    }
    for mut l in low.into_values().filter(|l| l.len() > 12) {
        l.sort_by(|a, b| b.x0.total_cmp(&a.x0));
        let t: String = l.iter().map(|c| c.c).collect();
        if !has(&t, &["המשך", "יוצרים", "להעתיק", "מחברת", "טיוטה", "הצלחה"]) {
            return None;
        }
    }
    // The rows at its ends may be of another height; and nothing below it belongs to a question.
    let near = |a: usize, b: usize, d: f64| (a.abs_diff(b) as f64) < d * k;
    for r in rules.iter().rev() {
        if r.y0 < y0 && near(r.y0, y0, 24.0) && near(r.x0, x0, 4.0) && near(r.x1, x1, 4.0) {
            y0 = r.y0;
        }
    }
    let mut steps: Vec<usize> = run.windows(2).map(|p| rules[p[1]].y0 - rules[p[0]].y0).collect();
    steps.sort_unstable();
    let step = steps[steps.len() / 2];
    if y0 > step {
        let above = ink.column_share(y0 - step, y0 - 3);
        let (mut sum, mut n) = (0.0, 0);
        for (i, _) in upright.iter().enumerate().filter(|(_, u)| **u) {
            sum += above[x0 + i];
            n += 1;
        }
        if sum > 0.4 * n as f64 {
            y0 -= (step + 3).min(y0);
        }
    }
    // A last line of words may stand right on the paper.
    let edge = y0 as f64 / k - 1.5;
    let mut start = edge;
    for c in chars.iter().filter(|c| is_heb(c.c) && c.y0 < edge && c.y1 > edge && c.y1 < edge + 8.0) {
        start = start.max(c.y1 + 0.3);
    }
    let end = chars
        .iter()
        .filter(|c| c.y0 > bottom)
        .map(|c| c.y0 - 12.0 / k)
        .fold((bottom + 40.0).min(0.95 * h), f64::min)
        .max(bottom);
    Some([x0 as f64 / k - 2.0, start, x1 as f64 / k + 2.0, end + 1.5])
}
