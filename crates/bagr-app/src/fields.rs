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

use crate::{Editing, FieldAction, FieldEdit, MainWindow, clipboard};

const RLM: char = '\u{200f}';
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
        self.text.replace_range(range, with);
    }
}

/// One step in the text's own order: a whole letter with its points, or a word.
fn step(text: &str, at: usize, forward: bool, word: bool) -> usize {
    let is_word = |c: char| c.is_alphanumeric() || matches!(c, '\u{591}'..='\u{5c7}' | '\'' | '"' | '׳' | '״');
    if forward {
        let rest = &text[at..];
        if !word {
            return at + rest.graphemes(true).next().map_or(0, str::len);
        }
        let after_word = rest.trim_start_matches(is_word);
        text.len() - after_word.trim_start_matches(|c| !is_word(c)).len()
    } else {
        let rest = &text[..at];
        if !word {
            return at - rest.graphemes(true).next_back().map_or(0, str::len);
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
    let s: String = s.chars().filter(|&c| !c.is_control() || c == '\n' || c == '\t').collect();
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
        let start = if m.ctrl {
            step(&now.text, now.cursor, false, true)
        } else {
            // One code point, so that a vowel point can be removed without its letter.
            now.cursor - now.text[..now.cursor].chars().next_back().map_or(0, char::len_utf8)
        };
        return removed(start..now.cursor);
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
                clipboard::set(&now.text[selection]);
            }
            Outcome::To(s, None)
        }
        "cut" | "cut-silent" if !selection.is_empty() => {
            if what == "cut" {
                clipboard::set(&now.text[selection.clone()]);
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
        "undo" | "redo" => Outcome::To(h.travel(now, what == "redo").unwrap_or(s), None),
        _ => Outcome::To(s, None),
    }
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
