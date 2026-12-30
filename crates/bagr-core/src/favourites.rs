//! Questions that the user put aside, in folders.

use serde::{Deserialize, Serialize};

/// The folder that is always there.
pub const FIRST: &str = "מועדפים";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Favourites {
    pub schema: u32,
    /// Never empty after [`Self::settle`].
    pub folders: Vec<Folder>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Folder {
    pub name: String,
    /// Ids, in the order in which they came. Those this build does not know are kept.
    pub questions: Vec<String>,
}

impl Default for Favourites {
    fn default() -> Self {
        Favourites { schema: 1, folders: vec![Folder { name: FIRST.into(), questions: Vec::new() }] }
    }
}

impl Favourites {
    /// After reading a file: there is at least one folder.
    pub fn settle(mut self) -> Favourites {
        if self.folders.is_empty() {
            self.folders = Favourites::default().folders;
        }
        self
    }
    pub fn is_empty(&self) -> bool {
        self.folders.iter().all(|f| f.questions.is_empty())
    }
    pub fn questions(&self) -> impl Iterator<Item = &String> {
        self.folders.iter().flat_map(|f| &f.questions)
    }
    /// `ids` = the question and its identical twins, the one to be written first.
    pub fn is_in(&self, folder: usize, ids: &[String]) -> bool {
        self.folders.get(folder).is_some_and(|f| f.questions.iter().any(|q| ids.contains(q)))
    }
    pub fn set(&mut self, folder: usize, ids: &[String], on: bool) {
        let there = self.is_in(folder, ids);
        let (Some(f), Some(id)) = (self.folders.get_mut(folder), ids.first()) else { return };
        if on && !there {
            f.questions.push(id.clone());
        } else if !on {
            f.questions.retain(|q| !ids.contains(q));
        }
    }

    fn free(&self, name: &str, but: Option<usize>) -> bool {
        !name.is_empty() && !self.folders.iter().enumerate().any(|(i, f)| f.name == name && Some(i) != but)
    }
    /// Its place. One that has the name already is that folder; `None` without a name.
    pub fn add_folder(&mut self, name: &str) -> Option<usize> {
        let name = name.trim();
        if self.free(name, None) {
            self.folders.push(Folder { name: name.into(), questions: Vec::new() });
        }
        self.folders.iter().position(|f| f.name == name)
    }
    /// False if there is no name, or another folder has it.
    pub fn rename(&mut self, folder: usize, name: &str) -> bool {
        let name = name.trim();
        let free = self.free(name, Some(folder));
        if let Some(f) = self.folders.get_mut(folder).filter(|_| free) {
            f.name = name.into();
        }
        free
    }
    /// The last one stays.
    pub fn remove(&mut self, folder: usize) -> bool {
        let ok = self.folders.len() > 1 && folder < self.folders.len();
        if ok {
            self.folders.remove(folder);
        }
        ok
    }

    /// Adds what is in `other`, folder by folder.
    pub fn merge(&mut self, other: &Favourites) {
        for f in &other.folders {
            let Some(at) = self.add_folder(&f.name) else { continue };
            for q in &f.questions {
                self.set(at, std::slice::from_ref(q), true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn folders() {
        let mut f = Favourites::default();
        f.set(0, &ids(&["a", "a-twin"]), true);
        f.set(0, &ids(&["a-twin", "a"]), true);
        assert_eq!(f.folders[0].questions, ["a"]);
        assert_eq!((f.add_folder(" י״א "), f.add_folder("י״א"), f.add_folder("  ")), (Some(1), Some(1), None));
        f.set(1, &ids(&["b"]), true);
        assert!(f.is_in(1, &ids(&["b"])) && !f.is_in(0, &ids(&["b"])) && !f.is_in(9, &ids(&["b"])));
        assert!(!f.rename(1, FIRST) && !f.rename(1, " ") && f.rename(1, "י״ב") && f.rename(1, "י״ב"));
        let mut other = Favourites::default();
        other.set(0, &ids(&["a"]), true);
        other.set(0, &ids(&["c"]), true);
        f.merge(&other);
        assert_eq!(f.questions().collect::<Vec<_>>(), ["a", "c", "b"]);
        f.set(0, &ids(&["a-twin", "a"]), false);
        assert!(f.remove(1) && !f.remove(0) && f.folders[0].questions == ["c"]);
        assert_eq!(Favourites { schema: 1, folders: vec![] }.settle(), Favourites::default());
    }
}
