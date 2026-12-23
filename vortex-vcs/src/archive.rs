//! What the Archive reads of a repository: its commits and the paths each one changed, as plain
//! data (`git/archive.rs` reads them).

#[cfg(feature = "git")]
pub use crate::git::archive::Reader;
#[cfg(not(feature = "git"))]
pub use without_git::Reader;

/// A commit's id, or a blob's.
pub type CommitId = [u8; 20];

/// A commit as it is read.
#[derive(Debug, Clone, Copy)]
pub struct PastCommit<'a> {
    pub id: CommitId,
    /// None for the first commit, and where a shallow clone is cut.
    pub parents: &'a [CommitId],
    /// When it was written (the author's date): seconds since 1970, and the offset of the
    /// author's clock.
    pub time: i64,
    pub offset: i32,
    pub author: &'a str,
    /// The first line of its message.
    pub summary: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathKind {
    /// A file or a symbolic link.
    File,
    /// A commit of another repository.
    Submodule,
}

/// A path on one side of a commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version {
    pub kind: PathKind,
    pub blob: CommitId,
    /// `None` when it isn't known: a submodule, or a blob the clone doesn't have.
    pub size: Option<u64>,
}

/// A path a commit changed against its first parent: added without a `before`, deleted without
/// an `after`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathChange {
    /// From the top of the repository, with `/` between its parts.
    pub path: String,
    pub before: Option<Version>,
    pub after: Option<Version>,
}

/// Stands in for the reader in builds without the `git` feature: no repository is ever found.
#[cfg(not(feature = "git"))]
mod without_git {
    use super::{CommitId, PastCommit, PathChange};
    use anyhow::{bail, Result};
    use std::path::Path;

    pub struct Reader(());

    impl Reader {
        pub fn open(_cwd: &Path, _trust_full: bool) -> Result<Self> {
            bail!("No git support compiled in")
        }

        pub fn short(&self) -> usize {
            0
        }

        pub fn for_each_commit(&self, _f: impl FnMut(PastCommit<'_>) -> bool) -> Result<bool> {
            Ok(false)
        }

        pub fn for_each_change(
            &self,
            _commits: &[(CommitId, Option<CommitId>)],
            _threads: usize,
            _f: impl FnMut(&[PathChange]) -> bool,
        ) -> Result<()> {
            Ok(())
        }
    }
}
