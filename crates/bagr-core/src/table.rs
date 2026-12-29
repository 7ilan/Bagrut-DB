//! The main screen: one row per sitting, one column per paper.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use crate::catalog::{Catalog, ExamIx};
use crate::labels::{Sitting, short_code, sitting_label};
use crate::search::SearchResults;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    /// `35572`
    pub code: String,
    /// `572`
    pub short: String,
    pub units: u8,
    /// 1 = first paper, 2 = second.
    pub paper: u8,
}

/// Neighbouring columns with the same number of units, for a heading above them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitGroup {
    pub units: u8,
    pub columns: Range<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub year: u16,
    pub sitting: Sitting,
    /// `קיץ 2023, מועד ב`
    pub label: String,
    /// One per column; `None` = there is no such exam.
    pub exams: Vec<Option<ExamIx>>,
}

/// An exam in the table as the current search sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub exam: ExamIx,
    /// Whether the exam is among the results. An exam without question data can be, with nothing matched.
    pub listed: bool,
    pub matched: u32,
    pub total: u32,
}

/// Depends on the catalog only: build it once, then call [`Table::cells`] after each search.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Table {
    /// Units descending, then the most recently introduced paper first.
    pub columns: Vec<Column>,
    pub groups: Vec<UnitGroup>,
    /// Newest first.
    pub rows: Vec<Row>,
    totals: Vec<u32>,
}

impl Table {
    pub fn new(c: &Catalog) -> Table {
        let ixs = || (0..c.exams().len() as u32).map(ExamIx);
        let listed = || ixs().filter(|&ix| c.is_listed(ix) && c.exam(ix).own.is_none());

        // Exams run newest first, so the last one seen of a paper is its first sitting.
        let mut first_sitting = BTreeMap::new();
        for ix in listed() {
            let e = c.exam(ix);
            first_sitting.insert(e.code.as_str(), (e, (e.year, e.month)));
        }
        let mut papers: Vec<_> = first_sitting.into_values().collect();
        papers.sort_by(|(a, first_a), (b, first_b)| {
            b.units.cmp(&a.units).then(first_b.cmp(first_a)).then_with(|| a.code.cmp(&b.code))
        });
        let columns: Vec<Column> = papers
            .iter()
            .map(|(e, _)| Column {
                code: e.code.clone(),
                short: short_code(&e.code).to_owned(),
                units: e.units,
                paper: e.paper,
            })
            .collect();
        let mut groups: Vec<UnitGroup> = Vec::new();
        for (i, column) in columns.iter().enumerate() {
            match groups.last_mut().filter(|g| g.units == column.units) {
                Some(g) => g.columns.end = i + 1,
                None => groups.push(UnitGroup { units: column.units, columns: i..i + 1 }),
            }
        }

        let sittings: BTreeSet<_> = listed().map(|ix| (c.exam(ix).year, Sitting::of(c.exam(ix)))).collect();
        let mut rows: Vec<Row> = sittings
            .into_iter()
            .rev()
            .map(|(year, sitting)| Row {
                year,
                sitting,
                label: sitting_label(year, sitting),
                exams: vec![None; columns.len()],
            })
            .collect();
        for ix in listed() {
            let e = c.exam(ix);
            let row = rows.iter_mut().find(|r| (r.year, r.sitting) == (e.year, Sitting::of(e)));
            let column = columns.iter().position(|col| col.code == e.code);
            if let (Some(row), Some(column)) = (row, column) {
                row.exams[column] = Some(ix);
            }
        }
        let totals = ixs().map(|ix| c.question_count(ix) as u32).collect();
        Table { columns, groups, rows, totals }
    }

    /// The cells of every row, in the order of `rows` and `columns`.
    pub fn cells(&self, results: &SearchResults) -> Vec<Vec<Option<Cell>>> {
        let mut hits = vec![None; self.totals.len()];
        for h in &results.exams {
            hits[h.exam.0 as usize] = Some(h.matched);
        }
        let cell = |exam: ExamIx| {
            let hit = hits[exam.0 as usize];
            let total = self.totals[exam.0 as usize];
            Cell { exam, listed: hit.is_some(), matched: hit.unwrap_or(0), total }
        };
        self.rows.iter().map(|r| r.exams.iter().map(|e| e.map(cell)).collect()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Library;
    use crate::search::Filter;
    use crate::testutil::*;

    #[test]
    fn layout() {
        let mut b = small_bundle();
        let mut four = exam("35482", 2023, 6);
        four.units = 4;
        let mut wrong = exam("35007", 1999, 1);
        wrong.problem = Some("not maths".into());
        b.manifest.exams.extend([four, wrong, exam("35581", 2023, 6)]);
        let c = Catalog::new(b);
        let t = Table::new(&c);
        let short: Vec<_> = t.columns.iter().map(|c| c.short.as_str()).collect();
        assert_eq!(short, ["572", "581", "582", "007", "482"]);
        assert_eq!(t.groups, [UnitGroup { units: 5, columns: 0..4 }, UnitGroup { units: 4, columns: 4..5 }]);
        let rows: Vec<_> = t.rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(rows, ["קיץ 2023, מועד ב", "קיץ 2023", "חורף 2006", "חורף 2005"]);
        let ids = |r: &Row| r.exams.iter().map(|e| e.map(|e| c.exam(e).id.clone())).collect::<Vec<_>>();
        let some = |s: &str| Some(s.to_owned());
        assert_eq!(ids(&t.rows[0]), [some("35572-2023-8"), None, some("35582-2023-8"), None, None]);
        assert_eq!(ids(&t.rows[2]), [None, None, None, some("35007-2006-1"), None]);
    }

    #[test]
    fn counts_follow_the_search() {
        let l = Library::new(Catalog::new(small_bundle()), Default::default());
        let t = Table::new(l.catalog());
        let cells = |f: Filter| -> Vec<_> {
            let rows = t.cells(&l.search(&f));
            rows.into_iter().flatten().flatten().map(|c| (c.listed, c.matched, c.total)).collect()
        };
        assert_eq!(cells(Filter::default()), [(true, 1, 1), (true, 2, 2), (true, 1, 1), (true, 2, 2), (true, 0, 0)]);
        // The hidden twin still counts in its own exam.
        let ellipse = Filter { contents: ["ellipse".to_owned()].into(), ..Default::default() };
        assert_eq!(cells(ellipse), [(true, 1, 1), (true, 1, 2), (false, 0, 1), (true, 1, 2), (false, 0, 0)]);
    }
}
