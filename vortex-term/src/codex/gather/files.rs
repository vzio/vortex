//! The files read lately for what is in them, as they were on the disk.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use parking_lot::Mutex;
use vortex_core::Rope;

/// The text of the files kept, at the most.
const KEPT: usize = 8 * 1024 * 1024;

/// Each file as `T`: when it was written, how long it is, and what was read of it, if its language
/// says how.
pub struct Files<T>(Mutex<HashMap<PathBuf, Read<T>>>);

type Read<T> = (SystemTime, usize, Option<Arc<T>>);

impl<T> Default for Files<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<T: Send + Sync + 'static> Files<T> {
    /// The file at `path`, read by `parse`: the buffer's text in `texts`, or what is on the disk.
    /// `None` when it can't be read.
    pub async fn read(
        &self,
        path: &Path,
        texts: &HashMap<PathBuf, Rope>,
        parse: impl FnOnce(&Path, &Rope) -> Option<T> + Send + 'static,
    ) -> Option<Arc<T>> {
        let open = texts.get(path).cloned();
        let changed = match open {
            Some(_) => None,
            None => {
                let data = tokio::fs::metadata(path).await.ok();
                data.and_then(|data| data.modified().ok())
            }
        };
        if let Some(file) = changed.and_then(|changed| self.get(path, changed)) {
            return file;
        }
        let path = path.to_path_buf();
        let read = tokio::task::spawn_blocking(move || {
            let text = match open {
                Some(text) => text,
                None => Rope::from(std::fs::read_to_string(&path).ok()?.as_str()),
            };
            let file = parse(&path, &text).map(Arc::new);
            Some((path, text.len_bytes(), file))
        });
        let (path, size, file) = read.await.ok()??;
        if let Some(changed) = changed {
            self.keep(path, (changed, size, file.clone()));
        }
        file
    }

    fn get(&self, path: &Path, changed: SystemTime) -> Option<Option<Arc<T>>> {
        let files = self.0.lock();
        let (at, _, file) = files.get(path)?;
        (*at == changed).then(|| file.clone())
    }

    fn keep(&self, path: PathBuf, read: Read<T>) {
        let mut files = self.0.lock();
        let all: usize = files.values().map(|(_, size, _)| size).sum();
        if all + read.1 > KEPT {
            files.clear();
        }
        files.insert(path, read);
    }
}
