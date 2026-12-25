use std::{path::Path, time::SystemTime};

/// What the file of a document looks like on disk, as of the last time the document loaded or
/// wrote it.
///
/// The hash tells a real change from one that only touched the modification time (`touch`, a
/// checkout that rewrites identical content).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskState {
    mtime: SystemTime,
    len: u64,
    hash: u64,
}

impl DiskState {
    /// The state of the file at `path`, or `None` if it can't be read.
    pub(super) fn read(path: &Path) -> Option<Self> {
        let mtime_len = Self::stat(path)?;
        let bytes = std::fs::read(path).ok()?;
        Some(Self::of(mtime_len, &bytes))
    }

    pub(super) fn stat(path: &Path) -> Option<(SystemTime, u64)> {
        let metadata = path.metadata().ok()?;
        Some((metadata.modified().ok()?, metadata.len()))
    }

    pub(super) fn of(mtime_len: (SystemTime, u64), bytes: &[u8]) -> Self {
        let mut hash = ContentHash::default();
        hash.add(bytes);
        hash.state(mtime_len)
    }
}

/// The hash of the content of a file, for its [`DiskState`]: the same however the content is cut
/// in pieces.
#[derive(Default)]
pub(super) struct ContentHash(std::hash::DefaultHasher);

impl ContentHash {
    pub(super) fn add(&mut self, bytes: &[u8]) {
        std::hash::Hasher::write(&mut self.0, bytes);
    }

    pub(super) fn state(&self, (mtime, len): (SystemTime, u64)) -> DiskState {
        DiskState {
            mtime,
            len,
            hash: std::hash::Hasher::finish(&self.0),
        }
    }
}

/// How the file of a document compares to what the document loaded or last wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskChange {
    /// The same content (or there is nothing to compare: no path, or a file that did not exist
    /// when the document was opened).
    Unchanged,
    /// Another content.
    Changed,
    /// The file is gone.
    Missing,
}

/// What a document knows of its file on disk: when it was last saved, what the file looked like
/// then, and the changes found and warned about since.
pub struct OnDisk {
    // Last time we wrote to the file. This will carry the time the file was last opened if there
    // were no saves.
    last_saved_time: SystemTime,
    /// The file on disk as of the last load or save. `None` for a path that did not exist.
    state: Option<DiskState>,
    /// The hash of the disk content that [`Self::change`] last found changed, and of the
    /// one the user was already warned about.
    changed_hash: Option<u64>,
    warned_hash: Option<u64>,
}

impl OnDisk {
    pub(super) fn new() -> Self {
        Self {
            last_saved_time: SystemTime::now(),
            state: None,
            changed_hash: None,
            warned_hash: None,
        }
    }

    /// The time the file was last saved, or opened if it was not.
    pub fn last_saved_time(&self) -> SystemTime {
        self.last_saved_time
    }

    pub(super) fn set_last_saved_time(&mut self, time: SystemTime) {
        self.last_saved_time = time;
    }

    /// The file is as `state` says: no change was found yet.
    pub(super) fn loaded(&mut self, state: Option<DiskState>) {
        self.state = state;
        self.changed_hash = None;
        self.warned_hash = None;
    }

    /// Takes the file at `path` as it is now for the state of the disk. A file that was only moved
    /// isn't read again.
    pub(super) fn refresh(&mut self, path: Option<&Path>) {
        let moved = self
            .state
            .is_some_and(|state| path.and_then(DiskState::stat) == Some((state.mtime, state.len)));
        if !moved {
            self.state = path.and_then(DiskState::read);
        }
        self.changed_hash = None;
        self.warned_hash = None;
    }

    /// Compares the file at `path` with what the document loaded or last wrote.
    ///
    /// Costs a `stat` when the modification time and size are the same. Otherwise the file is
    /// read and hashed: the same content only updates the stored state (and
    /// `last_saved_time`), so touching a file is not a change.
    pub(super) fn change(&mut self, path: Option<&Path>) -> DiskChange {
        let (Some(path), Some(state)) = (path, self.state) else {
            return DiskChange::Unchanged;
        };
        let Some((mtime, len)) = DiskState::stat(path) else {
            return if path.exists() {
                DiskChange::Unchanged
            } else {
                DiskChange::Missing
            };
        };
        if mtime == state.mtime && len == state.len {
            return DiskChange::Unchanged;
        }
        let Ok(bytes) = std::fs::read(path) else {
            return DiskChange::Unchanged;
        };
        let now = DiskState::of((mtime, len), &bytes);
        if now.hash == state.hash {
            self.state = Some(now);
            self.last_saved_time = mtime;
            return DiskChange::Unchanged;
        }
        self.changed_hash = Some(now.hash);
        DiskChange::Changed
    }

    /// Whether the user was not yet told that the disk content found by the last
    /// [`Self::change`] is different. Asking counts as telling.
    pub(super) fn take_warning(&mut self) -> bool {
        let due = self.changed_hash != self.warned_hash;
        self.warned_hash = self.changed_hash;
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_is_the_same_however_the_content_is_cut() {
        let content: Vec<u8> = (0..100_000u32).map(|n| (n * 7 % 251) as u8).collect();
        let at = (SystemTime::UNIX_EPOCH, content.len() as u64);
        let whole = DiskState::of(at, &content);
        for size in [1, 7, 64, 8192] {
            let mut hash = ContentHash::default();
            for piece in content.chunks(size) {
                hash.add(piece);
            }
            assert_eq!(hash.state(at), whole, "pieces of {size}");
        }
    }
}
