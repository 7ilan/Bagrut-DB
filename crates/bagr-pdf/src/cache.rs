//! Rendered bitmaps, bounded by memory.

use crate::export::Exported;
use crate::pdf::{Bitmap, PdfFile, QuestionBitmap, render_question};
use bagr_core::geom::Segment;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex};

struct Entry {
    image: Arc<QuestionBitmap>,
    used: u64,
}

#[derive(Default)]
struct State {
    entries: HashMap<u64, Entry>,
    bytes: usize,
    clock: u64,
}

/// Keeps the most recently used bitmaps. Rendering happens outside the lock, so threads do not wait for each other.
///
/// The key is what a picture shows, not which sheet it came from: after an edit, only the pages that look different
/// are drawn again.
pub struct BitmapCache {
    limit: usize,
    state: Mutex<State>,
}

impl BitmapCache {
    pub fn new(max_bytes: usize) -> Self {
        BitmapCache {
            limit: max_bytes,
            state: Mutex::default(),
        }
    }

    /// Bytes in use now.
    pub fn bytes(&self) -> usize {
        self.state.lock().unwrap().bytes
    }

    pub fn clear(&self) {
        *self.state.lock().unwrap() = State::default();
    }

    /// A page of an exported sheet.
    pub fn sheet_page(
        &self,
        sheet: &Exported,
        page: usize,
        width: u32,
    ) -> Option<Arc<QuestionBitmap>> {
        let key = hash(&(0u8, sheet.fingerprints.get(page)?, width));
        Some(self.get(key, || {
            whole(sheet.render_page(page, width).unwrap_or(EMPTY))
        }))
    }

    /// A page of an exam.
    pub fn exam_page(
        &self,
        file: &PdfFile,
        page: usize,
        width: u32,
    ) -> Option<Arc<QuestionBitmap>> {
        file.page_size(page)?;
        let key = hash(&(1u8, file.id(), page, width));
        Some(self.get(key, || {
            whole(file.render_page(page, width).unwrap_or(EMPTY))
        }))
    }

    /// A question, see [`render_question`].
    pub fn question(
        &self,
        file: &PdfFile,
        segments: &[Segment],
        column_width: u32,
    ) -> Arc<QuestionBitmap> {
        let shape: Vec<_> = segments
            .iter()
            .map(|s| {
                let masks: Vec<_> = s.masks.iter().map(|m| m.map(f32::to_bits)).collect();
                (
                    s.page,
                    s.column.map(f32::to_bits),
                    s.rect.map(f32::to_bits),
                    masks,
                )
            })
            .collect();
        let key = hash(&(2u8, file.id(), shape, column_width));
        self.get(key, || render_question(file, segments, column_width))
    }

    fn get(&self, key: u64, render: impl FnOnce() -> QuestionBitmap) -> Arc<QuestionBitmap> {
        {
            let mut s = self.state.lock().unwrap();
            s.clock += 1;
            let now = s.clock;
            if let Some(e) = s.entries.get_mut(&key) {
                e.used = now;
                return e.image.clone();
            }
        }
        let image = Arc::new(render());
        let size = |i: &QuestionBitmap| i.bitmap.rgba.len();
        if size(&image) > self.limit {
            return image;
        }
        let mut s = self.state.lock().unwrap();
        s.clock += 1;
        let used = s.clock;
        s.bytes += size(&image);
        if let Some(old) = s.entries.insert(
            key,
            Entry {
                image: image.clone(),
                used,
            },
        ) {
            s.bytes -= size(&old.image);
        }
        while s.bytes > self.limit {
            let Some(oldest) = s
                .entries
                .iter()
                .min_by_key(|(_, e)| e.used)
                .map(|(k, _)| *k)
            else {
                break;
            };
            if let Some(e) = s.entries.remove(&oldest) {
                s.bytes -= size(&e.image);
            }
        }
        image
    }
}

const EMPTY: Bitmap = Bitmap {
    width: 0,
    height: 0,
    rgba: Vec::new(),
};

fn whole(bitmap: Bitmap) -> QuestionBitmap {
    QuestionBitmap {
        column_x: 0,
        column_width: bitmap.width,
        bitmap,
    }
}

fn hash(key: &impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    key.hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_within_its_limit_and_drops_the_oldest() {
        let cache = BitmapCache::new(1000);
        let image = || {
            whole(Bitmap {
                width: 10,
                height: 10,
                rgba: vec![0; 400],
            })
        };
        let first = cache.get(1, image);
        cache.get(2, image);
        assert!(Arc::ptr_eq(&first, &cache.get(1, || unreachable!())));
        cache.get(3, image);
        assert_eq!(cache.bytes(), 800);
        cache.get(1, || unreachable!());
        let mut again = false;
        cache.get(2, || {
            again = true;
            image()
        });
        assert!(again);
        // Something larger than the whole cache is returned but not kept.
        cache.get(9, || {
            whole(Bitmap {
                width: 1,
                height: 1,
                rgba: vec![0; 2000],
            })
        });
        assert!(cache.bytes() <= 1000);
    }
}
