//! Which part of an official solution to show, and what to say above it.

use std::ops::RangeInclusive;

use bagr_core::catalog::{Catalog, ExamIx, QuestionIx, Small, Solution, SolutionKind};
use bagr_core::labels::{question_label, short_code};

use crate::words::num;

/// The answer to one question, drawn as one picture, or pages of the file, counted from 0. They never leave
/// `Solution::show_pages`.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub exam: ExamIx,
    /// The number of the question there, when it is about one question. Then only its answer is shown, not the page.
    pub number: Option<u32>,
    /// Which of the small questions of that question it is about.
    pub small: Option<Small>,
    pub from_twin: bool,
    pub kind: SolutionKind,
    pub pages: RangeInclusive<u32>,
    /// The last page that may be shown.
    pub last: u32,
    /// Height for a width of 1 of the first picture, before it is drawn.
    pub ratio: f32,
}

const A4: f32 = 1.414;

pub fn of_question(c: &Catalog, q: QuestionIx) -> Option<Plan> {
    let s = c.question_solution(q)?;
    let parts = s.solution.answer(s.number, s.small)?;
    let ratio = parts.iter().map(|p| (p.rect[3] - p.rect[1]) / (p.column[1] - p.column[0])).sum();
    let page = parts[0].page;
    let kind = s.solution.kind();
    Some(Plan {
        exam: s.exam,
        number: Some(s.number),
        small: s.small,
        from_twin: s.from_twin,
        kind,
        pages: page..=page,
        last: page,
        ratio,
    })
}

/// The whole file of the exam, or that of the twin paper if every question has its solution there.
pub fn of_exam(c: &Catalog, exam: ExamIx) -> Option<Plan> {
    let all = |from: ExamIx, s: &Solution, from_twin| {
        let pages = s.show_pages();
        Plan { exam: from, number: None, small: None, from_twin, kind: s.kind(), last: *pages.end(), pages, ratio: A4 }
    };
    if let Some(s) = c.exam_solution(exam) {
        return Some(all(exam, s, false));
    }
    let mut twins = c.questions_of(exam).map(|q| c.question_solution(q).map(|s| s.exam));
    let from = twins.next()??;
    twins.all(|t| t == Some(from)).then(|| c.exam_solution(from).map(|s| all(from, s, true)))?
}

impl Plan {
    fn full(&self) -> bool {
        self.kind == SolutionKind::Full
    }

    pub fn button(&self, shown: bool) -> String {
        let of = match (self.full(), self.number.is_some()) {
            (true, true) => "הפתרון",
            (true, false) => "הפתרון של כל הבגרות",
            (false, true) => "התשובה",
            (false, false) => "התשובות לכל הבגרות",
        };
        format!("{} {of}", if shown { "הסתרת" } else { "הצגת" })
    }

    pub fn heading(&self) -> String {
        match (self.full(), self.number) {
            (true, Some(n)) => format!("פתרון רשמי של משרד החינוך, {}", question_label(num(n), self.small)),
            (true, None) => "הפתרון הרשמי של משרד החינוך".into(),
            (false, Some(n)) => format!("תשובה סופית של משרד החינוך, {}", question_label(num(n), self.small)),
            (false, None) => "התשובות הסופיות של משרד החינוך".into(),
        }
    }

    /// Empty unless the file is that of the twin paper.
    pub fn twin_line(&self, c: &Catalog) -> String {
        if !self.from_twin {
            return String::new();
        }
        let code = num(short_code(&c.exam(self.exam).code));
        match self.number {
            Some(n) => format!("מתוך שאלון {code} של אותו מועד: שאלה {} שם זהה לשאלה הזאת.", num(n)),
            None => format!("מתוך שאלון {code} של אותו מועד, שבו מופיעות אותן שאלות."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pages_that_may_be_shown() {
        let c = Catalog::embedded();
        let mut plans = 0;
        for (i, exam) in c.exams().iter().enumerate() {
            let ix = ExamIx(i as u32);
            for p in c.questions_of(ix).filter_map(|q| of_question(&c, q)).chain(of_exam(&c, ix)) {
                let allowed = c.exam_solution(p.exam).unwrap().show_pages();
                assert!(p.pages.start() <= p.pages.end(), "{}", exam.id);
                assert!(allowed.contains(p.pages.start()) && allowed.contains(p.pages.end()), "{}", exam.id);
                assert_eq!(p.last, if p.number.is_some() { *p.pages.start() } else { *allowed.end() });
                assert_eq!(p.from_twin, p.exam != ix);
                assert_eq!(p.from_twin, !p.twin_line(&c).is_empty());
                plans += 1;
            }
        }
        assert!(plans > 200);
    }

    #[test]
    fn a_question_gets_its_own_answer_only() {
        let c = Catalog::embedded();
        let of = |id: &str| of_question(&c, c.question_by_id(id).unwrap());
        let p = of("35807-2013-6-q2").unwrap();
        assert_eq!((p.pages.clone(), p.last, p.button(false).as_str()), (3..=3, 3, "הצגת הפתרון"));
        // No two answers of a file overlap, and every one is smaller than the page.
        let mut seen = 0;
        for i in 0..c.exams().len() {
            let Some(s) = c.exam_solution(ExamIx(i as u32)) else { continue };
            let all: Vec<_> =
                s.start_pages().keys().flat_map(|&n| s.answer(n, None).unwrap().iter().map(move |p| (n, p))).collect();
            for (k, (n, a)) in all.iter().enumerate() {
                assert!(a.rect[3] - a.rect[1] < 800.0, "{} {n}", s.exam_id());
                for (m, b) in &all[k + 1..] {
                    let apart = a.page != b.page
                        || a.rect[2] <= b.rect[0]
                        || b.rect[2] <= a.rect[0]
                        || a.rect[3] <= b.rect[1]
                        || b.rect[3] <= a.rect[1];
                    assert!(apart, "{}: {n} and {m}", s.exam_id());
                }
            }
            seen += s.start_pages().len();
        }
        assert!(seen >= 220);
        // The versions of the exam that follow in this file are never reached.
        let p = of("35582-2022-6-q5").unwrap();
        assert_eq!((p.pages.clone(), p.last, p.button(true).as_str()), (2..=2, 2, "הסתרת התשובה"));
        let twin = of("35572-2022-6-q5").unwrap();
        assert!(twin.from_twin && twin.pages == p.pages && twin.exam == p.exam);
        assert!(of("35007-2004-6-q1").is_none());
    }

    #[test]
    fn whole_exam() {
        let c = Catalog::embedded();
        let of = |id: &str| of_exam(&c, c.exam_by_id(id).unwrap());
        assert!(!of("35572-2022-8").unwrap().from_twin);
        assert!(of("35572-2022-1").unwrap().from_twin);
        assert!(of("35007-2004-6").is_none());
    }
}
