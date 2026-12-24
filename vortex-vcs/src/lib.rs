//! `vortex_vcs` provides types for working with diffs from a Version Control System (VCS).
//! Currently `git` is the only supported provider for diffs, but this architecture allows
//! for other providers to be added in the future.

use anyhow::{anyhow, bail, Result};
use arc_swap::ArcSwap;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

#[cfg(feature = "git")]
mod git;

#[cfg(feature = "git")]
pub use git::blame::head_commit_id;
#[cfg(feature = "git")]
pub use git::blame::{BlameCommit, BlameError, CommitId, FileBlame, LineBlame};

#[cfg(not(feature = "git"))]
mod blame_stub;
#[cfg(not(feature = "git"))]
pub use blame_stub::{head_commit_id, BlameCommit, BlameError, CommitId, FileBlame, LineBlame};

#[cfg(feature = "git")]
pub use git::summary;

#[cfg(not(feature = "git"))]
#[path = "summary_stub.rs"]
pub mod summary;

pub mod archive;

mod diff;

pub mod staging;

pub mod conflict;

pub mod line_history;

pub use diff::{Diff, DiffHandle, Hunk};

mod status;

pub use status::FileChange;

mod commit;

pub use commit::{
    CommitDetails, CommitInfo, Divider, LogEntry, LogRev, Mention, Person, Ref, RefKind,
};

/// Where a repository is, and its HEAD.
/// What a commit changed ([`DiffProviderRegistry::for_each_commit_files`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitFiles<'a> {
    /// When it was committed, and when HEAD was: seconds since 1970.
    pub time: i64,
    pub newest: i64,
    /// The files, relative to the working tree, and it.
    pub files: Vec<PathBuf>,
    pub workdir: &'a Path,
}

/// A walk of the history that is done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryWalked {
    /// HEAD's id, in hex.
    pub head: String,
    /// The working tree that the files are relative to.
    pub workdir: PathBuf,
    /// There may be older commits: the walk reached its most, or the clone is shallow.
    pub cut: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoState {
    /// The root of the working tree.
    pub work_dir: PathBuf,
    /// The git dir: `.git`, or the directory of a linked worktree.
    pub git_dir: PathBuf,
    /// The full hex id of the commit HEAD points to, `None` before the first commit.
    pub head: Option<String>,
}

/// Contains all active diff providers. Diff providers are compiled in via features. Currently
/// only `git` is supported.
#[derive(Clone)]
pub struct DiffProviderRegistry {
    providers: Vec<DiffProvider>,
}

impl DiffProviderRegistry {
    /// Get the given file from the VCS. This provides the unedited document as a "base"
    /// for a diff to be created.
    pub fn get_diff_base(&self, file: &Path, trust_full: bool) -> Option<Vec<u8>> {
        self.providers
            .iter()
            .find_map(|provider| match provider.get_diff_base(file, trust_full) {
                Ok(res) => Some(res),
                Err(err) => {
                    log::debug!("{err:#?}");
                    log::debug!("failed to open diff base for {}", file.display());
                    None
                }
            })
    }

    /// Get the current name of the current [HEAD](https://stackoverflow.com/questions/2304087/what-is-head-in-git).
    pub fn get_current_head_name(
        &self,
        file: &Path,
        trust_full: bool,
    ) -> Option<Arc<ArcSwap<Box<str>>>> {
        self.providers.iter().find_map(|provider| {
            match provider.get_current_head_name(file, trust_full) {
                Ok(res) => Some(res),
                Err(err) => {
                    log::debug!("{err:#?}");
                    log::debug!("failed to obtain current head name for {}", file.display());
                    None
                }
            }
        })
    }

    /// Fire-and-forget changed file iteration. Runs everything in a background task. Keeps
    /// iteration until `on_change` returns `false`.
    pub fn for_each_changed_file(
        self,
        cwd: PathBuf,
        trust_full: bool,
        f: impl Fn(Result<FileChange>) -> bool + Send + 'static,
    ) {
        tokio::task::spawn_blocking(move || {
            if self
                .providers
                .iter()
                .find_map(|provider| provider.for_each_changed_file(&cwd, trust_full, &f).ok())
                .is_none()
            {
                f(Err(anyhow!("no diff provider returns success")));
            }
        });
    }

    /// The changed files under `cwd`, like `for_each_changed_file` but blocking until they are all
    /// listed. Errors about single files are logged and skipped.
    pub fn changed_files(&self, cwd: &Path, trust_full: bool) -> Result<Vec<FileChange>> {
        // report the error of the first provider, not the fallback's "no diff support"
        let mut first_err = None;
        for provider in &self.providers {
            let changes = std::cell::RefCell::new(Vec::new());
            let collect = |change: Result<FileChange>| {
                match change {
                    Ok(change) => changes.borrow_mut().push(change),
                    Err(err) => log::debug!("{err:#?}"),
                }
                true
            };
            match provider.for_each_changed_file(cwd, trust_full, collect) {
                Ok(()) => return Ok(changes.into_inner()),
                Err(err) => {
                    first_err.get_or_insert(err);
                }
            }
        }
        Err(first_err.unwrap_or_else(|| anyhow!("no diff provider returns success")))
    }

    /// Fire-and-forget iteration over the commit log of HEAD (or of `rev`) in sections, see
    /// [`LogEntry`]. Runs
    /// everything in a background task. Keeps iterating until `f` returns `false`.
    pub fn for_each_log_entry(
        self,
        cwd: PathBuf,
        trust_full: bool,
        rev: Option<LogRev>,
        f: impl Fn(Result<LogEntry>) -> bool + Send + 'static,
    ) {
        tokio::task::spawn_blocking(move || {
            if self
                .providers
                .iter()
                .find_map(|provider| {
                    provider
                        .for_each_log_entry(&cwd, trust_full, rev.as_ref(), &f)
                        .ok()
                })
                .is_none()
            {
                f(Err(anyhow!("no diff provider returns success")));
            }
        });
    }

    /// The files each commit of HEAD's history changed, newest first, for at most `most`
    /// commits (merges skipped), blocking: what Codex counts in the history. Stops when `f`
    /// returns `false`.
    pub fn for_each_commit_files(
        &self,
        cwd: &Path,
        trust_full: bool,
        most: usize,
        mut f: impl FnMut(CommitFiles<'_>) -> bool,
    ) -> Result<HistoryWalked> {
        let mut first_err = None;
        for provider in &self.providers {
            match provider.for_each_commit_files(cwd, trust_full, most, &mut f) {
                Ok(walked) => return Ok(walked),
                Err(err) => {
                    first_err.get_or_insert(err);
                }
            }
        }
        Err(first_err.unwrap_or_else(|| anyhow!("no diff provider returns success")))
    }

    /// HEAD's id, in hex.
    pub fn head_id(&self, cwd: &Path, trust_full: bool) -> Result<String> {
        let mut first_err = None;
        for provider in &self.providers {
            match provider.head_id(cwd, trust_full) {
                Ok(head) => return Ok(head),
                Err(err) => {
                    first_err.get_or_insert(err);
                }
            }
        }
        Err(first_err.unwrap_or_else(|| anyhow!("no diff provider returns success")))
    }

    /// The whole commit log of HEAD (or of `rev`) in sections, like `for_each_log_entry` but
    /// blocking until it is all read.
    pub fn log_entries(
        &self,
        cwd: &Path,
        trust_full: bool,
        rev: Option<&LogRev>,
    ) -> Result<Vec<LogEntry>> {
        // report the error of the first provider, not the fallback's "no diff support"
        let mut first_err = None;
        for provider in &self.providers {
            let entries = std::cell::RefCell::new(Vec::new());
            let collect = |entry: Result<LogEntry>| match entry {
                Ok(entry) => {
                    entries.borrow_mut().push(entry);
                    true
                }
                Err(err) => {
                    log::debug!("{err:#?}");
                    false
                }
            };
            match provider.for_each_log_entry(cwd, trust_full, rev, collect) {
                Ok(()) => return Ok(entries.into_inner()),
                Err(err) => {
                    first_err.get_or_insert(err);
                }
            }
        }
        Err(first_err.unwrap_or_else(|| anyhow!("no diff provider returns success")))
    }

    /// The id of the commit `name` stands for: a branch, a tag, a hash, or what else git takes
    /// for a revision.
    pub fn resolve_rev(&self, cwd: &Path, trust_full: bool, name: &str) -> Result<String> {
        self.first_ok(|provider| match provider {
            #[cfg(feature = "git")]
            DiffProvider::Git => git::resolve_rev(cwd, trust_full, name),
            DiffProvider::None => {
                let _ = (cwd, trust_full, name);
                bail!("No diff support compiled in")
            }
        })
    }

    /// The branches and tags: local branches, then remote ones, then tags.
    pub fn refs(&self, cwd: &Path, trust_full: bool) -> Result<Vec<Ref>> {
        self.first_ok(|provider| match provider {
            #[cfg(feature = "git")]
            DiffProvider::Git => git::refs(cwd, trust_full),
            DiffProvider::None => {
                let _ = (cwd, trust_full);
                bail!("No diff support compiled in")
            }
        })
    }

    /// The files changed by the commits from `oldest` to `newest`: the difference between the
    /// first parent of `oldest` (nothing, for a root commit) and `newest`. For a merge, `oldest`
    /// can be `id^2`: compared with its second parent. It can be in all that take an `oldest`.
    pub fn range_changes(
        &self,
        cwd: &Path,
        trust_full: bool,
        oldest: &str,
        newest: &str,
    ) -> Result<Vec<FileChange>> {
        // report the error of the first provider, not the fallback's "no diff support"
        let mut first_err = None;
        for provider in &self.providers {
            match provider.range_changes(cwd, trust_full, oldest, newest) {
                Ok(changes) => return Ok(changes),
                Err(err) => {
                    first_err.get_or_insert(err);
                }
            }
        }
        Err(first_err.unwrap_or_else(|| anyhow!("no diff provider returns success")))
    }

    /// The repository `cwd` is in: its directories and HEAD.
    pub fn repo_state(&self, cwd: &Path, trust_full: bool) -> Result<RepoState> {
        // report the error of the first provider, not the fallback's "no diff support"
        let mut first_err = None;
        for provider in &self.providers {
            match provider.repo_state(cwd, trust_full) {
                Ok(state) => return Ok(state),
                Err(err) => {
                    first_err.get_or_insert(err);
                }
            }
        }
        Err(first_err.unwrap_or_else(|| anyhow!("no diff provider returns success")))
    }

    /// The contents of the files of the range of commits from `oldest` to `newest`: for each
    /// `(old path, new path)` of `files`, in order, calls `f` with its index, the contents of
    /// the old path in the first parent of `oldest` and of the new path in `newest` (`None`
    /// where the commit doesn't have the file), until `f` returns `false`. Much faster than
    /// [`Self::file_at_commit`] for each, which opens the repository every time.
    pub fn for_each_range_file(
        &self,
        cwd: &Path,
        trust_full: bool,
        oldest: &str,
        newest: &str,
        files: &[(PathBuf, PathBuf)],
        mut f: impl FnMut(usize, Option<Vec<u8>>, Option<Vec<u8>>) -> bool,
    ) -> Result<()> {
        // report the error of the first provider, not the fallback's "no diff support"
        let mut first_err = None;
        for provider in &self.providers {
            match provider.for_each_range_file(cwd, trust_full, (oldest, newest), files, &mut f) {
                Ok(()) => return Ok(()),
                Err(err) => {
                    first_err.get_or_insert(err);
                }
            }
        }
        Err(first_err.unwrap_or_else(|| anyhow!("no diff provider returns success")))
    }

    /// Calls `f` with the commits of HEAD that changed `lines` of `file` (line ranges of its
    /// version in HEAD), like `git log -L`, newest first in the sections of the commit log, and
    /// with the number of commits looked at before each; see [`line_history`]. Blocks until all
    /// the lines reached the commits that added them, or `f` returns `false`.
    pub fn for_each_line_commit(
        &self,
        cwd: &Path,
        trust_full: bool,
        file: &Path,
        lines: Vec<std::ops::Range<u32>>,
        mut f: impl FnMut(line_history::LineEvent<'_>) -> bool,
    ) -> Result<()> {
        // report the error of the first provider, not the fallback's "no diff support"
        let mut first_err = None;
        for provider in &self.providers {
            match provider.for_each_line_commit(cwd, trust_full, file, lines.clone(), &mut f) {
                Ok(()) => return Ok(()),
                Err(err) => {
                    first_err.get_or_insert(err);
                }
            }
        }
        Err(first_err.unwrap_or_else(|| anyhow!("no diff provider returns success")))
    }

    /// Calls `f` with the commits of HEAD that changed `file`, like `git log --follow <path>`,
    /// newest first in the sections of the commit log, and with the number of commits looked at
    /// before each; see `git::for_each_file_commit`. Blocks until the end of the history, or
    /// until `f` returns `false`.
    pub fn for_each_file_commit(
        &self,
        cwd: &Path,
        trust_full: bool,
        file: &Path,
        mut f: impl FnMut(line_history::LineEvent<'_>) -> bool,
    ) -> Result<()> {
        let mut first_err = None;
        for provider in &self.providers {
            match provider.for_each_file_commit(cwd, trust_full, file, &mut f) {
                Ok(()) => return Ok(()),
                Err(err) => {
                    first_err.get_or_insert(err);
                }
            }
        }
        Err(first_err.unwrap_or_else(|| anyhow!("no diff provider returns success")))
    }

    /// The parents of a commit, the first one first.
    pub fn commit_parents(
        &self,
        cwd: &Path,
        trust_full: bool,
        id: &str,
    ) -> Result<Vec<CommitInfo>> {
        self.first_ok(|provider| match provider {
            #[cfg(feature = "git")]
            DiffProvider::Git => git::commit_parents(cwd, trust_full, id),
            DiffProvider::None => {
                let _ = (cwd, trust_full, id);
                bail!("No diff support compiled in")
            }
        })
    }

    /// The contents of `file` in commit `id` (`id^1` for its first parent), or `None` if the
    /// commit doesn't have it.
    pub fn file_at_commit(
        &self,
        cwd: &Path,
        trust_full: bool,
        id: &str,
        file: &Path,
    ) -> Result<Option<Vec<u8>>> {
        // report the error of the first provider, not the fallback's "no diff support"
        let mut first_err = None;
        for provider in &self.providers {
            match provider.file_at_commit(cwd, trust_full, id, file) {
                Ok(contents) => return Ok(contents),
                Err(err) => {
                    first_err.get_or_insert(err);
                }
            }
        }
        Err(first_err.unwrap_or_else(|| anyhow!("no diff provider returns success")))
    }

    /// The whole of the commit `id` (its full hex id). Not for the main thread.
    pub fn commit_details(&self, cwd: &Path, trust_full: bool, id: &str) -> Result<CommitDetails> {
        self.first_ok(|provider| match provider {
            #[cfg(feature = "git")]
            DiffProvider::Git => git::commit_details(cwd, trust_full, id),
            DiffProvider::None => {
                let _ = (cwd, trust_full, id);
                bail!("No diff support compiled in")
            }
        })
    }

    /// `file` as it was in commit `id` (`HEAD` for HEAD), or in its first parent with `parent`
    /// (a past version), or in its second one for `id^2`.
    pub fn version_at(
        &self,
        cwd: &Path,
        trust_full: bool,
        id: &str,
        parent: bool,
        file: &Path,
    ) -> Result<Version> {
        self.first_ok(|provider| match provider {
            #[cfg(feature = "git")]
            DiffProvider::Git => git::version_at(cwd, trust_full, id, parent, file),
            DiffProvider::None => {
                let _ = (cwd, trust_full, id, parent, file);
                bail!("No diff support compiled in")
            }
        })
    }

    /// The path in HEAD of `file` as it was in commit `id`, through the renames since; `None` when
    /// it was deleted, or HEAD doesn't come from that commit. Not for the main thread.
    pub fn path_today(
        &self,
        cwd: &Path,
        trust_full: bool,
        id: &str,
        file: &Path,
    ) -> Result<Option<PathBuf>> {
        self.first_ok(|provider| match provider {
            #[cfg(feature = "git")]
            DiffProvider::Git => git::path_today(cwd, trust_full, id, file),
            DiffProvider::None => {
                let _ = (cwd, trust_full, id, file);
                bail!("No diff support compiled in")
            }
        })
    }

    /// The versions of `file` from commit `pin` to HEAD (a Folio document's pin): at the pin, then
    /// at each commit of HEAD's first-parent line after it that changed the file; the pin's and
    /// HEAD's alone when the pin isn't on that line.
    pub fn file_trail(
        &self,
        cwd: &Path,
        trust_full: bool,
        pin: &str,
        file: &Path,
    ) -> Result<Trail> {
        self.first_ok(|provider| match provider {
            #[cfg(feature = "git")]
            DiffProvider::Git => git::file_trail(cwd, trust_full, pin, file),
            DiffProvider::None => {
                let _ = (cwd, trust_full, pin, file);
                bail!("No diff support compiled in")
            }
        })
    }

    /// Runs `f` with each provider until one succeeds. Reports the error of the first provider,
    /// not the fallback's "no diff support".
    fn first_ok<T>(&self, f: impl Fn(&DiffProvider) -> Result<T>) -> Result<T> {
        let mut first_err = None;
        for provider in &self.providers {
            match f(provider) {
                Ok(res) => return Ok(res),
                Err(err) => {
                    first_err.get_or_insert(err);
                }
            }
        }
        Err(first_err.unwrap_or_else(|| anyhow!("no diff provider returns success")))
    }

    /// The working tree of the repository `cwd` is in, and its unmerged files (absolute, sorted).
    pub fn conflicted_files(
        &self,
        cwd: &Path,
        trust_full: bool,
    ) -> Result<(PathBuf, Vec<PathBuf>)> {
        self.first_ok(|provider| provider.conflicted_files(cwd, trust_full))
    }

    /// An error that says why when `file`, which [`Self::index_file`] finds no version of, isn't
    /// untracked but in a merge conflict.
    pub fn ensure_untracked(&self, file: &Path, trust_full: bool) -> Result<()> {
        self.first_ok(|provider| match provider {
            #[cfg(feature = "git")]
            DiffProvider::Git => git::stage::ensure_untracked(file, trust_full),
            DiffProvider::None => {
                let _ = (file, trust_full);
                bail!("No diff support compiled in")
            }
        })
    }

    /// An error that says why when `file` has an unresolved merge conflict: its hunks can't be
    /// staged or unstaged, nor can it be unstaged.
    pub fn no_conflict(&self, file: &Path, trust_full: bool) -> Result<()> {
        self.first_ok(|provider| match provider {
            #[cfg(feature = "git")]
            DiffProvider::Git => git::stage::no_conflict(file, trust_full),
            DiffProvider::None => {
                let _ = (file, trust_full);
                bail!("No diff support compiled in")
            }
        })
    }

    /// The version of `file` in the index (as it would be checked out), `None` when the file
    /// isn't in the index.
    pub fn index_file(&self, file: &Path, trust_full: bool) -> Result<Option<Vec<u8>>> {
        self.first_ok(|provider| provider.index_file(file, trust_full))
    }

    /// Those of `files` that git's attributes call generated or vendored (`linguist-generated`,
    /// `linguist-vendored`), blocking.
    pub fn set_aside(&self, cwd: &Path, trust_full: bool, files: &[PathBuf]) -> Vec<PathBuf> {
        let mut providers = self.providers.iter();
        providers
            .find_map(|provider| provider.set_aside(cwd, trust_full, files).ok())
            .unwrap_or_default()
    }

    /// Sets the index version of `file` to `contents` (working-tree form), or removes `file`
    /// from the index with `None`.
    pub fn set_index_file(
        &self,
        file: &Path,
        contents: Option<&[u8]>,
        trust_full: bool,
    ) -> Result<()> {
        self.first_ok(|provider| provider.set_index_file(file, contents, trust_full))
    }

    /// Stages all of `file` as it is on disk, as `git add` does. Refused for a file with an
    /// unresolved merge conflict that still has conflict markers.
    pub fn stage_file(&self, file: &Path, trust_full: bool) -> Result<()> {
        self.first_ok(|provider| provider.stage_file(file, trust_full))
    }

    /// Sets the index version of `file` to its HEAD version, or removes it from the index when
    /// HEAD doesn't have it.
    pub fn reset_index_file(&self, file: &Path, trust_full: bool) -> Result<()> {
        self.first_ok(|provider| provider.reset_index_file(file, trust_full))
    }
}

/// A file's versions from a commit (the pin) to HEAD, see [`DiffProviderRegistry::file_trail`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trail {
    /// HEAD's commit, in full.
    pub head: String,
    /// The pin's commit, in full.
    pub pin: String,
    /// The file's text at the pin, then at each commit after it that changed it, oldest first:
    /// the last is HEAD's. `None` where the commit doesn't have the file.
    pub texts: Vec<Option<String>>,
}

/// A file as it was at a commit, see [`DiffProviderRegistry::version_at`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Version {
    /// The file in the commit: the commit's id, as git abbreviates it too, and the contents (as
    /// they would be checked out).
    File {
        id: String,
        short_id: String,
        data: Vec<u8>,
    },
    /// The commit doesn't have the file.
    Missing,
    /// The first parent was asked for, and the commit has none: a root commit.
    NoParent,
    /// The file is larger than [`VERSION_MAX_BYTES`]: its size in bytes.
    TooLarge(u64),
}

/// The largest past version opened: 16 MiB.
pub const VERSION_MAX_BYTES: u64 = 16 * 1024 * 1024;

impl Default for DiffProviderRegistry {
    fn default() -> Self {
        // currently only git is supported
        // TODO make this configurable when more providers are added
        let providers = vec![
            #[cfg(feature = "git")]
            DiffProvider::Git,
            DiffProvider::None,
        ];
        DiffProviderRegistry { providers }
    }
}

/// A union type that includes all types that implement [DiffProvider]. We need this type to allow
/// cloning [DiffProviderRegistry] as `Clone` cannot be used in trait objects.
///
/// `Copy` is simply to ensure the `clone()` call is the simplest it can be.
#[derive(Copy, Clone)]
enum DiffProvider {
    #[cfg(feature = "git")]
    Git,
    None,
}

impl DiffProvider {
    fn get_diff_base(&self, file: &Path, trust_full: bool) -> Result<Vec<u8>> {
        match self {
            #[cfg(feature = "git")]
            Self::Git => git::get_diff_base(file, trust_full),
            Self::None => bail!("No diff support compiled in"),
        }
    }

    fn get_current_head_name(
        &self,
        file: &Path,
        trust_full: bool,
    ) -> Result<Arc<ArcSwap<Box<str>>>> {
        match self {
            #[cfg(feature = "git")]
            Self::Git => git::get_current_head_name(file, trust_full),
            Self::None => bail!("No diff support compiled in"),
        }
    }

    fn for_each_changed_file(
        &self,
        cwd: &Path,
        trust_full: bool,
        f: impl Fn(Result<FileChange>) -> bool,
    ) -> Result<()> {
        match self {
            #[cfg(feature = "git")]
            Self::Git => git::for_each_changed_file(cwd, trust_full, f),
            Self::None => bail!("No diff support compiled in"),
        }
    }

    fn for_each_log_entry(
        &self,
        cwd: &Path,
        trust_full: bool,
        rev: Option<&LogRev>,
        f: impl Fn(Result<LogEntry>) -> bool,
    ) -> Result<()> {
        match self {
            #[cfg(feature = "git")]
            Self::Git => match rev {
                Some(rev) => git::for_each_rev_entry(cwd, trust_full, rev, f),
                None => git::for_each_log_entry(cwd, trust_full, f),
            },
            Self::None => {
                let _ = (cwd, trust_full, rev, f);
                bail!("No diff support compiled in")
            }
        }
    }

    fn for_each_commit_files(
        &self,
        cwd: &Path,
        trust_full: bool,
        most: usize,
        f: impl FnMut(CommitFiles<'_>) -> bool,
    ) -> Result<HistoryWalked> {
        match self {
            #[cfg(feature = "git")]
            Self::Git => git::for_each_commit_files(cwd, trust_full, most, f),
            Self::None => {
                let _ = (cwd, trust_full, most, f);
                bail!("No diff support compiled in")
            }
        }
    }

    fn head_id(&self, cwd: &Path, trust_full: bool) -> Result<String> {
        match self {
            #[cfg(feature = "git")]
            Self::Git => git::head_id(cwd, trust_full),
            Self::None => bail!("No diff support compiled in"),
        }
    }

    fn range_changes(
        &self,
        cwd: &Path,
        trust_full: bool,
        oldest: &str,
        newest: &str,
    ) -> Result<Vec<FileChange>> {
        match self {
            #[cfg(feature = "git")]
            Self::Git => git::range_changes(cwd, trust_full, oldest, newest),
            Self::None => bail!("No diff support compiled in"),
        }
    }

    fn repo_state(&self, cwd: &Path, trust_full: bool) -> Result<RepoState> {
        match self {
            #[cfg(feature = "git")]
            Self::Git => git::repo_state(cwd, trust_full),
            Self::None => bail!("No diff support compiled in"),
        }
    }

    fn file_at_commit(
        &self,
        cwd: &Path,
        trust_full: bool,
        id: &str,
        file: &Path,
    ) -> Result<Option<Vec<u8>>> {
        match self {
            #[cfg(feature = "git")]
            Self::Git => git::file_at_commit(cwd, trust_full, id, file),
            Self::None => bail!("No diff support compiled in"),
        }
    }

    fn for_each_range_file(
        &self,
        cwd: &Path,
        trust_full: bool,
        (oldest, newest): (&str, &str),
        files: &[(PathBuf, PathBuf)],
        f: impl FnMut(usize, Option<Vec<u8>>, Option<Vec<u8>>) -> bool,
    ) -> Result<()> {
        match self {
            #[cfg(feature = "git")]
            Self::Git => git::for_each_range_file(cwd, trust_full, oldest, newest, files, f),
            Self::None => {
                let _ = (cwd, trust_full, oldest, newest, files, f);
                bail!("No diff support compiled in")
            }
        }
    }

    fn for_each_line_commit(
        &self,
        cwd: &Path,
        trust_full: bool,
        file: &Path,
        lines: Vec<std::ops::Range<u32>>,
        f: &mut impl FnMut(line_history::LineEvent<'_>) -> bool,
    ) -> Result<()> {
        match self {
            #[cfg(feature = "git")]
            Self::Git => git::for_each_line_commit(cwd, trust_full, file, lines, f),
            Self::None => {
                let _ = (cwd, trust_full, file, lines, f);
                bail!("No diff support compiled in")
            }
        }
    }

    fn for_each_file_commit(
        &self,
        cwd: &Path,
        trust_full: bool,
        file: &Path,
        f: &mut impl FnMut(line_history::LineEvent<'_>) -> bool,
    ) -> Result<()> {
        match self {
            #[cfg(feature = "git")]
            Self::Git => git::for_each_file_commit(cwd, trust_full, file, f),
            Self::None => {
                let _ = (cwd, trust_full, file, f);
                bail!("No diff support compiled in")
            }
        }
    }

    fn conflicted_files(&self, cwd: &Path, trust_full: bool) -> Result<(PathBuf, Vec<PathBuf>)> {
        match self {
            #[cfg(feature = "git")]
            Self::Git => git::conflicted_files(cwd, trust_full),
            Self::None => bail!("No diff support compiled in"),
        }
    }

    fn index_file(&self, file: &Path, trust_full: bool) -> Result<Option<Vec<u8>>> {
        match self {
            #[cfg(feature = "git")]
            Self::Git => git::stage::index_file(file, trust_full),
            Self::None => bail!("no git support"),
        }
    }

    fn set_aside(&self, cwd: &Path, trust_full: bool, files: &[PathBuf]) -> Result<Vec<PathBuf>> {
        match self {
            #[cfg(feature = "git")]
            Self::Git => git::set_aside(cwd, trust_full, files),
            Self::None => bail!("no git support"),
        }
    }

    fn set_index_file(&self, file: &Path, contents: Option<&[u8]>, trust_full: bool) -> Result<()> {
        match self {
            #[cfg(feature = "git")]
            Self::Git => git::stage::set_index_file(file, contents, trust_full),
            Self::None => bail!("no git support"),
        }
    }

    fn stage_file(&self, file: &Path, trust_full: bool) -> Result<()> {
        match self {
            #[cfg(feature = "git")]
            Self::Git => git::stage::stage_file(file, trust_full),
            Self::None => bail!("no git support"),
        }
    }

    fn reset_index_file(&self, file: &Path, trust_full: bool) -> Result<()> {
        match self {
            #[cfg(feature = "git")]
            Self::Git => git::stage::reset_index_file(file, trust_full),
            Self::None => bail!("no git support"),
        }
    }
}
