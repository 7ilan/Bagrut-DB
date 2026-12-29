//! Puts the parts of a sheet on A4 pages.

use crate::pdf::{PdfFile, PdfStore, SEGMENT_GAP, is_usable};
use crate::text::{Align, LEADING, Line, Rule, Style, set};
use bagr_core::geom::{Rect, Segment};
use bagr_core::sheet::{Item, Scaling, Sheet};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

/// Where a question's content comes from.
#[derive(Debug, Clone, PartialEq)]
pub struct QuestionSource {
    pub pdf: PathBuf,
    pub segments: Vec<Segment>,
    /// Printed under the title when `show_source` is on, e.g. `קיץ 2023, מועד ב, 35572`.
    pub label: String,
}

/// The official answer to a question.
#[derive(Debug, Clone, PartialEq)]
pub enum AnswerSource {
    /// There is none.
    None,
    /// There is one, but its file is not here.
    Missing,
    Here {
        pdf: PathBuf,
        segments: Vec<Segment>,
    },
}

/// Finds the source of a question id. Any `Fn(&str) -> Option<QuestionSource>` will do where no answers are printed.
pub trait Resolver {
    fn resolve(&self, question_id: &str) -> Option<QuestionSource>;

    /// Asked only for a sheet with answers.
    fn answer(&self, _question_id: &str) -> AnswerSource {
        AnswerSource::None
    }
}

impl<F: Fn(&str) -> Option<QuestionSource>> Resolver for F {
    fn resolve(&self, question_id: &str) -> Option<QuestionSource> {
        self(question_id)
    }
}

/// What a placed rectangle shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    Title,
    Subtitle,
    /// Index into `Sheet::fields`.
    Field(usize),
    Instructions,
    Chapter(u64),
    QuestionTitle(u64),
    /// The body of a question. One that is split has several.
    Question(u64),
    Closing,
    /// The heading of the answers, and the title of the test under it.
    AnswersTitle,
    /// The answer to a question, with its heading.
    Answer(u64),
    PageNumber,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlacedItem {
    pub part: Part,
    /// Points from the top left of the page.
    pub rect: Rect,
    /// Left and right end of what is drawn in it; a text line is as wide as the page's text area, its letters are not.
    pub ink: [f32; 2],
}

#[derive(Debug, Clone, Default)]
pub struct PageLayout {
    pub items: Vec<PlacedItem>,
    pub(crate) ops: Vec<Op>,
}

/// Which item is on which page, and where.
#[derive(Debug, Clone)]
pub struct Layout {
    /// Width and height in points; the same for all pages.
    pub page_size: (f32, f32),
    pub pages: Vec<PageLayout>,
    /// `uid`s of questions whose source was not found or could not be read. They are drawn as a placeholder.
    pub missing: Vec<u64>,
    /// The same for questions whose official answer exists but could not be read.
    pub missing_answers: Vec<u64>,
    /// The first of the pages with answers. They are the last ones.
    pub answers_from: Option<usize>,
}

impl Layout {
    /// First page and rectangle of a part, to scroll to it.
    pub fn find(&self, part: Part) -> Option<(usize, Rect)> {
        self.pages
            .iter()
            .enumerate()
            .find_map(|(n, p)| p.items.iter().find(|i| i.part == part).map(|i| (n, i.rect)))
    }

    /// The part at a point of a page (in points), to react to a click.
    pub fn hit(&self, page: usize, x: f32, y: f32) -> Option<Part> {
        let inside = |r: &Rect| x >= r[0] && x <= r[2] && y >= r[1] && y <= r[3];
        self.pages
            .get(page)?
            .items
            .iter()
            .find(|i| inside(&i.rect))
            .map(|i| i.part)
    }
}

/// Drawing instructions, in points from the top left of the page.
#[derive(Clone)]
pub(crate) enum Op {
    /// `y` is the baseline.
    Text {
        line: Line,
        x: f32,
        y: f32,
        gray: f32,
    },
    Exam {
        file: PdfFile,
        segment: Segment,
        x: f32,
        y: f32,
        scale: f32,
    },
}

impl std::fmt::Debug for Op {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Op::Text { x, y, .. } => write!(f, "Text({x}, {y})"),
            Op::Exam {
                segment,
                x,
                y,
                scale,
                ..
            } => write!(f, "Exam({segment:?}, {x}, {y}, {scale})"),
        }
    }
}

impl PageLayout {
    /// Equal for pages that look the same.
    pub(crate) fn fingerprint(&self) -> u64 {
        let mut h = DefaultHasher::new();
        for op in &self.ops {
            match op {
                Op::Text { line, x, y, gray } => {
                    [*x, *y, *gray].map(f32::to_bits).hash(&mut h);
                    line.hash(&mut h);
                }
                Op::Exam {
                    file,
                    segment,
                    x,
                    y,
                    scale,
                } => {
                    (file.id(), segment.page).hash(&mut h);
                    [*x, *y, *scale].map(f32::to_bits).hash(&mut h);
                    for r in std::iter::once(&segment.rect).chain(&segment.masks) {
                        r.map(f32::to_bits).hash(&mut h);
                    }
                }
            }
        }
        h.finish()
    }
}

const A4: (f32, f32) = (595.276, 841.89);
const MM: f32 = 72.0 / 25.4;
/// Nothing is placed closer to the paper's edge: home printers cannot print there.
const EDGE: f32 = 5.0 * MM;

const BLACK: f32 = 0.0;
const TITLE: Style = Style {
    size: 23.0,
    bold: true,
    gray: BLACK,
};
const SUBTITLE: Style = Style {
    size: 14.0,
    bold: false,
    gray: BLACK,
};
const BODY: Style = Style {
    size: 12.5,
    bold: false,
    gray: BLACK,
};
const CHAPTER: Style = Style {
    size: 17.0,
    bold: true,
    gray: BLACK,
};
const QUESTION: Style = Style {
    size: 14.5,
    bold: true,
    gray: BLACK,
};
const SOURCE: Style = Style {
    size: 9.5,
    bold: false,
    gray: 0.35,
};
const CLOSING: Style = Style {
    size: 26.0,
    bold: true,
    gray: BLACK,
};
const ANSWER: Style = Style {
    size: 13.0,
    bold: true,
    gray: BLACK,
};
const PAGE_NUMBER: Style = Style {
    size: 10.5,
    bold: false,
    gray: BLACK,
};

const FIELD_ROW: f32 = 27.0;
const BEFORE_CHAPTER: f32 = 24.0;
const BEFORE_QUESTION: f32 = 20.0;
const AFTER_CHAPTER: f32 = 14.0;
const AFTER_QUESTION_TITLE: f32 = 7.0;
const BEFORE_CLOSING: f32 = 22.0;
const BEFORE_ANSWER: f32 = 16.0;
const AFTER_ANSWER_TITLE: f32 = 4.0;
/// Between two columns of short answers.
const GUTTER: f32 = 20.0;

/// A block of text with its place in the sheet.
struct TextBlock {
    part: Part,
    lines: Vec<Line>,
    style: Style,
}

impl TextBlock {
    fn new(part: Part, text: &str, style: Style, width: f32, align: Align) -> Self {
        TextBlock {
            part,
            lines: set(text, &style, width, align),
            style,
        }
    }

    fn leading(&self) -> f32 {
        LEADING * self.style.size
    }

    /// Left and right end of the letters, with the text area at `left`.
    fn ink(&self, left: f32) -> [f32; 2] {
        let ends = self.lines.iter().filter_map(Line::extent);
        let [a, b] = ends
            .reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])])
            .unwrap_or_default();
        [left + a, left + b]
    }

    fn height(&self) -> f32 {
        self.lines.iter().map(Line::height).sum::<f32>()
            + self.leading() * (self.lines.len().max(1) - 1) as f32
    }
}

/// One exam segment, already scaled.
struct Piece {
    file: PdfFile,
    segment: Segment,
    scale: f32,
    /// Left edge on the page.
    x: f32,
}

impl Piece {
    fn height(&self) -> f32 {
        (self.segment.rect[3] - self.segment.rect[1]) * self.scale
    }

    fn width(&self) -> f32 {
        (self.segment.rect[2] - self.segment.rect[0]) * self.scale
    }

    fn slice(&self, top: f32, bottom: f32) -> Piece {
        let mut segment = self.segment.clone();
        segment.rect[1] = top;
        segment.rect[3] = bottom;
        segment.masks.retain(|m| m[3] > top && m[1] < bottom);
        Piece {
            file: self.file.clone(),
            segment,
            ..*self
        }
    }
}

/// Things that must stay together: headings and the question they belong to.
struct Group {
    /// Text and the space under it.
    heads: Vec<(TextBlock, f32)>,
    /// What the pieces are.
    body: Part,
    pieces: Vec<Piece>,
    space_before: f32,
    new_page: bool,
}

impl Group {
    fn heads_height(&self) -> f32 {
        let last = self.heads.len().saturating_sub(1);
        self.heads
            .iter()
            .enumerate()
            .map(|(i, (b, after))| {
                b.height()
                    + if i == last && self.pieces.is_empty() {
                        0.0
                    } else {
                        *after
                    }
            })
            .sum()
    }

    fn height(&self, gap: f32) -> f32 {
        let body: f32 = self.pieces.iter().map(Piece::height).sum();
        self.heads_height() + body + gap * self.pieces.len().saturating_sub(1) as f32
    }
}

struct Pager {
    pages: Vec<PageLayout>,
    top: f32,
    bottom: f32,
    left: f32,
    width: f32,
    /// Where the next thing goes.
    y: f32,
}

impl Pager {
    fn page(&mut self) -> &mut PageLayout {
        self.pages.last_mut().unwrap()
    }

    fn is_fresh(&self) -> bool {
        self.pages.last().unwrap().ops.is_empty()
    }

    fn next(&mut self) {
        if !self.is_fresh() {
            self.pages.push(PageLayout::default());
        }
        self.y = self.top;
    }

    fn left_over(&self) -> f32 {
        self.bottom - self.y
    }

    /// Space above something, which vanishes at the top of a page.
    fn space(&mut self, h: f32) {
        if !self.is_fresh() {
            self.y += h;
        }
    }

    /// Lines that do not fit continue on the next page.
    fn text(&mut self, block: &TextBlock) {
        let (left, width) = (self.left, self.width);
        let mut from = self.y;
        let ink = block.ink(left);
        for (i, line) in block.lines.iter().enumerate() {
            if self.y + line.height() > self.bottom + 0.01 && !self.is_fresh() {
                if i > 0 {
                    let rect = [left, from, left + width, self.y];
                    self.page().items.push(PlacedItem {
                        part: block.part,
                        rect,
                        ink,
                    });
                }
                self.next();
                from = self.y;
            }
            let y = self.y + line.ascent;
            self.page().ops.push(Op::Text {
                line: line.clone(),
                x: left,
                y,
                gray: block.style.gray,
            });
            self.y += line.height() + block.leading();
        }
        self.y -= block.leading();
        let rect = [left, from, left + width, self.y];
        self.page().items.push(PlacedItem {
            part: block.part,
            rect,
            ink,
        });
    }

    fn exam(&mut self, part: Part, pieces: Vec<Piece>, gap: f32) {
        if pieces.is_empty() {
            return;
        }
        let from = self.y;
        let (mut x0, mut x1) = (self.left, self.left + self.width);
        for (i, p) in pieces.into_iter().enumerate() {
            self.y += if i > 0 { gap } else { 0.0 };
            let h = p.height();
            x0 = x0.min(p.x);
            x1 = x1.max(p.x + p.width());
            let y = self.y;
            self.page().ops.push(Op::Exam {
                file: p.file,
                segment: p.segment,
                x: p.x,
                y,
                scale: p.scale,
            });
            self.y += h;
        }
        let rect = [x0, from, x1, self.y];
        self.page().items.push(PlacedItem {
            part,
            rect,
            ink: [x0, x1],
        });
    }
}

impl Pager {
    /// A group that fits here.
    fn group(&mut self, g: Group, gap: f32) {
        for (b, after) in &g.heads {
            self.text(b);
            self.y += after;
        }
        if g.pieces.is_empty() {
            self.y -= g.heads.last().map_or(0.0, |h| h.1);
        } else {
            self.exam(g.body, g.pieces, gap);
        }
    }
}

/// Lays the sheet out without producing a PDF.
pub fn layout(sheet: &Sheet, resolver: &dyn Resolver, store: &PdfStore) -> Layout {
    let o = &sheet.options;
    let margin = if o.margin_mm.is_finite() {
        o.margin_mm.clamp(5.0, 60.0) * MM
    } else {
        20.0 * MM
    };
    let width = A4.0 - 2.0 * margin;
    let foot = if o.page_numbers {
        margin.max(13.0 * MM)
    } else {
        margin
    };
    let mut p = Pager {
        pages: vec![PageLayout::default()],
        top: margin,
        bottom: A4.1 - foot,
        left: margin,
        width,
        y: margin,
    };
    let gap = SEGMENT_GAP * width;
    let mut missing = Vec::new();

    header(sheet, &mut p);
    let sources = open_sources(sheet, resolver, store);
    let groups = groups(sheet, &sources, &p, &mut missing);
    let closing = (!sheet.closing.trim().is_empty())
        .then(|| TextBlock::new(Part::Closing, &sheet.closing, CLOSING, width, Align::Center));
    let closing_space = closing
        .as_ref()
        .map_or(0.0, |c| c.height() + BEFORE_CLOSING);

    let count = groups.len();
    for (i, g) in groups.into_iter().enumerate() {
        if g.new_page {
            p.next();
        }
        let page = p.bottom - p.top;
        let h = g.height(gap);
        let before = if p.is_fresh() { 0.0 } else { g.space_before };
        let fits = |space: f32| h <= space + 0.01;
        if fits(p.left_over() - before) {
            // Rather than leave the closing line alone on a page, take the last question along.
            let last = i + 1 == count;
            if last && !fits(p.left_over() - before - closing_space) && h + closing_space <= page {
                p.next();
            }
        } else if fits(page) {
            p.next();
        } else if p.left_over() - before < g.heads_height() + 0.35 * page {
            // It has to be split anyway, but do not start it at the foot of a page.
            p.next();
        }
        place(&mut p, g, gap);
    }

    if let Some(c) = closing {
        if !p.is_fresh() && p.left_over() < c.height() + 0.4 * BEFORE_CLOSING {
            p.next();
        }
        p.y = p.bottom - c.height();
        p.text(&c);
    }
    let mut missing_answers = Vec::new();
    let answers_from = (o.answers && count > 0).then(|| {
        answers(
            sheet,
            resolver,
            store,
            &sources,
            &mut p,
            &mut missing_answers,
        )
    });
    if o.page_numbers {
        for (i, page) in p.pages.iter_mut().enumerate() {
            // The answers are counted on their own: they are handed out apart from the test, or not at all.
            let text = match answers_from {
                Some(from) if i >= from => format!("תשובות, עמוד {}", i - from + 1),
                _ => (i + 1).to_string(),
            };
            let block = TextBlock::new(Part::PageNumber, &text, PAGE_NUMBER, width, Align::Center);
            let line = block.lines[0].clone();
            let top = A4.1 - foot / 2.0 - line.height() / 2.0;
            page.items.push(PlacedItem {
                part: Part::PageNumber,
                rect: [margin, top, margin + width, top + line.height()],
                ink: block.ink(margin),
            });
            page.ops.push(Op::Text {
                x: margin,
                y: top + line.ascent,
                line,
                gray: PAGE_NUMBER.gray,
            });
        }
    }
    Layout {
        page_size: A4,
        pages: p.pages,
        missing,
        missing_answers,
        answers_from,
    }
}

fn header(sheet: &Sheet, p: &mut Pager) {
    let width = p.width;
    if !sheet.title.trim().is_empty() {
        p.text(&TextBlock::new(
            Part::Title,
            &sheet.title,
            TITLE,
            width,
            Align::Center,
        ));
    }
    if !sheet.subtitle.trim().is_empty() {
        p.space(8.0);
        p.text(&TextBlock::new(
            Part::Subtitle,
            &sheet.subtitle,
            SUBTITLE,
            width,
            Align::Center,
        ));
    }
    if !sheet.fields.is_empty() {
        p.space(12.0);
        fields(&sheet.fields, p);
    }
    if !sheet.instructions.trim().is_empty() {
        p.space(18.0);
        p.text(&TextBlock::new(
            Part::Instructions,
            &sheet.instructions,
            BODY,
            width,
            Align::Right,
        ));
    }
}

/// Labels, each with a rule to write on. As many in a row as leave enough room to write; the first, usually the
/// name, gets the widest.
fn fields(labels: &[String], p: &mut Pager) {
    const BETWEEN: f32 = 18.0;
    const ROOM: f32 = 85.0;
    let (width, area) = (p.width - ROOM, p.width);
    let set_label = |text: &str| set(text, &BODY, width, Align::Right).swap_remove(0);
    let width_of = |text: &str| set_label(text).width + 5.0;
    let mut n = 0;
    while n < labels.len() {
        let mut take = 1;
        while n + take < labels.len() && take < 4 {
            let row = &labels[n..=n + take];
            if row
                .iter()
                .map(|l| width_of(l) + ROOM + BETWEEN)
                .sum::<f32>()
                - BETWEEN
                > area
            {
                break;
            }
            take += 1;
        }
        let row = &labels[n..n + take];
        let used: f32 = row.iter().map(|l| width_of(l)).sum::<f32>() + BETWEEN * (take - 1) as f32;
        // The first of a row counts double.
        let share = (p.width - used) / (take + 1) as f32;
        let lines: Vec<_> = row.iter().map(|l| (set_label(l), width_of(l))).collect();
        if p.left_over() < FIELD_ROW {
            p.next();
        }
        let (top, base) = (p.y, p.y + FIELD_ROW - 6.0);
        let mut right = p.left + p.width;
        for (i, (mut line, label)) in lines.into_iter().enumerate() {
            let blank = if i == 0 && take > 1 {
                2.0 * share
            } else if take == 1 {
                p.width - used
            } else {
                share
            };
            let left = right - label - blank;
            // The label was set flush right in a box of its own width.
            line.shift(right - width - p.left);
            line.rules.push(Rule {
                x0: left - p.left,
                x1: left + blank - p.left,
                y: 1.5,
                thickness: 0.6,
            });
            let x = p.left;
            let page = p.page();
            page.ops.push(Op::Text {
                line,
                x,
                y: base,
                gray: BODY.gray,
            });
            let rect = [left, top, right, top + FIELD_ROW];
            page.items.push(PlacedItem {
                part: Part::Field(n + i),
                rect,
                ink: [right - label, right],
            });
            right = left - BETWEEN;
        }
        p.y += FIELD_ROW;
        n += take;
    }
}

fn groups(
    sheet: &Sheet,
    sources: &HashMap<&str, Opened>,
    p: &Pager,
    missing: &mut Vec<u64>,
) -> Vec<Group> {
    let width = p.width;
    // With one type size, the widest column on the sheet fills the width and decides the scale for all.
    let widest = match sheet.options.scaling {
        Scaling::FillWidth => 0.0,
        Scaling::SameType => sources
            .values()
            .flat_map(|s| &s.segments)
            .map(|s| s.column[1] - s.column[0])
            .fold(0.0, f32::max),
    };
    let mut out: Vec<Group> = Vec::new();
    let mut heads = Vec::new();
    let mut new_page = false;
    let mut first_question = true;
    let before = |heads: &[(TextBlock, f32)]| match heads.first() {
        Some((
            TextBlock {
                part: Part::Chapter(_),
                ..
            },
            _,
        )) => BEFORE_CHAPTER,
        _ => BEFORE_QUESTION,
    };
    for item in &sheet.items {
        match item {
            // A break between a chapter heading and its question moves before the heading.
            Item::PageBreak { .. } => new_page = true,
            Item::Chapter { uid, text } => {
                let block =
                    TextBlock::new(Part::Chapter(*uid), text, CHAPTER, width, Align::Center);
                heads.push((block, AFTER_CHAPTER));
            }
            Item::Question {
                uid,
                question_id,
                number,
                title,
            } => {
                let text = match title.trim() {
                    "" => format!("שאלה {number}"),
                    t => format!("שאלה {number}: {t}"),
                };
                let block = TextBlock::new(
                    Part::QuestionTitle(*uid),
                    &text,
                    QUESTION,
                    width,
                    Align::Right,
                );
                heads.push((block, AFTER_QUESTION_TITLE));

                let source = sources.get(question_id.as_str());
                let pieces = source.map(|s| pieces(s, widest, p)).unwrap_or_default();
                let note = match source {
                    None => {
                        missing.push(*uid);
                        Some(("[השאלה אינה זמינה כרגע]".into(), BODY))
                    }
                    Some(s) if sheet.options.show_source && !s.label.trim().is_empty() => {
                        Some((s.label.clone(), SOURCE))
                    }
                    _ => None,
                };
                if let Some((text, style)) = note {
                    heads.last_mut().unwrap().1 = 4.0;
                    let part = Part::QuestionTitle(*uid);
                    heads.push((
                        TextBlock::new(part, &text, style, width, Align::Right),
                        AFTER_QUESTION_TITLE,
                    ));
                }
                let new_page = std::mem::take(&mut new_page)
                    || (sheet.options.question_per_page && !first_question);
                first_question = false;
                let heads = std::mem::take(&mut heads);
                out.push(Group {
                    space_before: before(&heads),
                    heads,
                    body: Part::Question(*uid),
                    pieces,
                    new_page,
                });
            }
        }
    }
    if !heads.is_empty() {
        out.push(Group {
            space_before: before(&heads),
            heads,
            body: Part::Question(0),
            pieces: Vec::new(),
            new_page,
        });
    }
    out
}

/// A question that can be drawn: at least one usable segment of a readable PDF.
struct Opened {
    file: PdfFile,
    segments: Vec<Segment>,
    label: String,
}

fn open_sources<'a>(
    sheet: &'a Sheet,
    resolver: &dyn Resolver,
    store: &PdfStore,
) -> HashMap<&'a str, Opened> {
    let mut out = HashMap::new();
    for item in &sheet.items {
        let Item::Question { question_id, .. } = item else {
            continue;
        };
        if out.contains_key(question_id.as_str()) {
            continue;
        }
        let Some(source) = resolver.resolve(question_id) else {
            continue;
        };
        if let Some(opened) = open(store, &source.pdf, source.segments, source.label) {
            out.insert(question_id.as_str(), opened);
        }
    }
    out
}

fn open(store: &PdfStore, pdf: &Path, segments: Vec<Segment>, label: String) -> Option<Opened> {
    let file = store.open(pdf).ok()?;
    let segments: Vec<_> = segments
        .into_iter()
        .filter(|s| is_usable(s, &file))
        .collect();
    (!segments.is_empty() && file.embeddable().is_some()).then_some(Opened {
        file,
        segments,
        label,
    })
}

/// Pages with the answer to every question in order, starting on a new one. Short answers stand in two columns, the
/// right one first; worked solutions take the full width and may go on over the page. Returns the first page.
fn answers(
    sheet: &Sheet,
    resolver: &dyn Resolver,
    store: &PdfStore,
    questions: &HashMap<&str, Opened>,
    p: &mut Pager,
    missing: &mut Vec<u64>,
) -> usize {
    p.next();
    let from = p.pages.len() - 1;
    let (width, gap) = (p.width, SEGMENT_GAP * p.width);
    let title = |text, style| TextBlock::new(Part::AnswersTitle, text, style, width, Align::Center);
    p.text(&title("תשובות", TITLE));
    if !sheet.title.trim().is_empty() {
        p.y += 4.0;
        p.text(&title(&sheet.title, SUBTITLE));
    }

    let mut found = Vec::new();
    for item in &sheet.items {
        let Item::Question {
            uid,
            question_id,
            number,
            ..
        } = item
        else {
            continue;
        };
        let answer = match resolver.answer(question_id) {
            AnswerSource::None => Err("אין פתרון רשמי"),
            AnswerSource::Missing => Err("[התשובה אינה זמינה כרגע]"),
            AnswerSource::Here { pdf, segments } => {
                open(store, &pdf, segments, String::new()).ok_or("[התשובה אינה זמינה כרגע]")
            }
        };
        if matches!(answer, Err(note) if note.starts_with('[')) {
            missing.push(*uid);
        }
        found.push((*uid, *number, answer));
    }
    // One type size for all answers, not larger than that of the questions.
    let widest = (questions.values())
        .chain(found.iter().filter_map(|f| f.2.as_ref().ok()))
        .flat_map(|s| &s.segments)
        .map(|s| s.column[1] - s.column[0])
        .fold(0.0, f32::max);
    let column = (width - GUTTER) / 2.0;
    let page = p.bottom - p.top;
    let mut short: Vec<Group> = Vec::new();
    for (uid, number, answer) in found {
        let group = |width: f32| {
            let text = |text: &str, style| {
                TextBlock::new(Part::Answer(uid), text, style, width, Align::Right)
            };
            let mut heads = vec![(text(&format!("שאלה {number}"), ANSWER), AFTER_ANSWER_TITLE)];
            let pieces = match &answer {
                Ok(a) => answer_pieces(a, p.width / widest, width),
                Err(note) => {
                    heads.push((text(note, BODY), 0.0));
                    Vec::new()
                }
            };
            Group {
                heads,
                body: Part::Answer(uid),
                pieces,
                space_before: BEFORE_ANSWER,
                new_page: false,
            }
        };
        let narrow = group(column);
        let fits = |piece: &Piece| piece.width() <= column + 0.5;
        if narrow.pieces.iter().all(fits) && narrow.height(gap) <= page {
            short.push(narrow);
            continue;
        }
        let mut wide = group(width);
        wide.pieces.iter_mut().for_each(|piece| piece.x += p.left);
        two_columns(p, std::mem::take(&mut short), column, gap);
        let room = p.left_over() - wide.space_before;
        if wide.height(gap) > room && room < wide.heads_height() + 0.35 * page {
            p.next();
        }
        place(p, wide, gap);
    }
    two_columns(p, short, column, gap);
    from
}

/// `x` counts from the left edge of the area that the answer gets, until it is placed.
fn answer_pieces(source: &Opened, scale: f32, width: f32) -> Vec<Piece> {
    // White that all parts have at their right.
    let spare = (source.segments.iter())
        .map(|s| s.column[1] - s.rect[2])
        .fold(f32::MAX, f32::min);
    let fit = |s: &Segment| Piece {
        file: source.file.clone(),
        segment: s.clone(),
        scale,
        x: width - (s.column[1] - spare - s.rect[0]) * scale,
    };
    source.segments.iter().map(fit).collect()
}

/// Fills the right column and then the left one; the last page gets columns of about the same height.
fn two_columns(p: &mut Pager, mut groups: Vec<Group>, column: f32, gap: f32) {
    let (left, width) = (p.left, p.width);
    while !groups.is_empty() {
        p.space(BEFORE_ANSWER);
        let (top, room) = (p.y, p.left_over() + 0.01);
        let heights: Vec<f32> = groups.iter().map(|g| g.height(gap)).collect();
        let stack =
            |h: &[f32]| h.iter().sum::<f32>() + BEFORE_ANSWER * h.len().saturating_sub(1) as f32;
        let fill = |h: &[f32]| {
            (0..=h.len())
                .rfind(|&n| stack(&h[..n]) <= room)
                .unwrap_or(0)
        };
        let mut right = fill(&heights);
        let count = right + fill(&heights[right..]);
        if count == 0 {
            // Every answer fits on an empty page.
            p.next();
            continue;
        }
        if count == heights.len() || count == right {
            let height = |n: usize| stack(&heights[..n]).max(stack(&heights[n..count]));
            right = (1..=count)
                .min_by(|&a, &b| height(a).total_cmp(&height(b)))
                .unwrap_or(right);
        }
        let mut lowest = top;
        p.width = column;
        for (i, mut g) in groups.drain(..count).enumerate() {
            if i == 0 || i == right {
                p.y = top;
            } else {
                p.y += BEFORE_ANSWER;
            }
            p.left = if i < right {
                left + width - column
            } else {
                left
            };
            g.pieces.iter_mut().for_each(|piece| piece.x += p.left);
            p.group(g, gap);
            lowest = p.y.max(lowest);
        }
        (p.left, p.width, p.y) = (left, width, lowest);
        if !groups.is_empty() {
            p.next();
        }
    }
}

/// Scales the segments so that a column of `widest` points, or their own column if that is wider, fills the width.
fn pieces(source: &Opened, widest: f32, p: &Pager) -> Vec<Piece> {
    let fit = |s: &Segment| {
        // Only something wider than the paper is made smaller; something that would run off the edge is moved in.
        let w = s.rect[2] - s.rect[0];
        let column = (s.column[1] - s.column[0]).max(widest);
        let scale = (p.width / column).min((A4.0 - 2.0 * EDGE) / w);
        // The right edges of the column and of the text area meet: Hebrew starts there.
        let x = p.left + p.width - (s.column[1] - s.rect[0]) * scale;
        let x = x.min(A4.0 - EDGE - w * scale).max(EDGE);
        Piece {
            file: source.file.clone(),
            segment: s.clone(),
            scale,
            x,
        }
    };
    source.segments.iter().map(fit).collect()
}

fn place(p: &mut Pager, g: Group, gap: f32) {
    let before = g.space_before;
    p.space(before);
    let whole = g.height(gap) <= p.left_over() + 0.01;
    if whole {
        p.group(g, gap);
        return;
    }

    let mut parts = split(
        &g.pieces,
        p.left_over() - g.heads_height(),
        p.bottom - p.top,
        gap,
    );
    if parts.first().is_some_and(Vec::is_empty) && !p.is_fresh() {
        // Not even the first lines fit under the title here.
        p.next();
        parts = split(
            &g.pieces,
            p.left_over() - g.heads_height(),
            p.bottom - p.top,
            gap,
        );
    }
    for (b, after) in &g.heads {
        p.text(b);
        p.y += after;
    }
    for (i, part) in parts.into_iter().enumerate() {
        if i > 0 {
            p.next();
        }
        p.exam(g.body, part, gap);
    }
}

/// Divides a question that is taller than a page. `first` and `full` are the heights available on the first and on
/// the following pages. The first part is empty when no line fits in `first`.
fn split(pieces: &[Piece], first: f32, full: f32, gap: f32) -> Vec<Vec<Piece>> {
    let mut parts: Vec<Vec<Piece>> = vec![Vec::new()];
    let mut room = first;
    let mut used = 0.0;
    for piece in pieces {
        let mut rest = piece.slice(piece.segment.rect[1], piece.segment.rect[3]);
        loop {
            let part = parts.last_mut().unwrap();
            let lead = if part.is_empty() { 0.0 } else { gap };
            let free = room - used - lead;
            if rest.height() <= free + 0.01 {
                used += lead + rest.height();
                part.push(rest);
                break;
            }
            // A page that is mostly full may end between two segments; otherwise look for a gap in this one.
            let cut = if used > 0.7 * room {
                None
            } else {
                find_cut(&rest, free)
            };
            if let Some((end, start)) = cut {
                part.push(rest.slice(rest.segment.rect[1], end));
                rest = rest.slice(start, rest.segment.rect[3]);
            } else if part.is_empty() && (parts.len() > 1 || pieces.is_empty()) {
                // A figure taller than a page: the only case where something is made smaller.
                let k = room / rest.height();
                rest.x +=
                    (rest.segment.rect[2] - rest.segment.rect[0]) * rest.scale * (1.0 - k) / 2.0;
                rest.scale *= k;
                parts.last_mut().unwrap().push(rest);
                used = room;
                break;
            }
            parts.push(Vec::new());
            room = full;
            used = 0.0;
        }
    }
    parts
}

/// The best white gap that ends the piece within `free` points: low on the page, and preferably a wide one, which
/// is where a sub-question ends. Returns the bottom of the upper part and the top of the lower part, in exam points.
fn find_cut(piece: &Piece, free: f32) -> Option<(f32, f32)> {
    /// Below this a gap may lie inside a formula: under a vector arrow or beside a fraction bar.
    const LINE_GAP: f32 = 4.5;
    const AIR: f32 = 2.0;
    let [_, top, _, bottom] = piece.segment.rect;
    let limit = top + free / piece.scale;
    piece
        .file
        .white_gaps(&piece.segment)
        .into_iter()
        .filter(|&(a, b)| {
            a > top + 1.0 && b < bottom - 1.0 && b - a >= LINE_GAP && a + AIR <= limit
        })
        .max_by(|p, q| {
            let score = |(a, b): (f32, f32)| {
                // Do not leave a single short line for the next page if it can be helped.
                let tail = if bottom - b < 20.0 { 40.0 } else { 0.0 };
                a + 6.0 * (b - a).min(24.0) - tail
            };
            score(*p).total_cmp(&score(*q))
        })
        .map(|(a, b)| (a + AIR, b - AIR))
}
