//! The boxes around questions: taking hold of them, drawing, joining, undoing. Everything in points of the page.

use bagr_core::geom::Segment;
use bagr_core::own::trim;

type Rect = [f32; 4];
/// Nothing smaller is a question.
const LEAST: f32 = 12.0;
/// Steps that can be undone.
const STEPS: usize = 100;

/// Where a page is not white.
pub struct Ink {
    dark: Vec<bool>,
    width: u32,
    /// Dots in a point.
    scale: f32,
}

impl Ink {
    pub fn of(rgba: &[u8], width: u32, scale: f32) -> Ink {
        let dark = |p: &[u8; 4]| p[..3].iter().map(|&v| u32::from(v)).sum::<u32>() < 600;
        Ink { dark: rgba.as_chunks::<4>().0.iter().map(dark).collect(), width, scale }
    }
    fn trim(&self, r: Rect) -> Option<Rect> {
        let at = |x: u32, y: u32| x < self.width && *self.dark.get((y * self.width + x) as usize).unwrap_or(&false);
        trim(r, self.scale, at)
    }
}

/// One box.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub page: u32,
    pub rect: Rect,
    /// What must not be seen in it, such as the number printed beside the question.
    masks: Vec<Rect>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    /// Of a question that was saved before.
    pub id: Option<String>,
    pub pieces: Vec<Piece>,
}

impl Question {
    pub fn segments(&self) -> Vec<Segment> {
        let one = |p: &Piece| Segment {
            page: p.page,
            column: [p.rect[0], p.rect[2]],
            rect: p.rect,
            masks: p.masks.clone(),
            ..Default::default()
        };
        self.pieces.iter().map(one).collect()
    }
    fn place(&self) -> (u32, f32) {
        (self.pieces[0].page, self.pieces[0].rect[1])
    }
}

/// What the mouse would take hold of.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reach {
    Nothing,
    /// Left, top, right and bottom edge of the selected box.
    Edges([bool; 4]),
    Inside(usize, usize),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hold {
    /// A new box from here. True once the mouse went far enough to mean it.
    New {
        page: u32,
        from: [f32; 2],
        to: [f32; 2],
        real: bool,
    },
    Edges([bool; 4]),
    /// Where in the box it was taken, and whether it has moved.
    Whole {
        at: [f32; 2],
        from: [f32; 2],
        real: bool,
    },
}

#[derive(Default)]
pub struct Boxes {
    questions: Vec<Question>,
    /// Question and piece.
    selected: Option<(usize, usize)>,
    hold: Option<Hold>,
    /// Which of the files that the pages were made into, see `own.rs`. Undoing goes back to the one before.
    pages: usize,
    before: Vec<(Vec<Question>, usize)>,
    /// As it was when the mouse went down.
    start: Vec<Question>,
}

impl Boxes {
    pub fn new(questions: Vec<(Option<String>, Vec<Segment>)>) -> Boxes {
        let piece = |s: Segment| Piece { page: s.page, rect: s.rect, masks: s.masks };
        let question = |(id, s): (_, Vec<Segment>)| Question { id, pieces: s.into_iter().map(piece).collect() };
        let questions = questions.into_iter().map(question).filter(|q| !q.pieces.is_empty()).collect();
        Boxes { questions, ..Default::default() }
    }

    pub fn pages(&self) -> usize {
        self.pages
    }

    /// The pages became another file, in which every box on `page` stands elsewhere, or nowhere.
    pub fn move_all(&mut self, page: u32, pages: usize, to: impl Fn(Rect) -> Option<Rect>) {
        self.remember(self.questions.clone());
        self.pages = pages;
        (self.selected, self.hold) = (None, None);
        for q in &mut self.questions {
            q.pieces.retain_mut(|p| {
                if p.page != page {
                    return true;
                }
                p.masks = p.masks.iter().filter_map(|&m| to(m)).collect();
                let rect = to(p.rect).filter(|r| r[2] - r[0] >= LEAST && r[3] - r[1] >= LEAST);
                p.rect = rect.unwrap_or(p.rect);
                rect.is_some()
            });
        }
        self.questions.retain(|q| !q.pieces.is_empty());
    }

    /// A box that is a whole page of its own, `size` large, cut out of `from`: it takes the place of the selected box if
    /// that is there, else it is a new question.
    pub fn cut_out(&mut self, from: u32, area: Rect, page: u32, size: (f32, f32), pages: usize) {
        self.remember(self.questions.clone());
        self.pages = pages;
        self.hold = None;
        let piece = Piece { page, rect: [0.0, 0.0, size.0, size.1], masks: Vec::new() };
        let over = |r: Rect| r[0] < area[2] && r[2] > area[0] && r[1] < area[3] && r[3] > area[1];
        match self.selected.filter(|_| self.selected_place().is_some_and(|(p, r)| p == from && over(r))) {
            Some((q, k)) => self.questions[q].pieces[k] = piece,
            None => {
                let after = |q: &Question| q.place() > (from, area[1]) && q.place().0 < page;
                let at = self.questions.iter().position(after).unwrap_or(self.questions.len());
                self.questions.insert(at, Question { id: None, pieces: vec![piece] });
                self.selected = Some((at, 0));
            }
        }
    }

    /// What was found on pages that are there now, when there was nothing yet.
    pub fn fill(&mut self, found: Vec<Vec<Segment>>) {
        if self.questions.is_empty() {
            self.questions = Boxes::new(found.into_iter().map(|s| (None, s)).collect()).questions;
        }
    }

    pub fn questions(&self) -> &[Question] {
        &self.questions
    }
    pub fn selected(&self) -> Option<(usize, usize)> {
        self.selected
    }
    pub fn selected_place(&self) -> Option<(u32, Rect)> {
        let (q, k) = self.selected?;
        let p = &self.questions[q].pieces[k];
        Some((p.page, p.rect))
    }
    pub fn being_drawn(&self) -> Option<(u32, Rect)> {
        match self.hold? {
            Hold::New { page, from, to, real: true } => Some((page, between(from, to))),
            _ => None,
        }
    }
    pub fn select(&mut self, question: usize) {
        self.selected = (question < self.questions.len()).then_some((question, 0));
    }
    /// False if nothing was selected.
    pub fn unselect(&mut self) -> bool {
        self.hold = None;
        self.selected.take().is_some()
    }

    pub fn reach(&self, page: u32, [x, y]: [f32; 2], reach: f32) -> Reach {
        if let Some((p, [x0, y0, x1, y1])) = self.selected_place()
            && p == page
            && x > x0 - reach
            && x < x1 + reach
            && y > y0 - reach
            && y < y1 + reach
        {
            // In a small box the middle must stay free for moving it.
            let (in_x, in_y) = (reach.min((x1 - x0) / 4.0), reach.min((y1 - y0) / 4.0));
            let (right, bottom) = (x > x1 - in_x, y > y1 - in_y);
            let edges = [x < x0 + in_x && !right, y < y0 + in_y && !bottom, right, bottom];
            if edges.contains(&true) {
                return Reach::Edges(edges);
            }
        }
        let inside = |p: &Piece| {
            let [x0, y0, x1, y1] = p.rect;
            p.page == page && x0 <= x && x <= x1 && y0 <= y && y <= y1
        };
        let all = self.questions.iter().enumerate();
        let all = all.flat_map(|(i, q)| q.pieces.iter().enumerate().map(move |(k, p)| (i, k, p)));
        // The smallest, or one box in another could not be reached.
        let area = |p: &Piece| (p.rect[2] - p.rect[0]) * (p.rect[3] - p.rect[1]);
        all.filter(|(_, _, p)| inside(p))
            .min_by(|a, b| area(a.2).total_cmp(&area(b.2)))
            .map_or(Reach::Nothing, |(i, k, _)| Reach::Inside(i, k))
    }

    pub fn press(&mut self, page: u32, at: [f32; 2], reach: f32) {
        self.start = self.questions.clone();
        self.hold = Some(match self.reach(page, at, reach) {
            Reach::Edges(edges) => Hold::Edges(edges),
            Reach::Inside(q, k) => {
                self.selected = Some((q, k));
                let r = self.questions[q].pieces[k].rect;
                Hold::Whole { at: [at[0] - r[0], at[1] - r[1]], from: at, real: false }
            }
            Reach::Nothing => {
                self.selected = None;
                Hold::New { page, from: at, to: at, real: false }
            }
        });
    }

    /// `size` of the page. True if something changed.
    pub fn drag(&mut self, page: u32, at: [f32; 2], reach: f32, (w, h): (f32, f32)) -> bool {
        let far = |a: [f32; 2]| (a[0] - at[0]).abs().max((a[1] - at[1]).abs()) > reach * 0.6;
        match &mut self.hold {
            Some(Hold::New { page: p, from, to, real }) if *p == page => {
                *to = at;
                *real |= far(*from);
                *real
            }
            Some(Hold::Edges([l, t, r, b])) => {
                let (l, t, r, b) = (*l, *t, *r, *b);
                let Some((q, k)) = self.selected else { return false };
                let rect = &mut self.questions[q].pieces[k].rect;
                if l {
                    rect[0] = at[0].min(rect[2] - LEAST).max(0.0);
                }
                if r {
                    rect[2] = at[0].max(rect[0] + LEAST).min(w);
                }
                if t {
                    rect[1] = at[1].min(rect[3] - LEAST).max(0.0);
                }
                if b {
                    rect[3] = at[1].max(rect[1] + LEAST).min(h);
                }
                true
            }
            Some(Hold::Whole { at: inside, from, real }) => {
                *real |= far(*from);
                let (inside, real) = (*inside, *real);
                let Some((q, k)) = self.selected.filter(|_| real) else { return false };
                let piece = &mut self.questions[q].pieces[k];
                let [x0, y0, x1, y1] = piece.rect;
                let x = (at[0] - inside[0]).min(w - (x1 - x0)).max(0.0);
                let y = (at[1] - inside[1]).min(h - (y1 - y0)).max(0.0);
                piece.rect = [x, y, x + x1 - x0, y + y1 - y0];
                // They hid something in the old place.
                piece.masks.clear();
                true
            }
            _ => false,
        }
    }

    pub fn release<'a>(&mut self, ink: impl Fn(u32) -> Option<&'a Ink>) {
        if let Some(Hold::New { page, from, to, real: true }) = self.hold.take() {
            let r = between(from, to);
            let r = ink(page).map_or(Some(r), |i| i.trim(r));
            if let Some(rect) = r.filter(|r| r[2] - r[0] >= LEAST && r[3] - r[1] >= LEAST) {
                let new = Question { id: None, pieces: vec![Piece { page, rect, masks: Vec::new() }] };
                let at = self.questions.iter().position(|q| q.place() > new.place()).unwrap_or(self.questions.len());
                self.questions.insert(at, new);
                self.selected = Some((at, 0));
            }
        }
        self.hold = None;
        let start = std::mem::take(&mut self.start);
        if start != self.questions {
            self.remember(start);
        }
    }

    fn remember(&mut self, before: Vec<Question>) {
        self.before.push((before, self.pages));
        if self.before.len() > STEPS {
            self.before.remove(0);
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.before.is_empty()
    }
    pub fn undo(&mut self) {
        if let Some(q) = self.before.pop() {
            ((self.questions, self.pages), self.selected, self.hold) = (q, None, None);
        }
    }

    /// The selected box, and the question if it was its last.
    pub fn remove(&mut self) {
        let Some((q, k)) = self.selected.take() else { return };
        self.hold = None;
        self.remember(self.questions.clone());
        self.questions[q].pieces.remove(k);
        if self.questions[q].pieces.is_empty() {
            self.questions.remove(q);
        }
    }

    /// The first box of a question goes to the end of the question before, with all that follow it; another one becomes a
    /// question.
    pub fn join_or_part(&mut self) {
        let Some((q, k)) = self.selected.filter(|&s| s != (0, 0)) else { return };
        self.remember(self.questions.clone());
        if k == 0 {
            let more = self.questions.remove(q);
            let to = &mut self.questions[q - 1].pieces;
            self.selected = Some((q - 1, to.len()));
            to.extend(more.pieces);
        } else {
            let pieces = self.questions[q].pieces.split_off(k);
            self.questions.insert(q + 1, Question { id: None, pieces });
            self.selected = Some((q + 1, 0));
        }
    }

    pub fn shift(&mut self, by: i32) {
        let Some((q, k)) = self.selected else { return };
        let Some(to) = q.checked_add_signed(by as isize).filter(|&t| t < self.questions.len()) else { return };
        self.remember(self.questions.clone());
        self.questions.swap(q, to);
        self.selected = Some((to, k));
    }
}

fn between(a: [f32; 2], b: [f32; 2]) -> Rect {
    [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])]
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: (f32, f32) = (600.0, 800.0);

    fn draw(b: &mut Boxes, page: u32, from: [f32; 2], to: [f32; 2]) {
        b.press(page, from, 5.0);
        b.drag(page, to, 5.0, PAGE);
        b.release(|_| None);
    }
    fn places(b: &Boxes) -> Vec<Vec<(u32, f32)>> {
        b.questions().iter().map(|q| q.pieces.iter().map(|p| (p.page, p.rect[1])).collect()).collect()
    }

    #[test]
    fn drawing_and_order() {
        let mut b = Boxes::default();
        draw(&mut b, 0, [500.0, 300.0], [100.0, 200.0]);
        assert_eq!(b.selected_place(), Some((0, [100.0, 200.0, 500.0, 300.0])));
        draw(&mut b, 1, [100.0, 50.0], [500.0, 90.0]);
        // Drawn last, but it stands first.
        draw(&mut b, 0, [100.0, 20.0], [500.0, 90.0]);
        assert_eq!(places(&b), [vec![(0, 20.0)], vec![(0, 200.0)], vec![(1, 50.0)]]);
        // A click beside the boxes draws nothing, and neither does a tiny one.
        draw(&mut b, 0, [50.0, 500.0], [51.0, 501.0]);
        draw(&mut b, 0, [50.0, 500.0], [58.0, 600.0]);
        assert_eq!((b.questions().len(), b.selected()), (3, None));
        b.undo();
        b.undo();
        assert_eq!(places(&b), [vec![(0, 200.0)]]);
        b.undo();
        assert!(b.questions().is_empty() && !b.can_undo());
    }

    #[test]
    fn moving_and_resizing() {
        let mut b = Boxes::default();
        draw(&mut b, 0, [100.0, 200.0], [500.0, 300.0]);
        assert_eq!(b.reach(0, [101.0, 250.0], 5.0), Reach::Edges([true, false, false, false]));
        assert_eq!(b.reach(0, [499.0, 299.0], 5.0), Reach::Edges([false, false, true, true]));
        assert_eq!(b.reach(0, [300.0, 250.0], 5.0), Reach::Inside(0, 0));
        assert_eq!(b.reach(1, [300.0, 250.0], 5.0), Reach::Nothing);
        draw(&mut b, 0, [500.0, 300.0], [900.0, 350.0]);
        assert_eq!(b.selected_place(), Some((0, [100.0, 200.0, 600.0, 350.0])));
        // The left edge does not pass the right one.
        draw(&mut b, 0, [100.0, 280.0], [700.0, 280.0]);
        assert_eq!(b.selected_place(), Some((0, [588.0, 200.0, 600.0, 350.0])));
        b.undo();
        b.select(0);
        draw(&mut b, 0, [300.0, 250.0], [200.0, 20.0]);
        assert_eq!(b.selected_place(), Some((0, [0.0, 0.0, 500.0, 150.0])));
        // A click only selects.
        b.unselect();
        b.press(0, [300.0, 50.0], 5.0);
        b.release(|_| None);
        assert_eq!((b.selected(), b.before.len()), (Some((0, 0)), 3));
    }

    #[test]
    fn joining_parting_and_removing() {
        let mut b = Boxes::default();
        draw(&mut b, 0, [100.0, 200.0], [500.0, 300.0]);
        draw(&mut b, 1, [100.0, 50.0], [500.0, 90.0]);
        b.join_or_part();
        assert_eq!((places(&b), b.selected()), (vec![vec![(0, 200.0), (1, 50.0)]], Some((0, 1))));
        assert_eq!(b.questions()[0].segments().len(), 2);
        b.join_or_part();
        assert_eq!((b.questions().len(), b.selected()), (2, Some((1, 0))));
        b.shift(1);
        b.shift(-1);
        assert_eq!((places(&b), b.selected()), (vec![vec![(1, 50.0)], vec![(0, 200.0)]], Some((0, 0))));
        // The first one has nothing before it.
        b.join_or_part();
        assert_eq!(b.questions().len(), 2);
        b.remove();
        assert_eq!((places(&b), b.selected()), (vec![vec![(0, 200.0)]], None));
        b.remove();
        assert_eq!(b.questions().len(), 1);
    }

    #[test]
    fn other_pages() {
        let mut b = Boxes::default();
        draw(&mut b, 0, [100.0, 200.0], [500.0, 300.0]);
        draw(&mut b, 0, [100.0, 700.0], [500.0, 790.0]);
        draw(&mut b, 1, [100.0, 50.0], [500.0, 90.0]);
        // Turned to the right.
        b.move_all(0, 1, |r| Some([800.0 - r[3], r[0], 800.0 - r[1], r[2]]));
        assert_eq!((places(&b), b.pages()), (vec![vec![(0, 100.0)], vec![(0, 100.0)], vec![(1, 50.0)]], 1));
        assert_eq!(b.questions()[0].pieces[0].rect, [500.0, 100.0, 600.0, 500.0]);
        b.move_all(0, 2, |_| None);
        assert_eq!((places(&b), b.pages()), (vec![vec![(1, 50.0)]], 2));
        b.undo();
        b.undo();
        assert_eq!((places(&b), b.pages()), (vec![vec![(0, 200.0)], vec![(0, 700.0)], vec![(1, 50.0)]], 0));
        // Between the two of its page, and then in the place of one.
        b.cut_out(0, [100.0, 400.0, 500.0, 600.0], 2, (400.0, 200.0), 1);
        assert_eq!((places(&b)[1].clone(), b.selected()), (vec![(2, 0.0)], Some((1, 0))));
        b.select(0);
        b.cut_out(0, [90.0, 190.0, 500.0, 300.0], 3, (400.0, 200.0), 2);
        assert_eq!((b.questions().len(), places(&b)[0].clone()), (4, vec![(3, 0.0)]));
        b.undo();
        assert_eq!((b.pages(), places(&b)[0].clone()), (1, vec![(0, 200.0)]));
    }

    #[test]
    fn white_paper_is_left_out() {
        // 60 x 80 dots for a page of 600 x 800 points, one dark dot.
        let mut rgba = vec![255u8; 60 * 80 * 4];
        rgba[(30 * 60 + 20) * 4..][..3].fill(0);
        let ink = Ink::of(&rgba, 60, 0.1);
        let mut b = Boxes::default();
        b.press(0, [100.0, 100.0], 5.0);
        b.drag(0, [500.0, 500.0], 5.0, PAGE);
        assert_eq!(b.being_drawn(), Some((0, [100.0, 100.0, 500.0, 500.0])));
        b.release(|_| Some(&ink));
        assert_eq!(b.selected_place(), Some((0, [197.0, 297.0, 213.0, 313.0])));
        // Nothing at all: no box.
        b.press(0, [300.0, 400.0], 5.0);
        b.drag(0, [500.0, 500.0], 5.0, PAGE);
        b.release(|_| Some(&ink));
        assert_eq!(b.questions().len(), 1);
    }
}
