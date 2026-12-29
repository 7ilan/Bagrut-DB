//! `מה חדש`: the versions of the program, and the exams that were added by themselves.

use bagr_core::changelog::{Item, What, items};
use bagr_core::labels::{paper_label, short_code, sitting_label};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::app::{App, Event};
use crate::tabs::Content;
use crate::updates::{date, now, time_zone};
use crate::words::num;
use crate::{ChangelogView, NewExam, NewsItem};

/// Buttons beside each other; the page is as wide as that.
const IN_A_ROW: usize = 7;

pub fn wire(app: &App) {
    let ui = app.ui();
    let a = app.clone();
    ui.global::<ChangelogView>().on_open(move |id| {
        let exam = a.library().catalog().exam_by_id(&id);
        if let Some(exam) = exam {
            a.open_exam(exam, false);
        }
    });
}

pub fn on_event(app: &App, event: &Event) {
    let relevant = matches!(event, Event::TabActivated(_) | Event::ArchiveChanged(_));
    if relevant && app.tabs().active().content == Content::Changelog {
        fill(app);
    }
}

fn fill(app: &App) {
    let lib = app.library();
    let c = lib.catalog();
    let exam = |id: &str| c.exam_by_id(id).map(|ix| c.exam(ix));
    let all = items(&app.supplement(), exam, time_zone(now()));
    let button = |id: &String| {
        let e = exam(id)?;
        let tip = paper_label(&num(&e.code), e.units);
        Some(NewExam { id: id.into(), code: num(short_code(&e.code)).into(), tip: tip.into() })
    };
    let show = |item: Item| {
        let when: SharedString = date(item.date).into();
        let (title, lines, ids) = match item.what {
            What::Version(r) => (format!("גרסה {}", num(r.version)), r.changes, Vec::new()),
            What::Exams { year, sitting, ids } => {
                let title = if ids.len() == 1 { "בגרות חדשה" } else { "בגרויות חדשות" };
                (title.into(), vec![line(&ids, &sitting_label(year, sitting), "בגרות", "בגרויות", "נוספה")], ids)
            }
            What::Solutions { year, sitting, ids } => {
                let title = if ids.len() == 1 { "פתרון חדש" } else { "פתרונות חדשים" };
                (title.into(), vec![line(&ids, &sitting_label(year, sitting), "פתרון", "פתרונות", "נוסף")], ids)
            }
        };
        let buttons: Vec<NewExam> = ids.iter().filter_map(button).collect();
        let rows = buttons.chunks(IN_A_ROW).map(|r| ModelRc::new(VecModel::from(r.to_vec())));
        NewsItem {
            title: title.into(),
            date: when,
            lines: ModelRc::new(VecModel::from_iter(lines.into_iter().map(SharedString::from))),
            exams: ModelRc::new(VecModel::from_iter(rows)),
        }
    };
    let model = VecModel::from_iter(all.into_iter().map(show));
    app.ui().global::<ChangelogView>().set_items(ModelRc::new(model));
}

/// `נוספה בגרות: 572, קיץ 2027 מועד ב׳`, `נוספו 14 בגרויות: קיץ 2027`
fn line(ids: &[String], sitting: &str, one: &str, many: &str, added: &str) -> String {
    let sitting = sitting.replace(", מועד ב", " מועד ב׳");
    match ids {
        [id] => format!("{added} {one}: {}, {sitting}", num(short_code(id.split('-').next().unwrap_or_default()))),
        _ => format!("נוספו {} {many}: {sitting}", num(ids.len())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wording() {
        let plain = |s: String| s.replace(['\u{2066}', '\u{2069}'], "");
        let ids = ["35572-2027-8".to_owned(), "35571-2027-8".to_owned()];
        let of = |ids: &[String]| plain(line(ids, "קיץ 2027, מועד ב", "בגרות", "בגרויות", "נוספה"));
        assert_eq!(of(&ids[..1]), "נוספה בגרות: 572, קיץ 2027 מועד ב׳");
        assert_eq!(of(&ids), "נוספו 2 בגרויות: קיץ 2027 מועד ב׳");
    }
}
