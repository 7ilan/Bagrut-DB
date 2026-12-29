//! What is new: the versions of the program, from `data/changelog.json`, and the exams that were added by themselves.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::clock::Date;
use crate::data::Exam;
use crate::labels::Sitting;
use crate::supplement::Entry;

static VERSIONS: &str = include_str!("../../../data/changelog.json");

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Release {
    pub version: String,
    /// `2026-12-26`
    pub date: String,
    pub changes: Vec<String>,
}

/// Newest first.
pub fn releases() -> Vec<Release> {
    // A test reads the same text, so it always parses.
    serde_json::from_str(VERSIONS).expect("data/changelog.json")
}

/// `2026-12-26`
pub fn date_of(text: &str) -> Option<Date> {
    let mut p = text.split('-');
    Some(Date::new(p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?.parse().ok()?))
}

#[derive(Debug, Clone, PartialEq)]
pub enum What {
    Version(Release),
    /// Exams of one sitting that were added on one day, in the order of the table.
    Exams {
        year: u16,
        sitting: Sitting,
        ids: Vec<String>,
    },
    Solutions {
        year: u16,
        sitting: Sitting,
        ids: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub date: Date,
    pub what: What,
}

/// Newest first. `exam` looks up an exam by its id; what it does not know is left out. `shift` is what the time zone adds
/// to UTC, in seconds.
pub fn items<'a>(entries: &[Entry], exam: impl Fn(&str) -> Option<&'a Exam>, shift: i64) -> Vec<Item> {
    let mut days: BTreeMap<_, Vec<&Exam>> = BTreeMap::new();
    for e in entries {
        let Some(x) = exam(&e.id) else { continue };
        for (time, solution) in [(e.added, false), (e.solved, true)] {
            // A solution that came with its exam needs no line of its own.
            let with_exam =
                solution && e.added.zip(e.solved).is_some_and(|(a, s)| Date::of(a + shift) == Date::of(s + shift));
            if let Some(time) = time.filter(|_| !with_exam) {
                days.entry((Date::of(time + shift), !solution, x.year, Sitting::of(x))).or_default().push(x);
            }
        }
    }
    let mut out: Vec<Item> = Vec::new();
    for ((date, is_exam, year, sitting), mut exams) in days {
        exams.sort_by(|a, b| b.units.cmp(&a.units).then_with(|| a.code.cmp(&b.code)));
        let ids = exams.into_iter().map(|e| e.id.clone()).collect();
        let what = if is_exam { What::Exams { year, sitting, ids } } else { What::Solutions { year, sitting, ids } };
        out.push(Item { date, what });
    }
    out.reverse();
    let versions =
        releases().into_iter().filter_map(|r| Some(Item { date: date_of(&r.date)?, what: What::Version(r) }));
    out.extend(versions);
    // Stable: on the same day exams come before the version.
    out.sort_by(|a, b| b.date.cmp(&a.date));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::DAY;
    use crate::update::Version;

    #[test]
    fn this_version_has_an_entry() {
        let all = releases();
        assert_eq!(all[0].version, env!("CARGO_PKG_VERSION"), "add an entry to data/changelog.json");
        for r in &all {
            assert!(date_of(&r.date).is_some() && Version::parse(&r.version).is_some() && !r.changes.is_empty());
        }
        assert!(all.is_sorted_by(|a, b| Version::parse(&a.version) > Version::parse(&b.version)));
    }

    #[test]
    fn grouped_by_day_and_sitting() {
        let day = Date::new(2027, 3, 22).seconds();
        let entry = |id: &str, added, solved| Entry { added, solved, ..Entry::new(id) };
        let ids = ["35571-2027-1", "35572-2027-1", "35172-2027-1", "35572-2026-8"];
        let entries = [
            entry(ids[2], Some(day), Some(day + 5)),
            entry(ids[1], Some(day + 60), Some(day + 9 * DAY)),
            entry(ids[0], Some(day + 60), None),
            entry(ids[3], None, Some(day)),
            entry("35999-2027-1", Some(day), None),
        ];
        let known: Vec<Exam> = ids.iter().map(|id| crate::watch::describe(id, None).unwrap()).collect();
        let items = items(&entries, |id| known.iter().find(|e| e.id == id), 0);
        let list = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let winter = |ids: &[&str]| (2027, Sitting::Winter, list(ids));
        let shown: Vec<_> = items
            .iter()
            .take(3)
            .map(|i| match &i.what {
                What::Exams { year, sitting, ids } | What::Solutions { year, sitting, ids } => {
                    (*year, *sitting, ids.clone())
                }
                What::Version(_) => panic!(),
            })
            .collect();
        assert_eq!(
            shown,
            [winter(&[ids[1]]), winter(&[ids[0], ids[1], ids[2]]), (2026, Sitting::SummerB, list(&[ids[3]]))]
        );
        assert!(matches!(items[1].what, What::Exams { .. }) && matches!(items[3].what, What::Version(_)));
    }
}
