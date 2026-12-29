//! Against the real files, which are not in git: every test here passes at once when they are not on this computer.
//! `examples/compare.rs` prints the whole comparison.

use std::path::{Path, PathBuf};

use bagr_core::data::{Taxonomy, load_dir};
use bagr_cut::{CutError, answers, cut};

fn files() -> Option<PathBuf> {
    let found = match std::env::var_os("BAGRUT_DB_DATA") {
        Some(d) => PathBuf::from(d),
        None => {
            let here = Path::new(env!("CARGO_MANIFEST_DIR"));
            here.ancestors().map(|p| p.join("data")).find(|p| p.join("pdf").is_dir())?
        }
    };
    found.join("pdf").is_dir().then_some(found)
}

#[test]
fn cuts_match_the_checked_ones() {
    let Some(files) = files() else { return };
    let data = load_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")).unwrap();
    // One paper of each kind and layout.
    for id in ["35572-2026-6", "35571-2025-8", "35481-2021-6", "35472-2024-6", "35382-2026-1", "35372-2026-8"] {
        let truth = data.questions.iter().find(|q| q.exam_id == id).unwrap();
        let pdf = std::fs::read(files.join(format!("pdf/{id}.pdf"))).unwrap();
        let mine = cut(&pdf, id, &data.taxonomy).unwrap();
        assert_eq!(format!("{}-{}-{}", mine.code.unwrap(), mine.year.unwrap(), mine.month.unwrap()), id);
        assert_eq!(mine.tags.questions.len(), truth.questions.len());
        assert_eq!(mine.questions.questions.len(), truth.questions.len(), "{id}");
        for (m, t) in mine.questions.questions.iter().zip(&truth.questions) {
            assert_eq!((m.chapter, &m.chapter_title, &m.points), (t.chapter, &t.chapter_title, &t.points), "{}", t.id);
            assert_eq!(m.segments.len(), t.segments.len(), "{}", t.id);
            for (a, b) in m.segments.iter().zip(&t.segments) {
                assert!(a.page == b.page && a.rect.iter().zip(&b.rect).all(|(a, b)| (a - b).abs() < 1.0), "{}", t.id);
            }
        }
    }
}

#[test]
fn answers_match_the_checked_ones() {
    let Some(files) = files() else { return };
    let data = load_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")).unwrap();
    for id in ["35572-2026-1", "35372-2026-8", "35481-2025-6"] {
        let Some(truth) = data.solutions.solutions.iter().find(|s| s.exam_id == id) else { continue };
        let questions = data.questions.iter().find(|q| q.exam_id == id).unwrap();
        let mine = answers(&std::fs::read(files.join(format!("solutions/{id}.pdf"))).unwrap(), questions).unwrap();
        assert_eq!((mine.show_pages, &mine.questions), (truth.show_pages, &truth.questions));
        for (n, parts) in &truth.parts {
            let near = |(a, b): (&bagr_core::geom::Segment, &bagr_core::geom::Segment)| {
                a.page == b.page && a.rect.iter().zip(&b.rect).all(|(a, b)| (a - b).abs() < 1.0)
            };
            assert!(mine.parts[n].len() == parts.len() && mine.parts[n].iter().zip(parts).all(near), "{id} {n}");
        }
    }
}

#[test]
fn broken_files_are_refused_or_survived() {
    let none = Taxonomy::default();
    assert!(matches!(cut(b"", "x", &none), Err(CutError::Pdf(_))));
    assert!(cut("no pdf at all, only words".as_bytes(), "א", &none).is_err());
    let Some(files) = files() else { return };
    let mut pdf = std::fs::read(files.join("pdf/35572-2026-6.pdf")).unwrap();
    // Cut short, and with bytes changed all over the file: any result will do, but it must come back.
    for part in [3, 2] {
        let _ = cut(&pdf[..pdf.len() / part], "35572-2027-1", &none);
    }
    for seed in 1..=6usize {
        for i in (seed * 97..pdf.len()).step_by(20_011 / seed) {
            pdf[i] ^= (seed * 31) as u8;
        }
        let _ = cut(&pdf, "35572-2027-1", &none);
    }
}
