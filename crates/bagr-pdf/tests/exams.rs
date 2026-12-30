//! Checks against real exams. The PDFs are not in git; without them these tests say so and pass.

use bagr_core::catalog::{Catalog, QuestionIx};
use bagr_core::geom::{Rect, Segment};
use bagr_core::sheet::{Item, Options, Scaling, Sheet, SmallPart};
use bagr_pdf::*;
use std::path::{Path, PathBuf};

fn pdf_dir() -> PathBuf {
    // A git worktree inside the project finds the files of the project.
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut all = here.ancestors().map(|d| d.join("data/pdf"));
    all.find(|d| d.is_dir())
        .unwrap_or(here.join("../../data/pdf"))
}

/// The real regions of `data/questions`, and `long`: two questions as one, taller than a page.
fn regions(id: &str) -> Option<QuestionSource> {
    if id == "long" {
        let mut q = regions(YEARS[1])?;
        q.segments.extend(regions("35007-2006-1-q2")?.segments);
        q.segments.extend_from_within(..);
        return Some(q);
    }
    let exam = id.rsplit_once("-q")?.0;
    let file = std::fs::read(pdf_dir().join(format!("../questions/{exam}.json"))).ok()?;
    let file: serde_json::Value = serde_json::from_slice(&file).ok()?;
    let q = file["questions"]
        .as_array()?
        .iter()
        .find(|q| q["id"] == id)?;
    Some(QuestionSource {
        pdf: pdf_dir().join(format!("{exam}.pdf")),
        segments: serde_json::from_value(q["segments"].clone()).ok()?,
        label: exam.into(),
    })
}

/// One question from each era.
const YEARS: [&str; 6] = [
    "35007-2004-6-q2",
    "35007-2006-1-q1",
    "35007-2010-6-q1",
    "35582-2016-6-q1",
    "35572-2023-6-q1",
    "35582-2025-6-q1",
];

fn have_exams() -> bool {
    let ok = YEARS.iter().all(|y| regions(y).unwrap().pdf.exists());
    if !ok {
        eprintln!("skipped: the exam PDFs are not in {}", pdf_dir().display());
    }
    ok
}

fn question(uid: u64, id: &str) -> Item {
    Item::Question {
        uid,
        question_id: id.into(),
        number: uid as u32,
        title: "וקטורים".into(),
    }
}

/// Questions and answers as the app finds them.
struct WithAnswers(Catalog);

impl WithAnswers {
    fn new() -> Option<Self> {
        (have_exams() && pdf_dir().join("../solutions").is_dir())
            .then(|| WithAnswers(Catalog::embedded()))
    }
}

impl Resolver for WithAnswers {
    fn resolve(&self, id: &str) -> Option<QuestionSource> {
        regions(id)
    }
    fn answer(&self, id: &str) -> AnswerSource {
        let c = &self.0;
        let Some(s) = c.question_solution(c.question_by_id(id).unwrap()) else {
            return AnswerSource::None;
        };
        AnswerSource::Here {
            pdf: pdf_dir().join(format!("../solutions/{}.pdf", c.exam(s.exam).id)),
            segments: s.solution.answer_without_number(s.number, s.small).unwrap(),
        }
    }
}

fn chapter(uid: u64) -> Item {
    Item::Chapter {
        uid,
        text: "פרק ראשון".into(),
    }
}

fn sheet(items: Vec<Item>) -> Sheet {
    Sheet {
        schema: 1,
        id: "t".into(),
        title: "מתכונת במתמטיקה".into(),
        subtitle: "5 יחידות לימוד".into(),
        // As bagr-core stores them: the colon is part of the label.
        fields: vec!["שם:".into(), "תאריך:".into()],
        instructions: "ענו על __שלוש__ מן השאלות 1–5 (לכל שאלה – {33 1/3} נקודות).".into(),
        rule: None,
        by_hand: true,
        points: Default::default(),
        items,
        closing: "בהצלחה!".into(),
        options: Options {
            show_source: false,
            page_numbers: false,
            question_per_page: false,
            margin_mm: 20.0,
            scaling: Scaling::FillWidth,
            answers: false,
            points: false,
            made_with: false,
        },
    }
}

fn lay(s: &Sheet) -> Layout {
    layout(s, &regions, &PdfStore::new(8))
}

fn parts(l: &Layout, part: Part) -> Vec<(usize, Rect)> {
    let on = |(n, p): (usize, &PageLayout)| -> Vec<_> {
        p.items
            .iter()
            .filter(|i| i.part == part)
            .map(|i| (n, i.rect))
            .collect()
    };
    l.pages.iter().enumerate().flat_map(on).collect()
}

fn dark(b: &Bitmap, x: u32, y: u32) -> bool {
    b.rgba[((y * b.width + x) * 4) as usize] < 160
}

/// Bounding box of the ink inside a part of the bitmap.
fn ink(b: &Bitmap, [x0, y0, x1, y1]: [u32; 4]) -> Option<[u32; 4]> {
    let mut r: Option<[u32; 4]> = None;
    for y in y0..y1.min(b.height) {
        for x in (x0..x1.min(b.width)).filter(|&x| dark(b, x, y)) {
            let [a, t, c, d] = r.unwrap_or([x, y, x, y]);
            r = Some([a.min(x), t.min(y), c.max(x), d.max(y)]);
        }
    }
    r
}

#[test]
fn layout_works_without_any_pdf() {
    let mut s = sheet(vec![chapter(1), question(2, "nowhere")]);
    let l = lay(&s);
    assert_eq!((l.pages.len(), &l.missing[..]), (1, &[2][..]));
    let order = [
        Part::Title,
        Part::Subtitle,
        Part::Field(0),
        Part::Instructions,
        Part::Chapter(1),
        Part::QuestionTitle(2),
    ];
    let tops: Vec<f32> = order.iter().map(|p| l.find(*p).unwrap().1[1]).collect();
    assert!(tops.is_sorted(), "{tops:?}");
    // The name is to the right of the date, on the same line.
    let (name, date) = (
        l.find(Part::Field(0)).unwrap().1,
        l.find(Part::Field(1)).unwrap().1,
    );
    assert!(name[0] > date[2] && name[1] == date[1]);
    let closing = l.find(Part::Closing).unwrap().1;
    assert!((closing[3] - (l.page_size.1 - 20.0 * 72.0 / 25.4)).abs() < 0.1);
    let title = l.find(Part::Title).unwrap().1;
    assert_eq!(l.hit(0, 300.0, title[1] + 2.0), Some(Part::Title));

    // An empty sheet, and very long text everywhere, still work.
    s.items.clear();
    s.fields = (0..9).map(|i| format!("שדה ארוך מספר {i}:")).collect();
    s.instructions = "מילים ועוד מילים ".repeat(1500);
    let long = lay(&s);
    assert!(long.pages.len() > 2);
    for p in &long.pages {
        assert!(
            p.items
                .iter()
                .all(|i| i.rect[3] <= long.page_size.1 && i.rect[0] >= 0.0)
        );
    }
}

#[test]
fn breaks_and_question_per_page() {
    let mut s = sheet(vec![
        question(1, "x"),
        chapter(2),
        Item::PageBreak { uid: 3 },
        question(4, "x"),
        Item::PageBreak { uid: 5 },
        Item::PageBreak { uid: 6 },
        question(7, "x"),
        Item::PageBreak { uid: 8 },
    ]);
    let l = lay(&s);
    let page = |l: &Layout, p| l.find(p).unwrap().0;
    // The heading goes with its question, and no page stays empty.
    assert_eq!(
        (
            page(&l, Part::Chapter(2)),
            page(&l, Part::QuestionTitle(4)),
            page(&l, Part::QuestionTitle(7))
        ),
        (1, 1, 2)
    );
    assert_eq!(l.pages.len(), 3);

    s.items.retain(|i| !matches!(i, Item::PageBreak { .. }));
    assert_eq!(lay(&s).pages.len(), 1);
    s.options.question_per_page = true;
    s.options.page_numbers = true;
    let l = lay(&s);
    assert_eq!(l.pages.len(), 3);
    assert_eq!(parts(&l, Part::PageNumber).len(), 3);
}

#[test]
fn questions_stay_whole_and_with_their_titles() {
    if !have_exams() {
        return;
    }
    let mut items = vec![chapter(100)];
    items.extend(YEARS.iter().enumerate().map(|(i, y)| question(i as u64, y)));
    items.insert(4, chapter(101));
    for show_source in [false, true] {
        let mut s = sheet(items.clone());
        s.options.show_source = show_source;
        let l = lay(&s);
        assert!(l.missing.is_empty());
        for uid in 0..6 {
            let body = parts(&l, Part::Question(uid));
            assert_eq!(body.len(), 1, "question {uid} was split");
            let title = l.find(Part::QuestionTitle(uid)).unwrap();
            assert_eq!(title.0, body[0].0);
            assert!(title.1[3] < body[0].1[1]);
            assert_eq!(
                parts(&l, Part::QuestionTitle(uid)).len(),
                1 + show_source as usize
            );
        }
        assert_eq!(
            l.find(Part::Chapter(100)).unwrap().0,
            l.find(Part::QuestionTitle(0)).unwrap().0
        );
        assert_eq!(
            l.find(Part::Chapter(101)).unwrap().0,
            l.find(Part::QuestionTitle(3)).unwrap().0
        );
        for p in &l.pages {
            // Nothing overlaps.
            let mut last = 0.0;
            for i in p.items.iter().filter(|i| i.part != Part::Field(1)) {
                assert!(i.rect[1] >= last - 0.1, "{:?} overlaps", i.part);
                last = i.rect[3];
            }
            assert!(last <= l.page_size.1 - 56.0);
        }
    }
}

#[test]
fn a_question_taller_than_a_page_breaks_between_lines() {
    if !have_exams() {
        return;
    }
    let store = PdfStore::new(8);
    // Segment boundaries, and one tall segment (a whole exam page) that has to be cut inside.
    let source = |id: &str| {
        if id != "tall" {
            return regions(id);
        }
        let mut q = regions(YEARS[1]).unwrap();
        q.segments = vec![Segment {
            page: 1,
            column: [46.0, 447.0],
            rect: [42.0, 105.0, 450.0, 670.0],
            ..Default::default()
        }];
        q.segments.push(q.segments[0].clone());
        Some(q)
    };
    for id in ["long", "tall"] {
        let out = export(
            &sheet(vec![question(1, YEARS[3]), question(2, id)]),
            &source,
            &store,
        )
        .unwrap();
        let body = parts(&out.layout, Part::Question(2));
        assert!(body.len() >= 2);
        assert_eq!(
            out.layout.find(Part::QuestionTitle(2)).unwrap().0,
            body[0].0
        );
        // If a line of text were cut, ink would touch the edge of a part.
        for (page, r) in body {
            assert!(r[3] <= out.layout.page_size.1 - 56.0);
            let bmp = out.render_page(page, 1190).unwrap();
            let k = 1190.0 / out.layout.page_size.0;
            let edge = |y: f32| {
                let y = (y * k) as u32;
                ink(&bmp, [0, y.saturating_sub(1), bmp.width, y + 2])
            };
            assert_eq!(
                (edge(r[1]), edge(r[3])),
                (None, None),
                "{id}: page {page} cuts a line"
            );
        }
    }
}

#[test]
fn export_shows_the_same_as_the_exam_at_full_width() {
    if !have_exams() {
        return;
    }
    let store = PdfStore::new(8);
    std::thread::scope(|scope| {
        for year in YEARS {
            let store = &store;
            scope.spawn(move || {
                let q = regions(year).unwrap();
                let file = store.open(&q.pdf).unwrap();
                let out = export(&sheet(vec![question(1, year)]), &regions, store).unwrap();
                let (page, rect) = out.layout.find(Part::Question(1)).unwrap();
                let width = 1600;
                let k = width as f32 / out.layout.page_size.0;
                let sheet = out.render_page(page, width).unwrap();

                // Full width: the column spans the text area exactly.
                let margin = 20.0 * 72.0 / 25.4;
                let column = ((out.layout.page_size.0 - 2.0 * margin) * k).round() as u32;
                let alone = render_question(&file, &q.segments, column);
                let area = rect.map(|v| (v * k).round() as u32);
                let on_sheet = ink(&sheet, area).unwrap();
                let single = ink(
                    &alone.bitmap,
                    [0, 0, alone.bitmap.width, alone.bitmap.height],
                )
                .unwrap();
                let size = |r: [u32; 4]| (r[2] - r[0], r[3] - r[1]);
                let (a, b) = (size(on_sheet), size(single));
                assert!(
                    a.0.abs_diff(b.0) <= 3 && a.1.abs_diff(b.1) <= 3,
                    "{year}: {a:?} {b:?}"
                );
                let x = (margin * k) as i32 + single[0] as i32 - alone.column_x as i32;
                assert!(
                    (on_sheet[0] as i32 - x).abs() <= 3,
                    "{year}: {} {x}",
                    on_sheet[0]
                );
            });
        }
    });
}

#[test]
fn a_wide_figure_stays_on_the_paper() {
    if !have_exams() {
        return;
    }
    let resolver = |id: &str| {
        let mut q = regions(YEARS[0])?;
        // As if the text column were much narrower than what is shown.
        q.segments[0].column = if id == "left" {
            [200.0, 447.0]
        } else {
            [45.0, 300.0]
        };
        Some(q)
    };
    let l = layout(
        &sheet(vec![question(1, "left"), question(2, "right")]),
        &resolver,
        &PdfStore::new(8),
    );
    for uid in [1, 2] {
        let (_, r) = l.find(Part::Question(uid)).unwrap();
        assert!(r[0] >= 14.0 && r[2] <= l.page_size.0 - 14.0, "{r:?}");
    }
}

#[test]
fn a_page_used_twice_is_embedded_once() {
    if !have_exams() {
        return;
    }
    let store = PdfStore::new(8);
    let size = |items| export(&sheet(items), &regions, &store).unwrap().pdf().len();
    let once = size(vec![question(1, YEARS[3])]);
    let twice = size(vec![question(1, YEARS[3]), question(2, YEARS[3])]);
    assert!(twice < once + 3000, "{once} {twice}");
}

#[test]
fn an_edit_draws_only_the_changed_page() {
    if !have_exams() {
        return;
    }
    let store = PdfStore::new(8);
    let cache = BitmapCache::new(64 << 20);
    let mut s = sheet(
        YEARS[..5]
            .iter()
            .enumerate()
            .map(|(i, y)| question(i as u64, y))
            .collect(),
    );
    let before = export(&s, &regions, &store).unwrap();
    let pages = |e: &Exported| {
        (0..e.page_count())
            .map(|p| cache.sheet_page(e, p, 900).unwrap())
            .collect::<Vec<_>>()
    };
    let old = pages(&before);
    let Item::Question { title, .. } = &mut s.items[4] else {
        unreachable!()
    };
    title.push_str(" ועוד");
    let after = export(&s, &regions, &store).unwrap();
    let (changed, _) = after.layout.find(Part::QuestionTitle(4)).unwrap();
    for (i, (a, b)) in old.iter().zip(pages(&after)).enumerate() {
        assert_eq!(std::sync::Arc::ptr_eq(a, &b), i != changed, "page {i}");
    }
}

/// Microsoft Print to PDF writes to a file we name, so no paper and no dialog are involved.
#[cfg(windows)]
#[test]
fn prints_to_microsoft_print_to_pdf() {
    if !have_exams() {
        return;
    }
    let out = export(
        &sheet(vec![question(1, YEARS[4]), question(2, YEARS[0])]),
        &regions,
        &PdfStore::new(8),
    )
    .unwrap();
    const NAME: &str = "Microsoft Print to PDF";
    let abilities = match print::abilities(NAME) {
        Ok(a) => a,
        Err(e) => return eprintln!("skipped: {e}"),
    };
    let choice = print::Choice {
        sides: print::Sides::One,
        gray: true,
        copies: 1,
    };
    let pages: Vec<usize> = (0..out.page_count()).collect();
    let job = print::PrintJob::new(NAME, &abilities, choice, &pages, None).unwrap();
    let path = std::env::temp_dir().join(format!("bagr-print-test-{}.pdf", std::process::id()));
    assert!(
        job.run(out.pdf(), "Bagrut DB test", Some(&path), &mut |_| true)
            .unwrap()
    );
    // The spooler finishes the file a moment later.
    let mut printed = None;
    for _ in 0..100 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        printed = PdfFile::open(&path)
            .ok()
            .filter(|f| f.page_count() == out.page_count());
        if printed.is_some() {
            break;
        }
    }
    let printed = printed.expect("no printed file");
    std::fs::remove_file(&path).ok();
    let (w, h) = printed.page_size(0).unwrap();
    assert!(
        (w - 595.0).abs() < 2.0 && (h - 842.0).abs() < 2.0,
        "not A4: {w} x {h}"
    );
    for page in 0..out.page_count() {
        let (a, b) = (
            out.render_page(page, 1000).unwrap(),
            printed.render_page(page, 1000).unwrap(),
        );
        let (a, b) = (
            ink(&a, [0, 0, 1000, 1414]).unwrap(),
            ink(&b, [0, 0, 1000, 1414]).unwrap(),
        );
        assert!(
            a.iter().zip(b).all(|(p, q)| p.abs_diff(q) <= 4),
            "{a:?} {b:?}"
        );
    }
}

#[test]
fn answers_start_a_page_of_their_own() {
    let mut s = sheet(vec![chapter(1), question(2, "x"), question(3, "x")]);
    s.options.page_numbers = true;
    assert_eq!(lay(&s).answers_from, None);
    s.options.answers = true;
    let l = lay(&s);
    assert_eq!((l.pages.len(), l.answers_from), (2, Some(1)));
    assert!(
        l.missing_answers.is_empty(),
        "an answer that does not exist is not missing"
    );
    assert_eq!(l.find(Part::Closing).unwrap().0, 0);
    assert_eq!(l.find(Part::AnswersTitle).unwrap().0, 1);
    // Beside each other, the first at the right.
    let (a, b) = (
        l.find(Part::Answer(2)).unwrap().1,
        l.find(Part::Answer(3)).unwrap().1,
    );
    assert!(a[0] > b[2] && a[1] == b[1], "{a:?} {b:?}");

    struct Lost;
    impl Resolver for Lost {
        fn resolve(&self, _: &str) -> Option<QuestionSource> {
            None
        }
        fn answer(&self, _: &str) -> AnswerSource {
            AnswerSource::Missing
        }
    }
    let l = layout(&s, &Lost, &PdfStore::new(1));
    assert_eq!(l.missing_answers, [2, 3]);
    s.items.clear();
    assert_eq!(lay(&s).answers_from, None);
}

#[test]
fn answers_are_whole_in_order_and_do_not_overlap() {
    let Some(source) = WithAnswers::new() else {
        return;
    };
    // Final answers of all years, worked solutions of 2013 and 2014, and questions without any.
    let ids = [
        "35582-2018-6-q1",
        "35581-2019-6-q3",
        "35007-2004-6-q2",
        "35582-2023-6-q2",
        "35582-2025-6-q4",
        "35571-2026-1-q2",
        "35382-2024-1-q5",
        "35482-2019-8-q3",
        "35807-2013-6-q2",
        "35803-2013-6-q3",
        "35371-2024-6-q1",
        "35182-2022-6-q3",
        "35801-2014-1-q2",
        "35582-2016-6-q1",
        "35471-2024-8-q8",
    ];
    for margin in [10.0, 20.0, 40.0] {
        for scaling in [Scaling::SameType, Scaling::FillWidth] {
            let items = ids.iter().enumerate().map(|(i, id)| question(i as u64, id));
            let mut s = sheet(items.collect());
            (s.options.answers, s.options.margin_mm, s.options.scaling) = (true, margin, scaling);
            let l = layout(&s, &source, &PdfStore::new(40));
            assert!(l.missing.is_empty() && l.missing_answers.is_empty());
            let from = l.answers_from.unwrap();
            let mm = 72.0 / 25.4;
            let mut before = (0, false, 0.0);
            for (page, p) in l.pages.iter().enumerate().skip(from) {
                for (i, a) in p.items.iter().enumerate() {
                    let r = a.rect;
                    assert!(
                        r[0] >= margin * mm - 1.0 && r[2] <= l.page_size.0 - margin * mm + 1.0,
                        "{a:?}"
                    );
                    assert!(r[3] <= l.page_size.1 - margin * mm + 1.0, "{a:?}");
                    for b in &p.items[..i] {
                        let q = b.rect;
                        let apart = r[0] >= q[2] - 0.6
                            || q[0] >= r[2] - 0.6
                            || r[1] >= q[3] - 0.1
                            || q[1] >= r[3] - 0.1;
                        assert!(apart, "page {page}: {a:?} over {b:?}");
                    }
                }
            }
            for i in 0..ids.len() as u64 {
                let (page, r) = l.find(Part::Answer(i)).unwrap();
                let place = (page, r[2] < l.page_size.0 / 2.0 + 1.0, r[1]);
                // Down the right column, then the left one; after two columns a wide answer goes on below.
                assert!(
                    place.0 > before.0 || place.1 >= before.1 || place.2 > before.2,
                    "{i}"
                );
                before = place;
            }
        }
    }
}

/// The pages of answers against the Ministry's files: the same ink, but for the number. A sample; all with `ALL=1`.
#[test]
fn answers_look_as_in_their_source() {
    let Some(source) = WithAnswers::new() else {
        return;
    };
    let c = &source.0;
    let all = (0..c.questions().len() as u32).map(QuestionIx);
    let ids: Vec<&str> = all
        .filter(|&q| c.question_solution(q).is_some())
        .map(|q| c.question(q).id.as_str())
        .collect();
    let step = if std::env::var_os("ALL").is_some() {
        1
    } else {
        37
    };
    let ids: Vec<&str> = ids.into_iter().step_by(step).collect();
    const PX: f32 = 3.0;
    let dark_in = |b: &Bitmap, r: Rect| -> f32 {
        let [x0, y0, x1, y1] = r.map(|v| (v * PX).round().max(0.0) as u32);
        let row = |y| (x0..x1.min(b.width)).map(move |x| (x, y));
        let light = |(x, y)| 255.0 - b.rgba[((y * b.width + x) * 4) as usize] as f32;
        (y0..y1.min(b.height)).flat_map(row).map(light).sum::<f32>() / 255.0
    };
    let check = |ids: &[&str]| {
        let store = PdfStore::new(60);
        let items = ids.iter().enumerate().map(|(i, id)| question(i as u64, id));
        let mut s = sheet(items.collect());
        s.options.answers = true;
        // The questions themselves are not needed here.
        struct Only<'a>(&'a WithAnswers);
        impl Resolver for Only<'_> {
            fn resolve(&self, _: &str) -> Option<QuestionSource> {
                None
            }
            fn answer(&self, id: &str) -> AnswerSource {
                self.0.answer(id)
            }
        }
        let out = export(&s, &Only(&source), &store).unwrap();
        assert!(out.layout.missing_answers.is_empty());
        let mut ink = vec![0.0; ids.len()];
        for page in out.layout.answers_from.unwrap()..out.page_count() {
            let bmp = out
                .render_page(page, (out.layout.page_size.0 * PX) as u32)
                .unwrap();
            let mut titles = std::collections::HashSet::new();
            for item in &out.layout.pages[page].items {
                let Part::Answer(uid) = item.part else {
                    continue;
                };
                // The heading comes first, on the page where the answer begins.
                let first = out.layout.find(item.part) == Some((page, item.rect));
                if !(first && titles.insert(uid)) {
                    let r = item.rect;
                    ink[uid as usize] +=
                        dark_in(&bmp, [r[0] - 0.5, r[1] - 0.3, r[2] + 0.5, r[3] + 0.3]);
                }
            }
        }
        for (id, ink) in ids.iter().zip(ink) {
            let AnswerSource::Here { pdf, segments } = source.answer(id) else {
                unreachable!()
            };
            let file = store.open(&pdf).unwrap();
            // At the size it has on the sheet, 482 of 480 to 525 points.
            let widest = ids.iter().flat_map(|id| match source.answer(id) {
                AnswerSource::Here { segments, .. } => segments,
                _ => Vec::new(),
            });
            let widest = widest
                .map(|s| s.column[1] - s.column[0])
                .fold(0.0, f32::max);
            let text = out.layout.page_size.0 - 2.0 * 20.0 * 72.0 / 25.4;
            let own = segments[0].column[1] - segments[0].column[0];
            let alone = render_question(&file, &segments, (text * PX * own / widest) as u32).bitmap;
            let whole = [0.0, 0.0, alone.width as f32 / PX, alone.height as f32 / PX];
            let wanted = dark_in(&alone, whole);
            assert!(
                (ink - wanted).abs() < 0.03 * wanted + 25.0,
                "{id}: {ink} instead of {wanted}"
            );
        }
    };
    std::thread::scope(|scope| {
        for part in ids.chunks(ids.len().div_ceil(3)) {
            scope.spawn(|| part.chunks(20).for_each(check));
        }
    });
}

#[test]
fn masks_are_cut_out() {
    if !have_exams() {
        return;
    }
    // Wide enough to take in the original question number, which two overlapping masks remove again.
    let mut q = regions(YEARS[1]).unwrap();
    q.segments[0].rect[2] = 450.0;
    let masked = |masks: Vec<Rect>| {
        let mut q = q.clone();
        q.segments[0].masks = masks;
        let out = export(
            &sheet(vec![question(1, "x")]),
            &|_: &str| Some(q.clone()),
            &PdfStore::new(1),
        )
        .unwrap();
        let (page, r) = out.layout.find(Part::Question(1)).unwrap();
        let k = 1600.0 / out.layout.page_size.0;
        let area = [r[0], r[1], r[2], r[3]].map(|v| (v * k) as u32);
        // The strip right of the text column, where only the number is.
        let strip = [area[2] - 60, area[1], area[2], area[3]];
        let bmp = out.render_page(page, 1600).unwrap();
        (
            ink(&bmp, strip).is_some(),
            ink(&bmp, [area[0], area[1], strip[0], area[3]]),
        )
    };
    let (number, text) = masked(vec![]);
    let (gone, same) = masked(vec![
        [430.0, 204.0, 452.0, 222.0],
        [432.0, 210.0, 450.0, 228.0],
    ]);
    assert_eq!((number, gone), (true, false));
    assert_eq!(text, same);
}

#[test]
fn same_type_uses_one_scale_and_the_right_edge() {
    if !have_exams() {
        return;
    }
    let ids = ["35007-2006-1-q1", "35807-2014-6-q2", "35582-2024-6-q1"];
    let mut s = sheet(
        ids.iter()
            .enumerate()
            .map(|(i, id)| question(i as u64, id))
            .collect(),
    );
    let store = PdfStore::new(8);
    // Scale of each question, from the height it takes.
    let scales = |s: &Sheet| -> Vec<f32> {
        let l = layout(s, &regions, &store);
        let of = |i: usize| {
            let r = l.find(Part::Question(i as u64)).unwrap().1;
            let seg = regions(ids[i]).unwrap().segments[0].rect;
            (r[3] - r[1]) / (seg[3] - seg[1])
        };
        (0..s.items.len()).map(of).collect()
    };
    let fill = scales(&s);
    assert!(fill[0] / fill[2] > 1.25, "{fill:?}");
    s.options.scaling = Scaling::SameType;
    let same = scales(&s);
    assert!(
        same.iter().all(|k| (k - fill[2]).abs() < 1e-3),
        "{same:?} {fill:?}"
    );

    // The narrow question ends at the right margin, where the wide one does, and leaves the left free.
    let out = export(&s, &regions, &store).unwrap();
    let k = 1600.0 / out.layout.page_size.0;
    let edges = |i: u64| {
        let (page, r) = out.layout.find(Part::Question(i)).unwrap();
        let bmp = out.render_page(page, 1600).unwrap();
        ink(&bmp, [0, (r[1] * k) as u32, 1600, (r[3] * k) as u32]).unwrap()
    };
    let (narrow, wide) = (edges(0), edges(2));
    assert!(narrow[2].abs_diff(wide[2]) <= 6, "{narrow:?} {wide:?}");
    // 374 of 487 points: about 300 pixels stay free beside the 151 of the margin.
    assert!(narrow[0] > 430, "{narrow:?}");

    // Alone, the two ways are the same.
    s.items.truncate(1);
    assert!((scales(&s)[0] - fill[0]).abs() < 1e-3);
}

fn small(uid: u64, ids: &[&str]) -> Item {
    let part = |(i, id): (usize, &&str)| SmallPart {
        uid: uid * 100 + i as u64,
        question_id: id.to_string(),
    };
    Item::Small {
        uid,
        number: 1,
        title: String::new(),
        choose: None,
        note: None,
        parts: ids.iter().enumerate().map(part).collect(),
    }
}

#[test]
fn small_questions_get_new_letters() {
    let Some(source) = WithAnswers::new() else {
        return;
    };
    // The last one of an exam comes first: its ד becomes א.
    let ids = [
        "35571-2026-8-q1-4",
        "35571-2024-1-q1-2",
        "35571-2025-6-q1-1",
        "35571-2023-6-q1-3",
    ];
    let mut s = sheet(vec![small(1, &ids), question(2, "35571-2026-8-q2")]);
    s.options.answers = true;
    let store = PdfStore::new(8);
    let out = export(&s, &source, &store).unwrap();
    let l = &out.layout;
    assert!(l.missing.is_empty() && l.missing_answers.is_empty());
    assert_eq!(
        parts(l, Part::QuestionTitle(1)).len(),
        1,
        "one title for all"
    );
    assert_eq!(parts(l, Part::Note(1)).len(), 1);
    let place = |uid| l.find(Part::Question(uid)).unwrap();
    let order: Vec<_> = (100..104).map(place).chain([place(2)]).collect();
    assert!(order.is_sorted_by(|a, b| (a.0, a.1[1]) < (b.0, b.1[1])));
    // At the right edge stands one letter, and it changes with the place in the test.
    let edge = |out: &Exported, uid: u64| {
        let (page, r) = out.layout.find(Part::Question(uid)).unwrap();
        let bitmap = out.render_page(page, 2381).unwrap();
        let k = 4.0;
        let [x0, y0, x1, y1] = [r[2] - 17.0, r[1], r[2] + 3.0, r[3]].map(|v| (v * k) as u32);
        ink(&bitmap, [x0, y0, x1, y1]).unwrap()
    };
    let first = edge(&out, 100);
    assert!(
        first[3] - first[1] < 45,
        "more than a letter at the edge: {first:?}"
    );
    let mut turned = s.clone();
    turned.items[0] = small(1, &[ids[1], ids[0], ids[2], ids[3]]);
    let turned = export(&turned, &source, &store).unwrap();
    let second = edge(&turned, 101);
    let height = |r: [u32; 4]| r[3] - r[1];
    assert!(
        height(first).abs_diff(height(second)) <= 2,
        "both letters stand on the line and have one height"
    );
    assert_ne!(
        first[2] - first[0],
        second[2] - second[0],
        "א is wider than ב"
    );
    // Every answer has its place on the last pages.
    let from = l.answers_from.unwrap();
    for uid in 100..104 {
        assert!(l.find(Part::Answer(uid)).unwrap().0 >= from);
    }

    // A figure of the question before reaches beside this one; no hair of it is left at the edge of the cut.
    let one = sheet(vec![small(1, &["35571-2022-1-q1-2"])]);
    let one = export(&one, &source, &store).unwrap();
    let (page, r) = one.layout.find(Part::Question(100)).unwrap();
    let bitmap = one.render_page(page, 2381).unwrap();
    let area = [r[0], r[1] - 2.0, r[0] + 120.0, r[1] + 3.0].map(|v| (v * 4.0) as u32);
    let mut faint = 0;
    for y in area[1]..area[3] {
        for x in area[0]..area[2] {
            faint += u32::from(bitmap.rgba[((y * bitmap.width + x) * 4) as usize] < 250);
        }
    }
    assert_eq!(faint, 0);

    // Twenty and more, and only small ones.
    let c = &source.0;
    let all: Vec<&str> = (c.questions().iter())
        .filter(|q| q.small.is_some())
        .map(|q| q.id.as_str())
        .collect();
    assert_eq!(all.len(), 64);
    let mut s = sheet(vec![small(1, &all[..25])]);
    s.options.answers = true;
    let l = layout(&s, &source, &store);
    let bodies = (100..125).map(|uid| parts(&l, Part::Question(uid)).len());
    assert!(bodies.clone().all(|n| n >= 1));
    // One that is lost says so under its letter.
    let mut s = sheet(vec![small(1, &["35571-2026-8-q1-4", "35571-1999-1-q1-1"])]);
    s.closing.clear();
    assert_eq!(lay(&s).missing, [101]);
}

#[test]
fn empty_chapters_points_and_the_line_at_the_foot() {
    let chapter = |uid| Item::Chapter {
        uid,
        text: format!("פרק {uid}"),
    };
    let mut s = sheet(vec![chapter(101), chapter(102), question(1, "35582-2024-8-q1"), chapter(103)]);
    let l = lay(&s);
    let printed = |n| !parts(&l, Part::Chapter(n)).is_empty();
    assert_eq!((printed(101), printed(102), printed(103)), (false, true, false));
    let title = parts(&l, Part::QuestionTitle(1))[0];
    s.options.points = true;
    s.options.made_with = true;
    s.options.page_numbers = true;
    let with = lay(&s);
    assert_eq!(parts(&with, Part::QuestionTitle(1))[0], title, "the points stand in the same line");
    assert_eq!(parts(&with, Part::MadeWith).len(), with.pages.len());
    s.items.clear();
    s.items.extend([chapter(101), chapter(102)]);
    assert_eq!(parts(&lay(&s), Part::Chapter(101)).len(), 1, "nothing but chapters: all of them");
}
