//! Which tabs are open, without any UI.

use bagr_core::catalog::{ExamIx, QuestionIx};

pub type TabId = i32;
/// The tab that is always first.
pub const TABLE: TabId = 0;
/// `המבחן שלי`, always last.
pub const TEST: TabId = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Content {
    Table,
    Exam(ExamIx),
    /// Questions like this one.
    Similar(QuestionIx),
    /// `השאלות ששמרתי`
    Favourites,
    Test,
    Settings,
    /// `מה חדש`
    Changelog,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tab {
    pub id: TabId,
    pub content: Content,
}

#[derive(Debug, Clone)]
pub struct Tabs {
    open: Vec<Tab>,
    active: TabId,
    /// Closed tabs and where they were, for reopening.
    closed: Vec<(usize, Content)>,
    next: TabId,
}

impl Default for Tabs {
    fn default() -> Self {
        Tabs { open: Vec::new(), active: TABLE, closed: Vec::new(), next: 2 }
    }
}

impl Tabs {
    /// The closable ones, in order.
    pub fn open(&self) -> &[Tab] {
        &self.open
    }
    pub fn active(&self) -> Tab {
        self.get(self.active).unwrap_or(Tab { id: TABLE, content: Content::Table })
    }
    pub fn get(&self, id: TabId) -> Option<Tab> {
        match id {
            TABLE => Some(Tab { id, content: Content::Table }),
            TEST => Some(Tab { id, content: Content::Test }),
            _ => self.open.iter().find(|t| t.id == id).copied(),
        }
    }
    pub fn find(&self, content: Content) -> Option<TabId> {
        match content {
            Content::Table => Some(TABLE),
            Content::Test => Some(TEST),
            _ => self.open.iter().find(|t| t.content == content).map(|t| t.id),
        }
    }

    /// Opens it at the end, or finds the tab that already shows it.
    pub fn show(&mut self, content: Content, background: bool) -> TabId {
        let id = self.find(content).unwrap_or_else(|| self.insert(self.open.len(), content));
        if !background {
            self.active = id;
        }
        id
    }

    fn insert(&mut self, at: usize, content: Content) -> TabId {
        let id = self.next;
        self.next += 1;
        self.open.insert(at.min(self.open.len()), Tab { id, content });
        id
    }

    pub fn activate(&mut self, id: TabId) {
        if self.get(id).is_some() {
            self.active = id;
        }
    }

    /// Closing the active tab goes to the one after it, else the one before, else the table.
    pub fn close(&mut self, id: TabId) -> bool {
        let Some(at) = self.open.iter().position(|t| t.id == id) else { return false };
        let tab = self.open.remove(at);
        self.closed.push((at, tab.content));
        if self.active == id {
            self.active = self.open.get(at).or(self.open.last()).map_or(TABLE, |t| t.id);
        }
        true
    }

    pub fn reopen(&mut self) -> Option<TabId> {
        loop {
            let (at, content) = self.closed.pop()?;
            // It may have been opened again in the meantime.
            if self.find(content).is_none() {
                let id = self.insert(at, content);
                self.active = id;
                return Some(id);
            }
        }
    }

    /// After the archive changed: `to` and `question` give each exam and question its new number. Tabs of an exam that is gone must be closed before.
    pub fn renumber(&mut self, to: impl Fn(ExamIx) -> Option<ExamIx>, question: impl Fn(QuestionIx) -> Option<QuestionIx>) {
        let new = |c: Content| match c {
            Content::Exam(ix) => to(ix).map(Content::Exam),
            Content::Similar(q) => question(q).map(Content::Similar),
            other => Some(other),
        };
        self.open.retain_mut(|t| new(t.content).map(|c| t.content = c).is_some());
        self.closed.retain_mut(|(_, old)| new(*old).map(|c| *old = c).is_some());
    }

    /// The neighbour in the order of the strip, going round.
    pub fn neighbour(&self, forward: bool) -> TabId {
        let order: Vec<TabId> = [TABLE].into_iter().chain(self.open.iter().map(|t| t.id)).chain([TEST]).collect();
        let at = order.iter().position(|&id| id == self.active).unwrap_or(0);
        order[(at + if forward { 1 } else { order.len() - 1 }) % order.len()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exam(n: u32) -> Content {
        Content::Exam(ExamIx(n))
    }

    #[test]
    fn open_once_and_close() {
        let mut t = Tabs::default();
        let a = t.show(exam(1), false);
        let b = t.show(exam(2), true);
        let c = t.show(exam(3), true);
        assert_eq!((t.active().id, t.show(exam(1), false), t.open().len()), (a, a, 3));
        t.activate(b);
        assert!(t.close(b));
        assert_eq!(t.active().id, c, "the one after");
        t.close(c);
        assert_eq!(t.active().id, a, "else the one before");
        t.close(a);
        assert_eq!(t.active().content, Content::Table);
        assert!(!t.close(TABLE) && !t.close(TEST) && !t.close(99));
        t.activate(99);
        assert_eq!(t.active().id, TABLE);
    }

    #[test]
    fn reopen_in_place() {
        let mut t = Tabs::default();
        let ids: Vec<_> = (0..3).map(|n| t.show(exam(n), true)).collect();
        t.close(ids[1]);
        t.close(ids[0]);
        t.show(exam(0), true);
        t.reopen();
        assert_eq!(t.open().iter().map(|t| t.content).collect::<Vec<_>>(), [exam(2), exam(1), exam(0)]);
        assert_eq!(t.active().content, exam(1));
        assert_eq!(t.reopen(), None);
    }

    #[test]
    fn a_new_archive() {
        let mut t = Tabs::default();
        let ids: Vec<_> = (0..4).map(|n| t.show(exam(n), false)).collect();
        t.close(ids[0]);
        t.close(ids[1]);
        t.show(Content::Changelog, true);
        t.renumber(|ix| (ix.0 != 1).then_some(ExamIx(ix.0 + 10)), Some);
        let open: Vec<_> = t.open().iter().map(|t| t.content).collect();
        assert_eq!(open, [exam(12), exam(13), Content::Changelog]);
        assert_eq!((t.active().id, t.active().content), (ids[3], exam(13)));
        assert_eq!(t.reopen().and_then(|id| t.get(id)).map(|t| t.content), Some(exam(10)));
        assert_eq!(t.reopen(), None);
    }

    #[test]
    fn going_round() {
        let mut t = Tabs::default();
        assert_eq!((t.neighbour(true), t.neighbour(false)), (TEST, TEST));
        let a = t.show(exam(1), false);
        assert_eq!((t.neighbour(true), t.neighbour(false)), (TEST, TABLE));
        t.activate(TEST);
        assert_eq!((t.neighbour(true), t.neighbour(false)), (TABLE, a));
        assert_eq!(t.show(Content::Test, false), TEST);
    }
}
