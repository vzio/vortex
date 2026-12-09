//! Change coupling (this fork): which files change in the same commits, from the repository's
//! history, even with no import between them (through config, SQL, anything a language server
//! can't follow).
//!
//! The rules, counted over a window of the newest commits of HEAD (merges left out):
//!
//! - A commit that changed more than [`HUGE`] files is ignored: formatting passes, mass renames
//!   and vendored updates would couple everything with everything.
//! - Each file counts its commits; each pair of files the commits where both changed.
//! - File `b` is coupled to file `a` when they shared at least [`MIN_SHARED`] commits and those
//!   are at least [`MIN_RATIO`] of `a`'s commits (so a file changed in every commit doesn't
//!   couple to everything that changed once with it). The relation is not symmetric: a small
//!   test file changing with its big module every time is coupled to it, the module to the
//!   test only if the test is in enough of its commits too.
//!
//! Counting happens off the editor's thread, in the background walk of the history; the model
//! keeps only the result (the coupled pairs and each file's commits), in memory.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A commit that changed more files than this is ignored. Vortex's squash-merged pull requests
/// change 25 files at the median and 73 at the 90th percentile: a lower cap would ignore most of
/// a history made of pull requests.
pub const HUGE: usize = 100;
/// The fewest commits two files must share to be coupled.
pub const MIN_SHARED: u32 = 3;
/// The least share of a file's commits the other file must be in.
pub const MIN_RATIO: f64 = 0.3;
/// The default window: the newest commits walked (`editor.codex.history-commits`).
pub const DEFAULT_COMMITS: usize = 5000;

/// The counts of a walk under way.
#[derive(Debug, Default, Clone)]
pub struct Counter {
    ids: HashMap<PathBuf, u32>,
    paths: Vec<PathBuf>,
    commits: Vec<u32>,
    pairs: HashMap<(u32, u32), u32>,
    /// Commits walked (huge ones included), and the huge ones ignored.
    pub walked: usize,
    pub ignored: usize,
}

impl Counter {
    fn id(&mut self, path: &Path) -> u32 {
        if let Some(&id) = self.ids.get(path) {
            return id;
        }
        let id = self.paths.len() as u32;
        self.ids.insert(path.to_path_buf(), id);
        self.paths.push(path.to_path_buf());
        self.commits.push(0);
        id
    }

    /// Counts one commit's changed files (each once).
    pub fn add(&mut self, files: &[PathBuf]) {
        self.walked += 1;
        if files.len() > HUGE {
            self.ignored += 1;
            return;
        }
        let mut ids: Vec<u32> = files.iter().map(|path| self.id(path)).collect();
        ids.sort_unstable();
        ids.dedup();
        for (at, &a) in ids.iter().enumerate() {
            self.commits[a as usize] += 1;
            for &b in &ids[at + 1..] {
                *self.pairs.entry((a, b)).or_insert(0) += 1;
            }
        }
    }

    /// What the rules keep of the counts.
    pub fn coupling(&self) -> Coupling {
        let mut coupled: HashMap<PathBuf, Vec<(PathBuf, u32)>> = HashMap::new();
        let qualifies = |shared: u32, of: u32| {
            shared >= MIN_SHARED && of > 0 && shared as f64 >= MIN_RATIO * of as f64
        };
        for (&(a, b), &shared) in &self.pairs {
            for (from, to) in [(a, b), (b, a)] {
                if qualifies(shared, self.commits[from as usize]) {
                    coupled
                        .entry(self.paths[from as usize].clone())
                        .or_default()
                        .push((self.paths[to as usize].clone(), shared));
                }
            }
        }
        for list in coupled.values_mut() {
            list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        }
        let commits = self
            .paths
            .iter()
            .zip(&self.commits)
            .filter(|(path, _)| coupled.contains_key(*path))
            .map(|(path, &n)| (path.clone(), n))
            .collect();
        Coupling {
            coupled,
            commits,
            walked: self.walked,
            ignored: self.ignored,
        }
    }
}

/// The coupled files of each file (most shared commits first), with the commits they shared,
/// and the commits of each file that has any: paths relative to the repository's working tree.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Coupling {
    pub coupled: HashMap<PathBuf, Vec<(PathBuf, u32)>>,
    pub commits: HashMap<PathBuf, u32>,
    /// Commits walked, and the huge ones of them ignored.
    pub walked: usize,
    pub ignored: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn files_that_change_together_are_coupled_past_the_thresholds() {
        let mut counter = Counter::default();
        // schema.sql and db.rs change together 4 times; db.rs alone twice more
        for _ in 0..4 {
            counter.add(&paths(&["schema.sql", "db.rs"]));
        }
        counter.add(&paths(&["db.rs"]));
        counter.add(&paths(&["db.rs", "main.rs"]));
        // twice is not enough
        counter.add(&paths(&["main.rs", "cli.rs"]));
        counter.add(&paths(&["main.rs", "cli.rs"]));
        let coupling = counter.coupling();
        assert_eq!(
            coupling.coupled[Path::new("schema.sql")],
            vec![(PathBuf::from("db.rs"), 4)]
        );
        // 4 of db.rs's 6 commits: 67%
        assert_eq!(
            coupling.coupled[Path::new("db.rs")],
            vec![(PathBuf::from("schema.sql"), 4)]
        );
        assert_eq!(coupling.commits[Path::new("db.rs")], 6);
        assert!(!coupling.coupled.contains_key(Path::new("main.rs")));
    }

    #[test]
    fn huge_commits_are_ignored() {
        let mut counter = Counter::default();
        let mut huge: Vec<PathBuf> = (0..=HUGE)
            .map(|n| PathBuf::from(format!("{n}.rs")))
            .collect();
        huge.push(PathBuf::from("a.rs"));
        huge.push(PathBuf::from("b.rs"));
        for _ in 0..5 {
            counter.add(&huge);
        }
        counter.add(&paths(&["a.rs", "b.rs"]));
        let coupling = counter.coupling();
        assert_eq!(coupling.walked, 6);
        assert_eq!(coupling.ignored, 5);
        assert!(coupling.coupled.is_empty());
    }

    #[test]
    fn coupling_is_a_share_of_the_files_own_commits() {
        let mut counter = Counter::default();
        // core.rs changes in 20 commits, 3 of them with util.rs (which has only those 3)
        for n in 0..20 {
            if n < 3 {
                counter.add(&paths(&["core.rs", "util.rs"]));
            } else {
                counter.add(&paths(&["core.rs"]));
            }
        }
        let coupling = counter.coupling();
        // util.rs: 3 of 3 commits with core.rs; core.rs: 3 of 20 (15%), under the ratio
        assert_eq!(
            coupling.coupled[Path::new("util.rs")],
            vec![(PathBuf::from("core.rs"), 3)]
        );
        assert!(!coupling.coupled.contains_key(Path::new("core.rs")));
    }
}
