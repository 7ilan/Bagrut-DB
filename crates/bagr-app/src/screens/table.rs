//! The table of all exams and its filters. `table/words.rs` has the sentences, `table/walk.rs` the arrow keys,
//! `table/zoom.rs` every measure of the table.

mod walk;
mod words;
mod zoom;

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use bagr_core::catalog::{Catalog, ExamIx, Solved};
use bagr_core::labels::{Sitting as Season, difficulty, exam_label, short_code, units_label};
use bagr_core::search::{Facet, Filter, Match, YearFilter};
use bagr_core::table::{Cell, Table};
use slint::platform::Key;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::app::{App, Event};
use crate::words::{num, questions};
use crate::{CellLook, Choice, ExamCell, LevelStep, OwnExam, Paper, Pill, PillGroup, Sitting, Solution, TableSize, TableView, UnitBand};

/// The contents that are offered at first.
const COMMON: [&str; 10] = [
    "ellipse",
    "circle",
    "parabola",
    "locus",
    "pyramid",
    "plane-equation",
    "de-moivre",
    "function-investigation",
    "extremum",
    "area-integral",
];
const FIRST_TOPICS: usize = 7;
/// In the order of the buttons.
const SEASONS: [&[Season]; 4] = [&[Season::Winter], &[Season::SummerA], &[Season::SummerB], &Season::SPECIAL];

/// What the models show now. Models are changed row by row, so that only what differs is drawn again.
#[derive(Default)]
struct State {
    table: Table,
    /// The columns on show, as positions in `table.columns`, from the right.
    columns: Vec<usize>,
    /// One per row of `table`.
    cells: Vec<Rc<VecModel<ExamCell>>>,
    sittings: Rc<VecModel<Sitting>>,
    own: Rc<VecModel<OwnExam>>,
    bands: Rc<VecModel<UnitBand>>,
    papers: Rc<VecModel<Paper>>,
    pills: Vec<Rc<VecModel<Pill>>>,
    pill_groups: Rc<VecModel<PillGroup>>,
    topics: Rc<VecModel<Choice>>,
    codes: Rc<VecModel<SharedString>>,
    levels: Rc<VecModel<LevelStep>>,
    /// Contents and topics that at least one question has.
    used: BTreeSet<String>,
    /// The search that is on show, and where the table was before there was one.
    filter: Option<Filter>,
    place: f32,
    /// The cell of the keyboard: row and column of `table`.
    current: Option<(usize, usize)>,
    all_contents: bool,
    all_topics: bool,
}

thread_local!(static STATE: RefCell<State> = RefCell::default());

pub fn wire(app: &App) {
    let ui = app.ui();
    let view = ui.global::<TableView>();
    STATE.with_borrow(|s| {
        view.set_sittings(s.sittings.clone().into());
        view.set_own(s.own.clone().into());
        view.set_bands(s.bands.clone().into());
        view.set_papers(s.papers.clone().into());
        view.set_contents(s.pill_groups.clone().into());
        view.set_topics(s.topics.clone().into());
        view.set_codes(s.codes.clone().into());
        view.set_levels(s.levels.clone().into());
    });

    view.on_size(|width, papers, zoom, text| zoom::size(width, papers.max(1) as usize, zoom, text));
    let a = app.clone();
    view.on_resized(move || refit(&a));
    let a = app.clone();
    view.on_zoom_by(move |steps| zoom_by(&a, steps));
    let a = app.clone();
    view.on_zoom_fit(move || {
        let fitted = !a.settings().table_fit;
        a.edit_settings(|s| s.table_fit = fitted);
        refit(&a);
    });
    view.set_zoom(app.settings().table_zoom);
    refit(app);

    let a = app.clone();
    view.on_open(move |id, background| {
        let exam = a.library().catalog().exam_by_id(&id);
        if let Some(exam) = exam {
            STATE.with_borrow_mut(|s| s.current = place_of(&s.table, exam));
            show_current(&a, false);
            a.open_exam(exam, background);
        }
    });
    let a = app.clone();
    view.on_add_own(move || super::own::add(&a));
    let a = app.clone();
    view.on_clear(move || clear(&a));
    let a = app.clone();
    view.on_move(move |what| go(&a, &what));
    let a = app.clone();
    view.on_leave_search(move || a.ui().invoke_drop_focus());

    let a = app.clone();
    view.on_search(move |text| a.edit_filter(|f| f.text = text.into()));
    let a = app.clone();
    view.on_toggle_content(move |id| {
        a.edit_filter(|f| {
            flip(&mut f.contents, &id);
            // Several contents have to come together. Left alone when there are none, because it counts as a filter.
            f.contents_match = if f.contents.is_empty() { Match::Any } else { Match::All };
        })
    });
    let a = app.clone();
    view.on_toggle_topic(move |id| a.edit_filter(|f| flip(&mut f.topics, &id)));
    let a = app.clone();
    view.on_toggle_level(move |level| {
        a.edit_filter(|f| {
            let level = level as u8;
            if !f.levels.remove(&level) {
                f.levels.insert(level);
            }
        })
    });
    let a = app.clone();
    view.on_show_all_contents(move |all| {
        STATE.with_borrow_mut(|s| s.all_contents = all);
        refresh(&a);
    });
    let a = app.clone();
    view.on_show_all_topics(move |all| {
        STATE.with_borrow_mut(|s| s.all_topics = all);
        refresh(&a);
    });
    let a = app.clone();
    view.on_pick_unit(move |i| {
        let unit = usize::try_from(i - 1).ok().and_then(|i| units(&a.library()).get(i).copied());
        a.edit_filter(|f| {
            f.units = unit.into_iter().collect();
            f.codes.clear();
        });
    });
    let a = app.clone();
    view.on_pick_years(move |from, to| {
        let (first, last) = years(a.library().catalog());
        let end = |y: i32, open: u16| Some(y as u16).filter(|&y| y != open);
        let (from, to) = (end(from, first), end(to, last));
        a.edit_filter(|f| {
            f.years = if from.or(to).is_some() { YearFilter::Range { from, to } } else { YearFilter::All };
        });
    });
    let a = app.clone();
    view.on_pick_season(move |i| {
        let season = usize::try_from(i - 1).ok().and_then(|i| SEASONS.get(i).copied()).unwrap_or_default();
        a.edit_filter(|f| f.sittings = season.iter().copied().collect());
    });
    let a = app.clone();
    view.on_pick_code(move |i| {
        let codes = STATE.with_borrow(|s| offered_codes(&s.table, &a.filter()));
        let code = usize::try_from(i - 1).ok().and_then(|i| codes.get(i).cloned());
        a.edit_filter(|f| f.codes = code.into_iter().collect());
    });
    let a = app.clone();
    view.on_toggle_solution(move |on| a.edit_filter(|f| f.has_solution = on));
    let a = app.clone();
    view.on_toggle_doubtful(move |on| a.edit_filter(|f| f.needs_review = on));
}

pub fn on_event(app: &App, event: &Event) {
    match event {
        // The new archive and its results are in `App` already. `FilterChanged` follows and finds nothing to do.
        Event::Ready | Event::ArchiveChanged(_) => rebuild(app),
        Event::TagsChanged(_) => find_used(app),
        // Before the start is complete there is nothing to show.
        Event::FilterChanged if app.is_ready() => refresh(app),
        Event::DownloadsChanged => show_download(app),
        Event::TabActivated(tab) => crate::frame::set_table(*tab == crate::tabs::TABLE),
        _ => {}
    }
}

pub fn on_key(app: &App, text: &SharedString, ctrl: bool, _shift: bool, alt: bool) -> bool {
    let is = |k: Key| *text == SharedString::from(k);
    if ctrl && !alt {
        match crate::shortcuts::latin(text) {
            Some('+' | '=') => zoom_by(app, 1),
            Some('-') => zoom_by(app, -1),
            Some('0') => zoom_by(app, 0),
            _ => return false,
        }
        return true;
    }
    if ctrl || alt {
        return false;
    }
    if is(Key::Escape) {
        let active = STATE.with_borrow(|s| s.filter.as_ref().is_some_and(active));
        if active {
            clear(app);
        }
        return active;
    }
    // The first arrow only shows where the keyboard is.
    let arrow = [Key::LeftArrow, Key::RightArrow, Key::UpArrow, Key::DownArrow].into_iter().any(is);
    if arrow {
        go(app, "here");
    }
    arrow
}

fn view_of(view: &TableView) -> zoom::View {
    zoom::View {
        width: view.get_area_width(),
        height: view.get_area_height(),
        offset: view.get_offset(),
        from_right: view.get_from_right(),
    }
}

/// A function of its own, so that the settings are not borrowed while something changes them.
fn text_scale(app: &App) -> f32 {
    app.settings().text_scale()
}

fn size_now(view: &TableView, text: f32) -> TableSize {
    zoom::size(view.get_area_width(), view.get_papers().row_count(), view.get_zoom(), text)
}

/// Shows the table at another zoom; the point `at` of what is seen stays where it is.
fn show_zoom(app: &App, to: f32, at: (f32, f32)) {
    let ui = app.ui();
    let view = ui.global::<TableView>();
    let text = text_scale(app);
    let to = zoom::clamp(to, text);
    view.set_can_grow(to < zoom::clamp(f32::MAX, text));
    view.set_can_shrink(to > zoom::clamp(0.0, text));
    view.set_fitted(app.settings().table_fit);
    if to == view.get_zoom() {
        return;
    }
    let from = size_now(&view, text);
    view.set_zoom(to);
    let new = zoom::anchored(
        view_of(&view),
        view.get_papers().row_count(),
        view.get_rows() as usize,
        &from,
        &size_now(&view, text),
        at,
    );
    view.set_from_right(new.from_right);
    view.set_offset(new.offset);
}

/// A zoom that the user chose: from now on the table does not fit itself to the window.
fn choose_zoom(app: &App, to: f32, at: (f32, f32)) {
    let to = zoom::clamp(to, text_scale(app));
    let same = app.settings().table_zoom == to && !app.settings().table_fit;
    if !same {
        app.edit_settings(|s| (s.table_zoom, s.table_fit) = (to, false));
    }
    show_zoom(app, to, at);
}

/// With the buttons and the keys the beginning of what is seen stays: the right end and the top.
fn beginning(app: &App) -> (f32, f32) {
    (app.ui().global::<TableView>().get_area_width(), 0.0)
}

fn zoom_by(app: &App, steps: i32) {
    let now = app.ui().global::<TableView>().get_zoom();
    choose_zoom(app, zoom::step(now, text_scale(app), steps), beginning(app));
}

/// Ctrl and the wheel, or two fingers on a touchpad, at a point of the window.
pub fn wheel(app: &App, notches: f32, x: f32, y: f32) {
    let ui = app.ui();
    let view = ui.global::<TableView>();
    let at = (x - view.get_area_x(), y - view.get_area_y());
    let headings = 100.0 * text_scale(app) * view.get_zoom().max(1.0);
    let over = (0.0..view.get_area_width()).contains(&at.0) && (-headings..view.get_area_height()).contains(&at.1);
    if app.is_ready() && !view.get_empty() && over {
        choose_zoom(app, zoom::wheel(view.get_zoom(), text_scale(app), notches), at);
    }
}

/// For the harness: at a zoom, or fitted.
#[cfg(feature = "harness")]
pub fn set_zoom(app: &App, to: Option<f32>) {
    match to {
        Some(to) => choose_zoom(app, to, beginning(app)),
        None => {
            app.edit_settings(|s| s.table_fit = true);
            refit(app);
        }
    }
}

#[cfg(feature = "harness")]
pub fn describe_view(app: &App) -> String {
    let ui = app.ui();
    let view = ui.global::<TableView>();
    let size = size_now(&view, text_scale(app));
    format!("zoom {} fitted {} {:?} {size:?}", view.get_zoom(), view.get_fitted(), view_of(&view))
}

/// After a change of the window, the papers or the text size.
pub fn refit(app: &App) {
    let ui = app.ui();
    let view = ui.global::<TableView>();
    let (fit, chosen, text) = {
        let s = app.settings();
        (s.table_fit, s.table_zoom, s.text_scale())
    };
    let width = view.get_area_width();
    let to = if !fit {
        chosen
    } else if width > 0.0 {
        zoom::fit(width, view.get_papers().row_count().max(1), text)
    } else {
        view.get_zoom()
    };
    show_zoom(app, to, beginning(app));
}

fn nothing() -> Filter {
    Filter { hide_duplicates: false, ..Default::default() }
}

/// Whether the filter leaves anything out.
fn active(f: &Filter) -> bool {
    Filter { text: f.text.trim().to_owned(), ..f.clone() } != nothing()
}

/// Whether it asks something of the questions, and not only which exams to show.
fn about_questions(f: &Filter) -> bool {
    let exams_only = Filter {
        units: f.units.clone(),
        codes: f.codes.clone(),
        years: f.years.clone(),
        sittings: f.sittings.clone(),
        ..nothing()
    };
    Filter { text: f.text.trim().to_owned(), ..f.clone() } != exams_only
}

fn clear(app: &App) {
    app.edit_filter(|f| *f = nothing());
    // The button that was clicked is gone.
    app.ui().invoke_drop_focus();
}

fn flip(set: &mut BTreeSet<String>, id: &str) {
    if !set.remove(id) {
        set.insert(id.to_owned());
    }
}

fn units(lib: &bagr_core::library::Library) -> Vec<u8> {
    lib.catalog()
        .exams()
        .iter()
        .filter(|e| e.own.is_none())
        .map(|e| e.units)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .rev()
        .collect()
}

fn years(c: &Catalog) -> (u16, u16) {
    let all = || c.exams().iter().filter(|e| e.own.is_none()).map(|e| e.year);
    (all().min().unwrap_or_default(), all().max().unwrap_or_default())
}

fn offered_codes(table: &Table, f: &Filter) -> Vec<String> {
    let fits = |c: &&bagr_core::table::Column| f.units.is_empty() || f.units.contains(&c.units);
    table.columns.iter().filter(fits).map(|c| c.code.clone()).collect()
}

fn place_of(table: &Table, exam: ExamIx) -> Option<(usize, usize)> {
    let rows = table.rows.iter().enumerate();
    rows.filter_map(|(r, row)| Some((r, row.exams.iter().position(|e| *e == Some(exam))?))).next()
}

/// Changes only the rows that differ.
fn sync<T: Clone + PartialEq + 'static>(model: &VecModel<T>, new: Vec<T>) {
    if model.row_count() != new.len() {
        return model.set_vec(new);
    }
    for (i, value) in new.into_iter().enumerate() {
        if model.row_data(i).as_ref() != Some(&value) {
            model.set_row_data(i, value);
        }
    }
}

/// Makes the table anew from the archive: at the start, and whenever exams came or went while the program runs. `App` must
/// already have the new library and the results of the search in it. The search, the zoom, the exam with the keyboard and
/// what is seen of the table stay; only at the very top does a new sitting come into view.
pub fn rebuild(app: &App) {
    let ui = app.ui();
    let view = ui.global::<TableView>();
    let (old, before) = (view_of(&view), size_now(&view, text_scale(app)));
    let (current, had) = (view.get_current(), STATE.with_borrow(State::keys));
    begin(app);
    STATE.with_borrow_mut(|s| {
        s.current = app.library().catalog().exam_by_id(&current).and_then(|e| place_of(&s.table, e));
        // The place to go back to is one in the table without a search.
        s.place = kept(&had.all, &s.keys().all, s.place / before.row) * before.row;
    });
    refresh(app);

    let (now, after) = (STATE.with_borrow(State::keys), size_now(&view, text_scale(app)));
    let bottom = now.rows.len() as f32 * after.row + zoom::EDGE - old.height;
    let hidden = now.papers.len() as f32 * after.column + after.year + after.sitting + zoom::EDGE - old.width;
    let offset = kept(&had.rows, &now.rows, old.offset / before.row) * after.row;
    let from_right = kept(&had.papers, &now.papers, old.from_right / before.column) * after.column;
    view.set_offset(offset.min(bottom).max(0.0));
    view.set_from_right(from_right.min(hidden).max(0.0));
}

/// The rows and papers by name, because their numbers change with the archive.
#[derive(Default)]
struct Keys {
    /// All rows, and those on show.
    all: Vec<(u16, Season)>,
    rows: Vec<(u16, Season)>,
    papers: Vec<String>,
}

/// Where the place `at`, counted in rows or papers, is after some were added or taken away. The beginning stays the
/// beginning.
fn kept<K: PartialEq>(old: &[K], new: &[K], at: f32) -> f32 {
    let whole = at.max(0.0).floor();
    let found = old.get(whole as usize).and_then(|key| new.iter().position(|k| k == key));
    if at <= 0.0 { 0.0 } else { found.map_or(at, |i| i as f32 + at - whole) }
}

/// The years that the filter lets through. An end that the user did not move is open, so it follows the archive.
fn chosen_years(f: &Filter, (first, last): (u16, u16)) -> (u16, u16) {
    match f.years {
        YearFilter::Range { from, to } => (from.unwrap_or(first), to.unwrap_or(last)),
        _ => (first, last),
    }
}

/// Everything that depends on the archive only.
fn begin(app: &App) {
    find_used(app);
    let lib = app.library();
    let ui = app.ui();
    let view = ui.global::<TableView>();
    let (first, last) = years(lib.catalog());
    view.set_first_year(first.into());
    view.set_last_year(last.into());
    let all = SharedString::from("הכול");
    let names = units(&lib).into_iter().map(|u| u.to_string().into());
    let names: Vec<SharedString> = [all.clone()].into_iter().chain(names).collect();
    // New buttons would lose the keyboard, so only if there is something new.
    if !view.get_units().iter().eq(names.iter().cloned()) {
        view.set_unit_levels(ModelRc::new(VecModel::from_iter(units(&lib).into_iter().map(i32::from))));
        view.set_units(ModelRc::new(VecModel::from(names)));
    }
    if view.get_seasons().row_count() == 0 {
        let kinds = ["חורף", "קיץ", "קיץ ב׳", "מיוחד"].map(SharedString::from);
        view.set_seasons(ModelRc::new(VecModel::from_iter(std::iter::once(all).chain(kinds))));
    }
    STATE.with_borrow_mut(|s| {
        s.table = Table::new(lib.catalog());
        // The numbers of the columns mean something else now; without cells `show_columns` starts over.
        s.cells.clear();
    });
}

fn find_used(app: &App) {
    let found = app.library().search(&nothing()).facets;
    let used = found.topics.into_iter().chain(found.contents).filter(|f| f.questions > 0).map(|f| f.value).collect();
    STATE.with_borrow_mut(|s| s.used = used);
}

/// Brings everything on the screen up to date with the search.
fn refresh(app: &App) {
    let (lib, filter, results) = (app.library(), app.filter(), app.results());
    let c = lib.catalog();
    let ui = app.ui();
    let view = ui.global::<TableView>();
    let on = active(&filter);
    STATE.with_borrow_mut(|s| {
        let s = &mut *s;
        // A new answer is read from its beginning; without a search the table is where it was before.
        let was_on = s.filter.as_ref().is_some_and(active);
        if s.filter.as_ref() != Some(&*filter) {
            if on && !was_on {
                s.place = view.get_offset();
            }
            if on || was_on {
                view.set_offset(if on { 0.0 } else { s.place });
            }
            s.filter = Some(filter.clone());
        }

        s.show_columns(c, &filter);
        let cells = s.table.cells(&results);
        let fresh = s.show_rows(c, &cells, about_questions(&filter));
        if fresh {
            view.set_sweeps(view.get_sweeps() + 1);
        }
        let shown = s.sittings.iter().filter(|r| r.shown).count();
        view.set_rows(shown as i32);

        let count = |e: ExamIx| results.exams.iter().find(|h| h.exam == e).map(|h| h.matched);
        let of = |i: usize| ExamIx(i as u32);
        let own = c.exams().iter().enumerate().filter(|(_, e)| e.own.is_some());
        let rests: Vec<String> = app.own_exams().iter().filter(|o| o.kept).map(|o| o.id.clone()).collect();
        let own = own.filter_map(|(i, e)| {
            let matched = count(of(i)).filter(|&n| !on || n > 0);
            let n = if on { matched? as usize } else { c.question_count(of(i)) };
            Some(OwnExam {
                id: e.id.as_str().into(),
                name: match rests.contains(&e.id) {
                    true => format!("שאלות מתוך {}", exam_label(e)).into(),
                    false => exam_label(e).into(),
                },
                text: questions(n).into(),
                r#match: about_questions(&filter),
            })
        });
        sync(&s.own, own.collect());
        view.set_empty(shown == 0 && s.own.row_count() == 0);

        let hits = results.exams.iter().filter(|h| h.matched > 0);
        let (found, exams) = hits.fold((0, 0), |(q, e), h| (q + h.matched, e + 1));
        view.set_filtered(on);
        // What was looked for instead of a misspelled word is what the title says.
        let mut meant = filter.clone();
        if let Some(text) = &results.corrected {
            meant.text.clone_from(text);
        }
        view.set_title(
            if on { words::answer(&meant, &lib, found as usize, exams) } else { "כל הבגרויות".into() }.into(),
        );
        let hint = match &results.corrected {
            Some(_) => format!("לא מצאנו \"\u{2068}{}\u{2069}\"", filter.text.trim()),
            None if on => String::new(),
            None => "לוחצים על בגרות כדי לראות את השאלות שלה".into(),
        };
        view.set_hint(hint.into());

        s.show_contents(c, &filter, &results.facets);
        s.show_topics(c, &filter, &results.facets);
        view.set_all_contents(s.all_contents);
        view.set_all_topics(s.all_topics);
        view.set_more_topics(c.taxonomy().topics.iter().filter(|t| s.used.contains(&t.id)).count() > FIRST_TOPICS);

        let codes = offered_codes(&s.table, &filter);
        let count = |code: &String| results.facets.codes.iter().find(|f| f.value == *code).map_or(0, |f| f.questions);
        let name = |code: &String| format!("{} • {}", num(short_code(code)), questions(count(code) as usize)).into();
        let names = [SharedString::from("כל השאלונים")].into_iter().chain(codes.iter().map(name)).collect();
        sync(&s.codes, names);
        let at = |p: Option<usize>| p.map_or(0, |p| p as i32 + 1);
        view.set_code(at(codes.iter().position(|c| filter.codes.contains(c))));
        view.set_unit(at(units(&lib).iter().position(|u| filter.units.contains(u))));
        view.set_season(at(SEASONS.iter().position(|x| x.iter().any(|s| filter.sittings.contains(s)))));
        let (from, to) = chosen_years(&filter, years(c));
        view.set_from_year(from.into());
        view.set_to_year(to.into());
        view.set_search_text(filter.text.as_str().into());
        view.set_with_solution(filter.has_solution);
        view.set_solution_count(results.facets.has_solution.to_string().into());
        let step = |f: &Facet<u8>| LevelStep {
            level: f.value.into(),
            text: difficulty(f.value).into(),
            on: filter.levels.contains(&f.value),
            tip: format!("{}: {}", difficulty(f.value), questions(f.questions as usize)).into(),
        };
        sync(&s.levels, results.facets.levels.iter().map(step).collect());
        view.set_any_level(!filter.levels.is_empty());
        view.set_doubtful(filter.needs_review);
        view.set_doubtful_count(results.facets.needs_review.to_string().into());

        if s.current.is_some_and(|(row, column)| !s.is_shown(row, column)) {
            s.current = None;
        }
    });
    drop((lib, filter, results));
    refit(app);
    show_current(app, false);
    show_download(app);
}

impl State {
    fn keys(&self) -> Keys {
        let key = |r: &bagr_core::table::Row| (r.year, r.sitting);
        let shown = self.table.rows.iter().zip(self.sittings.iter()).filter(|(_, s)| s.shown);
        Keys {
            all: self.table.rows.iter().map(key).collect(),
            rows: shown.map(|(r, _)| key(r)).collect(),
            papers: self.papers.iter().map(|p| p.code.into()).collect(),
        }
    }

    fn show_columns(&mut self, c: &Catalog, f: &Filter) {
        let table = &self.table;
        let fits = |&i: &usize| {
            let col = &table.columns[i];
            (f.units.is_empty() || f.units.contains(&col.units)) && (f.codes.is_empty() || f.codes.contains(&col.code))
        };
        let columns: Vec<usize> = (0..table.columns.len()).filter(fits).collect();
        if columns == self.columns && !self.cells.is_empty() {
            return;
        }
        let mut bands: Vec<UnitBand> = Vec::new();
        for (at, &i) in columns.iter().enumerate() {
            let text: SharedString = words::units(table.columns[i].units).into();
            match bands.last_mut().filter(|b| b.text == text) {
                Some(b) => b.count += 1,
                None => bands.push(UnitBand { text, units: table.columns[i].units.into(), from: at as i32, count: 1 }),
            }
        }
        let paper = |&i: &usize| {
            let col = &table.columns[i];
            let years = || c.exams().iter().filter(|e| e.code == col.code).map(|e| e.year);
            let (from, to) = (years().min().unwrap_or_default(), years().max().unwrap_or_default());
            Paper {
                code: col.code.as_str().into(),
                units: col.units.into(),
                short: col.short.as_str().into(),
                years: words::span(from, to).into(),
                brief_years: words::brief_span(from, to).into(),
                tip: format!("שאלון {}, {}", num(&col.code), units_label(col.units)).into(),
            }
        };
        sync(&self.papers, columns.iter().map(paper).collect());
        sync(&self.bands, bands);
        self.columns = columns;
        // The cells stand elsewhere now, so all are made again.
        self.cells = table.rows.iter().map(|_| Rc::default()).collect();
        self.sittings.set_vec(Vec::new());
    }

    /// Returns whether some exam began to match.
    fn show_rows(&mut self, c: &Catalog, cells: &[Vec<Option<Cell>>], ask: bool) -> bool {
        let mut any_fresh = false;
        let mut rows = Vec::with_capacity(self.table.rows.len());
        let (mut place, mut last_year) = (0, None);
        for ((row, cells), model) in self.table.rows.iter().zip(cells).zip(&self.cells) {
            let mut shown = false;
            let new: Vec<ExamCell> = (self.columns.iter().enumerate())
                .filter_map(|(at, &column)| Some((at, cells[column]?)))
                .map(|(at, cell)| {
                    shown |= cell.listed;
                    let exam = c.exam(cell.exam);
                    let look = match (ask, cell.matched) {
                        (false, _) => CellLook::Plain,
                        (true, 0) => CellLook::Faded,
                        (true, _) => CellLook::Match,
                    };
                    let count = if look == CellLook::Match { cell.matched } else { cell.total };
                    // An exam that was not divided into questions has pages instead.
                    let pages = c.questions_of(cell.exam).next().is_some_and(|q| c.question(q).is_page());
                    let cell = if pages { Cell { total: 0, ..cell } } else { cell };
                    let text = if cell.total == 0 { "בגרות".into() } else { questions(count as usize) };
                    let short = if cell.total == 0 { "–".into() } else { count.to_string() };
                    let solution = match c.solved(cell.exam) {
                        Solved::No => Solution::None,
                        Solved::Partly => Solution::Part,
                        Solved::Fully => Solution::All,
                    };
                    let old = model.iter().find(|m| m.exam == exam.id.as_str());
                    let fresh = look == CellLook::Match && old.as_ref().is_some_and(|o| o.look != CellLook::Match);
                    any_fresh |= fresh;
                    let name = words::cell(&exam_label(exam), &exam.code, &text, look, solution);
                    ExamCell {
                        exam: exam.id.as_str().into(),
                        units: exam.units.into(),
                        column: at as i32,
                        text: text.into(),
                        short: short.into(),
                        name: name.into(),
                        solution,
                        look,
                        fresh,
                        downloading: old.as_ref().is_some_and(|o| o.downloading),
                        part: old.map_or(0.0, |o| o.part),
                    }
                })
                .collect();
            sync(model, new);
            let first = shown && last_year.replace(row.year) != Some(row.year);
            rows.push(Sitting {
                year: if first { row.year.to_string() } else { String::new() }.into(),
                season: if row.sitting.is_winter() { "חורף" } else { "קיץ" }.into(),
                second: row.sitting.moed().0.into(),
                brief: match row.sitting {
                    Season::Winter => "חורף",
                    Season::SummerA => "קיץ",
                    Season::SummerB => "קיץ ב׳",
                    // They have no room for more.
                    Season::WinterMissed => "נבצרים",
                    Season::WinterLate => "מאוחר",
                    Season::SummerSpecial => "קיץ מיוחד",
                }
                .into(),
                place,
                shown,
                cells: model.clone().into(),
            });
            if shown {
                place += 1;
            }
        }
        sync(&self.sittings, rows);
        any_fresh
    }

    fn show_contents(&mut self, c: &Catalog, f: &Filter, facets: &bagr_core::search::Facets) {
        let pill = |id: &str| {
            let count = facets.contents.iter().find(|x| x.value == id).map_or(0, |x| x.questions);
            let on = f.contents.contains(id);
            let tip = if on { "הסרה מהחיפוש".into() } else { questions(count as usize) };
            Pill { id: id.into(), text: c.content_label(id).into(), on, dim: count == 0, tip: tip.into() }
        };
        let used = |id: &str| self.used.contains(id) || f.contents.contains(id);
        let groups: Vec<(&str, Vec<Pill>)> = if self.all_contents {
            let tax = c.taxonomy();
            let of =
                |g: &str| tax.contents.iter().filter(|x| x.group == g && used(&x.id)).map(|x| pill(&x.id)).collect();
            tax.groups.iter().map(|g| (g.he.as_str(), of(&g.id))).filter(|(_, p): &(_, Vec<_>)| !p.is_empty()).collect()
        } else {
            let chosen = f.contents.iter().map(String::as_str).filter(|id| !COMMON.contains(id));
            vec![("", COMMON.into_iter().filter(|id| used(id)).chain(chosen).map(pill).collect())]
        };
        self.pills.resize_with(groups.len(), Rc::default);
        let mut rows = Vec::new();
        for ((title, pills), model) in groups.into_iter().zip(&self.pills) {
            sync(model, pills);
            rows.push(PillGroup { title: title.into(), pills: model.clone().into() });
        }
        sync(&self.pill_groups, rows);
    }

    fn show_topics(&self, c: &Catalog, f: &Filter, facets: &bagr_core::search::Facets) {
        let used = facets.topics.iter().filter(|t| self.used.contains(&t.value) || f.topics.contains(&t.value));
        let offered =
            used.enumerate().filter(|(i, t)| self.all_topics || *i < FIRST_TOPICS || f.topics.contains(&t.value));
        let choice = |t: &bagr_core::search::Facet<String>| Choice {
            id: t.value.as_str().into(),
            text: c.topic_label(&t.value).into(),
            count: t.questions.to_string().into(),
            on: f.topics.contains(&t.value),
            dim: t.questions == 0,
        };
        sync(&self.topics, offered.map(|(_, t)| choice(t)).collect());
    }

    fn is_shown(&self, row: usize, column: usize) -> bool {
        self.sittings.row_data(row).is_some_and(|r| r.shown)
            && self.columns.contains(&column)
            && self.table.rows[row].exams[column].is_some()
    }

    /// `top` is the first row that can be seen, where the walk begins without a current cell.
    fn walk(&self, what: &str, page: usize, top: usize) -> Option<(usize, usize)> {
        let rows: Vec<usize> =
            (0..self.table.rows.len()).filter(|&r| self.sittings.row_data(r).is_some_and(|r| r.shown)).collect();
        let grid: Vec<Vec<bool>> = (rows.iter())
            .map(|&r| self.columns.iter().map(|&c| self.table.rows[r].exams[c].is_some()).collect())
            .collect();
        let from = self
            .current
            .and_then(|(r, c)| Some((rows.iter().position(|&x| x == r)?, self.columns.iter().position(|&x| x == c)?)));
        let matching = |skip: usize| {
            let hit = |&r: &usize| self.cells[r].iter().find(|c| c.look == CellLook::Match).map(|c| c.column as usize);
            rows.iter().enumerate().skip(skip).find_map(|(at, r)| Some((at, hit(r)?)))
        };
        let to = match what {
            "match" => matching(0).or_else(|| walk::step(&grid, None, "here", page)),
            _ if from.is_none() => {
                let seen = top.min(rows.len().saturating_sub(1));
                matching(seen).or_else(|| walk::step(&grid, Some((seen, 0)), "home", page))
            }
            _ => walk::step(&grid, from, what, page),
        };
        to.map(|(r, c)| (rows[r], self.columns[c]))
    }
}

fn go(app: &App, what: &str) {
    let (page, top) = {
        let ui = app.ui();
        let view = ui.global::<TableView>();
        let row = size_now(&view, text_scale(app)).row;
        (view.get_page(), (view.get_offset() / row).ceil() as usize)
    };
    let found = STATE.with_borrow_mut(|s| {
        s.current = s.walk(what, page.max(1) as usize, top).or(s.current);
        s.current.is_some()
    });
    if found {
        show_current(app, true);
    }
}

/// Tells the table which cell has the keyboard; `focus` also goes there.
fn show_current(app: &App, focus: bool) {
    let ui = app.ui();
    let view = ui.global::<TableView>();
    STATE.with_borrow(|s| {
        let cell = s.current.and_then(|(row, column)| {
            let at = s.columns.iter().position(|&c| c == column)?;
            let exam = s.cells.get(row)?.iter().find(|c| c.column == at as i32)?.exam;
            Some((exam, at, s.sittings.row_data(row)?.place))
        });
        let (exam, at, place) = cell.unwrap_or_default();
        view.set_current(exam);
        view.set_current_column(at as i32);
        view.set_current_place(place);
    });
    if focus {
        view.set_moves(view.get_moves() + 1);
    }
}

fn show_download(app: &App) {
    let status = app.downloads().status();
    // The exam or its solution.
    let now = status.current.map(|(_, id)| id);
    STATE.with_borrow(|s| {
        for model in &s.cells {
            for (i, mut cell) in model.iter().enumerate() {
                let downloading = now.as_deref() == Some(cell.exam.as_str());
                let part = if downloading { status.part } else { 0.0 };
                if (cell.downloading, cell.part) != (downloading, part) {
                    (cell.downloading, cell.part) = (downloading, part);
                    model.set_row_data(i, cell);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use bagr_core::library::Library;

    fn shown(s: &State) -> Vec<Sitting> {
        s.sittings.iter().filter(|r| r.shown).collect()
    }

    /// Runs what `refresh` does to the table.
    fn search(s: &mut State, lib: &Library, f: &Filter) -> bool {
        let results = lib.search(f);
        s.show_columns(lib.catalog(), f);
        let cells = s.table.cells(&results);
        s.show_rows(lib.catalog(), &cells, about_questions(f))
    }

    #[test]
    fn the_ellipse_search() {
        let lib = Library::new(Catalog::embedded(), Default::default());
        let mut s = State { table: Table::new(lib.catalog()), ..Default::default() };
        assert!(!search(&mut s, &lib, &nothing()));
        let all = shown(&s);
        assert!(all.iter().flat_map(|r| r.cells.iter()).all(|c| c.look == CellLook::Plain));
        let labelled = all.iter().filter(|r| !r.year.is_empty()).count();
        assert_eq!(labelled, all.iter().filter(|r| r.place == 0).count() + labelled - 1, "one first row");

        let f = Filter { contents: ["ellipse".to_owned()].into(), contents_match: Match::All, ..nothing() };
        assert!(search(&mut s, &lib, &f), "the marker is drawn");
        let rows = shown(&s);
        assert!(!rows.is_empty() && rows.len() < all.len());
        for (i, r) in rows.iter().enumerate() {
            assert_eq!(r.place, i as i32);
            assert!(r.cells.iter().any(|c| c.look == CellLook::Match));
        }
        let faded = rows.iter().flat_map(|r| r.cells.iter().collect::<Vec<_>>()).find(|c| c.look == CellLook::Faded);
        assert!(faded.is_some_and(|c| c.text.contains("שאלות")), "no match keeps its label");
        assert!(!search(&mut s, &lib, &f), "nothing is new the second time");

        // A paper on its own.
        let f = Filter { codes: ["35007".to_owned()].into(), ..nothing() };
        search(&mut s, &lib, &f);
        assert_eq!(s.papers.row_count(), 1);
        assert!(
            shown(&s).iter().all(|r| r.cells.row_count() == 1 && r.cells.row_data(0).unwrap().look == CellLook::Plain)
        );
    }

    #[test]
    fn places_in_a_table_that_changed() {
        let rows = [(2026, Season::SummerA), (2026, Season::Winter), (2025, Season::SummerB)];
        let new = [&[(2027, Season::Winter)], &rows[..]].concat();
        assert_eq!(kept(&rows, &new, 0.0), 0.0, "at the top the new row is seen");
        assert_eq!(kept(&rows, &new, 1.25), 2.25);
        assert_eq!(kept(&new, &rows, 2.25), 1.25);
        assert_eq!((kept(&new, &rows, 0.5), kept(&rows, &new, 9.5)), (0.5, 9.5), "a row that is gone");
    }

    #[test]
    fn an_open_end_follows_the_archive() {
        let years = |from, to| Filter { years: YearFilter::Range { from, to }, ..nothing() };
        assert_eq!(chosen_years(&nothing(), (2003, 2027)), (2003, 2027));
        assert_eq!(chosen_years(&years(Some(2020), None), (2003, 2026)), (2020, 2026));
        assert_eq!(chosen_years(&years(Some(2020), None), (2003, 2027)), (2020, 2027));
        assert_eq!(chosen_years(&years(None, Some(2024)), (2003, 2027)), (2003, 2024), "chosen, so it stays");
    }

    #[test]
    fn what_counts_as_a_search() {
        assert!(!active(&nothing()) && !active(&Filter { text: "  ".into(), ..nothing() }));
        let years = Filter { years: YearFilter::Range { from: Some(2010), to: None }, ..nothing() };
        assert!(active(&years) && !about_questions(&years));
        assert!(about_questions(&Filter { has_solution: true, ..years }));
    }
}
