//! The pages: export after every change, pictures of the pages that are seen, and what lies where on them.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bagr_core::editor::item_uid;
use bagr_pdf::{Exported, Layout, Part};
use slint::{ComponentHandle, Model};

use super::{STATE, id_of, label_of, output, show_editor, show_summary, sync, text_of, with};
use crate::app::App;
use crate::pictures::{Subject, Ticket};
use crate::tabs::TEST;
use crate::{Spot, TestPage, TestView};

/// Between the pages, and above the first; as in ui/screens/my-test-page.slint.
const GAP: f32 = 20.0;
const ZOOMS: [f32; 9] = [0.5, 0.67, 0.8, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5];

#[derive(Default)]
pub struct Preview {
    exported: Option<Arc<Exported>>,
    /// Counts the exports.
    version: u64,
    /// The test changed since the last export began.
    stale: bool,
    running: bool,
    /// Scroll to this once it has a place.
    awaited: Option<Part>,
    /// Page width, scroll offset and height of the desk, in logical pixels.
    seen: (f32, f32, f32),
    /// Pictures asked for: the version and width, and the ticket until it is there.
    asked: HashMap<usize, (u64, u32, Option<Ticket>)>,
    changed_at: Option<Instant>,
    took: Option<Duration>,
}

/// From the last change to the moment when all pages in view were up to date.
#[cfg(feature = "harness")]
pub fn last_update() -> Option<Duration> {
    STATE.with_borrow(|s| s.preview.took)
}
/// So many of the next exports panic.
#[cfg(feature = "harness")]
pub static PANICS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
#[cfg(feature = "harness")]
pub fn maybe_panic() {
    use std::sync::atomic::Ordering::Relaxed;
    if PANICS.try_update(Relaxed, Relaxed, |n| n.checked_sub(1)).is_ok() {
        panic!("asked for by the script");
    }
}
#[cfg(feature = "harness")]
pub fn pages() -> usize {
    STATE.with_borrow(|s| s.preview.exported.as_ref().map_or(0, |e| e.page_count()))
}

fn on_layout<T>(f: impl FnOnce(&Layout) -> T) -> Option<T> {
    STATE.with_borrow(|s| s.preview.exported.as_ref().map(|e| f(&e.layout)))
}

pub fn place(part: Part) -> Option<(usize, [f32; 4])> {
    on_layout(|l| l.find(part).map(|(page, rect)| (page, text_rect(part, rect))))?
}

/// The line of text in its rectangle: the one of a line to fill in has room above it.
fn text_rect(part: Part, r: [f32; 4]) -> [f32; 4] {
    if matches!(part, Part::Field(_)) { [r[0], r[3] - 17.0, r[2], r[3] - 2.0] } else { r }
}

pub fn hit(page: usize, x: f32, y: f32) -> Option<Part> {
    // The space between a title and its question belongs to them.
    on_layout(|l| l.hit(page, x, y).or_else(|| l.hit(page, x, y + 7.0)))?
}

fn is_text(part: Part) -> bool {
    !matches!(part, Part::Question(_) | Part::Answer(_) | Part::AnswersTitle | Part::PageNumber | Part::MadeWith)
}

/// The texts that can be changed, from the first page to the last.
pub fn texts() -> Vec<Part> {
    let mut out = Vec::new();
    on_layout(|l| {
        for item in l.pages.iter().flat_map(|p| &p.items).filter(|i| is_text(i.part)) {
            if !out.contains(&item.part) {
                out.push(item.part);
            }
        }
    });
    out
}

pub fn changed(app: &App) {
    with(|s| s.preview.changed_at = Some(Instant::now()));
    refresh(app);
}

/// Makes the pages again if that is needed and somebody is looking.
pub fn refresh(app: &App) {
    with(|s| s.preview.stale = true);
    run(app);
}

fn run(app: &App) {
    let looking = app.is_ready() && app.tabs().active().id == TEST;
    // The headings of a real exam are worth looking at before there are questions.
    let shown = app.ui().global::<TestView>().get_question_count() > 0 || app.test().doc().template.is_some();
    let start = with(|s| {
        let p = &mut s.preview;
        let start = looking && shown && p.stale && !p.running;
        if start {
            (p.stale, p.running) = (false, true);
        }
        start
    });
    if !start {
        return;
    }
    let (sources, sheet, files) = (app.test_sources(), app.test().sheet().clone(), app.pdf_files());
    let work = move || {
        #[cfg(feature = "harness")]
        maybe_panic();
        bagr_pdf::export(&sheet, &sources, &files).map_err(|e| e.to_string())
    };
    app.spawn(work, |app, result| {
        with(|s| s.preview.running = false);
        match result.unwrap_or_else(|p| Err(p.into())) {
            Ok(e) => show(app, Arc::new(e)),
            Err(e) => output::cannot_show(app, &e),
        }
        run(app);
    });
}

fn show(app: &App, exported: Arc<Exported>) {
    let (pages, awaited) = with(|s| {
        s.preview.exported = Some(exported.clone());
        s.preview.version += 1;
        (s.pages.clone(), s.preview.awaited.take())
    });
    let rows = (0..exported.page_count()).map(|i| TestPage {
        // The old picture stays until the new one is there.
        picture: pages.row_data(i).map(|p| p.picture).unwrap_or_default(),
        drawn: pages.row_data(i).is_some_and(|p| p.drawn),
        spots: pages.row_data(i).map(|p| p.spots).unwrap_or_default(),
        ..Default::default()
    });
    sync(&pages, rows.collect());
    show_marks(app);
    show_summary(app);
    show_editor(app);
    draw(app);
    output::look(app);
    if let Some(part) = awaited {
        reveal_part(app, part);
    }
}

/// The outlines of the texts and of the selected question.
pub fn show_marks(app: &App) {
    let (exported, pages, selected) = with(|s| (s.preview.exported.clone(), s.pages.clone(), s.selected));
    let Some(exported) = exported else { return };
    let test = app.test();
    // A question of small ones is all of them.
    let whole = test.sheet().items.iter().find(|i| Some(item_uid(i)) == selected);
    let mut chosen_ones: Vec<u64> = selected.into_iter().collect();
    chosen_ones.extend(whole.iter().flat_map(|i| i.questions()).map(|q| q.0));
    let mut seen = Vec::new();
    for (i, page) in exported.layout.pages.iter().enumerate() {
        let Some(mut row) = pages.row_data(i) else { break };
        let mut spots = Vec::new();
        let mut chosen: Option<[f32; 4]> = None;
        for item in &page.items {
            let [_, y0, _, y1] = text_rect(item.part, item.rect);
            let [x0, x1] = item.ink;
            if let Part::Question(uid) | Part::QuestionTitle(uid) | Part::Note(uid) | Part::Answer(uid) = item.part
                && chosen_ones.contains(&uid)
            {
                let r = item.rect;
                let c = chosen.unwrap_or(r);
                chosen = Some([c[0].min(r[0]), c[1].min(r[1]), c[2].max(r[2]), c[3].max(r[3])]);
            }
            if is_text(item.part) && !seen.contains(&item.part) && text_of(test.sheet(), item.part).is_some() {
                seen.push(item.part);
                // An empty heading still needs a place to click.
                let (x0, x1) = if x1 - x0 < 20.0 { (item.rect[2] - 80.0, item.rect[2]) } else { (x0, x1) };
                spots.push(Spot {
                    id: id_of(item.part).into(),
                    label: label_of(item.part).into(),
                    x: x0,
                    y: y0,
                    w: x1 - x0,
                    h: y1 - y0,
                });
            }
        }
        let same = row.spots.iter().eq(spots.iter().cloned());
        let chosen = chosen.map_or_else(Spot::default, |[x0, y0, x1, y1]| Spot {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
            ..Default::default()
        });
        if !same || row.chosen != chosen {
            if !same {
                row.spots = slint::VecModel::from_slice(&spots);
            }
            row.chosen = chosen;
            pages.set_row_data(i, row);
        }
    }
    let absent = [Part::Title, Part::Subtitle, Part::Instructions].into_iter().filter(|&p| {
        let editing = STATE.with_borrow(|s| s.editing.as_ref().is_some_and(|e| e.part == p));
        !editing && text_of(test.sheet(), p).is_some_and(|t| t.trim().is_empty())
    });
    let absent: Vec<_> =
        absent.map(|p| Spot { id: id_of(p).into(), label: label_of(p).into(), ..Default::default() }).collect();
    app.ui().global::<TestView>().set_absent(slint::VecModel::from_slice(&absent));
}

pub fn seen(app: &App, width: f32, offset: f32, height: f32) {
    let zoomed = with(|s| {
        let old = std::mem::replace(&mut s.preview.seen, (width, offset, height));
        (old.0 != width && old.0 > 0.0).then_some(old)
    });
    if let Some((old_width, old_offset, _)) = zoomed {
        // Keep the middle of what was seen in the middle.
        let step = |w: f32| w * 841.89 / 595.276 + GAP;
        let middle = (old_offset + height / 2.0 - GAP) / step(old_width);
        let offset = (middle * step(width) + GAP - height / 2.0).max(0.0);
        with(|s| s.preview.seen.1 = offset);
        app.ui().global::<TestView>().set_offset(offset);
    }
    draw(app);
}

/// Asks for the pictures of the pages in view and of their neighbours.
fn draw(app: &App) {
    let (exported, version, (width, offset, height)) =
        with(|s| (s.preview.exported.clone(), s.preview.version, s.preview.seen));
    let Some(exported) = exported.filter(|_| width > 0.0) else { return };
    let physical = app.physical(width);
    let step = width * 841.89 / 595.276 + GAP;
    let first = ((offset - GAP) / step).floor().max(0.0) as usize;
    let last =
        (((offset + height - GAP) / step).floor().max(0.0) as usize).min(exported.page_count().saturating_sub(1));
    let near = first.saturating_sub(1)..=(last + 1).min(exported.page_count().saturating_sub(1));
    let forgotten = with(|s| {
        let far: Vec<usize> = (0..s.pages.row_count()).filter(|i| !near.contains(i)).collect();
        s.preview.asked.retain(|i, _| near.contains(i));
        far.into_iter().filter(|&i| s.pages.row_data(i).is_some_and(|p| p.drawn)).collect::<Vec<_>>()
    });
    let pages = with(|s| s.pages.clone());
    for i in forgotten {
        if let Some(row) = pages.row_data(i) {
            pages.set_row_data(i, TestPage { picture: Default::default(), drawn: false, ..row });
        }
    }
    // The newest request is served first: neighbours, then what is seen.
    let mut order: Vec<usize> = near.collect();
    order.sort_by_key(|i| (first..=last).contains(i));
    for i in order {
        if with(|s| s.preview.asked.get(&i).is_some_and(|a| (a.0, a.1) == (version, physical))) {
            continue;
        }
        let ticket = app.picture(Subject::TestPage(exported.clone(), i), physical, move |_, picture| {
            with(|s| {
                if let Some(a) = s.preview.asked.get_mut(&i) {
                    a.2 = None;
                }
            });
            let pages = with(|s| s.pages.clone());
            if let (Ok(p), Some(row)) = (picture, pages.row_data(i)) {
                pages.set_row_data(i, TestPage { picture: p.image, drawn: true, ..row });
            }
            measure();
        });
        with(|s| s.preview.asked.insert(i, (version, physical, Some(ticket))));
    }
}

fn measure() {
    with(|s| {
        let p = &mut s.preview;
        if !p.stale && !p.running && p.asked.values().all(|a| a.2.is_none()) {
            p.took = p.changed_at.take().map(|t| t.elapsed()).or(p.took);
        }
    });
}

/// `0` goes back to the width that fits.
pub fn zoom(app: &App, steps: i32) {
    let ui = app.ui();
    let view = ui.global::<TestView>();
    let now = view.get_zoom();
    let at = ZOOMS.iter().position(|&z| (z - now).abs() < 0.01).unwrap_or(3) as i32;
    view.set_zoom(if steps == 0 { 1.0 } else { ZOOMS[(at + steps).clamp(0, ZOOMS.len() as i32 - 1) as usize] });
}

pub fn turn_page(app: &App, down: bool) {
    let (_, offset, height) = with(|s| s.preview.seen);
    let by = if down { height - 60.0 } else { 60.0 - height };
    scroll_to(app, offset + by);
}

fn scroll_to(app: &App, offset: f32) {
    let ((width, _, height), pages) = with(|s| (s.preview.seen, s.pages.row_count()));
    let all = 2.0 * GAP + pages as f32 * (width * 841.89 / 595.276 + GAP);
    app.ui().global::<TestView>().set_offset(offset.clamp(0.0, (all - height).max(0.0)));
}

/// Scrolls to an item unless its heading is in view.
pub fn reveal(app: &App, uid: u64) {
    let part =
        [Part::QuestionTitle(uid), Part::Chapter(uid), Part::Question(uid)].into_iter().find(|&p| place(p).is_some());
    match part {
        // It will move if the pages are being made now.
        Some(p) if !with(|s| s.preview.running) => reveal_part(app, p),
        _ => with(|s| s.preview.awaited = part),
    }
}

/// Scrolls there when the pages that are being made now are done.
pub fn reveal_next(part: Part) {
    with(|s| s.preview.awaited = Some(part));
}

pub fn reveal_part(app: &App, part: Part) {
    let Some((page, [_, y0, _, y1])) = place(part) else { return };
    let (width, offset, height) = with(|s| s.preview.seen);
    let scale = width / 595.276;
    let top = GAP + page as f32 * (width * 841.89 / 595.276 + GAP) + y0 * scale;
    let bottom = top + (y1 - y0) * scale;
    if top < offset + 60.0 || bottom > offset + height - 80.0 {
        scroll_to(app, top - 90.0);
    }
}
