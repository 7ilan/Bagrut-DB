//! Writes the user's work in the background, shortly after it changed.

use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;

use bagr_core::editor::SheetDoc;
use bagr_core::favourites::Favourites;
use bagr_core::library::TagOverlay;
use bagr_core::state::{Settings, StateError, Store};

pub enum Job {
    Settings(Settings),
    Tags(TagOverlay),
    Favourites(Favourites),
    Sheet(Box<SheetDoc>),
    /// Anything else with the user's files, in turn with the saves, so that it finds what was saved before it.
    Run(Box<dyn FnOnce(&Store) + Send>),
}

impl Job {
    fn run(self, store: &Store) -> Result<(), StateError> {
        match self {
            Job::Settings(s) => store.save_settings(&s),
            Job::Tags(t) => store.save_tag_edits(&t),
            Job::Favourites(f) => store.save_favourites(&f),
            Job::Sheet(d) => store.save_sheet(&d),
            Job::Run(work) => {
                work(store);
                Ok(())
            }
        }
    }
}

/// One thread, so that saves of the same file never overtake each other. It sleeps while there is nothing to write.
pub struct Saver {
    queue: Option<Sender<Job>>,
    thread: Option<JoinHandle<()>>,
}

impl Saver {
    /// `failed` is called on the saving thread.
    pub fn new(store: Store, failed: impl Fn(StateError) + Send + 'static) -> Saver {
        let (queue, jobs) = channel::<Job>();
        let thread = std::thread::Builder::new().name("saver".into()).spawn(move || {
            for job in jobs {
                if let Err(e) = job.run(&store) {
                    failed(e);
                }
            }
        });
        Saver { queue: Some(queue), thread: thread.ok() }
    }

    pub fn save(&self, job: Job) {
        if let Some(q) = &self.queue {
            let _ = q.send(job);
        }
    }

    /// Waits until everything is on disk. Nothing can be saved afterwards.
    pub fn finish(&mut self) {
        self.queue = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_state_wins_and_is_on_disk_after_finish() {
        let dir = std::env::temp_dir().join(format!("bagrut-db-saver-{}", std::process::id()));
        let store = Store::at(&dir);
        let mut saver = Saver::new(store.clone(), |e| panic!("{e}"));
        let mut doc = SheetDoc::new(5, "35582");
        for n in 0..20 {
            doc.sheet.title = format!("גרסה {n}");
            saver.save(Job::Sheet(Box::new(doc.clone())));
        }
        saver.save(Job::Settings(Settings { last_sheet: Some(doc.sheet.id.clone()), ..Default::default() }));
        saver.finish();
        assert_eq!(store.load_sheet(&doc.sheet.id).unwrap().value.sheet.title, "גרסה 19");
        assert_eq!(store.load_settings().unwrap().value.last_sheet, Some(doc.sheet.id));
        let _ = std::fs::remove_dir_all(dir);
    }
}
