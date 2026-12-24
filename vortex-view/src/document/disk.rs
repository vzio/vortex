use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

use parking_lot::Mutex;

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

    /// `None` for what isn't a regular file too: reading a pipe would wait for its writer.
    pub(super) fn stat(path: &Path) -> Option<(SystemTime, u64)> {
        let metadata = path.metadata().ok().filter(|metadata| metadata.is_file())?;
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

/// What a document knows of its file, as of the last time it loaded, wrote or looked for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Known {
    /// Nothing to compare with: no path, or a file that can't be read.
    Nothing,
    /// There was no file: one that is there now was created by another program.
    NoFile,
    File(DiskState),
}

impl Known {
    fn read(path: Option<&Path>) -> Self {
        match path {
            Some(path) if !path.exists() => Self::NoFile,
            path => path.and_then(DiskState::read).into(),
        }
    }
}

impl From<Option<DiskState>> for Known {
    fn from(state: Option<DiskState>) -> Self {
        state.map_or(Self::Nothing, Self::File)
    }
}

/// The last write of a document's own to its file, shared with the save that does it. The document
/// hears of a save only once it is over and its event is handled: what is on disk until then isn't
/// another program's.
#[derive(Debug, Clone, Default)]
pub(super) struct OwnWrite(Arc<Mutex<Option<(PathBuf, Progress)>>>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Progress {
    Writing,
    Written((SystemTime, u64)),
}

impl OwnWrite {
    pub(super) fn begin(&self, path: &Path) {
        *self.0.lock() = Some((path.to_path_buf(), Progress::Writing));
    }

    /// The write is over: the file is as it is now, unless it failed.
    pub(super) fn end(&self, path: &Path, ok: bool) {
        *self.0.lock() = DiskState::stat(path)
            .filter(|_| ok)
            .map(|written| (path.to_path_buf(), Progress::Written(written)));
    }

    /// Whether the file at `path`, as it is now, is what the last write left or is writing.
    pub(super) fn is_at(&self, path: &Path) -> bool {
        match &*self.0.lock() {
            Some((own, progress)) if own == path => match progress {
                Progress::Writing => true,
                Progress::Written(written) => DiskState::stat(path).as_ref() == Some(written),
            },
            _ => false,
        }
    }
}

/// How the file of a document compares to what the document loaded or last wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskChange {
    /// The same content (or there is nothing to compare: no path, or a new file that nobody
    /// created yet).
    Unchanged,
    /// Another content.
    Changed,
    /// There was no file, and another program created one, with another content than the buffer's.
    Created,
    /// The file is gone.
    Missing,
}

/// What a document knows of its file on disk: when it was last saved, what the file looked like
/// then, and the changes found and warned about since.
pub struct OnDisk {
    // Last time we wrote to the file. This will carry the time the file was last opened if there
    // were no saves.
    last_saved_time: SystemTime,
    /// The file on disk as of the last load or save.
    known: Known,
    own_write: OwnWrite,
    /// The hash of the disk content that [`Self::change`] last found changed, and of the
    /// one the user was already warned about.
    changed_hash: Option<u64>,
    warned_hash: Option<u64>,
}

impl OnDisk {
    pub(super) fn new() -> Self {
        Self {
            last_saved_time: SystemTime::now(),
            known: Known::Nothing,
            own_write: OwnWrite::default(),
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

    /// Whether there was no file when the document last looked.
    pub(super) fn is_new_file(&self) -> bool {
        self.known == Known::NoFile
    }

    pub(super) fn own_write(&self) -> OwnWrite {
        self.own_write.clone()
    }

    /// The file is as `known` says: no change was found yet.
    pub(super) fn loaded(&mut self, known: impl Into<Known>) {
        self.known = known.into();
        self.changed_hash = None;
        self.warned_hash = None;
    }

    /// Takes the file at `path` as it is now for the state of the disk. A file that was only moved
    /// isn't read again.
    pub(super) fn refresh(&mut self, path: Option<&Path>) {
        let moved = matches!(self.known, Known::File(state)
            if path.and_then(DiskState::stat) == Some((state.mtime, state.len)));
        if !moved {
            self.known = Known::read(path);
        }
        self.changed_hash = None;
        self.warned_hash = None;
    }

    /// Compares the file at `path` with what the document loaded or last wrote, and a file that
    /// was created since with what the document would write: `is_own` says whether that is the
    /// same.
    ///
    /// Costs a `stat` when the modification time and size are the same. Otherwise the file is
    /// read and hashed: the same content only updates the stored state (and
    /// `last_saved_time`), so touching a file is not a change.
    pub(super) fn change(
        &mut self,
        path: Option<&Path>,
        is_own: impl FnOnce(&[u8]) -> bool,
    ) -> DiskChange {
        let Some(path) = path.filter(|_| self.known != Known::Nothing) else {
            return DiskChange::Unchanged;
        };
        let Some((mtime, len)) = DiskState::stat(path) else {
            return if self.is_new_file() || path.exists() {
                DiskChange::Unchanged
            } else {
                DiskChange::Missing
            };
        };
        if matches!(self.known, Known::File(state) if mtime == state.mtime && len == state.len)
            || self.own_write.is_at(path)
        {
            return DiskChange::Unchanged;
        }
        let Ok(bytes) = std::fs::read(path) else {
            return DiskChange::Unchanged;
        };
        let now = DiskState::of((mtime, len), &bytes);
        let (same, change) = match self.known {
            Known::File(state) => (now.hash == state.hash, DiskChange::Changed),
            _ => (is_own(&bytes), DiskChange::Created),
        };
        if same {
            self.known = Known::File(now);
            self.last_saved_time = mtime;
            return DiskChange::Unchanged;
        }
        self.changed_hash = Some(now.hash);
        change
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
