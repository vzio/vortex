//! The files each commit of HEAD's history changed, newest first: what Codex counts in it.

use std::path::{Path, PathBuf};

use anyhow::Result;
use gix::bstr::ByteSlice;
use gix::revision::walk::Sorting;
use gix::traverse::commit::simple::CommitTimeOrder;

use super::open_repo;
use crate::{CommitFiles, HistoryWalked};

/// HEAD's id, in hex.
pub fn head_id(cwd: &Path, trust_full: bool) -> Result<String> {
    let repo = open_repo(cwd, trust_full)?.to_thread_local();
    Ok(repo.head_id()?.detach().to_string())
}

/// Calls `f` with what each commit reachable from HEAD changed, newest first, for at most `most`
/// commits. Merge commits are skipped (their changes are their parents'), and so are those where a
/// shallow clone is cut: what they changed isn't known. Stops when `f` returns `false`.
pub fn for_each_commit_files(
    cwd: &Path,
    trust_full: bool,
    most: usize,
    mut f: impl FnMut(CommitFiles<'_>) -> bool,
) -> Result<HistoryWalked> {
    let repo = open_repo(cwd, trust_full)?.to_thread_local();
    let workdir = repo
        .workdir()
        .ok_or_else(|| anyhow::anyhow!("no working tree"))?
        .to_path_buf();
    let head = repo.head_id()?.detach();
    let newest = repo.head_commit()?.time()?.seconds;
    let shallow: std::collections::HashSet<gix::ObjectId> = repo
        .shallow_commits()?
        .map(|commits| commits.iter().copied().collect())
        .unwrap_or_default();
    let mut seen = 0;
    let walk = repo
        .rev_walk([head])
        .sorting(Sorting::ByCommitTime(CommitTimeOrder::NewestFirst))
        .all()?;
    let empty = repo.empty_tree();
    for info in walk.take(most) {
        let info = info?;
        seen += 1;
        if info.parent_ids.len() > 1 || shallow.contains(&info.id) {
            continue;
        }
        let commit = info.object()?;
        let time = commit.time()?.seconds;
        let tree = commit.tree()?;
        let parent_tree = match info.parent_ids.first() {
            Some(parent) => repo.find_commit(*parent)?.tree()?,
            None => empty.clone(),
        };
        let options = gix::diff::Options::default().with_rewrites(None);
        let changes = repo.diff_tree_to_tree(Some(&parent_tree), &tree, options)?;
        let mut files: Vec<PathBuf> = changes
            .iter()
            .filter(|change| change.entry_mode().is_blob())
            .filter_map(|change| change.location().to_path().ok().map(Path::to_path_buf))
            .collect();
        files.sort();
        files.dedup();
        let commit = CommitFiles {
            newest,
            time,
            files,
            workdir: &workdir,
        };
        if !f(commit) {
            break;
        }
    }
    Ok(HistoryWalked {
        head: head.to_string(),
        workdir,
        cut: seen == most || !shallow.is_empty(),
    })
}
