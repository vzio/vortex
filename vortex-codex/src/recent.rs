//! What changes often and when each file last changed, from the walk of the history that
//! [`crate::coupling`] counts too.
//!
//! - **Often**: how many commits changed a file, or something in a folder, in the [`WINDOW`]
//!   before the newest commit. Counted from that commit and not from today: a repository at rest
//!   keeps its order. A commit that changed a large part of the repository (a reformat, a rename)
//!   counts for nothing.
//! - **When**: the newest commit that changed it, whatever its size.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::coupling::HUGE;

/// How far back commits count, in seconds: 90 days.
pub const WINDOW: i64 = 90 * 24 * 60 * 60;
/// A commit counts when it changed no more files than this, however small the repository.
const SMALL: usize = 20;
/// The share of the repository's files, one in so many, past which a larger one doesn't.
const LARGE_SHARE: usize = 4;

/// The counts, by path relative to the working tree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recent {
    /// The commits in the window that changed each file and each folder.
    pub commits: HashMap<PathBuf, u32>,
    /// When each file last changed, in seconds since 1970.
    pub touched: HashMap<PathBuf, i64>,
}

impl Recent {
    /// Counts a commit made at `time` that changed `files`, in a repository of `whole` files whose
    /// newest commit was made at `newest`. Returns whether it was in the window: once one isn't,
    /// the counts of the window are in, as the walk goes from the newest commit on.
    pub fn add(&mut self, files: &[PathBuf], time: i64, newest: i64, whole: usize) -> bool {
        for file in files {
            match self.touched.get_mut(file) {
                Some(touched) => *touched = time.max(*touched),
                None => {
                    self.touched.insert(file.clone(), time);
                }
            }
        }
        if time < newest - WINDOW {
            return false;
        }
        if files.len() > HUGE || files.len() > SMALL && files.len() * LARGE_SHARE > whole {
            return true;
        }
        // a folder counts a commit once, however many of its files it changed
        let changed: HashSet<&Path> = files.iter().flat_map(|file| file.ancestors()).collect();
        for path in changed {
            *self.commits.entry(path.to_path_buf()).or_default() += 1;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 24 * 60 * 60;

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    fn commits(recent: &Recent, path: &str) -> u32 {
        recent.commits.get(Path::new(path)).copied().unwrap_or(0)
    }

    #[test]
    fn commits_count_back_from_the_newest_one() {
        let mut recent = Recent::default();
        let newest = 1000 * DAY;
        assert!(recent.add(&paths(&["src/a.rs", "src/b.rs"]), newest, newest, 50));
        assert!(recent.add(&paths(&["src/a.rs"]), newest - 90 * DAY, newest, 50));
        assert!(!recent.add(&paths(&["src/a.rs", "c.rs"]), newest - 91 * DAY, newest, 50));
        assert_eq!(commits(&recent, "src/a.rs"), 2);
        assert_eq!(commits(&recent, "src/b.rs"), 1);
        assert_eq!(commits(&recent, "src"), 2, "one for each commit");
        assert_eq!(commits(&recent, "c.rs"), 0);
        // when it last changed is known further back
        assert_eq!(recent.touched[Path::new("src/a.rs")], newest);
        assert_eq!(recent.touched[Path::new("c.rs")], newest - 91 * DAY);
    }

    #[test]
    fn a_commit_that_changed_much_of_the_repository_counts_for_nothing() {
        let files = |count: usize| -> Vec<PathBuf> {
            (0..count)
                .map(|n| PathBuf::from(format!("{n}.rs")))
                .collect()
        };
        let counted = |count: usize, whole: usize| {
            let mut recent = Recent::default();
            assert!(recent.add(&files(count), 5, 5, whole));
            assert_eq!(
                recent.touched.len(),
                count,
                "each changed then all the same"
            );
            commits(&recent, "0.rs") == 1
        };
        assert!(counted(100, 10_000));
        assert!(!counted(101, 10_000), "more than any commit made by hand");
        assert!(!counted(30, 100), "more than a quarter of them");
        assert!(counted(25, 100));
        assert!(counted(20, 20), "a small repository is changed as a whole");
    }
}
