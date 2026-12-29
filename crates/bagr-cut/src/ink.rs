//! Which pixels of a page are dark. One bit per pixel; every measure here is in points.

/// Pixels per point.
pub const SCALE: f64 = 4.0;
/// Grey below this counts as ink.
const INK_LEVEL: u32 = 200;

/// `[x0, y0, x1, y1]`
pub type Box4 = [f64; 4];

#[derive(Clone)]
pub struct Ink {
    pub w: usize,
    pub h: usize,
    stride: usize,
    bits: Vec<u64>,
}

/// Rounds down, never below zero.
pub fn px(v: f64) -> usize {
    (v * SCALE).max(0.0) as usize
}

fn px_near(v: f64) -> usize {
    (v * SCALE).round().max(0.0) as usize
}

fn px_up(v: f64) -> usize {
    (v * SCALE).ceil().max(0.0) as usize
}

impl Ink {
    pub fn new(w: usize, h: usize) -> Self {
        let stride = w.div_ceil(64);
        Ink { w, h, stride, bits: vec![0; stride * h] }
    }

    pub fn from_rgba(w: usize, h: usize, rgba: &[u8]) -> Self {
        let mut ink = Ink::new(w, h);
        for (y, row) in rgba.chunks_exact(w * 4).take(h).enumerate() {
            for (x, p) in row.as_chunks::<4>().0.iter().enumerate() {
                if (p[0] as u32 * 77 + p[1] as u32 * 150 + p[2] as u32 * 29) >> 8 < INK_LEVEL {
                    ink.set(x, y);
                }
            }
        }
        ink
    }

    pub fn set(&mut self, x: usize, y: usize) {
        self.bits[y * self.stride + x / 64] |= 1 << (x % 64);
    }

    fn row(&self, y: usize) -> &[u64] {
        &self.bits[y * self.stride..(y + 1) * self.stride]
    }

    /// The bits of word `i` that lie in columns `l..r`.
    fn mask(i: usize, l: usize, r: usize) -> u64 {
        let (a, b) = (i * 64, i * 64 + 64);
        if r <= a || l >= b {
            return 0;
        }
        let low = if l > a { u64::MAX << (l - a) } else { u64::MAX };
        let high = if r < b { u64::MAX >> (b - r) } else { u64::MAX };
        low & high
    }

    fn row_words(&self, y: usize, l: usize, r: usize) -> impl Iterator<Item = (usize, u64)> {
        let r = r.min(self.w);
        let words = if l < r { l / 64..r.div_ceil(64) } else { 0..0 };
        words.map(move |i| (i, self.bits[y * self.stride + i] & Self::mask(i, l, r)))
    }

    fn row_any(&self, y: usize, l: usize, r: usize) -> bool {
        self.row_words(y, l, r).any(|(_, w)| w != 0)
    }

    /// Is there ink in these pixels?
    pub fn any_px(&self, l: usize, t: usize, r: usize, b: usize) -> bool {
        (t..b.min(self.h)).any(|y| self.row_any(y, l, r))
    }

    /// Is there ink in this box? Edges round down.
    pub fn any(&self, b: Box4) -> bool {
        self.any_px(px(b[0]), px(b[1]), px(b[2]), px(b[3]))
    }

    fn clear_px(&mut self, l: usize, t: usize, r: usize, b: usize) {
        let r = r.min(self.w);
        if l >= r {
            return;
        }
        for y in t..b.min(self.h) {
            for i in l / 64..r.div_ceil(64) {
                self.bits[y * self.stride + i] &= !Self::mask(i, l, r);
            }
        }
    }

    /// Takes everything in the box away, touched pixels included.
    pub fn erase(&mut self, b: Box4) {
        self.clear_px(px(b[0]), px(b[1]), px_up(b[2]), px_up(b[3]));
    }

    /// Takes the box away, edges rounded to the nearest pixel.
    pub fn erase_near(&mut self, b: Box4) {
        self.clear_px(px_near(b[0]), px_near(b[1]), px_near(b[2]), px_near(b[3]));
    }

    /// Runs of rows that hold ink, as (top, bottom).
    pub fn bands(&self, y0: f64, y1: f64, x0: f64, x1: f64) -> Vec<(f64, f64)> {
        let (a, b, l, r) = (px(y0), px(y1).min(self.h), px(x0), px(x1));
        let (mut out, mut start) = (Vec::new(), None);
        for y in a..=b.max(a) {
            let dark = y < b && self.row_any(y, l, r);
            match (dark, start) {
                (true, None) => start = Some(y),
                (false, Some(s)) => {
                    out.push((s as f64 / SCALE, y as f64 / SCALE));
                    start = None;
                }
                _ => {}
            }
        }
        out
    }

    /// Tight box of the ink inside a rectangle.
    pub fn ink_box(&self, x0: f64, y0: f64, x1: f64, y1: f64) -> Option<Box4> {
        let (a, b, l, r) = (px_near(y0), px_near(y1).min(self.h), px_near(x0), px_near(x1).min(self.w));
        let (mut top, mut bottom, mut left, mut right) = (usize::MAX, 0, usize::MAX, 0);
        for y in a..b {
            for (i, w) in self.row_words(y, l, r).filter(|(_, w)| *w != 0) {
                top = top.min(y);
                bottom = y;
                left = left.min(i * 64 + w.trailing_zeros() as usize);
                right = right.max(i * 64 + 63 - w.leading_zeros() as usize);
            }
        }
        (top != usize::MAX)
            .then(|| [left as f64 / SCALE, top as f64 / SCALE, (right + 1) as f64 / SCALE, (bottom + 1) as f64 / SCALE])
    }

    /// Dark pixels of one row.
    pub fn row_count(&self, y: usize) -> usize {
        self.row(y).iter().map(|w| w.count_ones() as usize).sum()
    }

    /// Dark stretches of one row, end not included.
    pub fn runs(&self, y: usize) -> Vec<(usize, usize)> {
        let mut out: Vec<(usize, usize)> = Vec::new();
        for (i, &word) in self.row(y).iter().enumerate() {
            let mut w = word;
            while w != 0 {
                let a = w.trailing_zeros() as usize;
                let n = (!(w >> a)).trailing_zeros().min(64 - a as u32) as usize;
                let (s, e) = (i * 64 + a, i * 64 + a + n);
                match out.last_mut() {
                    Some(last) if last.1 == s => last.1 = e,
                    _ => out.push((s, e)),
                }
                if a + n >= 64 {
                    break;
                }
                w &= u64::MAX << (a + n);
            }
        }
        out
    }

    /// Dark share of every pixel column between two rows.
    pub fn column_share(&self, t: usize, b: usize) -> Vec<f64> {
        let mut n = vec![0u32; self.stride * 64];
        let b = b.min(self.h);
        for y in t..b {
            for (i, &word) in self.row(y).iter().enumerate() {
                let mut w = word;
                while w != 0 {
                    n[i * 64 + w.trailing_zeros() as usize] += 1;
                    w &= w - 1;
                }
            }
        }
        n.truncate(self.w);
        let rows = b.saturating_sub(t).max(1) as f64;
        n.into_iter().map(|c| c as f64 / rows).collect()
    }

    /// Boxes of the connected shapes (diagonal neighbours touch), as x, y, width, height.
    pub fn shapes(&self) -> Vec<[f64; 4]> {
        fn root(up: &mut [u32], mut i: u32) -> u32 {
            while up[i as usize] != i {
                up[i as usize] = up[up[i as usize] as usize];
                i = up[i as usize];
            }
            i
        }
        let mut up: Vec<u32> = Vec::new();
        let mut boxes: Vec<[usize; 4]> = Vec::new();
        let mut above: Vec<(usize, usize, u32)> = Vec::new();
        for y in 0..self.h {
            let mut now = Vec::with_capacity(above.len());
            let mut from = 0;
            for (s, e) in self.runs(y) {
                let id = up.len() as u32;
                up.push(id);
                boxes.push([s, y, e, y + 1]);
                while from < above.len() && above[from].1 < s {
                    from += 1;
                }
                let mut k = from;
                while k < above.len() && above[k].0 <= e {
                    let (a, b) = (root(&mut up, id), root(&mut up, above[k].2));
                    if a != b {
                        let (old, new) = (a.min(b) as usize, a.max(b) as usize);
                        up[new] = old as u32;
                        let n = boxes[new];
                        let o = &mut boxes[old];
                        *o = [o[0].min(n[0]), o[1].min(n[1]), o[2].max(n[2]), o[3].max(n[3])];
                    }
                    k += 1;
                }
                now.push((s, e, id));
            }
            above = now;
        }
        (0..up.len())
            .filter(|&i| up[i] == i as u32)
            .map(|i| {
                let b = boxes[i].map(|v| v as f64 / SCALE);
                [b[0], b[1], b[2] - b[0], b[3] - b[1]]
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dots(points: &[(usize, usize)]) -> Ink {
        let mut i = Ink::new(200, 40);
        points.iter().for_each(|&(x, y)| i.set(x, y));
        i
    }

    #[test]
    fn boxes_bands_and_erasing() {
        let mut i = dots(&[(4, 8), (130, 9), (199, 20)]);
        assert_eq!(i.ink_box(0.0, 0.0, 50.0, 10.0), Some([1.0, 2.0, 50.0, 5.25]));
        assert_eq!(i.bands(0.0, 10.0, 0.0, 50.0), [(2.0, 2.5), (5.0, 5.25)]);
        assert_eq!(i.bands(0.0, 10.0, 0.0, 10.0), [(2.0, 2.25)]);
        i.erase([30.0, 0.0, 34.0, 5.0]);
        assert_eq!(i.ink_box(0.0, 0.0, 50.0, 4.0), Some([1.0, 2.0, 1.25, 2.25]));
        assert!(i.any([49.0, 5.0, 90.0, 90.0]) && !i.any([30.0, 0.0, 34.0, 90.0]));
        assert_eq!(i.ink_box(20.0, 0.0, 30.0, 4.0), None);
    }

    #[test]
    fn runs_cross_word_borders() {
        let mut i = Ink::new(200, 2);
        (60..130).for_each(|x| i.set(x, 0));
        i.set(199, 0);
        assert_eq!(i.runs(0), [(60, 130), (199, 200)]);
        assert_eq!(i.row_count(0), 71);
    }

    #[test]
    fn shapes_join_diagonally() {
        // A V, whose arms meet only at the bottom, and a dot.
        let i = dots(&[(0, 0), (1, 1), (2, 2), (3, 1), (4, 0), (100, 0)]);
        let mut s = i.shapes();
        s.sort_by(|a, b| a[0].total_cmp(&b[0]));
        assert_eq!(s, [[0.0, 0.0, 1.25, 0.75], [25.0, 0.0, 0.25, 0.25]]);
    }
}
