//! The editing model behind `HebrewField` (ui/components/hebrew-field.slint).
//!
//! The Slint input shows a *marked* text: an invisible right-to-left mark (RLM) in front of every paragraph, so that a
//! paragraph starting with a digit or a Latin letter keeps its direction. Everything here works on the plain text and
//! converts at the border. All keys that change the text or move along a line are handled here; Slint is left with
//! drawing, the mouse, and moving up and down.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::ops::Range;

use slint::platform::Key;
use slint::{ComponentHandle, SharedString};
use unicode_segmentation::UnicodeSegmentation;

use crate::{Editing, FieldAction, FieldEdit, MainWindow, UnderlinedPart, clipboard};

const RLM: char = '\u{200f}';
/// In a field with `underlines`, stands before and after underlined text. It has no width, always comes in pairs, and
/// the caret and the delete keys pass over it. Other fields never contain it.
pub const UNDERLINE: char = '\u{2060}';
const MARK: usize = RLM.len_utf8();
const MAX_UNDO: usize = 300;
/// Fields whose undo history is kept; the oldest is forgotten first.
const HISTORIES: usize = 24;

/// Characters that only steer direction. They are added for display and never kept in a value.
fn is_control(c: char) -> bool {
    matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

pub fn strip(marked: &str) -> String {
    marked.chars().filter(|&c| !is_control(c)).collect()
}

pub fn mark(plain: &str) -> String {
    let mut out = String::with_capacity(plain.len() + 8);
    out.push(RLM);
    for c in plain.chars() {
        out.push(c);
        if c == '\n' {
            out.push(RLM);
        }
    }
    out
}

fn floor_boundary(s: &str, mut at: usize) -> usize {
    at = at.min(s.len());
    while !s.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn to_plain(marked: &str, at: i32) -> usize {
    let at = floor_boundary(marked, at.max(0) as usize);
    strip(&marked[..at]).len()
}

fn to_marked(plain: &str, at: usize) -> i32 {
    (at + MARK * (1 + plain[..at].matches('\n').count())) as i32
}

/// The beginning of a text that is too long for its place, in the order it is read, always right to left.
fn cut(text: &str, count: usize) -> String {
    match text.grapheme_indices(true).nth(count) {
        Some((end, _)) => format!("{RLM}{}…{RLM}", text[..end].trim_end()),
        None => format!("{RLM}{text}"),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct State {
    text: String,
    anchor: usize,
    cursor: usize,
}

impl State {
    fn from_marked(text: &str, anchor: i32, cursor: i32) -> State {
        State { anchor: to_plain(text, anchor), cursor: to_plain(text, cursor), text: strip(text) }
    }
    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }
    fn replace(&mut self, range: Range<usize>, with: &str) {
        self.cursor = range.start + with.len();
        self.anchor = self.cursor;
        // One end of an underlined part goes away: the rest of it stays underlined.
        let odd = self.text[range.clone()].matches(UNDERLINE).count() % 2 == 1;
        self.text.replace_range(range, with);
        if odd {
            self.text.insert(self.cursor, UNDERLINE);
        }
    }

    /// Underlines the selection, or the word at the caret; if all of it is underlined already, takes that back.
    fn toggle_underline(&mut self) {
        let mut range = self.selection();
        if range.is_empty() {
            let (before, after) = self.text.split_at(range.start);
            range.end += after.len() - after.trim_start_matches(is_word).len();
            range.start = before.trim_end_matches(is_word).len();
        }
        let mut on = false;
        let mut letters = Vec::new();
        for (at, c) in self.text.char_indices() {
            if c == UNDERLINE { on = !on } else { letters.push((c, on, range.contains(&at))) }
        }
        if !letters.iter().any(|l| l.2) {
            return;
        }
        let set = letters.iter().any(|&(_, on, chosen)| chosen && !on);
        let mut out = String::with_capacity(self.text.len() + 6);
        (self.anchor, self.cursor) = (usize::MAX, 0);
        on = false;
        for (c, was, chosen) in letters {
            let want = if chosen { set } else { was };
            if want != on {
                out.push(UNDERLINE);
                on = want;
            }
            if chosen {
                self.anchor = self.anchor.min(out.len());
            }
            out.push(c);
            if chosen {
                self.cursor = out.len();
            }
        }
        if on {
            out.push(UNDERLINE);
        }
        self.text = out;
    }

    /// Makes a fraction of `3/7` or `2 3/7` at the caret or in the selection.
    fn make_fraction(&mut self) {
        let part = |c: char| c.is_ascii_alphanumeric();
        let range = self.selection();
        let (start, end) = if range.is_empty() {
            let (before, after) = self.text.split_at(range.start);
            let slash = |c| part(c) || c == '/';
            let start = before.trim_end_matches(slash).len();
            let whole =
                before[..start].strip_suffix(' ').map(|w| w.trim_end_matches(|c: char| c.is_ascii_digit()).len());
            let start = whole.filter(|&w| w + 1 < start).unwrap_or(start);
            (start, range.start + after.len() - after.trim_start_matches(slash).len())
        } else {
            (range.start, range.end)
        };
        let Some((left, below)) = self.text[start..end].split_once('/') else { return };
        let (whole, above) = left.rsplit_once(' ').unwrap_or(("", left));
        if [above, below].iter().any(|p| p.is_empty()) || ![whole, above, below].iter().all(|p| p.chars().all(part)) {
            return;
        }
        let text = fraction(whole, above, below);
        self.replace(start..end, &text);
    }
}

/// How a stacked fraction looks in a field: `33 1⁄3` with a narrow space and a fraction slash. Both are number
/// separators, so it is never torn apart by the direction of the text.
pub fn fraction(whole: &str, above: &str, below: &str) -> String {
    if whole.is_empty() { format!("{above}⁄{below}") } else { format!("{whole}\u{202f}{above}⁄{below}") }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, UNDERLINE | '\u{591}'..='\u{5c7}' | '\'' | '"' | '׳' | '״')
}

/// One step in the text's own order: a whole letter with its points, or a word.
fn step(text: &str, at: usize, forward: bool, word: bool) -> usize {
    if forward {
        let rest = &text[at..];
        if !word {
            let letters = rest.trim_start_matches(UNDERLINE);
            return text.len() - letters.len() + letters.graphemes(true).next().map_or(0, str::len);
        }
        let after_word = rest.trim_start_matches(is_word);
        text.len() - after_word.trim_start_matches(|c| !is_word(c)).len()
    } else {
        let rest = &text[..at];
        if !word {
            let letters = rest.trim_end_matches(UNDERLINE);
            return letters.len() - letters.graphemes(true).next_back().map_or(0, str::len);
        }
        rest.trim_end_matches(|c| !is_word(c)).trim_end_matches(is_word).len()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Typing,
    Deleting,
    Other,
}

#[derive(Debug, Default)]
struct History {
    id: i32,
    undo: Vec<State>,
    redo: Vec<State>,
    /// What the last change was and where it left the caret: a change that goes on from there joins it.
    last: Option<(Kind, usize)>,
}

impl History {
    fn record(&mut self, before: &State, after: &State, kind: Kind) {
        let goes_on = kind != Kind::Other && self.last == Some((kind, before.cursor)) && before.anchor == before.cursor;
        // A new word starts a new step.
        let new_word = kind == Kind::Typing
            && after.text[..after.cursor].chars().next_back().is_some_and(|c| !c.is_whitespace())
            && before.text[..before.cursor].ends_with(char::is_whitespace);
        if !goes_on || new_word {
            if self.undo.len() == MAX_UNDO {
                self.undo.remove(0);
            }
            self.undo.push(before.clone());
        }
        self.redo.clear();
        self.last = Some((kind, after.cursor));
    }
    fn travel(&mut self, now: &State, redo: bool) -> Option<State> {
        let (from, to) = if redo { (&mut self.redo, &mut self.undo) } else { (&mut self.undo, &mut self.redo) };
        let state = from.pop()?;
        to.push(now.clone());
        self.last = None;
        Some(state)
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Mods {
    ctrl: bool,
    shift: bool,
    alt: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Outcome {
    None,
    Native,
    Accept,
    Cancel,
    LineStart,
    LineEnd,
    To(State, Option<Kind>),
}

/// Text as it may enter the field: one kind of line break, or none.
fn clean(s: &str, multi: bool) -> String {
    let s = strip(&s.replace("\r\n", "\n").replace('\r', "\n"));
    let s: String = s.chars().filter(|&c| c != UNDERLINE && (!c.is_control() || c == '\n' || c == '\t')).collect();
    if multi { s } else { s.trim_matches('\n').replace(['\n', '\t'], " ") }
}

fn press(h: &mut History, now: &State, key: &str, m: Mods, multi: bool) -> Outcome {
    let is = |k: Key| key == SharedString::from(k).as_str();
    let moved = |to: usize| {
        let anchor = if m.shift { now.anchor } else { to };
        Outcome::To(State { cursor: to, anchor, text: now.text.clone() }, None)
    };
    let removed = |range: Range<usize>| {
        let mut s = now.clone();
        let kind = if now.anchor == now.cursor { Kind::Deleting } else { Kind::Other };
        s.replace(range, "");
        Outcome::To(s, Some(kind))
    };
    let selection = now.selection();
    if is(Key::LeftArrow) || is(Key::RightArrow) {
        if m.alt {
            return Outcome::None;
        }
        // Left goes on in a right-to-left paragraph. A selection collapses to the end the arrow points at.
        let forward = is(Key::LeftArrow);
        if !m.shift && !selection.is_empty() {
            return moved(if forward { selection.end } else { selection.start });
        }
        return moved(step(&now.text, now.cursor, forward, m.ctrl));
    }
    if is(Key::Home) || is(Key::End) {
        return match (is(Key::Home), multi && !m.ctrl) {
            (true, false) => moved(0),
            (false, false) => moved(now.text.len()),
            (true, true) => Outcome::LineStart,
            (false, true) => Outcome::LineEnd,
        };
    }
    if is(Key::UpArrow) || is(Key::DownArrow) || is(Key::PageUp) || is(Key::PageDown) {
        return if multi && !m.alt { Outcome::Native } else { Outcome::None };
    }
    if is(Key::Backspace) {
        if !selection.is_empty() {
            return removed(selection);
        }
        if m.ctrl {
            return removed(step(&now.text, now.cursor, false, true)..now.cursor);
        }
        // One code point, so that a vowel point can be removed without its letter.
        let before = now.text[..now.cursor].trim_end_matches(UNDERLINE);
        return removed(before.len() - before.chars().next_back().map_or(0, char::len_utf8)..before.len());
    }
    if is(Key::Delete) {
        if !selection.is_empty() {
            return if m.shift { command(h, now, "cut", multi) } else { removed(selection) };
        }
        return removed(now.cursor..step(&now.text, now.cursor, true, m.ctrl));
    }
    if is(Key::Insert) && (m.ctrl || m.shift) {
        return command(h, now, if m.ctrl { "copy" } else { "paste" }, multi);
    }
    if is(Key::Escape) {
        return Outcome::Cancel;
    }
    if is(Key::Return) {
        if !multi || m.ctrl {
            return Outcome::Accept;
        }
        let mut s = now.clone();
        s.replace(selection, "\n");
        return Outcome::To(s, Some(Kind::Other));
    }
    if m.ctrl && !m.alt {
        return match (crate::shortcuts::latin(key), m.shift) {
            (Some('a'), false) => command(h, now, "select-all", multi),
            (Some('c'), false) => command(h, now, "copy", multi),
            (Some('x'), false) => command(h, now, "cut", multi),
            (Some('v'), _) => command(h, now, "paste", multi),
            (Some('z'), false) => command(h, now, "undo", multi),
            (Some('y'), false) | (Some('z'), true) => command(h, now, "redo", multi),
            _ => Outcome::None,
        };
    }
    // Ctrl+Alt is AltGr, which types characters such as the shekel sign. Alt alone is for shortcuts.
    let printable = !key.is_empty() && !key.chars().any(|c| c.is_control() || ('\u{f700}'..='\u{f8ff}').contains(&c));
    if !printable || (m.alt && !m.ctrl) {
        return Outcome::None;
    }
    let kind = if selection.is_empty() { Kind::Typing } else { Kind::Other };
    let mut s = now.clone();
    s.replace(selection, &clean(key, multi));
    Outcome::To(s, Some(kind))
}

fn command(h: &mut History, now: &State, what: &str, multi: bool) -> Outcome {
    let selection = now.selection();
    let mut s = now.clone();
    match what {
        "select-all" => {
            (s.anchor, s.cursor) = (0, s.text.len());
            Outcome::To(s, None)
        }
        "copy" => {
            if !selection.is_empty() {
                clipboard::set(&now.text[selection].replace(UNDERLINE, ""));
            }
            Outcome::To(s, None)
        }
        "cut" | "cut-silent" if !selection.is_empty() => {
            if what == "cut" {
                clipboard::set(&now.text[selection.clone()].replace(UNDERLINE, ""));
            }
            s.replace(selection, "");
            Outcome::To(s, Some(Kind::Other))
        }
        "paste" => match clipboard::get().map(|t| clean(&t, multi)).filter(|t| !t.is_empty()) {
            Some(t) => {
                s.replace(selection, &t);
                Outcome::To(s, Some(Kind::Other))
            }
            None => Outcome::To(s, None),
        },
        "to-end" => {
            (s.anchor, s.cursor) = (s.text.len(), s.text.len());
            Outcome::To(s, None)
        }
        "underline" => {
            s.toggle_underline();
            Outcome::To(s, Some(Kind::Other))
        }
        "fraction" => {
            s.make_fraction();
            Outcome::To(s, Some(Kind::Other))
        }
        "undo" | "redo" => Outcome::To(h.travel(now, what == "redo").unwrap_or(s), None),
        _ => match what.strip_prefix("insert:") {
            Some(text) => {
                s.replace(selection, &clean(text, multi));
                Outcome::To(s, Some(Kind::Other))
            }
            None => Outcome::To(s, None),
        },
    }
}

/// The underlined words of a marked text and the spaces between them, each a stretch that cannot be broken between
/// two lines. `HebrewField` asks the layout where they are.
fn underlined(marked: &str) -> Vec<UnderlinedPart> {
    let mut out: Vec<UnderlinedPart> = Vec::new();
    let (mut on, mut last) = (false, None);
    for (at, c) in marked.char_indices() {
        if c == UNDERLINE {
            (on, last) = (!on, None);
        } else if on && !is_control(c) && c != '\n' {
            let end = (at + c.len_utf8()) as i32;
            match out.last_mut().filter(|_| last == Some(c.is_whitespace())) {
                Some(part) => part.to = end,
                None => out.push(UnderlinedPart { from: at as i32, to: end, ..Default::default() }),
            }
            last = Some(c.is_whitespace());
        } else {
            last = None;
        }
    }
    out
}

#[derive(Default)]
struct Fields {
    histories: VecDeque<History>,
    next: i32,
}

impl Fields {
    fn history(&mut self, id: i32) -> &mut History {
        let h = match self.histories.iter().position(|h| h.id == id) {
            Some(i) => self.histories.remove(i).unwrap(),
            None => History { id, ..Default::default() },
        };
        self.histories.push_back(h);
        if self.histories.len() > HISTORIES {
            self.histories.pop_front();
        }
        self.histories.back_mut().unwrap()
    }

    fn finish(&mut self, id: i32, before: &State, outcome: Outcome) -> FieldEdit {
        let action = |action| FieldEdit { action, ..Default::default() };
        let (after, kind) = match outcome {
            Outcome::None => return action(FieldAction::None),
            Outcome::Native => return action(FieldAction::Native),
            Outcome::Accept => return action(FieldAction::Accept),
            Outcome::Cancel => return action(FieldAction::Cancel),
            Outcome::LineStart => return action(FieldAction::LineStart),
            Outcome::LineEnd => return action(FieldAction::LineEnd),
            Outcome::To(after, kind) => (after, kind),
        };
        let changed = after.text != before.text;
        if let (true, Some(kind)) = (changed, kind) {
            self.history(id).record(before, &after, kind);
        }
        FieldEdit {
            action: FieldAction::Apply,
            changed,
            text: mark(&after.text).into(),
            anchor: to_marked(&after.text, after.anchor),
            cursor: to_marked(&after.text, after.cursor),
        }
    }
}

pub fn wire(ui: &MainWindow) {
    thread_local!(static FIELDS: RefCell<Fields> = RefCell::default());
    let e = ui.global::<Editing>();
    e.on_new_id(|| {
        FIELDS.with_borrow_mut(|f| {
            f.next += 1;
            f.next
        })
    });
    e.on_strip(|t| strip(&t).into());
    e.on_mark(|t| mark(&t).into());
    e.on_underlined(|t| slint::VecModel::from_slice(&underlined(&t)));
    e.on_reset(|id| FIELDS.with_borrow_mut(|f| f.histories.retain(|h| h.id != id)));
    e.on_key(|id, text, anchor, cursor, key, ctrl, shift, alt, multi| {
        let now = State::from_marked(&text, anchor, cursor);
        FIELDS.with_borrow_mut(|f| {
            let outcome = press(f.history(id), &now, &key, Mods { ctrl, shift, alt }, multi);
            f.finish(id, &now, outcome)
        })
    });
    e.on_command(|id, text, anchor, cursor, what, multi| {
        let now = State::from_marked(&text, anchor, cursor);
        FIELDS.with_borrow_mut(|f| {
            let outcome = command(f.history(id), &now, &what, multi);
            f.finish(id, &now, outcome)
        })
    });
    e.on_adopt(|id, text, anchor, cursor, _| {
        let now = State::from_marked(&text, anchor, cursor);
        FIELDS.with_borrow_mut(|f| {
            // The text before the input method is gone, so earlier steps no longer fit.
            f.histories.retain(|h| h.id != id);
            let edit = f.finish(id, &now, Outcome::To(now.clone(), None));
            FieldEdit { changed: true, ..edit }
        })
    });
    e.on_letters(|t| t.graphemes(true).count() as i32);
    e.on_cut(|t, count| cut(&t, count.max(0) as usize).into());
    e.on_paragraph_start(|t, at| {
        let at = floor_boundary(&t, at as usize);
        (t[..at].rfind('\n').map_or(0, |i| i + 1) + MARK) as i32
    });
    e.on_paragraph_end(|t, at| {
        let at = floor_boundary(&t, at as usize);
        t[at..].find('\n').map_or(t.len(), |i| at + i) as i32
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_titles_lose_their_end() {
        assert_eq!(cut("מרוכבים z = a+bi", 11), "\u{200f}מרוכבים z =…\u{200f}");
        assert_eq!(cut("מרוכבים z", 8), "\u{200f}מרוכבים…\u{200f}");
        assert_eq!(cut("units 5", 7), "\u{200f}units 5");
        assert_eq!(cut("בּ א", 1), "\u{200f}בּ…\u{200f}");
    }

    struct Field {
        s: State,
        h: History,
        multi: bool,
    }
    impl Field {
        fn new(text: &str) -> Field {
            Field { s: State { text: text.into(), ..Default::default() }, h: History::default(), multi: false }
        }
        fn with(&mut self, key: &str, m: Mods) -> Outcome {
            let out = press(&mut self.h, &self.s, key, m, self.multi);
            if let Outcome::To(after, kind) = &out {
                if let (Some(kind), true) = (kind, after.text != self.s.text) {
                    self.h.record(&self.s, after, *kind);
                }
                self.s = after.clone();
            }
            out
        }
        fn key(&mut self, k: Key) -> &mut Self {
            self.with(&SharedString::from(k), Mods::default());
            self
        }
        fn shift(&mut self, k: Key) -> &mut Self {
            self.with(&SharedString::from(k), Mods { shift: true, ..Default::default() });
            self
        }
        fn ctrl(&mut self, k: &str) -> &mut Self {
            self.with(k, Mods { ctrl: true, ..Default::default() });
            self
        }
        fn typed(&mut self, t: &str) -> &mut Self {
            for c in t.chars() {
                self.with(&c.to_string(), Mods::default());
            }
            self
        }
        /// The text with `|` at the caret, and `[` at the anchor of a selection.
        fn show(&self) -> String {
            let mut t = self.s.text.clone();
            let (a, c) = (self.s.anchor, self.s.cursor);
            t.insert(c, '|');
            if a != c {
                t.insert(if a > c { a + 1 } else { a }, '[');
            }
            t
        }
    }

    #[test]
    fn marks_and_offsets() {
        for plain in ["", "f(x)", "שאלה 1\n2 ד\n", "\n\n"] {
            let marked = mark(plain);
            assert_eq!(strip(&marked), plain);
            for (at, _) in plain.char_indices().chain([(plain.len(), ' ')]) {
                assert_eq!(to_plain(&marked, to_marked(plain, at)), at, "{plain:?} {at}");
            }
        }
        // Before the mark and inside a letter are fine too.
        assert_eq!((to_plain(&mark("ab"), 0), to_plain(&mark("שב"), 4), to_plain(&mark("ab"), 99)), (0, 0, 2));
        assert_eq!(strip("\u{2066}33⅓\u{2069}\u{200e}"), "33⅓");
    }

    #[test]
    fn arrows_follow_the_paragraph() {
        let mut f = Field::new("ב 12 xy");
        assert_eq!(f.key(Key::LeftArrow).key(Key::LeftArrow).show(), "ב |12 xy");
        assert_eq!(f.key(Key::RightArrow).show(), "ב| 12 xy");
        assert_eq!(f.key(Key::End).show(), "ב 12 xy|");
        assert_eq!(f.key(Key::LeftArrow).show(), "ב 12 xy|");
        assert_eq!(f.shift(Key::RightArrow).shift(Key::RightArrow).show(), "ב 12 |xy[");
        assert_eq!(f.key(Key::RightArrow).show(), "ב 12 |xy");
        assert_eq!(f.shift(Key::Home).show(), "|ב 12 [xy");
        assert_eq!(f.key(Key::LeftArrow).show(), "ב 12 |xy");
        assert_eq!(f.key(Key::Home).key(Key::RightArrow).show(), "|ב 12 xy");
    }

    #[test]
    fn words_and_points() {
        let (left, right) = (SharedString::from(Key::LeftArrow), SharedString::from(Key::RightArrow));
        let mut f = Field::new("יח׳ 5, שָׁלוֹם f(x)");
        assert_eq!(f.ctrl(&left).show(), "יח׳ |5, שָׁלוֹם f(x)");
        assert_eq!(f.ctrl(&left).show(), "יח׳ 5, |שָׁלוֹם f(x)");
        let before = f.s.cursor;
        f.key(Key::LeftArrow);
        assert!(f.s.text[f.s.cursor..].starts_with('ל'), "a letter moves with its points");
        f.key(Key::Backspace);
        assert!(f.s.cursor > before && f.s.text[f.s.cursor..].starts_with('ל'), "Backspace takes one point");
        assert!(f.key(Key::End).ctrl(&right).show().ends_with("f(|x)"));
        f.ctrl(&SharedString::from(Key::Backspace));
        assert!(f.show().ends_with(" |x)"));
    }

    #[test]
    fn typing_mixed_text_and_undo() {
        let mut f = Field::new("");
        f.typed("שאלה 12: f(x)=e^x, חלק 2");
        assert_eq!(f.show(), "שאלה 12: f(x)=e^x, חלק 2|");
        f.ctrl("z");
        assert_eq!(f.show(), "שאלה 12: f(x)=e^x, חלק |", "a word at a time");
        f.ctrl("z").ctrl("z").ctrl("z").ctrl("z").ctrl("z");
        assert_eq!(f.show(), "|");
        f.ctrl("y").ctrl("ט");
        assert_eq!(f.s.text, "שאלה 12: ", "redo, also in the Hebrew layout");
        f.typed("ג").ctrl("y");
        assert_eq!(f.show(), "שאלה 12: ג|", "typing ends redo");
        f.key(Key::Backspace).key(Key::Backspace).key(Key::Backspace);
        assert_eq!(f.show(), "שאלה 12|");
        assert_eq!(f.ctrl("z").show(), "שאלה 12: ג|", "deletions join");
    }

    #[test]
    fn selection_and_clipboard() {
        clipboard::use_fake();
        let mut f = Field::new("אב 34 cd");
        f.ctrl("ש").ctrl("ב");
        assert_eq!(f.show(), "[אב 34 cd|");
        f.typed("ז");
        assert_eq!(f.show(), "ז|");
        f.ctrl("v");
        assert_eq!(f.show(), "זאב 34 cd|");
        f.shift(Key::Home).ctrl("x");
        assert_eq!(f.show(), "|");
        clipboard::set("\u{200f}א\r\nב\u{202c}\r\n");
        f.ctrl("ה");
        assert_eq!(f.show(), "א ב|", "line breaks become spaces in one line");
        f.multi = true;
        f.ctrl("a").ctrl("v");
        assert_eq!(f.show(), "א\nב\n|");
    }

    #[test]
    fn underlining() {
        clipboard::use_fake();
        let show = |f: &Field| f.show().replace(UNDERLINE, "_");
        let mut f = Field::new("על שלוש מן");
        let run = |f: &mut Field, what: &str| {
            if let Outcome::To(s, _) = command(&mut f.h, &f.s, what, true) {
                f.s = s;
            }
        };
        (f.s.anchor, f.s.cursor) = (9, 9);
        run(&mut f, "underline");
        assert_eq!(show(&f), "על _[שלוש|_ מן", "the word at the caret");
        assert_eq!(underlined(&mark(&f.s.text)).iter().map(|u| (u.from, u.to)).collect::<Vec<_>>(), [(11, 19)]);
        f.key(Key::LeftArrow).typed("ה");
        assert_eq!(show(&f), "על _שלושה|_ מן", "typing at its end goes on");
        f.key(Key::Backspace).key(Key::LeftArrow).key(Key::Backspace);
        assert_eq!(show(&f), "על _שלוש_|מן");
        f.key(Key::Backspace);
        assert_eq!(show(&f), "על _שלו|_מן", "the letter goes, not the mark");
        f.shift(Key::LeftArrow).shift(Key::LeftArrow).typed("x");
        assert_eq!(show(&f), "על _שלוx|_", "marks stay in pairs");
        f.ctrl("a").ctrl("c");
        assert_eq!(clipboard::get().unwrap(), "על שלוx");
        run(&mut f, "underline");
        assert_eq!(show(&f), "_[על שלוx|_");
        run(&mut f, "underline");
        assert_eq!(show(&f), "[על שלוx|");
        assert_eq!(underlined("\u{200f}א\u{2060}ב גד\u{2060}ה").len(), 3);
    }

    #[test]
    fn fractions() {
        let make = |text: &str, at: usize| {
            let mut s = State { text: text.into(), anchor: at, cursor: at };
            s.make_fraction();
            s.text
        };
        assert_eq!(make("א 33 1/3 ב", 9), "א 33\u{202f}1⁄3 ב");
        assert_eq!(make("1/3", 0), "1⁄3");
        assert_eq!(make("x 1/n", 5), "x 1⁄n");
        assert_eq!(make("א/ב", 2), "א/ב");
        assert_eq!(make("12", 2), "12");
    }

    #[test]
    fn enter_and_keys_for_others() {
        let enter = SharedString::from(Key::Return);
        let ctrl = Mods { ctrl: true, ..Default::default() };
        let mut f = Field::new("אב");
        assert_eq!(f.with(&enter, Mods::default()), Outcome::Accept);
        assert_eq!(f.with(&SharedString::from(Key::UpArrow), Mods::default()), Outcome::None);
        assert_eq!(f.with(&SharedString::from(Key::Tab), Mods::default()), Outcome::None);
        assert_eq!(f.with("p", ctrl), Outcome::None);
        assert_eq!(f.with("1", Mods { alt: true, ..Default::default() }), Outcome::None);
        f.multi = true;
        f.key(Key::LeftArrow).with(&enter, Mods::default());
        assert_eq!(f.show(), "א\n|ב");
        assert_eq!(f.key(Key::Backspace).show(), "א|ב");
        assert_eq!(f.with(&enter, ctrl), Outcome::Accept);
        assert_eq!(f.with(&SharedString::from(Key::Home), Mods::default()), Outcome::LineStart);
        assert_eq!(f.with(&SharedString::from(Key::UpArrow), Mods::default()), Outcome::Native);
        f.with("₪", Mods { ctrl: true, alt: true, shift: false });
        assert_eq!(f.show(), "א₪|ב", "AltGr");
    }
}
