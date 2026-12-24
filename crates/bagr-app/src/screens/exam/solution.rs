//! Which pages of an official solution to show, and what to say above them.

use std::ops::RangeInclusive;

use bagr_core::catalog::{Catalog, ExamIx, QuestionIx, Solution, SolutionKind};
use bagr_core::labels::short_code;

use crate::words::num;

/// Pages of one solution file, counted from 0. They never leave `Solution::show_pages`.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub exam: ExamIx,
    /// The number of the question there, when it is about one question.
    pub number: Option<u32>,
    pub from_twin: bool,
    pub kind: SolutionKind,
    pub pages: RangeInclusive<u32>,
    /// The last page that may be shown.
    pub last: u32,
}

/// From the page on which the solution of the question starts to where the next one starts on a later page. The rest is
/// one click away, because a solution may go on at the top of that page.
pub fn of_question(c: &Catalog, q: QuestionIx) -> Option<Plan> {
    let s = c.question_solution(q)?;
    let last = *s.solution.show_pages().end();
    let next = s.solution.start_pages().iter().filter(|&(n, page)| *n > s.number && *page > s.start_page);
    let end = next.map(|(_, page)| page - 1).min().unwrap_or(last).clamp(s.start_page, last);
    let kind = s.solution.kind();
    Some(Plan { exam: s.exam, number: Some(s.number), from_twin: s.from_twin, kind, pages: s.start_page..=end, last })
}

/// The whole file of the exam, or that of the twin paper if every question has its solution there.
pub fn of_exam(c: &Catalog, exam: ExamIx) -> Option<Plan> {
    let all = |from: ExamIx, s: &Solution, from_twin| {
        let pages = s.show_pages();
        Plan { exam: from, number: None, from_twin, kind: s.kind(), last: *pages.end(), pages }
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
            (true, Some(n)) => format!("פתרון רשמי של משרד החינוך, שאלה {}", num(n)),
            (true, None) => "הפתרון הרשמי של משרד החינוך".into(),
            (false, Some(n)) => format!("תשובה סופית של משרד החינוך, שאלה {}", num(n)),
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
                assert_eq!(p.last, *allowed.end());
                assert_eq!(p.from_twin, p.exam != ix);
                assert_eq!(p.from_twin, !p.twin_line(&c).is_empty());
                plans += 1;
            }
        }
        assert!(plans > 200);
    }

    #[test]
    fn starts_at_the_question() {
        let c = Catalog::embedded();
        let of = |id: &str| of_question(&c, c.question_by_id(id).unwrap());
        let p = of("35807-2013-6-q2").unwrap();
        assert_eq!((p.pages.clone(), p.last, p.button(false).as_str()), (3..=4, 10, "הצגת הפתרון"));
        assert_eq!(of("35807-2013-6-q5").unwrap().pages, 9..=10);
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
