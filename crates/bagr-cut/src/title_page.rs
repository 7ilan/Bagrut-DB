//! What a paper says about itself: code, year and sitting.

use crate::page::Page;

#[derive(Debug, Default, PartialEq)]
pub struct Paper {
    pub code: Option<String>,
    pub year: Option<u16>,
    pub month: Option<u8>,
}

pub fn read(pages: &[Page]) -> Paper {
    // The running header first; the title page of a booklet is crowded.
    let headers = pages.iter().flat_map(|p| p.lines.iter().filter(|l| l.base < 0.2 * p.h).map(|l| l.tight.as_str()));
    let title = pages.iter().take(2).flat_map(|p| p.lines.iter().map(|l| l.tight.as_str()));
    let mut out = Paper::default();
    for t in headers.filter(|t| t.contains("מתמטיקה,")).chain(title) {
        let new = parse(t);
        out.code = out.code.or(new.code);
        out.year = out.year.or(new.year);
        out.month = out.month.or(new.month);
    }
    // The second sitting may be named on the title page only.
    let second = |t: &str| t.contains("מועדב") && !t.contains("מועדבח");
    if out.month == Some(6) && pages.iter().take(3).any(|p| p.lines.iter().any(|l| second(&l.tight))) {
        out.month = Some(8);
    }
    out
}

/// From a tight line such as `-2-מתמטיקה,קיץתשפ"ה,מס'35572+נספח`.
fn parse(t: &str) -> Paper {
    let numbers = t.split(|c: char| !c.is_ascii_digit()).filter(|n| !n.is_empty());
    let code = numbers
        .clone()
        .map(|n| n.strip_prefix('0').unwrap_or(n))
        .find(|n| n.len() == 5 && n.starts_with("35"))
        .map(Into::into);
    let season = [("חורף", 1), ("קיץ", 6)].into_iter().find_map(|(w, m)| t.find(w).map(|i| (&t[i + w.len()..], m)));
    let year = season.and_then(|(rest, _)| {
        hebrew_year(rest).or_else(|| numbers.filter_map(|n| n.parse().ok()).find(|y| (2003..2100).contains(y)))
    });
    Paper { code, year, month: season.map(|s| s.1) }
}

/// `תשפ"ה` at the start of the text is 5785, the school year that ends in 2025.
fn hebrew_year(t: &str) -> Option<u16> {
    let rest = t.trim_start_matches(|c: char| c == 'ה' || !c.is_alphabetic()).strip_prefix("תש")?;
    let mut sum = 0;
    for c in rest.chars() {
        sum += match c {
            'א'..='ט' => c as u16 - 'א' as u16 + 1,
            'י' => 10,
            'ע' => 70,
            'פ' | 'ף' => 80,
            'צ' | 'ץ' => 90,
            '"' | '\'' | '”' | '״' | '׳' | '“' => 0,
            _ => break,
        };
    }
    (60..100).contains(&sum).then_some(5700 + sum - 3760)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers() {
        let of = |t: &str| {
            let p = parse(t);
            (p.code.unwrap_or_default(), p.year.unwrap_or(0), p.month.unwrap_or(0))
        };
        assert_eq!(of("-2-מתמטיקה,קיץתשפ\"ה,מס'35572+נספח"), ("35572".into(), 2025, 6));
        assert_eq!(of("מתמטיקה,חורףתשפ\"ז,מס'035471+נספח"), ("35471".into(), 2027, 1));
        assert_eq!(of("מועדהבחינה:קיץתש\"ף,2020"), ("".into(), 2020, 6));
        assert_eq!(of("מספרהשאלון:35172"), ("35172".into(), 0, 0));
        assert_eq!(of("35ס\"מ"), ("".into(), 0, 0));
    }
}
