//! The sentences of the table.

use bagr_core::labels::{difficulty, Sitting, short_code};
use bagr_core::library::Library;
use bagr_core::search::{Filter, YearFilter};

use crate::{CellLook, Solution};
use crate::words::{exams, num, questions};

/// `3 יחידות`
pub fn units(n: u8) -> String {
    if n == 1 { "יחידה אחת".into() } else { format!("{} יחידות", num(n)) }
}

/// `2004–2013`, or one year.
pub fn span(from: u16, to: u16) -> String {
    if from == to { num(from) } else { num(format!("{from}–{to}")) }
}

/// `04–13`, where there is little room.
pub fn brief_span(from: u16, to: u16) -> String {
    let short = |y: u16| format!("{:02}", y % 100);
    if from == to { num(from) } else { num(format!("{}–{}", short(from), short(to))) }
}

/// What a screen reader says for a cell.
pub fn cell(label: &str, code: &str, count: &str, look: CellLook, solution: Solution) -> String {
    let solution = match solution {
        Solution::None => "",
        Solution::Part => ", יש פתרון לחלק מהשאלות",
        Solution::All => ", יש פתרון",
    };
    let found = match look {
        CellLook::Match => format!("נמצאו: {count}"),
        CellLook::Faded => format!("{count}, אף אחת לא מתאימה לחיפוש"),
        CellLook::Plain => count.into(),
    };
    format!("{label}, שאלון {}, {found}{solution}", num(short_code(code)))
}

/// `אליפסה: 39 שאלות ב־37 בגרויות`
pub fn answer(f: &Filter, lib: &Library, found: usize, in_exams: usize) -> String {
    let what = describe(f, lib);
    if found == 0 {
        return format!("{what}: לא נמצאו שאלות");
    }
    // The maqaf joins only to a digit.
    let place = if in_exams == 1 { format!("ב{}", exams(1)) } else { format!("ב־{}", exams(in_exams)) };
    format!("{what}: {} {place}", questions(found))
}

/// Everything that was asked for.
fn describe(f: &Filter, lib: &Library) -> String {
    let c = lib.catalog();
    let mut parts = Vec::new();
    if !f.contents.is_empty() {
        parts.push(f.contents.iter().map(|x| c.content_label(x)).collect::<Vec<_>>().join(" + "));
    }
    if !f.topics.is_empty() {
        parts.push(f.topics.iter().map(|x| c.topic_label(x)).collect::<Vec<_>>().join(" או "));
    }
    if !f.levels.is_empty() {
        let names: Vec<_> = f.levels.iter().map(|&l| difficulty(l)).collect();
        parts.push(format!("רמת קושי {}", names.join(" או ")));
    }
    let text = f.text.trim();
    if !text.is_empty() {
        // Isolated with its own direction, because it can be anything.
        parts.push(format!("\"\u{2068}{text}\u{2069}\""));
    }
    if f.needs_review {
        parts.push("תיוג לא ודאי".into());
    }
    if f.has_solution {
        parts.push("עם פתרון רשמי".into());
    }
    parts.extend(f.codes.iter().map(|x| format!("שאלון {}", num(short_code(x)))));
    parts.extend(f.units.iter().map(|&u| units(u)));
    if f.sittings.iter().eq(&Sitting::SPECIAL) {
        parts.push("מועדים מיוחדים".into());
    } else {
        let season = |s: &Sitting| if s.is_winter() { "חורף" } else { "קיץ" };
        parts.extend(f.sittings.iter().map(|s| format!("{} {}", season(s), s.moed().0).trim_end().to_owned()));
    }
    match f.years {
        YearFilter::Range { from: Some(a), to: Some(b) } => parts.push(span(a, b)),
        YearFilter::Range { from: Some(a), to: None } => parts.push(format!("משנת {}", num(a))),
        YearFilter::Range { from: None, to: Some(b) } => parts.push(format!("עד שנת {}", num(b))),
        _ => {}
    }
    parts.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use bagr_core::catalog::Catalog;

    #[test]
    fn answers() {
        let lib = Library::new(Catalog::embedded(), Default::default());
        let plain = |s: String| s.replace(['\u{2066}', '\u{2068}', '\u{2069}'], "");
        let f = Filter { contents: ["ellipse".to_owned()].into(), ..Default::default() };
        assert_eq!(plain(answer(&f, &lib, 39, 37)), "אליפסה: 39 שאלות ב־37 בגרויות");
        assert_eq!(plain(answer(&f, &lib, 1, 1)), "אליפסה: שאלה אחת בבגרות אחת");
        assert_eq!(plain(answer(&f, &lib, 0, 0)), "אליפסה: לא נמצאו שאלות");
        let f = Filter {
            text: " sin ".into(),
            years: YearFilter::Range { from: Some(2010), to: None },
            codes: ["35007".to_owned()].into(),
            ..f
        };
        assert_eq!(plain(answer(&f, &lib, 2, 1)), "אליפסה, \"sin\", שאלון 007, משנת 2010: 2 שאלות בבגרות אחת");
        assert_eq!((plain(brief_span(2004, 2013)), plain(brief_span(2020, 2020))), ("04–13".into(), "2020".into()));
        assert_eq!((plain(span(2004, 2013)), plain(span(2020, 2020))), ("2004–2013".into(), "2020".into()));
    }
}
