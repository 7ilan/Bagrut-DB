//! Reading a page: positioned characters, text lines, rules and ink. Knows nothing about questions.
//! The counterpart of `tools/cut/pagelib.py`.

use std::collections::HashSet;

use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterCache,
    InterpreterSettings, SoftMask, interpret_page,
};
use hayro::hayro_syntax::page::Page as PdfPage;
use hayro::kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::{Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{RenderCache, RenderSettings, render_into};

use crate::ink::{Box4, Ink, SCALE};
use crate::text::{is_heb, logical, squeeze};

#[derive(Debug, Clone)]
pub struct Char {
    pub c: char,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub base: f64,
    pub size: f64,
}

impl Char {
    pub fn mid(&self) -> (f64, f64) {
        ((self.x0 + self.x1) / 2.0, (self.y0 + self.y1) / 2.0)
    }
}

/// Characters on one baseline. `ix` points into [`Page::chars`].
#[derive(Debug, Clone)]
pub struct Line {
    pub base: f64,
    pub ix: Vec<usize>,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub text: String,
    /// The text without spaces.
    pub tight: String,
}

pub struct Page {
    pub w: f64,
    pub h: f64,
    pub ink: Ink,
    pub chars: Vec<Char>,
    pub lines: Vec<Line>,
    /// Answer paper and the strip at the edge of a booklet, already taken out of the ink.
    pub erased: Vec<Box4>,
    /// Horizontal rules as (y, x0, x1) and vertical ones as (x, y0, y1).
    pub across: Vec<(f64, f64, f64)>,
    pub down: Vec<(f64, f64, f64)>,
}

impl Page {
    pub fn read<'a>(page: &'a PdfPage<'a>, cache: &RenderCache<'a>, names: &InterpreterCache<'a>) -> Option<Page> {
        let (w, h) = page.render_dimensions();
        let (w, h) = (w as f64, h as f64);
        // A4 is 595 x 842. Anything far larger is no exam page and would take too much memory.
        if !(50.0..=2000.0).contains(&w) || !(50.0..=2000.0).contains(&h) {
            return None;
        }
        let ink = draw(page, cache, w, h);
        let mut eye = Eye::default();
        let mut state = Context::new(
            page.initial_transform(true).to_kurbo(),
            Rect::new(0.0, 0.0, w, h),
            names,
            page.xref(),
            InterpreterSettings::default(),
        );
        interpret_page(page, &mut state, &mut eye);
        // An exam page holds about a thousand.
        if eye.chars.len() > 20_000 {
            return None;
        }
        let mut seen = HashSet::new();
        let chars = eye
            .chars
            .into_iter()
            .filter(|c| {
                c.x1 >= 0.0
                    && c.x0 <= w
                    && c.y1 >= 0.0
                    && c.y0 <= h
                    // Imitation bold: the same glyph drawn twice.
                    && seen.insert((c.c, (c.x0 * 10.0).round() as i64, (c.y0 * 10.0).round() as i64))
                    // Some files hold characters that are never drawn.
                    && ink.any([c.x0, c.y0, c.x1 + 2.0 / SCALE, c.y1 + 2.0 / SCALE])
            })
            .collect();
        let mut p =
            Page { w, h, ink, chars, lines: Vec::new(), erased: Vec::new(), across: eye.across, down: eye.down };
        p.erased = crate::booklet::take_out(&mut p.ink, &p.chars, w, h);
        let erased = &p.erased;
        p.chars.retain(|c| {
            let (x, y) = c.mid();
            !erased.iter().any(|b| b[0] <= x && x <= b[2] && b[1] <= y && y <= b[3])
        });
        p.lines = lines(&p.chars);
        Some(p)
    }

    pub fn has_text(&self) -> bool {
        self.chars.len() > 20
    }

    pub fn line(&self, base: f64, ix: Vec<usize>) -> Line {
        make_line(&self.chars, base, ix)
    }

    pub fn on<'a>(&'a self, l: &'a Line) -> impl Iterator<Item = &'a Char> {
        l.ix.iter().map(|&i| &self.chars[i])
    }

    /// Text inside a box, line by line, without what the masks cover.
    pub fn text_in(&self, rect: Box4, masks: &[Box4]) -> String {
        let inside = |c: &Char, b: &Box4| {
            let (x, y) = c.mid();
            b[0] <= x && x <= b[2] && b[1] <= y && y <= b[3]
        };
        let mut out = String::new();
        for l in &self.lines {
            let ix: Vec<usize> =
                l.ix.iter()
                    .copied()
                    .filter(|&i| inside(&self.chars[i], &rect) && !masks.iter().any(|m| inside(&self.chars[i], m)))
                    .collect();
            if !ix.is_empty() {
                out += &self.line(l.base, ix).text;
                out.push('\n');
            }
        }
        out
    }
}

fn make_line(chars: &[Char], base: f64, ix: Vec<usize>) -> Line {
    let edge = |f: &dyn Fn(&Char) -> f64, low: bool| {
        let v = ix.iter().map(|&i| f(&chars[i]));
        if low { v.fold(f64::MAX, f64::min) } else { v.fold(f64::MIN, f64::max) }
    };
    let text = logical(ix.iter().map(|&i| &chars[i]));
    Line {
        base,
        x0: edge(&|c| c.x0, true),
        y0: edge(&|c| c.y0, true),
        x1: edge(&|c| c.x1, false),
        y1: edge(&|c| c.y1, false),
        tight: squeeze(&text),
        text,
        ix,
    }
}

fn lines(chars: &[Char]) -> Vec<Line> {
    let mut order: Vec<usize> = (0..chars.len()).collect();
    order.sort_by(|&a, &b| chars[a].base.total_cmp(&chars[b].base));
    let mut groups: Vec<(f64, Vec<usize>)> = Vec::new();
    for i in order {
        match groups.last_mut() {
            Some((base, ix)) if chars[i].base - *base <= 1.6 => ix.push(i),
            _ => groups.push((chars[i].base, vec![i])),
        }
    }
    groups.into_iter().map(|(base, ix)| make_line(chars, base, ix)).collect()
}

fn draw<'a>(page: &'a PdfPage<'a>, cache: &RenderCache<'a>, w: f64, h: f64) -> Ink {
    let (pw, ph) = ((w * SCALE).ceil() as u16, (h * SCALE).ceil() as u16);
    let mut ctx = RenderContext::new(pw, ph);
    // Hinting would move the letters off the places the characters report.
    let settings = RenderSettings { hinting: false, ..Default::default() };
    let to = Affine::scale(SCALE) * page.initial_transform(true).to_kurbo();
    render_into(page, cache, &InterpreterSettings::default(), &settings, &mut ctx, to);
    ctx.flush();
    let mut map = Pixmap::new(pw, ph);
    ctx.render_with(
        &mut map,
        &mut Resources::default(),
        RasterizerSettings { target_init: TargetInit::Clear(WHITE), ..Default::default() },
    );
    Ink::from_rgba(pw as usize, ph as usize, map.data_as_u8_slice())
}

/// Collects characters and rules instead of drawing them.
#[derive(Default)]
struct Eye {
    chars: Vec<Char>,
    across: Vec<(f64, f64, f64)>,
    down: Vec<(f64, f64, f64)>,
    /// Inside a glyph that is a small drawing of its own: the box of what it draws.
    glyph: Option<Option<Rect>>,
}

impl Eye {
    fn rules(&mut self, path: &BezPath, to: Affine) {
        let mut sub: Vec<Point> = Vec::new();
        let mut straight = true;
        for el in path.elements().iter().copied().chain([PathEl::MoveTo(Point::ZERO)]) {
            match to * el {
                PathEl::MoveTo(p) => {
                    if straight && sub.len() > 1 && sub.len() < 7 {
                        self.rule(&sub);
                    }
                    sub = vec![p];
                    straight = true;
                }
                PathEl::LineTo(p) => sub.push(p),
                PathEl::ClosePath => {}
                _ => straight = false,
            }
        }
    }

    fn rule(&mut self, points: &[Point]) {
        let b = points.iter().skip(1).fold(Rect::from_points(points[0], points[0]), |r, p| r.union_pt(*p));
        if b.height() < 1.5 && b.width() > 8.0 {
            self.across.push(((b.y0 + b.y1) / 2.0, b.x0, b.x1));
        }
        if b.width() < 1.5 && b.height() > 4.0 {
            self.down.push(((b.x0 + b.x1) / 2.0, b.y0, b.y1));
        }
    }
}

impl<'a> Device<'a> for Eye {
    fn draw_path(&mut self, path: &BezPath, props: DrawProps<'a>, _: &DrawMode) {
        if let Some(seen) = &mut self.glyph {
            let b = props.transform.transform_rect_bbox(path.bounding_box());
            *seen = Some(seen.map_or(b, |s| s.union(b)));
        } else {
            self.rules(path, props.transform);
        }
    }

    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        if self.glyph.is_some() {
            return;
        }
        for g in run.glyphs() {
            let to = props.transform * g.transform();
            let b = match &**g {
                Glyph::Outline(o) => to.transform_rect_bbox(o.outline().bounding_box()),
                Glyph::Type3(t) => {
                    self.glyph = Some(None);
                    t.interpret(self, props.transform, g.transform(), &props.paint);
                    match self.glyph.take().flatten() {
                        Some(b) => b,
                        None => continue,
                    }
                }
            };
            if !(b.width() >= 0.05 && b.height() >= 0.05) {
                continue;
            }
            let [_, _, c, d, _, y] = to.as_coeffs();
            let size = c.hypot(d) * 1000.0;
            let mut add = |c: char| {
                if !c.is_whitespace() && !c.is_control() {
                    self.chars.push(Char { c, x0: b.x0, y0: b.y0, x1: b.x1, y1: b.y1, base: y, size });
                }
            };
            match g.as_unicode() {
                Some(BfString::Char('\0')) | None => add('\u{fffd}'),
                Some(BfString::Char(c)) => add(c),
                Some(BfString::String(s)) => s.chars().for_each(add),
            }
        }
    }

    fn draw_image(&mut self, _: Image<'a, '_>, props: ImageDrawProps<'a>) {
        if let Some(seen) = &mut self.glyph {
            let b = props.transform.transform_rect_bbox(Rect::new(0.0, 0.0, 1.0, 1.0));
            *seen = Some(seen.map_or(b, |s| s.union(b)));
        }
    }

    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

/// Hebrew letters on a line.
pub fn hebrew(l: &Line) -> usize {
    l.tight.chars().filter(|&c| is_heb(c)).count()
}
